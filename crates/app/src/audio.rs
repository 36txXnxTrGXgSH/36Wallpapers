//! Son du fond d'écran : décodage (wp-codec), sortie WASAPI (wp-ffi), synchronisation sur
//! la vidéo, volume et ducking.
//!
//! La vidéo mène : le lecteur vidéo publie à chaque image son temps média
//! ([`wp_codec::SyncPoint`]). Le son joue de son côté, boucle sur la même plage et se recale
//! (repositionnement + court fondu) dès qu'il s'écarte de plus de [`MAX_DRIFT`].

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use wp_codec::{AUDIO_CHANNELS, AudioDecoder, PlaybackSync, SharedSettings};
use wp_core::config::AudioConfig;
use wp_core::effects::WallpaperSettings;
use wp_core::threads::{Joined, STOP_TIMEOUT, join_within};
use wp_ffi::audio_out::{AudioOutput, OtherAppsMeter};
use wp_ffi::com::ComGuard;

/// Réglages audio généraux partagés avec le thread de lecture (modifiables en direct).
pub type SharedAudio = Arc<RwLock<AudioConfig>>;

/// Écart toléré entre le son et l'image avant recalage (s).
const MAX_DRIFT: f64 = 0.045;
/// Remplissage visé du tampon WASAPI (s) : latence des changements de volume.
const TARGET_FILL: f64 = 0.05;
/// Période de la boucle de lecture.
const TICK: Duration = Duration::from_millis(10);
/// Période de mesure du son des autres applis.
const METER_PERIOD: Duration = Duration::from_millis(100);
/// Seuil de crête (≈ −46 dB) au-dessus duquel une autre appli « joue ».
const LOUD_PEAK: f32 = 0.005;
/// Durée pendant laquelle le ducking reste actif après le dernier son des autres.
const DUCK_HOLD: Duration = Duration::from_millis(1500);
/// Durée d'une baisse complète (ducking) et d'une remontée complète.
const DUCK_ATTACK: f32 = 0.25;
const DUCK_RELEASE: f32 = 1.2;
/// Fondus anti-clic aux bords de boucle (images, ≈ 1,3 ms à 48 kHz).
const FADE_FRAMES: usize = 64;
/// Constante de temps du lissage du volume (s) : pas de clic aux changements.
const GAIN_SMOOTHING: f64 = 0.03;

/// Lecture du son d'une vidéo, sur un thread dédié. S'arrête à sa destruction.
#[derive(Debug)]
pub struct AudioPlayer {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AudioPlayer {
    /// Démarre la lecture du son de `path`, calée sur `sync`. `duration` est la durée de
    /// la vidéo (fin de boucle quand aucune fin n'est choisie).
    pub fn start(
        path: &Path,
        duration: f64,
        sync: Arc<PlaybackSync>,
        paused: Arc<AtomicBool>,
        settings: SharedSettings,
        audio: SharedAudio,
    ) -> Option<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let stop = Arc::clone(&stop);
            let path = path.to_path_buf();
            std::thread::Builder::new()
                .name("son-du-fond".into())
                .spawn(move || run(&path, duration, &sync, &paused, &settings, &audio, &stop))
        };
        match thread {
            Ok(thread) => Some(Self {
                stop,
                thread: Some(thread),
            }),
            Err(err) => {
                tracing::error!(%err, "thread audio non créé");
                None
            }
        }
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            match join_within(thread, STOP_TIMEOUT) {
                Joined::Done => {}
                Joined::Panicked => tracing::error!("le thread audio a paniqué"),
                Joined::Abandoned => tracing::error!("thread audio bloqué (WASAPI) : abandonné"),
            }
        }
    }
}

fn read<T: Clone>(lock: &RwLock<T>) -> T {
    lock.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Boucle du thread audio : (ré)ouvre la sortie au besoin, mesure les autres applis,
/// alimente le tampon.
fn run(
    path: &Path,
    duration: f64,
    sync: &PlaybackSync,
    paused: &AtomicBool,
    settings: &SharedSettings,
    audio: &SharedAudio,
    stop: &AtomicBool,
) {
    let _com = match ComGuard::init_mta() {
        Ok(guard) => guard,
        Err(err) => {
            tracing::error!(%err, "COM indisponible, pas de son");
            return;
        }
    };
    let mut playback: Option<Playback> = None;
    let mut meter: Option<OtherAppsMeter> = None;
    let mut ducker = Ducker::default();
    let mut last_meter = Instant::now();
    let mut retry_at = Instant::now();
    let mut no_audio_logged = false;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(TICK);
        let config = read(audio);
        let s = read(settings);
        let now = Instant::now();

        // Ducking : mesure du son des autres applis.
        if now - last_meter >= METER_PERIOD {
            let dt = (now - last_meter).as_secs_f32();
            last_meter = now;
            let peak = if config.enabled && config.ducking {
                if meter.is_none() {
                    meter = OtherAppsMeter::open_default().ok();
                }
                meter.as_ref().and_then(|m| m.peak().ok())
            } else {
                None
            };
            if peak.is_none() {
                meter = None; // rouvert au besoin (périphérique changé)
            }
            let was = ducker.factor < 0.999;
            ducker.update(peak.unwrap_or(0.0), now, &config, dt);
            let is = ducker.factor < 0.999;
            if is != was {
                if is {
                    tracing::info!(
                        crête = format!("{:.3}", peak.unwrap_or(0.0)),
                        "autre appli sonore : son du fond baissé"
                    );
                } else {
                    tracing::info!("son du fond rétabli");
                }
            }
        }

        // Son coupé, ou vitesse ≠ 1 (le son serait faux) : on libère la carte son.
        // Vidéo en pause (fond caché) : silence aussi ; reprise recalée sur l'image.
        let playable =
            config.enabled && (s.speed - 1.0).abs() < 0.01 && !paused.load(Ordering::Relaxed);
        if !playable {
            if playback.take().is_some() {
                tracing::info!("son du fond en pause");
            }
            continue;
        }
        if playback.is_none() && now >= retry_at {
            match Playback::open(path, duration) {
                Ok(Some(p)) => {
                    tracing::info!(débit = p.rate, "son du fond démarré");
                    playback = Some(p);
                }
                Ok(None) => {
                    if !no_audio_logged {
                        tracing::info!(fichier = %path.display(), "vidéo sans son");
                        no_audio_logged = true;
                    }
                    retry_at = now + Duration::from_secs(3600);
                }
                Err(err) => {
                    tracing::warn!(
                        err = format!("{err:#}"),
                        "sortie son indisponible, nouvel essai dans 2 s"
                    );
                    retry_at = now + Duration::from_secs(2);
                }
            }
        }
        let Some(p) = playback.as_mut() else {
            continue;
        };
        let gain = target_gain(&config, &s, ducker.factor);
        if let Err(err) = p.pump(sync, &s, gain) {
            // Périphérique débranché ou changé : on rouvre sur le nouveau par défaut.
            tracing::warn!(err = format!("{err:#}"), "sortie son perdue, réouverture");
            playback = None;
            meter = None;
            retry_at = now + Duration::from_millis(500);
        }
    }
}

/// Volume visé (avant lissage).
fn target_gain(config: &AudioConfig, s: &WallpaperSettings, duck: f32) -> f32 {
    if !config.enabled || s.muted {
        0.0
    } else {
        config.volume * s.volume * duck
    }
}

/// Baisse automatique du fond quand une autre application joue du son.
#[derive(Debug)]
struct Ducker {
    /// Facteur appliqué au volume (1 = aucune baisse).
    factor: f32,
    last_loud: Option<Instant>,
}

impl Default for Ducker {
    fn default() -> Self {
        Self {
            factor: 1.0,
            last_loud: None,
        }
    }
}

impl Ducker {
    fn update(&mut self, peak: f32, now: Instant, config: &AudioConfig, dt: f32) {
        if peak > LOUD_PEAK {
            self.last_loud = Some(now);
        }
        let active = config.ducking
            && self
                .last_loud
                .is_some_and(|t| now.saturating_duration_since(t) < DUCK_HOLD);
        let target = if active { config.duck_level } else { 1.0 };
        let step = dt
            / if target < self.factor {
                DUCK_ATTACK
            } else {
                DUCK_RELEASE
            };
        self.factor = if target < self.factor {
            (self.factor - step).max(target)
        } else {
            (self.factor + step).min(target)
        };
    }
}

/// Plage de boucle `[start, end)` en temps média.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LoopRange {
    start: f64,
    end: f64,
}

impl LoopRange {
    fn of(s: &WallpaperSettings, duration: f64) -> Self {
        let start = s.trim_start;
        let end = s.trim_end.unwrap_or(duration);
        Self {
            start,
            end: if end > start + 0.1 { end } else { start + 0.1 },
        }
    }

    fn len(self) -> f64 {
        self.end - self.start
    }

    /// Ramène une position dans la boucle.
    fn wrap(self, t: f64) -> f64 {
        self.start + (t - self.start).rem_euclid(self.len())
    }

    /// Écart signé le plus court entre deux positions de la boucle.
    fn diff(self, a: f64, b: f64) -> f64 {
        let half = self.len() / 2.0;
        (a - b + half).rem_euclid(self.len()) - half
    }
}

/// Sortie ouverte + décodeur + file d'échantillons.
struct Playback {
    output: AudioOutput,
    decoder: AudioDecoder,
    rate: u32,
    duration: f64,
    /// Échantillons décodés en attente (stéréo entrelacé).
    queue: VecDeque<f32>,
    /// Temps média du premier échantillon de `queue` (prochain écrit).
    write_pos: f64,
    /// Temps média juste après le dernier échantillon de `queue`.
    fill_pos: f64,
    /// Origine du temps média (horodatage absolu de la première image vidéo).
    origin: f64,
    range: Option<LoopRange>,
    /// Volume appliqué (lissé).
    gain: f32,
    last_check: Option<Instant>,
    /// Images restantes du fondu d'entrée anti-clic après un retour en début de boucle.
    fade_in: usize,
    scratch: Vec<f32>,
}

impl Playback {
    fn open(path: &Path, duration: f64) -> anyhow::Result<Option<Self>> {
        let output = AudioOutput::open_default()?;
        let rate = output.sample_rate();
        let Some(decoder) = AudioDecoder::open(path, rate)? else {
            return Ok(None);
        };
        Ok(Some(Self {
            output,
            decoder,
            rate,
            duration,
            queue: VecDeque::new(),
            write_pos: 0.0,
            fill_pos: 0.0,
            origin: 0.0,
            range: None,
            gain: 0.0,
            last_check: None,
            fade_in: 0,
            scratch: Vec::new(),
        }))
    }

    /// Recale le son sur `position` (temps média) : file vidée, décodeur repositionné,
    /// volume reparti de zéro (fondu d'entrée).
    fn seek(&mut self, position: f64) -> anyhow::Result<()> {
        self.decoder.seek(position + self.origin)?;
        self.queue.clear();
        self.write_pos = position;
        self.fill_pos = position;
        self.gain = 0.0;
        Ok(())
    }

    /// Alimente le tampon WASAPI jusqu'à [`TARGET_FILL`] et corrige la dérive.
    fn pump(
        &mut self,
        sync: &PlaybackSync,
        s: &WallpaperSettings,
        gain: f32,
    ) -> anyhow::Result<()> {
        // Pas encore d'image affichée : on attend la vidéo.
        let Some(point) = sync.get() else {
            return Ok(());
        };
        let rate = f64::from(self.rate);
        let range = LoopRange::of(s, self.duration);
        let padding = f64::from(self.output.padding()?) / rate;
        let now = Instant::now();
        let expected = range.wrap(point.media_at(now));

        // Recalage : premier passage, plage modifiée, ou dérive au-delà du seuil.
        let check_due = self
            .last_check
            .is_none_or(|t| now - t >= Duration::from_millis(200));
        if self.range != Some(range) || check_due {
            self.last_check = Some(now);
            let heard = range.wrap(self.write_pos - padding);
            let drift = range.diff(expected, heard);
            if self.range != Some(range) || drift.abs() > MAX_DRIFT {
                if self.range.is_some() {
                    tracing::debug!(
                        dérive_ms = format!("{:.0}", drift * 1000.0),
                        "recalage du son"
                    );
                }
                self.origin = point.origin;
                self.range = Some(range);
                // Ce qu'on écrit maintenant sera entendu après le contenu du tampon.
                self.seek(range.wrap(expected + padding))?;
            }
        }

        // Place à remplir.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // ≤ 100 ms
        let wanted = ((TARGET_FILL - padding).max(0.0) * rate) as usize;
        let free = (self.output.buffer_frames() as usize).saturating_sub((padding * rate) as usize);
        let frames = wanted.min(free);
        if frames == 0 {
            self.output.start()?;
            return Ok(());
        }
        self.fill(frames, range)?;

        // Volume lissé, échantillon par échantillon.
        #[allow(clippy::cast_possible_truncation)]
        let k = (1.0 - (-1.0 / (GAIN_SMOOTHING * rate)).exp()) as f32;
        let mut block: Vec<f32> = Vec::with_capacity(frames * AUDIO_CHANNELS);
        for _ in 0..frames {
            self.gain += (gain - self.gain) * k;
            for _ in 0..AUDIO_CHANNELS {
                let sample = self.queue.pop_front().unwrap_or(0.0);
                block.push(sample * self.gain);
            }
        }
        self.output.write(&block)?;
        #[allow(clippy::cast_precision_loss)]
        let advanced = frames as f64 / rate;
        self.write_pos = range.wrap(self.write_pos + advanced);
        self.output.start()?;
        Ok(())
    }

    /// Décode jusqu'à avoir `frames` images en file, en bouclant sur `range`.
    fn fill(&mut self, frames: usize, range: LoopRange) -> anyhow::Result<()> {
        let rate = f64::from(self.rate);
        let ch = AUDIO_CHANNELS;
        let mut guard = 0;
        while self.queue.len() < frames * ch {
            guard += 1;
            if guard > 200 {
                break; // fichier atypique : on comble de silence plutôt que bloquer
            }
            // Fin de boucle atteinte : on repart au début (fondu très court pour le clic).
            if self.fill_pos >= range.end - 0.5 / rate {
                self.decoder.seek(range.start + self.origin)?;
                self.fill_pos = range.start;
                self.fade_in = FADE_FRAMES;
                continue;
            }
            self.scratch.clear();
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let room = ((range.end - self.fill_pos) * rate).ceil() as usize;
            match self.decoder.next_block(&mut self.scratch)? {
                None => {
                    // Son plus court que la vidéo : silence jusqu'à la fin de boucle.
                    let n = room.min(frames * 2);
                    self.queue.extend(std::iter::repeat_n(0.0, n * ch));
                    #[allow(clippy::cast_precision_loss)]
                    let advance = n as f64 / rate;
                    self.fill_pos += advance;
                }
                Some(pts) => {
                    let rel = pts - self.origin;
                    let available = self.scratch.len() / ch;
                    // Échantillons antérieurs à la position voulue (après un seek).
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let skip =
                        (((self.fill_pos - rel) * rate).round().max(0.0) as usize).min(available);
                    // Trou dans le flux : silence.
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let gap = (((rel - self.fill_pos) * rate).round().max(0.0) as usize)
                        .min(self.rate as usize);
                    if gap > 1 {
                        self.queue.extend(std::iter::repeat_n(0.0, gap * ch));
                        #[allow(clippy::cast_precision_loss)]
                        let advance = gap as f64 / rate;
                        self.fill_pos += advance;
                    }
                    let take = (available - skip).min(room.saturating_sub(gap));
                    let start = skip * ch;
                    let first = self.queue.len();
                    self.queue.extend(&self.scratch[start..start + take * ch]);
                    // Fondu d'entrée après un retour en début de boucle.
                    let n = self.fade_in.min(take);
                    for i in 0..n {
                        #[allow(clippy::cast_precision_loss)]
                        let g = (FADE_FRAMES - self.fade_in + i) as f32 / FADE_FRAMES as f32;
                        for c in 0..ch {
                            self.queue[first + i * ch + c] *= g;
                        }
                    }
                    self.fade_in -= n;
                    #[allow(clippy::cast_precision_loss)]
                    let advance = take as f64 / rate;
                    self.fill_pos += advance;
                    if take < available - skip {
                        // Coupé à la fin de boucle : petit fondu de sortie anti-clic.
                        fade_tail(&mut self.queue, FADE_FRAMES);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Atténue linéairement les `frames` dernières images de la file.
fn fade_tail(queue: &mut VecDeque<f32>, frames: usize) {
    let total = queue.len() / AUDIO_CHANNELS;
    let n = frames.min(total);
    for i in 0..n {
        #[allow(clippy::cast_precision_loss)]
        let g = i as f32 / n as f32;
        for c in 0..AUDIO_CHANNELS {
            let idx = (total - 1 - i) * AUDIO_CHANNELS + c;
            queue[idx] *= g;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_range_wraps_and_measures_shortest_drift() {
        let r = LoopRange {
            start: 5.0,
            end: 8.0,
        };
        assert!((r.wrap(8.5) - 5.5).abs() < 1e-9);
        assert!((r.wrap(4.0) - 7.0).abs() < 1e-9);
        // 7,9 et 5,1 ne sont qu'à 0,2 s d'écart en passant par la fin de boucle.
        assert!((r.diff(5.1, 7.9) - 0.2).abs() < 1e-9);
        assert!((r.diff(7.9, 5.1) + 0.2).abs() < 1e-9);
        assert!((r.diff(6.0, 6.03) + 0.03).abs() < 1e-9);
    }

    #[test]
    fn loop_range_defaults_to_video_duration() {
        let s = WallpaperSettings::default();
        assert_eq!(
            LoopRange::of(&s, 20.0),
            LoopRange {
                start: 0.0,
                end: 20.0
            }
        );
        let trimmed = WallpaperSettings {
            trim_start: 3.0,
            trim_end: Some(2.0), // incohérent : plage minimale
            ..WallpaperSettings::default()
        };
        assert!(LoopRange::of(&trimmed, 20.0).len() > 0.0);
    }

    #[test]
    fn gain_combines_general_video_and_ducking() {
        let config = AudioConfig {
            enabled: true,
            volume: 0.5,
            ..AudioConfig::default()
        };
        let s = WallpaperSettings {
            volume: 0.8,
            ..WallpaperSettings::default()
        };
        assert!((target_gain(&config, &s, 0.5) - 0.2).abs() < 1e-6);
        let muted = WallpaperSettings {
            muted: true,
            ..s.clone()
        };
        assert_eq!(target_gain(&config, &muted, 1.0), 0.0);
        let off = AudioConfig {
            enabled: false,
            ..config
        };
        assert_eq!(target_gain(&off, &s, 1.0), 0.0);
    }

    #[test]
    fn ducker_lowers_fast_and_recovers_slowly() {
        let config = AudioConfig {
            enabled: true,
            ducking: true,
            duck_level: 0.2,
            ..AudioConfig::default()
        };
        let mut d = Ducker::default();
        let t0 = Instant::now();
        // Une autre appli joue : baisse complète en ~0,25 s.
        for i in 0..4 {
            d.update(0.3, t0 + Duration::from_millis(100 * i), &config, 0.1);
        }
        assert!((d.factor - 0.2).abs() < 1e-6, "{}", d.factor);
        // Silence : le niveau tient 1,5 s, puis remonte en ~1,2 s.
        d.update(0.0, t0 + Duration::from_millis(1000), &config, 0.1);
        assert!((d.factor - 0.2).abs() < 1e-6);
        let mut t = t0 + Duration::from_millis(2000);
        for _ in 0..5 {
            d.update(0.0, t, &config, 0.1);
            t += Duration::from_millis(100);
        }
        assert!(d.factor > 0.2 && d.factor < 1.0, "{}", d.factor);
        for _ in 0..20 {
            d.update(0.0, t, &config, 0.1);
            t += Duration::from_millis(100);
        }
        assert!((d.factor - 1.0).abs() < 1e-6);
        // Ducking désactivé : jamais de baisse.
        let off = AudioConfig {
            ducking: false,
            ..config
        };
        let mut d = Ducker::default();
        d.update(1.0, t0, &off, 0.1);
        assert!((d.factor - 1.0).abs() < 1e-6);
    }

    #[test]
    fn fade_tail_reaches_zero() {
        let mut q: VecDeque<f32> = std::iter::repeat_n(1.0, 20).collect();
        fade_tail(&mut q, 4);
        assert_eq!(q[19], 0.0);
        assert_eq!(q[18], 0.0);
        assert!(q[12] > 0.0 && q[12] < 1.0);
        assert_eq!(q[0], 1.0);
    }
}
