//! Format d'une scène, et mise au propre de tout ce qui vient d'un fichier ou d'une IA.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::catalog::{self, Effect, Kind, Param, Subject, Target};
use crate::custom::CustomEffect;

/// Version du format.
pub const FORMAT: u32 = 1;
/// Effets par scène, au plus.
pub const MAX_LAYERS: usize = 24;
/// Zones par scène, au plus.
pub const MAX_ZONES: usize = 24;
/// Points par zone, au plus.
pub const MAX_POINTS: usize = 8;
/// Effets sur mesure par scène, au plus.
pub const MAX_CUSTOM: usize = 6;
/// Touches qui déclenchent l'effet « ondes des touches ».
pub const MAX_KEYS: usize = 4;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scene {
    pub format: u32,
    pub title: String,
    pub background: Background,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<Zone>,
    pub layers: Vec<Layer>,
    /// Codes de touches Windows choisis par l'utilisateur (vide = clavier jamais lu).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<u16>,
    /// Effets sur mesure, contrôlés par [`crate::custom`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub custom: Vec<CustomEffect>,
    /// Auteur, licence et source de l'image.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit: Option<Credit>,
    /// Cadre pour lequel l'image est composée ; sans cadre, elle remplit chaque écran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<Canvas>,
}

/// Cadre d'une scène : une définition choisie, dans laquelle l'image se place librement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    /// Écran d'une autre forme : le remplir, quitte à couper les bords du cadre. Sinon le
    /// cadre est montré en entier.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fill: bool,
    /// Couleur (`#rrggbb`) là où il n'y a pas d'image ; sinon l'image elle-même, floue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub around: Option<String>,
}

/// Plus petit et plus grand côté d'un cadre.
pub const CANVAS_SIDES: std::ops::RangeInclusive<u32> = 64..=16_384;

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        let bounded = |side: u32| side.clamp(*CANVAS_SIDES.start(), *CANVAS_SIDES.end());
        Self {
            width: bounded(width),
            height: bounded(height),
            fill: false,
            around: None,
        }
    }

    #[allow(clippy::cast_precision_loss)]
    pub fn aspect(&self) -> f32 {
        self.width.max(1) as f32 / self.height.max(1) as f32
    }
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            format: FORMAT,
            title: String::new(),
            background: Background::default(),
            zones: Vec::new(),
            layers: Vec::new(),
            keys: Vec::new(),
            custom: Vec::new(),
            credit: None,
            canvas: None,
        }
    }
}

/// D'où vient l'image d'une scène.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Credit {
    pub title: String,
    pub author: String,
    pub license: String,
    pub source: String,
}

impl Credit {
    /// « Titre — Auteur (licence), source ».
    pub fn line(&self) -> String {
        let mut out = self.title.clone();
        if !self.author.is_empty() {
            if !out.is_empty() {
                out.push_str(" — ");
            }
            out.push_str(&self.author);
        }
        if !self.license.is_empty() {
            out.push_str(&format!(" ({})", self.license));
        }
        if !self.source.is_empty() {
            out.push_str(&format!(", {}", self.source));
        }
        out
    }
}

/// Le fond sur lequel jouent les effets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Background {
    /// Image rangée dans la scène. `focus` : point gardé au centre au recadrage (0..1).
    Picture {
        #[serde(default = "center")]
        focus: [f32; 2],
        #[serde(default = "one")]
        zoom: f32,
    },
    /// Dégradé de deux couleurs (`#rrggbb`), de haut en bas.
    Colors { top: String, bottom: String },
    /// Monde 3D du catalogue.
    World {
        id: String,
        #[serde(default)]
        settings: Settings,
    },
}

fn center() -> [f32; 2] {
    [0.5, 0.5]
}
fn one() -> f32 {
    1.0
}
fn yes() -> bool {
    true
}

impl Default for Background {
    fn default() -> Self {
        Self::Colors {
            top: "#101a33".into(),
            bottom: "#2b4a6f".into(),
        }
    }
}

/// Réglages d'un effet, par identifiant. Ce qui manque vaut la valeur du catalogue.
pub type Settings = BTreeMap<String, Value>;

/// Valeur d'un réglage : nombre, ou texte (couleur `#rrggbb`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Number(f32),
    Text(String),
}

/// Partie de l'image désignée par un nom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub id: String,
    pub name: String,
    pub subject: Subject,
    /// Points (yeux, lampes…) ; vide pour une surface, dont le dessin est dans le fichier.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<Point>,
    /// Trouvée par la détection, sans certitude : ne s'anime que si on le demande.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsure: bool,
}

impl Zone {
    pub fn is_points(&self) -> bool {
        !self.points.is_empty()
    }
}

/// Point repéré dans l'image, en part de l'image (0..1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    /// Rayon, en part de la **hauteur** de l'image.
    pub radius: f32,
    /// Hauteur / largeur (un œil est plus large que haut).
    #[serde(default = "one")]
    pub ratio: f32,
}

/// Ce qui peut commander l'opacité d'un effet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Signal {
    #[default]
    None,
    Volume,
    Bass,
    Mid,
    Treble,
    Beat,
    /// Vitesse de la souris.
    Mouse,
    /// Frappe d'une des touches choisies.
    Key,
}

impl Signal {
    pub const ALL: [Self; 8] = [
        Self::None,
        Self::Volume,
        Self::Bass,
        Self::Mid,
        Self::Treble,
        Self::Beat,
        Self::Mouse,
        Self::Key,
    ];

    pub fn label(self) -> catalog::Label {
        let (fr, en) = match self {
            Self::None => ("Toujours visible", "Always visible"),
            Self::Volume => ("Suit le volume", "Follows the volume"),
            Self::Bass => ("Suit les graves", "Follows the bass"),
            Self::Mid => ("Suit les médiums", "Follows the mids"),
            Self::Treble => ("Suit les aigus", "Follows the treble"),
            Self::Beat => ("Suit le rythme", "Follows the beat"),
            Self::Mouse => ("Suit la souris", "Follows the mouse"),
            Self::Key => ("Suit les touches", "Follows the keys"),
        };
        catalog::Label { fr, en }
    }

    pub fn is_sound(self) -> bool {
        matches!(
            self,
            Self::Volume | Self::Bass | Self::Mid | Self::Treble | Self::Beat
        )
    }
}

/// Un effet posé dans la scène.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    /// Identifiant du catalogue, ou `custom:<id>`.
    pub effect: String,
    #[serde(default = "yes")]
    pub on: bool,
    #[serde(default = "one")]
    pub opacity: f32,
    /// Zone visée ; aucune = tout l'écran (ou le centre, pour un effet à points).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    #[serde(default, skip_serializing_if = "Settings::is_empty")]
    pub settings: Settings,
    /// L'opacité suit ce signal…
    #[serde(default)]
    pub signal: Signal,
    /// … de cette part (0..1).
    #[serde(default = "one")]
    pub signal_share: f32,
    /// Réglages mis en avant (« réglages utilisateur »).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<String>,
}

impl Layer {
    pub fn new(effect: &str) -> Self {
        Self {
            effect: effect.to_owned(),
            on: true,
            opacity: 1.0,
            zone: None,
            settings: Settings::new(),
            signal: Signal::None,
            signal_share: 1.0,
            pinned: Vec::new(),
        }
    }

    #[must_use]
    pub fn with(mut self, id: &str, value: f32) -> Self {
        self.settings.insert(id.to_owned(), Value::Number(value));
        self
    }

    #[must_use]
    pub fn with_color(mut self, id: &str, color: &str) -> Self {
        self.settings
            .insert(id.to_owned(), Value::Text(color.to_owned()));
        self
    }

    #[must_use]
    pub fn on_zone(mut self, zone: &str) -> Self {
        self.zone = Some(zone.to_owned());
        self
    }

    /// Le connecteur du catalogue (aucun pour un effet sur mesure).
    pub fn entry(&self) -> Option<&'static Effect> {
        catalog::effect(&self.effect)
    }

    /// Identifiant de l'effet sur mesure.
    pub fn custom_id(&self) -> Option<&str> {
        self.effect.strip_prefix("custom:")
    }
}

/// Valeur d'un curseur ou d'une liste, bornée ; celle du catalogue si elle manque.
pub fn number(settings: &Settings, param: &Param) -> f32 {
    let given = match settings.get(param.id) {
        Some(Value::Number(n)) if n.is_finite() => Some(*n),
        _ => None,
    };
    match param.kind {
        Kind::Slider { min, max, default } => given.unwrap_or(default).clamp(min, max),
        #[allow(clippy::cast_precision_loss)]
        Kind::Choice { options, default } => given
            .unwrap_or(default as f32)
            .round()
            .clamp(0.0, (options.len() - 1) as f32),
        Kind::Color(_) => 0.0,
    }
}

/// Couleur d'un réglage ; celle du catalogue si elle manque.
pub fn color(settings: &Settings, param: &Param) -> [f32; 3] {
    let given = match settings.get(param.id) {
        Some(Value::Text(text)) => parse_hex(text),
        _ => None,
    };
    match param.kind {
        Kind::Color(default) => given.unwrap_or(default),
        _ => [0.0; 3],
    }
}

/// `#rrggbb` → rouge, vert, bleu (0..1).
pub fn parse_hex(text: &str) -> Option<[f32; 3]> {
    let digits = text.trim().strip_prefix('#')?;
    if digits.len() != 6 || !digits.is_ascii() {
        return None;
    }
    let part = |i: usize| {
        u8::from_str_radix(&digits[i..i + 2], 16)
            .ok()
            .map(|v| f32::from(v) / 255.0)
    };
    Some([part(0)?, part(2)?, part(4)?])
}

/// Rouge, vert, bleu (0..1) → `#rrggbb`.
pub fn hex(c: [f32; 3]) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(c[0]), byte(c[1]), byte(c[2]))
}

fn short(text: &str, max: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(max).collect()
}

/// Identifiant sûr : lettres, chiffres, `-` et `_`.
fn is_id(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 40
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

impl Scene {
    pub fn zone(&self, id: &str) -> Option<&Zone> {
        self.zones.iter().find(|z| z.id == id)
    }

    /// Zones de surface, dans l'ordre : leur rang est leur place dans la texture.
    pub fn areas(&self) -> impl Iterator<Item = &Zone> {
        self.zones.iter().filter(|z| !z.is_points())
    }

    /// Première zone qui convient à cet effet, du meilleur sujet au moins bon.
    pub fn best_zone(&self, effect: &Effect) -> Option<&Zone> {
        let points = matches!(effect.target, Target::Points(_));
        effect.target.subjects().iter().find_map(|s| {
            // Une zone libre ne se devine pas : à l'utilisateur de la choisir.
            if *s == Subject::Custom {
                return None;
            }
            self.zones
                .iter()
                .find(|z| z.subject == *s && z.is_points() == points)
        })
    }

    /// Identifiant de zone libre, d'après `base`.
    pub fn free_zone_id(&self, base: &str) -> String {
        (1..)
            .map(|n| {
                if n == 1 {
                    base.to_owned()
                } else {
                    format!("{base}-{n}")
                }
            })
            .find(|id| self.zone(id).is_none())
            .unwrap_or_else(|| base.to_owned())
    }

    pub fn world(&self) -> Option<(&'static Effect, &Settings)> {
        match &self.background {
            Background::World { id, settings } => catalog::effect(id)
                .filter(|e| e.is_world())
                .map(|e| (e, settings)),
            _ => None,
        }
    }

    fn active(&self) -> impl Iterator<Item = &Layer> {
        self.layers.iter().filter(|l| l.on)
    }

    /// La scène écoute-t-elle le son du PC ?
    pub fn needs_sound(&self) -> bool {
        self.active()
            .any(|l| l.signal.is_sound() || l.entry().is_some_and(Effect::needs_sound))
            || self.world().is_some_and(|(effect, settings)| {
                effect
                    .param("music")
                    .is_some_and(|p| number(settings, p) > 0.0)
            })
            || self.active().any(|l| {
                l.custom_id()
                    .and_then(|id| self.custom.iter().find(|c| c.id == id))
                    .is_some_and(CustomEffect::uses_sound)
            })
    }

    /// La scène suit-elle la souris ?
    pub fn needs_mouse(&self) -> bool {
        self.world().is_some()
            || self.active().any(|l| {
                l.signal == Signal::Mouse
                    || l.custom_id().is_some()
                    || l.entry().is_some_and(Effect::needs_mouse)
            })
    }

    /// Touches à surveiller : aucune tant qu'aucun effet allumé ne s'en sert.
    pub fn watched_keys(&self) -> &[u16] {
        let used = self
            .active()
            .any(|l| l.effect == "keywave" || l.signal == Signal::Key);
        if used { &self.keys } else { &[] }
    }

    /// Marge d'image nécessaire aux effets de mouvement.
    pub fn margin(&self) -> f32 {
        self.layers
            .iter()
            .filter(|l| l.on)
            .filter_map(|l| {
                let effect = l.entry()?;
                let strength = effect
                    .param("strength")
                    .map_or(1.0, |p| number(&l.settings, p));
                Some(effect.margin() * strength.max(1.0))
            })
            .sum::<f32>()
            .min(0.12)
    }

    /// Remet au propre une scène reçue (fichier, IA) : bornes, identifiants, références.
    /// Rien ne peut ensuite faire planter le rendu ni sortir de la scène.
    /// Renvoie ce qui a été écarté.
    pub fn clean(&mut self) -> Vec<String> {
        let mut dropped = Vec::new();
        self.format = FORMAT;
        self.title = short(&self.title, 120);
        if let Some(credit) = &mut self.credit {
            credit.title = short(&credit.title, 200);
            credit.author = short(&credit.author, 200);
            credit.license = short(&credit.license, 120);
            credit.source = short(&credit.source, 400);
        }
        if let Some(canvas) = &mut self.canvas {
            *canvas = Canvas {
                fill: canvas.fill,
                around: canvas.around.as_deref().and_then(parse_hex).map(hex),
                ..Canvas::new(canvas.width, canvas.height)
            };
        }
        match &mut self.background {
            Background::Picture { focus, zoom } => {
                // Dans un cadre, l'image peut être plus petite que lui et décalée.
                let (reach, zooms) = if self.canvas.is_some() {
                    (12.0, (crate::framing::ZOOM_MIN, crate::framing::ZOOM_MAX))
                } else {
                    (0.0, (1.0, 4.0))
                };
                for f in focus {
                    *f = finite(*f, 0.5).clamp(-reach, 1.0 + reach);
                }
                *zoom = finite(*zoom, 1.0).clamp(zooms.0, zooms.1);
            }
            Background::Colors { top, bottom } => {
                *top = parse_hex(top).map_or_else(|| "#101a33".into(), hex);
                *bottom = parse_hex(bottom).map_or_else(|| "#2b4a6f".into(), hex);
            }
            Background::World { id, settings } => {
                match catalog::effect(id).filter(|e| e.is_world()) {
                    Some(effect) => clean_settings(settings, effect.params),
                    None => {
                        dropped.push(short(id, 40));
                        self.background = Background::default();
                    }
                }
            }
        }
        self.keys.retain(|k| (0x08..=0xFE).contains(k));
        self.keys.dedup();
        self.keys.truncate(MAX_KEYS);

        let mut ids = std::collections::HashSet::new();
        self.zones.retain_mut(|z| {
            z.name = short(&z.name, 60);
            z.points
                .retain(|p| p.x.is_finite() && p.y.is_finite() && p.radius.is_finite());
            z.points.truncate(MAX_POINTS);
            for p in &mut z.points {
                p.x = p.x.clamp(0.0, 1.0);
                p.y = p.y.clamp(0.0, 1.0);
                p.radius = p.radius.clamp(0.002, 1.0);
                p.ratio = finite(p.ratio, 1.0).clamp(0.15, 4.0);
            }
            is_id(&z.id) && ids.insert(z.id.clone())
        });
        self.zones.truncate(MAX_ZONES);

        self.custom.truncate(MAX_CUSTOM);
        self.custom.retain_mut(|c| match c.check() {
            Ok(()) if is_id(&c.id) => true,
            Ok(()) => {
                dropped.push(short(&c.name, 40));
                false
            }
            Err(err) => {
                dropped.push(format!("{} : {err}", short(&c.name, 40)));
                false
            }
        });

        let customs: Vec<String> = self.custom.iter().map(|c| c.id.clone()).collect();
        let zones: Vec<(String, bool)> = self
            .zones
            .iter()
            .map(|z| (z.id.clone(), z.is_points()))
            .collect();
        self.layers.retain_mut(|layer| {
            layer.opacity = finite(layer.opacity, 1.0).clamp(0.0, 1.0);
            layer.signal_share = finite(layer.signal_share, 1.0).clamp(0.0, 1.0);
            let wants_points = match (layer.custom_id(), layer.entry()) {
                (Some(id), _) if customs.iter().any(|c| c == id) => {
                    clean_settings(&mut layer.settings, crate::custom::PARAMS);
                    layer
                        .pinned
                        .retain(|p| crate::custom::PARAMS.iter().any(|q| q.id == p));
                    false
                }
                (None, Some(effect)) if !effect.is_world() => {
                    clean_settings(&mut layer.settings, effect.params);
                    layer.pinned.retain(|p| effect.param(p).is_some());
                    matches!(effect.target, Target::Points(_))
                }
                _ => {
                    dropped.push(short(&layer.effect, 40));
                    return false;
                }
            };
            // Zone disparue, ou d'une autre nature : l'effet garde sa place, sans zone.
            if let Some(id) = &layer.zone
                && !zones.iter().any(|(z, p)| z == id && *p == wants_points)
            {
                layer.zone = None;
            }
            true
        });
        self.layers.truncate(MAX_LAYERS);
        dropped
    }
}

/// Garde les réglages connus, bornés.
fn clean_settings(settings: &mut Settings, params: &[Param]) {
    let mut clean = Settings::new();
    for p in params {
        if !settings.contains_key(p.id) {
            continue;
        }
        let value = match p.kind {
            Kind::Color(_) => Value::Text(hex(color(settings, p))),
            _ => Value::Number(number(settings, p)),
        };
        clean.insert(p.id.to_owned(), value);
    }
    *settings = clean;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip() {
        let mut scene = Scene {
            title: "Port sous la pluie".into(),
            background: Background::Picture {
                focus: [0.4, 0.5],
                zoom: 1.0,
            },
            zones: vec![Zone {
                id: "lampes".into(),
                name: "Lampes".into(),
                subject: Subject::Lamp,
                points: vec![Point {
                    x: 0.2,
                    y: 0.3,
                    radius: 0.01,
                    ratio: 1.0,
                }],
                unsure: false,
            }],
            layers: vec![
                Layer::new("rain").with("amount", 0.7),
                Layer::new("lamp")
                    .on_zone("lampes")
                    .with_color("tint", "#ffcc88"),
            ],
            ..Scene::default()
        };
        let text = serde_json::to_string_pretty(&scene).unwrap();
        let back: Scene = serde_json::from_str(&text).unwrap();
        assert_eq!(back, scene);
        assert!(scene.clean().is_empty());
        assert_eq!(back, scene);
    }

    #[test]
    fn hostile_scene_is_cleaned() {
        let mut scene: Scene = serde_json::from_str(
            r##"{
              "title": "x",
              "background": {"type": "world", "id": "../../secret"},
              "zones": [{"id": "../a", "name": "a", "subject": "sky"},
                        {"id": "ok", "name": "b", "subject": "sky"},
                        {"id": "ok", "name": "double", "subject": "sky"}],
              "layers": [
                {"effect": "rain", "zone": "absente", "opacity": 90,
                 "settings": {"amount": 1e30, "inconnu": 3, "wind": "texte"}},
                {"effect": "formater_le_disque"},
                {"effect": "nebula"},
                {"effect": "custom:absent"}],
              "keys": [1, 65, 65, 66, 67, 68, 69]
            }"##,
        )
        .unwrap();
        let dropped = scene.clean();
        assert_eq!(dropped.len(), 4, "{dropped:?}");
        assert_eq!(scene.background, Background::default());
        assert_eq!(scene.zones.len(), 1);
        assert_eq!(scene.layers.len(), 1);
        let rain = &scene.layers[0];
        assert_eq!((rain.opacity, &rain.zone), (1.0, &None));
        assert_eq!(rain.settings["amount"], Value::Number(1.0));
        assert_eq!(rain.settings["wind"], Value::Number(0.15));
        assert!(!rain.settings.contains_key("inconnu"));
        assert_eq!(scene.keys, [65, 66, 67, 68]);
    }

    #[test]
    fn the_frame_is_kept_and_bounded() {
        let mut scene: Scene = serde_json::from_str(
            r#"{"background": {"type": "picture", "focus": [-2.0, 1e9], "zoom": 0.4},
                "canvas": {"width": 1920, "height": 4000000, "around": "rouge"}}"#,
        )
        .unwrap();
        scene.clean();
        assert_eq!(scene.canvas, Some(Canvas::new(1920, 16_384)));
        let Background::Picture { focus, zoom } = scene.background else {
            panic!("image attendue");
        };
        assert_eq!((focus, zoom), ([-2.0, 13.0], 0.4));
        // Anciennes scènes : pas de cadre, bornes et fichier d'avant.
        scene.canvas = None;
        scene.clean();
        assert_eq!(
            scene.background,
            Background::Picture {
                focus: [0.0, 1.0],
                zoom: 1.0
            }
        );
        assert!(!serde_json::to_string(&scene).unwrap().contains("canvas"));
    }

    #[test]
    fn colors_are_parsed() {
        assert_eq!(hex(parse_hex("#ff8000").unwrap()), "#ff8000");
        for bad in ["ff8000", "#ff80", "#gg0000", "#é0000", ""] {
            assert!(parse_hex(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn keyboard_is_read_only_when_an_effect_uses_it() {
        let mut scene = Scene {
            keys: vec![65],
            layers: vec![Layer::new("rain")],
            ..Scene::default()
        };
        assert!(scene.watched_keys().is_empty());
        scene.layers.push(Layer::new("keywave"));
        assert_eq!(scene.watched_keys(), [65]);
        scene.layers[1].on = false;
        assert!(scene.watched_keys().is_empty());
    }

    #[test]
    fn sound_is_captured_only_when_needed() {
        let mut scene = Scene::default();
        scene.layers.push(Layer::new("rain"));
        assert!(!scene.needs_sound());
        scene.layers[0].signal = Signal::Bass;
        assert!(scene.needs_sound());
        scene.layers[0].on = false;
        assert!(!scene.needs_sound());
        scene.background = Background::World {
            id: "ocean".into(),
            settings: Settings::from([("music".into(), Value::Number(0.0))]),
        };
        assert!(!scene.needs_sound());
    }
}
