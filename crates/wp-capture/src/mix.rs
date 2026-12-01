//! Mélange du son système et du micro pour l'enregistrement (calcul pur, testé).
//!
//! Chaque source est d'abord ramenée au format de sortie (canaux, débit), puis les deux
//! files sont additionnées image par image. Les silences (Windows n'envoie rien quand
//! rien ne joue) sont comblés d'après l'horloge par l'appelant, si bien que les deux
//! files avancent au même rythme.

use std::collections::VecDeque;

/// Convertit des échantillons entrelacés de `from` vers `to` canaux.
/// Mono → tous les canaux ; plus de canaux → moyenne ou premiers canaux.
pub fn convert_channels(input: &[f32], from: usize, to: usize, out: &mut Vec<f32>) {
    let (from, to) = (from.max(1), to.max(1));
    if from == to {
        out.extend_from_slice(input);
        return;
    }
    for frame in input.chunks_exact(from) {
        if from == 1 {
            out.extend(std::iter::repeat_n(frame[0], to));
        } else if to == 1 {
            #[allow(clippy::cast_precision_loss)]
            out.push(frame.iter().sum::<f32>() / from as f32);
        } else {
            out.extend((0..to).map(|c| frame.get(c).copied().unwrap_or(0.0)));
        }
    }
}

/// Rééchantillonnage linéaire en continu (micro à 44,1 kHz vers 48 kHz par exemple).
#[derive(Debug)]
pub struct Resampler {
    channels: usize,
    /// Pas de lecture dans la source par échantillon produit (débit source / sortie).
    step: f64,
    /// Position fractionnaire dans la source, relative au dernier échantillon gardé.
    pos: f64,
    /// Dernière image de la source (interpolation entre deux blocs).
    last: Vec<f32>,
}

impl Resampler {
    pub fn new(channels: usize, from_rate: u32, to_rate: u32) -> Self {
        Self {
            channels: channels.max(1),
            step: f64::from(from_rate) / f64::from(to_rate.max(1)),
            pos: 0.0,
            last: Vec::new(),
        }
    }

    /// Ajoute à `out` le bloc `input` (entrelacé) au débit de sortie.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        let ch = self.channels;
        if (self.step - 1.0).abs() < 1e-9 {
            out.extend_from_slice(input);
            return;
        }
        // Source = dernière image du bloc précédent + ce bloc.
        let mut src = Vec::with_capacity(self.last.len() + input.len());
        src.extend_from_slice(&self.last);
        src.extend_from_slice(input);
        let frames = src.len() / ch;
        if frames < 2 {
            self.last = src;
            return;
        }
        while self.pos + 1.0 < frames as f64 {
            let i = self.pos as usize;
            #[allow(clippy::cast_precision_loss)]
            let t = (self.pos - i as f64) as f32;
            for c in 0..ch {
                let a = src[i * ch + c];
                let b = src[(i + 1) * ch + c];
                out.push(a + (b - a) * t);
            }
            self.pos += self.step;
        }
        // On garde la dernière image ; la position devient relative à elle.
        #[allow(clippy::cast_precision_loss)]
        let consumed = (frames - 1) as f64;
        self.pos -= consumed;
        self.last = src[(frames - 1) * ch..].to_vec();
    }
}

/// Additionne deux files de même format, autant que les deux en contiennent.
pub fn mix_ready(
    system: &mut VecDeque<f32>,
    mic: &mut VecDeque<f32>,
    mic_gain: f32,
    out: &mut Vec<f32>,
) {
    let n = system.len().min(mic.len());
    out.extend(
        system
            .drain(..n)
            .zip(mic.drain(..n))
            .map(|(s, m)| (s + m * mic_gain).clamp(-1.0, 1.0)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels() {
        let mut out = Vec::new();
        convert_channels(&[0.5, -0.5], 1, 2, &mut out);
        assert_eq!(out, [0.5, 0.5, -0.5, -0.5]);
        out.clear();
        convert_channels(&[0.2, 0.4, 0.6, 0.8], 2, 1, &mut out);
        assert!((out[0] - 0.3).abs() < 1e-6 && (out[1] - 0.7).abs() < 1e-6);
        out.clear();
        convert_channels(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 3, 2, &mut out);
        assert_eq!(out, [1.0, 2.0, 4.0, 5.0]);
    }

    #[test]
    fn resampler_keeps_duration_across_blocks() {
        // 1 s de 44,1 kHz mono en blocs de 441 → environ 48 000 échantillons.
        let mut r = Resampler::new(1, 44_100, 48_000);
        let mut out = Vec::new();
        for block in 0..100 {
            #[allow(clippy::cast_precision_loss)]
            let input: Vec<f32> = (0..441)
                .map(|i| (block * 441 + i) as f32 / 44_100.0)
                .collect();
            r.process(&input, &mut out);
        }
        assert!((out.len() as i64 - 48_000).abs() < 5, "{}", out.len());
        // Rampe : la sortie reste une rampe croissante (pas de saut entre blocs).
        assert!(out.windows(2).all(|w| w[1] >= w[0]));
        // Même débit : rien ne change.
        let mut same = Resampler::new(2, 48_000, 48_000);
        let mut out = Vec::new();
        same.process(&[0.1, 0.2], &mut out);
        assert_eq!(out, [0.1, 0.2]);
    }

    #[test]
    fn mixing_waits_for_both_and_clamps() {
        let mut sys: VecDeque<f32> = [0.5, 0.5, 0.9].into_iter().collect();
        let mut mic: VecDeque<f32> = [0.25, 0.5].into_iter().collect();
        let mut out = Vec::new();
        mix_ready(&mut sys, &mut mic, 1.0, &mut out);
        assert_eq!(out, [0.75, 1.0]);
        assert_eq!(sys.len(), 1);
        assert!(mic.is_empty());
    }
}
