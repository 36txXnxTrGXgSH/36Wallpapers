//! Analyse des vidéos importées en arrière-plan (métadonnées + vignette).
//!
//! Un seul thread, une vidéo à la fois : l'import de 50 fichiers ne doit pas saturer le
//! CPU ni ralentir le fond d'écran. L'interface reste fluide pendant ce temps.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use eframe::egui;
use wp_core::library::MediaMeta;

/// Largeur des vignettes générées (nette jusqu'à 200 % d'échelle pour des cartes de 240 px).
const THUMBNAIL_WIDTH: u32 = 480;

/// Vidéo à analyser.
#[derive(Debug)]
pub struct Job {
    pub id: i64,
    pub path: PathBuf,
}

/// Résultat d'une analyse.
#[derive(Debug)]
pub struct JobResult {
    pub id: i64,
    pub outcome: Result<MediaMeta, String>,
}

/// Thread d'analyse et ses files d'entrée/sortie.
#[derive(Debug)]
pub struct Worker {
    jobs: Sender<Job>,
    results: Receiver<JobResult>,
    _thread: Option<JoinHandle<()>>,
}

impl Worker {
    /// Démarre le thread ; `ctx` sert à réveiller l'interface à chaque résultat.
    pub fn spawn(ctx: egui::Context) -> Self {
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (result_tx, results) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("analyse-videos".into())
            .spawn(move || {
                // Se termine quand l'interface (l'émetteur) est détruite.
                for job in job_rx {
                    let outcome = analyze(&job).map_err(|err| format!("{err:#}"));
                    if let Err(err) = &outcome {
                        tracing::warn!(fichier = %job.path.display(), %err, "analyse échouée");
                    }
                    if result_tx
                        .send(JobResult {
                            id: job.id,
                            outcome,
                        })
                        .is_err()
                    {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .map_err(|err| tracing::error!(%err, "thread d'analyse non créé"))
            .ok();
        Self {
            jobs,
            results,
            _thread: thread,
        }
    }

    /// Met une vidéo en file d'analyse.
    pub fn submit(&self, id: i64, path: PathBuf) {
        let _ = self.jobs.send(Job { id, path });
    }

    /// Résultats disponibles, sans attendre.
    pub fn poll(&self) -> Vec<JobResult> {
        self.results.try_iter().collect()
    }
}

fn analyze(job: &Job) -> anyhow::Result<MediaMeta> {
    if wp_scene::is_scene(&job.path) {
        return analyze_scene(job);
    }
    let meta = wp_codec::probe(&job.path)?;
    let thumb = wp_codec::thumbnail(&job.path, THUMBNAIL_WIDTH)?;
    crate::thumbs::save(&crate::thumbs::path_for(job.id), &thumb)?;
    Ok(meta)
}

/// Une scène porte sa propre vignette, dessinée à l'enregistrement.
fn analyze_scene(job: &Job) -> anyhow::Result<MediaMeta> {
    let bundle = wp_scene::Bundle::load(&job.path)?;
    let picture = bundle.decode_picture();
    // Un monde 3D n'a pas de taille : il se calcule à celle de l'écran.
    let size = match (&bundle.scene.background, &bundle.scene.canvas) {
        (wp_scene::Background::Picture { .. }, Some(canvas)) => (canvas.width, canvas.height),
        (wp_scene::Background::Picture { .. }, None) => (picture.width, picture.height),
        _ => (0, 0),
    };
    let preview = wp_scene::Bundle::load_preview(&job.path)?.unwrap_or(picture);
    let preview = preview.fitted(THUMBNAIL_WIDTH);
    crate::thumbs::save(
        &crate::thumbs::path_for(job.id),
        &wp_codec::Thumbnail {
            width: preview.width,
            height: preview.height,
            rgba: preview.rgba,
        },
    )?;
    Ok(MediaMeta {
        duration: 0.0,
        width: size.0,
        height: size.1,
        fps: 0.0,
        codec: "36scene".into(),
        has_audio: false,
    })
}

/// Largeur des images d'aperçu de l'éditeur.
const PREVIEW_WIDTH: u32 = 960;

/// Dernière demande d'aperçu (vidéo, instant en s), partagée avec le thread.
type PendingRequest =
    std::sync::Arc<(std::sync::Mutex<Option<(PathBuf, f64)>>, std::sync::Condvar)>;
/// Image d'aperçu prête : vidéo, instant, image ou erreur.
pub type PreviewResult = (PathBuf, f64, Result<wp_codec::Thumbnail, String>);

/// Extraction d'images pour l'aperçu de l'éditeur, sur un thread à part.
///
/// Ne garde que la **dernière** demande : déplacer le curseur de début ne met pas en file
/// des dizaines de décodages, seul le dernier instant demandé est décodé.
#[derive(Debug)]
pub struct FramePreview {
    request: PendingRequest,
    results: Receiver<PreviewResult>,
    _thread: Option<JoinHandle<()>>,
}

impl FramePreview {
    pub fn spawn(ctx: egui::Context) -> Self {
        let request = std::sync::Arc::new((
            std::sync::Mutex::new(None::<(PathBuf, f64)>),
            std::sync::Condvar::new(),
        ));
        let (tx, results) = mpsc::channel();
        let shared = std::sync::Arc::clone(&request);
        let thread = std::thread::Builder::new()
            .name("apercu-editeur".into())
            .spawn(move || {
                loop {
                    let (lock, ready) = &*shared;
                    let mut slot = lock
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    while slot.is_none() {
                        slot = ready
                            .wait(slot)
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                    }
                    let Some((path, seconds)) = slot.take() else {
                        continue;
                    };
                    drop(slot);
                    let image = wp_codec::frame_at(&path, seconds, PREVIEW_WIDTH)
                        .map_err(|e| e.to_string());
                    if tx.send((path, seconds, image)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            })
            .map_err(|err| tracing::error!(%err, "thread d'aperçu non créé"))
            .ok();
        Self {
            request,
            results,
            _thread: thread,
        }
    }

    /// Demande l'image de `path` à `seconds` (remplace une demande pas encore traitée).
    pub fn request(&self, path: PathBuf, seconds: f64) {
        let (lock, ready) = &*self.request;
        *lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((path, seconds));
        ready.notify_one();
    }

    /// Dernière image prête, s'il y en a une.
    pub fn poll(&self) -> Option<PreviewResult> {
        self.results.try_iter().last()
    }
}
