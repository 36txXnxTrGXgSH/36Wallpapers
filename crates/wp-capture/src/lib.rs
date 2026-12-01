//! Enregistrement d'écran : capture WGC (GPU) → NVENC → MP4, avec le son système.
//!
//! Deux modes ([`RecordingMode`]) :
//! - **fichier** : tout est écrit au fil de l'eau dans un MP4 ;
//! - **replay** : les dernières secondes encodées restent en mémoire
//!   ([`replay::ReplayBuffer`]) et ne sont écrites que sur demande
//!   ([`Recorder::save_replay`], le « clip instantané »).
//!
//! # Fils d'exécution
//!
//! ```text
//! pool Windows (WGC) ── texture ──► copie GPU dans le pool NVENC ──┐
//!                                                                  ├─► thread « enregistrement »
//! thread « son-systeme » (WASAPI loopback, f32) ───────────────────┘    encode + écrit / garde
//! ```
//!
//! Le rappel de capture ne fait qu'une copie GPU→GPU (quelques µs) : l'encodage et
//! l'écriture disque ne le bloquent jamais. Si l'encodeur prend du retard, les images en
//! trop sont **comptées puis abandonnées** (jamais de file qui grossit sans fin). La
//! sauvegarde d'un replay se fait sur un thread à part, sans interrompre la capture.
//!
//! # Horloge commune
//!
//! Vidéo et son sont datés sur l'horloge QPC depuis l'instant de démarrage. Windows ne
//! fournit aucun échantillon quand rien ne joue : le thread audio comble ces trous par du
//! silence d'après l'horloge, ce qui garde le son synchrone avec l'image.

mod mix;
pub mod replay;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use std::collections::VecDeque;
use wp_codec::{
    AudioSettings, Encoders, HwFrames, Mp4Muxer, Mp4Writer, StreamInfo, Track, VideoSettings,
};
use wp_core::config::VideoCodec;

use wp_ffi::audio::{AudioFlow, LoopbackCapture};
use wp_ffi::capture::{CaptureTarget, CapturedFrame, D3dDevice, ScreenCapture};
use wp_ffi::com::{ComGuard, qpc_now_100ns};

use crate::replay::ReplayBuffer;

/// Images en attente d'encodage au-delà desquelles on abandonne (≈ 130 ms à 60 i/s).
const MAX_QUEUED_FRAMES: usize = 8;
/// Largeur maximale acceptée par NVENC en H.264.
const H264_MAX_WIDTH: u32 = 4096;
/// Unités de 100 ns par seconde.
const HNS_PER_SECOND: i64 = 10_000_000;

/// Erreurs d'enregistrement.
#[derive(Debug, thiserror::Error)]
pub enum RecorderError {
    #[error("Windows : {0}")]
    Ffi(#[from] wp_ffi::FfiError),
    #[error("encodage : {0}")]
    Codec(#[from] wp_codec::CodecError),
    #[error("la capture d'écran Windows (WGC) n'est pas disponible sur ce système")]
    Unsupported,
    #[error("source de taille nulle (fenêtre réduite ?)")]
    EmptySource,
    #[error("création du dossier {path} : {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("le thread d'enregistrement s'est arrêté de façon inattendue")]
    ThreadDied,
}

/// Où vont les images encodées.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordingMode {
    /// Enregistrement direct dans ce fichier.
    File(PathBuf),
    /// Mémoire des `seconds` dernières secondes, sauvegardée à la demande.
    Replay { seconds: u32 },
}

/// Zone à garder dans la source (coordonnées en pixels, relatives à la source).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Ce qu'il faut enregistrer, et comment.
#[derive(Debug, Clone)]
pub struct RecordingRequest {
    pub target: CaptureTarget,
    /// Zone de la source à garder (`None` : toute la source).
    pub crop: Option<Crop>,
    pub fps: u32,
    pub bitrate_mbps: u32,
    pub codec: VideoCodec,
    pub system_audio: bool,
    /// Sortie dont on enregistre le son (identifiant Windows) ; `None` = par défaut.
    pub system_device: Option<String>,
    /// Micro mélangé au son : périphérique (`None` = par défaut) et volume (1 = 100 %).
    pub microphone: Option<(Option<String>, f32)>,
    /// Source sur un écran en mode HDR : capture scRGB, fichier HDR10 (HEVC Main10).
    pub hdr: bool,
    pub mode: RecordingMode,
}

/// Bilan d'un enregistrement terminé.
#[derive(Debug, Clone)]
pub struct RecordingSummary {
    /// Fichier écrit (vide en mode replay).
    pub path: PathBuf,
    pub duration: Duration,
    /// Images reçues de Windows (y compris celles écartées par le plafond de cadence).
    pub frames_captured: u64,
    pub frames_encoded: u64,
    /// Images perdues faute de temps d'encodage (doit rester à 0).
    pub frames_dropped: u64,
    pub bytes: u64,
}

/// Résultat d'une sauvegarde de replay : le fichier, ou l'erreur rencontrée.
pub type SaveResult = Result<PathBuf, String>;

#[derive(Debug, Default)]
struct Stats {
    captured: AtomicU64,
    encoded: AtomicU64,
    dropped: AtomicU64,
    queued: AtomicUsize,
    /// Mémoire occupée par le replay buffer (octets).
    buffered: AtomicUsize,
}

enum Message {
    Video(wp_codec::EncoderFrame, i64),
    Audio(Vec<f32>),
    /// Sauvegarder les `seconds` dernières secondes du replay dans ce fichier.
    SaveReplay(PathBuf, u32),
}

/// Enregistrement en cours. S'arrête avec [`Recorder::stop`] (ou à la destruction).
#[derive(Debug)]
pub struct Recorder {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<RecordingSummary, RecorderError>>>,
    mode: RecordingMode,
    started: Instant,
    control: Sender<Message>,
    saved: Receiver<SaveResult>,
    stats: Arc<Stats>,
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Video(_, pts) => write!(f, "Video({pts} ms)"),
            Self::Audio(s) => write!(f, "Audio({} échantillons)", s.len()),
            Self::SaveReplay(p, s) => write!(f, "SaveReplay({}, {s} s)", p.display()),
        }
    }
}

impl Recorder {
    /// Démarre l'enregistrement. Rend la main quand la capture et les encodeurs sont
    /// prêts, ou renvoie l'erreur qui l'en empêche.
    pub fn start(request: RecordingRequest) -> Result<Self, RecorderError> {
        if !ScreenCapture::is_supported() {
            return Err(RecorderError::Unsupported);
        }
        if let RecordingMode::File(path) = &request.mode {
            create_parent(path)?;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(Stats::default());
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let (tx, rx) = mpsc::channel::<Message>();
        let (saved_tx, saved) = mpsc::channel();
        let mode = request.mode.clone();
        let thread = {
            let (stop, stats, tx) = (Arc::clone(&stop), Arc::clone(&stats), tx.clone());
            std::thread::Builder::new()
                .name("enregistrement".into())
                .spawn(move || record(&request, &stop, &ready_tx, &stats, tx, &rx, &saved_tx))
                .map_err(|source| RecorderError::Io {
                    path: PathBuf::from("thread"),
                    source,
                })?
        };
        match ready_rx.recv() {
            Ok(()) => {
                tracing::info!(mode = ?mode, "enregistrement démarré");
                Ok(Self {
                    stop,
                    thread: Some(thread),
                    mode,
                    started: Instant::now(),
                    control: tx,
                    saved,
                    stats,
                })
            }
            // Le thread a échoué avant d'être prêt : on récupère son erreur.
            Err(_) => match thread.join() {
                Ok(Err(err)) => Err(err),
                _ => Err(RecorderError::ThreadDied),
            },
        }
    }

    /// Durée écoulée depuis le démarrage.
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Mode d'enregistrement.
    pub fn mode(&self) -> &RecordingMode {
        &self.mode
    }

    /// Fichier en cours d'écriture (mode fichier).
    pub fn path(&self) -> Option<&Path> {
        match &self.mode {
            RecordingMode::File(path) => Some(path),
            RecordingMode::Replay { .. } => None,
        }
    }

    /// Mémoire occupée par le replay buffer, en octets (0 en mode fichier).
    pub fn buffered_bytes(&self) -> usize {
        self.stats.buffered.load(Ordering::Relaxed)
    }

    /// Faux si l'enregistrement s'est interrompu tout seul (erreur journalisée).
    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Mode replay : écrit les `seconds` dernières secondes dans `path`, sans interrompre
    /// la capture. Le résultat arrive plus tard par [`Recorder::take_saved`].
    pub fn save_replay(&self, path: PathBuf, seconds: u32) -> bool {
        matches!(self.mode, RecordingMode::Replay { .. })
            && self
                .control
                .send(Message::SaveReplay(path, seconds))
                .is_ok()
    }

    /// Sauvegardes de replay terminées depuis le dernier appel.
    pub fn take_saved(&self) -> Vec<SaveResult> {
        self.saved.try_iter().collect()
    }

    /// Arrête, termine le fichier et renvoie le bilan.
    pub fn stop(mut self) -> Result<RecordingSummary, RecorderError> {
        self.finish()
    }

    fn finish(&mut self) -> Result<RecordingSummary, RecorderError> {
        self.stop.store(true, Ordering::Relaxed);
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(result)) => result,
            _ => Err(RecorderError::ThreadDied),
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        if self.thread.is_some()
            && let Err(err) = self.finish()
        {
            tracing::error!(%err, "fin d'enregistrement");
        }
    }
}

/// Nom de fichier horodaté : `Capture_2026-11-30_18-42-05.mp4`.
pub fn default_output_path(dir: &Path) -> PathBuf {
    timestamped(dir, "Capture")
}

/// Nom de fichier d'un clip instantané : `Clip_2026-11-30_18-42-05.mp4`.
pub fn clip_output_path(dir: &Path) -> PathBuf {
    timestamped(dir, "Clip")
}

fn timestamped(dir: &Path, prefix: &str) -> PathBuf {
    dir.join(format!(
        "{prefix}_{}.mp4",
        wp_ffi::time::LocalTime::now().file_stamp()
    ))
}

fn create_parent(path: &Path) -> Result<(), RecorderError> {
    match path.parent() {
        Some(dir) => std::fs::create_dir_all(dir).map_err(|source| RecorderError::Io {
            path: dir.to_path_buf(),
            source,
        }),
        None => Ok(()),
    }
}

/// Destination des paquets encodés.
enum Output {
    File(Mp4Writer),
    Replay {
        encoders: Encoders,
        buffer: ReplayBuffer,
        video: StreamInfo,
        audio: Option<StreamInfo>,
    },
}

/// Corps du thread d'enregistrement.
fn record(
    request: &RecordingRequest,
    stop: &AtomicBool,
    ready: &mpsc::SyncSender<()>,
    stats: &Arc<Stats>,
    tx: Sender<Message>,
    rx: &Receiver<Message>,
    saved: &Sender<SaveResult>,
) -> Result<RecordingSummary, RecorderError> {
    let _com = ComGuard::init_mta()?;
    let device = D3dDevice::new()?;
    let start = qpc_now_100ns();
    let origin = request.crop.map_or((0, 0), |c| (c.x, c.y));

    // Le pool de textures dépend de la taille de la source, connue une fois la capture
    // lancée : le rappel ignore les images tant qu'il n'est pas prêt.
    let frames_slot: Arc<OnceLock<Arc<HwFrames>>> = Arc::new(OnceLock::new());
    // HDR : conversion scRGB → HDR10 sur le GPU (shaders compilés au démarrage).
    let converter = if request.hdr {
        Some(Arc::new(wp_ffi::hdr::Hdr10Converter::new(&device)?))
    } else {
        None
    };
    let capture = ScreenCapture::start(
        &device,
        request.target,
        request.hdr,
        on_frame(
            converter,
            Arc::clone(&frames_slot),
            Arc::clone(stats),
            tx.clone(),
            start,
            request.fps,
            origin,
        ),
    )?;
    let source = capture.size();
    let (width, height) = even_size(request.crop.map_or(source, |c| {
        (
            c.width.min(source.0.saturating_sub(c.x)),
            c.height.min(source.1.saturating_sub(c.y)),
        )
    }));
    if width < 2 || height < 2 {
        return Err(RecorderError::EmptySource);
    }
    let mut codec = request.codec;
    if codec == VideoCodec::H264 && width > H264_MAX_WIDTH {
        tracing::warn!(
            largeur = width,
            "trop large pour le H.264 : passage en HEVC"
        );
        codec = VideoCodec::Hevc;
    }
    let frames = Arc::new(HwFrames::with_format(
        device.device(),
        width,
        height,
        request.hdr,
    )?);
    if request.hdr {
        tracing::info!("capture HDR : HEVC Main10, BT.2020, PQ");
    }

    let audio_stop = Arc::new(AtomicBool::new(false));
    let system = request.system_audio.then(|| request.system_device.clone());
    let (audio, audio_thread) = if system.is_some() || request.microphone.is_some() {
        match start_audio(
            tx.clone(),
            start,
            Arc::clone(&audio_stop),
            system,
            request.microphone.clone(),
        ) {
            Ok((settings, thread)) => (Some(settings), Some(thread)),
            Err(err) => {
                tracing::warn!(%err, "son indisponible, enregistrement sans son");
                (None, None)
            }
        }
    } else {
        (None, None)
    };
    drop(tx);

    let video = VideoSettings {
        hdr: request.hdr,
        fps: request.fps,
        bitrate: usize::try_from(request.bitrate_mbps).unwrap_or(40) * 1_000_000,
        codec,
    };
    let mut output = match &request.mode {
        RecordingMode::File(path) => Output::File(Mp4Writer::create(path, &frames, video, audio)?),
        RecordingMode::Replay { seconds } => {
            let encoders = Encoders::open(&frames, video, audio)?;
            Output::Replay {
                buffer: ReplayBuffer::new(*seconds, audio.map_or(48_000, |a| a.sample_rate)),
                video: encoders.video_info(),
                audio: encoders.audio_info(),
                encoders,
            }
        }
    };
    let _ = frames_slot.set(Arc::clone(&frames));
    tracing::info!(
        largeur = width,
        hauteur = height,
        ?codec,
        son = audio.is_some(),
        "capture prête"
    );
    let _ = ready.send(());

    // Boucle d'écriture jusqu'à la demande d'arrêt.
    let mut first_pts = None;
    let mut last_pts = 0;
    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(message) => handle(
                &mut output,
                message,
                stats,
                saved,
                &mut first_pts,
                &mut last_pts,
            )?,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    // Arrêt : plus de nouvelles images, fin du son, puis vidage de la file.
    drop(capture);
    audio_stop.store(true, Ordering::Relaxed);
    if let Some(thread) = audio_thread {
        let _ = thread.join();
    }
    while let Ok(message) = rx.try_recv() {
        handle(
            &mut output,
            message,
            stats,
            saved,
            &mut first_pts,
            &mut last_pts,
        )?;
    }
    let path = match output {
        Output::File(writer) => {
            writer.finish()?;
            match &request.mode {
                RecordingMode::File(path) => path.clone(),
                RecordingMode::Replay { .. } => PathBuf::new(),
            }
        }
        // Le replay non sauvegardé est simplement oublié.
        Output::Replay { .. } => PathBuf::new(),
    };

    let summary = RecordingSummary {
        bytes: std::fs::metadata(&path).map_or(0, |m| m.len()),
        path,
        duration: Duration::from_millis(
            u64::try_from(last_pts - first_pts.unwrap_or(0)).unwrap_or(0),
        ),
        frames_captured: stats.captured.load(Ordering::Relaxed),
        frames_encoded: stats.encoded.load(Ordering::Relaxed),
        frames_dropped: stats.dropped.load(Ordering::Relaxed),
    };
    tracing::info!(
        fichier = %summary.path.display(),
        duree_s = summary.duration.as_secs_f64(),
        encodees = summary.frames_encoded,
        perdues = summary.frames_dropped,
        recues = summary.frames_captured,
        octets = summary.bytes,
        "enregistrement terminé"
    );
    Ok(summary)
}

fn handle(
    output: &mut Output,
    message: Message,
    stats: &Stats,
    saved: &Sender<SaveResult>,
    first_pts: &mut Option<i64>,
    last_pts: &mut i64,
) -> Result<(), RecorderError> {
    match (message, output) {
        (Message::Video(frame, pts_ms), output) => {
            stats.queued.fetch_sub(1, Ordering::Relaxed);
            first_pts.get_or_insert(pts_ms);
            *last_pts = pts_ms;
            match output {
                Output::File(writer) => writer.write_video(frame, pts_ms)?,
                Output::Replay {
                    encoders, buffer, ..
                } => {
                    encoders.encode_video(frame, pts_ms, &mut |track, packet| {
                        buffer.push(track, packet);
                        Ok(())
                    })?;
                    stats.buffered.store(buffer.bytes(), Ordering::Relaxed);
                }
            }
            stats.encoded.fetch_add(1, Ordering::Relaxed);
        }
        (Message::Audio(samples), Output::File(writer)) => writer.write_audio(&samples)?,
        (
            Message::Audio(samples),
            Output::Replay {
                encoders, buffer, ..
            },
        ) => {
            encoders.encode_audio(&samples, &mut |track, packet| {
                buffer.push(track, packet);
                Ok(())
            })?;
        }
        (
            Message::SaveReplay(path, seconds),
            Output::Replay {
                buffer,
                video,
                audio,
                ..
            },
        ) => match buffer.snapshot(seconds) {
            Some(clip) => spawn_save(path, clip, video.clone(), audio.clone(), saved.clone()),
            None => {
                let _ = saved.send(Err("replay encore vide".to_owned()));
            }
        },
        (Message::SaveReplay(..), Output::File(_)) => {}
    }
    Ok(())
}

/// Écrit un clip sur un thread à part : la capture continue pendant ce temps.
fn spawn_save(
    path: PathBuf,
    clip: replay::Clip,
    video: StreamInfo,
    audio: Option<StreamInfo>,
    saved: Sender<SaveResult>,
) {
    let spawned = std::thread::Builder::new()
        .name("sauvegarde-replay".into())
        .spawn(move || {
            let started = Instant::now();
            let result = (|| -> Result<(), RecorderError> {
                create_parent(&path)?;
                let mut muxer = Mp4Muxer::create(&path, &video, audio.as_ref())?;
                for packet in clip.video {
                    muxer.write(Track::Video, packet)?;
                }
                for packet in clip.audio {
                    muxer.write(Track::Audio, packet)?;
                }
                muxer.finish()?;
                Ok(())
            })();
            match result {
                Ok(()) => {
                    tracing::info!(
                        fichier = %path.display(),
                        duree_s = clip.duration_ms as f64 / 1000.0,
                        ecriture_ms = started.elapsed().as_millis(),
                        "replay sauvegardé"
                    );
                    let _ = saved.send(Ok(path));
                }
                Err(err) => {
                    tracing::error!(%err, "sauvegarde du replay impossible");
                    let _ = saved.send(Err(err.to_string()));
                }
            }
        });
    if let Err(err) = spawned {
        tracing::error!(%err, "thread de sauvegarde non créé");
    }
}

/// Rappel de capture : plafond de cadence, copie GPU, envoi au thread d'écriture.
fn on_frame(
    converter: Option<Arc<wp_ffi::hdr::Hdr10Converter>>,
    slot: Arc<OnceLock<Arc<HwFrames>>>,
    stats: Arc<Stats>,
    tx: Sender<Message>,
    start: i64,
    fps: u32,
    origin: (u32, u32),
) -> impl FnMut(CapturedFrame<'_>) + Send + 'static {
    let pacer_interval = HNS_PER_SECOND / i64::from(fps.max(1));
    let mut pacer = FramePacer::new(pacer_interval);
    move |frame| {
        stats.captured.fetch_add(1, Ordering::Relaxed);
        let Some(frames) = slot.get() else { return };
        if frame.time_100ns < start || !pacer.accept(frame.time_100ns) {
            return;
        }
        if stats.queued.load(Ordering::Relaxed) >= MAX_QUEUED_FRAMES {
            stats.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let uploaded = match &converter {
            // HDR : conversion directe dans une image P010 du pool.
            Some(converter) => frames.alloc().and_then(|(out, target, slice)| {
                converter
                    .convert(frame.texture, origin, &target, slice, frames.size())
                    .map(|()| out)
                    .map_err(|_| wp_codec::CodecError::Hardware("conversion HDR"))
            }),
            None => frames.upload(frame.texture, frame.content_size, origin),
        };
        match uploaded {
            Ok(uploaded) => {
                stats.queued.fetch_add(1, Ordering::Relaxed);
                let pts_ms = (frame.time_100ns - start) / 10_000;
                if tx.send(Message::Video(uploaded, pts_ms)).is_err() {
                    stats.queued.fetch_sub(1, Ordering::Relaxed);
                }
            }
            Err(err) => {
                stats.dropped.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(%err, "copie d'image impossible");
            }
        }
    }
}

/// Une source de son en cours de capture, ramenée au format de sortie.
struct SoundSource {
    capture: LoopbackCapture,
    channels: usize,
    resampler: mix::Resampler,
    /// Échantillons au format de sortie, en attente de mélange.
    queue: VecDeque<f32>,
    /// Images (au format de sortie) déjà produites, silences compris.
    written: i64,
    raw: Vec<f32>,
    converted: Vec<f32>,
    resampled: Vec<f32>,
}

impl SoundSource {
    fn open(flow: AudioFlow, device: Option<&str>) -> Result<Self, wp_ffi::FfiError> {
        let capture = LoopbackCapture::open(flow, device)?;
        capture.start()?;
        Ok(Self {
            channels: usize::from(capture.channels()),
            resampler: mix::Resampler::new(1, 1, 1), // remplacé quand le format de sortie est connu
            capture,
            queue: VecDeque::new(),
            written: 0,
            raw: Vec::new(),
            converted: Vec::new(),
            resampled: Vec::new(),
        })
    }

    /// Lit ce qui est disponible, le convertit et comble les silences d'après l'horloge.
    fn pump(&mut self, out: AudioSettings, start: i64) -> Result<(), wp_ffi::FfiError> {
        let rate = i64::from(out.sample_rate);
        let out_ch = usize::from(out.channels);
        self.raw.clear();
        self.capture.read(&mut self.raw)?;
        self.converted.clear();
        mix::convert_channels(&self.raw, self.channels, out_ch, &mut self.converted);
        self.resampled.clear();
        self.resampler.process(&self.converted, &mut self.resampled);
        let produced = i64::try_from(self.resampled.len() / out_ch).unwrap_or(0);
        // Windows n'envoie rien quand rien ne joue : silence d'après l'horloge, avec
        // 10 ms de marge pour les paquets en route.
        let expected = (qpc_now_100ns() - start) * rate / HNS_PER_SECOND;
        let gap = expected - self.written - produced - rate / 100;
        if gap > rate / 20 {
            let silence = usize::try_from(gap).unwrap_or(0) * out_ch;
            self.queue.extend(std::iter::repeat_n(0.0, silence));
            self.written += gap;
        }
        self.queue.extend(self.resampled.iter().copied());
        self.written += produced;
        Ok(())
    }
}

/// Démarre le thread du son (son système et/ou micro, mélangés) ; renvoie le format de
/// sortie une fois les périphériques ouverts.
fn start_audio(
    tx: Sender<Message>,
    start: i64,
    stop: Arc<AtomicBool>,
    system: Option<Option<String>>,
    microphone: Option<(Option<String>, f32)>,
) -> Result<(AudioSettings, JoinHandle<()>), RecorderError> {
    let (format_tx, format_rx) = mpsc::sync_channel(1);
    let thread = std::thread::Builder::new()
        .name("son-capture".into())
        .spawn(move || {
            let opened = ComGuard::init_mta().and_then(|com| {
                let sys = system
                    .as_ref()
                    .map(|device| SoundSource::open(AudioFlow::Output, device.as_deref()))
                    .transpose()?;
                // Un micro absent ne bloque pas l'enregistrement du son système.
                let mic = microphone.as_ref().and_then(|(device, _)| {
                    SoundSource::open(AudioFlow::Input, device.as_deref())
                        .map_err(|err| tracing::warn!(%err, "micro indisponible"))
                        .ok()
                });
                Ok((com, sys, mic))
            });
            let (_com, mut sys, mut mic) = match opened {
                Ok(sources) => sources,
                Err(err) => {
                    let _ = format_tx.send(Err(err));
                    return;
                }
            };
            // Format de sortie : celui du son système, sinon le débit du micro en stéréo.
            let settings = match (&sys, &mic) {
                (Some(s), _) => AudioSettings {
                    sample_rate: s.capture.sample_rate(),
                    channels: s.capture.channels(),
                },
                (None, Some(m)) => AudioSettings {
                    sample_rate: m.capture.sample_rate(),
                    channels: 2,
                },
                (None, None) => {
                    let _ = format_tx.send(Err(wp_ffi::FfiError::DesktopNotFound(
                        "aucune source de son",
                    )));
                    return;
                }
            };
            for source in [sys.as_mut(), mic.as_mut()].into_iter().flatten() {
                source.resampler = mix::Resampler::new(
                    usize::from(settings.channels),
                    source.capture.sample_rate(),
                    settings.sample_rate,
                );
            }
            tracing::info!(
                son_systeme = sys.is_some(),
                micro = mic.is_some(),
                débit = settings.sample_rate,
                canaux = settings.channels,
                "son de l'enregistrement prêt"
            );
            let _ = format_tx.send(Ok(settings));
            let gain = microphone.map_or(1.0, |(_, volume)| volume);
            audio_loop(
                sys.as_mut(),
                mic.as_mut(),
                gain,
                settings,
                &tx,
                start,
                &stop,
            );
        })
        .map_err(|source| RecorderError::Io {
            path: PathBuf::from("thread audio"),
            source,
        })?;
    match format_rx.recv() {
        Ok(Ok(settings)) => Ok((settings, thread)),
        Ok(Err(err)) => Err(err.into()),
        Err(_) => Err(RecorderError::ThreadDied),
    }
}

fn audio_loop(
    mut sys: Option<&mut SoundSource>,
    mut mic: Option<&mut SoundSource>,
    mic_gain: f32,
    settings: AudioSettings,
    tx: &Sender<Message>,
    start: i64,
    stop: &AtomicBool,
) {
    let mut out = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        for (name, source) in [
            ("son système", sys.as_deref_mut()),
            ("micro", mic.as_deref_mut()),
        ] {
            if let Some(source) = source
                && let Err(err) = source.pump(settings, start)
            {
                tracing::warn!(%err, source = name, "lecture du son interrompue");
                return;
            }
        }
        out.clear();
        match (sys.as_deref_mut(), mic.as_deref_mut()) {
            (Some(s), Some(m)) => mix::mix_ready(&mut s.queue, &mut m.queue, mic_gain, &mut out),
            (Some(s), None) => out.extend(s.queue.drain(..)),
            (None, Some(m)) => {
                out.extend(m.queue.drain(..).map(|v| (v * mic_gain).clamp(-1.0, 1.0)))
            }
            (None, None) => return,
        }
        if !out.is_empty() && tx.send(Message::Audio(std::mem::take(&mut out))).is_err() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Dimensions paires (exigence du codage 4:2:0).
fn even_size((w, h): (u32, u32)) -> (u32, u32) {
    (w & !1, h & !1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn even_sizes() {
        assert_eq!(even_size((3440, 1440)), (3440, 1440));
        assert_eq!(even_size((1279, 721)), (1278, 720));
    }

    #[test]
    fn output_name_is_timestamped() {
        let p = default_output_path(Path::new("d"));
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with("Capture_20") && name.ends_with(".mp4"),
            "{name}"
        );
        assert_eq!(name.len(), "Capture_2026-11-30_18-42-05.mp4".len());
    }
}

/// Tests réels (capture de l'écran principal) : `cargo test -p wp-capture -- --ignored --nocapture`.
#[cfg(test)]
mod integration {
    use super::*;

    #[test]
    #[ignore = "capture réellement l'écran principal pendant 8 s"]
    fn replay_saves_last_seconds() {
        let primary = wp_ffi::monitors::enumerate()
            .unwrap()
            .into_iter()
            .find(|m| m.primary)
            .unwrap();
        let dir = std::env::temp_dir().join(format!("36wp-replay-{}", std::process::id()));
        let recorder = Recorder::start(RecordingRequest {
            target: CaptureTarget::Monitor(primary.handle),
            crop: None,
            fps: 60,
            bitrate_mbps: 40,
            codec: VideoCodec::H264,
            system_audio: true,
            system_device: None,
            microphone: None,
            hdr: false,
            mode: RecordingMode::Replay { seconds: 30 },
        })
        .unwrap();
        std::thread::sleep(Duration::from_secs(8));
        println!(
            "mémoire du replay : {} Ko",
            recorder.buffered_bytes() / 1024
        );
        let path = dir.join("clip.mp4");
        let asked = Instant::now();
        assert!(recorder.save_replay(path.clone(), 5));
        let saved = loop {
            if let Some(result) = recorder.take_saved().pop() {
                break result;
            }
            assert!(
                asked.elapsed() < Duration::from_secs(10),
                "sauvegarde trop longue"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        println!(
            "sauvegardé en {} ms : {saved:?}",
            asked.elapsed().as_millis()
        );
        assert_eq!(saved.unwrap(), path);
        let summary = recorder.stop().unwrap();
        assert_eq!(summary.frames_dropped, 0);
        let meta = wp_codec::probe(&path).unwrap();
        println!("{meta:#?}");
        assert!(
            (4.5..8.0).contains(&meta.duration),
            "durée {}",
            meta.duration
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "capture réellement l'écran principal pendant 5 s"]
    fn records_primary_monitor_with_audio() {
        let primary = wp_ffi::monitors::enumerate()
            .unwrap()
            .into_iter()
            .find(|m| m.primary)
            .unwrap();
        let dir = std::env::temp_dir().join(format!("36wp-rec-{}", std::process::id()));
        let output = dir.join("test.mp4");
        let recorder = Recorder::start(RecordingRequest {
            target: CaptureTarget::Monitor(primary.handle),
            fps: 60,
            bitrate_mbps: 40,
            codec: VideoCodec::H264,
            system_audio: true,
            system_device: None,
            microphone: None,
            hdr: false,
            crop: None,
            mode: RecordingMode::File(output.clone()),
        })
        .unwrap();
        std::thread::sleep(Duration::from_secs(5));
        let summary = recorder.stop().unwrap();
        println!("{summary:#?}");
        assert!(summary.frames_encoded > 0);
        assert_eq!(summary.frames_dropped, 0);
        let meta = wp_codec::probe(&output).unwrap();
        println!("{meta:#?}");
        assert_eq!(
            (meta.width, meta.height),
            even_size((primary.rect.width, primary.rect.height))
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Écran principal en HDR : fichier HEVC Main10, BT.2020, PQ, sans image perdue.
    /// Le chemin du fichier est affiché (il n'est pas supprimé, pour vérification).
    #[test]
    #[ignore = "nécessite un écran principal en mode HDR ; capture 4 s"]
    fn records_hdr10() {
        let primary = wp_ffi::monitors::enumerate()
            .unwrap()
            .into_iter()
            .find(|m| m.primary)
            .unwrap();
        if wp_ffi::hdr::monitor_hdr(primary.handle).is_none() {
            eprintln!("écran principal en SDR : test ignoré");
            return;
        }
        // WP_HDR_SORTIE : garder le fichier à cet emplacement (essais de lecture).
        let output = std::env::var("WP_HDR_SORTIE").map_or_else(
            |_| std::env::temp_dir().join(format!("36wp-hdr-{}.mp4", std::process::id())),
            PathBuf::from,
        );
        let recorder = Recorder::start(RecordingRequest {
            target: CaptureTarget::Monitor(primary.handle),
            fps: 60,
            bitrate_mbps: 40,
            codec: VideoCodec::H264, // remplacé par HEVC en HDR
            system_audio: false,
            system_device: None,
            microphone: None,
            hdr: true,
            crop: None,
            mode: RecordingMode::File(output.clone()),
        })
        .unwrap();
        std::thread::sleep(Duration::from_secs(4));
        let summary = recorder.stop().unwrap();
        println!("{summary:#?}");
        assert!(summary.frames_encoded > 0);
        assert_eq!(summary.frames_dropped, 0);
        let info = wp_codec::media_info(&output).unwrap();
        println!(
            "{info:#?}
fichier : {}",
            output.display()
        );
        let video = info.video.unwrap();
        assert_eq!(video.codec, "HEVC");
        assert!(video.pixel_format.contains("10"), "{}", video.pixel_format);
    }

    /// Son système + micro mélangés : la piste audio existe et couvre la durée.
    #[test]
    #[ignore = "capture réellement l'écran principal et le micro pendant 3 s"]
    fn records_with_microphone() {
        let primary = wp_ffi::monitors::enumerate()
            .unwrap()
            .into_iter()
            .find(|m| m.primary)
            .unwrap();
        let dir = std::env::temp_dir().join(format!("36wp-micro-{}", std::process::id()));
        let output = dir.join("micro.mp4");
        let recorder = Recorder::start(RecordingRequest {
            target: CaptureTarget::Monitor(primary.handle),
            fps: 30,
            bitrate_mbps: 10,
            codec: VideoCodec::H264,
            system_audio: true,
            system_device: None,
            microphone: Some((None, 1.0)),
            hdr: false,
            crop: None,
            mode: RecordingMode::File(output.clone()),
        })
        .unwrap();
        std::thread::sleep(Duration::from_secs(3));
        recorder.stop().unwrap();
        let mut decoder = wp_codec::AudioDecoder::open(&output, 48_000)
            .unwrap()
            .expect("piste audio absente");
        let mut samples = Vec::new();
        while decoder.next_block(&mut samples).unwrap().is_some() {}
        #[allow(clippy::cast_precision_loss)]
        let seconds = samples.len() as f64 / 2.0 / 48_000.0;
        println!("son : {seconds:.2} s");
        assert!(seconds > 2.0, "{seconds}");
        drop(decoder);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Plafond de cadence tolérant à la gigue : accepte au plus une image par intervalle **en
/// moyenne**, sans rejeter une image arrivée un peu en avance (un écran à 60 Hz livre des
/// images entre 15 et 18 ms d'écart).
#[derive(Debug)]
struct FramePacer {
    interval: i64,
    next_due: Option<i64>,
}

impl FramePacer {
    fn new(interval: i64) -> Self {
        Self {
            interval: interval.max(1),
            next_due: None,
        }
    }

    fn accept(&mut self, time: i64) -> bool {
        if let Some(due) = self.next_due
            && time < due - self.interval / 4
        {
            return false;
        }
        // Après une pause (écran immobile), on repart de l'image courante.
        self.next_due = Some(match self.next_due {
            Some(due) if time - due < self.interval => due + self.interval,
            _ => time + self.interval,
        });
        true
    }
}

#[cfg(test)]
mod pacer_tests {
    use super::FramePacer;

    #[test]
    fn jittery_60hz_source_keeps_all_frames_at_60() {
        let mut p = FramePacer::new(166_667);
        let times = [0, 160_000, 340_000, 495_000, 670_000, 830_000];
        assert!(times.iter().all(|&t| p.accept(t)));
    }

    #[test]
    fn fast_source_is_limited() {
        let mut p = FramePacer::new(166_667); // 60 i/s
        let accepted = (0..144).filter(|i| p.accept(i * 69_444)).count(); // 144 Hz pendant 1 s
        assert!((58..=62).contains(&accepted), "{accepted}");
    }
}
