//! Onglet Capture : choix de la source et des réglages, démarrage/arrêt, derniers fichiers.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Color32, RichText};
use wp_core::config::{CaptureSource, VideoCodec};
use wp_core::paths;
use wp_ffi::capture::{WindowInfo, list_windows};
use wp_ffi::ipc::{self, Command};
use wp_ffi::monitors::{self, Monitor};

use super::UiApp;

pub const RECORD_RED: Color32 = Color32::from_rgb(235, 70, 70);
/// Fréquence d'interrogation de l'appli (état d'enregistrement) et du dossier des captures.
const POLL: Duration = Duration::from_secs(1);

/// Un enregistrement présent sur le disque.
#[derive(Debug, Clone)]
pub struct CaptureFile {
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: SystemTime,
}

/// État propre à l'onglet.
#[derive(Debug, Default)]
pub struct CaptureState {
    pub recording: bool,
    /// Replay buffer actif dans l'appli principale.
    pub replay: bool,
    since: Option<Instant>,
    last_poll: Option<Instant>,
    monitors: Vec<Monitor>,
    windows: Vec<WindowInfo>,
    files: Vec<CaptureFile>,
    audio_outputs: Vec<wp_ffi::audio::AudioDevice>,
    /// État HDR des écrans (relu avec la liste des sources).
    hdr: std::collections::HashMap<isize, Option<wp_ffi::hdr::HdrDisplay>>,
    audio_inputs: Vec<wp_ffi::audio::AudioDevice>,
}

impl UiApp {
    /// Interroge l'appli (enregistrement en cours ?) et le dossier des captures ; importe
    /// dans la bibliothèque les enregistrements terminés.
    pub(super) fn poll_capture(&mut self) {
        if self.capture.last_poll.is_some_and(|t| t.elapsed() < POLL) {
            return;
        }
        self.capture.last_poll = Some(Instant::now());
        let status = ipc::send(Command::Status).unwrap_or_default();
        self.set_recording(status.recording);
        self.capture.replay = status.replay;

        self.capture.files = list_captures();
        // L'enregistrement en cours d'écriture n'est importé qu'une fois terminé (les clips
        // de replay, eux, sont complets dès leur apparition).
        let in_progress = |i: usize, f: &CaptureFile| {
            status.recording
                && i == 0
                && f.path
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("Capture_"))
        };
        let finished: Vec<PathBuf> = self
            .capture
            .files
            .iter()
            .enumerate()
            .filter(|(i, f)| !in_progress(*i, f))
            .map(|(_, f)| f.path.clone())
            .filter(|p| self.library.find(p).ok().flatten().is_none())
            // Une capture retirée par l'utilisateur ne revient pas toute seule.
            .filter(|p| !self.library.was_removed(p).unwrap_or(false))
            .collect();
        if !finished.is_empty() {
            self.import(&finished);
        }
    }

    fn set_recording(&mut self, recording: bool) {
        if recording && !self.capture.recording {
            self.capture.since = Some(Instant::now());
        }
        if !recording {
            self.capture.since = None;
        }
        self.capture.recording = recording;
    }

    fn refresh_sources(&mut self) {
        // Périphériques audio : COM en mode MTA, sur un thread à part (celui de la fenêtre
        // est déjà en STA).
        let devices = std::thread::spawn(|| {
            let _com = wp_ffi::com::ComGuard::init_mta().ok();
            (
                wp_ffi::audio::list_devices(wp_ffi::audio::AudioFlow::Output).unwrap_or_default(),
                wp_ffi::audio::list_devices(wp_ffi::audio::AudioFlow::Input).unwrap_or_default(),
            )
        })
        .join()
        .unwrap_or_default();
        (self.capture.audio_outputs, self.capture.audio_inputs) = devices;
        self.capture.monitors = monitors::enumerate().unwrap_or_default();
        self.capture.hdr = self
            .capture
            .monitors
            .iter()
            .map(|m| (m.handle, wp_ffi::hdr::monitor_hdr(m.handle)))
            .collect();
        self.capture.windows = list_windows();
        self.capture.windows.sort_by_key(|w| w.title.to_lowercase());
    }

    pub(super) fn capture_tab(&mut self, ctx: &egui::Context) {
        if self.capture.monitors.is_empty() {
            self.refresh_sources();
        }
        let t = self.texts();
        let mut settings = self.config.capture.clone();
        let mut replay = self.config.replay.clone();
        let recording = self.capture.recording;

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.set_max_width(720.0);
            ui.add_space(8.0);

            // --- Démarrer / arrêter ---
            ui.horizontal(|ui| {
                let (label, color) = if recording {
                    (format!("■ {}", t.stop_recording), RECORD_RED)
                } else {
                    (
                        format!("● {}", t.start_recording),
                        Color32::from_rgb(60, 140, 90),
                    )
                };
                let button =
                    egui::Button::new(RichText::new(label).size(18.0).color(Color32::WHITE))
                        .fill(color)
                        .min_size(egui::vec2(260.0, 40.0));
                if ui.add(button).clicked() {
                    let command = if recording {
                        Command::StopRecording
                    } else {
                        Command::StartRecording
                    };
                    if !ipc::is_main_running() {
                        self.notice = Some((t.service_missing.to_owned(), Instant::now()));
                    } else if ipc::send(command).is_some() {
                        // L'appli traite la commande juste après avoir répondu : on affiche
                        // tout de suite le nouvel état, le sondage suivant le confirmera.
                        self.set_recording(command == Command::StartRecording);
                    }
                }
                if let Some(since) = self.capture.since {
                    let secs = since.elapsed().as_secs();
                    ui.label(
                        RichText::new(format!(
                            "{} · {}:{:02}",
                            t.recording_in_progress,
                            secs / 60,
                            secs % 60
                        ))
                        .color(RECORD_RED)
                        .size(16.0),
                    );
                    ctx.request_repaint_after(Duration::from_millis(500));
                }
            });
            ui.add_space(12.0);

            // --- Réglages (figés pendant l'enregistrement) ---
            ui.add_enabled_ui(!recording, |ui| {
                egui::Grid::new("reglages-capture")
                    .num_columns(2)
                    .spacing([16.0, 10.0])
                    .show(ui, |ui| {
                        ui.label(t.capture_source);
                        ui.horizontal(|ui| {
                            let current = source_label(t, &settings.source, &self.capture.monitors);
                            egui::ComboBox::from_id_salt("source")
                                .width(420.0)
                                .selected_text(current)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut settings.source,
                                        CaptureSource::Primary,
                                        t.source_primary,
                                    );
                                    for m in &self.capture.monitors {
                                        let source = CaptureSource::Monitor {
                                            device: m.device_name.clone(),
                                        };
                                        ui.selectable_value(
                                            &mut settings.source,
                                            source,
                                            monitor_label(m),
                                        );
                                    }
                                    ui.separator();
                                    for w in &self.capture.windows {
                                        let source = CaptureSource::Window {
                                            handle: i64::try_from(w.handle).unwrap_or_default(),
                                            title: w.title.clone(),
                                        };
                                        let label = format!(
                                            "{} : {} ({}×{})",
                                            t.source_window, w.title, w.size.0, w.size.1
                                        );
                                        ui.selectable_value(&mut settings.source, source, label);
                                    }
                                });
                            if ui.button("⟳").on_hover_text(t.refresh).clicked() {
                                self.refresh_sources();
                            }
                            if ui.button(t.choose_region).clicked()
                                && let Some(r) = wp_ffi::region::select_region(t.region_hint)
                            {
                                settings.source = CaptureSource::Region {
                                    x: r.x,
                                    y: r.y,
                                    width: r.width,
                                    height: r.height,
                                };
                            }
                        });
                        ui.end_row();

                        ui.label(t.capture_fps);
                        ui.horizontal(|ui| {
                            for fps in [30, 60, 120] {
                                ui.selectable_value(&mut settings.fps, fps, fps.to_string());
                            }
                        });
                        ui.end_row();

                        ui.label(t.capture_bitrate);
                        ui.add(egui::Slider::new(&mut settings.bitrate_mbps, 5..=150));
                        ui.end_row();

                        ui.label(t.capture_codec);
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut settings.codec, VideoCodec::H264, "H.264");
                            ui.selectable_value(&mut settings.codec, VideoCodec::Hevc, "HEVC");
                            ui.weak(t.codec_help);
                        });
                        ui.end_row();

                        ui.label("");
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut settings.system_audio, t.capture_audio);
                            ui.add_enabled_ui(settings.system_audio, |ui| {
                                device_combo(
                                    ui,
                                    "sortie",
                                    t,
                                    &self.capture.audio_outputs,
                                    &mut settings.system_device,
                                );
                            });
                        });
                        ui.end_row();

                        ui.label("");
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut settings.hdr, t.capture_hdr);
                            // État HDR de l'écran de la source (écran entier seulement).
                            let monitor = match &settings.source {
                                CaptureSource::Primary => {
                                    self.capture.monitors.iter().find(|m| m.primary)
                                }
                                CaptureSource::Monitor { device } => self
                                    .capture
                                    .monitors
                                    .iter()
                                    .find(|m| &m.device_name == device),
                                _ => None,
                            };
                            if let Some(m) = monitor {
                                match self.capture.hdr.get(&m.handle).copied().flatten() {
                                    Some(hdr) => {
                                        ui.colored_label(
                                            Color32::from_rgb(255, 200, 90),
                                            format!(
                                                "☀ {} ({:.0} nits)",
                                                t.capture_hdr_on, hdr.max_nits
                                            ),
                                        );
                                    }
                                    None => {
                                        ui.weak(t.capture_hdr_off);
                                    }
                                }
                            }
                        });
                        ui.end_row();

                        ui.label("");
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut settings.microphone, t.capture_microphone);
                            ui.add_enabled_ui(settings.microphone, |ui| {
                                device_combo(
                                    ui,
                                    "micro",
                                    t,
                                    &self.capture.audio_inputs,
                                    &mut settings.microphone_device,
                                );
                                ui.add(
                                    egui::Slider::new(&mut settings.microphone_volume, 0..=200)
                                        .text(t.capture_mic_volume)
                                        .suffix(" %"),
                                );
                            });
                        });
                        ui.end_row();
                    });
            });
            ui.add_space(16.0);

            // --- Replay buffer (clip instantané) ---
            ui.heading(t.replay_section);
            ui.add(egui::Label::new(egui::RichText::new(t.replay_explain).weak()).wrap());
            ui.horizontal(|ui| {
                ui.checkbox(&mut replay.enabled, t.replay_enable);
                if self.capture.replay {
                    ui.colored_label(
                        Color32::from_rgb(90, 190, 120),
                        format!("● {}", t.replay_active),
                    );
                }
            });
            ui.add_enabled_ui(replay.enabled, |ui| {
                ui.horizontal(|ui| {
                    ui.label(t.replay_duration);
                    for seconds in [30, 60, 120, 300] {
                        let label = if seconds < 60 {
                            format!("{seconds} s")
                        } else {
                            format!("{} min", seconds / 60)
                        };
                        ui.selectable_value(&mut replay.seconds, seconds, label);
                    }
                    ui.separator();
                    ui.weak(format!(
                        "{} ≈ {}",
                        t.replay_memory,
                        format_size(replay.estimated_bytes(settings.bitrate_mbps))
                    ));
                });
                let hotkey = &self.config.hotkeys.save_replay;
                let label = if hotkey.is_empty() {
                    t.save_replay.to_owned()
                } else {
                    format!("{} ({hotkey})", t.save_replay)
                };
                if ui
                    .add_enabled(self.capture.replay, egui::Button::new(label))
                    .clicked()
                {
                    let _ = ipc::send(Command::SaveReplay);
                }
            });
            ui.add_space(16.0);

            // --- Derniers enregistrements ---
            ui.horizontal(|ui| {
                ui.heading(t.recent_captures);
                if ui.button(t.open_folder).clicked() {
                    let dir = paths::captures_dir();
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                }
            });
            if self.capture.files.is_empty() {
                ui.weak(t.captures_empty);
            }
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .show(ui, |ui| {
                    for (i, file) in self.capture.files.iter().take(20).enumerate() {
                        ui.horizontal(|ui| {
                            let name = file
                                .path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            if recording && i == 0 {
                                ui.colored_label(RECORD_RED, "●");
                            }
                            ui.label(name);
                            ui.weak(format_size(file.bytes));
                        });
                    }
                });
        });

        // Enregistrer les réglages modifiés (l'appli relance le replay si besoin).
        if settings != self.config.capture || replay != self.config.replay {
            self.update_config(|c| {
                c.capture = settings;
                c.replay = replay;
            });
        }
    }
}

fn monitor_label(m: &Monitor) -> String {
    let name = m.device_name.trim_start_matches(r"\\.\");
    let primary = if m.primary { " ★" } else { "" };
    format!("{name} — {}×{}{primary}", m.rect.width, m.rect.height)
}

fn source_label(t: &wp_core::i18n::Texts, source: &CaptureSource, monitors: &[Monitor]) -> String {
    match source {
        CaptureSource::Primary => t.source_primary.to_owned(),
        CaptureSource::Monitor { device } => monitors
            .iter()
            .find(|m| &m.device_name == device)
            .map_or_else(|| device.clone(), monitor_label),
        CaptureSource::Window { title, .. } => format!("{} : {title}", t.source_window),
        CaptureSource::Region {
            x,
            y,
            width,
            height,
        } => {
            format!("{} : {width}×{height} ({x}, {y})", t.source_region)
        }
    }
}

/// Enregistrements du dossier des captures, du plus récent au plus ancien.
fn list_captures() -> Vec<CaptureFile> {
    let Ok(entries) = std::fs::read_dir(paths::captures_dir()) else {
        return Vec::new();
    };
    let mut files: Vec<CaptureFile> = entries
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("mp4"))
        })
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some(CaptureFile {
                path: e.path(),
                bytes: meta.len(),
                modified: meta.modified().ok()?,
            })
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.modified));
    files
}

/// Taille lisible : « 812 Ko », « 20,7 Mo », « 1,2 Go ».
fn format_size(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)] // affichage
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} Go", b / 1e9).replace('.', ",")
    } else if b >= 1e6 {
        format!("{:.1} Mo", b / 1e6).replace('.', ",")
    } else {
        format!("{:.0} Ko", b / 1e3)
    }
}

/// Choix d'un périphérique audio (`None` = celui par défaut de Windows).
fn device_combo(
    ui: &mut egui::Ui,
    id: &str,
    t: &wp_core::i18n::Texts,
    devices: &[wp_ffi::audio::AudioDevice],
    chosen: &mut Option<String>,
) {
    let label = |d: &wp_ffi::audio::AudioDevice| d.name.clone();
    let current = chosen
        .as_ref()
        .and_then(|id| devices.iter().find(|d| &d.id == id))
        .map_or_else(|| t.audio_device_default.to_owned(), label);
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .width(260.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(chosen, None, t.audio_device_default);
            for d in devices {
                ui.selectable_value(chosen, Some(d.id.clone()), label(d));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(format_size(812_000), "812 Ko");
        assert_eq!(format_size(20_704_145), "20,7 Mo");
        assert_eq!(format_size(1_234_000_000), "1,2 Go");
    }
}
