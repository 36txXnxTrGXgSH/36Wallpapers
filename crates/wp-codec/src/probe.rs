//! Analyse d'un fichier vidéo : métadonnées et vignette.
//!
//! Décodage logiciel volontairement : ces opérations sont ponctuelles (import) et ne
//! doivent pas occuper le décodeur matériel du fond d'écran en cours.

use std::path::Path;

use ffmpeg_next as ffmpeg;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::software::scaling;
use wp_core::library::MediaMeta;

use crate::CodecError;

/// Unités d'horodatage globales d'FFmpeg (microsecondes).
const AV_TIME_BASE: f64 = 1_000_000.0;
/// Position de la vignette dans la vidéo (évite les écrans noirs d'introduction).
const THUMBNAIL_POSITION: f64 = 0.1;
/// En dessous de cette durée (µs), la première image sert de vignette.
const SHORT: i64 = 500_000;
/// Nombre maximal de paquets lus pour obtenir une image décodée.
const MAX_PACKETS: usize = 500;

/// Image RGBA 8 bits, lignes contiguës.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Informations détaillées d'un fichier (fenêtre « Infos » de la bibliothèque).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaInfo {
    /// Conteneur (« QuickTime / MOV », « Matroska / WebM »…).
    pub container: String,
    /// Durée (s), 0 si inconnue (image fixe).
    pub duration: f64,
    /// Débit total (bits/s), 0 si inconnu.
    pub bitrate: u64,
    pub video: Option<VideoStreamInfo>,
    pub audio: Option<AudioStreamInfo>,
    /// Nombre total de pistes (vidéo, audio, sous-titres, données).
    pub streams: usize,
}

/// Piste vidéo.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VideoStreamInfo {
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub pixel_format: String,
    pub bitrate: u64,
}

/// Piste audio.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioStreamInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub bitrate: u64,
}

/// Lit les informations détaillées de `path` (en-têtes seulement, rapide).
#[allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
pub fn media_info(path: &Path) -> Result<MediaInfo, CodecError> {
    crate::player::init_ffmpeg();
    let input = ffmpeg::format::input(path)?;
    let mut info = MediaInfo {
        container: input.format().description().to_owned(),
        duration: input.duration().max(0) as f64 / AV_TIME_BASE,
        bitrate: input.bit_rate().max(0) as u64,
        streams: input.streams().count(),
        ..MediaInfo::default()
    };
    if let Some(stream) = input.streams().best(ffmpeg::media::Type::Video) {
        let parameters = stream.parameters();
        let codec = parameters.id();
        if let Ok(decoder) =
            ffmpeg::codec::Context::from_parameters(parameters).and_then(|c| c.decoder().video())
        {
            let rate = stream.avg_frame_rate();
            info.video = Some(VideoStreamInfo {
                codec: format!("{codec:?}"),
                width: decoder.width(),
                height: decoder.height(),
                fps: if rate.denominator() > 0 {
                    f64::from(rate.numerator()) / f64::from(rate.denominator())
                } else {
                    0.0
                },
                pixel_format: format!("{:?}", decoder.format()),
                bitrate: decoder.bit_rate() as u64,
            });
        }
    }
    if let Some(stream) = input.streams().best(ffmpeg::media::Type::Audio) {
        let parameters = stream.parameters();
        let codec = parameters.id();
        if let Ok(decoder) =
            ffmpeg::codec::Context::from_parameters(parameters).and_then(|c| c.decoder().audio())
        {
            let bitrate = decoder.bit_rate() as u64;
            info.audio = Some(AudioStreamInfo {
                codec: format!("{codec:?}"),
                sample_rate: decoder.rate(),
                channels: decoder.channels(),
                bitrate,
            });
        }
    }
    Ok(info)
}

/// Lit les métadonnées (durée, définition, cadence, codec) sans décoder.
pub fn probe(path: &Path) -> Result<MediaMeta, CodecError> {
    crate::player::init_ffmpeg();
    let input = ffmpeg::format::input(path)?;
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .ok_or(CodecError::NoVideoStream)?;
    let parameters = stream.parameters();
    let codec = format!("{:?}", parameters.id());
    let decoder = ffmpeg::codec::Context::from_parameters(parameters)?
        .decoder()
        .video()?;

    #[allow(clippy::cast_precision_loss)] // durées < 2^53 µs
    let duration = if input.duration() > 0 {
        input.duration() as f64 / AV_TIME_BASE
    } else {
        let tb = stream.time_base();
        let tb = f64::from(tb.numerator()) / f64::from(tb.denominator().max(1));
        (stream.duration().max(0) as f64) * tb
    };
    let rate = stream.avg_frame_rate();
    let fps = if rate.denominator() > 0 {
        f64::from(rate.numerator()) / f64::from(rate.denominator())
    } else {
        0.0
    };
    let has_audio = input.streams().best(ffmpeg::media::Type::Audio).is_some();
    Ok(MediaMeta {
        duration,
        width: decoder.width(),
        height: decoder.height(),
        fps,
        codec,
        has_audio,
    })
}

/// Décode une image vers 10 % de la vidéo et la réduit à `max_width` pixels de large.
pub fn thumbnail(path: &Path, max_width: u32) -> Result<Thumbnail, CodecError> {
    crate::player::init_ffmpeg();
    let mut input = ffmpeg::format::input(path)?;
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .ok_or(CodecError::NoVideoStream)?;
    let index = stream.index();
    let mut decoder = ffmpeg::codec::Context::from_parameters(stream.parameters())?
        .decoder()
        .video()?;

    // FFmpeg voit une image JPEG comme une vidéo d'une image (0,04 s) : la chercher plus
    // loin que le début, c'est passer après la fin.
    let short = input.duration() < SHORT;
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let target = (input.duration() as f64 * THUMBNAIL_POSITION) as i64;
    if target > 0 && !short && input.seek(target, ..target).is_err() {
        tracing::debug!(fichier = %path.display(), "positionnement impossible, première image utilisée");
    }
    // Vignette : la première image après l'image clé suffit.
    let frame = first_frame_after(&mut input, &mut decoder, index, None)?;
    scale_to_rgba(&frame, max_width)
}

/// Image **exacte** à `seconds` du début de la vidéo, réduite à `max_width` pixels
/// (aperçu du début de boucle dans l'éditeur). Décodage logiciel.
pub fn frame_at(path: &Path, seconds: f64, max_width: u32) -> Result<Thumbnail, CodecError> {
    crate::player::init_ffmpeg();
    let mut input = ffmpeg::format::input(path)?;
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .ok_or(CodecError::NoVideoStream)?;
    let index = stream.index();
    let tb = stream.time_base();
    let tb = f64::from(tb.numerator()) / f64::from(tb.denominator().max(1));
    #[allow(clippy::cast_precision_loss)] // horodatages < 2^53
    let start = if stream.start_time() > 0 {
        stream.start_time() as f64 * tb
    } else {
        0.0
    };
    let mut decoder = ffmpeg::codec::Context::from_parameters(stream.parameters())?
        .decoder()
        .video()?;
    #[allow(clippy::cast_possible_truncation)] // secondes → µs
    let target = (seconds.max(0.0) * AV_TIME_BASE) as i64;
    if target > 0 {
        input.seek(target, ..target)?;
    }
    let wanted = (seconds.max(0.0) + start) / tb;
    let frame = first_frame_after(&mut input, &mut decoder, index, Some(wanted))?;
    scale_to_rgba(&frame, max_width)
}

/// Décode jusqu'à la première image d'horodatage ≥ `min_pts` (ou la première tout court).
/// En fin de fichier, renvoie la dernière image décodée.
fn first_frame_after(
    input: &mut ffmpeg::format::context::Input,
    decoder: &mut ffmpeg::decoder::Video,
    index: usize,
    min_pts: Option<f64>,
) -> Result<ffmpeg::frame::Video, CodecError> {
    let mut frame = ffmpeg::frame::Video::empty();
    let mut got = false;
    #[allow(clippy::cast_precision_loss)] // horodatages < 2^53
    let reached = |f: &ffmpeg::frame::Video| {
        min_pts.is_none_or(|m| f.timestamp().is_none_or(|t| t as f64 + 0.5 >= m))
    };
    for (stream, packet) in input.packets().take(MAX_PACKETS) {
        if stream.index() != index || decoder.send_packet(&packet).is_err() {
            continue;
        }
        while decoder.receive_frame(&mut frame).is_ok() {
            got = true;
            if reached(&frame) {
                return Ok(frame);
            }
        }
    }
    let _ = decoder.send_eof();
    while decoder.receive_frame(&mut frame).is_ok() {
        got = true;
        if reached(&frame) {
            break;
        }
    }
    if got {
        Ok(frame)
    } else {
        Err(CodecError::NoVideoStream)
    }
}

/// Réduit une image décodée en RGBA, `max_width` pixels de large au plus.
/// Vidéo HDR10 (courbe PQ) : ramène des pixels RGBA (valeurs PQ) en SDR, comme le fond
/// d'écran (`wp_core::frame::pq_to_sdr`), pour les vignettes, aperçus et exports.
pub(crate) fn tonemap_if_pq(frame: &ffmpeg::frame::Video, rgba: &mut [u8]) {
    if frame.color_transfer_characteristic() != ffmpeg::color::TransferCharacteristic::SMPTE2084 {
        return;
    }
    // Table par composante : la conversion est faite canal par canal.
    for px in rgba.as_chunks_mut::<4>().0 {
        let c = [0, 1, 2].map(|i| f32::from(px[i]) / 255.0);
        let out = wp_core::frame::pq_to_sdr(c);
        for i in 0..3 {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                px[i] = (out[i] * 255.0).round() as u8;
            }
        }
    }
}

fn scale_to_rgba(frame: &ffmpeg::frame::Video, max_width: u32) -> Result<Thumbnail, CodecError> {
    let (w, h) = (frame.width(), frame.height());
    if w == 0 || h == 0 {
        return Err(CodecError::InvalidSize(w, h));
    }
    let (tw, th) = thumbnail_size(w, h, max_width);
    let mut scaler = scaling::Context::get(
        frame.format(),
        w,
        h,
        Pixel::RGBA,
        tw,
        th,
        scaling::Flags::BILINEAR,
    )?;
    let mut rgba = ffmpeg::frame::Video::empty();
    scaler.run(frame, &mut rgba)?;

    // Recopie sans le remplissage de fin de ligne (stride) d'FFmpeg.
    let row = tw as usize * 4;
    let stride = rgba.stride(0);
    let data = rgba.data(0);
    let mut packed = Vec::with_capacity(row * th as usize);
    for y in 0..th as usize {
        packed.extend_from_slice(&data[y * stride..y * stride + row]);
    }
    tonemap_if_pq(frame, &mut packed);
    Ok(Thumbnail {
        width: tw,
        height: th,
        rgba: packed,
    })
}

/// Taille de vignette : largeur ≤ `max_width`, proportions conservées, dimensions paires.
fn thumbnail_size(width: u32, height: u32, max_width: u32) -> (u32, u32) {
    let tw = width.min(max_width.max(2));
    let th = (u64::from(height) * u64::from(tw) / u64::from(width.max(1))).max(2);
    let th = u32::try_from(th).unwrap_or(u32::MAX);
    (tw & !1, th & !1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_sizes() {
        assert_eq!(thumbnail_size(1920, 1080, 320), (320, 180));
        assert_eq!(thumbnail_size(200, 100, 320), (200, 100));
        assert_eq!(thumbnail_size(1080, 1920, 320), (320, 568));
        assert_eq!(thumbnail_size(3, 1, 320), (2, 2));
    }

    #[test]
    fn a_jpeg_picture_has_a_thumbnail() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/essai.jpg");
        let meta = probe(&path).unwrap();
        assert_eq!((meta.width, meta.height), (48, 64));
        let thumb = thumbnail(&path, 320).unwrap();
        assert_eq!((thumb.width, thumb.height), (48, 64));
        assert!(thumb.rgba[0] > 150 && thumb.rgba[1] < 90, "rouge attendu");
    }

    #[test]
    #[ignore = "nécessite donnees/test/test_1080p60.mp4"]
    fn probe_and_thumbnail_test_video() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../donnees/test/test_1080p60.mp4");
        let meta = probe(&path).unwrap();
        assert_eq!((meta.width, meta.height), (1920, 1080));
        assert!((meta.duration - 20.0).abs() < 0.2, "{}", meta.duration);
        assert!((meta.fps - 60.0).abs() < 0.1);
        let thumb = thumbnail(&path, 320).unwrap();
        assert_eq!((thumb.width, thumb.height), (320, 180));
        assert_eq!(thumb.rgba.len(), 320 * 180 * 4);
        // Image exacte à 5 s (la vidéo de test n'a pas d'image clé à 5 s).
        let at = frame_at(&path, 5.0, 320).unwrap();
        assert_eq!((at.width, at.height), (320, 180));
        assert_ne!(at.rgba, thumb.rgba);
    }
}
