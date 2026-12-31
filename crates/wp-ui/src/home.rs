//! Onglet Accueil : schéma des écrans (à leur position réelle) avec le fond de chacun,
//! et réglages par écran (fond propre, utilisation, panorama).

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Vec2};
use wp_core::fit::Span;
use wp_core::i18n::Texts;
use wp_core::media::MediaKind;
use wp_core::performance::PauseReason;
use wp_core::stats::{self, Stats};
use wp_ffi::monitors::Monitor;
use wp_system::rustyfiles;

use super::{ACCENT, Tab, UiApp, same_path};

/// Bureau dessiné par un autre programme, devant le fond animé.
#[derive(Debug, Default)]
pub(super) struct Cover {
    found: Option<Hidden>,
    seen_at: Option<std::time::Instant>,
    /// Résultat du bouton : vrai si RustyFiles a été réglé.
    fixed: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Hidden {
    /// RustyFiles, avec ses réglages à portée de main ou non.
    RustyFiles(Option<std::path::PathBuf>),
    Other(String),
}

impl Hidden {
    fn look() -> Option<Self> {
        let program = wp_ffi::desktop::desktop_cover()?.program;
        if program != rustyfiles::PROGRAM {
            return Some(Self::Other(program));
        }
        let settings = rustyfiles::settings_path();
        let shows = settings
            .as_deref()
            .and_then(rustyfiles::shows_live_wallpapers);
        // Déjà réglé : son bureau se rend transparent tout seul.
        (shows != Some(true)).then_some(Self::RustyFiles(settings.filter(|_| shows.is_some())))
    }
}

impl Cover {
    fn refresh(&mut self) {
        let every = std::time::Duration::from_secs(2);
        if self.seen_at.is_none_or(|t| t.elapsed() >= every) {
            self.seen_at = Some(std::time::Instant::now());
            self.found = Hidden::look();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, t: &Texts) {
        let warn = Color32::from_rgb(230, 170, 60);
        let wrapped = |ui: &mut egui::Ui, text: RichText| {
            ui.add(egui::Label::new(text).wrap());
        };
        if self.fixed == Some(true) {
            wrapped(
                ui,
                RichText::new(t.cover_fixed).color(Color32::from_rgb(90, 190, 120)),
            );
            return;
        }
        let Some(found) = self.found.clone() else {
            return;
        };
        egui::Frame::group(ui.style()).show(ui, |ui| match found {
            Hidden::RustyFiles(settings) => {
                wrapped(ui, RichText::new(t.cover_hides).color(warn).strong());
                match settings.filter(|_| self.fixed.is_none()) {
                    Some(path) => {
                        if ui.button(t.cover_fix).clicked() {
                            let done = rustyfiles::show_live_wallpapers(&path);
                            match &done {
                                Ok(()) => tracing::info!("RustyFiles laisse voir le fond animé"),
                                Err(err) => tracing::warn!(%err, "RustyFiles non réglé"),
                            }
                            self.fixed = Some(done.is_ok());
                        }
                        wrapped(ui, RichText::new(t.cover_rustyfiles).weak());
                    }
                    None => wrapped(ui, RichText::new(t.cover_failed)),
                }
            }
            Hidden::Other(program) => {
                wrapped(
                    ui,
                    RichText::new(format!("{} {program}", t.cover_maybe)).color(warn),
                );
            }
        });
    }
}

/// Action demandée depuis l'Accueil.
enum HomeAction {
    UseCommon(String),
    SetUsed(String, bool),
    Choose(String),
    Span(bool),
    Desync(bool),
}

impl UiApp {
    pub(super) fn home_tab(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        let monitors = self.monitors().to_vec();
        let mut action = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.add_space(8.0);
                    ui.heading(t.home_title);
                    if !self.config.active {
                        ui.colored_label(Color32::from_rgb(230, 170, 60), t.home_inactive);
                    }
                    if self.config.active {
                        self.cover.refresh();
                        self.cover.ui(ui, t);
                    }
                    ui.add_space(8.0);
                    self.screens_diagram(ui, ctx, &monitors);
                    ui.add_space(10.0);

                    let mut span = self.config.span;
                    if ui.checkbox(&mut span, t.span_label).changed() {
                        action = Some(HomeAction::Span(span));
                    }
                    let mut desync = self.config.desync;
                    if ui
                        .add_enabled(
                            !self.config.span,
                            egui::Checkbox::new(&mut desync, t.desync_label),
                        )
                        .changed()
                    {
                        action = Some(HomeAction::Desync(desync));
                    }
                    ui.weak(t.home_help);
                    ui.add_space(10.0);

                    let stats = self.fresh_stats();
                    for m in &monitors {
                        if let Some(a) = self.screen_card(ui, m, stats.as_ref()) {
                            action = Some(a);
                        }
                        ui.add_space(6.0);
                    }
                    ui.add_space(6.0);
                    self.stats_panel(ui, stats.as_ref());
                });
        });
        match action {
            Some(HomeAction::UseCommon(key)) => {
                self.update_config(|c| c.clear_screen_wallpaper(&key));
            }
            Some(HomeAction::SetUsed(key, used)) => {
                let connected: Vec<String> = monitors.iter().map(Monitor::key).collect();
                let mut next = if self.config.screens.is_empty() {
                    connected.clone()
                } else {
                    self.config.screens.clone()
                };
                next.retain(|k| k != &key);
                if used {
                    next.push(key);
                }
                // Jamais aucun écran : c'est le rôle de « Fond animé actif ».
                if !next.is_empty() {
                    let screens = super::normalize_screens(next, &connected);
                    self.update_config(|c| c.screens = screens);
                }
            }
            Some(HomeAction::Choose(key)) => {
                self.library_target = Some(key);
                self.tab = Tab::Library;
            }
            Some(HomeAction::Span(span)) => self.update_config(|c| c.span = span),
            Some(HomeAction::Desync(desync)) => self.update_config(|c| c.desync = desync),
            None => {}
        }
    }

    /// L'écran affiche-t-il un fond de l'appli ?
    fn screen_used(&self, key: &str) -> bool {
        self.config.active
            && (self.config.screens.is_empty() || self.config.screens.iter().any(|k| k == key))
    }

    /// Schéma : chaque écran à l'échelle, rempli de la vignette de son fond.
    fn screens_diagram(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, monitors: &[Monitor]) {
        if monitors.is_empty() {
            return;
        }
        let left = monitors.iter().map(|m| m.rect.x).min().unwrap_or(0);
        let top = monitors.iter().map(|m| m.rect.y).min().unwrap_or(0);
        let right = monitors
            .iter()
            .map(|m| m.rect.x + i32::try_from(m.rect.width).unwrap_or(0))
            .max()
            .unwrap_or(1);
        let bottom = monitors
            .iter()
            .map(|m| m.rect.y + i32::try_from(m.rect.height).unwrap_or(0))
            .max()
            .unwrap_or(1);
        #[allow(clippy::cast_precision_loss)] // coordonnées d'écran
        let (total_w, total_h) = ((right - left).max(1) as f32, (bottom - top).max(1) as f32);
        let avail = ui.available_width().min(1000.0);
        let scale = (avail / total_w).min(320.0 / total_h);
        let (area, _) =
            ui.allocate_exact_size(Vec2::new(total_w * scale, total_h * scale), Sense::hover());

        // Panorama : rectangle englobant les écrans du fond commun.
        let common: Vec<&Monitor> = monitors
            .iter()
            .filter(|m| {
                self.screen_used(&m.key())
                    && !self.config.displays.iter().any(|d| d.screen == m.key())
            })
            .collect();
        let canvas = (self.config.span && common.len() > 1).then(|| {
            let l = common.iter().map(|m| m.rect.x).min().unwrap_or(0);
            let tp = common.iter().map(|m| m.rect.y).min().unwrap_or(0);
            let r = common
                .iter()
                .map(|m| m.rect.x + i32::try_from(m.rect.width).unwrap_or(0))
                .max()
                .unwrap_or(0);
            let b = common
                .iter()
                .map(|m| m.rect.y + i32::try_from(m.rect.height).unwrap_or(0))
                .max()
                .unwrap_or(0);
            (
                l,
                tp,
                u32::try_from(r - l).unwrap_or(1),
                u32::try_from(b - tp).unwrap_or(1),
            )
        });

        for m in monitors {
            let key = m.key();
            #[allow(clippy::cast_precision_loss)]
            let rect = Rect::from_min_size(
                area.min
                    + Vec2::new(
                        (m.rect.x - left) as f32 * scale,
                        (m.rect.y - top) as f32 * scale,
                    ),
                Vec2::new(m.rect.width as f32 * scale, m.rect.height as f32 * scale),
            )
            .shrink(3.0);
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 6.0, Color32::from_gray(24));
            let used = self.screen_used(&key);
            let (video, settings, own) = self.config.wallpaper_for(&key);
            let video = video.map(std::path::Path::to_path_buf);
            let settings = settings.clone();
            let entry = video
                .as_ref()
                .and_then(|v| self.entries.iter().find(|e| same_path(&e.path, v)).cloned());
            if used
                && let Some(entry) = &entry
                && let Some(texture) = self.texture(ctx, entry.id)
            {
                // Même cadrage que sur le bureau (remplir / adapter / zoom, panorama).
                let size = entry.size().unwrap_or((16, 9));
                let screen = (m.rect.width, m.rect.height);
                if entry.kind() == MediaKind::Scene {
                    draw_scene(&painter, &texture, rect);
                } else {
                    let uv = match canvas.filter(|_| !own) {
                        Some((cx, cy, cw, ch)) => Span {
                            canvas: (cw, ch),
                            offset: (
                                u32::try_from(m.rect.x - cx).unwrap_or(0),
                                u32::try_from(m.rect.y - cy).unwrap_or(0),
                            ),
                        }
                        .apply(settings.uv_transform(size, (cw, ch)), screen),
                        None => settings.uv_transform(size, screen),
                    };
                    let uv_rect = Rect::from_min_max(
                        Pos2::new(uv.offset[0], uv.offset[1]),
                        Pos2::new(uv.offset[0] + uv.scale[0], uv.offset[1] + uv.scale[1]),
                    );
                    painter.image(texture.id(), rect, uv_rect, Color32::WHITE);
                }
            } else if used {
                // Dégradé de démonstration (aucune vidéo).
                painter.rect_filled(rect, 6.0, Color32::from_rgb(40, 55, 90));
            }
            let border = if !used {
                Color32::from_gray(70)
            } else if own {
                Color32::from_rgb(255, 190, 90)
            } else {
                ACCENT
            };
            painter.rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(2.0_f32, border),
                egui::StrokeKind::Inside,
            );
            // Étiquette.
            let t = self.texts();
            let title = format!(
                "{}{}\n{}×{}",
                m.name,
                if m.primary { " ★" } else { "" },
                m.rect.width,
                m.rect.height
            );
            let label_pos = rect.left_top() + Vec2::new(8.0, 6.0);
            let galley =
                painter.layout_no_wrap(title, egui::FontId::proportional(14.0), Color32::WHITE);
            painter.rect_filled(
                Rect::from_min_size(
                    label_pos - Vec2::splat(3.0),
                    galley.size() + Vec2::splat(6.0),
                ),
                4.0,
                Color32::from_black_alpha(170),
            );
            painter.galley(label_pos, galley, Color32::WHITE);
            if !used {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    t.home_unused,
                    egui::FontId::proportional(13.0),
                    Color32::from_gray(150),
                );
            }
        }
    }

    /// Fiche d'un écran : son fond et les actions possibles.
    /// Statistiques de l'appli, si elles sont récentes (moins de 10 s).
    fn fresh_stats(&self) -> Option<Stats> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
        Stats::load(&wp_core::paths::stats_path()).filter(|s| s.age(now) < 10)
    }

    fn stats_panel(&self, ui: &mut egui::Ui, stats: Option<&Stats>) {
        let t = self.texts();
        ui.heading(t.stats_title);
        // Repeindre régulièrement : l'appli réécrit le fichier toutes les 2 s.
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(2));
        let Some(s) = stats else {
            ui.weak(t.stats_unavailable);
            return;
        };
        if s.deep_sleep {
            ui.colored_label(Color32::from_rgb(150, 180, 255), t.deep_sleep_active);
        }
        egui::Grid::new("stats")
            .num_columns(2)
            .spacing([24.0, 4.0])
            .show(ui, |ui| {
                ui.label(t.stats_cpu);
                ui.label(format!("{:.1} %", s.cpu_percent));
                ui.end_row();
                ui.label(t.stats_memory);
                ui.label(format!("{:.0} Mo", s.memory_mb));
                ui.end_row();
                ui.label("GPU");
                ui.label(format!(
                    "{:.1} % · {:.0} Mo",
                    s.gpu_percent, s.gpu_memory_mb
                ));
                ui.end_row();
                ui.label(t.stats_decoders);
                ui.label(s.decoders.to_string());
                ui.end_row();
                ui.label(t.fps_cap_label);
                ui.label(format!("{} i/s", s.fps_cap));
                ui.end_row();
                ui.label(t.stats_uptime);
                ui.label(stats::format_uptime(s.uptime_s));
                ui.end_row();
            });
    }

    fn screen_card(
        &self,
        ui: &mut egui::Ui,
        m: &Monitor,
        stats: Option<&Stats>,
    ) -> Option<HomeAction> {
        let t = self.texts();
        let key = m.key();
        let used = self.screen_used(&key);
        let (video, _, own) = self.config.wallpaper_for(&key);
        let wallpaper = video.map_or_else(
            || t.gradient.to_owned(),
            |p| {
                self.entries
                    .iter()
                    .find(|e| same_path(&e.path, p))
                    .map_or_else(
                        || {
                            p.file_stem()
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_default()
                        },
                        |e| e.title.clone(),
                    )
            },
        );
        let mut action = None;
        egui::Frame::group(ui.style())
            .corner_radius(8.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width().min(1000.0));
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "🖵 {} — {}×{}{}",
                            m.name,
                            m.rect.width,
                            m.rect.height,
                            if m.primary {
                                format!(" ({})", t.primary_screen)
                            } else {
                                String::new()
                            }
                        ))
                        .strong(),
                    );
                    ui.separator();
                    if used {
                        let kind = if own { t.home_own } else { t.home_common };
                        ui.label(format!("{kind} : {wallpaper}"));
                    } else {
                        ui.weak(t.home_unused);
                    }
                    if let Some(s) = stats.and_then(|s| s.screens.iter().find(|x| x.key == key)) {
                        ui.separator();
                        match s.paused {
                            Some(reason) => {
                                ui.colored_label(
                                    Color32::from_rgb(230, 170, 60),
                                    format!("⏸ {}", reason_text(t, reason)),
                                );
                            }
                            None => {
                                ui.label(
                                    RichText::new(format!("▶ {:.0} i/s", s.fps)).color(ACCENT),
                                );
                            }
                        }
                        if s.paused_s > 0 {
                            ui.weak(format!(
                                "({} {})",
                                stats::format_uptime(s.paused_s),
                                t.stats_paused_for
                            ));
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(t.home_choose).clicked() {
                        action = Some(HomeAction::Choose(key.clone()));
                    }
                    if own && ui.button(t.home_use_common).clicked() {
                        action = Some(HomeAction::UseCommon(key.clone()));
                    }
                    if self.config.active {
                        let (label, next) = if used {
                            (t.home_hide, false)
                        } else {
                            (t.home_show, true)
                        };
                        if ui.button(label).clicked() {
                            action = Some(HomeAction::SetUsed(key.clone(), next));
                        }
                    }
                });
            });
        action
    }
}

fn reason_text(t: &wp_core::i18n::Texts, reason: PauseReason) -> &'static str {
    match reason {
        PauseReason::Fullscreen => t.reason_fullscreen,
        PauseReason::FullscreenElsewhere => t.reason_fullscreen_elsewhere,
        PauseReason::Maximized => t.reason_maximized,
        PauseReason::Hidden => t.reason_hidden,
        PauseReason::Locked => t.reason_locked,
        PauseReason::Battery => t.reason_battery,
        PauseReason::Manual => t.reason_manual,
    }
}

/// Une scène a déjà sa forme : sa vignette est montrée en entier, sur une copie sombre
/// d'elle-même si l'écran est d'une autre forme.
fn draw_scene(painter: &egui::Painter, texture: &egui::TextureHandle, screen: Rect) {
    let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    let size = texture.size_vec2().max(Vec2::splat(1.0));
    let fitted = size * (screen.width() / size.x).min(screen.height() / size.y);
    let seen = fitted / screen.size();
    // Couvrir l'écran = la même chose, dans l'autre sens.
    let cover = Rect::from_center_size(
        Pos2::new(0.5, 0.5),
        Vec2::new(seen.y, seen.x).min(Vec2::splat(1.0)),
    );
    painter.image(texture.id(), screen, cover, Color32::from_gray(70));
    painter.image(
        texture.id(),
        Rect::from_center_size(screen.center(), fitted),
        whole,
        Color32::WHITE,
    );
}
