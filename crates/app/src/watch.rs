//! Pause intelligente et statistiques, côté appli principale.
//!
//! Toutes les 500 ms : observation des fenêtres, de la session et de l'alimentation
//! (wp-ffi), décision par écran (règles de wp-core), application à la session. Toutes les
//! 2 s, si la fenêtre est ouverte : écriture de `donnees\etat.toml`.

use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use wp_core::config::Config;
use wp_core::paths;
use wp_core::performance::Covered;
use wp_core::stats::{ScreenStats, Stats};
use wp_ffi::activity::{self, Activity, Cover};

use crate::session::Session;

const SAMPLE_PERIOD: Duration = Duration::from_millis(500);
const STATS_PERIOD: Duration = Duration::from_secs(2);
/// La fenêtre est considérée ouverte si elle a interrogé l'appli récemment.
const UI_TIMEOUT: Duration = Duration::from_secs(10);

/// Ce que l'appli doit faire après un tour de surveillance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchEvent {
    None,
    /// Tous les écrans sont en pause depuis assez longtemps : libérer la session.
    Sleep,
    /// En veille profonde, un écran redevient visible : reconstruire la session.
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
    /// Depuis quand tous les écrans sont en pause.
    all_paused_since: Option<Instant>,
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
            all_paused_since: None,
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

    /// À appeler à chaque tour de boucle ; ne travaille qu'aux échéances. `sleeping` :
    /// l'appli est en veille profonde (pas de session).
    pub fn tick(
        &mut self,
        session: Option<&mut Session>,
        config: &Config,
        sleeping: bool,
        manual_pause: bool,
    ) -> WatchEvent {
        self.manual_pause = manual_pause;
        let now = Instant::now();
        if self.last_sample.is_some_and(|t| now - t < SAMPLE_PERIOD) {
            return WatchEvent::None;
        }
        self.last_sample = Some(now);
        self.activity = activity::sample();
        let stats_due = self.ui_seen.is_some_and(|t| now - t < UI_TIMEOUT)
            && self.last_stats.is_none_or(|(t, _)| now - t >= STATS_PERIOD);
        if let Some(session) = session {
            self.apply(session, config);
            if stats_due {
                self.write_stats(session, config);
            }
            // Veille profonde après un long moment sans rien de visible.
            if session.all_paused() {
                let since = *self.all_paused_since.get_or_insert(now);
                let delay = config.performance.deep_sleep_s;
                if delay > 0 && now - since >= Duration::from_secs(u64::from(delay)) {
                    self.all_paused_since = None;
                    return WatchEvent::Sleep;
                }
            } else {
                self.all_paused_since = None;
            }
        } else if sleeping {
            let decisions = self.decisions_without_session(config);
            if stats_due {
                self.write_sleep_stats(&decisions, config);
            }
            if decisions.iter().any(|(_, _, reason)| reason.is_none()) {
                return WatchEvent::Wake;
            }
        }
        WatchEvent::None
    }

    /// Décision pour chaque écran choisi, sans session (veille profonde).
    fn decisions_without_session(
        &self,
        config: &Config,
    ) -> Vec<(String, String, Option<wp_core::performance::PauseReason>)> {
        let monitors = wp_ffi::monitors::enumerate().unwrap_or_default();
        let any_fullscreen = self.activity.any_fullscreen();
        monitors
            .into_iter()
            .filter(|m| config.screens.is_empty() || config.screens.contains(&m.key()))
            .map(|m| {
                let cover = self.activity.cover_of(m.handle).map(|c| match c {
                    Cover::Fullscreen => Covered::Fullscreen,
                    Cover::Maximized => Covered::Maximized,
                });
                let reason = if self.manual_pause {
                    Some(wp_core::performance::PauseReason::Manual)
                } else {
                    config.performance.decide(
                        cover,
                        any_fullscreen,
                        self.activity.locked,
                        self.activity.on_battery,
                    )
                };
                (m.key(), m.name, reason)
            })
            .collect()
    }

    fn write_sleep_stats(
        &mut self,
        decisions: &[(String, String, Option<wp_core::performance::PauseReason>)],
        config: &Config,
    ) {
        let now = Instant::now();
        let usage = activity::process_usage();
        self.last_stats = Some((now, usage.cpu_100ns));
        let screens = decisions
            .iter()
            .map(|(key, name, reason)| {
                let running = self
                    .paused_since
                    .get(key)
                    .map_or(Duration::ZERO, |t| now - *t);
                let total = self.paused_total.get(key).copied().unwrap_or_default() + running;
                ScreenStats {
                    key: key.clone(),
                    name: name.clone(),
                    fps: 0.0,
                    paused: *reason,
                    paused_s: total.as_secs(),
                    own: config.displays.iter().any(|d| &d.screen == key),
                }
            })
            .collect();
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let stats = Stats {
            updated: unix_now(),
            uptime_s: self.started.elapsed().as_secs(),
            cpu_percent: 0.0,
            memory_mb: usage.private_bytes as f32 / 1_048_576.0,
            gpu_percent: 0.0,
            gpu_memory_mb: 0.0,
            decoders: 0,
            fps_cap: config.performance.effective_fps(config.max_fps),
            session_locked: self.activity.locked,
            on_battery: self.activity.on_battery,
            deep_sleep: true,
            screens,
        };
        if let Err(err) = stats.save(&paths::stats_path()) {
            tracing::debug!(%err, "statistiques non écrites");
        }
    }

    fn apply(&mut self, session: &mut Session, config: &Config) {
        let rules = &config.performance;
        let activity = &self.activity;
        let any_fullscreen = activity.any_fullscreen();
        let manual = self.manual_pause;
        let changes = session.apply_pauses(|monitor| {
            let cover = activity.cover_of(monitor.handle).map(|c| match c {
                Cover::Fullscreen => Covered::Fullscreen,
                Cover::Maximized => Covered::Maximized,
            });
            if manual {
                return Some(wp_core::performance::PauseReason::Manual);
            }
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
        for state in session.states() {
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
            deep_sleep: false,
            screens,
        };
        if let Err(err) = stats.save(&paths::stats_path()) {
            tracing::debug!(%err, "statistiques non écrites");
        }
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}
