//! Lecture en boucle d'une vidéo sur un thread dédié.
//!
//! Réglages de lecture pris en compte **en direct** (lus à chaque image, sans rouvrir la
//! vidéo) : début et fin de boucle, vitesse, fondu de boucle. Un changement du début de
//! boucle fait repartir immédiatement à ce point (retour visuel instantané dans l'éditeur).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once, PoisonError, RwLock, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ffmpeg_next as ffmpeg;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::software::scaling;

use wp_core::effects::WallpaperSettings;
use wp_core::frame::{ColorInfo, ColorMatrix, FrameSlot, GpuFrame, VideoFrame};
use wp_core::threads::{Joined, STOP_TIMEOUT, join_within};

use crate::audio::{PlaybackSync, SyncPoint};
use crate::{CodecError, VideoInfo, hw};

/// Nombre maximal d'images NV12 recyclées (évite toute allocation en régime établi).
const POOL_SIZE: usize = 4;
/// Retard au-delà duquel on recale l'horloge au lieu d'enchaîner les images en rafale.
const MAX_LATE: Duration = Duration::from_millis(250);
/// Granularité des attentes, pour réagir vite à une demande d'arrêt.
const SLEEP_SLICE: Duration = Duration::from_millis(50);
/// Unités de temps globales d'FFmpeg (µs).
const AV_TIME_BASE: f64 = 1_000_000.0;
/// Intervalle minimal entre deux images publiées (s) : au-delà de ~75 i/s, inutile.
const MIN_PUBLISH_INTERVAL: f64 = 1.0 / 75.0;

/// Réglages partagés entre l'appli (qui les modifie) et le décodeur (qui les lit).
pub type SharedSettings = Arc<RwLock<WallpaperSettings>>;

/// Options de lecture.
#[derive(Debug, Clone)]
pub struct PlayerOptions {
    /// Tenter le décodage matériel D3D11VA.
    pub hardware: bool,
    /// Reprendre à ce temps média (s) au lieu du début de boucle (sortie de veille).
    pub start_at: Option<f64>,
    /// Affichage zéro copie (images laissées dans la carte graphique) : autorisé tant
    /// que ce drapeau vaut vrai. `None` : copie par la RAM.
    pub zero_copy: Option<Arc<AtomicBool>>,
}

impl Default for PlayerOptions {
    fn default() -> Self {
        Self {
            hardware: true,
            start_at: None,
            zero_copy: None,
        }
    }
}

/// Lecteur vidéo en boucle. S'arrête (et libère le décodeur) à sa destruction.
#[derive(Debug)]
pub struct VideoPlayer {
    slot: Arc<FrameSlot>,
    /// Pause : le décodeur attend sans avancer, puis reprend là où il en était.
    paused: Arc<AtomicBool>,
    sync: Arc<PlaybackSync>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    info: VideoInfo,
}

impl VideoPlayer {
    /// Ouvre `path` et démarre la lecture avec les réglages `settings` (lus en continu).
    /// Renvoie une erreur si le fichier n'est pas lisible ; les erreurs survenant plus
    /// tard arrêtent la lecture (journalisées).
    pub fn open(
        path: &Path,
        options: PlayerOptions,
        settings: SharedSettings,
    ) -> Result<Self, CodecError> {
        init_ffmpeg();
        let slot = Arc::new(FrameSlot::default());
        let sync = Arc::new(PlaybackSync::default());
        let paused = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);

        let thread = {
            let (slot, stop, path) = (Arc::clone(&slot), Arc::clone(&stop), path.to_path_buf());
            let sync = Arc::clone(&sync);
            let paused = Arc::clone(&paused);
            std::thread::Builder::new()
                .name("decodeur-video".into())
                .spawn(move || {
                    match Decoder::open(&path, options) {
                        Ok(decoder) => {
                            let _ = ready_tx.send(Ok(decoder.info.clone()));
                            decoder.run(&slot, &sync, &stop, &settings, paused);
                        }
                        Err(err) => {
                            let _ = ready_tx.send(Err(err));
                        }
                    }
                    slot.close();
                })?
        };

        let info = ready_rx.recv().map_err(|_| CodecError::ThreadDied)??;
        tracing::info!(
            fichier = %path.display(),
            largeur = info.width,
            hauteur = info.height,
            fps = format!("{:.2}", info.fps),
            codec = %info.codec,
            materiel = info.hardware,
            "vidéo ouverte"
        );
        Ok(Self {
            slot,
            paused,
            sync,
            stop,
            thread: Some(thread),
            info,
        })
    }

    /// Slot où sont publiées les images décodées.
    pub fn slot(&self) -> Arc<FrameSlot> {
        Arc::clone(&self.slot)
    }

    /// Met en pause ou relance la lecture (sans perdre la position).
    pub fn set_paused(&self, paused: bool) {
        if self.paused.swap(paused, Ordering::Relaxed) && !paused {
            // Reprise immédiate, sans attendre la fin du petit somme du décodeur.
            if let Some(thread) = &self.thread {
                thread.thread().unpark();
            }
        }
    }

    /// Temps média de la dernière image affichée (pour reprendre après une veille).
    pub fn position(&self) -> Option<f64> {
        self.sync.get().map(|p| p.media)
    }

    /// Indicateur de pause, partagé avec le son.
    pub fn paused_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.paused)
    }

    /// Point de synchronisation publié à chaque image (pour caler le son).
    pub fn sync(&self) -> Arc<PlaybackSync> {
        Arc::clone(&self.sync)
    }

    /// Informations sur la vidéo.
    pub fn info(&self) -> &VideoInfo {
        &self.info
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            match join_within(thread, STOP_TIMEOUT) {
                Joined::Done => {}
                Joined::Panicked => tracing::error!("le thread décodeur a paniqué"),
                // Bloqué dans FFmpeg ou le pilote : abandonné pour ne pas geler l'appli.
                Joined::Abandoned => tracing::error!(
                    codec = %self.info.codec,
                    materiel = self.info.hardware,
                    "thread décodeur bloqué : abandonné"
                ),
            }
        }
    }
}

pub(crate) fn init_ffmpeg() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        if let Err(err) = ffmpeg::init() {
            tracing::error!(%err, "initialisation FFmpeg");
        }
        // FFmpeg écrit sinon sur stderr ; nos propres logs suffisent.
        ffmpeg::util::log::set_level(ffmpeg::util::log::Level::Error);
    });
}

/// Ce que le décodeur doit faire après une image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    Continue,
    /// Fin de boucle atteinte (ou début de boucle modifié) : revenir au début.
    Loop,
    Stop,
}

/// État du décodeur, vivant uniquement sur le thread décodeur.
struct Decoder {
    path: PathBuf,
    input: ffmpeg::format::context::Input,
    decoder: ffmpeg::decoder::Video,
    stream_index: usize,
    /// Secondes par unité d'horodatage du flux.
    time_base: f64,
    frame_duration: f64,
    /// Durée du fichier (s), 0 si inconnue.
    duration: f64,
    info: VideoInfo,
    options: PlayerOptions,
    /// Horodatage (s) du début du flux : origine du temps média, même si la lecture
    /// commence après un repositionnement.
    start_pts: Option<f64>,
    _hw: Option<hw::HwDevice>,
}

impl Decoder {
    fn open(path: &Path, options: PlayerOptions) -> Result<Self, CodecError> {
        let input = ffmpeg::format::input(path)?;
        let stream = input
            .streams()
            .best(ffmpeg::media::Type::Video)
            .ok_or(CodecError::NoVideoStream)?;
        let stream_index = stream.index();
        let time_base = rational(stream.time_base()).unwrap_or(1.0 / 90_000.0);
        // AV_NOPTS_VALUE (i64::MIN) : début inconnu, on prendra la première image.
        #[allow(clippy::cast_precision_loss)]
        let start_pts =
            (stream.start_time() != i64::MIN).then(|| stream.start_time() as f64 * time_base);
        let fps = rational(stream.avg_frame_rate()).unwrap_or(0.0);
        let parameters = stream.parameters();
        let codec = format!("{:?}", parameters.id());
        #[allow(clippy::cast_precision_loss)] // durées < 2^53 µs
        let duration = (input.duration().max(0) as f64) / AV_TIME_BASE;

        // Décodage matériel seulement pour les codecs vidéo qui en profitent (pas pour
        // les GIF ni les images, décodés en logiciel).
        let hw_codec = {
            use ffmpeg::codec::Id;
            matches!(
                parameters.id(),
                Id::H264 | Id::HEVC | Id::VP9 | Id::AV1 | Id::MPEG2VIDEO | Id::VC1 | Id::WMV3
            )
        };
        let mut context = ffmpeg::codec::Context::from_parameters(parameters)?;
        let hw = if options.hardware && hw_codec {
            hw::attach_d3d11va(&mut context)
        } else {
            None
        };
        if hw.is_none() {
            // Décodage logiciel : un thread par cœur, par images.
            let mut threading = ffmpeg::codec::threading::Config::default();
            threading.kind = ffmpeg::codec::threading::Type::Frame;
            threading.count = 0;
            context.set_threading(threading);
        }
        let decoder = context.decoder().video()?;
        let (width, height) = (decoder.width(), decoder.height());
        if width == 0 || height == 0 {
            return Err(CodecError::InvalidSize(width, height));
        }

        Ok(Self {
            path: path.to_path_buf(),
            input,
            decoder,
            stream_index,
            time_base,
            frame_duration: if fps > 0.0 { 1.0 / fps } else { 1.0 / 30.0 },
            duration,
            options,
            start_pts,
            info: VideoInfo {
                width,
                height,
                fps,
                codec,
                hardware: hw.is_some(),
                duration,
            },
            _hw: hw,
        })
    }

    /// Se place au début de boucle `start` (s). Le décodeur repart de l'image clé
    /// précédente ; les images antérieures à `start` sont ensuite écartées.
    fn seek(&mut self, start: f64) -> Result<(), CodecError> {
        #[allow(clippy::cast_possible_truncation)] // secondes → µs, bien en deçà de i64
        let target = (start.max(0.0) * AV_TIME_BASE) as i64;
        self.input.seek(target, ..target)?;
        self.decoder.flush();
        Ok(())
    }

    /// Boucle de lecture : démultiplexe, décode, convertit en NV12, attend l'horaire de
    /// l'image, publie. Repart au début de boucle à la fin (du fichier ou de la boucle).
    ///
    /// Si la boucle ne commence pas au début du fichier, un second décodeur ([`Standby`])
    /// se positionne au début de boucle pendant les temps morts : au tour suivant, les
    /// deux décodeurs échangent leurs rôles, sans le gel dû au redécodage depuis l'image
    /// clé précédente (jusqu'à plusieurs secondes de vidéo sur certains fichiers).
    fn run(
        mut self,
        slot: &FrameSlot,
        sync: &PlaybackSync,
        stop: &AtomicBool,
        settings: &SharedSettings,
        paused: Arc<AtomicBool>,
    ) {
        let mut ctx = FrameContext::new(self.time_base, self.frame_duration, self.duration);
        ctx.clock.paused = paused;
        ctx.first_pts = self.start_pts;
        ctx.zero_copy = self.options.zero_copy.clone();
        let mut resume_at = self.options.start_at;
        let mut standby: Option<Standby> = None;
        let mut primed: Option<ffmpeg::frame::Video> = None;
        let mut loops = 0u64;
        loop {
            let s = read_settings(settings);
            let start = s.trim_start;
            ctx.begin_pass(start);
            // Sortie de veille : on repart où l'on était (si c'est dans la boucle).
            let end = s.trim_end.unwrap_or(self.duration);
            let resume = resume_at
                .take()
                .filter(|t| *t > start + 0.05 && (end <= start || *t < end - 0.05));
            ctx.skip_until = resume.unwrap_or(0.0);
            let seek_to = resume.unwrap_or(start);
            let mut flow = Flow::Continue;
            if let Some(frame) = primed.take() {
                // Décodeur préparé : sa première image est déjà là, il continue derrière.
                ctx.decoded = frame;
                match ctx.publish_current(slot, sync, stop, &s, &mut standby) {
                    Ok(f) => flow = f,
                    Err(err) => {
                        tracing::error!(%err, "conversion d'image impossible, arrêt");
                        return;
                    }
                }
            } else if (seek_to > 0.0 || loops > 0)
                && let Err(err) = self.seek(seek_to)
            {
                tracing::error!(%err, "retour au début de boucle impossible, arrêt");
                return;
            }
            if start > 0.0 && standby.is_none() {
                standby = Decoder::open(&self.path, self.options.clone())
                    .ok()
                    .map(Standby::new);
            }
            if flow == Flow::Continue {
                for (stream, packet) in self.input.packets() {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    if stream.index() != self.stream_index {
                        continue;
                    }
                    if let Err(err) = self.decoder.send_packet(&packet) {
                        tracing::debug!(%err, "paquet ignoré");
                        continue;
                    }
                    flow = ctx.drain(&mut self.decoder, slot, sync, stop, settings, &mut standby);
                    if flow != Flow::Continue {
                        break;
                    }
                }
            }
            // Fin de fichier : vider le décodeur (images encore en attente).
            if flow == Flow::Continue && self.decoder.send_eof().is_ok() {
                flow = ctx.drain(&mut self.decoder, slot, sync, stop, settings, &mut standby);
            }
            if flow == Flow::Stop {
                return;
            }
            if ctx.frames_in_pass == 0 && flow == Flow::Continue {
                tracing::error!(fichier = %self.path.display(), "aucune image décodable, arrêt");
                return;
            }
            // Image fixe (PNG, JPEG…) : une seule image, publiée une fois. Inutile de la
            // redécoder en boucle ; le rendu la redessine si un réglage change.
            if loops == 0 && ctx.frames_in_pass == 1 && flow == Flow::Continue {
                tracing::info!(fichier = %self.path.display(), "image fixe");
                while !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(50));
                }
                return;
            }
            // Échange avec le décodeur préparé, s'il l'est pour ce début de boucle.
            let next_start = read_settings(settings).trim_start;
            if let Some(ready) = standby.as_mut().and_then(|sb| sb.take_if_ready(next_start)) {
                if let Some(sb) = standby.as_mut() {
                    std::mem::swap(&mut self, &mut sb.decoder);
                }
                primed = Some(ready);
            }
            ctx.next_loop();
            loops += 1;
            tracing::debug!(
                boucle = loops,
                prepare = primed.is_some(),
                "retour au début de boucle"
            );
        }
    }
}

/// Second décodeur qui se positionne au début de boucle pendant que le premier joue.
struct Standby {
    decoder: Decoder,
    /// Début de boucle préparé ; `NaN` : rien de préparé.
    target: f64,
    sought: bool,
    primed: Option<ffmpeg::frame::Video>,
    /// Début de boucle impossible à atteindre (au-delà de la fin) : on n'insiste pas.
    failed: bool,
}

impl Standby {
    fn new(decoder: Decoder) -> Self {
        Self {
            decoder,
            target: f64::NAN,
            sought: false,
            primed: None,
            failed: false,
        }
    }

    /// Avance d'un paquet vers `target`. Renvoie `true` s'il a travaillé (et peut encore
    /// le faire), `false` s'il est prêt ou bloqué.
    fn step(&mut self, target: f64, first_pts: Option<f64>) -> bool {
        if (target - self.target).abs() > 1e-3 || self.target.is_nan() {
            self.target = target;
            self.sought = false;
            self.primed = None;
            self.failed = false;
        }
        let Some(first) = first_pts else { return false };
        if self.primed.is_some() || self.failed {
            return false;
        }
        if !self.sought {
            self.failed = self.decoder.seek(target).is_err();
            self.sought = true;
            return !self.failed;
        }
        let Decoder {
            input,
            decoder,
            stream_index,
            time_base,
            frame_duration,
            ..
        } = &mut self.decoder;
        let packet = input
            .packets()
            .find(|(stream, _)| stream.index() == *stream_index);
        let Some((_, packet)) = packet else {
            self.failed = true;
            return false;
        };
        if decoder.send_packet(&packet).is_err() {
            return true;
        }
        let mut frame = ffmpeg::frame::Video::empty();
        while decoder.receive_frame(&mut frame).is_ok() {
            #[allow(clippy::cast_precision_loss)] // horodatages < 2^53
            let media = frame.timestamp().map_or(0.0, |t| t as f64 * *time_base) - first;
            if media + *frame_duration / 2.0 >= target {
                self.primed = Some(frame);
                return false;
            }
        }
        true
    }

    /// Image de début de boucle, si le décodeur est prêt pour `target`.
    fn take_if_ready(&mut self, target: f64) -> Option<ffmpeg::frame::Video> {
        if (target - self.target).abs() > 1e-3 {
            return None;
        }
        let frame = self.primed.take()?;
        // Après l'échange, ce décodeur (l'ancien actif) devra se repositionner.
        self.target = f64::NAN;
        Some(frame)
    }
}

/// Copie des réglages (verrou tenu le moins longtemps possible).
fn read_settings(settings: &SharedSettings) -> WallpaperSettings {
    settings
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Tout ce qui sert à transformer les images décodées en `VideoFrame` publiées.
struct FrameContext {
    decoded: ffmpeg::frame::Video,
    downloaded: ffmpeg::frame::Video,
    converted: ffmpeg::frame::Video,
    scaler: Option<(Pixel, u32, u32, scaling::Context)>,
    pool: Vec<Arc<VideoFrame>>,
    clock: Clock,
    time_base: f64,
    frame_duration: f64,
    duration: f64,
    /// Horodatage (s) de la toute première image : origine du temps « média ».
    first_pts: Option<f64>,
    /// Images antérieures à ce temps média écartées (reprise après la veille).
    skip_until: f64,
    /// Début de boucle de la passe en cours (s).
    pass_start: f64,
    /// Segment de vitesse constante : (temps média, temps de présentation) à son début.
    segment: Option<(f64, f64)>,
    /// Vitesse du segment en cours.
    speed: f64,
    /// Temps de présentation (s) de la dernière image publiée.
    last_time: f64,
    /// Temps média (s) de la dernière image publiée.
    last_media: f64,
    /// Temps de présentation de la dernière image réellement publiée.
    last_published: Option<f64>,
    frames_in_pass: u64,
    loop_frame_done: bool,
    logged_format: bool,
    /// Autorisation du zéro copie, retirée par le rendu s'il ne sait pas l'afficher.
    zero_copy: Option<Arc<AtomicBool>>,
    /// Réserve de textures partagées (zéro copie).
    share: Option<crate::share::ShareRing>,
    share_failed: bool,
}

impl FrameContext {
    fn new(time_base: f64, frame_duration: f64, duration: f64) -> Self {
        Self {
            decoded: ffmpeg::frame::Video::empty(),
            downloaded: ffmpeg::frame::Video::empty(),
            converted: ffmpeg::frame::Video::empty(),
            scaler: None,
            pool: Vec::with_capacity(POOL_SIZE),
            clock: Clock::default(),
            time_base,
            frame_duration,
            duration,
            first_pts: None,
            skip_until: 0.0,
            pass_start: 0.0,
            segment: None,
            speed: 1.0,
            last_time: 0.0,
            last_media: 0.0,
            last_published: None,
            frames_in_pass: 0,
            loop_frame_done: false,
            logged_format: false,
            zero_copy: None,
            share: None,
            share_failed: false,
        }
    }

    fn zero_copy_allowed(&self) -> bool {
        !self.share_failed
            && self
                .zero_copy
                .as_ref()
                .is_some_and(|f| f.load(Ordering::Relaxed))
    }

    /// Copie l'image matérielle courante dans la réserve partagée (créée au besoin).
    fn share_copy(&mut self) -> Result<GpuFrame, CodecError> {
        let size = (self.decoded.width() & !1, self.decoded.height() & !1);
        if self.share.as_ref().is_none_or(|r| r.size() != size) {
            self.share = Some(crate::share::ShareRing::new(&self.decoded)?);
            tracing::info!(
                largeur = size.0,
                hauteur = size.1,
                "affichage zéro copie actif"
            );
        }
        match self.share.as_mut() {
            Some(ring) => ring.copy(&self.decoded),
            None => Err(CodecError::Hardware("réserve partagée")),
        }
    }

    fn begin_pass(&mut self, start: f64) {
        self.pass_start = start;
        self.frames_in_pass = 0;
        self.loop_frame_done = false;
    }

    /// Enchaîne la passe suivante juste après la dernière image publiée.
    fn next_loop(&mut self) {
        if self.frames_in_pass > 0 {
            self.segment = None; // recalé sur la première image de la passe suivante
        }
    }

    /// Récupère toutes les images prêtes.
    fn drain(
        &mut self,
        decoder: &mut ffmpeg::decoder::Video,
        slot: &FrameSlot,
        sync: &PlaybackSync,
        stop: &AtomicBool,
        settings: &SharedSettings,
        standby: &mut Option<Standby>,
    ) -> Flow {
        while decoder.receive_frame(&mut self.decoded).is_ok() {
            if stop.load(Ordering::Relaxed) {
                return Flow::Stop;
            }
            match self.publish_current(slot, sync, stop, &read_settings(settings), standby) {
                Ok(Flow::Continue) => {}
                Ok(flow) => return flow,
                Err(err) => {
                    tracing::error!(%err, "conversion d'image impossible, arrêt");
                    return Flow::Stop;
                }
            }
        }
        Flow::Continue
    }

    fn publish_current(
        &mut self,
        slot: &FrameSlot,
        sync: &PlaybackSync,
        stop: &AtomicBool,
        s: &WallpaperSettings,
        standby: &mut Option<Standby>,
    ) -> Result<Flow, CodecError> {
        // Temps média de l'image, mesuré depuis le début du fichier.
        #[allow(clippy::cast_precision_loss)] // horodatages < 2^53
        let pts = self.decoded.timestamp().map(|t| t as f64 * self.time_base);
        let media = match pts {
            Some(pts) => pts - *self.first_pts.get_or_insert(pts),
            None => self.last_media + self.frame_duration,
        };

        // Début de boucle déplacé dans l'éditeur : on y repart tout de suite.
        if (s.trim_start - self.pass_start).abs() > 1e-3 {
            return Ok(Flow::Loop);
        }
        // Images entre l'image clé et le début de boucle : décodées mais pas affichées.
        if media + self.frame_duration / 2.0 < s.trim_start.max(self.skip_until) {
            return Ok(Flow::Continue);
        }
        let end = s.trim_end.unwrap_or(self.duration);
        if end > s.trim_start && media >= end {
            return Ok(Flow::Loop);
        }

        // Horaire de présentation : segments à vitesse constante, enchaînés sans à-coup
        // quand la vitesse change ou que la boucle repart.
        let speed = f64::from(s.speed).max(0.1);
        let next_slot = self.last_time + self.frame_duration / self.speed;
        let (seg_media, seg_time) = match self.segment {
            Some(seg) if (speed - self.speed).abs() < 1e-6 && media >= seg.0 => seg,
            _ => {
                let start = if self.frames_in_pass == 0 && self.last_time == 0.0 {
                    0.0
                } else {
                    next_slot
                };
                self.speed = speed;
                self.segment = Some((media, start));
                (media, start)
            }
        };
        let time = seg_time + (media - seg_media) / speed;
        self.last_time = time;
        self.last_media = media;
        self.frames_in_pass += 1;

        // Lecture accélérée : au-delà de ~75 images/s, une image sur deux ne serait jamais
        // vue. On la décode (pour garder la chronologie) sans la rapatrier en mémoire, ce
        // qui double la vitesse atteignable.
        if self
            .last_published
            .is_some_and(|t| time - t < MIN_PUBLISH_INTERVAL)
        {
            return Ok(Flow::Continue);
        }

        let color = color_info(&self.decoded);
        let hardware = hw::is_hw_frame(&self.decoded);
        let fade_len = f64::from(s.loop_fade);
        #[allow(clippy::cast_possible_truncation)] // valeur bornée à [0, 1]
        let fade = if fade_len > 0.0 && end > s.trim_start {
            ((media - (end - fade_len)) / fade_len).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };

        // Zéro copie : l'image reste dans la carte graphique.
        // Le zéro copie partage des textures NV12 (8 bits) : pas pour le 10 bits (HDR).
        let gpu = if hardware && self.zero_copy_allowed() && crate::share::is_nv12(&self.decoded) {
            match self.share_copy() {
                Ok(gpu) => Some(gpu),
                Err(err) => {
                    tracing::warn!(%err, "affichage zéro copie indisponible, retour à la copie par la RAM");
                    self.share_failed = true;
                    None
                }
            }
        } else {
            None
        };
        // Une image en RAM n'est nécessaire que sans zéro copie, ou pour l'image de boucle.
        let need_loop_frame = !self.loop_frame_done;
        let need_cpu = gpu.is_none() || (fade_len > 0.0 && need_loop_frame);

        if need_cpu {
            if hardware {
                hw::download(&self.decoded, &mut self.downloaded)?;
            }
            let source = if hardware {
                &self.downloaded
            } else {
                &self.decoded
            };
            if source.format() != Pixel::NV12 {
                let (format, w, h) = (source.format(), source.width(), source.height());
                let reuse = matches!(&self.scaler, Some((f, sw, sh, _)) if *f == format && *sw == w && *sh == h);
                if !reuse {
                    let ctx = scaling::Context::get(
                        format,
                        w,
                        h,
                        Pixel::NV12,
                        w,
                        h,
                        scaling::Flags::BILINEAR,
                    )?;
                    self.scaler = Some((format, w, h, ctx));
                }
            }
        }
        if !self.logged_format {
            tracing::info!(
                materiel = hardware,
                zero_copie = gpu.is_some(),
                "premier format d'image"
            );
            self.logged_format = true;
        }
        let nv12: Option<&ffmpeg::frame::Video> = if need_cpu {
            let source = if hardware {
                &self.downloaded
            } else {
                &self.decoded
            };
            if source.format() == Pixel::NV12 {
                Some(source)
            } else {
                if let Some((_, _, _, scaler)) = self.scaler.as_mut() {
                    scaler.run(source, &mut self.converted)?;
                }
                Some(&self.converted)
            }
        } else {
            None
        };

        // Fondu de boucle : la première image de chaque passe sert de cible au fondu.
        if fade_len > 0.0 && need_loop_frame {
            if let Some(nv12) = nv12 {
                let mut first = VideoFrame::empty();
                fill_frame(&mut first, nv12, color, 0.0);
                slot.set_loop_frame(Some(Arc::new(first)));
            }
            self.loop_frame_done = true;
        } else if fade_len <= 0.0 && need_loop_frame {
            slot.set_loop_frame(None);
            self.loop_frame_done = true;
        }

        let mut out = take_buffer(&mut self.pool);
        let fill = |buf: &mut VideoFrame| match (gpu, nv12) {
            (Some(g), _) => {
                buf.width = self.decoded.width().min(g.width);
                buf.height = self.decoded.height().min(g.height);
                buf.y.clear();
                buf.uv.clear();
                buf.y_stride = 0;
                buf.uv_stride = 0;
                buf.color = color;
                buf.fade = fade;
                buf.gpu = Some(g);
            }
            (None, Some(nv12)) => {
                fill_frame(buf, nv12, color, fade);
                buf.gpu = None;
            }
            (None, None) => {}
        };
        if let Some(buf) = Arc::get_mut(&mut out) {
            fill(buf);
        } else {
            let mut fresh = VideoFrame::empty();
            fill(&mut fresh);
            out = Arc::new(fresh);
        }

        // Les temps morts servent à préparer la boucle suivante.
        let (target, first) = (s.trim_start, self.first_pts);
        let mut idle = || standby.as_mut().is_some_and(|sb| sb.step(target, first));
        if !self.clock.wait_until(time, stop, &mut idle) {
            return Ok(Flow::Stop);
        }
        self.last_published = Some(time);
        if self.pool.len() < POOL_SIZE {
            self.pool.push(Arc::clone(&out));
        }
        slot.publish(out);
        sync.set(SyncPoint {
            at: Instant::now(),
            media,
            origin: self.first_pts.unwrap_or(0.0),
            speed,
        });
        Ok(Flow::Continue)
    }
}

/// Reprend un tampon du pool qu'aucun rendu ne tient plus, ou en crée un.
fn take_buffer(pool: &mut Vec<Arc<VideoFrame>>) -> Arc<VideoFrame> {
    match pool.iter().position(|f| Arc::strong_count(f) == 1) {
        Some(index) => pool.swap_remove(index),
        None => Arc::new(VideoFrame::empty()),
    }
}

/// Copie une image NV12 FFmpeg dans un tampon réutilisable (pas de réallocation en régime établi).
fn fill_frame(dst: &mut VideoFrame, src: &ffmpeg::frame::Video, color: ColorInfo, fade: f32) {
    dst.width = src.width();
    dst.height = src.height();
    dst.y_stride = src.stride(0);
    dst.uv_stride = src.stride(1);
    dst.y.clear();
    dst.y.extend_from_slice(src.data(0));
    dst.uv.clear();
    dst.uv.extend_from_slice(src.data(1));
    dst.color = color;
    dst.fade = fade;
}

fn color_info(frame: &ffmpeg::frame::Video) -> ColorInfo {
    use ffmpeg::color::{Range, Space};
    let matrix = match frame.color_space() {
        Space::BT709 => ColorMatrix::Bt709,
        Space::BT470BG | Space::SMPTE170M | Space::FCC => ColorMatrix::Bt601,
        Space::BT2020NCL | Space::BT2020CL => ColorMatrix::Bt2020,
        // Non précisé : convention usuelle selon la définition.
        _ if frame.height() >= 720 => ColorMatrix::Bt709,
        _ => ColorMatrix::Bt601,
    };
    ColorInfo {
        matrix,
        full_range: frame.color_range() == Range::JPEG,
        pq: frame.color_transfer_characteristic()
            == ffmpeg::color::TransferCharacteristic::SMPTE2084,
    }
}

fn rational(r: ffmpeg::Rational) -> Option<f64> {
    (r.numerator() > 0 && r.denominator() > 0)
        .then(|| f64::from(r.numerator()) / f64::from(r.denominator()))
}

/// Horloge de présentation : ancre l'horodatage 0 sur un instant réel.
#[derive(Debug, Default)]
struct Clock {
    origin: Option<Instant>,
    /// Pause demandée : l'horloge s'arrête (son origine recule d'autant à la reprise).
    paused: Arc<AtomicBool>,
}

impl Clock {
    /// Attend l'instant où l'image d'horodatage `time` (s) doit s'afficher.
    /// Renvoie `false` si un arrêt est demandé pendant l'attente.
    /// `idle` est appelé tant qu'il reste du temps ; il renvoie `false` quand il n'a plus
    /// rien à faire (on dort alors normalement).
    fn wait_until(&mut self, time: f64, stop: &AtomicBool, idle: &mut dyn FnMut() -> bool) -> bool {
        let offset = Duration::from_secs_f64(time.max(0.0));
        let mut origin = *self.origin.get_or_insert_with(Instant::now);
        loop {
            if stop.load(Ordering::Relaxed) {
                return false;
            }
            if self.paused.load(Ordering::Relaxed) {
                let since = Instant::now();
                while self.paused.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
                    // Réveillé par `VideoPlayer::set_paused` ; le délai sert à voir l'arrêt.
                    std::thread::park_timeout(Duration::from_millis(100));
                }
                // Le temps passé en pause ne compte pas : reprise sans saut.
                origin += since.elapsed();
                self.origin = Some(origin);
                continue;
            }
            let target = origin + offset;
            let now = Instant::now();
            if now >= target {
                if now - target > MAX_LATE {
                    // Trop en retard (machine chargée, mise en veille) : on recale l'horloge.
                    self.origin = now.checked_sub(offset);
                }
                return true;
            }
            if !idle() {
                std::thread::sleep((target - now).min(SLEEP_SLICE));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rational_rejects_zero() {
        assert_eq!(rational(ffmpeg::Rational::new(0, 1)), None);
        assert_eq!(rational(ffmpeg::Rational::new(1, 0)), None);
        assert_eq!(rational(ffmpeg::Rational::new(60, 1)), Some(60.0));
    }

    #[test]
    fn pool_reuses_only_unshared_buffers() {
        let mut pool = vec![Arc::new(VideoFrame::empty())];
        let held = Arc::clone(&pool[0]); // un rendu tient encore l'image
        let fresh = take_buffer(&mut pool);
        assert!(!Arc::ptr_eq(&fresh, &held));
        drop(held);
        let reused = take_buffer(&mut pool);
        assert_eq!(Arc::strong_count(&reused), 1);
        assert!(pool.is_empty());
    }

    #[test]
    fn clock_stops_on_request() {
        let stop = AtomicBool::new(true);
        let mut clock = Clock::default();
        assert!(!clock.wait_until(10.0, &stop, &mut || false));
    }

    /// Test d'intégration sur la vidéo générée dans `donnees\test` (voir LISEZ-MOI).
    /// `cargo test -p wp-codec -- --ignored`
    #[test]
    #[ignore = "nécessite donnees/test/test_1080p60.mp4"]
    fn decodes_test_video_in_real_time() {
        use wp_core::frame::SlotWait;
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../donnees/test/test_1080p60.mp4");
        let player =
            VideoPlayer::open(&path, PlayerOptions::default(), SharedSettings::default()).unwrap();
        assert_eq!((player.info().width, player.info().height), (1920, 1080));
        let slot = player.slot();
        let start = Instant::now();
        let (mut seq, mut frames) = (0, 0);
        while start.elapsed() < Duration::from_secs(2) {
            if let SlotWait::Frame(frame, s) = slot.wait_newer(seq, Duration::from_millis(500)) {
                assert!(frame.is_consistent());
                seq = s;
                frames += 1;
            }
        }
        // ~120 images attendues en 2 s à 60 i/s ; marge pour le démarrage.
        assert!((100..=125).contains(&frames), "{frames} images en 2 s");
    }

    /// Compte les images publiées en `seconds` secondes.
    fn count_frames(name: &str, seconds: u64) -> (usize, VideoInfo) {
        use wp_core::frame::SlotWait;
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../donnees/test")
            .join(name);
        let player =
            VideoPlayer::open(&path, PlayerOptions::default(), SharedSettings::default()).unwrap();
        let slot = player.slot();
        let start = Instant::now();
        let (mut seq, mut frames) = (0, 0);
        while start.elapsed() < Duration::from_secs(seconds) {
            if let SlotWait::Frame(frame, s) = slot.wait_newer(seq, Duration::from_millis(200)) {
                assert!(frame.is_consistent());
                seq = s;
                frames += 1;
            }
        }
        (frames, player.info().clone())
    }

    /// Image fixe : publiée une seule fois ; GIF : animé en boucle, en logiciel.
    #[test]
    #[ignore = "nécessite donnees/test/test_image.png et test_anim.gif"]
    fn still_image_and_gif() {
        let (frames, info) = count_frames("test_image.png", 2);
        assert_eq!(frames, 1, "image fixe publiée {frames} fois");
        assert!(!info.hardware);
        // GIF de 2 s à 15 i/s : ~45 images en 3 s (boucle comprise).
        let (frames, info) = count_frames("test_anim.gif", 3);
        assert!((35..=50).contains(&frames), "{frames} images de GIF en 3 s");
        assert!(!info.hardware);
        // Analyse et vignette (import dans la bibliothèque).
        for name in ["test_image.png", "test_anim.gif"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../donnees/test")
                .join(name);
            let meta = crate::probe(&path).unwrap();
            assert!(meta.width > 0 && meta.height > 0, "{name}");
            let thumb = crate::thumbnail(&path, 320).unwrap();
            assert_eq!(thumb.width, 320, "{name}");
            let frame = crate::frame_at(&path, 0.0, 640).unwrap();
            assert!(frame.width > 0, "{name}");
        }
    }

    #[test]
    #[ignore = "nécessite donnees/test/test_1080p60.mp4"]
    fn trim_speed_and_fade_on_test_video() {
        use wp_core::frame::SlotWait;
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../donnees/test/test_1080p60.mp4");
        let settings = SharedSettings::new(RwLock::new(WallpaperSettings {
            trim_start: 5.0,
            trim_end: Some(8.0),
            speed: 2.0,
            loop_fade: 0.5,
            ..WallpaperSettings::default()
        }));
        let player = VideoPlayer::open(&path, PlayerOptions::default(), settings).unwrap();
        let slot = player.slot();
        let start = Instant::now();
        let (mut seq, mut frames, mut faded) = (0, 0, 0);
        let mut last = Instant::now();
        while start.elapsed() < Duration::from_millis(2500) {
            if let SlotWait::Frame(frame, s) = slot.wait_newer(seq, Duration::from_millis(500)) {
                seq = s;
                frames += 1;
                let gap = last.elapsed();
                if gap > Duration::from_millis(50) {
                    println!(
                        "trou de {} ms après {frames} images (fondu {:.2})",
                        gap.as_millis(),
                        frame.fade
                    );
                }
                last = Instant::now();
                if frame.fade > 0.0 {
                    faded += 1;
                }
            }
        }
        // Boucle de 3 s jouée à × 2 : 1,5 s par tour ; 120 images/s décodées mais ~60/s
        // publiées (au-delà de 75/s, rien ne serait vu).
        println!("{frames} images, {faded} en fondu");
        assert!((110..=200).contains(&frames), "{frames} images");
        assert!(faded >= 10, "{faded} images en fondu");
        assert!(slot.loop_frame().is_some());
    }

    #[test]
    fn missing_file_is_an_error() {
        let err = VideoPlayer::open(
            Path::new("introuvable-36wp.mp4"),
            PlayerOptions::default(),
            SharedSettings::default(),
        );
        assert!(err.is_err());
    }

    #[test]
    fn clock_pause_shifts_time() {
        let stop = AtomicBool::new(false);
        let mut clock = Clock::default();
        assert!(clock.wait_until(0.0, &stop, &mut || false));
        // Pause de 300 ms pendant l'attente d'une image prévue à 100 ms.
        clock.paused.store(true, Ordering::Relaxed);
        let flag = Arc::clone(&clock.paused);
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            flag.store(false, Ordering::Relaxed);
        });
        let start = Instant::now();
        assert!(clock.wait_until(0.1, &stop, &mut || false));
        let waited = start.elapsed();
        releaser.join().unwrap();
        assert!(waited >= Duration::from_millis(380), "{waited:?}");
    }

    /// Reprise à une position (sortie de veille) et boucle découpée dès le lancement :
    /// le temps média reste mesuré depuis le début du fichier.
    #[test]
    #[ignore = "nécessite donnees/test/test_1080p60.mp4"]
    fn starts_at_resume_position_and_trimmed_loop() {
        use wp_core::frame::SlotWait;
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../donnees/test/test_1080p60.mp4");
        let first_media = |options: PlayerOptions, settings: WallpaperSettings| {
            let player =
                VideoPlayer::open(&path, options, Arc::new(RwLock::new(settings))).unwrap();
            let slot = player.slot();
            assert!(matches!(
                slot.wait_newer(0, Duration::from_secs(3)),
                SlotWait::Frame(..)
            ));
            player.position().unwrap()
        };
        let resumed = first_media(
            PlayerOptions {
                start_at: Some(12.5),
                ..PlayerOptions::default()
            },
            WallpaperSettings::default(),
        );
        assert!((resumed - 12.5).abs() < 0.05, "reprise à {resumed}");
        let trimmed = first_media(
            PlayerOptions::default(),
            WallpaperSettings {
                trim_start: 7.0,
                ..WallpaperSettings::default()
            },
        );
        assert!((trimmed - 7.0).abs() < 0.05, "boucle découpée : {trimmed}");
    }
}
