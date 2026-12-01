//! Replay buffer : les N dernières secondes **déjà encodées**, gardées en mémoire.
//!
//! On conserve des paquets compressés (≈ débit × durée : 60 s à 40 Mb/s ≈ 300 Mo), pas des
//! images brutes (60 s de 4K60 brut ≈ 120 Go). La sauvegarde ne fait que réécrire ces
//! paquets dans un MP4 : aucune perte de qualité, une à deux secondes au plus.
//!
//! Un clip doit commencer sur une **image clé** (le décodeur ne sait pas partir d'une image
//! intermédiaire) : on garde donc un peu plus que la durée demandée, jusqu'à l'image clé
//! qui la précède (au plus un GOP, soit 2 s).

use std::collections::VecDeque;

use wp_codec::{EncodedPacket, Track};

/// Paquets d'un clip prêt à être écrit (horodatages ramenés à 0).
#[derive(Default)]
pub struct Clip {
    pub video: Vec<EncodedPacket>,
    pub audio: Vec<EncodedPacket>,
    /// Durée vidéo couverte, en millisecondes.
    pub duration_ms: i64,
}

/// Mémoire circulaire de paquets.
pub struct ReplayBuffer {
    window_ms: i64,
    /// Fréquence audio (base de temps des paquets audio = 1/fréquence).
    audio_rate: i64,
    video: VecDeque<EncodedPacket>,
    audio: VecDeque<EncodedPacket>,
    bytes: usize,
}

impl ReplayBuffer {
    /// `seconds` : durée gardée ; `audio_rate` : fréquence d'échantillonnage du son.
    pub fn new(seconds: u32, audio_rate: u32) -> Self {
        Self {
            window_ms: i64::from(seconds.max(1)) * 1000,
            audio_rate: i64::from(audio_rate.max(1)),
            video: VecDeque::new(),
            audio: VecDeque::new(),
            bytes: 0,
        }
    }

    /// Mémoire occupée par les paquets.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Durée vidéo actuellement gardée (ms).
    pub fn duration_ms(&self) -> i64 {
        match (
            self.video.front().and_then(pts),
            self.video.back().and_then(pts),
        ) {
            (Some(first), Some(last)) => last - first,
            _ => 0,
        }
    }

    /// Ajoute un paquet et oublie ce qui sort de la fenêtre.
    pub fn push(&mut self, track: Track, packet: EncodedPacket) {
        self.bytes += packet.size();
        match track {
            Track::Video => self.video.push_back(packet),
            Track::Audio => self.audio.push_back(packet),
        }
        if track == Track::Video {
            self.trim();
        }
    }

    /// Garde la fenêtre demandée, en partant de l'image clé qui la précède.
    fn trim(&mut self) {
        let Some(newest) = self.video.back().and_then(pts) else {
            return;
        };
        let limit = newest - self.window_ms;
        // Dernière image clé antérieure (ou égale) au début de la fenêtre.
        let keep_from = self
            .video
            .iter()
            .enumerate()
            .filter(|(_, p)| p.is_key() && pts(p).is_some_and(|t| t <= limit))
            .map(|(i, _)| i)
            .next_back();
        if let Some(index) = keep_from {
            for packet in self.video.drain(..index) {
                self.bytes -= packet.size();
            }
        }
        // Le son antérieur à la première image gardée ne servira plus.
        if let Some(first_ms) = self.video.front().and_then(pts) {
            while self
                .audio
                .front()
                .and_then(pts)
                .is_some_and(|t| t * 1000 / self.audio_rate < first_ms)
            {
                if let Some(packet) = self.audio.pop_front() {
                    self.bytes -= packet.size();
                }
            }
        }
    }

    /// Copie (sans recopier les données) les `seconds` dernières secondes, à partir d'une
    /// image clé, horodatages ramenés à 0. `None` s'il n'y a encore aucune image clé.
    pub fn snapshot(&self, seconds: u32) -> Option<Clip> {
        let newest = self.video.back().and_then(pts)?;
        let limit = newest - i64::from(seconds) * 1000;
        let keys = || self.video.iter().enumerate().filter(|(_, p)| p.is_key());
        let start_index = keys()
            .filter(|(_, p)| pts(p).is_some_and(|t| t <= limit))
            .map(|(i, _)| i)
            .next_back()
            .or_else(|| keys().map(|(i, _)| i).next())?;
        let start_ms = pts(&self.video[start_index])?;
        let start_audio = start_ms * self.audio_rate / 1000;

        let video = self
            .video
            .iter()
            .skip(start_index)
            .map(|p| shifted(p, start_ms))
            .collect();
        let audio = self
            .audio
            .iter()
            .filter(|p| pts(p).is_some_and(|t| t >= start_audio))
            .map(|p| shifted(p, start_audio))
            .collect();
        Some(Clip {
            video,
            audio,
            duration_ms: newest - start_ms,
        })
    }
}

fn pts(packet: &EncodedPacket) -> Option<i64> {
    packet.pts()
}

/// Copie d'un paquet décalé de `offset` (référence partagée sur les données).
fn shifted(packet: &EncodedPacket, offset: i64) -> EncodedPacket {
    let mut copy = packet.clone();
    copy.set_pts(packet.pts().map(|t| t - offset));
    copy.set_dts(packet.dts().map(|t| t - offset));
    copy
}

// Debug écrit à la main : les paquets FFmpeg n'implémentent pas Debug.
impl std::fmt::Debug for Clip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Clip")
            .field("video", &self.video.len())
            .field("audio", &self.audio.len())
            .field("duration_ms", &self.duration_ms)
            .finish()
    }
}

impl std::fmt::Debug for ReplayBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplayBuffer")
            .field("window_ms", &self.window_ms)
            .field("video", &self.video.len())
            .field("audio", &self.audio.len())
            .field("bytes", &self.bytes)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp_codec::EncodedPacket;

    /// Paquet vidéo factice de 1 000 octets à `ms`, image clé si demandé.
    fn video(ms: i64, key: bool) -> EncodedPacket {
        let mut p = EncodedPacket::copy(&[0u8; 1000]);
        p.set_pts(Some(ms));
        p.set_dts(Some(ms));
        if key {
            p.set_flags(wp_codec::PacketFlags::KEY);
        }
        p
    }

    fn audio(sample: i64) -> EncodedPacket {
        let mut p = EncodedPacket::copy(&[0u8; 100]);
        p.set_pts(Some(sample));
        p.set_dts(Some(sample));
        p
    }

    /// 60 s de vidéo à 10 i/s, image clé toutes les 2 s, son 48 kHz par blocs de 1024.
    fn filled(window_s: u32) -> ReplayBuffer {
        let mut buffer = ReplayBuffer::new(window_s, 48_000);
        let mut next_audio = 0;
        for i in 0..600 {
            let ms = i * 100;
            buffer.push(Track::Video, video(ms, ms % 2000 == 0));
            while next_audio * 1000 / 48_000 <= ms {
                buffer.push(Track::Audio, audio(next_audio));
                next_audio += 1024;
            }
        }
        buffer
    }

    #[test]
    fn keeps_window_plus_at_most_one_gop() {
        let buffer = filled(30);
        let kept = buffer.duration_ms();
        assert!((30_000..32_000).contains(&kept), "{kept} ms gardées");
        assert!(buffer.video.front().is_some_and(EncodedPacket::is_key));
        // Mémoire bornée : ~31 s × (10 paquets vidéo × 1000 o + ~47 paquets audio × 100 o).
        assert!(
            (400_000..500_000).contains(&buffer.bytes()),
            "{} octets",
            buffer.bytes()
        );
    }

    #[test]
    fn snapshot_starts_on_keyframe_at_zero() {
        let buffer = filled(60);
        let clip = buffer.snapshot(10).unwrap();
        let first = &clip.video[0];
        assert!(first.is_key());
        assert_eq!(first.pts(), Some(0));
        assert!(
            (10_000..12_000).contains(&clip.duration_ms),
            "{}",
            clip.duration_ms
        );
        // Le son démarre au même instant que l'image.
        assert!(
            clip.audio
                .first()
                .and_then(EncodedPacket::pts)
                .is_some_and(|t| (0..1024).contains(&t))
        );
    }

    #[test]
    fn snapshot_longer_than_buffer_returns_everything() {
        let buffer = filled(30);
        let clip = buffer.snapshot(120).unwrap();
        assert_eq!(clip.video.len(), buffer.video.len());
    }

    #[test]
    fn empty_buffer_has_no_clip() {
        assert!(ReplayBuffer::new(30, 48_000).snapshot(30).is_none());
    }
}
