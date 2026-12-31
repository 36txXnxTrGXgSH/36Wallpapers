//! Pause intelligente et statistiques, côté appli principale.
//!
//! Toutes les 500 ms (100 ms quand une fenêtre cache le fond, et aussitôt qu'une fenêtre
//! bouge) : observation des fenêtres, de la session et de l'alimentation
//! (wp-ffi), décision par écran (règles de wp-core), application à la session. Toutes les
//! 2 s, si la fenêtre est ouverte : écriture de `donnees\etat.toml`.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use wp_core::config::Config;
use wp_core::occlusion::{self, Rect};
use wp_core::paths;
use wp_core::performance::{Covered, PauseReason};
use wp_core::stats::{ScreenStats, Stats};
use wp_ffi::activity::{self, Activity, Cover};

use crate::session::Session;

const SAMPLE_PERIOD: Duration = Duration::from_millis(500);
/// Fond caché par des fenêtres : elles peuvent s'écarter à tout instant.
const FAST_PERIOD: Duration = Duration::from_millis(100);
/// Après un mouvement de fenêtre, surveillance rapprochée le temps des animations.
const FAST_AFTER_EVENT: Duration = Duration::from_millis(700);
const STATS_PERIOD: Duration = Duration::from_secs(2);
/// La fenêtre est considérée ouverte si elle a interrogé l'appli récemment.
const UI_TIMEOUT: Duration = Duration::from_secs(10);

/// Ce que l'appli doit faire après un tour de surveillance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchEvent {
    None,
    /// Jeu, session verrouillée… depuis assez longtemps : libérer les décodeurs.
    Sleep,
    /// Décodeurs libérés, mais le fond est visible ou peut le redevenir d'un instant à
    /// l'autre : les rouvrir.
    Wake,
}

/// Suivi de l'activité et des statistiques.
#[derive(Debug)]
pub struct Watch {
    started: Instant,
    last_sample: Option<Instant>,
    activity: Activity,
    /// Dernière interrogation par la fenêtre.
    ui_seen: Option<Instant>,
    last_stats: Option<(Instant, u64)>,
    /// Images présentées par écran à la dernière mesure.
    frames: HashMap<String, u64>,
    /// Temps de pause cumulé par écran, et début de la pause en cours.
    paused_total: HashMap<String, Duration>,
    paused_since: HashMap<String, Instant>,
    /// Depuis quand les décodeurs pourraient être libérés.
    releasable_since: Option<Instant>,
    /// Surveillance rapprochée jusqu'à cet instant.
    fast_until: Option<Instant>,
    /// Un écran au moins est caché par de simples fenêtres.
    window_cover: bool,
    /// Pause manuelle (icône) : tous les écrans.
    manual_pause: bool,
    /// Charge GPU du processus (ouverte à la première écriture des statistiques).
    gpu: Option<wp_ffi::gpu_meter::GpuMeter>,
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            last_sample: None,
            activity: Activity::default(),
            ui_seen: None,
            last_stats: None,
            frames: HashMap::new(),
            paused_total: HashMap::new(),
            paused_since: HashMap::new(),
            releasable_since: None,
            fast_until: None,
            window_cover: false,
            manual_pause: false,
            gpu: None,
        }
    }
}

impl Watch {
    /// La fenêtre vient d'interroger l'appli.
    pub fn ui_seen(&mut self) {
        self.ui_seen = Some(Instant::now());
    }

    /// Une fenêtre vient de bouger : observer tout de suite, puis de près un court moment
    /// (l'événement précède souvent la fin de l'animation).
    pub fn windows_changed(&mut self) {
        self.last_sample = None;
        self.fast_until = Some(Instant::now() + FAST_AFTER_EVENT);
    }

    fn period(&self, now: Instant) -> Duration {
        if self.window_cover || self.fast_until.is_some_and(|t| now < t) {
            FAST_PERIOD
        } else {
            SAMPLE_PERIOD
        }
    }

    /// Attente maximale de la boucle principale avant le prochain [`Self::tick`].
    pub fn max_wait_ms(&self) -> u32 {
        if self.period(Instant::now()) == FAST_PERIOD {
            100
        } else {
            250
        }
    }

    /// À appeler à chaque tour de boucle ; ne travaille qu'aux échéances.
    pub fn tick(
        &mut self,
        session: Option<&mut Session>,
        config: &Config,
        manual_pause: bool,
    ) -> WatchEvent {
        self.manual_pause = manual_pause;
        let now = Instant::now();
        let period = self.period(now);
        if self.last_sample.is_some_and(|t| now - t < period) {
            return WatchEvent::None;
        }
        self.last_sample = Some(now);
        self.activity = activity::sample();
        let Some(session) = session else {
            self.window_cover = false;
            self.releasable_since = None;
            return WatchEvent::None;
        };
        session.keep_in_front();
        self.apply(session, config);
        let stats_due = self.ui_seen.is_some_and(|t| now - t < UI_TIMEOUT)
            && self.last_stats.is_none_or(|(t, _)| now - t >= STATS_PERIOD);
        if stats_due {
            self.write_stats(session, config);
        }
        let can_release = session.can_release();
        if session.is_resting() {
            self.releasable_since = None;
            return if can_release {
                WatchEvent::None
            } else {
                WatchEvent::Wake
            };
        }
        if !can_release {
            self.releasable_since = None;
            return WatchEvent::None;
        }
        let since = *self.releasable_since.get_or_insert(now);
        let delay = config.performance.deep_sleep_s;
        if delay > 0 && now - since >= Duration::from_secs(u64::from(delay)) {
            self.releasable_since = None;
            return WatchEvent::Sleep;
        }
        WatchEvent::None
    }

    fn apply(&mut self, session: &mut Session, config: &Config) {
        let rules = &config.performance;
        let activity = &self.activity;
        let any_fullscreen = activity.any_fullscreen();
        let manual = self.manual_pause;
        let windows: Vec<Rect> = activity.windows.iter().map(|w| rect(*w)).collect();
        let changes = session.apply_pauses(|monitor| {
            if manual {
                return Some(PauseReason::Manual);
            }
            let cover = match activity.cover_of(monitor.handle) {
                Some(Cover::Fullscreen) => Some(Covered::Fullscreen),
                Some(Cover::Maximized) => Some(Covered::Maximized),
                None => activity
                    .work_areas
                    .iter()
                    .find(|(handle, _)| *handle == monitor.handle)
                    .filter(|(_, area)| occlusion::is_hidden(rect(*area), &windows))
                    .map(|_| Covered::Hidden),
            };
            rules.decide(cover, any_fullscreen, activity.locked, activity.on_battery)
        });
        for (name, reason) in changes {
            match reason {
                Some(reason) => tracing::info!(écran = %name, raison = ?reason, "fond en pause"),
                None => tracing::info!(écran = %name, "fond relancé"),
            }
        }
        // Temps de pause par écran (clé), recalculé d'après l'état réel de la session.
        let now = Instant::now();
        self.window_cover = false;
        for state in session.states() {
            self.window_cover |= state.paused.is_some_and(PauseReason::is_window_cover);
            let key = state.monitor.key();
            match (state.paused.is_some(), self.paused_since.contains_key(&key)) {
                (true, false) => {
                    self.paused_since.insert(key, now);
                }
                (false, true) => {
                    if let Some(since) = self.paused_since.remove(&key) {
                        *self.paused_total.entry(key).or_default() += now - since;
                    }
                }
                _ => {}
            }
        }
    }

    fn write_stats(&mut self, session: &Session, config: &Config) {
        let now = Instant::now();
        let usage = activity::process_usage();
        if self.gpu.is_none() {
            self.gpu = wp_ffi::gpu_meter::GpuMeter::open();
        }
        let gpu = self
            .gpu
            .as_mut()
            .map(wp_ffi::gpu_meter::GpuMeter::sample)
            .unwrap_or_default();
        let (elapsed, cpu_percent) = match self.last_stats {
            Some((t, cpu)) => {
                let elapsed = (now - t).as_secs_f64();
                #[allow(clippy::cast_precision_loss)] // compteurs CPU < 2^53
                let used = usage.cpu_100ns.saturating_sub(cpu) as f64 / 1e7;
                let cpus = std::thread::available_parallelism().map_or(1, usize::from);
                #[allow(clippy::cast_precision_loss)]
                let percent = used / elapsed / cpus as f64 * 100.0;
                (elapsed, percent)
            }
            None => (0.0, 0.0),
        };
        self.last_stats = Some((now, usage.cpu_100ns));
        let screens = session
            .states()
            .into_iter()
            .map(|s| {
                let name = s.monitor.name.clone();
                let key = s.monitor.key();
                let before = self
                    .frames
                    .insert(key.clone(), s.frames)
                    .unwrap_or(s.frames);
                #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
                let fps = if elapsed > 0.0 {
                    (s.frames.saturating_sub(before) as f64 / elapsed) as f32
                } else {
                    0.0
                };
                let running = self
                    .paused_since
                    .get(&key)
                    .map_or(Duration::ZERO, |t| now - *t);
                let total = self.paused_total.get(&key).copied().unwrap_or_default() + running;
                ScreenStats {
                    key,
                    name,
                    fps,
                    paused: s.paused,
                    paused_s: total.as_secs(),
                    own: s.own,
                }
            })
            .collect();
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let stats = Stats {
            updated: unix_now(),
            uptime_s: self.started.elapsed().as_secs(),
            cpu_percent: cpu_percent as f32,
            memory_mb: usage.private_bytes as f32 / 1_048_576.0,
            gpu_percent: gpu.percent,
            gpu_memory_mb: gpu.dedicated_bytes as f32 / 1_048_576.0,
            decoders: u32::try_from(session.decoders()).unwrap_or(0),
            fps_cap: config.performance.effective_fps(config.max_fps),
            session_locked: self.activity.locked,
            on_battery: self.activity.on_battery,
            deep_sleep: session.is_resting(),
            screens,
        };
        if let Err(err) = stats.save(&paths::stats_path()) {
            tracing::debug!(%err, "statistiques non écrites");
        }
    }
}

fn rect((left, top, right, bottom): activity::Bounds) -> Rect {
    Rect::new(left, top, right, bottom)
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}
