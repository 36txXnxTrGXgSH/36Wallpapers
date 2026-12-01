//! Encodage (H.264/HEVC + AAC) et écriture MP4, en deux briques séparées :
//!
//! - [`Encoders`] transforme images et échantillons en **paquets compressés** ;
//! - [`Mp4Muxer`] écrit des paquets dans un fichier.
//!
//! L'enregistrement classique ([`Mp4Writer`]) les enchaîne directement ; le replay buffer
//! garde les paquets en mémoire et ne crée un [`Mp4Muxer`] qu'au moment de sauvegarder
//! (aucun réencodage : la sauvegarde est quasi instantanée).
//!
//! MP4 **fragmenté** : le fichier est lisible à tout instant, même si l'appli s'arrête
//! brutalement pendant l'enregistrement (un MP4 classique n'écrit son index qu'à la fin).
//!
//! Encodeur vidéo, par ordre de préférence : NVENC (NVIDIA), AMF (AMD) — tous deux
//! nourris directement des textures D3D11 —, puis OpenH264 (processeur, toute machine :
//! les images sont alors rapatriées en RAM et converties). La variable d'environnement
//! `WP_ENCODEUR` (`nvenc`, `amf`, `logiciel`) force un choix (tests).

use std::path::Path;

use ffmpeg_next as ffmpeg;
use ffmpeg_next::format::Sample;
use ffmpeg_next::format::sample::Type as SampleType;
use ffmpeg_next::{ChannelLayout, Dictionary, Rational, codec, encoder, format};
use wp_core::config::VideoCodec;

use crate::CodecError;
use crate::hwenc::{self, HwFrames};

/// Base de temps vidéo : la milliseconde (cadence variable : WGC ne livre une image que
/// lorsque l'écran change).
pub const VIDEO_TIME_BASE: (i32, i32) = (1, 1000);
const AUDIO_BITRATE: usize = 192_000;

/// Paquet compressé (compté par référence : le cloner ne recopie pas les données).
pub type EncodedPacket = ffmpeg::Packet;

/// Piste d'un paquet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    Video,
    Audio,
}

/// Paramètres vidéo.
#[derive(Debug, Clone, Copy)]
pub struct VideoSettings {
    pub fps: u32,
    /// Débit cible en bits/s.
    pub bitrate: usize,
    pub codec: VideoCodec,
    /// HDR10 : HEVC Main10 (images P010 du pool), métadonnées BT.2020 / PQ.
    pub hdr: bool,
}

/// Paramètres audio (ceux du périphérique capturé).
#[derive(Debug, Clone, Copy)]
pub struct AudioSettings {
    pub sample_rate: u32,
    pub channels: u16,
}

/// Description d'une piste, suffisante pour créer un fichier plus tard (thread quelconque).
#[derive(Clone)]
pub struct StreamInfo {
    pub parameters: codec::Parameters,
    /// Base de temps des horodatages des paquets de cette piste.
    pub time_base: Rational,
}

impl std::fmt::Debug for StreamInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamInfo")
            .field("time_base", &self.time_base)
            .finish_non_exhaustive()
    }
}

struct AudioEncoder {
    encoder: encoder::Audio,
    layout: ChannelLayout,
    channels: usize,
    frame_size: usize,
    rate: i32,
    /// Échantillons entrelacés en attente d'une image AAC complète.
    pending: Vec<f32>,
    next_pts: i64,
}

/// Chemin logiciel (OpenH264) : image GPU → RAM (BGRA) → YUV 4:2:0.
struct SoftwarePath {
    downloaded: ffmpeg::frame::Video,
    converted: ffmpeg::frame::Video,
    scaler: Option<ffmpeg::software::scaling::Context>,
    size: (u32, u32),
}

/// Encodeur vidéo matériel ou logiciel retenu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoEncoderKind {
    Nvenc,
    Amf,
    Software,
}

impl VideoEncoderKind {
    /// Ordre d'essai, éventuellement imposé par `WP_ENCODEUR`.
    fn candidates() -> Vec<Self> {
        match std::env::var("WP_ENCODEUR").ok().as_deref() {
            Some("nvenc") => vec![Self::Nvenc],
            Some("amf") => vec![Self::Amf],
            Some("logiciel") => vec![Self::Software],
            _ => vec![Self::Nvenc, Self::Amf, Self::Software],
        }
    }

    fn name(self, codec: VideoCodec) -> &'static str {
        match (self, codec) {
            (Self::Nvenc, VideoCodec::H264) => "h264_nvenc",
            (Self::Nvenc, VideoCodec::Hevc) => "hevc_nvenc",
            (Self::Amf, VideoCodec::H264) => "h264_amf",
            (Self::Amf, VideoCodec::Hevc) => "hevc_amf",
            // Pas de HEVC logiciel dans FFmpeg LGPL : H.264 OpenH264 dans tous les cas.
            (Self::Software, _) => "libopenh264",
        }
    }
}

/// Encodeurs vidéo (NVENC/AMF sur images D3D11, ou OpenH264) et audio (AAC).
pub struct Encoders {
    video: encoder::Video,
    kind: VideoEncoderKind,
    software: Option<SoftwarePath>,
    last_video_pts: i64,
    audio: Option<AudioEncoder>,
    packet: ffmpeg::Packet,
}

impl std::fmt::Debug for Encoders {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Encoders")
            .field("audio", &self.audio.is_some())
            .finish_non_exhaustive()
    }
}

impl Encoders {
    /// Ouvre les encodeurs pour des images de `frames`.
    pub fn open(
        frames: &HwFrames,
        video: VideoSettings,
        audio: Option<AudioSettings>,
    ) -> Result<Self, CodecError> {
        crate::player::init_ffmpeg();
        let mut last_error = CodecError::EncoderMissing("aucun encodeur vidéo");
        let mut opened = None;
        for kind in VideoEncoderKind::candidates() {
            match open_video(kind, frames, video) {
                Ok(enc) => {
                    tracing::info!(encodeur = kind.name(video.codec), "encodeur vidéo ouvert");
                    opened = Some((kind, enc));
                    break;
                }
                Err(err) => {
                    tracing::info!(encodeur = kind.name(video.codec), %err, "encodeur indisponible, essai du suivant");
                    last_error = err;
                }
            }
        }
        let (kind, video_encoder) = opened.ok_or(last_error)?;
        let video = video_encoder;
        let audio = audio.map(open_audio).transpose()?;
        let software = (kind == VideoEncoderKind::Software).then(|| SoftwarePath {
            downloaded: ffmpeg::frame::Video::empty(),
            converted: ffmpeg::frame::Video::empty(),
            scaler: None,
            size: frames.size(),
        });
        Ok(Self {
            video,
            kind,
            software,
            last_video_pts: -1,
            audio,
            packet: ffmpeg::Packet::empty(),
        })
    }

    /// Encodeur vidéo retenu.
    pub fn video_encoder(&self) -> VideoEncoderKind {
        self.kind
    }

    /// Description de la piste vidéo.
    pub fn video_info(&self) -> StreamInfo {
        StreamInfo {
            parameters: codec::Parameters::from(&*self.video),
            time_base: VIDEO_TIME_BASE.into(),
        }
    }

    /// Description de la piste audio, s'il y en a une.
    pub fn audio_info(&self) -> Option<StreamInfo> {
        self.audio.as_ref().map(|a| StreamInfo {
            parameters: codec::Parameters::from(&*a.encoder),
            time_base: Rational::new(1, a.rate),
        })
    }

    /// Encode une image (issue de [`HwFrames::upload`]) à l'instant `pts_ms` ; chaque
    /// paquet produit est passé à `sink`.
    pub fn encode_video(
        &mut self,
        mut frame: ffmpeg::frame::Video,
        pts_ms: i64,
        sink: &mut impl FnMut(Track, EncodedPacket) -> Result<(), CodecError>,
    ) -> Result<(), CodecError> {
        // Horodatages strictement croissants, exigés par l'encodeur.
        let pts = pts_ms.max(self.last_video_pts + 1);
        self.last_video_pts = pts;
        if let Some(sw) = self.software.as_mut() {
            // Chemin logiciel : rapatriement de l'image GPU puis conversion en YUV 4:2:0.
            crate::hw::download(&frame, &mut sw.downloaded)?;
            if sw.scaler.is_none() {
                sw.scaler = Some(ffmpeg::software::scaling::Context::get(
                    sw.downloaded.format(),
                    sw.size.0,
                    sw.size.1,
                    ffmpeg::format::Pixel::YUV420P,
                    sw.size.0,
                    sw.size.1,
                    ffmpeg::software::scaling::Flags::FAST_BILINEAR,
                )?);
            }
            if let Some(scaler) = sw.scaler.as_mut() {
                scaler.run(&sw.downloaded, &mut sw.converted)?;
            }
            sw.converted.set_pts(Some(pts));
            self.video.send_frame(&sw.converted)?;
            return drain(&mut self.video, &mut self.packet, Track::Video, sink);
        }
        frame.set_pts(Some(pts));
        self.video.send_frame(&frame)?;
        drain(&mut self.video, &mut self.packet, Track::Video, sink)
    }

    /// Ajoute des échantillons f32 entrelacés ; encode chaque image AAC complète.
    pub fn encode_audio(
        &mut self,
        samples: &[f32],
        sink: &mut impl FnMut(Track, EncodedPacket) -> Result<(), CodecError>,
    ) -> Result<(), CodecError> {
        let Some(audio) = self.audio.as_mut() else {
            return Ok(());
        };
        audio.pending.extend_from_slice(samples);
        let chunk = audio.frame_size * audio.channels;
        while audio.pending.len() >= chunk {
            let frame = audio_frame(audio, chunk);
            audio.pending.drain(..chunk);
            audio.encoder.send_frame(&frame)?;
            drain(&mut audio.encoder, &mut self.packet, Track::Audio, sink)?;
        }
        Ok(())
    }

    /// Vide les encodeurs (fin d'enregistrement).
    pub fn flush(
        &mut self,
        sink: &mut impl FnMut(Track, EncodedPacket) -> Result<(), CodecError>,
    ) -> Result<(), CodecError> {
        self.video.send_eof()?;
        drain(&mut self.video, &mut self.packet, Track::Video, sink)?;
        if let Some(audio) = self.audio.as_mut() {
            let chunk = audio.frame_size * audio.channels;
            if !audio.pending.is_empty() {
                audio.pending.resize(chunk, 0.0);
                let frame = audio_frame(audio, chunk);
                audio.encoder.send_frame(&frame)?;
            }
            audio.encoder.send_eof()?;
            drain(&mut audio.encoder, &mut self.packet, Track::Audio, sink)?;
        }
        Ok(())
    }
}

/// Fichier MP4 en cours d'écriture, alimenté en paquets.
pub struct Mp4Muxer {
    output: format::context::Output,
    video: (usize, Rational, Rational),
    audio: Option<(usize, Rational, Rational)>,
}

impl std::fmt::Debug for Mp4Muxer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mp4Muxer")
            .field("audio", &self.audio.is_some())
            .finish_non_exhaustive()
    }
}

impl Mp4Muxer {
    /// Crée le fichier avec une piste vidéo et éventuellement une piste audio.
    pub fn create(
        path: &Path,
        video: &StreamInfo,
        audio: Option<&StreamInfo>,
    ) -> Result<Self, CodecError> {
        crate::player::init_ffmpeg();
        let mut output = format::output(path)?;
        let add = |output: &mut format::context::Output,
                   info: &StreamInfo|
         -> Result<usize, CodecError> {
            let mut stream = output.add_stream(encoder::find(codec::Id::None))?;
            stream.set_parameters(info.parameters.clone());
            stream.set_time_base(info.time_base);
            Ok(stream.index())
        };
        let video_index = add(&mut output, video)?;
        let audio_index = audio.map(|a| add(&mut output, a)).transpose()?;

        let mut options = Dictionary::new();
        options.set("movflags", "frag_keyframe+empty_moov+default_base_moof");
        output.write_header_with(options)?;
        // Le multiplexeur peut avoir changé les bases de temps des flux.
        let stream_tb = |output: &format::context::Output, index: usize, fallback: Rational| {
            output.stream(index).map_or(fallback, |s| s.time_base())
        };
        let video_tb = stream_tb(&output, video_index, video.time_base);
        let audio = match (audio_index, audio) {
            (Some(index), Some(info)) => Some((
                index,
                info.time_base,
                stream_tb(&output, index, info.time_base),
            )),
            _ => None,
        };
        Ok(Self {
            output,
            video: (video_index, video.time_base, video_tb),
            audio,
        })
    }

    /// Écrit un paquet de la piste `track` (horodatages dans la base de temps de la piste).
    pub fn write(&mut self, track: Track, mut packet: EncodedPacket) -> Result<(), CodecError> {
        let (index, source, target) = match track {
            Track::Video => self.video,
            Track::Audio => match self.audio {
                Some(audio) => audio,
                None => return Ok(()),
            },
        };
        packet.set_stream(index);
        packet.rescale_ts(source, target);
        packet.write_interleaved(&mut self.output)?;
        Ok(())
    }

    /// Termine le fichier.
    pub fn finish(mut self) -> Result<(), CodecError> {
        self.output.write_trailer()?;
        Ok(())
    }
}

/// Enregistrement direct dans un fichier (encodeurs + fichier).
#[derive(Debug)]
pub struct Mp4Writer {
    encoders: Encoders,
    muxer: Mp4Muxer,
}

impl Mp4Writer {
    /// Crée le fichier et ouvre les encodeurs.
    pub fn create(
        path: &Path,
        frames: &HwFrames,
        video: VideoSettings,
        audio: Option<AudioSettings>,
    ) -> Result<Self, CodecError> {
        let encoders = Encoders::open(frames, video, audio)?;
        let muxer = Mp4Muxer::create(path, &encoders.video_info(), encoders.audio_info().as_ref())?;
        Ok(Self { encoders, muxer })
    }

    /// Encode une image (issue de [`HwFrames::upload`]) à l'instant `pts_ms`.
    pub fn write_video(
        &mut self,
        frame: ffmpeg::frame::Video,
        pts_ms: i64,
    ) -> Result<(), CodecError> {
        let muxer = &mut self.muxer;
        self.encoders
            .encode_video(frame, pts_ms, &mut |track, packet| {
                muxer.write(track, packet)
            })
    }

    /// Ajoute des échantillons audio f32 entrelacés.
    pub fn write_audio(&mut self, samples: &[f32]) -> Result<(), CodecError> {
        let muxer = &mut self.muxer;
        self.encoders
            .encode_audio(samples, &mut |track, packet| muxer.write(track, packet))
    }

    /// Vide les encodeurs et termine le fichier.
    pub fn finish(mut self) -> Result<(), CodecError> {
        let muxer = &mut self.muxer;
        self.encoders
            .flush(&mut |track, packet| muxer.write(track, packet))?;
        self.muxer.finish()
    }
}

/// Ouvre l'encodeur vidéo `kind` pour des images de `frames`.
fn open_video(
    kind: VideoEncoderKind,
    frames: &HwFrames,
    video: VideoSettings,
) -> Result<encoder::Video, CodecError> {
    if video.hdr && kind == VideoEncoderKind::Software {
        // OpenH264 ne fait ni HEVC ni 10 bits.
        return Err(CodecError::Unsupported("pas d'encodage HDR logiciel"));
    }
    let codec_choice = if video.hdr {
        VideoCodec::Hevc
    } else {
        video.codec
    };
    let name = kind.name(codec_choice);
    let codec = encoder::find_by_name(name).ok_or(CodecError::EncoderMissing(name))?;
    let mut context = codec::Context::new_with_codec(codec);
    if kind != VideoEncoderKind::Software {
        // NVENC et AMF lisent directement les textures D3D11 (BGRA) de la capture.
        hwenc::attach_frames(&mut context, frames)?;
    }
    let mut enc = context.encoder().video()?;
    let (width, height) = frames.size();
    enc.set_width(width);
    enc.set_height(height);
    if kind == VideoEncoderKind::Software {
        enc.set_format(ffmpeg::format::Pixel::YUV420P);
    }
    enc.set_time_base(VIDEO_TIME_BASE);
    enc.set_frame_rate(Some((i32::try_from(video.fps).unwrap_or(60), 1)));
    enc.set_bit_rate(video.bitrate);
    enc.set_max_bit_rate(video.bitrate.saturating_mul(3) / 2);
    enc.set_gop(video.fps.saturating_mul(2)); // une image clé toutes les 2 s
    enc.set_max_b_frames(0);
    // MP4 et MKV veulent les en-têtes de codec en tête de fichier.
    enc.set_flags(codec::Flags::GLOBAL_HEADER);
    let mut options = Dictionary::new();
    if video.hdr {
        hwenc::mark_hdr10(&mut enc);
        options.set("profile", "main10");
    }
    match kind {
        VideoEncoderKind::Nvenc => {
            // Préréglage selon le débit de pixels : NVENC (un seul moteur sur certaines cartes)
            // doit rester sous ~70 % pour ne jamais perdre d'image.
            let pixels_per_second = u64::from(width) * u64::from(height) * u64::from(video.fps);
            let preset = match pixels_per_second {
                0..=150_000_000 => "p5",
                150_000_001..=300_000_000 => "p4",
                _ => "p2",
            };
            options.set("preset", preset);
            options.set("tune", "hq");
            options.set("rc", "vbr");
            options.set("spatial-aq", "1"); // meilleur rendu des aplats (bureaux, interfaces)
        }
        VideoEncoderKind::Amf => {
            options.set("usage", "transcoding");
            options.set("quality", "balanced");
            options.set("rc", "vbr_peak");
        }
        VideoEncoderKind::Software => {
            options.set("allow_skip_frames", "1");
        }
    }
    Ok(enc.open_with(options)?)
}

/// Récupère tous les paquets prêts d'un encodeur.
fn drain(
    encoder: &mut encoder::Encoder,
    packet: &mut ffmpeg::Packet,
    track: Track,
    sink: &mut impl FnMut(Track, EncodedPacket) -> Result<(), CodecError>,
) -> Result<(), CodecError> {
    while encoder.receive_packet(packet).is_ok() {
        sink(track, std::mem::replace(packet, ffmpeg::Packet::empty()))?;
    }
    Ok(())
}

fn open_audio(settings: AudioSettings) -> Result<AudioEncoder, CodecError> {
    let codec = encoder::find(codec::Id::AAC).ok_or(CodecError::EncoderMissing("aac"))?;
    let mut enc = codec::Context::new_with_codec(codec).encoder().audio()?;
    let rate = i32::try_from(settings.sample_rate).unwrap_or(48_000);
    let layout = ChannelLayout::default(i32::from(settings.channels));
    enc.set_rate(rate);
    enc.set_channel_layout(layout);
    enc.set_format(Sample::F32(SampleType::Planar));
    enc.set_bit_rate(AUDIO_BITRATE);
    enc.set_time_base((1, rate));
    enc.set_flags(codec::Flags::GLOBAL_HEADER);
    let encoder = enc.open()?;
    let frame_size = usize::try_from(encoder.frame_size()).unwrap_or(1024).max(1);
    Ok(AudioEncoder {
        encoder,
        layout,
        channels: usize::from(settings.channels),
        frame_size,
        rate,
        pending: Vec::new(),
        next_pts: 0,
    })
}

/// Construit une image AAC (plans séparés) à partir des `chunk` premiers échantillons entrelacés.
fn audio_frame(audio: &mut AudioEncoder, chunk: usize) -> ffmpeg::frame::Audio {
    let mut frame = ffmpeg::frame::Audio::new(
        Sample::F32(SampleType::Planar),
        audio.frame_size,
        audio.layout,
    );
    for channel in 0..audio.channels {
        let plane = frame.plane_mut::<f32>(channel);
        for (i, sample) in plane.iter_mut().enumerate().take(audio.frame_size) {
            *sample = audio.pending[(i * audio.channels + channel).min(chunk - 1)];
        }
    }
    frame.set_pts(Some(audio.next_pts));
    audio.next_pts += i64::try_from(audio.frame_size).unwrap_or(1024);
    frame
}
