//! Fenêtre « Infos » d'un média (clic droit dans la bibliothèque) : fichier, contenu
//! (pistes, codecs, débits) et données de la bibliothèque.

use std::time::SystemTime;

use eframe::egui::{self, RichText, Vec2};
use wp_codec::MediaInfo;
use wp_core::library::{VideoEntry, format_duration};
use wp_core::media::{self, Aspect, MediaKind};
use wp_ffi::time::LocalTime;

use super::create_words as w;
use super::{ACCENT, UiApp};

/// Ce que montre la fenêtre (lu une fois à l'ouverture).
#[derive(Debug, Clone)]
pub(super) struct InfoView {
    entry: VideoEntry,
    info: Result<Content, String>,
    bytes: Option<u64>,
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
}

/// Contenu du fichier : pistes d'une vidéo, ou composition d'une scène.
#[derive(Debug, Clone)]
enum Content {
    Media(MediaInfo),
    Scene(Box<SceneInfo>),
}

/// Composition d'une scène créée dans l'application.
#[derive(Debug, Clone)]
struct SceneInfo {
    scene: wp_scene::Scene,
    /// Taille de l'image, s'il y en a une.
    picture: Option<(u32, u32)>,
}

impl SceneInfo {
    fn load(path: &std::path::Path) -> Result<Self, String> {
        let bundle = wp_scene::Bundle::load(path).map_err(|e| e.to_string())?;
        let picture = bundle.picture.is_some().then(|| {
            let picture = bundle.decode_picture();
            (picture.width, picture.height)
        });
        Ok(Self {
            scene: bundle.scene,
            picture,
        })
    }

    /// Lignes « nom, valeur » de la fenêtre.
    fn rows(&self, lang: wp_core::i18n::Language) -> Vec<(&'static str, String)> {
        let background = match &self.scene.background {
            wp_scene::Background::Picture { .. } => w::BG_PICTURE.get(lang).to_owned(),
            wp_scene::Background::Colors { .. } => w::BG_COLORS.get(lang).to_owned(),
            wp_scene::Background::World { id, .. } => wp_scene::stage::world(id)
                .map_or_else(|| id.clone(), |e| e.name.get(lang).to_owned()),
        };
        let effects: Vec<String> = self
            .scene
            .layers
            .iter()
            .filter(|l| l.on)
            .map(|l| super::create_panels::layer_name(l, &self.scene, lang))
            .collect();
        let mut rows = vec![(w::BACKGROUND.get(lang), background)];
        if let Some((width, height)) = self.picture {
            rows.push((w::BG_PICTURE.get(lang), format!("{width}×{height}")));
            let frame = self.scene.canvas.as_ref().map_or_else(
                || w::FRAME_NONE.get(lang).to_owned(),
                |c| format!("{}×{}", c.width, c.height),
            );
            rows.push((w::FRAME.get(lang), frame));
        }
        rows.push((
            w::TAB_EFFECTS.get(lang),
            if effects.is_empty() {
                "—".to_owned()
            } else {
                effects.join(", ")
            },
        ));
        if let Some(credit) = &self.scene.credit {
            rows.push((w::CREDIT.get(lang), credit.line()));
        }
        rows
    }
}

impl InfoView {
    pub(super) fn load(entry: &VideoEntry) -> Self {
        let meta = std::fs::metadata(&entry.path).ok();
        Self {
            info: if entry.kind() == MediaKind::Scene {
                SceneInfo::load(&entry.path).map(|s| Content::Scene(Box::new(s)))
            } else {
                wp_codec::media_info(&entry.path)
                    .map(Content::Media)
                    .map_err(|e| e.to_string())
            },
            bytes: meta.as_ref().map(std::fs::Metadata::len),
            created: meta.as_ref().and_then(|m| m.created().ok()),
            modified: meta.as_ref().and_then(|m| m.modified().ok()),
            entry: entry.clone(),
        }
    }
}

/// Taille lisible (« 812 Ko », « 20,7 Mo », « 1,2 Go ») et octets exacts.
fn size_text(bytes: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let b = bytes as f64;
    let short = if b >= 1e9 {
        format!("{:.2} Go", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} Mo", b / 1e6)
    } else {
        format!("{:.0} Ko", b / 1e3)
    };
    let mut digits = bytes.to_string();
    let mut grouped = String::new();
    while digits.len() > 3 {
        let tail = digits.split_off(digits.len() - 3);
        grouped = format!(" {tail}{grouped}");
    }
    format!("{} ({digits}{grouped} octets)", short.replace('.', ","))
}

fn bitrate_text(bits: u64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let b = bits as f64;
    if bits == 0 {
        "—".to_owned()
    } else if b >= 1e6 {
        format!("{:.1} Mb/s", b / 1e6).replace('.', ",")
    } else {
        format!("{:.0} kb/s", b / 1e3)
    }
}

fn date_text(time: Option<SystemTime>) -> String {
    time.and_then(LocalTime::from_system_time)
        .map_or_else(|| "—".to_owned(), LocalTime::display)
}

impl UiApp {
    pub(super) fn info_window(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        let Some(view) = self.info_view.take() else {
            return;
        };
        let mut open = true;
        egui::Window::new(format!(
            "{} — {}",
            t.info_menu.trim_end_matches('…'),
            view.entry.title
        ))
        .collapsible(false)
        .default_width(560.0)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .open(&mut open)
        .show(ctx, |ui| {
            let e = &view.entry;
            let path = &e.path;
            let row = |ui: &mut egui::Ui, label: &str, value: String| {
                ui.label(RichText::new(label).weak());
                ui.add(egui::Label::new(value).wrap());
                ui.end_row();
            };

            ui.heading(t.info_file);
            egui::Grid::new("infos-fichier")
                .num_columns(2)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    row(
                        ui,
                        t.info_name,
                        path.file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                    );
                    row(
                        ui,
                        t.info_folder,
                        path.parent()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default(),
                    );
                    row(ui, t.info_path, path.display().to_string());
                    row(
                        ui,
                        t.info_size,
                        view.bytes
                            .map_or_else(|| t.info_missing.to_owned(), size_text),
                    );
                    let kind = match e.kind() {
                        MediaKind::Video => t.kind_video,
                        MediaKind::Gif => t.kind_gif,
                        MediaKind::Image => t.kind_image,
                        MediaKind::Scene => t.kind_scene,
                    };
                    let ext = path
                        .extension()
                        .map(|x| x.to_string_lossy().to_uppercase())
                        .unwrap_or_default();
                    row(ui, t.info_type, format!("{kind} (.{ext})"));
                    row(ui, t.info_created, date_text(view.created));
                    row(ui, t.info_modified, date_text(view.modified));
                });
            ui.add_space(8.0);

            ui.heading(t.info_content);
            match &view.info {
                Ok(Content::Scene(scene)) => {
                    egui::Grid::new("infos-contenu")
                        .num_columns(2)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            for (label, value) in scene.rows(self.config.language) {
                                row(ui, label, value);
                            }
                        });
                }
                Ok(Content::Media(info)) => {
                    egui::Grid::new("infos-contenu")
                        .num_columns(2)
                        .spacing([16.0, 4.0])
                        .show(ui, |ui| {
                            row(ui, t.info_container, info.container.clone());
                            if info.duration > 0.05 {
                                row(
                                    ui,
                                    t.info_duration,
                                    format!(
                                        "{} ({:.2} s)",
                                        format_duration(info.duration),
                                        info.duration
                                    ),
                                );
                            }
                            row(ui, t.info_bitrate, bitrate_text(info.bitrate));
                            row(ui, t.info_tracks, info.streams.to_string());
                            let video = info.video.as_ref().map_or_else(
                                || t.info_none.to_owned(),
                                |v| {
                                    let aspect = match Aspect::classify(v.width, v.height) {
                                        Aspect::Other => String::new(),
                                        a => format!(" · {}", a.label()),
                                    };
                                    let named = media::resolution_name(v.width, v.height)
                                        .map(|n| format!(" ({n})"))
                                        .unwrap_or_default();
                                    format!(
                                        "{} · {}×{}{named}{aspect} · {:.2} i/s · {} · {}",
                                        v.codec,
                                        v.width,
                                        v.height,
                                        v.fps,
                                        v.pixel_format,
                                        bitrate_text(v.bitrate)
                                    )
                                },
                            );
                            row(ui, t.info_video, video);
                            let audio = info.audio.as_ref().map_or_else(
                                || t.info_none.to_owned(),
                                |a| {
                                    let channels = match a.channels {
                                        1 => "mono".to_owned(),
                                        2 => "stéréo".to_owned(),
                                        n => format!("{n} canaux"),
                                    };
                                    format!(
                                        "{} · {} Hz · {channels} · {}",
                                        a.codec,
                                        a.sample_rate,
                                        bitrate_text(a.bitrate)
                                    )
                                },
                            );
                            row(ui, t.info_audio, audio);
                        });
                }
                Err(err) => {
                    ui.colored_label(egui::Color32::from_rgb(230, 120, 100), err);
                }
            }
            ui.add_space(8.0);

            ui.heading(t.info_library);
            egui::Grid::new("infos-biblio")
                .num_columns(2)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    let added = u64::try_from(e.added_at)
                        .ok()
                        .map(|s| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s));
                    row(ui, t.info_added, date_text(added));
                    row(
                        ui,
                        t.favorite,
                        if e.favorite {
                            "★".to_owned()
                        } else {
                            "—".to_owned()
                        },
                    );
                    row(
                        ui,
                        t.info_tags,
                        if e.tags.is_empty() {
                            "—".to_owned()
                        } else {
                            e.tags.join(", ")
                        },
                    );
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(t.info_copy_path).clicked() {
                    ui.ctx().copy_text(path.display().to_string());
                    self.notice =
                        Some((format!("✔ {}", t.info_copy_path), std::time::Instant::now()));
                }
                if ui
                    .add_enabled(path.exists(), egui::Button::new(t.show_in_folder))
                    .clicked()
                {
                    super::show_in_explorer(path);
                }
                ui.label(RichText::new(format!("#{}", e.id)).weak().color(ACCENT));
            });
        });
        if open {
            self.info_view = Some(view);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_bitrates() {
        assert_eq!(size_text(1_234_567), "1,2 Mo (1 234 567 octets)");
        assert_eq!(size_text(999), "1 Ko (999 octets)");
        assert_eq!(bitrate_text(40_000_000), "40,0 Mb/s");
        assert_eq!(bitrate_text(192_000), "192 kb/s");
        assert_eq!(bitrate_text(0), "—");
    }

    #[test]
    fn a_scene_describes_itself() {
        let dir = std::env::temp_dir().join(format!("36wp-infos-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Lac.36scene");
        let mut bundle = wp_scene::sample::scene(320, 180).unwrap();
        wp_scene::presets::animate(&mut bundle.scene, wp_scene::presets::Style::ALL[1]);
        bundle.save(&path).unwrap();
        let rows = SceneInfo::load(&path)
            .unwrap()
            .rows(wp_core::i18n::Language::Fr);
        let text = format!("{rows:?}");
        assert!(text.contains("320×180"), "{text}");
        assert!(text.contains("Eau vivante"), "{text}");
        assert!(SceneInfo::load(&dir.join("absente.36scene")).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
