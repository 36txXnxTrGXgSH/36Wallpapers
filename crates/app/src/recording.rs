//! Pilotage de l'enregistrement depuis l'appli principale : enregistrement en fichier
//! (démarrer/arrêter) et replay buffer permanent (clip instantané), avec notifications.

use std::time::{Duration, Instant};

use wp_capture::{
    Crop, Recorder, RecordingMode, RecordingRequest, clip_output_path, default_output_path,
};
use wp_core::config::{CaptureConfig, CaptureSource, Config, ReplayConfig};
use wp_core::paths;
use wp_ffi::capture::CaptureTarget;
use wp_ffi::monitors::{self, Monitor};
use wp_system::notify;

/// Délai avant de relancer un replay interrompu (écran débranché, fenêtre fermée…).
const REPLAY_RETRY: Duration = Duration::from_secs(5);

/// Enregistrement et replay éventuellement en cours.
#[derive(Debug, Default)]
pub struct RecordingControl {
    recorder: Option<Recorder>,
    replay: Option<Recorder>,
    /// Réglages avec lesquels le replay tourne (pour le relancer s'ils changent).
    replay_settings: Option<(CaptureConfig, ReplayConfig)>,
    replay_retry_at: Option<Instant>,
}

impl RecordingControl {
    pub fn is_recording(&self) -> bool {
        self.recorder.is_some()
    }

    pub fn is_replay_active(&self) -> bool {
        self.replay.is_some()
    }

    /// Démarre l'enregistrement en fichier (sans effet si déjà en cours).
    pub fn start(&mut self, config: &Config) {
        if self.recorder.is_some() {
            return;
        }
        let mode = RecordingMode::File(default_output_path(&paths::captures_dir()));
        match request(&config.capture, mode).map(Recorder::start) {
            Some(Ok(recorder)) => self.recorder = Some(recorder),
            Some(Err(err)) => {
                tracing::error!(%err, "enregistrement impossible");
                toast(
                    config,
                    config.language.texts().toast_error,
                    &err.to_string(),
                );
            }
            None => {
                tracing::error!(source = ?config.capture.source, "source d'enregistrement introuvable")
            }
        }
    }

    /// Arrête l'enregistrement en fichier et prévient l'utilisateur.
    pub fn stop(&mut self, config: &Config) {
        let Some(recorder) = self.recorder.take() else {
            return;
        };
        let elapsed = recorder.elapsed();
        match recorder.stop() {
            Ok(summary) if summary.frames_encoded == 0 => {
                // Rien d'enregistré (arrêt immédiat) : pas de fichier vide dans la bibliothèque.
                tracing::info!(fichier = %summary.path.display(), "enregistrement vide supprimé");
                let _ = std::fs::remove_file(&summary.path);
            }
            Ok(summary) => {
                if summary.frames_dropped > 0 {
                    tracing::warn!(
                        perdues = summary.frames_dropped,
                        "des images ont été perdues : baisser la cadence ou la définition"
                    );
                }
                let name = summary
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let body = format!("{name} · {} s", summary.duration.as_secs());
                toast(config, config.language.texts().toast_recording_saved, &body);
            }
            Err(err) => {
                tracing::error!(%err, duree_s = elapsed.as_secs(), "fin d'enregistrement en erreur");
                toast(
                    config,
                    config.language.texts().toast_error,
                    &err.to_string(),
                );
            }
        }
    }

    pub fn toggle(&mut self, config: &Config) {
        if self.is_recording() {
            self.stop(config);
        } else {
            self.start(config);
        }
    }

    /// Aligne le replay sur la configuration : le démarre, l'arrête, ou le relance si
    /// la source ou les réglages ont changé.
    pub fn sync_replay(&mut self, config: &Config) {
        let wanted = config
            .replay
            .enabled
            .then(|| (config.capture.clone(), config.replay.clone()));
        if wanted == self.replay_settings && (self.replay.is_some() || wanted.is_none()) {
            return;
        }
        if let Some(replay) = self.replay.take() {
            let _ = replay.stop();
            tracing::info!("replay arrêté");
        }
        self.replay_settings = None;
        let Some((capture, replay)) = wanted else {
            return;
        };
        let mode = RecordingMode::Replay {
            seconds: replay.seconds,
        };
        match request(&capture, mode).map(Recorder::start) {
            Some(Ok(recorder)) => {
                tracing::info!(secondes = replay.seconds, "replay actif");
                self.replay = Some(recorder);
                self.replay_settings = Some((capture, replay));
                self.replay_retry_at = None;
            }
            Some(Err(err)) => {
                tracing::error!(%err, "replay impossible");
                self.replay_retry_at = Some(Instant::now() + REPLAY_RETRY);
            }
            None => {
                tracing::warn!("source du replay introuvable");
                self.replay_retry_at = Some(Instant::now() + REPLAY_RETRY);
            }
        }
    }

    /// Clip instantané : sauvegarde les dernières secondes du replay.
    pub fn save_replay(&mut self, config: &Config) {
        let t = config.language.texts();
        match &self.replay {
            Some(replay) => {
                let path = clip_output_path(&paths::captures_dir());
                if replay.save_replay(path, config.replay.seconds) {
                    wp_ffi::shell::beep(true);
                } else {
                    wp_ffi::shell::beep(false);
                    toast(config, t.toast_error, t.toast_replay_off_body);
                }
            }
            None => {
                tracing::info!("F9 : replay désactivé, rien à sauvegarder");
                wp_ffi::shell::beep(false);
                toast(config, t.toast_replay_off, t.toast_replay_off_body);
            }
        }
    }

    /// À appeler régulièrement : détecte les arrêts inattendus et les clips terminés.
    /// Renvoie `true` si l'état affiché (icône, fenêtre) doit être mis à jour.
    pub fn poll(&mut self, config: &Config) -> bool {
        let mut changed = false;
        if self.recorder.as_ref().is_some_and(|r| !r.is_running()) {
            tracing::warn!("enregistrement interrompu");
            self.stop(config);
            changed = true;
        }
        if let Some(replay) = &self.replay {
            for result in replay.take_saved() {
                let t = config.language.texts();
                match result {
                    Ok(path) => {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        toast(config, t.toast_clip_saved, &name);
                    }
                    Err(err) => toast(config, t.toast_error, &err),
                }
            }
            if !replay.is_running() {
                tracing::warn!("replay interrompu, nouvel essai dans 5 s");
                self.replay = None;
                self.replay_settings = None;
                self.replay_retry_at = Some(Instant::now() + REPLAY_RETRY);
                changed = true;
            }
        }
        if self.replay.is_none()
            && config.replay.enabled
            && self.replay_retry_at.is_some_and(|t| Instant::now() >= t)
        {
            self.sync_replay(config);
            changed |= self.replay.is_some();
        }
        changed
    }

    /// Arrête tout (fermeture de l'appli).
    pub fn stop_all(&mut self, config: &Config) {
        self.stop(config);
        if let Some(replay) = self.replay.take() {
            let _ = replay.stop();
        }
    }
}

fn toast(config: &Config, title: &str, body: &str) {
    if config.notifications {
        notify::show(title, body);
    }
}

/// Construit la demande d'enregistrement pour la source configurée.
fn request(capture: &CaptureConfig, mode: RecordingMode) -> Option<RecordingRequest> {
    let (target, crop) = resolve_target(&capture.source)?;
    let hdr = capture.hdr && wp_ffi::hdr::target_hdr(target).is_some();
    Some(RecordingRequest {
        hdr,
        target,
        crop,
        fps: capture.fps,
        bitrate_mbps: capture.bitrate_mbps,
        codec: capture.codec,
        system_audio: capture.system_audio,
        system_device: capture.system_device.clone(),
        microphone: capture.microphone.then(|| {
            (
                capture.microphone_device.clone(),
                capture.microphone_volume as f32 / 100.0,
            )
        }),
        mode,
    })
}

/// Traduit la source configurée en cible de capture (et zone éventuelle).
fn resolve_target(source: &CaptureSource) -> Option<(CaptureTarget, Option<Crop>)> {
    if let CaptureSource::Window { handle, .. } = source {
        return isize::try_from(*handle)
            .ok()
            .map(|h| (CaptureTarget::Window(h), None));
    }
    let monitors = monitors::enumerate().ok()?;
    let primary = || monitors.iter().find(|m| m.primary);
    match source {
        CaptureSource::Monitor { device } => monitors
            .iter()
            .find(|m| &m.device_name == device)
            // Écran débranché depuis : repli sur l'écran principal.
            .or_else(primary)
            .map(|m| (CaptureTarget::Monitor(m.handle), None)),
        CaptureSource::Region {
            x,
            y,
            width,
            height,
        } => {
            let monitor = monitor_for_region(&monitors, *x, *y, *width, *height)?;
            Some((
                CaptureTarget::Monitor(monitor.handle),
                Some(crop_in(monitor, *x, *y, *width, *height)),
            ))
        }
        CaptureSource::Primary | CaptureSource::Window { .. } => {
            primary().map(|m| (CaptureTarget::Monitor(m.handle), None))
        }
    }
}

/// Écran qui contient la plus grande part de la zone.
fn monitor_for_region(
    monitors: &[Monitor],
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Option<&Monitor> {
    let overlap = |m: &Monitor| {
        let w = i64::from(width.min(i32::MAX as u32));
        let h = i64::from(height.min(i32::MAX as u32));
        let left = i64::from(x).max(i64::from(m.rect.x));
        let top = i64::from(y).max(i64::from(m.rect.y));
        let right = (i64::from(x) + w).min(i64::from(m.rect.x) + i64::from(m.rect.width));
        let bottom = (i64::from(y) + h).min(i64::from(m.rect.y) + i64::from(m.rect.height));
        (right - left).max(0) * (bottom - top).max(0)
    };
    monitors
        .iter()
        .filter(|m| overlap(m) > 0)
        .max_by_key(|m| overlap(m))
}

/// Zone exprimée dans les coordonnées de l'écran, rognée à ses bords.
fn crop_in(monitor: &Monitor, x: i32, y: i32, width: u32, height: u32) -> Crop {
    let local_x = u32::try_from(x - monitor.rect.x).unwrap_or(0);
    let local_y = u32::try_from(y - monitor.rect.y).unwrap_or(0);
    Crop {
        x: local_x.min(monitor.rect.width),
        y: local_y.min(monitor.rect.height),
        width: width.min(monitor.rect.width.saturating_sub(local_x)),
        height: height.min(monitor.rect.height.saturating_sub(local_y)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp_ffi::monitors::PixelRect;

    fn monitor(name: &str, x: i32, w: u32, h: u32) -> Monitor {
        Monitor {
            device_name: name.into(),
            rect: PixelRect {
                x,
                y: 0,
                width: w,
                height: h,
            },
            primary: x == 0,
            handle: 1,
            model: String::new(),
            name: name.into(),
        }
    }

    #[test]
    fn region_goes_to_the_screen_holding_most_of_it() {
        let screens = [
            monitor("ultrawide", 0, 3440, 1440),
            monitor("tele", 3440, 3840, 2160),
        ];
        // Zone à cheval, majoritairement sur la télé.
        let m = monitor_for_region(&screens, 3300, 100, 1000, 500).unwrap();
        assert_eq!(m.device_name, "tele");
        let crop = crop_in(m, 3300, 100, 1000, 500);
        // Rognée au bord gauche de la télé.
        assert_eq!(
            (crop.x, crop.y, crop.width, crop.height),
            (0, 100, 1000, 500)
        );
    }

    #[test]
    fn region_is_clamped_to_screen_edges() {
        let m = monitor("ultrawide", 0, 3440, 1440);
        let crop = crop_in(&m, 3000, 1000, 1000, 1000);
        assert_eq!((crop.width, crop.height), (440, 440));
    }

    #[test]
    fn region_outside_every_screen_is_rejected() {
        let screens = [monitor("ultrawide", 0, 3440, 1440)];
        assert!(monitor_for_region(&screens, 10_000, 0, 100, 100).is_none());
    }
}
