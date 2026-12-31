//! Panneaux de l'onglet Créer : catalogue d'effets, effets posés, zones, fond, réglages
//! mis en avant.

use eframe::egui::{self, Color32, RichText};
use wp_core::i18n::Language;
use wp_scene::catalog::{EFFECTS, Effect, Group, Kind, Param, Subject, Target};
use wp_scene::presets::{self, MOODS, Style};
use wp_scene::scene::{self, Credit, MAX_KEYS, Settings};
use wp_scene::{Background, Layer, Scene, Signal, Value, custom, stage};
use wp_system::dialog;

use super::ACCENT;
use super::create::{CreateState, Side};
use super::create_words as w;
use crate::project::{Project, Tool, picture_bytes};

/// Au-delà, on prévient que la qualité baissera sur un PC modeste.
const MANY_LAYERS: usize = 10;

/// Volet de gauche : ce qu'on peut ajouter.
pub(super) fn catalog_panel(
    ctx: &egui::Context,
    st: &mut CreateState,
    models: &std::path::Path,
    lang: Language,
) {
    let mut detect = false;
    let detecting = st.is_detecting();
    egui::SidePanel::left("creer-catalogue")
        .resizable(true)
        .default_width(250.0)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    let Some(project) = &mut st.project else {
                        return;
                    };
                    ui.add_space(6.0);
                    ui.strong(w::ANIMATE.get(lang))
                        .on_hover_text(w::ANIMATE_HELP.get(lang));
                    ui.horizontal(|ui| {
                        for style in Style::ALL {
                            if ui.button(style.label().get(lang)).clicked() {
                                let scene = &mut project.bundle.scene;
                                let added = presets::animate(scene, style);
                                if added.is_empty() {
                                    style.apply_all(scene);
                                }
                            }
                        }
                    });
                    if detecting {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(w::DETECTING.get(lang));
                        });
                    } else if project.bundle.picture.is_some() {
                        let button = egui::Button::new(format!("🔍 {}", w::DETECT.get(lang)));
                        detect = ui
                            .add(button.wrap())
                            .on_hover_text(w::DETECT_HELP.get(lang))
                            .clicked();
                    }
                    if project.bundle.scene.zones.is_empty() && !detecting {
                        ui.add(
                            egui::Label::new(RichText::new(w::ANIMATE_NONE.get(lang)).weak())
                                .wrap(),
                        );
                    }
                    ui.add_space(8.0);
                    ui.strong(w::MOODS.get(lang));
                    ui.horizontal_wrapped(|ui| {
                        for mood in MOODS {
                            if ui.button(mood.name.get(lang)).clicked() {
                                mood.add_to(&mut project.bundle.scene);
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut st.search)
                            .hint_text(w::SEARCH.get(lang))
                            .desired_width(f32::INFINITY),
                    );
                    let search = st.search.trim().to_lowercase();
                    for group in Group::ALL.into_iter().filter(|g| *g != Group::World) {
                        let found: Vec<&'static Effect> = EFFECTS
                            .iter()
                            .filter(|e| e.group == group && matches(e, &search, lang))
                            .collect();
                        if found.is_empty() {
                            continue;
                        }
                        egui::CollapsingHeader::new(group.label().get(lang))
                            .default_open(matches!(group, Group::Decor | Group::Particles))
                            .open((!search.is_empty()).then_some(true))
                            .show(ui, |ui| {
                                for effect in found {
                                    let there = project
                                        .bundle
                                        .scene
                                        .layers
                                        .iter()
                                        .any(|l| l.effect == effect.id);
                                    let name = effect.name.get(lang);
                                    let text = if there {
                                        RichText::new(format!("✔ {name}")).color(ACCENT)
                                    } else {
                                        RichText::new(format!("+ {name}"))
                                    };
                                    let button = egui::Button::new(text)
                                        .frame(false)
                                        .min_size(egui::vec2(ui.available_width(), 20.0));
                                    let clicked =
                                        ui.add(button).on_hover_text(effect.help.get(lang));
                                    if clicked.clicked() {
                                        st.side = Side::Effects;
                                        if there {
                                            project.selected = project
                                                .bundle
                                                .scene
                                                .layers
                                                .iter()
                                                .position(|l| l.effect == effect.id);
                                        } else {
                                            project.add_effect(effect);
                                        }
                                    }
                                }
                            });
                    }
                    ui.add_space(12.0);
                });
        });
    if detect {
        st.detect(ctx, models.to_owned(), false, lang);
    }
}

fn matches(effect: &Effect, search: &str, lang: Language) -> bool {
    search.is_empty()
        || effect.name.get(lang).to_lowercase().contains(search)
        || effect.words.split(' ').any(|word| word.starts_with(search))
}

/// Volet de droite.
pub(super) fn side_panel(ctx: &egui::Context, st: &mut CreateState, lang: Language) {
    egui::SidePanel::right("creer-reglages")
        .resizable(true)
        .default_width(330.0)
        .min_width(270.0)
        .show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                for (side, label) in [
                    (Side::Effects, w::TAB_EFFECTS),
                    (Side::Zones, w::TAB_ZONES),
                    (Side::Scene, w::TAB_SCENE),
                    (Side::User, w::TAB_USER),
                ] {
                    ui.selectable_value(&mut st.side, side, label.get(lang));
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| match st.side {
                    Side::Effects => layers_ui(ui, st, lang),
                    Side::Zones => zones_ui(ui, st, lang),
                    Side::Scene => scene_ui(ui, st, lang),
                    Side::User => {
                        if let Some(project) = &mut st.project {
                            user_ui(ui, &mut project.bundle.scene, lang);
                        }
                    }
                });
        });
}

/// Nom d'un effet posé.
pub(super) fn layer_name(layer: &Layer, scene: &Scene, lang: Language) -> String {
    if let Some(effect) = layer.entry() {
        return effect.name.get(lang).to_owned();
    }
    layer
        .custom_id()
        .and_then(|id| scene.custom.iter().find(|c| c.id == id))
        .map_or_else(|| layer.effect.clone(), |c| format!("✏ {}", c.name))
}

/// Réglages d'un effet : ceux du catalogue, ou les curseurs nommés d'un effet sur mesure.
fn layer_params(layer: &Layer, scene: &Scene, lang: Language) -> Vec<(&'static Param, String)> {
    if let Some(effect) = layer.entry() {
        return effect
            .params
            .iter()
            .map(|p| (p, p.name.get(lang).to_owned()))
            .collect();
    }
    let names = layer
        .custom_id()
        .and_then(|id| scene.custom.iter().find(|c| c.id == id))
        .map(|c| c.sliders.clone())
        .unwrap_or_default();
    custom::PARAMS
        .iter()
        .enumerate()
        .filter_map(|(i, p)| match p.kind {
            Kind::Slider { .. } => names.get(i).map(|n| (p, n.clone())),
            _ => Some((p, p.name.get(lang).to_owned())),
        })
        .collect()
}

fn layers_ui(ui: &mut egui::Ui, st: &mut CreateState, lang: Language) {
    let random = &mut st.random;
    let Some(project) = &mut st.project else {
        return;
    };
    if project.bundle.scene.layers.is_empty() {
        ui.add(egui::Label::new(RichText::new(w::NO_LAYER.get(lang)).weak()).wrap());
        return;
    }
    if project.bundle.scene.layers.len() >= MANY_LAYERS {
        ui.add(egui::Label::new(RichText::new(w::TOO_HEAVY.get(lang)).weak()).wrap());
    }
    let count = project.bundle.scene.layers.len();
    let mut swap = None;
    let mut remove = None;
    let mut duplicate = None;
    for i in 0..count {
        let name = layer_name(&project.bundle.scene.layers[i], &project.bundle.scene, lang);
        let selected = project.selected == Some(i);
        egui::Frame::group(ui.style())
            .inner_margin(6.0)
            .stroke(if selected {
                egui::Stroke::new(1.5_f32, ACCENT)
            } else {
                ui.visuals().widgets.noninteractive.bg_stroke
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.checkbox(&mut project.bundle.scene.layers[i].on, "");
                    let arrow = if selected { "⏷" } else { "⏵" };
                    let title =
                        egui::Button::new(RichText::new(format!("{arrow} {name}")).strong())
                            .frame(false);
                    if ui.add(title).clicked() {
                        project.selected = (!selected).then_some(i);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("✖")
                            .on_hover_text(w::REMOVE.get(lang))
                            .clicked()
                        {
                            remove = Some(i);
                        }
                        if ui
                            .add_enabled(i + 1 < count, egui::Button::new("▼").small())
                            .on_hover_text(w::MOVE_DOWN.get(lang))
                            .clicked()
                        {
                            swap = Some((i, i + 1));
                        }
                        if ui
                            .add_enabled(i > 0, egui::Button::new("▲").small())
                            .on_hover_text(w::MOVE_UP.get(lang))
                            .clicked()
                        {
                            swap = Some((i, i - 1));
                        }
                    });
                });
                if selected {
                    layer_details(ui, project, i, random, &mut duplicate, lang);
                }
            });
    }
    if let Some((a, b)) = swap {
        project.bundle.scene.layers.swap(a, b);
        project.selected = match project.selected {
            Some(s) if s == a => Some(b),
            Some(s) if s == b => Some(a),
            other => other,
        };
    }
    if let Some(i) = remove {
        project.bundle.scene.layers.remove(i);
        project.selected = None;
    }
    if let Some(i) = duplicate {
        project.duplicate(i);
    }
}

fn layer_details(
    ui: &mut egui::Ui,
    project: &mut Project,
    index: usize,
    random: &mut u32,
    duplicate: &mut Option<usize>,
    lang: Language,
) {
    let params = layer_params(
        &project.bundle.scene.layers[index],
        &project.bundle.scene,
        lang,
    );
    let entry = project.bundle.scene.layers[index].entry();
    if let Some(effect) = entry {
        ui.add(egui::Label::new(RichText::new(effect.help.get(lang)).weak()).wrap());
    }
    // Zone visée.
    let target = entry.map_or(Target::Area(&[]), |e| e.target);
    if target != Target::Screen {
        let points = matches!(target, Target::Points(_));
        let choices: Vec<(String, String)> = project
            .bundle
            .scene
            .zones
            .iter()
            .filter(|z| z.is_points() == points)
            .map(|z| (z.id.clone(), z.name.clone()))
            .collect();
        let chosen = project.bundle.scene.layers[index].zone.clone();
        let mut next = chosen.clone();
        let mut create = false;
        ui.horizontal(|ui| {
            ui.label(w::ZONE.get(lang));
            let text = chosen
                .as_ref()
                .and_then(|id| choices.iter().find(|(i, _)| i == id))
                .map_or_else(
                    || w::ZONE_ALL.get(lang).to_owned(),
                    |(_, name)| name.clone(),
                );
            egui::ComboBox::from_id_salt(("zone", index))
                .selected_text(text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut next, None, w::ZONE_ALL.get(lang));
                    for (id, name) in &choices {
                        ui.selectable_value(&mut next, Some(id.clone()), name);
                    }
                    create = ui.selectable_label(false, w::ZONE_NEW.get(lang)).clicked();
                });
            if let Some(id) = &chosen {
                let label = if points { w::PLACE } else { w::PAINT };
                if ui.small_button(label.get(lang)).clicked() {
                    project.tool = tool_for(id, points);
                }
            }
        });
        if create {
            let subject = target
                .subjects()
                .first()
                .copied()
                .unwrap_or(Subject::Custom);
            next = project
                .add_zone(subject, subject.label().get(lang), points)
                .or(next);
        }
        project.bundle.scene.layers[index].zone = next;
    }

    let layer = &mut project.bundle.scene.layers[index];
    params_ui(
        ui,
        &params,
        &mut layer.settings,
        Some(&mut layer.pinned),
        lang,
    );
    percent(ui, &mut layer.opacity, w::OPACITY.get(lang));
    egui::ComboBox::from_id_salt(("signal", index))
        .selected_text(layer.signal.label().get(lang))
        .show_ui(ui, |ui| {
            for signal in Signal::ALL {
                ui.selectable_value(&mut layer.signal, signal, signal.label().get(lang));
            }
        });
    if layer.signal != Signal::None {
        percent(ui, &mut layer.signal_share, w::SIGNAL_SHARE.get(lang));
    }
    ui.horizontal_wrapped(|ui| {
        if ui.small_button(w::RESET.get(lang)).clicked() {
            layer.settings.clear();
            layer.opacity = 1.0;
            layer.signal = Signal::None;
        }
        if ui
            .small_button(format!("🎲 {}", w::SURPRISE.get(lang)))
            .clicked()
        {
            for (p, _) in &params {
                if let Some(value) = stage::random_value(p, dice(random)) {
                    layer.settings.insert(p.id.to_owned(), value);
                }
            }
        }
        if ui.small_button(w::DUPLICATE.get(lang)).clicked() {
            *duplicate = Some(index);
        }
    });
}

fn tool_for(zone: &str, points: bool) -> Tool {
    if points {
        Tool::Points {
            zone: zone.to_owned(),
        }
    } else {
        Tool::Paint {
            zone: zone.to_owned(),
            erase: false,
        }
    }
}

/// Tirage entre 0 et 1 (xorshift ; départ pris à l'horloge).
fn dice(state: &mut u32) -> f32 {
    if *state == 0 {
        *state = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(7, |d| d.subsec_nanos())
            | 1;
    }
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    #[allow(clippy::cast_precision_loss)]
    let r = (*state >> 8) as f32 / (1u32 << 24) as f32;
    r
}

fn percent(ui: &mut egui::Ui, value: &mut f32, name: &str) {
    ui.add(
        egui::Slider::new(value, 0.0..=1.0)
            .custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
            .custom_parser(|s| {
                s.trim_end_matches('%')
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .map(|v| v / 100.0)
            })
            .text(name),
    );
}

/// Curseurs, couleurs et listes d'un effet. Double clic sur un curseur : valeur conseillée.
pub(super) fn params_ui(
    ui: &mut egui::Ui,
    params: &[(&'static Param, String)],
    settings: &mut Settings,
    mut pinned: Option<&mut Vec<String>>,
    lang: Language,
) {
    for (p, name) in params {
        ui.horizontal(|ui| {
            if let Some(pinned) = pinned.as_deref_mut() {
                let on = pinned.iter().any(|id| id == p.id);
                let star = RichText::new(if on { "★" } else { "☆" }).color(if on {
                    Color32::GOLD
                } else {
                    Color32::from_gray(120)
                });
                let button = egui::Button::new(star).frame(false).small();
                if ui.add(button).on_hover_text(w::PIN.get(lang)).clicked() {
                    if on {
                        pinned.retain(|id| id != p.id);
                    } else {
                        pinned.push(p.id.to_owned());
                    }
                }
            }
            match p.kind {
                Kind::Slider { min, max, default } => {
                    let mut value = scene::number(settings, p);
                    let slider = ui.add(
                        egui::Slider::new(&mut value, min..=max)
                            .fixed_decimals(2)
                            .text(name),
                    );
                    if slider.double_clicked() {
                        value = default;
                    }
                    if slider.changed() || slider.double_clicked() {
                        settings.insert(p.id.to_owned(), Value::Number(value));
                    }
                }
                Kind::Color(_) => {
                    let mut rgb = scene::color(settings, p).map(byte);
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        let text = scene::hex(rgb.map(|c| f32::from(c) / 255.0));
                        settings.insert(p.id.to_owned(), Value::Text(text));
                    }
                    ui.label(name);
                }
                Kind::Choice { options, .. } => {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    let mut chosen = scene::number(settings, p) as usize;
                    let before = chosen;
                    egui::ComboBox::from_id_salt((p.id, ui.id()))
                        .selected_text(options.get(chosen).map_or("", |o| o.get(lang)))
                        .show_ui(ui, |ui| {
                            for (i, option) in options.iter().enumerate() {
                                ui.selectable_value(&mut chosen, i, option.get(lang));
                            }
                        });
                    ui.label(name);
                    if chosen != before {
                        #[allow(clippy::cast_precision_loss)]
                        settings.insert(p.id.to_owned(), Value::Number(chosen as f32));
                    }
                }
            }
        });
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(super) fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

// --- zones ------------------------------------------------------------------------------

fn zones_ui(ui: &mut egui::Ui, st: &mut CreateState, lang: Language) {
    let Some(project) = &mut st.project else {
        return;
    };
    ui.add(egui::Label::new(RichText::new(w::ZONES_HELP.get(lang)).weak()).wrap());
    ui.horizontal(|ui| {
        for (label, points) in [(w::NEW_AREA, false), (w::NEW_POINTS, true)] {
            ui.menu_button(label.get(lang), |ui| {
                for subject in Subject::ALL {
                    let fits = subject == Subject::Custom || subject.is_points() == points;
                    if fits && ui.button(subject.label().get(lang)).clicked() {
                        project.add_zone(subject, subject.label().get(lang), points);
                        ui.close();
                    }
                }
            });
        }
    });
    ui.add_space(6.0);
    let ids: Vec<String> = project
        .bundle
        .scene
        .zones
        .iter()
        .map(|z| z.id.clone())
        .collect();
    let mut remove = None;
    for id in ids {
        let Some(mut zone) = project.bundle.scene.zone(&id).cloned() else {
            continue;
        };
        let points = zone.is_points();
        let active = match &project.tool {
            Tool::Paint { zone, .. } | Tool::Points { zone } => *zone == id,
            Tool::Play | Tool::Frame => false,
        };
        let frame = egui::Frame::group(ui.style())
            .inner_margin(6.0)
            .stroke(if active {
                egui::Stroke::new(1.5_f32, ACCENT)
            } else {
                ui.visuals().widgets.noninteractive.bg_stroke
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut zone.name).desired_width(120.0));
                    egui::ComboBox::from_id_salt(("sujet", &id))
                        .selected_text(zone.subject.label().get(lang))
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for subject in Subject::ALL {
                                if subject == Subject::Custom || subject.is_points() == points {
                                    ui.selectable_value(
                                        &mut zone.subject,
                                        subject,
                                        subject.label().get(lang),
                                    );
                                }
                            }
                        });
                    if ui
                        .small_button("✖")
                        .on_hover_text(w::REMOVE.get(lang))
                        .clicked()
                    {
                        remove = Some(id.clone());
                    }
                });
                let used = project
                    .bundle
                    .scene
                    .layers
                    .iter()
                    .any(|l| l.zone.as_deref() == Some(&id));
                ui.horizontal(|ui| {
                    if zone.unsure {
                        ui.colored_label(Color32::from_rgb(230, 170, 60), w::UNSURE.get(lang))
                            .on_hover_text(w::UNSURE_HELP.get(lang));
                    }
                    if !used
                        && presets::can_animate(zone.subject)
                        && ui.small_button(w::ANIMATE_ZONE.get(lang)).clicked()
                    {
                        zone.unsure = false;
                        presets::animate_zone(&mut project.bundle.scene, &id, Style::Natural);
                    }
                });
                if points {
                    points_tools(ui, project, &id, active, lang);
                } else {
                    area_tools(ui, project, &id, active, lang);
                }
            });
        if let Some(old) = project.bundle.scene.zones.iter_mut().find(|z| z.id == id) {
            (old.name, old.subject, old.unsure) = (zone.name, zone.subject, zone.unsure);
        }
        if frame.response.contains_pointer() {
            st.hovered_zone = Some(id.clone());
        }
    }
    if let Some(id) = remove {
        project.remove_zone(&id);
    }
}

fn area_tools(ui: &mut egui::Ui, project: &mut Project, id: &str, active: bool, lang: Language) {
    let erasing = matches!(&project.tool, Tool::Paint { erase: true, .. });
    ui.horizontal(|ui| {
        for (label, erase) in [(w::PAINT, false), (w::ERASE, true)] {
            let on = active && erasing == erase;
            if ui.selectable_label(on, label.get(lang)).clicked() {
                project.tool = Tool::Paint {
                    zone: id.to_owned(),
                    erase,
                };
            }
        }
        if active && ui.button(w::DONE.get(lang)).clicked() {
            project.tool = Tool::Play;
        }
        if let Some(mask) = project.bundle.areas.get(id) {
            let share = mask.coverage() * 100.0;
            let digits = usize::from(share < 10.0);
            ui.weak(format!("{share:.digits$} %"));
        }
    });
    if active {
        ui.add(
            egui::Slider::new(&mut project.brush, 0.004..=0.4)
                .logarithmic(true)
                .show_value(false)
                .text(w::BRUSH.get(lang)),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.small_button(w::GROW.get(lang)).clicked() {
                project.edit_area(id, |m| m.grown(4));
            }
            if ui.small_button(w::SHRINK.get(lang)).clicked() {
                project.edit_area(id, |m| m.grown(-4));
            }
            if ui.small_button(w::SOFTEN.get(lang)).clicked() {
                project.edit_area(id, |m| m.blurred(3));
            }
            if ui.small_button(w::INVERT.get(lang)).clicked() {
                project.edit_area(id, wp_scene::Mask::inverted);
            }
            if ui.small_button(w::CLEAR.get(lang)).clicked() {
                project.edit_area(id, |m| wp_scene::Mask::new(m.width, m.height));
            }
        });
    }
}

fn points_tools(ui: &mut egui::Ui, project: &mut Project, id: &str, active: bool, lang: Language) {
    ui.horizontal(|ui| {
        if ui.selectable_label(active, w::PLACE.get(lang)).clicked() {
            project.tool = Tool::Points {
                zone: id.to_owned(),
            };
        }
        if active && ui.button(w::DONE.get(lang)).clicked() {
            project.tool = Tool::Play;
        }
    });
    if !active {
        return;
    }
    if let Some(zone) = project.bundle.scene.zones.iter_mut().find(|z| z.id == id) {
        for (i, p) in zone.points.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.weak(format!("{}", i + 1));
                ui.add(
                    egui::Slider::new(&mut p.radius, 0.004..=0.5)
                        .logarithmic(true)
                        .show_value(false)
                        .text(w::POINT_SIZE.get(lang)),
                );
            });
            ui.horizontal(|ui| {
                ui.weak("   ");
                ui.add(
                    egui::Slider::new(&mut p.ratio, 0.3..=3.0)
                        .show_value(false)
                        .text(w::POINT_RATIO.get(lang)),
                );
            });
        }
    }
}

// --- fond, touches, origine -------------------------------------------------------------

fn scene_ui(ui: &mut egui::Ui, st: &mut CreateState, lang: Language) {
    let waiting = &mut st.waiting_key;
    let Some(project) = &mut st.project else {
        return;
    };
    ui.strong(w::BACKGROUND.get(lang));
    let has_picture = project.bundle.picture.is_some();
    ui.horizontal_wrapped(|ui| {
        let background = &mut project.bundle.scene.background;
        let is = |b: &Background| {
            (
                matches!(b, Background::Picture { .. }),
                matches!(b, Background::Colors { .. }),
                matches!(b, Background::World { .. }),
            )
        };
        let (picture, colors, world) = is(background);
        if ui
            .add_enabled(
                has_picture,
                egui::Button::selectable(picture, w::BG_PICTURE.get(lang)),
            )
            .clicked()
            && !picture
        {
            *background = Background::Picture {
                focus: [0.5; 2],
                zoom: 1.0,
            };
        }
        if ui
            .selectable_label(colors, w::BG_COLORS.get(lang))
            .clicked()
            && !colors
        {
            *background = Background::default();
        }
        if ui.selectable_label(world, w::BG_WORLD.get(lang)).clicked() && !world {
            *background = Background::World {
                id: "ocean".into(),
                settings: Settings::new(),
            };
        }
    });
    if ui.button(w::CHANGE_PICTURE.get(lang)).clicked()
        && let Some(path) = dialog::pick_picture(w::CHANGE_PICTURE.get(lang))
        && !wp_scene::is_scene(&path)
    {
        match picture_bytes(&path) {
            Ok(bytes) => project.set_picture(bytes),
            Err(err) => tracing::warn!(%err, "image illisible"),
        }
    }
    let framed = project.canvas().is_some();
    if framed {
        super::create_frame::settings(ui, project, lang);
    }
    match &mut project.bundle.scene.background {
        Background::Picture { .. } if framed => {}
        Background::Picture { focus, zoom } => {
            ui.add(egui::Slider::new(zoom, 1.0..=4.0).text(w::ZOOM.get(lang)));
            ui.add(
                egui::Slider::new(&mut focus[0], 0.0..=1.0)
                    .show_value(false)
                    .text(w::FOCUS_X.get(lang)),
            );
            ui.add(
                egui::Slider::new(&mut focus[1], 0.0..=1.0)
                    .show_value(false)
                    .text(w::FOCUS_Y.get(lang)),
            );
        }
        Background::Colors { top, bottom } => {
            for (color, name) in [(top, w::COLOR_TOP), (bottom, w::COLOR_BOTTOM)] {
                ui.horizontal(|ui| {
                    let mut rgb = scene::parse_hex(color).unwrap_or_default().map(byte);
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        *color = scene::hex(rgb.map(|c| f32::from(c) / 255.0));
                    }
                    ui.label(name.get(lang));
                });
            }
        }
        Background::World { id, settings } => {
            egui::ComboBox::from_id_salt("monde")
                .selected_text(stage::world(id).map_or("", |e| e.name.get(lang)))
                .show_ui(ui, |ui| {
                    for e in EFFECTS.iter().filter(|e| e.is_world()) {
                        if ui.selectable_label(e.id == id, e.name.get(lang)).clicked() && e.id != id
                        {
                            e.id.clone_into(id);
                            settings.clear();
                        }
                    }
                });
            if let Some(effect) = stage::world(id) {
                ui.add(egui::Label::new(RichText::new(effect.help.get(lang)).weak()).wrap());
                let params: Vec<_> = effect
                    .params
                    .iter()
                    .map(|p| (p, p.name.get(lang).to_owned()))
                    .collect();
                params_ui(ui, &params, settings, None, lang);
            }
        }
    }
    ui.add_space(12.0);

    ui.strong(w::KEYS.get(lang));
    ui.add(egui::Label::new(RichText::new(w::KEYS_HELP.get(lang)).weak()).wrap());
    let keys = &mut project.bundle.scene.keys;
    ui.horizontal_wrapped(|ui| {
        let mut remove = None;
        for (i, code) in keys.iter().enumerate() {
            let name = key_of(*code).map_or_else(|| format!("#{code}"), |k| k.name().to_owned());
            if ui.button(format!("{name}  ✖")).clicked() {
                remove = Some(i);
            }
        }
        if let Some(i) = remove {
            keys.remove(i);
        }
        if *waiting {
            ui.colored_label(ACCENT, w::KEY_WAIT.get(lang));
            let pressed = ui.input(|input| {
                input.events.iter().find_map(|e| match e {
                    egui::Event::Key {
                        key, pressed: true, ..
                    } => Some(*key),
                    _ => None,
                })
            });
            if let Some(key) = pressed {
                *waiting = false;
                if let Some(code) = code_of(key)
                    && !keys.contains(&code)
                {
                    keys.push(code);
                }
            }
        } else if keys.len() < MAX_KEYS && ui.button(w::KEY_ADD.get(lang)).clicked() {
            *waiting = true;
        }
    });
    ui.add_space(12.0);

    if has_picture {
        ui.strong(w::CREDIT.get(lang));
        let mut credit = project.bundle.scene.credit.clone().unwrap_or_default();
        egui::Grid::new("origine").num_columns(2).show(ui, |ui| {
            for (label, value) in [
                (w::SCENE_TITLE, &mut credit.title),
                (w::CREDIT_AUTHOR, &mut credit.author),
                (w::CREDIT_LICENSE, &mut credit.license),
                (w::CREDIT_SOURCE, &mut credit.source),
            ] {
                ui.label(label.get(lang));
                ui.add(egui::TextEdit::singleline(value).desired_width(200.0));
                ui.end_row();
            }
        });
        project.bundle.scene.credit = (credit != Credit::default()).then_some(credit);
    }
}

/// Réglages mis en avant, tous effets confondus (aussi dans « Réglages rapides »).
pub(super) fn user_ui(ui: &mut egui::Ui, scene: &mut Scene, lang: Language) {
    let none = scene.layers.iter().all(|l| l.pinned.is_empty());
    if none {
        ui.add(egui::Label::new(RichText::new(w::PIN_NONE.get(lang)).weak()).wrap());
        ui.add_space(6.0);
    }
    for i in 0..scene.layers.len() {
        let name = layer_name(&scene.layers[i], scene, lang);
        let params: Vec<_> = layer_params(&scene.layers[i], scene, lang)
            .into_iter()
            .filter(|(p, _)| scene.layers[i].pinned.iter().any(|id| id == p.id))
            .collect();
        let layer = &mut scene.layers[i];
        ui.push_id(i, |ui| {
            ui.checkbox(&mut layer.on, RichText::new(name).strong());
            if layer.on && !params.is_empty() {
                ui.indent("reglages", |ui| {
                    params_ui(ui, &params, &mut layer.settings, None, lang);
                });
            }
        });
    }
}

// --- touches ----------------------------------------------------------------------------

/// Touches proposées et leur code Windows.
const KEYS: [(egui::Key, u16); 42] = {
    use egui::Key as K;
    [
        (K::Space, 0x20),
        (K::Enter, 0x0D),
        (K::ArrowLeft, 0x25),
        (K::ArrowUp, 0x26),
        (K::ArrowRight, 0x27),
        (K::ArrowDown, 0x28),
        (K::Num0, 0x30),
        (K::Num1, 0x31),
        (K::Num2, 0x32),
        (K::Num3, 0x33),
        (K::Num4, 0x34),
        (K::Num5, 0x35),
        (K::Num6, 0x36),
        (K::Num7, 0x37),
        (K::Num8, 0x38),
        (K::Num9, 0x39),
        (K::A, 0x41),
        (K::B, 0x42),
        (K::C, 0x43),
        (K::D, 0x44),
        (K::E, 0x45),
        (K::F, 0x46),
        (K::G, 0x47),
        (K::H, 0x48),
        (K::I, 0x49),
        (K::J, 0x4A),
        (K::K, 0x4B),
        (K::L, 0x4C),
        (K::M, 0x4D),
        (K::N, 0x4E),
        (K::O, 0x4F),
        (K::P, 0x50),
        (K::Q, 0x51),
        (K::R, 0x52),
        (K::S, 0x53),
        (K::T, 0x54),
        (K::U, 0x55),
        (K::V, 0x56),
        (K::W, 0x57),
        (K::X, 0x58),
        (K::Y, 0x59),
        (K::Z, 0x5A),
    ]
};

pub(super) fn key_of(code: u16) -> Option<egui::Key> {
    KEYS.iter().find(|(_, c)| *c == code).map(|(k, _)| *k)
}

fn code_of(key: egui::Key) -> Option<u16> {
    KEYS.iter().find(|(k, _)| *k == key).map(|(_, c)| *c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_round_trips() {
        for (key, code) in KEYS {
            assert_eq!(key_of(code), Some(key));
            assert_eq!(code_of(key), Some(code));
        }
        assert_eq!(code_of(egui::Key::Escape), None);
    }

    /// Dessine chaque panneau avec chaque effet ouvert, dans les deux langues.
    #[test]
    fn every_effect_can_be_set_up() {
        let ctx = egui::Context::default();
        let bundle = wp_scene::sample::scene(320, 180).unwrap();
        for effect in EFFECTS {
            let mut st = CreateState::default();
            let mut project = Project::new(bundle.clone(), None);
            if effect.is_world() {
                project.bundle.scene.background = Background::World {
                    id: effect.id.into(),
                    settings: Settings::new(),
                };
            } else {
                project.add_effect(effect);
                assert_eq!(project.selected, Some(0), "{}", effect.id);
            }
            let before = project.bundle.scene.clone();
            st.project = Some(project);
            for side in [Side::Effects, Side::Zones, Side::Scene, Side::User] {
                st.side = side;
                for lang in [Language::Fr, Language::En] {
                    let _ = ctx.run(egui::RawInput::default(), |ctx| {
                        catalog_panel(ctx, &mut st, std::path::Path::new("absent"), lang);
                        side_panel(ctx, &mut st, lang);
                    });
                }
            }
            // Regarder ne change rien : sinon chaque ouverture enregistrerait la scène.
            assert_eq!(st.project.unwrap().bundle.scene, before, "{}", effect.id);
        }
    }

    #[test]
    fn dice_stays_between_bounds() {
        let mut state = 0;
        for _ in 0..1000 {
            assert!((0.0..1.0).contains(&dice(&mut state)));
        }
    }

    #[test]
    fn search_understands_names_and_words() {
        let rain = wp_scene::catalog::effect("rain").unwrap();
        assert!(matches(rain, "plu", Language::Fr));
        assert!(matches(rain, "rain", Language::Fr));
        assert!(!matches(rain, "neige", Language::Fr));
    }
}
