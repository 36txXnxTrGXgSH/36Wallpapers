//! Une « session » = l'ensemble des surfaces actives pour une configuration donnée
//! d'Explorer, des écrans et du contenu. Quand Explorer redémarre, qu'un écran
//! apparaît/disparaît ou que la vidéo change, on arrête la session et on en reconstruit
//! une neuve : plus simple et plus robuste que de patcher l'existante.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use wp_codec::{PlayerOptions, SharedSettings, VideoPlayer};
use wp_core::effects::WallpaperSettings;
use wp_core::fit::Span;
use wp_core::frame::{FrameSlot, SlotWait, VideoFrame};
use wp_core::performance::PauseReason;
use wp_core::threads::{Joined, STOP_TIMEOUT, join_within};
use wp_ffi::desktop::{DesktopHost, WallpaperWindow};
use wp_ffi::monitors::{self, Monitor, PixelRect};
use wp_render::{GpuContext, GradientRenderer, VideoRenderer};

use crate::audio::{AudioPlayer, SharedAudio};

/// Intervalle des statistiques dans les journaux.
const STATS_INTERVAL: Duration = Duration::from_secs(30);

/// Paramètres de rendu communs à toutes les sorties.
#[derive(Debug, Clone, Copy)]
pub struct RenderOptions {
    /// Cadence maximale (images/s) ; le Fifo limite déjà au rafraîchissement de l'écran.
    pub max_fps: u32,
}

/// Contenu affiché par un thread de rendu.
#[derive(Debug, Clone)]
enum Content {
    /// Dégradé animé (aucune vidéo choisie, ou vidéo illisible).
    Gradient,
    /// Images publiées par le décodeur, et la place de l'écran dans un panorama.
    Video(Arc<FrameSlot>, SharedSettings, Option<Span>),
}

/// Une sortie = un écran + sa fenêtre + son thread de rendu.
#[derive(Debug)]
struct Output {
    monitor: Monitor,
    window: Arc<WallpaperWindow>,
    control: Arc<OutputControl>,
    thread: Option<JoinHandle<()>>,
    /// Décodeur affiché (indice dans `players`), `None` pour le dégradé.
    player: Option<usize>,
    /// Raison de la pause en cours.
    paused: Option<PauseReason>,
    /// Fond propre à cet écran.
    own: bool,
}

/// Commandes et compteurs partagés avec un thread de rendu.
#[derive(Debug, Default)]
struct OutputControl {
    stop: AtomicBool,
    /// En pause : plus aucun rendu (Windows garde la dernière image affichée).
    paused: AtomicBool,
    /// Images présentées depuis le début (statistiques).
    frames: AtomicU64,
    /// Dessin ou présentation en cours (diagnostic d'un thread bloqué).
    drawing: AtomicBool,
}

/// État d'un écran pour les statistiques.
#[derive(Debug, Clone)]
pub struct OutputState {
    pub monitor: Monitor,
    pub frames: u64,
    pub paused: Option<PauseReason>,
    /// Fond propre à cet écran.
    pub own: bool,
}

/// Ensemble des surfaces actives.
#[derive(Debug)]
pub struct Session {
    /// Écrans choisis dans la configuration (vide = tous).
    screens: Vec<String>,
    /// Son de la vidéo (arrêté avant le décodeur vidéo).
    sound: Option<AudioPlayer>,
    host: DesktopHost,
    outputs: Vec<Output>,
    /// Un décodeur par fond utilisé (partagé par les écrans qui l'affichent) ; arrêtés
    /// après les rendus.
    players: Vec<VideoPlayer>,
    /// Fichier lu par chaque décodeur (même ordre que `players`).
    player_paths: Vec<PathBuf>,
}

/// Un fond : une vidéo (ou le dégradé) et ses réglages, partagés avec l'appli qui les
/// modifie en direct.
#[derive(Debug, Clone)]
pub struct Source {
    pub video: Option<PathBuf>,
    pub settings: SharedSettings,
}

/// Ce que la session doit afficher.
#[derive(Debug, Clone)]
pub struct Plan {
    /// Écrans qui affichent un fond (vide = tous).
    pub screens: Vec<String>,
    /// Fond commun.
    pub common: Source,
    /// Fonds propres à certains écrans (clé d'écran, fond).
    pub own: Vec<(String, Source)>,
    /// Fond commun étendu sur ses écrans (panorama).
    pub span: bool,
    /// Positions où reprendre chaque vidéo (sortie de veille profonde).
    pub resume: HashMap<PathBuf, f64>,
    /// Affichage zéro copie autorisé (désactivable pour comparer : `--sans-zero-copie`).
    pub zero_copy: bool,
    /// Fond commun désynchronisé : chaque écran le lit avec un décalage.
    pub desync: bool,
}

/// Indices des copies désynchronisées du fond commun (au-delà des fonds propres).
const DESYNC_BASE: usize = 1000;

/// Le fond d'indice `index` est-il le fond commun (ou une copie désynchronisée) ?
fn is_common(index: usize) -> bool {
    index == 0 || index >= DESYNC_BASE
}

impl Plan {
    /// 0 = fond commun, i + 1 = i-ème fond propre.
    fn source_index(&self, screen: &str) -> usize {
        self.own
            .iter()
            .position(|(key, _)| key == screen)
            .map_or(0, |i| i + 1)
    }

    fn source(&self, index: usize) -> &Source {
        match index {
            i if is_common(i) => &self.common,
            i => &self.own[i - 1].1,
        }
    }
}

/// Position de départ d'un décodeur : reprise après veille, et décalage régulier des
/// copies désynchronisées (k / n de la boucle).
fn start_position(
    plan: &Plan,
    source: &Source,
    path: &std::path::Path,
    index: usize,
    commons: usize,
) -> Option<f64> {
    let resume = plan.resume.get(path).copied();
    if index < DESYNC_BASE || commons == 0 {
        return resume;
    }
    let k = index - DESYNC_BASE;
    let settings = source
        .settings
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let duration = wp_codec::probe(path).map_or(0.0, |m| m.duration);
    let start = settings.trim_start;
    let end = settings.trim_end.unwrap_or(duration);
    let len = end - start;
    if len <= 0.5 {
        return resume;
    }
    #[allow(clippy::cast_precision_loss)]
    let offset = len * k as f64 / commons as f64;
    let base = resume.unwrap_or(start) - start;
    Some(start + (base + offset).rem_euclid(len))
}

/// Rectangle (x, y, largeur, hauteur) englobant des écrans.
fn bounding_box(rects: &[PixelRect]) -> (i32, i32, u32, u32) {
    let left = rects.iter().map(|r| r.x).min().unwrap_or(0);
    let top = rects.iter().map(|r| r.y).min().unwrap_or(0);
    let right = rects
        .iter()
        .map(|r| r.x + i32::try_from(r.width).unwrap_or(0))
        .max()
        .unwrap_or(0);
    let bottom = rects
        .iter()
        .map(|r| r.y + i32::try_from(r.height).unwrap_or(0))
        .max()
        .unwrap_or(0);
    (
        left,
        top,
        u32::try_from(right - left).unwrap_or(0),
        u32::try_from(bottom - top).unwrap_or(0),
    )
}

impl Session {
    /// Localise le bureau, ouvre les vidéos du plan (une par fond utilisé), crée une
    /// surface par écran et démarre les rendus. Une vidéo illisible n'empêche pas la
    /// session : on affiche alors le dégradé sur les écrans concernés.
    ///
    /// Doit être appelée sur le thread qui pompe les messages (propriétaire des fenêtres).
    pub fn start(
        gpu: &Arc<GpuContext>,
        options: RenderOptions,
        plan: &Plan,
        audio: &SharedAudio,
    ) -> anyhow::Result<Self> {
        let host = DesktopHost::locate().context("localisation du bureau")?;
        let all = monitors::enumerate().context("énumération des écrans")?;
        let monitors = select_screens(all, &plan.screens);
        tracing::info!(disposition = ?host.layout(), écrans = monitors.len(), fonds_propres = plan.own.len(), panorama = plan.span, "construction de la session");

        // Fond de chaque écran (0 = fond commun), puis un décodeur par fond utilisé.
        let mut assigned: Vec<usize> = monitors
            .iter()
            .map(|m| plan.source_index(&m.key()))
            .collect();
        // Désynchronisation : chaque écran du fond commun (sauf le premier) a sa copie.
        let commons = assigned.iter().filter(|i| **i == 0).count();
        if plan.desync && !plan.span && commons > 1 {
            let mut k = 0;
            for i in &mut assigned {
                if *i == 0 {
                    if k > 0 {
                        *i = DESYNC_BASE + k;
                    }
                    k += 1;
                }
            }
        }
        let mut players: Vec<(usize, VideoPlayer)> = Vec::new();
        let mut player_paths: Vec<PathBuf> = Vec::new();
        let mut used: Vec<usize> = assigned.clone();
        used.sort_unstable();
        used.dedup();
        for index in used {
            let source = plan.source(index);
            let Some(path) = source.video.as_deref() else {
                continue;
            };
            let options = PlayerOptions {
                start_at: start_position(plan, source, path, index, commons),
                // Zéro copie si le GPU sait l'afficher ; repli RAM automatique sinon.
                zero_copy: plan.zero_copy.then(|| gpu.zero_copy_flag()),
                ..PlayerOptions::default()
            };
            match VideoPlayer::open(path, options, Arc::clone(&source.settings)) {
                Ok(player) => {
                    player_paths.push(path.to_path_buf());
                    players.push((index, player));
                }
                Err(err) => {
                    tracing::error!(fichier = %path.display(), %err, "vidéo illisible, dégradé affiché");
                }
            }
        }
        let player_of = |index: usize| players.iter().position(|(i, _)| *i == index);
        let content_of = |index: usize| {
            players
                .iter()
                .find(|(i, _)| *i == index)
                .map_or(Content::Gradient, |(_, p)| {
                    Content::Video(p.slot(), Arc::clone(&plan.source(index).settings), None)
                })
        };

        // Panorama : rectangle englobant les écrans du fond commun.
        let span_canvas = if plan.span {
            let rects: Vec<_> = monitors
                .iter()
                .zip(&assigned)
                .filter(|(_, i)| is_common(**i))
                .map(|(m, _)| m.rect)
                .collect();
            (rects.len() > 1).then(|| bounding_box(&rects))
        } else {
            None
        };

        // Son : celui du fond de l'écran principal (sinon du premier fond vidéo).
        let primary_index = monitors
            .iter()
            .zip(&assigned)
            .find(|(m, _)| m.primary)
            .map(|(_, i)| *i);
        let sound_player = primary_index
            .and_then(|i| players.iter().find(|(j, _)| *j == i))
            .or_else(|| players.first());
        let sound = sound_player.and_then(|(i, p)| {
            let source = plan.source(*i);
            AudioPlayer::start(
                source.video.as_deref()?,
                p.info().duration,
                p.sync(),
                p.paused_flag(),
                Arc::clone(&source.settings),
                Arc::clone(audio),
            )
        });
        let output_players: Vec<Option<usize>> = assigned.iter().map(|i| player_of(*i)).collect();

        let contents: Vec<Content> = assigned.iter().map(|i| content_of(*i)).collect();
        let mut session = Self {
            sound,
            screens: plan.screens.clone(),
            host,
            outputs: Vec::with_capacity(monitors.len()),
            players: players.into_iter().map(|(_, p)| p).collect(),
            player_paths,
        };
        let monitors_empty = monitors.is_empty();
        for (index, (monitor, mut content)) in monitors.into_iter().zip(contents).enumerate() {
            if let (Content::Video(_, _, span), Some((x, y, w, h)), 0) =
                (&mut content, span_canvas, assigned[index])
            {
                *span = Some(Span {
                    canvas: (w, h),
                    offset: (
                        u32::try_from(monitor.rect.x - x).unwrap_or(0),
                        u32::try_from(monitor.rect.y - y).unwrap_or(0),
                    ),
                });
            }
            let window = match session.host.create_surface_window(monitor.rect) {
                Ok(w) => Arc::new(w),
                Err(err) => {
                    tracing::error!(écran = %monitor.device_name, %err, "surface non créée");
                    continue;
                }
            };
            let control = Arc::new(OutputControl::default());
            let thread = spawn_render_thread(
                Arc::clone(gpu),
                Arc::clone(&window),
                Arc::clone(&control),
                &monitor,
                index,
                options,
                content,
            )?;
            tracing::info!(
                écran = %monitor.device_name,
                nom = %monitor.name,
                principal = monitor.primary,
                fond = if is_common(assigned[index]) { "commun" } else { "propre" },
                x = monitor.rect.x,
                y = monitor.rect.y,
                largeur = monitor.rect.width,
                hauteur = monitor.rect.height,
                "surface créée"
            );
            session.outputs.push(Output {
                monitor,
                window,
                control,
                thread: Some(thread),
                player: output_players[index],
                paused: None,
                own: !is_common(assigned[index]),
            });
        }
        if session.outputs.is_empty() && !monitors_empty {
            anyhow::bail!("aucune surface n'a pu être créée");
        }
        if monitors_empty {
            tracing::info!(
                screens = ?plan.screens,
                "aucun des écrans choisis n'est branché : fond Windows partout"
            );
        }
        tracing::debug!("arbre du bureau :\n{}", session.host.describe());
        Ok(session)
    }

    /// Faux si Explorer a détruit nos fenêtres ou si un rendu s'est arrêté.
    pub fn is_healthy(&self) -> bool {
        self.host.is_alive()
            && self
                .outputs
                .iter()
                .all(|o| o.window.is_alive() && o.thread.as_ref().is_some_and(|t| !t.is_finished()))
            && self.layout_unchanged()
    }

    /// Vrai si les écrans sont toujours ceux de la session (mêmes noms, positions et
    /// tailles). Rattrape les changements de résolution non signalés : les écrans
    /// virtuels (36Screenlink) changent parfois de mode quelques secondes après leur
    /// branchement, sans nouveau `WM_DISPLAYCHANGE`.
    fn layout_unchanged(&self) -> bool {
        let Ok(current) = monitors::enumerate() else {
            return true;
        };
        let mut now: Vec<_> = select_screens(current, &self.screens)
            .iter()
            .map(|m| (m.device_name.clone(), m.rect))
            .collect();
        let mut then: Vec<_> = self
            .outputs
            .iter()
            .map(|o| (o.monitor.device_name.clone(), o.monitor.rect))
            .collect();
        now.sort_by(|a, b| a.0.cmp(&b.0));
        then.sort_by(|a, b| a.0.cmp(&b.0));
        let same = now == then;
        if !same {
            tracing::info!("disposition des écrans modifiée sans notification");
        }
        same
    }

    /// Applique la pause écran par écran (`decide` donne la raison, ou `None`). Un
    /// décodeur ne s'arrête que si **tous** ses écrans sont en pause. Renvoie les
    /// changements (écran, nouvel état) pour les journaux.
    pub fn apply_pauses(
        &mut self,
        decide: impl Fn(&Monitor) -> Option<PauseReason>,
    ) -> Vec<(String, Option<PauseReason>)> {
        let mut changes = Vec::new();
        for output in &mut self.outputs {
            let reason = decide(&output.monitor);
            if reason != output.paused {
                output.paused = reason;
                output
                    .control
                    .paused
                    .store(reason.is_some(), Ordering::Relaxed);
                changes.push((output.monitor.name.clone(), reason));
            }
        }
        for (index, player) in self.players.iter().enumerate() {
            let mut shown = self
                .outputs
                .iter()
                .filter(|o| o.player == Some(index))
                .peekable();
            let all_paused = shown.peek().is_some() && shown.all(|o| o.paused.is_some());
            player.set_paused(all_paused);
        }
        changes
    }

    /// État de chaque écran (statistiques).
    pub fn states(&self) -> Vec<OutputState> {
        self.outputs
            .iter()
            .map(|o| OutputState {
                monitor: o.monitor.clone(),
                frames: o.control.frames.load(Ordering::Relaxed),
                paused: o.paused,
                own: o.own,
            })
            .collect()
    }

    /// Vrai si la session affiche quelque chose et que tous ses écrans sont en pause.
    pub fn all_paused(&self) -> bool {
        !self.outputs.is_empty() && self.outputs.iter().all(|o| o.paused.is_some())
    }

    /// Position de chaque vidéo (pour reprendre au même endroit après une veille).
    pub fn positions(&self) -> HashMap<PathBuf, f64> {
        self.players
            .iter()
            .zip(&self.player_paths)
            .filter_map(|(p, path)| Some((path.clone(), p.position()?)))
            .collect()
    }

    /// Nombre de décodeurs vidéo actifs.
    pub fn decoders(&self) -> usize {
        self.players.len()
    }

    /// Arbre des fenêtres du bureau (diagnostic).
    pub fn describe(&self) -> String {
        self.host.describe()
    }

    /// Arrête proprement : rendus, puis décodeur, puis fenêtres, puis repeinture du bureau.
    pub fn stop(mut self) {
        for output in &self.outputs {
            output.control.stop.store(true, Ordering::Relaxed);
        }
        // Chaque thread a un délai pour s'arrêter : un thread bloqué dans le pilote
        // graphique (présentation pendant un jeu, par exemple) ne doit pas geler l'appli.
        for output in &mut self.outputs {
            let Some(thread) = output.thread.take() else {
                continue;
            };
            match join_within(thread, STOP_TIMEOUT) {
                Joined::Done => {}
                Joined::Panicked => {
                    tracing::error!(écran = %output.monitor.device_name, "le thread de rendu a paniqué");
                }
                Joined::Abandoned => {
                    tracing::error!(
                        écran = %output.monitor.device_name,
                        en_dessin = output.control.drawing.load(Ordering::Relaxed),
                        "thread de rendu bloqué : abandonné, sa fenêtre est cachée"
                    );
                    // L'image figée disparaît ; la fenêtre sera fermée quand le thread
                    // rendra sa référence (s'il la rend un jour).
                    output.window.hide();
                }
            }
        }
        self.sound = None;
        self.players.clear();
        // Les threads ont rendu leurs références : les fenêtres sont détruites ici,
        // sur le thread propriétaire.
        self.outputs.clear();
        self.host.repaint_desktop();
        tracing::info!("session arrêtée");
    }
}

fn spawn_render_thread(
    gpu: Arc<GpuContext>,
    window: Arc<WallpaperWindow>,
    control: Arc<OutputControl>,
    monitor: &Monitor,
    index: usize,
    options: RenderOptions,
    content: Content,
) -> anyhow::Result<JoinHandle<()>> {
    let name = monitor.device_name.trim_start_matches(r"\\.\").to_owned();
    std::thread::Builder::new()
        .name(format!("rendu-{name}"))
        .spawn(move || match content {
            Content::Gradient => gradient_loop(&gpu, window, &control, &name, index, options),
            Content::Video(slot, settings, span) => video_loop(
                &gpu, window, &control, &name, &slot, &settings, span, options,
            ),
        })
        .context("création du thread de rendu")
}

/// Compte les images présentées et les journalise périodiquement.
struct FrameStats {
    name: String,
    since: Instant,
    frames: u32,
}

impl FrameStats {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            since: Instant::now(),
            frames: 0,
        }
    }

    fn frame_presented(&mut self) {
        self.frames += 1;
        let elapsed = self.since.elapsed();
        if elapsed >= STATS_INTERVAL {
            let fps = f64::from(self.frames) / elapsed.as_secs_f64();
            tracing::info!(écran = %self.name, fps = format!("{fps:.1}"), "statistiques");
            self.frames = 0;
            self.since = Instant::now();
        }
    }
}

/// Plafonne la cadence : attend que l'intervalle minimal entre deux images soit écoulé.
struct Pacer {
    budget: Duration,
    next: Instant,
}

impl Pacer {
    fn new(max_fps: u32) -> Self {
        Self {
            budget: Duration::from_secs_f64(1.0 / f64::from(max_fps.max(1))),
            next: Instant::now(),
        }
    }

    fn wait(&mut self) {
        self.next += self.budget;
        let now = Instant::now();
        if self.next > now {
            std::thread::sleep(self.next - now);
        } else {
            self.next = now;
        }
    }
}

fn gradient_loop(
    gpu: &Arc<GpuContext>,
    window: Arc<WallpaperWindow>,
    control: &OutputControl,
    name: &str,
    index: usize,
    options: RenderOptions,
) {
    let size = window.size();
    #[allow(clippy::cast_precision_loss)] // quelques écrans au plus
    let seed = index as f32 * 2.3;
    let mut renderer = match GradientRenderer::new(Arc::clone(gpu), window, size, seed) {
        Ok(r) => r,
        Err(err) => {
            tracing::error!(écran = name, %err, "initialisation du rendu impossible");
            return;
        }
    };
    tracing::info!(écran = name, format = ?renderer.format(), "rendu du dégradé démarré");

    let start = Instant::now();
    let mut stats = FrameStats::new(name);
    let mut pacer = Pacer::new(options.max_fps);
    while !control.stop.load(Ordering::Relaxed) {
        if control.paused.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        control.drawing.store(true, Ordering::Relaxed);
        let drawn = renderer.render(start.elapsed().as_secs_f32());
        control.drawing.store(false, Ordering::Relaxed);
        if let Err(err) = drawn {
            tracing::warn!(écran = name, %err, "rendu interrompu");
            return;
        }
        stats.frame_presented();
        control.frames.fetch_add(1, Ordering::Relaxed);
        pacer.wait();
    }
}

#[allow(clippy::too_many_arguments)] // tout ce que possède un thread de rendu vidéo
fn video_loop(
    gpu: &Arc<GpuContext>,
    window: Arc<WallpaperWindow>,
    control: &OutputControl,
    name: &str,
    slot: &FrameSlot,
    settings: &SharedSettings,
    span: Option<Span>,
    options: RenderOptions,
) {
    let size = window.size();
    let mut renderer = match VideoRenderer::new(Arc::clone(gpu), window, size) {
        Ok(r) => r,
        Err(err) => {
            tracing::error!(écran = name, %err, "initialisation du rendu vidéo impossible");
            return;
        }
    };
    renderer.set_span(span);
    tracing::info!(écran = name, format = ?renderer.format(), panorama = span.is_some(), "rendu vidéo démarré");

    // On ne redessine que lorsqu'une nouvelle image arrive : une vidéo à 30 i/s coûte
    // 30 présentations par seconde, pas 60. Windows garde la dernière image affichée.
    let mut stats = FrameStats::new(name);
    let mut pacer = Pacer::new(options.max_fps);
    let mut last_seq = 0;
    // Dernière image dessinée et ses réglages : une image fixe (ou une vidéo en pause)
    // est redessinée quand l'éditeur change un réglage.
    let mut last: Option<(Arc<VideoFrame>, WallpaperSettings)> = None;
    while !control.stop.load(Ordering::Relaxed) {
        // En pause : aucun rendu ; à la reprise, l'image la plus récente est dessinée.
        if control.paused.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        let read_look = || {
            settings
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        };
        match slot.wait_newer(last_seq, Duration::from_millis(100)) {
            SlotWait::Frame(frame, seq) => {
                last_seq = seq;
                // Réglages relus à chaque image : l'éditeur agit en direct.
                let look = read_look();
                last = Some((Arc::clone(&frame), look.clone()));
                let loop_frame = if frame.fade > 0.0 {
                    slot.loop_frame()
                } else {
                    None
                };
                control.drawing.store(true, Ordering::Relaxed);
                let drawn = renderer.draw(&frame, loop_frame.as_ref(), &look);
                control.drawing.store(false, Ordering::Relaxed);
                if let Err(err) = drawn {
                    tracing::warn!(écran = name, %err, "rendu interrompu");
                    return;
                }
                stats.frame_presented();
                control.frames.fetch_add(1, Ordering::Relaxed);
                pacer.wait();
            }
            // Pas de nouvelle image (image fixe, décodeur arrêté…) : redessin si un
            // réglage a changé. Décodeur arrêté : la dernière image reste affichée.
            wait @ (SlotWait::Timeout | SlotWait::Closed) => {
                let look = read_look();
                if let Some((frame, drawn)) = last.as_mut()
                    && *drawn != look
                {
                    control.drawing.store(true, Ordering::Relaxed);
                    let result = renderer.draw(frame, None, &look);
                    control.drawing.store(false, Ordering::Relaxed);
                    if let Err(err) = result {
                        tracing::warn!(écran = name, %err, "rendu interrompu");
                        return;
                    }
                    *drawn = look;
                }
                if matches!(wait, SlotWait::Closed) {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
}

/// Garde les écrans choisis (`screens` vide = tous).
fn select_screens(monitors: Vec<Monitor>, screens: &[String]) -> Vec<Monitor> {
    if screens.is_empty() {
        return monitors;
    }
    monitors
        .into_iter()
        .filter(|m| screens.contains(&m.key()))
        .collect()
}
