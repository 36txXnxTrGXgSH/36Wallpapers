//! Décodage vidéo de 36Wallpapers.
//!
//! Un [`VideoPlayer`] ouvre un fichier (MP4, WebM, MKV, MOV…), le décode en boucle sur
//! un thread dédié — en D3D11VA quand c'est possible, en logiciel sinon — au rythme de
//! ses horodatages, et publie chaque image en NV12 dans un
//! [`FrameSlot`](wp_core::frame::FrameSlot) partagé. Chaque écran lit ce slot à son
//! rythme : une seule vidéo décodée pour tous les écrans.

mod audio;
mod export;
mod highlights;
mod hw;
mod hwenc;
mod player;
mod preview;
mod probe;
mod sequence;
mod share;
mod writer;

pub use audio::{AUDIO_CHANNELS, AudioDecoder, PlaybackSync, SyncPoint};
pub use export::{ExportFormat, ExportOptions, ExportReport, export};
/// Indicateurs de paquet (image clé…).
pub use ffmpeg_next::codec::packet::Flags as PacketFlags;
/// Image prête pour l'encodeur (texture GPU du pool [`HwFrames`]).
pub use ffmpeg_next::frame::Video as EncoderFrame;
pub use highlights::find_highlights;
pub use hwenc::HwFrames;
pub use player::{PlayerOptions, SharedSettings, VideoPlayer};
pub use preview::PreviewPlayer;
pub use probe::{
    AudioStreamInfo, MediaInfo, Thumbnail, VideoStreamInfo, frame_at, media_info, probe, thumbnail,
};
pub use sequence::{import_sequence, sequence_files};
pub use writer::{
    AudioSettings, EncodedPacket, Encoders, Mp4Muxer, Mp4Writer, StreamInfo, Track,
    VideoEncoderKind, VideoSettings,
};

/// Erreurs du décodage.
#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    #[error("FFmpeg : {0}")]
    Ffmpeg(#[from] ffmpeg_next::Error),
    #[error("aucun flux vidéo dans le fichier")]
    NoVideoStream,
    #[error("dimensions vidéo invalides : {0}×{1}")]
    InvalidSize(u32, u32),
    #[error("le thread décodeur s'est arrêté avant d'ouvrir la vidéo")]
    ThreadDied,
    #[error("encodeur FFmpeg absent : {0}")]
    EncoderMissing(&'static str),
    #[error("accélération matérielle : échec de {0}")]
    Hardware(&'static str),
    #[error("non pris en charge : {0}")]
    Unsupported(&'static str),
    #[error("annulé")]
    Cancelled,
    #[error("création du thread décodeur impossible : {0}")]
    Thread(#[from] std::io::Error),
}

/// Informations sur la vidéo ouverte.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    /// Images par seconde annoncées par le fichier (0 si inconnu).
    pub fps: f64,
    pub codec: String,
    /// Vrai si le décodage passe par le GPU (D3D11VA).
    pub hardware: bool,
    /// Durée du fichier (s), 0 si inconnue.
    pub duration: f64,
}
