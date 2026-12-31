//! Cadre de la scène : la définition choisie, et l'outil qui y place l'image (glisser,
//! agrandir par un coin ou à la molette).

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2};
use wp_core::i18n::Language;
use wp_ffi::monitors::Monitor;
use wp_scene::framing::{self, Placed, ZOOM_MAX, ZOOM_MIN};
use wp_scene::scene::{self, CANVAS_SIDES};
use wp_scene::{Background, Canvas};

use super::ACCENT;
use super::create::CreateState;
use super::create_words as w;
use crate::preview::color_image;
use crate::project::{Project, Tool};

/// Définitions courantes proposées dans la liste.
const SIZES: [(u32, u32); 12] = [
    (1280, 720),
    (1920, 1080),
    (2560, 1440),
    (3840, 2160),
    (1920, 1200),
    (2560, 1600),
    (2560, 1080),
    (3440, 1440),
    (5120, 1440),
    (1080, 1920),
    (1080, 2400),
    (1440, 3200),
];
/// Place laissée autour du cadre pendant l'outil, pour voir l'image dépasser.
const ROOM: f32 = 0.8;
/// Distance (points) à laquelle l'image se colle aux bords et au milieu du cadre.
const SNAP: f32 = 7.0;
/// Rayon (points) dans lequel un coin se laisse attraper.
const HANDLE: f32 = 16.0;

#[derive(Default)]
pub(super) struct FrameState {
    /// Montre la scène comme sur l'écran, et non dans son cadre.
    pub(super) on_screen: bool,
    /// Image sans effets, dessinée autour du cadre pendant l'outil.
    still: Option<(usize, egui::TextureHandle)>,
    grab: Option<Grab>,
}

/// Geste en cours : tout se calcule depuis son début, sans dérive.
#[derive(Debug, Clone, Copy)]
struct Grab {
    from: Pos2,
    place: Placed,
    /// Coin tenu (haut gauche, puis dans le sens des aiguilles d'une montre).
    corner: Option<usize>,
}

fn is_framing(project: &Project) -> bool {
    project.tool == Tool::Frame
}

/// Forme de l'aperçu : celle du cadre, ou celle de l'écran.
pub(super) fn aspect(st: &CreateState, screen: f32) -> f32 {
    let Some(project) = &st.project else {
        return screen;
    };
    match project.canvas() {
        Some(canvas) if is_framing(project) || !st.frame.on_screen => canvas.aspect(),
        _ => screen,
    }
}

/// Place de l'aperçu dans `room` : (tout ce qui reçoit la souris, taille du cadre).
pub(super) fn layout(st: &CreateState, room: Vec2, aspect: f32) -> (Vec2, Vec2) {
    let framing = st.project.as_ref().is_some_and(is_framing);
    let inner = if framing { room * ROOM } else { room };
    let size = if inner.x / aspect <= inner.y {
        Vec2::new(inner.x, inner.x / aspect)
    } else {
        Vec2::new(inner.y * aspect, inner.y)
    }
    .max(Vec2::splat(48.0));
    (if framing { room.max(size) } else { size }, size)
}

/// Barre au-dessus de l'aperçu : définition du cadre, et outil « Cadrer ».
pub(super) fn bar(ui: &mut egui::Ui, st: &mut CreateState, monitors: &[Monitor], lang: Language) {
    let Some(project) = &mut st.project else {
        return;
    };
    if !matches!(project.bundle.scene.background, Background::Picture { .. }) {
        return;
    }
    let screen = monitors
        .iter()
        .find(|m| m.primary)
        .or(monitors.first())
        .map_or((1920, 1080), |m| (m.rect.width, m.rect.height));
    let current = project.canvas().map(|c| (c.width, c.height));
    let own = project.original_size;

    ui.horizontal_wrapped(|ui| {
        let name = current.map_or_else(
            || w::FRAME_NONE.get(lang).to_owned(),
            |size| {
                if size == own {
                    w::FRAME_OWN.get(lang).to_owned()
                } else {
                    size_name(size)
                }
            },
        );
        let mut chosen = None;
        ui.menu_button(format!("⛶ {} : {name}", w::FRAME.get(lang)), |ui| {
            let mut entry = |ui: &mut egui::Ui, size: Option<(u32, u32)>, text: String| {
                if ui.selectable_label(current == size, text).clicked() {
                    chosen = Some(size);
                    ui.close();
                }
            };
            let text = format!("{} — {}", w::FRAME_OWN.get(lang), size_name(own));
            entry(ui, Some(own), text);
            for m in monitors {
                let size = (m.rect.width, m.rect.height);
                let mut text = format!("{} — {}", w::FRAME_SCREEN.get(lang), size_name(size));
                if monitors.len() > 1 {
                    text = format!("{text} ({})", m.name);
                }
                entry(ui, Some(size), text);
            }
            entry(ui, None, w::FRAME_NONE.get(lang).to_owned());
            ui.separator();
            for size in SIZES {
                entry(ui, Some(size), size_name(size));
            }
        })
        .response
        .on_hover_text(w::FRAME_HELP.get(lang));
        if let Some(size) = chosen {
            project.set_canvas(size);
            st.frame.on_screen = false;
            // Autre définition : l'image se place tout de suite à la main.
            project.tool = if size.is_some_and(|s| s != own) {
                Tool::Frame
            } else {
                Tool::Play
            };
        }

        // Toute autre définition se tape ici.
        if let Some(canvas) = &mut project.bundle.scene.canvas {
            let mut side = |value: &mut u32| {
                ui.add(
                    egui::DragValue::new(value)
                        .range(CANVAS_SIDES)
                        .speed(4.0)
                        .update_while_editing(false),
                );
            };
            side(&mut canvas.width);
            side(&mut canvas.height);
        }

        let mut framing = is_framing(project);
        if ui
            .toggle_value(&mut framing, format!("✥ {}", w::FRAME_TOOL.get(lang)))
            .on_hover_text(w::FRAME_TOOL_HELP.get(lang))
            .changed()
        {
            if framing && project.canvas().is_none() {
                project.set_canvas(Some(screen));
            }
            project.tool = if framing { Tool::Frame } else { Tool::Play };
        }
        if framing {
            sizes_of_picture(ui, project, lang);
        } else if project
            .canvas()
            .is_some_and(|c| !wp_core::media::same_shape((c.width, c.height), screen))
        {
            ui.toggle_value(&mut st.frame.on_screen, w::FRAME_ON_SCREEN.get(lang))
                .on_hover_text(w::FRAME_ON_SCREEN_HELP.get(lang));
        }
    });
}

fn size_name(size: (u32, u32)) -> String {
    format!("{}×{}", size.0, size.1)
}

/// Placements tout faits.
fn sizes_of_picture(ui: &mut egui::Ui, project: &mut Project, lang: Language) {
    let Some(canvas) = project.canvas().cloned() else {
        return;
    };
    let (picture, original) = (project.picture_aspect(), project.original_size);
    let Background::Picture { focus, zoom } = &mut project.bundle.scene.background else {
        return;
    };
    let choices = [
        (w::FRAME_FILL, 1.0),
        (w::FRAME_WHOLE, framing::whole(&canvas, picture)),
        (w::FRAME_NATURAL, framing::natural(&canvas, original)),
    ];
    for (name, value) in choices {
        if ui.button(name.get(lang)).clicked() {
            (*focus, *zoom) = ([0.5; 2], value);
        }
    }
    if ui.button(w::FRAME_CENTER.get(lang)).clicked() {
        *focus = [0.5; 2];
    }
}

/// Réglages du cadre dans le volet « Fond » : zoom, écran d'une autre forme, tour de l'image.
pub(super) fn settings(ui: &mut egui::Ui, project: &mut Project, lang: Language) {
    let Some(canvas) = &mut project.bundle.scene.canvas else {
        return;
    };
    if let Background::Picture { zoom, .. } = &mut project.bundle.scene.background {
        ui.add(
            egui::Slider::new(zoom, ZOOM_MIN..=ZOOM_MAX)
                .logarithmic(true)
                .text(w::ZOOM.get(lang)),
        );
    }
    ui.add_space(4.0);
    ui.label(w::FRAME_OTHER_SHAPE.get(lang));
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut canvas.fill, false, w::FRAME_ALL.get(lang));
        ui.selectable_value(&mut canvas.fill, true, w::FRAME_CROP.get(lang));
    });
    ui.add_space(4.0);
    ui.label(w::FRAME_AROUND.get(lang));
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(canvas.around.is_none(), w::FRAME_BLUR.get(lang))
            .clicked()
        {
            canvas.around = None;
        }
        if ui
            .selectable_label(canvas.around.is_some(), w::FRAME_COLOR.get(lang))
            .clicked()
            && canvas.around.is_none()
        {
            canvas.around = Some("#000000".into());
        }
        if let Some(color) = &mut canvas.around {
            let mut rgb = scene::parse_hex(color)
                .unwrap_or_default()
                .map(super::create_panels::byte);
            if ui.color_edit_button_srgb(&mut rgb).changed() {
                *color = scene::hex(rgb.map(|c| f32::from(c) / 255.0));
            }
        }
    });
}

/// Rectangle de l'image à l'écran.
fn shown(place: Placed, frame: Rect) -> Rect {
    let size = frame.size();
    Rect::from_min_size(
        frame.min + Vec2::new(place.x, place.y) * size,
        Vec2::new(place.width, place.height) * size,
    )
}

fn corners(rect: Rect) -> [Pos2; 4] {
    [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ]
}

/// L'image sans effets, assombrie, là où elle dépasse du cadre. À dessiner avant l'aperçu.
pub(super) fn picture_around(ui: &egui::Ui, st: &mut CreateState, room: Rect, frame: Rect) {
    let Some(project) = st.project.as_ref().filter(|p| is_framing(p)) else {
        return;
    };
    let Some(place) = project.placed() else {
        return;
    };
    let key = project.picture_key();
    if st.frame.still.as_ref().is_none_or(|(k, _)| *k != key) {
        let texture = ui.ctx().load_texture(
            "image-du-cadre",
            color_image(&project.still),
            egui::TextureOptions::LINEAR,
        );
        st.frame.still = Some((key, texture));
    }
    if let Some((_, texture)) = &st.frame.still {
        ui.painter().with_clip_rect(room).image(
            texture.id(),
            shown(place, frame),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::from_gray(105),
        );
    }
}

/// Glisser, coins et molette. `room` reçoit la souris, `frame` est le cadre.
pub(super) fn tool(
    ui: &egui::Ui,
    st: &mut CreateState,
    room: Rect,
    frame: Rect,
    response: &egui::Response,
) {
    let Some(project) = st.project.as_mut().filter(|p| is_framing(p)) else {
        st.frame.grab = None;
        return;
    };
    let (Some(place), Some(canvas)) = (project.placed(), project.canvas().cloned()) else {
        return;
    };
    let pointer = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos());
    let near = |at: Pos2, place: Placed| {
        corners(shown(place, frame))
            .iter()
            .position(|c| room.contains(*c) && c.distance(at) <= HANDLE)
    };
    // Dès l'appui, comme le pinceau.
    let held = response.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
    if !held {
        st.frame.grab = None;
    } else if st.frame.grab.is_none()
        && let Some(from) = pointer
    {
        st.frame.grab = Some(Grab {
            from,
            place,
            corner: near(from, place),
        });
    }

    let in_frame = |p: Pos2| {
        let at = (p - frame.min) / frame.size();
        (at.x, at.y)
    };
    let zoom = project.zoom();
    let limits = |factor: f32| factor.clamp(ZOOM_MIN / zoom, ZOOM_MAX / zoom);
    let wheel = if response.hovered() && !held {
        ui.input(|i| i.smooth_scroll_delta.y)
    } else {
        0.0
    };
    let next = match (st.frame.grab, pointer) {
        // Un simple clic ne déplace rien.
        (Some(grab), Some(at)) if at.distance(grab.from) >= 1.0 => Some(match grab.corner {
            None => {
                let by = (at - grab.from) / frame.size();
                let snap = Vec2::splat(SNAP) / frame.size();
                grab.place.moved(by.x, by.y).snapped((snap.x, snap.y))
            }
            Some(i) => {
                // Le coin opposé ne bouge pas.
                let from = corners(shown(grab.place, frame));
                let (held, fixed) = (from[i], from[(i + 2) % 4]);
                let diagonal = held - fixed;
                let reach = (held + (at - grab.from) - fixed).dot(diagonal);
                let start = zoom * grab.place.width / place.width;
                let factor = (reach / diagonal.length_sq().max(1.0))
                    .clamp(ZOOM_MIN / start, ZOOM_MAX / start);
                grab.place.scaled(factor, in_frame(fixed))
            }
        }),
        (None, Some(at)) if wheel != 0.0 => {
            Some(place.scaled(limits((wheel * 0.0015).exp()), in_frame(at)))
        }
        _ => None,
    };
    if let Some(next) = next {
        project.place(next, &canvas);
    }

    let place = project.placed().unwrap_or(place);
    draw(ui, room, frame, place, &canvas);
    let corner = st
        .frame
        .grab
        .map_or_else(|| pointer.and_then(|p| near(p, place)), |g| g.corner);
    let cursor = match corner {
        Some(0 | 2) => egui::CursorIcon::ResizeNwSe,
        Some(_) => egui::CursorIcon::ResizeNeSw,
        None if held => egui::CursorIcon::Grabbing,
        None => egui::CursorIcon::Grab,
    };
    if response.hovered() || held {
        ui.ctx().set_cursor_icon(cursor);
    }
}

/// Contours du cadre et de l'image, poignées, définition.
fn draw(ui: &egui::Ui, room: Rect, frame: Rect, place: Placed, canvas: &Canvas) {
    let painter = ui.painter().with_clip_rect(room);
    let picture = shown(place, frame);
    let outside = egui::StrokeKind::Outside;
    painter.rect_stroke(picture, 0.0, egui::Stroke::new(1.0_f32, ACCENT), outside);
    painter.rect_stroke(
        frame,
        0.0,
        egui::Stroke::new(2.0_f32, Color32::WHITE),
        outside,
    );
    for corner in corners(picture) {
        let square = Rect::from_center_size(corner, Vec2::splat(11.0));
        painter.rect_filled(square, 2.0, Color32::WHITE);
        painter.rect_stroke(
            square,
            2.0,
            egui::Stroke::new(2.0_f32, ACCENT),
            egui::StrokeKind::Inside,
        );
    }
    let text = size_name((canvas.width, canvas.height));
    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(13.0), Color32::WHITE);
    let at = frame.left_top() + Vec2::new(8.0, 8.0);
    painter.rect_filled(
        Rect::from_min_size(at, galley.size()).expand(3.0),
        4.0,
        Color32::from_black_alpha(170),
    );
    painter.galley(at, galley, Color32::WHITE);
}

/// La molette de l'outil est en cours : c'est un seul geste.
pub(super) fn is_scrolling(ctx: &egui::Context, st: &CreateState) -> bool {
    st.project.as_ref().is_some_and(is_framing) && ctx.input(|i| i.smooth_scroll_delta.y != 0.0)
}

/// Zone qui reçoit la souris, et cadre au milieu.
pub(super) fn allocate(ui: &mut egui::Ui, room: Vec2, size: Vec2) -> (Rect, Rect, egui::Response) {
    let (room, response) = ui.allocate_exact_size(room, Sense::click_and_drag());
    (room, Rect::from_center_size(room.center(), size), response)
}
