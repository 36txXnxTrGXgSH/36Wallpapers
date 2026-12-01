//! Éditeur d'un fond d'écran : lecture (découpe, vitesse, fondu), cadrage, couleurs,
//! effets et presets.
//!
//! - L'aperçu dans la fenêtre est calculé sur le CPU ([`wp_core::effects::preview`]) à
//!   partir de l'image exacte du point de début, extraite en arrière-plan.
//! - Si la vidéo éditée est le fond d'écran actuel, chaque réglage est envoyé à l'appli
//!   principale (au plus ~8 fois par seconde), qui l'applique **en direct** sans recharger.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use wp_core::effects::{self, BlurKind, Preset, RgbaImage, VignetteKind, WallpaperSettings};
use wp_core::fit::FitMode;
use wp_core::library::{VideoEntry, format_duration};
use wp_core::media::MediaKind;
use wp_core::paths;

use super::UiApp;

/// Intervalle minimal entre deux envois en direct au fond d'écran.
const LIVE_INTERVAL: Duration = Duration::from_millis(120);
/// Largeur de calcul de l'aperçu (affiché ensuite à la taille disponible).
const PREVIEW_WIDTH: u32 = 640;
/// Découpe et vitesse d'un aperçu animé (début, fin, vitesse) : il est relancé si elles changent.
type PlayKey = (f64, Option<f64>, f32);
/// Largeur de l'aperçu animé (décodage et effets à chaque image).
const PLAY_WIDTH: u32 = 480;

/// Vidéo en cours d'édition.
pub struct EditorState {
    id: i64,
    path: PathBuf,
    title: String,
    /// Durée de la vidéo (s), 0 si inconnue.
    duration: f64,
    settings: WallpaperSettings,
    /// Réglages à l'ouverture (pour « Annuler »).
    original: WallpaperSettings,
    /// Dernière valeur envoyée au fond d'écran en direct.
    pushed: WallpaperSettings,
    last_push: Option<Instant>,
    /// Image source de l'aperçu, et l'instant (s) qu'elle représente.
    frame: Option<(f64, RgbaImage)>,
    requested: Option<f64>,
    texture: Option<egui::TextureHandle>,
    preview_dirty: bool,
    /// Proportions de l'écran principal (pour l'aperçu).
    screen: (u32, u32),
    presets: Vec<Preset>,
    selected_preset: usize,
    preset_name: String,
    /// Son du fond activé (sinon le réglage de volume est sans effet audible).
    sound_enabled: bool,
    /// Vidéo, GIF ou image (une image n'a ni lecture ni son).
    kind: MediaKind,
    /// Courbe affichée dans l'éditeur de courbes (0 générale, 1 R, 2 V, 3 B).
    curve_channel: usize,
    /// Aperçu animé en cours, et la découpe / vitesse pour lesquelles il a été lancé.
    playing: Option<(wp_codec::PreviewPlayer, PlayKey)>,
    play_seq: u64,
}

impl EditorState {
    /// Fixe la boucle (moments forts → « Boucler dessus »).
    pub(super) fn set_trim(&mut self, start: f64, end: f64) {
        self.settings.trim_start = start;
        self.settings.trim_end = Some(end);
        self.preview_dirty = true;
    }
}

impl std::fmt::Debug for EditorState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorState")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl UiApp {
    /// Ouvre l'éditeur sur une vidéo de la bibliothèque.
    pub(super) fn open_editor(&mut self, entry: &VideoEntry) {
        let live = self.is_current(&entry.path);
        // Fond actuel : on part de ce qui est affiché ; sinon des réglages enregistrés.
        let shown = self
            .config
            .displays
            .iter()
            .find(|d| super::same_path(&d.video, &entry.path))
            .map(|d| d.settings.clone());
        let settings = if live {
            shown.unwrap_or_else(|| self.config.wallpaper.clone())
        } else {
            self.library
                .settings(entry.id)
                .ok()
                .flatten()
                .unwrap_or_default()
        };
        let screen = wp_ffi::monitors::enumerate()
            .ok()
            .and_then(|m| m.into_iter().find(|m| m.primary))
            .map_or((1920, 1080), |m| (m.rect.width, m.rect.height));
        self.editor = Some(EditorState {
            id: entry.id,
            path: entry.path.clone(),
            title: entry.title.clone(),
            duration: entry.meta.as_ref().map_or(0.0, |m| m.duration),
            original: settings.clone(),
            pushed: settings.clone(),
            settings,
            last_push: None,
            frame: None,
            requested: None,
            texture: None,
            preview_dirty: true,
            screen,
            presets: all_presets(),
            selected_preset: 0,
            preset_name: String::new(),
            sound_enabled: self.config.audio.enabled,
            kind: entry.kind(),
            curve_channel: 0,
            playing: None,
            play_seq: 0,
        });
    }

    /// Ferme l'éditeur ; `keep` = garder les réglages modifiés sur le fond actuel.
    fn close_editor(&mut self, keep: bool) {
        if let Some(editor) = self.editor.take()
            && !keep
            && self.is_current(&editor.path)
            && editor.pushed != editor.original
        {
            let (path, original) = (editor.path, editor.original);
            self.update_config(|c| c.update_settings_of(&path, &original));
        }
    }

    pub(super) fn editor_ui(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        let Some(mut ed) = self.editor.take() else {
            return;
        };
        let live = self.is_current(&ed.path);
        let before = ed.settings.clone();
        let mut action = None;

        // --- Aperçu animé : relancé si la découpe ou la vitesse change ---
        let play_key = (
            ed.settings.trim_start,
            ed.settings.trim_end,
            ed.settings.speed,
        );
        if let Some((_, key)) = &ed.playing
            && *key != play_key
        {
            ed.playing = Some((
                wp_codec::PreviewPlayer::start(
                    &ed.path,
                    play_key.0,
                    play_key.1,
                    f64::from(play_key.2),
                    PLAY_WIDTH,
                ),
                play_key,
            ));
            ed.play_seq = 0;
        }
        if let Some((player, _)) = &ed.playing {
            if let Some((seq, thumb)) = player.take_newer(ed.play_seq) {
                ed.play_seq = seq;
                ed.frame = Some((
                    ed.settings.trim_start,
                    RgbaImage {
                        width: thumb.width,
                        height: thumb.height,
                        pixels: thumb.rgba,
                    },
                ));
                ed.preview_dirty = true;
            }
            ctx.request_repaint_after(Duration::from_millis(30));
        }

        // --- Image source de l'aperçu (début de boucle) ---
        if let Some((path, seconds, result)) = self.frame_preview.poll()
            && path == ed.path
            && ed.playing.is_none()
        {
            match result {
                Ok(thumb) => {
                    ed.frame = Some((
                        seconds,
                        RgbaImage {
                            width: thumb.width,
                            height: thumb.height,
                            pixels: thumb.rgba,
                        },
                    ));
                    ed.preview_dirty = true;
                }
                Err(err) => tracing::warn!(%err, "image d'aperçu indisponible"),
            }
        }
        if ed
            .requested
            .is_none_or(|r| (r - ed.settings.trim_start).abs() > 0.04)
        {
            self.frame_preview
                .request(ed.path.clone(), ed.settings.trim_start);
            ed.requested = Some(ed.settings.trim_start);
        }

        egui::TopBottomPanel::top("editeur-titre").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button(t.back).clicked() {
                    action = Some(EditorAction::Cancel);
                }
                ui.heading(&ed.title);
                if live {
                    ui.colored_label(Color32::from_rgb(90, 190, 120), format!("● {}", t.applied));
                }
            });
            ui.add_space(4.0);
        });

        egui::TopBottomPanel::bottom("editeur-actions").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button(t.reset).clicked() {
                    ed.settings = WallpaperSettings::default();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(RichText::new(t.save_and_apply).strong())
                        .clicked()
                    {
                        action = Some(EditorAction::SaveAndApply);
                    }
                    if ui.button(t.save_settings).clicked() {
                        action = Some(EditorAction::Save);
                    }
                    if ui.button(t.cancel).clicked() {
                        action = Some(EditorAction::Cancel);
                    }
                });
            });
            ui.add_space(6.0);
        });

        egui::SidePanel::right("editeur-reglages")
            .resizable(true)
            .default_width(390.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    settings_ui(ui, t, &mut ed);
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            if ed.preview_dirty
                && let Some((_, source)) = &ed.frame
            {
                // En lecture : aperçu plus petit, pour suivre la cadence.
                let width = if ed.playing.is_some() {
                    PLAY_WIDTH
                } else {
                    PREVIEW_WIDTH
                };
                let image = effects::preview(source, ed.screen, width, &ed.settings);
                let color = egui::ColorImage::from_rgba_unmultiplied(
                    [image.width as usize, image.height as usize],
                    &image.pixels,
                );
                match &mut ed.texture {
                    Some(texture) => texture.set(color, egui::TextureOptions::LINEAR),
                    None => {
                        ed.texture = Some(ctx.load_texture(
                            "apercu-editeur",
                            color,
                            egui::TextureOptions::LINEAR,
                        ))
                    }
                }
                ed.preview_dirty = false;
            }
            let available = ui.available_size() - egui::vec2(0.0, 48.0);
            #[allow(clippy::cast_precision_loss)] // dimensions d'écran
            let aspect = ed.screen.0 as f32 / ed.screen.1.max(1) as f32;
            let size = if available.x / aspect <= available.y {
                egui::vec2(available.x, available.x / aspect)
            } else {
                egui::vec2(available.y * aspect, available.y)
            };
            ui.vertical_centered(|ui| {
                match &ed.texture {
                    Some(texture) => {
                        ui.add(
                            egui::Image::new(texture)
                                .fit_to_exact_size(size)
                                .corner_radius(6.0),
                        );
                    }
                    None => {
                        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        ui.painter().rect_filled(rect, 6.0, Color32::from_gray(20));
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            t.loading,
                            egui::FontId::proportional(16.0),
                            Color32::GRAY,
                        );
                    }
                }
                ui.add_space(6.0);
                if ed.kind != MediaKind::Image {
                    let label = if ed.playing.is_some() {
                        t.preview_stop
                    } else {
                        t.preview_play
                    };
                    if ui.button(label).clicked() {
                        if ed.playing.is_some() {
                            ed.playing = None;
                            ed.requested = None; // revenir à l'image du début de boucle
                        } else {
                            ed.playing = Some((
                                wp_codec::PreviewPlayer::start(
                                    &ed.path,
                                    play_key.0,
                                    play_key.1,
                                    f64::from(play_key.2),
                                    PLAY_WIDTH,
                                ),
                                play_key,
                            ));
                            ed.play_seq = 0;
                        }
                    }
                }
                ui.weak(if live { t.live_hint } else { t.preview_hint });
            });
        });

        // Réglage modifié : nouvel aperçu, et envoi en direct si c'est le fond actuel.
        if ed.settings != before {
            ed.settings = ed.settings.clone().sanitized();
            ed.preview_dirty = true;
        }
        if live
            && ed.settings != ed.pushed
            && ed.last_push.is_none_or(|t| t.elapsed() >= LIVE_INTERVAL)
        {
            let settings = ed.settings.clone();
            ed.pushed = settings.clone();
            ed.last_push = Some(Instant::now());
            let path = ed.path.clone();
            self.update_config(|c| c.update_settings_of(&path, &settings));
        }
        if live && ed.settings != ed.pushed {
            // Un dernier envoi est en attente : revenir dans un instant.
            ctx.request_repaint_after(LIVE_INTERVAL);
        }

        match action {
            None => self.editor = Some(ed),
            Some(EditorAction::Cancel) => {
                self.editor = Some(ed);
                self.close_editor(false);
            }
            Some(save) => {
                if let Err(err) = self.library.set_settings(ed.id, &ed.settings) {
                    tracing::error!(%err, "réglages non enregistrés");
                }
                let (path, settings) = (ed.path.clone(), ed.settings.clone());
                if live {
                    // Affichée quelque part : mise à jour partout où elle l'est.
                    self.update_config(|c| {
                        c.update_settings_of(&path, &settings);
                        if save == EditorAction::SaveAndApply {
                            c.active = true;
                        }
                    });
                } else if save == EditorAction::SaveAndApply {
                    self.update_config(|c| {
                        c.set_common_wallpaper(path, settings);
                        c.active = true;
                    });
                }
                tracing::info!(video = ed.id, "réglages enregistrés");
                self.editor = Some(ed);
                self.close_editor(true);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditorAction {
    Cancel,
    Save,
    SaveAndApply,
}

/// Presets intégrés puis ceux de l'utilisateur.
fn all_presets() -> Vec<Preset> {
    let mut presets = effects::builtin_presets();
    presets.extend(effects::user_presets(&paths::presets_dir()));
    presets
}

fn blur_label(t: &wp_core::i18n::Texts, kind: BlurKind) -> &'static str {
    match kind {
        BlurKind::Uniform => t.blur_uniform,
        BlurKind::Radial => t.blur_radial,
        BlurKind::TiltShift => t.blur_tilt_shift,
        BlurKind::Zoom => t.blur_zoom,
        BlurKind::Motion => t.blur_motion,
    }
}

fn vignette_label(t: &wp_core::i18n::Texts, kind: VignetteKind) -> &'static str {
    match kind {
        VignetteKind::Round => t.vignette_round,
        VignetteKind::Oval => t.vignette_oval,
        VignetteKind::Rectangle => t.vignette_rect,
    }
}

/// Éditeur de courbes RVB : 5 points déplaçables verticalement par courbe.
fn curves_ui(
    ui: &mut egui::Ui,
    t: &wp_core::i18n::Texts,
    curves: &mut wp_core::effects::Curves,
    channel: &mut usize,
) {
    use eframe::egui::{Pos2, Rect, Sense, Stroke, Vec2};
    ui.horizontal(|ui| {
        ui.strong(t.curves_title);
        for (i, (label, color)) in [
            (t.curve_master, Color32::from_gray(220)),
            (t.red, Color32::from_rgb(235, 90, 90)),
            (t.green, Color32::from_rgb(90, 200, 110)),
            (t.blue, Color32::from_rgb(100, 150, 255)),
        ]
        .into_iter()
        .enumerate()
        {
            ui.selectable_value(channel, i, RichText::new(label).color(color));
        }
        if ui.small_button(t.curves_reset).clicked() {
            *curves = wp_core::effects::Curves::default();
        }
    });
    let colors = [
        Color32::from_gray(220),
        Color32::from_rgb(235, 90, 90),
        Color32::from_rgb(90, 200, 110),
        Color32::from_rgb(100, 150, 255),
    ];
    let size = 200.0;
    let (area, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 4.0, Color32::from_gray(22));
    for k in 1..4 {
        #[allow(clippy::cast_precision_loss)]
        let f = k as f32 / 4.0;
        let stroke = Stroke::new(1.0_f32, Color32::from_gray(45));
        painter.line_segment(
            [
                Pos2::new(area.left() + f * size, area.top()),
                Pos2::new(area.left() + f * size, area.bottom()),
            ],
            stroke,
        );
        painter.line_segment(
            [
                Pos2::new(area.left(), area.top() + f * size),
                Pos2::new(area.right(), area.top() + f * size),
            ],
            stroke,
        );
    }
    let to_screen = |x: f32, y: f32| Pos2::new(area.left() + x * size, area.bottom() - y * size);
    // Les quatre courbes (la sélectionnée par-dessus, plus épaisse).
    let all = [&curves.master, &curves.red, &curves.green, &curves.blue];
    for (i, points) in all.iter().enumerate() {
        if i == *channel {
            continue;
        }
        let table = wp_core::effects::curve_table(points);
        #[allow(clippy::cast_precision_loss)]
        let line: Vec<Pos2> = table
            .iter()
            .enumerate()
            .step_by(4)
            .map(|(k, v)| to_screen(k as f32 / 255.0, *v))
            .collect();
        painter.add(egui::Shape::line(
            line,
            Stroke::new(1.0_f32, colors[i].gamma_multiply(0.35)),
        ));
    }
    let points = match *channel {
        1 => &mut curves.red,
        2 => &mut curves.green,
        3 => &mut curves.blue,
        _ => &mut curves.master,
    };
    let table = wp_core::effects::curve_table(points);
    #[allow(clippy::cast_precision_loss)]
    let line: Vec<Pos2> = table
        .iter()
        .enumerate()
        .map(|(k, v)| to_screen(k as f32 / 255.0, *v))
        .collect();
    painter.add(egui::Shape::line(
        line,
        Stroke::new(2.0_f32, colors[*channel]),
    ));
    for (i, y) in points.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let x = i as f32 / 4.0;
        let center = to_screen(x, *y);
        let handle = Rect::from_center_size(center, Vec2::splat(14.0));
        let id = ui.id().with(("courbe", *channel, i));
        let response = ui.interact(handle, id, Sense::drag());
        if response.dragged()
            && let Some(pos) = response.interact_pointer_pos()
        {
            *y = ((area.bottom() - pos.y) / size).clamp(0.0, 1.0);
        }
        let radius = if response.hovered() || response.dragged() {
            6.0
        } else {
            4.5
        };
        painter.circle(
            center,
            radius,
            colors[*channel],
            Stroke::new(1.0_f32, Color32::BLACK),
        );
    }
    ui.weak(t.curves_hint);
}

/// Panneau des réglages.
fn settings_ui(ui: &mut egui::Ui, t: &wp_core::i18n::Texts, ed: &mut EditorState) {
    let s = &mut ed.settings;
    ui.spacing_mut().slider_width = 200.0;

    // Image fixe : ni lecture ni son.
    let still = ed.kind == MediaKind::Image;
    if !still {
        // --- Lecture ---
        ui.heading(t.section_playback);
        let max = if ed.duration > 0.0 {
            ed.duration
        } else {
            600.0
        };
        ui.add(
            egui::Slider::new(&mut s.trim_start, 0.0..=max)
                .text(t.trim_start)
                .custom_formatter(|v, _| format_duration(v)),
        );
        ui.horizontal(|ui| {
            let mut has_end = s.trim_end.is_some();
            if ui.checkbox(&mut has_end, t.trim_end).changed() {
                s.trim_end = has_end.then_some(max);
            }
            match &mut s.trim_end {
                Some(end) => {
                    ui.add(
                        egui::Slider::new(end, 0.0..=max)
                            .custom_formatter(|v, _| format_duration(v)),
                    );
                }
                None => {
                    ui.weak(format!("{} ({})", t.end_of_video, format_duration(max)));
                }
            }
        });
        ui.add(
            egui::Slider::new(&mut s.speed, 0.25..=3.0)
                .text(t.speed)
                .logarithmic(true)
                .custom_formatter(|v, _| format!("× {v:.2}")),
        );
        ui.add(egui::Slider::new(&mut s.loop_fade, 0.0..=3.0).text(t.loop_fade));
        ui.separator();

        // --- Son ---
        ui.heading(t.section_sound);
        ui.checkbox(&mut s.muted, t.video_muted);
        ui.add_enabled(
            !s.muted,
            egui::Slider::new(&mut s.volume, 0.0..=1.0)
                .text(t.video_volume)
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0)),
        );
        if (s.speed - 1.0).abs() >= 0.01 {
            ui.weak(t.sound_speed_hint);
        }
        if !ed.sound_enabled {
            ui.weak(t.sound_disabled_hint);
        }
        ui.separator();
    }

    // --- Cadrage ---
    ui.heading(t.section_framing);
    ui.horizontal(|ui| {
        ui.selectable_value(&mut s.fit, FitMode::Cover, t.fit_cover);
        ui.selectable_value(&mut s.fit, FitMode::Contain, t.fit_contain);
        ui.selectable_value(&mut s.fit, FitMode::Stretch, t.fit_stretch);
    });
    ui.add(
        egui::Slider::new(&mut s.zoom, 1.0..=3.0)
            .text(t.zoom)
            .custom_formatter(|v, _| format!("× {v:.2}")),
    );
    ui.add(egui::Slider::new(&mut s.pan[0], -1.0..=1.0).text(t.pan_x));
    ui.add(egui::Slider::new(&mut s.pan[1], -1.0..=1.0).text(t.pan_y));
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.strong(t.crop_title);
        if s.crop != [0.0; 4] && ui.small_button(t.curves_reset).clicked() {
            s.crop = [0.0; 4];
        }
    });
    for (i, label) in [t.crop_left, t.crop_top, t.crop_right, t.crop_bottom]
        .into_iter()
        .enumerate()
    {
        ui.add(
            egui::Slider::new(&mut s.crop[i], 0.0..=0.45)
                .text(label)
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0)),
        );
    }
    ui.separator();

    // --- Couleurs ---
    ui.heading(t.section_color);
    ui.add(egui::Slider::new(&mut s.brightness, -0.5..=0.5).text(t.brightness));
    ui.add(egui::Slider::new(&mut s.contrast, 0.5..=2.0).text(t.contrast));
    ui.add(egui::Slider::new(&mut s.saturation, 0.0..=2.0).text(t.saturation));
    ui.add(egui::Slider::new(&mut s.hue, -180.0..=180.0).text(t.hue));
    ui.add(egui::Slider::new(&mut s.gamma, 0.5..=2.0).text(t.gamma));
    for (i, label) in [t.red, t.green, t.blue].into_iter().enumerate() {
        ui.add(egui::Slider::new(&mut s.gains[i], 0.5..=1.5).text(label));
    }
    ui.add_space(6.0);
    curves_ui(ui, t, &mut s.curves, &mut ed.curve_channel);
    ui.separator();

    // --- Effets ---
    ui.heading(t.section_effects);
    ui.add(egui::Slider::new(&mut s.blur, 0.0..=40.0).text(t.blur));
    if s.blur > 0.0 {
        egui::ComboBox::from_label(t.blur_shape)
            .selected_text(blur_label(t, s.blur_kind))
            .show_ui(ui, |ui| {
                for kind in BlurKind::ALL {
                    ui.selectable_value(&mut s.blur_kind, kind, blur_label(t, kind));
                }
            });
        if s.blur_kind.uses_center() {
            ui.add(egui::Slider::new(&mut s.blur_center[0], 0.0..=1.0).text(t.blur_center_x));
            ui.add(egui::Slider::new(&mut s.blur_center[1], 0.0..=1.0).text(t.blur_center_y));
        }
        if s.blur_kind.uses_focus() {
            ui.add(egui::Slider::new(&mut s.blur_focus, 0.0..=1.0).text(t.blur_focus));
        }
        if s.blur_kind.uses_angle() {
            ui.add(egui::Slider::new(&mut s.blur_angle, -90.0..=90.0).text(t.blur_angle));
        }
    }
    ui.add_space(4.0);
    ui.add(egui::Slider::new(&mut s.vignette, 0.0..=1.0).text(t.vignette));
    if s.vignette > 0.0 {
        ui.horizontal(|ui| {
            ui.label(t.vignette_shape);
            for kind in VignetteKind::ALL {
                ui.selectable_value(&mut s.vignette_kind, kind, vignette_label(t, kind));
            }
        });
        ui.add(egui::Slider::new(&mut s.vignette_size, 0.0..=1.0).text(t.vignette_size));
        ui.add(egui::Slider::new(&mut s.vignette_softness, 0.05..=1.0).text(t.vignette_softness));
        ui.horizontal(|ui| {
            ui.color_edit_button_rgb(&mut s.vignette_color);
            ui.label(t.vignette_color);
        });
    }
    ui.separator();

    // --- Presets ---
    ui.heading(t.presets);
    let selected = ed.selected_preset.min(ed.presets.len().saturating_sub(1));
    ui.horizontal(|ui| {
        let label = ed
            .presets
            .get(selected)
            .map_or_else(String::new, preset_label);
        egui::ComboBox::from_id_salt("preset")
            .selected_text(label)
            .width(200.0)
            .show_ui(ui, |ui| {
                for (i, preset) in ed.presets.iter().enumerate() {
                    ui.selectable_value(&mut ed.selected_preset, i, preset_label(preset));
                }
            });
        if ui.button(t.apply_preset).clicked()
            && let Some(preset) = ed.presets.get(ed.selected_preset)
        {
            ed.settings.apply_look(&preset.look);
        }
    });
    if let Some(preset) = ed.presets.get(ed.selected_preset).filter(|p| !p.builtin)
        && ui.button(t.delete_preset).clicked()
    {
        if let Err(err) = effects::delete_preset(&paths::presets_dir(), &preset.name) {
            tracing::warn!(%err, "suppression du preset");
        }
        ed.presets = all_presets();
        ed.selected_preset = 0;
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut ed.preset_name)
                .hint_text(t.preset_name)
                .desired_width(180.0),
        );
        if ui
            .add_enabled(
                !ed.preset_name.trim().is_empty(),
                egui::Button::new(t.save_preset),
            )
            .clicked()
        {
            match effects::save_preset(&paths::presets_dir(), &ed.preset_name, &ed.settings) {
                Ok(()) => {
                    ed.presets = all_presets();
                    let name = ed.preset_name.trim().to_owned();
                    ed.selected_preset = ed
                        .presets
                        .iter()
                        .position(|p| !p.builtin && p.name == name)
                        .unwrap_or(0);
                    ed.preset_name.clear();
                }
                Err(err) => tracing::warn!(%err, "preset non enregistré"),
            }
        }
    });
}

fn preset_label(preset: &Preset) -> String {
    if preset.builtin {
        preset.name.clone()
    } else {
        format!("★ {}", preset.name)
    }
}
