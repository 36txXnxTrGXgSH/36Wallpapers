//! Lecture d'aperçu pour l'éditeur : la vidéo décodée en petite taille (RGBA), au rythme
//! de sa vitesse de lecture, en boucle sur la découpe. Décodage logiciel sur son propre
//! thread, pour ne pas occuper le décodeur matériel du fond d'écran.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use ffmpeg_next as ffmpeg;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::software::scaling;

use crate::{CodecError, Thumbnail};

/// Dernière image décodée et son numéro.
type Latest = Arc<Mutex<Option<(u64, Thumbnail)>>>;

/// Lecteur d'aperçu ; s'arrête à sa destruction.
#[derive(Debug)]
pub struct PreviewPlayer {
    stop: Arc<AtomicBool>,
    latest: Latest,
    thread: Option<JoinHandle<()>>,
}

impl PreviewPlayer {
    /// Lit `path` de `start` à `end` (s, `None` = fin) à la vitesse `speed`, en images de
    /// `max_width` pixels de large au plus.
    pub fn start(path: &Path, start: f64, end: Option<f64>, speed: f64, max_width: u32) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let latest: Latest = Arc::new(Mutex::new(None));
        let thread = {
            let (stop, latest, path) = (Arc::clone(&stop), Arc::clone(&latest), path.to_path_buf());
            std::thread::Builder::new()
                .name("apercu-anime".into())
                .spawn(move || {
                    if let Err(err) =
                        run(&path, start, end, speed.max(0.1), max_width, &stop, &latest)
                    {
                        tracing::warn!(%err, "aperçu animé interrompu");
                    }
                })
                .ok()
        };
        Self {
            stop,
            latest,
            thread,
        }
    }

    /// Image plus récente que `seq`, s'il y en a une.
    pub fn take_newer(&self, seq: u64) -> Option<(u64, Thumbnail)> {
        let guard = self.latest.lock().unwrap_or_else(PoisonError::into_inner);
        guard.as_ref().filter(|(n, _)| *n > seq).cloned()
    }
}

impl Drop for PreviewPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn run(
    path: &PathBuf,
    start: f64,
    end: Option<f64>,
    speed: f64,
    max_width: u32,
    stop: &AtomicBool,
    latest: &Latest,
) -> Result<(), CodecError> {
    crate::player::init_ffmpeg();
    let mut input = ffmpeg::format::input(path)?;
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .ok_or(CodecError::NoVideoStream)?;
    let index = stream.index();
    let tb = stream.time_base();
    let tb = f64::from(tb.numerator()) / f64::from(tb.denominator().max(1));
    let origin = if stream.start_time() == i64::MIN {
        0.0
    } else {
        stream.start_time() as f64 * tb
    };
    let duration = input.duration().max(0) as f64 / 1_000_000.0;
    let end = end.unwrap_or(duration).max(start + 0.1);
    let mut context = ffmpeg::codec::Context::from_parameters(stream.parameters())?;
    let mut threading = ffmpeg::codec::threading::Config::default();
    threading.kind = ffmpeg::codec::threading::Type::Frame;
    threading.count = 0;
    context.set_threading(threading);
    let mut decoder = context.decoder().video()?;
    let mut frame = ffmpeg::frame::Video::empty();
    let mut rgba = ffmpeg::frame::Video::empty();
    let mut scaler: Option<scaling::Context> = None;
    let mut seq = 0u64;
    loop {
        let target = (start.max(0.0) * 1_000_000.0) as i64;
        if target > 0 {
            input.seek(target, ..target)?;
        } else {
            input.seek(0, ..)?;
        }
        decoder.flush();
        let pass_start = Instant::now();
        let mut shown = false;
        'pass: for (s, packet) in input.packets() {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            if s.index() != index || decoder.send_packet(&packet).is_err() {
                continue;
            }
            while decoder.receive_frame(&mut frame).is_ok() {
                let media = frame.timestamp().map_or(start, |t| t as f64 * tb - origin);
                if media + 0.01 < start {
                    continue;
                }
                if media >= end {
                    break 'pass;
                }
                // Au rythme de la vidéo (vitesse comprise).
                let due = Duration::from_secs_f64(((media - start) / speed).max(0.0));
                while pass_start.elapsed() < due {
                    if stop.load(Ordering::Relaxed) {
                        return Ok(());
                    }
                    std::thread::sleep((due - pass_start.elapsed()).min(Duration::from_millis(15)));
                }
                if scaler.is_none() {
                    let (w, h) = (frame.width().max(1), frame.height().max(1));
                    let ow = w.min(max_width) & !1;
                    let oh = ((u64::from(h) * u64::from(ow) / u64::from(w)) as u32).max(2) & !1;
                    scaler = Some(scaling::Context::get(
                        frame.format(),
                        w,
                        h,
                        Pixel::RGBA,
                        ow,
                        oh,
                        scaling::Flags::BILINEAR,
                    )?);
                }
                if let Some(sc) = scaler.as_mut() {
                    sc.run(&frame, &mut rgba)?;
                }
                let (w, h) = (rgba.width() as usize, rgba.height() as usize);
                let stride = rgba.stride(0);
                let data = rgba.data(0);
                let mut pixels = Vec::with_capacity(w * h * 4);
                for y in 0..h {
                    pixels.extend_from_slice(&data[y * stride..y * stride + w * 4]);
                }
                crate::probe::tonemap_if_pq(&frame, &mut pixels);
                seq += 1;
                *latest.lock().unwrap_or_else(PoisonError::into_inner) = Some((
                    seq,
                    Thumbnail {
                        width: w as u32,
                        height: h as u32,
                        rgba: pixels,
                    },
                ));
                shown = true;
            }
        }
        if !shown {
            // Rien de décodable dans la plage : on attend la fin plutôt que de boucler à vide.
            return Ok(());
        }
    }
}
