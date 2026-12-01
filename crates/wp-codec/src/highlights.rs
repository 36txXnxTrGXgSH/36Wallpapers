//! Analyse d'un fichier pour y trouver les moments forts (voir `wp_core::highlights`) :
//! volume sonore par tranche de 0,25 s et changement d'image entre images clés.
//! Rapide : le son est décodé à 16 kHz et seules les images clés sont décodées.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use ffmpeg_next as ffmpeg;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::software::scaling;
use wp_core::highlights::{self, BLOCK, Highlight};

use crate::CodecError;
use crate::audio::{AUDIO_CHANNELS, AudioDecoder};

const RATE: u32 = 16_000;
const THUMB: (u32, u32) = (64, 36);

/// Cherche au plus `max` moments forts de `window` secondes dans `path`.
/// `progress` reçoit l'avancement en millièmes ; `cancel` interrompt l'analyse.
pub fn find_highlights(
    path: &Path,
    window: f64,
    max: usize,
    progress: &AtomicU32,
    cancel: &AtomicBool,
) -> Result<Vec<Highlight>, CodecError> {
    crate::player::init_ffmpeg();
    let input = ffmpeg::format::input(path)?;
    #[allow(clippy::cast_precision_loss)]
    let duration = input.duration().max(0) as f64 / 1_000_000.0;
    drop(input);
    if duration <= 1.0 {
        return Ok(Vec::new());
    }
    let loudness = audio_levels(path, duration, progress, cancel)?;
    let visual = visual_changes(path, duration, progress, cancel)?;
    progress.store(1000, Ordering::Relaxed);
    Ok(highlights::pick(&loudness, &visual, duration, window, max))
}

/// Volume (dB) de chaque tranche ; vide si la vidéo n'a pas de son.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn audio_levels(
    path: &Path,
    duration: f64,
    progress: &AtomicU32,
    cancel: &AtomicBool,
) -> Result<Vec<f32>, CodecError> {
    let Some(mut dec) = AudioDecoder::open(path, RATE)? else {
        return Ok(Vec::new());
    };
    let blocks = (duration / BLOCK).ceil() as usize;
    let mut sums = vec![0.0f64; blocks];
    let mut counts = vec![0usize; blocks];
    let mut buf = Vec::new();
    let mut origin = None;
    while let Some(pts) = {
        buf.clear();
        dec.next_block(&mut buf)?
    } {
        if cancel.load(Ordering::Relaxed) {
            return Err(CodecError::Cancelled);
        }
        let t0 = pts - *origin.get_or_insert(pts);
        for (i, frame) in buf.chunks(AUDIO_CHANNELS).enumerate() {
            let t = t0 + i as f64 / f64::from(RATE);
            let b = (t / BLOCK) as usize;
            if b < blocks {
                let m = frame.iter().map(|v| f64::from(*v)).sum::<f64>() / AUDIO_CHANNELS as f64;
                sums[b] += m * m;
                counts[b] += 1;
            }
        }
        progress.store(
            ((t0 / duration) * 500.0).min(500.0) as u32,
            Ordering::Relaxed,
        );
    }
    Ok(sums
        .iter()
        .zip(&counts)
        .map(|(s, n)| {
            let rms = if *n > 0 { (s / *n as f64).sqrt() } else { 0.0 };
            (20.0 * rms.max(1e-5).log10()) as f32
        })
        .collect())
}

/// Changement d'image (0..1) entre images clés successives, réduites à 64×36 en gris.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn visual_changes(
    path: &Path,
    duration: f64,
    progress: &AtomicU32,
    cancel: &AtomicBool,
) -> Result<Vec<(f64, f32)>, CodecError> {
    let mut input = ffmpeg::format::input(path)?;
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .ok_or(CodecError::NoVideoStream)?;
    let index = stream.index();
    let tb = stream.time_base();
    let tb = f64::from(tb.numerator()) / f64::from(tb.denominator().max(1));
    let start = if stream.start_time() == i64::MIN {
        0
    } else {
        stream.start_time()
    };
    let mut decoder = ffmpeg::codec::Context::from_parameters(stream.parameters())?
        .decoder()
        .video()?;
    let mut frame = ffmpeg::frame::Video::empty();
    let mut small = ffmpeg::frame::Video::empty();
    let mut scaler: Option<scaling::Context> = None;
    let mut previous: Option<Vec<u8>> = None;
    let mut out = Vec::new();
    for (s, packet) in input.packets() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CodecError::Cancelled);
        }
        if s.index() != index || !packet.is_key() {
            continue;
        }
        if decoder.send_packet(&packet).is_err() {
            continue;
        }
        while decoder.receive_frame(&mut frame).is_ok() {
            if scaler.is_none() {
                scaler = Some(scaling::Context::get(
                    frame.format(),
                    frame.width(),
                    frame.height(),
                    Pixel::GRAY8,
                    THUMB.0,
                    THUMB.1,
                    scaling::Flags::AREA,
                )?);
            }
            let Some(sc) = scaler.as_mut() else { continue };
            if sc.run(&frame, &mut small).is_err() {
                continue;
            }
            let stride = small.stride(0);
            let data = small.data(0);
            let pixels: Vec<u8> = (0..THUMB.1 as usize)
                .flat_map(|y| {
                    data[y * stride..y * stride + THUMB.0 as usize]
                        .iter()
                        .copied()
                })
                .collect();
            let t = frame.timestamp().map_or(0.0, |p| (p - start) as f64 * tb);
            let change = previous.as_ref().map_or(0.0, |prev| {
                let diff: u64 = prev
                    .iter()
                    .zip(&pixels)
                    .map(|(a, b)| u64::from(a.abs_diff(*b)))
                    .sum();
                diff as f32 / (pixels.len() as f32 * 255.0)
            });
            out.push((t, change));
            previous = Some(pixels);
            progress.store(
                (500.0 + (t / duration) * 499.0).min(999.0) as u32,
                Ordering::Relaxed,
            );
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vidéo de test avec un bip par seconde : le son est régulier, l'analyse doit aboutir.
    #[test]
    #[ignore = "nécessite donnees/test/test_1080p60_son.mp4"]
    fn analyses_test_video() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../donnees/test/test_1080p60_son.mp4");
        let progress = AtomicU32::new(0);
        let started = std::time::Instant::now();
        let found = find_highlights(&path, 5.0, 3, &progress, &AtomicBool::new(false)).unwrap();
        println!("{found:?} en {:?}", started.elapsed());
        assert_eq!(progress.load(Ordering::Relaxed), 1000);
        for h in &found {
            assert!(h.start >= 0.0 && h.end <= 20.5 && h.end > h.start);
        }
    }

    /// Analyse d'un fichier choisi : `HIGHLIGHT_FILE=… cargo test -- --ignored analyses_file`.
    #[test]
    #[ignore = "nécessite la variable HIGHLIGHT_FILE"]
    fn analyses_file() {
        let Ok(path) = std::env::var("HIGHLIGHT_FILE") else {
            return;
        };
        let started = std::time::Instant::now();
        let found = find_highlights(
            Path::new(&path),
            10.0,
            6,
            &AtomicU32::new(0),
            &AtomicBool::new(false),
        )
        .unwrap();
        println!("{} moments en {:?}", found.len(), started.elapsed());
        for h in found {
            println!(
                "  {:6.1} – {:6.1} s  pic {:6.1} s  intensité {:.2}",
                h.start, h.end, h.peak, h.score
            );
        }
    }
}
