//! Assemble le programme graphique d'une scène : la partie commune, les effets utilisés,
//! puis l'enchaînement des couches.
//!
//! Les réglages passent par des uniformes : bouger un curseur, allumer ou éteindre un
//! effet ne recompile rien. Seul un changement de **structure** ([`Program::key`]) le
//! demande.

use std::fmt::Write as _;

use crate::catalog::{Effect, Kind, Param, SPEED, Target};
use crate::custom::CustomEffect;
use crate::scene::{Background, MAX_POINTS, Scene};

const COMMON: &str = include_str!("shaders/commun.wgsl");
const PARTS: [&str; 8] = [
    include_str!("shaders/decor.wgsl"),
    include_str!("shaders/particules.wgsl"),
    include_str!("shaders/ciel.wgsl"),
    include_str!("shaders/personnage.wgsl"),
    include_str!("shaders/son.wgsl"),
    include_str!("shaders/interaction.wgsl"),
    include_str!("shaders/finition.wgsl"),
    include_str!("shaders/mondes.wgsl"),
];
/// Zones par bande de la texture des zones (rouge, vert, bleu).
pub const AREAS_PER_TILE: usize = 3;

/// Code d'un effet du catalogue.
fn snippet(id: &str) -> Option<&'static str> {
    PARTS.iter().find_map(|part| {
        part.split("//# ").skip(1).find_map(|block| {
            let (name, code) = block.split_once('\n')?;
            (name.trim() == id).then_some(code)
        })
    })
}

/// Place des valeurs d'une couche dans les uniformes (en `vec4`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slots {
    /// (opacité, horloge, rang de la zone, nombre de points).
    pub header: usize,
    /// Nombres : (réglage, place, composante).
    pub numbers: Vec<(&'static str, usize, usize)>,
    pub colors: Vec<(&'static str, usize)>,
    /// Premier des [`MAX_POINTS`] points.
    pub points: Option<usize>,
}

/// Programme assemblé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Change si le shader doit être recompilé.
    pub key: String,
    pub source: String,
    /// Une entrée par couche de la scène, dans l'ordre.
    pub layers: Vec<Slots>,
    pub world: Option<Slots>,
    /// Taille du tableau de réglages (en `vec4`).
    pub params: usize,
}

struct Allocator(usize);

impl Allocator {
    fn slots(&mut self, params: &'static [Param], points: bool) -> Slots {
        let header = self.0;
        self.0 += 1;
        let mut numbers = Vec::new();
        let mut colors = Vec::new();
        for p in params.iter().filter(|p| p.id != SPEED) {
            match p.kind {
                Kind::Color(_) => {}
                _ => numbers.push((p.id, self.0 + numbers.len() / 4, numbers.len() % 4)),
            }
        }
        self.0 += numbers.len().div_ceil(4);
        for p in params {
            if matches!(p.kind, Kind::Color(_)) {
                colors.push((p.id, self.0));
                self.0 += 1;
            }
        }
        let points = points.then(|| {
            let first = self.0;
            self.0 += MAX_POINTS;
            first
        });
        Slots {
            header,
            numbers,
            colors,
            points,
        }
    }
}

/// Arguments des réglages, dans l'ordre du catalogue.
fn arguments(effect: &Effect, slots: &Slots) -> String {
    let mut out = String::new();
    // La vitesse n'y est pas : elle est déjà dans l'horloge de la couche.
    for p in effect.params {
        if let Some((_, slot, part)) = slots.numbers.iter().find(|(id, _, _)| *id == p.id) {
            let _ = write!(out, ", env.p[{slot}].{}", ["x", "y", "z", "w"][*part]);
        } else if let Some((_, slot)) = slots.colors.iter().find(|(id, _)| *id == p.id) {
            let _ = write!(out, ", env.p[{slot}].rgb");
        }
    }
    out
}

/// Bloc d'une couche : `kind` vaut `warp` ou `color`.
fn call(effect: &Effect, slots: &Slots, kind: &str) -> String {
    let h = slots.header;
    let args = arguments(effect, slots);
    let id = effect.id;
    let (before, target, after) = match (effect.target, slots.points) {
        (Target::Points(_), Some(first)) => (
            format!("for (var i = 0; i < i32(env.p[{h}].w); i++) {{ let at = env.p[{first} + i]; "),
            ", at",
            " }",
        ),
        (Target::Area(_), _) => (format!("let m = i32(env.p[{h}].z); "), ", m", ""),
        _ => (String::new(), "", ""),
    };
    let body = if kind == "warp" {
        format!("d += env.p[{h}].x * {id}_warp(c, uv{target}{args});")
    } else {
        format!("o = {id}_color(c, uv, o{target}{args});")
    };
    let mix = if kind == "warp" {
        String::new()
    } else {
        format!(" col = mix(col, o, env.p[{h}].x);")
    };
    let start = if kind == "warp" { "" } else { "var o = col; " };
    format!(
        "    if env.p[{h}].x > 0.002 {{ let c = Ctx(s, q, uv, env.p[{h}].y); {start}{before}{body}{after}{mix} }}\n"
    )
}

impl Program {
    /// Assemble le programme de `scene` (supposée passée par [`Scene::clean`]).
    pub fn build(scene: &Scene) -> Self {
        let mut alloc = Allocator(0);
        let mut key = String::new();
        let mut used: Vec<&'static str> = Vec::new();
        let mut customs: Vec<&CustomEffect> = Vec::new();
        let mut layers = Vec::with_capacity(scene.layers.len());
        let (mut warps, mut colors) = (String::new(), String::new());

        for layer in &scene.layers {
            let _ = write!(key, "{};", layer.effect);
            if let Some(custom) = layer
                .custom_id()
                .and_then(|id| scene.custom.iter().find(|c| c.id == id))
            {
                let slots = alloc.slots(crate::custom::PARAMS, false);
                let rank = scene
                    .custom
                    .iter()
                    .position(|c| c.id == custom.id)
                    .unwrap_or(0);
                if !customs.iter().any(|c| c.id == custom.id) {
                    customs.push(custom);
                    let _ = write!(key, "{};", custom.code);
                }
                let h = slots.header;
                let first = slots.numbers.first().map_or(0, |n| n.1);
                let tint = slots.colors.first().map_or(0, |c| c.1);
                let _ = writeln!(
                    colors,
                    "    if env.p[{h}].x > 0.002 {{ let c = Ctx(s, q, uv, env.p[{h}].y); let z = zone(i32(env.p[{h}].z), uv); let o = x{rank}_effect(c, uv, col, env.p[{first}], env.p[{tint}].rgb); col = mix(col, clamp(o, vec3f(0.0), vec3f(4.0)), env.p[{h}].x * z); }}"
                );
                layers.push(slots);
                continue;
            }
            let Some(effect) = layer.entry() else {
                layers.push(alloc.slots(&[], false));
                continue;
            };
            let slots = alloc.slots(effect.params, matches!(effect.target, Target::Points(_)));
            if !used.contains(&effect.id) {
                used.push(effect.id);
            }
            if effect.warp {
                warps.push_str(&call(effect, &slots, "warp"));
            }
            if effect.color {
                colors.push_str(&call(effect, &slots, "color"));
            }
            layers.push(slots);
        }

        let mut world_main = String::new();
        let world = scene.world().map(|(effect, _)| {
            let slots = alloc.slots(effect.params, false);
            used.push(effect.id);
            let _ = write!(key, "monde={};", effect.id);
            let h = slots.header;
            let _ = write!(
                world_main,
                "\n@fragment\nfn fs_world(in: VertexOut) -> @location(0) vec4f {{\n    let s = in.s;\n    let c = Ctx(s, vec2f(s.x * aspect(), s.y), s, env.p[{h}].y);\n    return vec4f(clamp({}_world(c{}), vec3f(0.0), vec3f(1.0)), 1.0);\n}}\n",
                effect.id,
                arguments(effect, &slots)
            );
            slots
        });
        if matches!(scene.background, Background::World { .. }) && world.is_none() {
            key.push_str("monde=;");
        }

        let tiles = scene.areas().count().div_ceil(AREAS_PER_TILE).max(1);
        let params = alloc.0.max(1);
        let _ = write!(key, "zones={tiles};");
        let mut source = format!("const MASK_TILES = {tiles}.0;\nconst PARAM_SLOTS = {params};\n");
        source.push_str(COMMON);
        for id in &used {
            source.push_str(snippet(id).unwrap_or_default());
        }
        for custom in customs {
            let rank = scene
                .custom
                .iter()
                .position(|c| c.id == custom.id)
                .unwrap_or(0);
            source.push_str(&custom.prefixed(&format!("x{rank}_")));
        }
        let _ = write!(
            source,
            "\n@fragment\nfn fs_main(in: VertexOut) -> @location(0) vec4f {{\n    let s = in.s;\n    let q = vec2f(s.x * aspect(), s.y);\n    var uv = s * env.view.xy + env.view.zw;\n    var d = vec2f(0.0);\n{warps}    uv += d;\n    var col = pic(uv);\n{colors}    // Grain d'un demi-niveau : pas de bandes dans les dégradés.\n    col += (hash(in.position.xy).x - 0.5) / 255.0;\n    return vec4f(clamp(col * env.time.z, vec3f(0.0), vec3f(1.0)), 1.0);\n}}\n{world_main}"
        );
        Self {
            key,
            source,
            layers,
            world,
            params,
        }
    }

    /// Vérifie le programme sans carte graphique (syntaxe et types).
    pub fn validate(&self) -> Result<(), String> {
        validate(&self.source)
    }
}

/// Vérifie un shader WGSL avec le compilateur de `wgpu`.
pub fn validate(source: &str) -> Result<(), String> {
    let module = naga::front::wgsl::parse_str(source).map_err(|e| e.emit_to_string(source))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .map(|_| ())
    .map_err(|e| e.emit_to_string(source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::EFFECTS;
    use crate::scene::{Layer, Settings};

    #[test]
    fn every_effect_compiles_alone() {
        for e in EFFECTS {
            assert!(snippet(e.id).is_some(), "{} sans shader", e.id);
            let mut scene = Scene::default();
            if e.is_world() {
                scene.background = Background::World {
                    id: e.id.into(),
                    settings: Settings::new(),
                };
            } else {
                scene.layers.push(Layer::new(e.id));
            }
            if let Err(err) = Program::build(&scene).validate() {
                panic!("{} :\n{err}", e.id);
            }
        }
    }

    #[test]
    fn every_snippet_is_in_the_catalog() {
        for part in PARTS {
            for block in part.split("//# ").skip(1) {
                let name = block.lines().next().unwrap_or_default().trim();
                assert!(
                    crate::catalog::effect(name).is_some(),
                    "{name} hors catalogue"
                );
            }
        }
    }

    #[test]
    fn all_effects_work_together() {
        for chunk in EFFECTS.chunks(crate::scene::MAX_LAYERS) {
            let scene = Scene {
                layers: chunk
                    .iter()
                    .filter(|e| !e.is_world())
                    .map(|e| Layer::new(e.id))
                    .collect(),
                ..Scene::default()
            };
            Program::build(&scene).validate().unwrap();
        }
    }

    #[test]
    fn a_slider_never_recompiles() {
        let mut scene = Scene {
            layers: vec![Layer::new("rain"), Layer::new("fog")],
            ..Scene::default()
        };
        let before = Program::build(&scene);
        scene.layers[0] = scene.layers[0].clone().with("amount", 0.9);
        scene.layers[1].on = false;
        scene.layers[1].opacity = 0.2;
        assert_eq!(Program::build(&scene), before);
        scene.layers.swap(0, 1);
        assert_ne!(Program::build(&scene).key, before.key);
    }
}
