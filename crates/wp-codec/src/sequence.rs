//! Import d'une **séquence d'images** (dossier d'images numérotées : rendu 3D, timelapse…)
//! en vidéo MP4 H.264, pour l'utiliser comme fond d'écran.
//!
//! Les images sont lues dans l'ordre naturel des noms (« img2 » avant « img10 »), mises à
//! la taille de la première, puis encodées par NVENC (images en RAM) ou, à défaut,
//! OpenH264.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use ffmpeg_next as ffmpeg;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::software::scaling;
use ffmpeg_next::{Dictionary, Rational, codec, encoder, format};
use wp_core::library::natural_cmp;
use wp_core::media::IMAGE_EXTENSIONS;

use crate::CodecError;

/// Images d'un dossier formant une séquence, dans l'ordre naturel. Vide s'il y en a
/// moins de deux.
pub fn sequence_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|e| IMAGE_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
        })
        .collect();
    files.sort_by(|a, b| {
        natural_cmp(
            &a.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            &b.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        )
    });
    if files.len() < 2 { Vec::new() } else { files }
}

/// Décode une image fixe.
fn decode_image(path: &Path) -> Result<ffmpeg::frame::Video, CodecError> {
    let mut input = ffmpeg::format::input(path)?;
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .ok_or(CodecError::NoVideoStream)?;
    let index = stream.index();
    let mut decoder = codec::Context::from_parameters(stream.parameters())?
        .decoder()
        .video()?;
    let mut frame = ffmpeg::frame::Video::empty();
    for (s, packet) in input.packets() {
        if s.index() == index
            && decoder.send_packet(&packet).is_ok()
            && decoder.receive_frame(&mut frame).is_ok()
        {
            return Ok(frame);
        }
    }
    decoder.send_eof()?;
    decoder.receive_frame(&mut frame)?;
    Ok(frame)
}

/// Encode les images de `dir` à `fps` images/s dans `dest` (MP4). `progress` en
/// millièmes ; `cancel` interrompt (fichier partiel supprimé). Renvoie le nombre d'images.
pub fn import_sequence(
    dir: &Path,
    fps: u32,
    dest: &Path,
    progress: &AtomicU32,
    cancel: &AtomicBool,
) -> Result<usize, CodecError> {
    let result = run(dir, fps.clamp(1, 120), dest, progress, cancel);
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result
}

#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
fn run(
    dir: &Path,
    fps: u32,
    dest: &Path,
    progress: &AtomicU32,
    cancel: &AtomicBool,
) -> Result<usize, CodecError> {
    crate::player::init_ffmpeg();
    let files = sequence_files(dir);
    if files.is_empty() {
        return Err(CodecError::Unsupported(
            "le dossier ne contient pas de séquence d'images",
        ));
    }
    let first = decode_image(&files[0])?;
    // Taille paire (4:2:0), plafonnée à la 4K pour rester dans les limites des encodeurs.
    let scale = (3840.0 / f64::from(first.width()))
        .min(2160.0 / f64::from(first.height()))
        .min(1.0);
    let w = ((f64::from(first.width()) * scale) as u32).max(2) & !1;
    let h = ((f64::from(first.height()) * scale) as u32).max(2) & !1;
    let fps_i = i32::try_from(fps).unwrap_or(30);

    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(CodecError::Thread)?;
    }
    let mut output = format::output(dest)?;
    let mut opened = None;
    for name in ["h264_nvenc", "libopenh264"] {
        let Some(codec) = encoder::find_by_name(name) else {
            continue;
        };
        let mut enc = codec::Context::new_with_codec(codec).encoder().video()?;
        enc.set_width(w);
        enc.set_height(h);
        enc.set_format(Pixel::YUV420P);
        enc.set_time_base((1, fps_i));
        enc.set_frame_rate(Some((fps_i, 1)));
        enc.set_bit_rate((f64::from(w) * f64::from(h) * f64::from(fps) * 0.12) as usize);
        enc.set_gop(fps * 2);
        enc.set_flags(codec::Flags::GLOBAL_HEADER);
        let mut options = Dictionary::new();
        if name == "h264_nvenc" {
            options.set("preset", "p6");
        }
        match enc.open_with(options) {
            Ok(enc) => {
                tracing::info!(encodeur = name, images = files.len(), "import de séquence");
                opened = Some((codec, enc));
                break;
            }
            Err(err) => tracing::info!(encodeur = name, %err, "encodeur indisponible"),
        }
    }
    let (codec, mut enc) = opened.ok_or(CodecError::EncoderMissing("h264"))?;
    let tb = Rational::new(1, fps_i);
    let index = {
        let mut st = output.add_stream(codec)?;
        st.set_parameters(codec::Parameters::from(&*enc));
        st.set_time_base(tb);
        st.index()
    };
    let mut opts = Dictionary::new();
    opts.set("movflags", "+faststart");
    output.write_header_with(opts)?;
    let stream_tb = output.stream(index).map_or(tb, |s| s.time_base());

    let mut packet = ffmpeg::Packet::empty();
    let mut yuv = ffmpeg::frame::Video::empty();
    let mut scaler: Option<(Pixel, u32, u32, scaling::Context)> = None;
    let mut write = |enc: &mut encoder::Video,
                     output: &mut format::context::Output|
     -> Result<(), CodecError> {
        while enc.receive_packet(&mut packet).is_ok() {
            packet.set_stream(index);
            packet.rescale_ts(tb, stream_tb);
            packet.write_interleaved(output)?;
        }
        Ok(())
    };
    for (i, file) in files.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CodecError::Cancelled);
        }
        let image = if i == 0 {
            first.clone()
        } else {
            decode_image(file)?
        };
        let key = (image.format(), image.width(), image.height());
        if scaler
            .as_ref()
            .is_none_or(|(f, sw, sh, _)| (*f, *sw, *sh) != key)
        {
            scaler = Some((
                key.0,
                key.1,
                key.2,
                scaling::Context::get(
                    key.0,
                    key.1,
                    key.2,
                    Pixel::YUV420P,
                    w,
                    h,
                    scaling::Flags::BICUBIC,
                )?,
            ));
        }
        if let Some((_, _, _, sc)) = scaler.as_mut() {
            sc.run(&image, &mut yuv)?;
        }
        yuv.set_pts(Some(i64::try_from(i).unwrap_or(0)));
        enc.send_frame(&yuv)?;
        write(&mut enc, &mut output)?;
        progress.store(
            ((i + 1) as f64 / files.len() as f64 * 999.0) as u32,
            Ordering::Relaxed,
        );
    }
    enc.send_eof()?;
    write(&mut enc, &mut output)?;
    output.write_trailer()?;
    progress.store(1000, Ordering::Relaxed);
    Ok(files.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Séquence fabriquée à partir de la vidéo de test (60 images PNG), encodée à 30 i/s.
    #[test]
    #[ignore = "nécessite bin/ffmpeg/bin/ffmpeg.exe et donnees/test/test_1080p60.mp4"]
    fn imports_png_sequence() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = std::env::temp_dir().join(format!("36wp-sequence-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let status = std::process::Command::new(root.join("bin/ffmpeg/bin/ffmpeg.exe"))
            .args(["-v", "error", "-i"])
            .arg(root.join("donnees/test/test_1080p60.mp4"))
            .args(["-frames:v", "60", "-vf", "scale=640:-2"])
            .arg(dir.join("rendu_%d.png"))
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(sequence_files(&dir).len(), 60);
        // Ordre naturel : rendu_2 avant rendu_10.
        let names: Vec<String> = sequence_files(&dir)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert!(
            names.iter().position(|n| n == "rendu_2.png")
                < names.iter().position(|n| n == "rendu_10.png")
        );
        let dest = dir.join("sortie.mp4");
        let n =
            import_sequence(&dir, 30, &dest, &AtomicU32::new(0), &AtomicBool::new(false)).unwrap();
        assert_eq!(n, 60);
        let meta = crate::probe(&dest).unwrap();
        assert!((meta.duration - 2.0).abs() < 0.1, "{meta:?}");
        assert_eq!(meta.width, 640);
        let _ = std::fs::remove_dir_all(dir);
    }
}
