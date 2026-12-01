//! Décodage du son d'un fond d'écran : flux audio du fichier → stéréo `f32` entrelacé au
//! débit de la carte son, avec repositionnement (boucles, recalage sur la vidéo).
//!
//! La lecture elle-même (WASAPI, synchronisation, volume, ducking) est orchestrée par
//! l'appli ; ce module ne fait que fournir des échantillons horodatés.

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use ffmpeg_next as ffmpeg;
use ffmpeg_next::format::Sample;
use ffmpeg_next::format::sample::Type as SampleType;
use ffmpeg_next::software::resampling;
use ffmpeg_next::{ChannelLayout, frame};

use crate::CodecError;
use crate::player::init_ffmpeg;

/// Unités de `AV_TIME_BASE` par seconde.
const AV_TIME_BASE: f64 = 1_000_000.0;

/// Canaux produits (stéréo).
pub const AUDIO_CHANNELS: usize = 2;

/// Instant de référence publié par le lecteur vidéo à chaque image affichée : le son se
/// cale dessus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SyncPoint {
    /// Moment où l'image a été publiée.
    pub at: Instant,
    /// Temps média de l'image (s), depuis la première image du fichier.
    pub media: f64,
    /// Horodatage absolu (s) de la première image : origine du temps média.
    pub origin: f64,
    /// Vitesse de lecture.
    pub speed: f64,
}

impl SyncPoint {
    /// Temps média attendu à l'instant `now`.
    pub fn media_at(&self, now: Instant) -> f64 {
        let elapsed = now.saturating_duration_since(self.at).as_secs_f64();
        self.media + elapsed * self.speed
    }
}

/// Dernier point de synchronisation publié par le lecteur vidéo.
#[derive(Debug, Default)]
pub struct PlaybackSync {
    point: Mutex<Option<SyncPoint>>,
}

impl PlaybackSync {
    pub fn set(&self, point: SyncPoint) {
        *self.point.lock().unwrap_or_else(PoisonError::into_inner) = Some(point);
    }

    pub fn get(&self) -> Option<SyncPoint> {
        *self.point.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Décodeur audio d'un fichier vidéo.
pub struct AudioDecoder {
    input: ffmpeg::format::context::Input,
    decoder: ffmpeg::decoder::Audio,
    stream_index: usize,
    time_base: f64,
    rate: u32,
    resampler: Option<resampling::Context>,
    decoded: frame::Audio,
    converted: frame::Audio,
    /// Fin du fichier atteinte (plus de paquets à lire).
    eof: bool,
}

impl std::fmt::Debug for AudioDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioDecoder")
            .field("stream_index", &self.stream_index)
            .field("rate", &self.rate)
            .finish_non_exhaustive()
    }
}

impl AudioDecoder {
    /// Ouvre le flux audio de `path`, converti en stéréo `f32` à `rate` Hz.
    /// `None` si le fichier n'a pas de son.
    pub fn open(path: &Path, rate: u32) -> Result<Option<Self>, CodecError> {
        init_ffmpeg();
        let input = ffmpeg::format::input(path)?;
        let Some(stream) = input.streams().best(ffmpeg::media::Type::Audio) else {
            return Ok(None);
        };
        let stream_index = stream.index();
        let time_base = rational(stream.time_base()).unwrap_or(1.0 / f64::from(rate.max(1)));
        let context = ffmpeg::codec::Context::from_parameters(stream.parameters())?;
        let decoder = context.decoder().audio()?;
        Ok(Some(Self {
            input,
            decoder,
            stream_index,
            time_base,
            rate,
            resampler: None,
            decoded: frame::Audio::empty(),
            converted: frame::Audio::empty(),
            eof: false,
        }))
    }

    /// Débit de sortie (Hz).
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Se place juste avant `seconds` (temps absolu du fichier). Les échantillons
    /// antérieurs sont à écarter par l'appelant grâce à leur horodatage.
    pub fn seek(&mut self, seconds: f64) -> Result<(), CodecError> {
        #[allow(clippy::cast_possible_truncation)] // secondes → µs
        let target = (seconds.max(0.0) * AV_TIME_BASE) as i64;
        self.input.seek(target, ..target)?;
        self.decoder.flush();
        // Le rééchantillonneur garde quelques échantillons en réserve : on repart à neuf.
        self.resampler = None;
        self.eof = false;
        Ok(())
    }

    /// Décode le bloc suivant et l'ajoute à `out` (stéréo entrelacé). Renvoie l'horodatage
    /// absolu (s) de son premier échantillon, ou `None` en fin de fichier.
    pub fn next_block(&mut self, out: &mut Vec<f32>) -> Result<Option<f64>, CodecError> {
        loop {
            if self.decoder.receive_frame(&mut self.decoded).is_ok() {
                if let Some(pts) = self.convert(out)? {
                    return Ok(Some(pts));
                }
                continue;
            }
            if self.eof {
                return Ok(None);
            }
            // Paquet suivant du flux audio.
            let mut sent = false;
            for (stream, packet) in self.input.packets() {
                if stream.index() != self.stream_index {
                    continue;
                }
                if self.decoder.send_packet(&packet).is_ok() {
                    sent = true;
                    break;
                }
            }
            if !sent {
                self.eof = true;
                let _ = self.decoder.send_eof();
            }
        }
    }

    /// Convertit l'image audio décodée ; `None` si elle est vide.
    fn convert(&mut self, out: &mut Vec<f32>) -> Result<Option<f64>, CodecError> {
        if self.decoded.samples() == 0 {
            return Ok(None);
        }
        #[allow(clippy::cast_precision_loss)] // horodatages < 2^53
        let pts = self
            .decoded
            .timestamp()
            .map_or(0.0, |t| t as f64 * self.time_base);
        let mut layout = self.decoded.channel_layout();
        if layout.is_empty() {
            layout = ChannelLayout::default(i32::from(self.decoded.channels().max(1)));
        }
        let (format, rate) = (self.decoded.format(), self.decoded.rate());
        let stale = self.resampler.as_ref().is_none_or(|r| {
            let input = r.input();
            input.format != format || input.rate != rate || input.channel_layout != layout
        });
        if stale {
            self.resampler = Some(resampling::Context::get(
                format,
                layout,
                rate,
                Sample::F32(SampleType::Packed),
                ChannelLayout::STEREO,
                self.rate,
            )?);
        }
        let Some(resampler) = self.resampler.as_mut() else {
            return Ok(None);
        };
        // Le rééchantillonneur réutilise `converted` : on lui laisse fixer la taille.
        self.decoded.set_channel_layout(layout);
        resampler.run(&self.decoded, &mut self.converted)?;
        let samples = self.converted.samples() * AUDIO_CHANNELS;
        if samples == 0 {
            return Ok(None);
        }
        let data = self.converted.data(0);
        out.extend(
            data.as_chunks::<4>()
                .0
                .iter()
                .take(samples)
                .map(|b| f32::from_ne_bytes(*b)),
        );
        Ok(Some(pts))
    }
}

fn rational(r: ffmpeg::Rational) -> Option<f64> {
    (r.numerator() > 0 && r.denominator() > 0)
        .then(|| f64::from(r.numerator()) / f64::from(r.denominator()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_video() -> Option<std::path::PathBuf> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../donnees/test/test_1080p60_son.mp4");
        path.exists().then_some(path)
    }

    #[test]
    fn sync_point_extrapolates_with_speed() {
        let at = Instant::now();
        let p = SyncPoint {
            at,
            media: 3.0,
            origin: 0.0,
            speed: 2.0,
        };
        let later = at + std::time::Duration::from_millis(500);
        assert!((p.media_at(later) - 4.0).abs() < 1e-9);
        // Un instant antérieur ne recule pas.
        assert!((p.media_at(at) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn decodes_and_seeks_test_video_audio() {
        let Some(path) = test_video() else {
            eprintln!("vidéo de test absente, test ignoré");
            return;
        };
        let Some(mut dec) = AudioDecoder::open(&path, 48_000).unwrap() else {
            eprintln!("vidéo de test sans son, test ignoré");
            return;
        };
        let mut out = Vec::new();
        let first = dec.next_block(&mut out).unwrap().unwrap();
        assert!(first < 0.1, "premier bloc à {first}");
        assert!(!out.is_empty() && out.len() % AUDIO_CHANNELS == 0);
        dec.seek(5.0).unwrap();
        out.clear();
        let pts = dec.next_block(&mut out).unwrap().unwrap();
        assert!((4.0..=5.05).contains(&pts), "après seek : {pts}");
    }
}
