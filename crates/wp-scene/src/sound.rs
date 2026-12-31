//! Analyse du son que joue le PC : spectre en 64 bandes, niveaux et battements.
//!
//! Rien n'est enregistré : les échantillons servent au calcul puis sont oubliés.

use std::f32::consts::PI;

pub const BANDS: usize = 64;
/// Échantillons par analyse (43 ms à 48 kHz).
const WINDOW: usize = 2048;
const LOWEST: f32 = 40.0;
const HIGHEST: f32 = 14_000.0;
/// Écart minimal entre deux battements : au plus trois éclats par seconde, sous le seuil
/// de risque pour les personnes photosensibles.
const BEAT_GAP: f32 = 0.34;

/// Ce que la scène voit du son, chaque valeur de 0 à 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundState {
    pub volume: f32,
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    /// 1 au moment d'un battement, puis retombe.
    pub beat: f32,
    /// Battements comptés depuis le début.
    pub beats: u32,
    /// Secondes depuis le dernier battement.
    pub since_beat: f32,
    /// Du son joue en ce moment.
    pub playing: bool,
    pub bands: [f32; BANDS],
}

impl Default for SoundState {
    fn default() -> Self {
        Self {
            volume: 0.0,
            bass: 0.0,
            mid: 0.0,
            treble: 0.0,
            beat: 0.0,
            beats: 0,
            since_beat: 1000.0,
            playing: false,
            bands: [0.0; BANDS],
        }
    }
}

#[derive(Debug)]
pub struct Analyzer {
    rate: f32,
    ring: Vec<f32>,
    at: usize,
    window: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    /// Premier et dernier point du spectre de chaque bande.
    edges: Vec<(usize, usize)>,
    /// Niveau le plus fort récemment, pour un spectre lisible à tout volume.
    peak: f32,
    /// Énergie des graves : moyenne et écart récents.
    mean: f32,
    spread: f32,
    last_bass: f32,
    state: SoundState,
}

impl Analyzer {
    pub fn new(sample_rate: u32) -> Self {
        #[allow(clippy::cast_precision_loss)]
        let rate = sample_rate.max(8000) as f32;
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let edges = (0..BANDS)
            .map(|i| {
                let hz = |k: usize| LOWEST * (HIGHEST / LOWEST).powf(k as f32 / BANDS as f32);
                let bin = |f: f32| (f * WINDOW as f32 / rate) as usize;
                let first = bin(hz(i)).clamp(1, WINDOW / 2 - 1);
                (first, bin(hz(i + 1)).clamp(first + 1, WINDOW / 2))
            })
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let window = (0..WINDOW)
            .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / WINDOW as f32).cos())
            .collect();
        Self {
            rate,
            ring: vec![0.0; WINDOW],
            at: 0,
            window,
            re: vec![0.0; WINDOW],
            im: vec![0.0; WINDOW],
            edges,
            peak: 0.05,
            mean: 0.0,
            spread: 0.0,
            last_bass: 0.0,
            state: SoundState::default(),
        }
    }

    pub fn state(&self) -> &SoundState {
        &self.state
    }

    /// Ajoute des échantillons entrelacés (`channels` canaux).
    pub fn push(&mut self, samples: &[f32], channels: u16) {
        let channels = usize::from(channels.max(1));
        for frame in samples.chunks_exact(channels) {
            #[allow(clippy::cast_precision_loss)]
            let mono = frame.iter().sum::<f32>() / channels as f32;
            self.ring[self.at] = if mono.is_finite() { mono } else { 0.0 };
            self.at = (self.at + 1) % WINDOW;
        }
    }

    /// Aucun son reçu pendant `seconds` : Windows n'envoie rien quand rien ne joue.
    pub fn push_silence(&mut self, seconds: f32) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let count = ((seconds.max(0.0) * self.rate) as usize).min(WINDOW);
        for _ in 0..count {
            self.ring[self.at] = 0.0;
            self.at = (self.at + 1) % WINDOW;
        }
    }

    /// Analyse les derniers échantillons ; `dt` : secondes depuis l'analyse précédente.
    pub fn analyze(&mut self, dt: f32) -> &SoundState {
        let dt = dt.clamp(0.001, 0.25);
        for i in 0..WINDOW {
            self.re[i] = self.ring[(self.at + i) % WINDOW] * self.window[i];
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im);

        let mut raw = [0.0f32; BANDS];
        for (band, (first, last)) in raw.iter_mut().zip(&self.edges) {
            let top = (*first..*last)
                .map(|k| self.re[k].hypot(self.im[k]))
                .fold(0.0, f32::max);
            #[allow(clippy::cast_precision_loss)]
            {
                // Les aigus portent moins d'énergie : on les relève.
                let tilt = 1.0 + 2.2 * (*first as f32 / (WINDOW / 2) as f32).sqrt();
                *band = top * 4.0 / WINDOW as f32 * tilt;
            }
        }
        let loudest = raw.iter().copied().fold(0.0, f32::max);
        self.state.playing = loudest > 0.0008;
        // Gain automatique : monte tout de suite, redescend en une dizaine de secondes.
        self.peak = if loudest > self.peak {
            loudest
        } else {
            (self.peak * (-dt / 9.0).exp()).max(0.004)
        };

        let rise = 1.0 - (-dt / 0.030).exp();
        let fall = 1.0 - (-dt / 0.180).exp();
        for (shown, value) in self.state.bands.iter_mut().zip(raw) {
            let target = (value / self.peak).clamp(0.0, 1.0).powf(0.62);
            let k = if target > *shown { rise } else { fall };
            *shown += (target - *shown) * k;
        }
        let part = |from: usize, to: usize| {
            #[allow(clippy::cast_precision_loss)]
            let n = (to - from) as f32;
            self.state.bands[from..to].iter().sum::<f32>() / n
        };
        let (bass, mid, treble) = (part(0, 15), part(15, 41), part(41, BANDS));
        self.state.volume = (0.45 * bass + 0.35 * mid + 0.20 * treble).min(1.0);
        (self.state.bass, self.state.mid, self.state.treble) = (bass, mid, treble);

        // Battement : les graves montent nettement plus vite que d'habitude.
        let level = raw[..15].iter().sum::<f32>() / 15.0 / self.peak;
        let jump = (level - self.last_bass).max(0.0);
        self.last_bass = level;
        let slow = 1.0 - (-dt / 1.2).exp();
        let threshold = self.mean + 1.6 * self.spread + 0.035;
        self.state.since_beat += dt;
        self.state.beat *= (-dt / 0.16).exp();
        if self.state.playing && jump > threshold && self.state.since_beat > BEAT_GAP {
            self.state.beat = 1.0;
            self.state.beats = self.state.beats.wrapping_add(1);
            self.state.since_beat = 0.0;
        }
        self.mean += (jump - self.mean) * slow;
        self.spread += ((jump - self.mean).abs() - self.spread) * slow;
        &self.state
    }
}

/// Transformée de Fourier sur place (longueur : puissance de deux).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        #[allow(clippy::cast_precision_loss)]
        let angle = -2.0 * PI / len as f32;
        let (step_im, step_re) = angle.sin_cos();
        for start in (0..n).step_by(len) {
            let (mut wr, mut wi) = (1.0f32, 0.0f32);
            for k in start..start + len / 2 {
                let m = k + len / 2;
                let (tr, ti) = (re[m] * wr - im[m] * wi, re[m] * wi + im[m] * wr);
                (re[m], im[m]) = (re[k] - tr, im[k] - ti);
                re[k] += tr;
                im[k] += ti;
                (wr, wi) = (wr * step_re - wi * step_im, wr * step_im + wi * step_re);
            }
        }
        len *= 2;
    }
}

#[cfg(test)]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const STEP: f32 = 1.0 / 60.0;

    /// Joue `seconds` d'un signal et renvoie l'analyseur.
    fn play(seconds: f32, signal: impl Fn(f32) -> f32) -> (Analyzer, u32) {
        let mut a = Analyzer::new(RATE);
        let per_step = (RATE as f32 * STEP) as usize;
        let mut n = 0usize;
        for _ in 0..(seconds / STEP) as usize {
            let block: Vec<f32> = (0..per_step)
                .flat_map(|i| {
                    let v = signal((n + i) as f32 / RATE as f32);
                    [v, v]
                })
                .collect();
            n += per_step;
            a.push(&block, 2);
            a.analyze(STEP);
        }
        let beats = a.state().beats;
        (a, beats)
    }

    fn loudest(s: &SoundState) -> usize {
        (0..BANDS)
            .max_by(|a, b| s.bands[*a].total_cmp(&s.bands[*b]))
            .unwrap()
    }

    #[test]
    fn a_tone_lights_its_own_band() {
        for hz in [80.0f32, 440.0, 1000.0, 5000.0] {
            let (a, _) = play(0.5, |t| 0.3 * (2.0 * PI * hz * t).sin());
            let expected = (hz / LOWEST).ln() / (HIGHEST / LOWEST).ln() * BANDS as f32;
            let found = loudest(a.state()) as f32;
            assert!(
                (found - expected).abs() <= 2.5,
                "{hz} Hz : bande {found}, attendue {expected}"
            );
        }
    }

    #[test]
    fn silence_shows_nothing() {
        let (a, beats) = play(1.0, |_| 0.0);
        assert!(!a.state().playing);
        assert_eq!(beats, 0);
        assert!(a.state().bands.iter().all(|b| *b < 0.01));
    }

    #[test]
    fn beats_are_counted_at_the_right_tempo() {
        // Grosse caisse à 120 battements par minute, avec une nappe par-dessus.
        let kick = |t: f32| {
            let f = t % 0.5;
            0.8 * (2.0 * PI * 62.0 * f).sin() * (-f * 14.0).exp()
                + 0.05 * (2.0 * PI * 660.0 * t).sin()
        };
        let (_, beats) = play(10.0, kick);
        assert!((18..=21).contains(&beats), "{beats} battements en 10 s");
    }

    #[test]
    fn never_more_than_three_flashes_a_second() {
        let kick = |t: f32| {
            let f = t % 0.1;
            0.8 * (2.0 * PI * 62.0 * f).sin() * (-f * 40.0).exp()
        };
        let (_, beats) = play(10.0, kick);
        assert!(beats <= 30, "{beats}");
    }

    #[test]
    fn quiet_music_is_as_visible_as_loud_music() {
        let tone = |gain: f32| move |t: f32| gain * (2.0 * PI * 440.0 * t).sin();
        let (loud, _) = play(1.0, tone(0.6));
        let (quiet, _) = play(1.0, tone(0.06));
        assert!((loud.state().volume - quiet.state().volume).abs() < 0.05);
    }

    #[test]
    fn broken_samples_do_not_spread() {
        let mut a = Analyzer::new(RATE);
        a.push(&[f32::NAN, f32::INFINITY, 0.1, 0.1], 2);
        a.analyze(STEP);
        assert!(a.state().bands.iter().all(|b| b.is_finite()));
    }
}
