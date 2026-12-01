//! Export d'un fond d'écran **tel qu'il est affiché** — découpe, vitesse, cadrage,
//! couleurs, flou, vignettage, fondu de boucle — en MP4 (H.264 NVENC + AAC) ou WebM
//! (VP9 + Opus), pour le partager ou l'utiliser ailleurs.
//!
//! Les effets sont calculés sur le CPU par [`wp_core::effects::render`], identique au
//! shader du fond d'écran ; l'encodage MP4 passe par NVENC. Compter quelques secondes
//! par seconde de vidéo en 4K, bien moins en 1080p.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use ffmpeg_next as ffmpeg;
use ffmpeg_next::format::sample::Type as SampleType;
use ffmpeg_next::format::{Pixel, Sample};
use ffmpeg_next::software::scaling;
use ffmpeg_next::{ChannelLayout, Dictionary, Rational, codec, encoder, format};
use wp_core::effects::{self, RgbaImage, WallpaperSettings};

use crate::CodecError;
use crate::audio::{AUDIO_CHANNELS, AudioDecoder};

const AV_TIME_BASE: f64 = 1_000_000.0;
const AUDIO_RATE: u32 = 48_000;

/// Format de sortie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    /// H.264 (NVENC) + AAC : lisible partout.
    Mp4,
    /// VP9 + Opus : pour le web.
    WebM,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::WebM => "webm",
        }
    }
}

/// Options d'export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportOptions {
    pub format: ExportFormat,
    /// Définition de sortie (`None` : celle de la source).
    pub size: Option<(u32, u32)>,
    /// Garder le son (ignoré si la vidéo est muette, coupée ou accélérée).
    pub audio: bool,
}

/// Bilan d'un export.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportReport {
    pub frames: u64,
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
    pub audio: bool,
}

/// Exporte `src` avec les réglages `s` vers `dest`. `progress` reçoit l'avancement en
/// millièmes ; `cancel` interrompt l'export (le fichier partiel est supprimé).
pub fn export(
    src: &Path,
    dest: &Path,
    s: &WallpaperSettings,
    options: ExportOptions,
    progress: &AtomicU32,
    cancel: &AtomicBool,
) -> Result<ExportReport, CodecError> {
    let result = run(src, dest, s, options, progress, cancel);
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result
}

fn rational(r: Rational) -> Option<f64> {
    (r.numerator() > 0 && r.denominator() > 0)
        .then(|| f64::from(r.numerator()) / f64::from(r.denominator()))
}

#[allow(clippy::too_many_lines)] // une seule boucle de traitement, plus lisible d'un bloc
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn run(
    src: &Path,
    dest: &Path,
    s: &WallpaperSettings,
    options: ExportOptions,
    progress: &AtomicU32,
    cancel: &AtomicBool,
) -> Result<ExportReport, CodecError> {
    crate::player::init_ffmpeg();
    let mut input = ffmpeg::format::input(src)?;
    let stream = input
        .streams()
        .best(ffmpeg::media::Type::Video)
        .ok_or(CodecError::NoVideoStream)?;
    let index = stream.index();
    let time_base = rational(stream.time_base()).unwrap_or(1.0 / 90_000.0);
    let origin = if stream.start_time() == i64::MIN {
        0.0
    } else {
        stream.start_time() as f64 * time_base
    };
    let source_fps = rational(stream.avg_frame_rate()).unwrap_or(30.0);
    let duration = (input.duration().max(0) as f64) / AV_TIME_BASE;
    let mut context = codec::Context::from_parameters(stream.parameters())?;
    let mut threading = codec::threading::Config::default();
    threading.kind = codec::threading::Type::Frame;
    threading.count = 0;
    context.set_threading(threading);
    let mut decoder = context.decoder().video()?;
    if duration <= 0.05 {
        return Err(CodecError::Unsupported(
            "image fixe : rien à exporter en vidéo",
        ));
    }

    let start = s.trim_start;
    let end = s
        .trim_end
        .unwrap_or(duration)
        .min(duration.max(start + 0.1));
    let speed = f64::from(s.speed).max(0.1);
    let out_seconds = (end - start) / speed;
    // Cadence de sortie : celle de la source, plafonnée à 60 i/s.
    let out_fps = source_fps.round().clamp(1.0, 60.0) as i32;
    let (sw, sh) = (decoder.width(), decoder.height());
    let (ow, oh) = options.size.unwrap_or((sw, sh));
    // Les encodeurs exigent des dimensions paires.
    let (ow, oh) = ((ow.max(2)) & !1, (oh.max(2)) & !1);

    // --- Sortie ---
    let mut output = format::output(dest)?;
    let (video_name, audio_codec) = match options.format {
        ExportFormat::Mp4 => ("h264_nvenc", "aac"),
        ExportFormat::WebM => ("libvpx-vp9", "libopus"),
    };
    let video_codec =
        encoder::find_by_name(video_name).ok_or(CodecError::EncoderMissing(video_name))?;
    let mut venc = codec::Context::new_with_codec(video_codec)
        .encoder()
        .video()?;
    venc.set_width(ow);
    venc.set_height(oh);
    venc.set_format(Pixel::YUV420P);
    venc.set_time_base((1, out_fps));
    venc.set_frame_rate(Some((out_fps, 1)));
    venc.set_gop(u32::try_from(out_fps).unwrap_or(30) * 2);
    venc.set_flags(codec::Flags::GLOBAL_HEADER);
    let mut vopts = Dictionary::new();
    match options.format {
        ExportFormat::Mp4 => {
            // ~0,12 bit par pixel : très bonne qualité pour un fond d'écran.
            let bitrate = (f64::from(ow) * f64::from(oh) * f64::from(out_fps) * 0.12) as usize;
            venc.set_bit_rate(bitrate.max(2_000_000));
            venc.set_max_bit_rate(bitrate.max(2_000_000) * 3 / 2);
            vopts.set("preset", "p6");
            vopts.set("rc", "vbr");
            vopts.set("spatial-aq", "1");
        }
        ExportFormat::WebM => {
            venc.set_bit_rate(0);
            vopts.set("crf", "31");
            vopts.set("deadline", "good");
            vopts.set("cpu-used", "4");
            vopts.set("row-mt", "1");
        }
    }
    let mut venc = venc.open_with(vopts)?;
    let video_tb = Rational::new(1, out_fps);
    let video_index = {
        let mut st = output.add_stream(video_codec)?;
        st.set_parameters(codec::Parameters::from(&*venc));
        st.set_time_base(video_tb);
        st.index()
    };

    // Son : seulement à vitesse normale et non coupé.
    let want_audio = options.audio && !s.muted && (speed - 1.0).abs() < 0.01 && s.volume > 0.0;
    let mut audio = if want_audio {
        match AudioDecoder::open(src, AUDIO_RATE)? {
            Some(mut dec) => {
                dec.seek(start + origin)?;
                let packed = options.format == ExportFormat::WebM;
                let codec = encoder::find_by_name(audio_codec)
                    .ok_or(CodecError::EncoderMissing(audio_codec))?;
                let mut aenc = codec::Context::new_with_codec(codec).encoder().audio()?;
                let layout = ChannelLayout::STEREO;
                let format = Sample::F32(if packed {
                    SampleType::Packed
                } else {
                    SampleType::Planar
                });
                aenc.set_rate(AUDIO_RATE as i32);
                aenc.set_channel_layout(layout);
                aenc.set_format(format);
                aenc.set_bit_rate(if packed { 128_000 } else { 160_000 });
                aenc.set_time_base((1, AUDIO_RATE as i32));
                aenc.set_flags(codec::Flags::GLOBAL_HEADER);
                let aenc = aenc.open()?;
                let frame_size = usize::try_from(aenc.frame_size()).unwrap_or(960).max(1);
                let index = {
                    let mut st = output.add_stream(codec)?;
                    st.set_parameters(codec::Parameters::from(&*aenc));
                    st.set_time_base(Rational::new(1, AUDIO_RATE as i32));
                    st.index()
                };
                Some(AudioOut {
                    decoder: dec,
                    encoder: aenc,
                    format,
                    layout,
                    frame_size,
                    index,
                    pending: VecDeque::new(),
                    written: 0,
                    pos: start,
                    done: false,
                    volume: s.volume,
                    scratch: Vec::new(),
                })
            }
            None => None,
        }
    } else {
        None
    };

    let mut mux_opts = Dictionary::new();
    if options.format == ExportFormat::Mp4 {
        mux_opts.set("movflags", "+faststart");
    }
    output.write_header_with(mux_opts)?;
    let video_stream_tb = output
        .stream(video_index)
        .map_or(video_tb, |st| st.time_base());
    let audio_stream_tb = audio
        .as_ref()
        .and_then(|a| output.stream(a.index))
        .map_or(Rational::new(1, AUDIO_RATE as i32), |st| st.time_base());

    // --- Traitement ---
    #[allow(clippy::cast_possible_truncation)]
    let target = (start.max(0.0) * AV_TIME_BASE) as i64;
    if target > 0 {
        input.seek(target, ..target)?;
    }
    let mut decoded = ffmpeg::frame::Video::empty();
    let mut to_rgba: Option<scaling::Context> = None;
    let mut to_yuv = scaling::Context::get(
        Pixel::RGBA,
        ow,
        oh,
        Pixel::YUV420P,
        ow,
        oh,
        scaling::Flags::BILINEAR,
    )?;
    let mut rgba_frame = ffmpeg::frame::Video::empty();
    let mut out_rgba = ffmpeg::frame::Video::new(Pixel::RGBA, ow, oh);
    let mut yuv = ffmpeg::frame::Video::empty();
    let mut image = RgbaImage {
        width: sw,
        height: sh,
        pixels: Vec::new(),
    };
    let mut first: Option<RgbaImage> = None;
    let mut rendered = Vec::new();
    let mut packet = ffmpeg::Packet::empty();
    let frame_duration = 1.0 / source_fps.max(1.0);
    let mut next_slot: i64 = 0;
    let total_slots = (out_seconds * f64::from(out_fps)).round().max(1.0) as i64;
    let mut finished = false;

    let mut emit = |output: &mut format::context::Output,
                    venc: &mut encoder::Video,
                    yuv: &mut ffmpeg::frame::Video,
                    pts: i64|
     -> Result<(), CodecError> {
        yuv.set_pts(Some(pts));
        venc.send_frame(yuv)?;
        while venc.receive_packet(&mut packet).is_ok() {
            packet.set_stream(video_index);
            packet.rescale_ts(video_tb, video_stream_tb);
            packet.write_interleaved(output)?;
        }
        Ok(())
    };

    'outer: for (stream, pkt) in input.packets() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CodecError::Cancelled);
        }
        if stream.index() != index || decoder.send_packet(&pkt).is_err() {
            continue;
        }
        while decoder.receive_frame(&mut decoded).is_ok() {
            let rel = decoded
                .timestamp()
                .map_or(start, |t| t as f64 * time_base - origin);
            if rel + frame_duration / 2.0 < start {
                continue;
            }
            if rel >= end || next_slot >= total_slots {
                finished = true;
                break 'outer;
            }
            // Créneaux de sortie couverts par cette image (accéléré : certains sautés ;
            // ralenti : image répétée).
            let slot_media = |i: i64| start + i as f64 / f64::from(out_fps) * speed;
            if slot_media(next_slot) >= rel + frame_duration {
                continue;
            }
            // Image source en RGBA.
            let (fmt, w, h) = (decoded.format(), decoded.width(), decoded.height());
            if to_rgba.is_none() {
                to_rgba = Some(scaling::Context::get(
                    fmt,
                    w,
                    h,
                    Pixel::RGBA,
                    w,
                    h,
                    scaling::Flags::BILINEAR,
                )?);
            }
            if let Some(ctx) = to_rgba.as_mut() {
                ctx.run(&decoded, &mut rgba_frame)?;
            }
            copy_out(&rgba_frame, &mut image);
            crate::probe::tonemap_if_pq(&decoded, &mut image.pixels);
            if first.is_none() {
                first = Some(image.clone());
            }
            let fade_len = f64::from(s.loop_fade);
            let fade = if fade_len > 0.0 {
                ((rel - (end - fade_len)) / fade_len).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            effects::render(
                &image,
                first.as_ref().map(|f| (f, fade)),
                (ow, oh),
                s,
                &mut rendered,
            );
            copy_in(&rendered, &mut out_rgba, ow, oh);
            to_yuv.run(&out_rgba, &mut yuv)?;
            while next_slot < total_slots && slot_media(next_slot) < rel + frame_duration {
                emit(&mut output, &mut venc, &mut yuv, next_slot)?;
                next_slot += 1;
                // Son jusqu'à l'instant de cette image.
                if let Some(a) = audio.as_mut() {
                    a.pump(
                        &mut output,
                        start + next_slot as f64 / f64::from(out_fps),
                        end,
                        origin,
                        audio_stream_tb,
                    )?;
                }
            }
            progress.store(
                ((next_slot as f64 / total_slots as f64) * 1000.0).min(999.0) as u32,
                Ordering::Relaxed,
            );
        }
    }
    let _ = finished;

    // Vidage des encodeurs.
    venc.send_eof()?;
    let mut packet = ffmpeg::Packet::empty();
    while venc.receive_packet(&mut packet).is_ok() {
        packet.set_stream(video_index);
        packet.rescale_ts(video_tb, video_stream_tb);
        packet.write_interleaved(&mut output)?;
    }
    let has_audio = audio.is_some();
    if let Some(mut a) = audio {
        a.pump(&mut output, end, end, origin, audio_stream_tb)?;
        a.finish(&mut output, audio_stream_tb)?;
    }
    output.write_trailer()?;
    progress.store(1000, Ordering::Relaxed);
    Ok(ExportReport {
        frames: u64::try_from(next_slot).unwrap_or(0),
        seconds: next_slot as f64 / f64::from(out_fps),
        width: ow,
        height: oh,
        audio: has_audio,
    })
}

/// Copie une image RGBA FFmpeg (lignes avec marge) dans une `RgbaImage` compacte.
fn copy_out(frame: &ffmpeg::frame::Video, image: &mut RgbaImage) {
    let (w, h) = (frame.width() as usize, frame.height() as usize);
    let stride = frame.stride(0);
    let data = frame.data(0);
    image.width = frame.width();
    image.height = frame.height();
    image.pixels.clear();
    for y in 0..h {
        image
            .pixels
            .extend_from_slice(&data[y * stride..y * stride + w * 4]);
    }
}

/// Copie des pixels RGBA compacts dans une image FFmpeg.
fn copy_in(pixels: &[u8], frame: &mut ffmpeg::frame::Video, w: u32, h: u32) {
    let stride = frame.stride(0);
    let row = w as usize * 4;
    let data = frame.data_mut(0);
    for y in 0..h as usize {
        data[y * stride..y * stride + row].copy_from_slice(&pixels[y * row..(y + 1) * row]);
    }
}

/// Piste audio de l'export : décodage, découpe, volume, encodage.
struct AudioOut {
    decoder: AudioDecoder,
    encoder: encoder::Audio,
    format: Sample,
    layout: ChannelLayout,
    frame_size: usize,
    index: usize,
    /// Échantillons entrelacés décodés, pas encore encodés.
    pending: VecDeque<f32>,
    /// Images audio (échantillons par canal) déjà encodées.
    written: i64,
    /// Temps média atteint par le décodage.
    pos: f64,
    done: bool,
    volume: f32,
    scratch: Vec<f32>,
}

impl AudioOut {
    /// Décode et encode le son jusqu'au temps média `until` (sans dépasser `end`).
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    fn pump(
        &mut self,
        output: &mut format::context::Output,
        until: f64,
        end: f64,
        origin: f64,
        stream_tb: Rational,
    ) -> Result<(), CodecError> {
        let rate = f64::from(AUDIO_RATE);
        while !self.done && self.pos < until.min(end) {
            self.scratch.clear();
            match self.decoder.next_block(&mut self.scratch)? {
                None => self.done = true,
                Some(pts) => {
                    let rel = pts - origin;
                    let frames = self.scratch.len() / AUDIO_CHANNELS;
                    let first_wanted = self.pos.max(rel);
                    let skip =
                        (((first_wanted - rel) * rate).round().max(0.0) as usize).min(frames);
                    let room = (((end - first_wanted) * rate).round().max(0.0) as usize)
                        .min(frames - skip);
                    for &v in &self.scratch[skip * AUDIO_CHANNELS..(skip + room) * AUDIO_CHANNELS] {
                        self.pending.push_back(v * self.volume);
                    }
                    self.pos = first_wanted + room as f64 / rate;
                    if room < frames - skip {
                        self.done = true;
                    }
                }
            }
        }
        self.encode_ready(output, stream_tb, false)
    }

    fn encode_ready(
        &mut self,
        output: &mut format::context::Output,
        stream_tb: Rational,
        flush: bool,
    ) -> Result<(), CodecError> {
        let chunk = self.frame_size * AUDIO_CHANNELS;
        if flush && !self.pending.is_empty() {
            let missing = chunk - self.pending.len() % chunk;
            if missing < chunk {
                self.pending.extend(std::iter::repeat_n(0.0, missing));
            }
        }
        while self.pending.len() >= chunk {
            let mut frame = ffmpeg::frame::Audio::new(self.format, self.frame_size, self.layout);
            frame.set_rate(AUDIO_RATE);
            let samples: Vec<f32> = self.pending.drain(..chunk).collect();
            if self.format.is_planar() {
                for c in 0..AUDIO_CHANNELS {
                    let plane = frame.plane_mut::<f32>(c);
                    for (i, v) in plane.iter_mut().enumerate().take(self.frame_size) {
                        *v = samples[i * AUDIO_CHANNELS + c];
                    }
                }
            } else {
                let data = frame.data_mut(0);
                for (i, v) in samples.iter().enumerate() {
                    data[i * 4..i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
                }
            }
            frame.set_pts(Some(self.written));
            self.written += i64::try_from(self.frame_size).unwrap_or(960);
            self.encoder.send_frame(&frame)?;
            self.drain(output, stream_tb)?;
        }
        Ok(())
    }

    fn drain(
        &mut self,
        output: &mut format::context::Output,
        stream_tb: Rational,
    ) -> Result<(), CodecError> {
        let mut packet = ffmpeg::Packet::empty();
        while self.encoder.receive_packet(&mut packet).is_ok() {
            packet.set_stream(self.index);
            packet.rescale_ts(Rational::new(1, AUDIO_RATE as i32), stream_tb);
            packet.write_interleaved(output)?;
        }
        Ok(())
    }

    fn finish(
        mut self,
        output: &mut format::context::Output,
        stream_tb: Rational,
    ) -> Result<(), CodecError> {
        self.encode_ready(output, stream_tb, true)?;
        self.encoder.send_eof()?;
        self.drain(output, stream_tb)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_file(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../donnees/test")
            .join(name)
    }

    /// Export réel des deux formats, avec découpe, vitesse, effets et son.
    #[test]
    #[ignore = "nécessite donnees/test/test_1080p60_son.mp4 et NVENC"]
    fn exports_mp4_and_webm() {
        let dir = std::env::temp_dir().join(format!("36wp-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = WallpaperSettings {
            trim_start: 2.0,
            trim_end: Some(5.0),
            contrast: 1.2,
            vignette: 0.5,
            loop_fade: 0.5,
            ..WallpaperSettings::default()
        };
        for (format, size) in [
            (ExportFormat::Mp4, None),
            (ExportFormat::WebM, Some((640, 360))),
        ] {
            let dest = dir.join(format!("export.{}", format.extension()));
            let progress = AtomicU32::new(0);
            let started = std::time::Instant::now();
            let report = export(
                &test_file("test_1080p60_son.mp4"),
                &dest,
                &settings,
                ExportOptions {
                    format,
                    size,
                    audio: true,
                },
                &progress,
                &AtomicBool::new(false),
            )
            .unwrap();
            println!("{format:?} : {report:?} en {:?}", started.elapsed());
            assert!(report.audio);
            assert!((report.seconds - 3.0).abs() < 0.1, "{report:?}");
            assert_eq!(progress.load(Ordering::Relaxed), 1000);
            let meta = crate::probe(&dest).unwrap();
            assert!((meta.duration - 3.0).abs() < 0.2, "{meta:?}");
            assert_eq!((meta.width, meta.height), size.unwrap_or((1920, 1080)));
        }
        // Accéléré × 2 : moitié moins long, sans son.
        let fast = WallpaperSettings {
            speed: 2.0,
            ..WallpaperSettings::default()
        };
        let dest = dir.join("rapide.mp4");
        let report = export(
            &test_file("test_1080p60_son.mp4"),
            &dest,
            &fast,
            ExportOptions {
                format: ExportFormat::Mp4,
                size: Some((960, 540)),
                audio: true,
            },
            &AtomicU32::new(0),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(
            !report.audio && (report.seconds - 10.0).abs() < 0.2,
            "{report:?}"
        );
        // Annulation : fichier partiel supprimé.
        let dest = dir.join("annule.mp4");
        let err = export(
            &test_file("test_1080p60_son.mp4"),
            &dest,
            &WallpaperSettings::default(),
            ExportOptions {
                format: ExportFormat::Mp4,
                size: None,
                audio: false,
            },
            &AtomicU32::new(0),
            &AtomicBool::new(true),
        );
        assert!(matches!(err, Err(CodecError::Cancelled)) && !dest.exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
