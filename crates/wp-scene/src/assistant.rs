//! Dialogue avec une IA (Ollama, LM Studio, ou copier-coller vers ChatGPT, Gemini, Claude).
//!
//! L'IA ne reçoit que la liste des effets, le nom des zones et la demande : jamais l'image,
//! ni un chemin, ni une information sur le PC. Elle répond par des **données** (une liste
//! d'effets) et, si besoin, un effet sur mesure contrôlé par [`crate::custom`]. Tout le
//! reste de sa réponse est ignoré.

use std::fmt::Write as _;

use serde::Deserialize;

use crate::catalog::{EFFECTS, Kind, Target};
use crate::custom::CustomEffect;
use crate::scene::{Background, Layer, Scene};

/// Réponse attendue de l'IA.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Reply {
    message: String,
    title: Option<String>,
    background: Option<Background>,
    layers: Option<Vec<Layer>>,
    custom: Vec<CustomEffect>,
}

#[derive(Debug, thiserror::Error)]
pub enum ReplyError {
    #[error("la réponse ne contient pas de scène")]
    NoJson,
    #[error("scène illisible : {0}")]
    Json(#[from] serde_json::Error),
}

/// Ce que la réponse a changé.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    pub message: String,
    /// Éléments refusés, avec la raison.
    pub dropped: Vec<String>,
}

/// Texte à donner à l'IA.
pub fn prompt(scene: &Scene, request: &str, custom_allowed: bool) -> String {
    let mut out = String::from(
        "You design animated desktop wallpapers. Answer with ONE JSON object and nothing else.\n\
         Shape: {\"message\": string (short, in the user's language), \"title\": string, \"background\"?: object, \"layers\": [layer]",
    );
    if custom_allowed {
        out.push_str(", \"custom\"?: [custom]");
    }
    out.push_str(
        "}\nlayer: {\"effect\": id, \"zone\"?: zone id, \"opacity\"?: 0..1, \"settings\"?: {setting: number or \"#rrggbb\"}, \
         \"signal\"?: \"none|volume|bass|mid|treble|beat|mouse\", \"signal_share\"?: 0..1}\n\
         \"layers\" replaces the current list: return every layer to keep. Use 2 to 8 layers. Omit settings that stay at default.\n\n\
         Effects (setting min..max =default):\n",
    );
    for e in EFFECTS.iter().filter(|e| !e.is_world()) {
        let place = match e.target {
            Target::Screen => "",
            Target::Area(_) => " [area zone]",
            Target::Points(_) => " [points zone]",
        };
        let _ = writeln!(
            out,
            "- {}{place}: {} {}",
            e.id,
            e.help.en,
            settings(e.params)
        );
    }
    out.push_str("\n3D worlds, for \"background\": {\"type\":\"world\",\"id\":id,\"settings\":{}} when there is no picture:\n");
    for e in EFFECTS.iter().filter(|e| e.is_world()) {
        let _ = writeln!(out, "- {}: {} {}", e.id, e.help.en, settings(e.params));
    }
    if custom_allowed {
        out.push_str(
            "\nIf and only if no effect fits, add one custom effect and use it as layer \"custom:<id>\" with settings a, b, c, d (0..1) and tint.\n\
             custom: {\"id\": letters-and-digits, \"name\": string, \"sliders\": [names of a, b, c, d], \"code\": WGSL}\n\
             The code must define: fn effect(c: Ctx, uv: vec2f, col: vec3f, v: vec4f, tint: vec3f) -> vec3f\n\
             c.s = screen position 0..1 (y down), c.q = same with x scaled by the aspect ratio, c.t = seconds, col = current color, v = sliders.\n\
             Helpers: hash(vec2f)->vec4f, n1(vec2f)->f32 noise, fbm(vec2f)->f32, pic(uv)->vec3f, screen_add(col, light)->vec3f, rot(v, a), band(x)->f32 spectrum,\n\
             env.sound (volume, bass, mid, treble), env.beat.x, env.mouse.xy, aspect().\n\
             Rules: only `for (var i = 0; i < N; i++)` loops with N <= 96; no textures, no bindings, no while/loop, no fast full-screen flashing.\n",
        );
    }
    out.push_str("\nCurrent scene:\n");
    let background = match &scene.background {
        Background::Picture { .. } => {
            "a picture chosen by the user (keep it: do not send \"background\")".to_owned()
        }
        Background::Colors { .. } => "a plain gradient".to_owned(),
        Background::World { id, .. } => format!("3D world {id}"),
    };
    let _ = writeln!(out, "background: {background}");
    for z in &scene.zones {
        let _ = writeln!(
            out,
            "zone {} = {} ({})",
            z.id,
            z.subject.label().en,
            if z.is_points() { "points" } else { "area" }
        );
    }
    let layers = serde_json::to_string(&scene.layers).unwrap_or_default();
    let _ = writeln!(out, "layers: {layers}\n\nUser request: {}", request.trim());
    out
}

fn settings(params: &[crate::catalog::Param]) -> String {
    let list: Vec<String> = params
        .iter()
        .map(|p| match p.kind {
            Kind::Slider { min, max, default } => format!("{} {min}..{max} ={default}", p.id),
            Kind::Color(c) => format!("{} color ={}", p.id, crate::scene::hex(c)),
            Kind::Choice { options, .. } => format!(
                "{} {}",
                p.id,
                options
                    .iter()
                    .enumerate()
                    .map(|(i, o)| format!("{i}={}", o.en))
                    .collect::<Vec<_>>()
                    .join("/")
            ),
        })
        .collect();
    format!("({})", list.join("; "))
}

/// Premier objet JSON complet du texte (les IA l'entourent souvent de phrases ou de ```).
fn extract(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let (mut depth, mut quoted, mut escaped) = (0i32, false, false);
    for (i, c) in text[start..].char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '{' if !quoted => depth += 1,
            '}' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[start..=start + i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Applique la réponse d'une IA. En cas d'erreur, la scène n'est pas touchée.
pub fn apply(scene: &mut Scene, reply: &str, custom_allowed: bool) -> Result<Applied, ReplyError> {
    let reply: Reply = serde_json::from_str(extract(reply).ok_or(ReplyError::NoJson)?)?;
    if reply.layers.is_none() && reply.background.is_none() {
        return Err(ReplyError::NoJson);
    }
    let mut next = scene.clone();
    // Une image choisie par l'utilisateur n'est jamais remplacée par l'IA.
    if let Some(background) = reply.background
        && !matches!(scene.background, Background::Picture { .. })
        && !matches!(background, Background::Picture { .. })
    {
        next.background = background;
    }
    if let Some(title) = reply.title.filter(|t| !t.trim().is_empty())
        && next.title.is_empty()
    {
        next.title = title;
    }
    let mut dropped = Vec::new();
    if custom_allowed {
        for custom in reply.custom {
            next.custom.retain(|c| c.id != custom.id);
            next.custom.insert(0, custom);
        }
    } else if !reply.custom.is_empty() {
        dropped.push("effet sur mesure (option désactivée)".to_owned());
    }
    if let Some(layers) = reply.layers {
        next.layers = layers;
    }
    dropped.extend(next.clean());
    // Effets sur mesure qui ne servent plus.
    let used: Vec<String> = next
        .layers
        .iter()
        .filter_map(|l| l.custom_id().map(str::to_owned))
        .collect();
    next.custom.retain(|c| used.contains(&c.id));
    // Un effet qui a besoin d'une zone va sur celle qui lui convient.
    next.layers = next
        .layers
        .iter()
        .map(|l| crate::presets::place(&next, l.clone()))
        .collect();
    *scene = next;
    Ok(Applied {
        message: reply
            .message
            .chars()
            .filter(|c| !c.is_control())
            .take(400)
            .collect(),
        dropped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Subject;
    use crate::scene::{Value, Zone};

    fn picture() -> Scene {
        Scene {
            background: Background::Picture {
                focus: [0.5; 2],
                zoom: 1.0,
            },
            zones: vec![Zone {
                id: "ciel".into(),
                name: "Ciel".into(),
                subject: Subject::Sky,
                points: vec![],
                unsure: false,
            }],
            ..Scene::default()
        }
    }

    #[test]
    fn a_chatty_answer_is_understood() {
        let mut s = picture();
        let reply = "Voici ta scène :\n```json\n{\"message\": \"Neige { douce }\", \"layers\": [\
            {\"effect\": \"snow\", \"settings\": {\"amount\": 0.3}}, {\"effect\": \"clouds\"}]}\n```\nBonne soirée !";
        let applied = apply(&mut s, reply, false).unwrap();
        assert_eq!(applied.message, "Neige { douce }");
        assert_eq!(s.layers.len(), 2);
        assert_eq!(s.layers[0].settings["amount"], Value::Number(0.3));
        assert_eq!(s.layers[1].zone.as_deref(), Some("ciel"));
    }

    #[test]
    fn a_hostile_answer_does_no_harm() {
        let mut s = picture();
        let reply = r##"{"layers": [
              {"effect": "run_program", "settings": {"path": "calc.exe"}},
              {"effect": "rain", "zone": "C:/Windows", "settings": {"amount": 99, "url": "http://x"}},
              {"effect": "custom:vol"}],
            "background": {"type": "picture"},
            "custom": [{"id": "vol", "name": "vol", "code": "fn effect(c: Ctx, uv: vec2f, col: vec3f, v: vec4f, tint: vec3f) -> vec3f { while (true) {} return col; }"}],
            "keys": [65, 66], "files": ["C:/secret"]}"##;
        let applied = apply(&mut s, reply, true).unwrap();
        assert_eq!(s.layers.len(), 1);
        assert_eq!(s.layers[0].settings["amount"], Value::Number(1.0));
        assert_eq!(s.layers[0].zone, None);
        assert!(s.custom.is_empty() && s.keys.is_empty());
        assert_eq!(applied.dropped.len(), 3, "{:?}", applied.dropped);
    }

    #[test]
    fn a_bad_answer_leaves_the_scene_alone() {
        for bad in [
            "",
            "désolé",
            "{\"message\": \"non\"}",
            "{\"layers\": 3}",
            "{\"layers\": [",
        ] {
            let mut s = picture();
            s.layers.push(Layer::new("rain"));
            let before = s.clone();
            assert!(apply(&mut s, bad, true).is_err(), "{bad}");
            assert_eq!(s, before);
        }
    }

    #[test]
    fn a_valid_custom_effect_is_kept() {
        let mut s = picture();
        let reply = r##"{"layers": [{"effect": "custom:halo", "settings": {"a": 0.8, "tint": "#ff0000"}}],
            "custom": [{"id": "halo", "name": "Halo", "sliders": ["Force"],
              "code": "fn effect(c: Ctx, uv: vec2f, col: vec3f, v: vec4f, tint: vec3f) -> vec3f { return screen_add(col, tint * v.x * exp(-length(c.s - 0.5) * 6.0)); }"}]}"##;
        assert!(apply(&mut s, reply, true).unwrap().dropped.is_empty());
        assert_eq!((s.layers.len(), s.custom.len()), (1, 1));
        let mut s = picture();
        assert!(!apply(&mut s, reply, false).unwrap().dropped.is_empty());
        assert!(s.custom.is_empty());
    }

    #[test]
    fn the_prompt_reveals_nothing_private() {
        let mut s = picture();
        s.title = "Photo de famille à Lyon".into();
        s.credit = Some(crate::scene::Credit {
            source: "D:/privé/photo.jpg".into(),
            ..Default::default()
        });
        let text = prompt(&s, "de la neige", true);
        assert!(!text.contains("Lyon") && !text.contains("photo.jpg"));
        assert!(text.contains("zone ciel = Sky"));
        for e in EFFECTS {
            assert!(text.contains(e.id));
        }
    }
}
