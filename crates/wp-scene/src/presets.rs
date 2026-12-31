//! Ambiances toutes prêtes, styles Calme / Naturel / Vif, et animation automatique d'une
//! image dont les zones sont connues.

use crate::catalog::{Effect, Kind, Label, SPEED, Subject, Target};
use crate::scene::{Background, Layer, Scene, Settings, Value};

const fn l(fr: &'static str, en: &'static str) -> Label {
    Label { fr, en }
}

/// Vivacité générale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    Calm,
    #[default]
    Natural,
    Lively,
}

impl Style {
    pub const ALL: [Self; 3] = [Self::Calm, Self::Natural, Self::Lively];

    pub fn label(self) -> Label {
        match self {
            Self::Calm => l("Calme", "Calm"),
            Self::Natural => l("Naturel", "Natural"),
            Self::Lively => l("Vif", "Lively"),
        }
    }

    /// (force et quantité, vitesse), par rapport aux valeurs conseillées.
    fn factors(self) -> (f32, f32) {
        match self {
            Self::Calm => (0.6, 0.65),
            Self::Natural => (1.0, 1.0),
            Self::Lively => (1.5, 1.4),
        }
    }

    /// Règle un effet selon ce style ; les couleurs et le reste ne changent pas.
    pub fn apply(self, layer: &mut Layer) {
        let Some(effect) = layer.entry() else { return };
        self.set(&mut layer.settings, effect);
    }

    fn set(self, settings: &mut Settings, effect: &Effect) {
        let (force, speed) = self.factors();
        for p in effect.params {
            let factor = match p.id {
                "strength" | "amount" | "waves" => force,
                SPEED => speed,
                _ => continue,
            };
            if let Kind::Slider { min, max, default } = p.kind {
                if self == Self::Natural {
                    settings.remove(p.id);
                } else {
                    settings.insert(
                        p.id.to_owned(),
                        Value::Number((default * factor).clamp(min, max)),
                    );
                }
            }
        }
    }

    pub fn apply_all(self, scene: &mut Scene) {
        for layer in &mut scene.layers {
            self.apply(layer);
        }
        if let Background::World { id, settings } = &mut scene.background
            && let Some(effect) = crate::catalog::effect(id)
        {
            self.set(settings, effect);
        }
    }
}

/// Pose un effet au bon endroit : sur la zone qui lui convient, si l'image en a une.
pub fn place(scene: &Scene, mut layer: Layer) -> Layer {
    if layer.zone.is_none()
        && let Some(effect) = layer.entry()
    {
        layer.zone = scene.best_zone(effect).map(|z| z.id.clone());
    }
    layer
}

/// L'effet a-t-il un sens sans zone ? (de l'eau partout, non ; de la pluie, oui)
pub fn works_everywhere(effect: &Effect) -> bool {
    match effect.target {
        Target::Screen => true,
        Target::Points(_) => false,
        Target::Area(subjects) => {
            subjects == [Subject::Custom]
                || matches!(
                    effect.id,
                    "birds"
                        | "stars"
                        | "meteors"
                        | "aurora"
                        | "rainbow"
                        | "lightning"
                        | "bubbles"
                        | "glass_rain"
                        | "relief"
                )
        }
    }
}

/// Une ambiance : des effets à ajouter en un clic.
#[derive(Debug, Clone, Copy)]
pub struct Mood {
    pub id: &'static str,
    pub name: Label,
    /// Mots des demandes écrites.
    pub words: &'static str,
    layers: fn() -> Vec<Layer>,
}

impl Mood {
    /// Effets de l'ambiance, posés sur la scène. Ceux qui demandent une zone absente sont
    /// laissés de côté.
    pub fn layers(&self, scene: &Scene) -> Vec<Layer> {
        (self.layers)()
            .into_iter()
            .map(|layer| place(scene, layer))
            .filter(|layer| layer.zone.is_some() || layer.entry().is_some_and(works_everywhere))
            .collect()
    }

    /// Ajoute l'ambiance ; un effet déjà présent est remplacé, pas doublé.
    pub fn add_to(&self, scene: &mut Scene) {
        for layer in self.layers(scene) {
            add(scene, layer);
        }
    }
}

/// Ajoute un effet, ou remplace celui du même type.
pub fn add(scene: &mut Scene, layer: Layer) {
    if let Some(old) = scene.layers.iter_mut().find(|l| l.effect == layer.effect) {
        *old = layer;
        return;
    }
    if scene.layers.len() >= crate::scene::MAX_LAYERS {
        return;
    }
    // La finition reste en dernier : elle s'applique à tout le reste.
    let finish = |l: &Layer| {
        l.entry()
            .is_some_and(|e| e.group == crate::catalog::Group::Finish)
    };
    let end = scene.layers.len();
    let at = if finish(&layer) {
        end
    } else {
        scene.layers.iter().position(finish).unwrap_or(end)
    };
    scene.layers.insert(at, layer);
}

pub static MOODS: &[Mood] = &[
    Mood {
        id: "storm",
        name: l("Soir d'orage", "Stormy evening"),
        words: "orage tempete storm",
        layers: || {
            vec![
                Layer::new("clouds").with("speed", 1.8),
                Layer::new("rain").with("amount", 0.75).with("wind", 0.45),
                Layer::new("lightning").with("rate", 0.4),
                Layer::new("water").with("strength", 1.5),
                Layer::new("foliage").with("strength", 1.6),
                Layer::new("lamp"),
                Layer::new("colors")
                    .with("light", 0.85)
                    .with("warmth", -0.35)
                    .with("contrast", 1.1),
            ]
        },
    },
    Mood {
        id: "winter",
        name: l("Hiver", "Winter"),
        words: "hiver hivernal noel winter christmas",
        layers: || {
            vec![
                Layer::new("snow").with("amount", 0.7),
                Layer::new("fog").with("strength", 0.45).with("height", 0.4),
                Layer::new("lamp"),
                Layer::new("smoke"),
                Layer::new("colors")
                    .with("warmth", -0.3)
                    .with("saturation", 0.9),
            ]
        },
    },
    Mood {
        id: "autumn",
        name: l("Automne", "Autumn"),
        words: "automne autumn fall",
        layers: || {
            vec![
                Layer::new("leaves"),
                Layer::new("foliage"),
                Layer::new("clouds").with("speed", 0.8),
                Layer::new("rays").with("strength", 0.6),
                Layer::new("colors")
                    .with("warmth", 0.35)
                    .with("saturation", 1.15),
            ]
        },
    },
    Mood {
        id: "spring",
        name: l("Printemps", "Spring"),
        words: "printemps spring",
        layers: || {
            vec![
                Layer::new("petals"),
                Layer::new("butterflies").with("amount", 0.3),
                Layer::new("foliage"),
                Layer::new("clouds").with("speed", 0.7),
                Layer::new("birds").with("amount", 0.3),
                Layer::new("water"),
            ]
        },
    },
    Mood {
        id: "fairy",
        name: l("Nuit féerique", "Fairy night"),
        words: "feerique feerie fee fairy enchanted",
        layers: || {
            vec![
                Layer::new("stars"),
                Layer::new("aurora").with("strength", 0.8),
                Layer::new("fireflies").with("amount", 0.7),
                Layer::new("dust").with("amount", 0.4),
                Layer::new("water").with("strength", 0.7),
                Layer::new("moon"),
                Layer::new("bloom"),
            ]
        },
    },
    Mood {
        id: "rainy_cafe",
        name: l("Vitre sous la pluie", "Rainy window"),
        words: "cosy cocooning cozy",
        layers: || {
            vec![
                Layer::new("glass_rain"),
                Layer::new("rain").with("amount", 0.35),
                Layer::new("lamp"),
                Layer::new("candle"),
                Layer::new("vignette"),
                Layer::new("colors")
                    .with("warmth", 0.15)
                    .with("light", 0.92),
            ]
        },
    },
    Mood {
        id: "campfire",
        name: l("Feu de camp", "Campfire"),
        words: "veillee campfire",
        layers: || {
            vec![
                Layer::new("fire"),
                Layer::new("sparks").with("amount", 0.45),
                Layer::new("heat").with("strength", 0.7),
                Layer::new("stars"),
                Layer::new("smoke"),
                Layer::new("vignette").with("strength", 0.55),
            ]
        },
    },
    Mood {
        id: "concert",
        name: l("Concert", "Concert"),
        words: "concert dj club electro",
        layers: || {
            let mut dust = Layer::new("dust").with("amount", 0.7);
            dust.signal = crate::scene::Signal::Treble;
            dust.signal_share = 0.8;
            vec![
                Layer::new("spectrum").with("height", 0.55),
                Layer::new("glow"),
                Layer::new("pulse"),
                dust,
                Layer::new("bloom"),
            ]
        },
    },
    Mood {
        id: "dream",
        name: l("Rêve", "Dream"),
        words: "reve reverie onirique dream dreamy",
        layers: || {
            vec![
                Layer::new("camera").with("strength", 0.8),
                Layer::new("fog")
                    .with("strength", 0.5)
                    .with_color("tint", "#e6dcf5"),
                Layer::new("dust"),
                Layer::new("feathers").with("amount", 0.25),
                Layer::new("bloom").with("strength", 1.0),
            ]
        },
    },
    Mood {
        id: "alive",
        name: l("Vivant à la souris", "Alive under the mouse"),
        words: "interactif interactive",
        layers: || {
            vec![
                Layer::new("relief"),
                Layer::new("ripple"),
                Layer::new("trail").with("strength", 0.8),
                Layer::new("gaze"),
            ]
        },
    },
];

/// Effet qui convient à chaque sujet détecté.
fn natural_effects(subject: Subject) -> &'static [&'static str] {
    match subject {
        Subject::Sky => &["clouds"],
        Subject::Water => &["water"],
        Subject::Foliage => &["foliage"],
        Subject::Fire => &["fire"],
        Subject::Windows => &["windows"],
        Subject::Hair => &["hair"],
        Subject::Clothes => &["cloth"],
        Subject::Candle => &["candle"],
        Subject::Lamp => &["lamp"],
        Subject::Moon => &["moon"],
        Subject::Eyes => &["blink", "gaze"],
        Subject::Face => &["head"],
        Subject::Chest => &["breath"],
        Subject::Chimney => &["smoke"],
        Subject::Person | Subject::Animal | Subject::Custom => &[],
    }
}

/// Anime l'image d'après ses zones : un effet par sujet reconnu. Les effets déjà posés ne
/// sont pas touchés. Renvoie les effets ajoutés.
pub fn animate(scene: &mut Scene, style: Style) -> Vec<&'static str> {
    let zones: Vec<String> = scene
        .zones
        .iter()
        .filter(|z| !z.unsure)
        .map(|z| z.id.clone())
        .collect();
    zones
        .iter()
        .flat_map(|id| animate_zone(scene, id, style))
        .collect()
}

/// Pose les effets naturels d'une zone, même incertaine : l'utilisateur l'a demandé.
pub fn animate_zone(scene: &mut Scene, id: &str, style: Style) -> Vec<&'static str> {
    let Some(zone) = scene.zones.iter_mut().find(|z| z.id == id) else {
        return Vec::new();
    };
    zone.unsure = false;
    let subject = zone.subject;
    let mut added = Vec::new();
    for effect in natural_effects(subject) {
        let there = scene
            .layers
            .iter()
            .any(|l| l.effect == *effect && l.zone.as_deref() == Some(id));
        if there || scene.layers.len() >= crate::scene::MAX_LAYERS {
            continue;
        }
        let mut layer = Layer::new(effect).on_zone(id);
        style.apply(&mut layer);
        scene.layers.push(layer);
        added.push(*effect);
    }
    added
}

/// Une zone de ce sujet a-t-elle un effet naturel ?
pub fn can_animate(subject: Subject) -> bool {
    !natural_effects(subject).is_empty()
}

/// Scène de départ sans image : un monde 3D et sa finition.
#[derive(Debug, Clone, Copy)]
pub struct Starter {
    pub world: &'static str,
    pub name: Label,
    layers: fn() -> Vec<Layer>,
}

impl Starter {
    pub fn scene(&self) -> Scene {
        Scene {
            title: self.name.fr.to_owned(),
            background: Background::World {
                id: self.world.to_owned(),
                settings: Settings::new(),
            },
            layers: (self.layers)(),
            ..Scene::default()
        }
    }
}

pub static STARTERS: &[Starter] = &[
    Starter {
        world: "ocean",
        name: l("Océan sous la lune", "Moonlit ocean"),
        layers: || {
            vec![
                Layer::new("meteors").with("amount", 0.25),
                Layer::new("vignette").with("strength", 0.35),
            ]
        },
    },
    Starter {
        world: "valley",
        name: l("Vallée néon", "Neon valley"),
        layers: || {
            vec![
                Layer::new("bloom"),
                Layer::new("screen").with("strength", 0.25),
            ]
        },
    },
    Starter {
        world: "city",
        name: l("Ville sous la pluie", "Rainy city"),
        layers: || {
            vec![
                Layer::new("rain").with("amount", 0.45),
                Layer::new("fog")
                    .with("strength", 0.35)
                    .with("height", 0.35),
            ]
        },
    },
    Starter {
        world: "space",
        name: l("Voyage spatial", "Space travel"),
        layers: || vec![Layer::new("bloom").with("strength", 0.8)],
    },
    Starter {
        world: "nebula",
        name: l("Encre fluide", "Fluid ink"),
        layers: || vec![Layer::new("dust").with("amount", 0.35)],
    },
    Starter {
        world: "tunnel",
        name: l("Tunnel sonore", "Sound tunnel"),
        layers: || vec![Layer::new("bloom"), Layer::new("pulse")],
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{Point, Zone};

    fn zone(id: &str, subject: Subject) -> Zone {
        Zone {
            id: id.into(),
            name: id.into(),
            subject,
            points: if subject.is_points() {
                vec![Point {
                    x: 0.5,
                    y: 0.5,
                    radius: 0.05,
                    ratio: 1.0,
                }]
            } else {
                vec![]
            },
            unsure: false,
        }
    }

    #[test]
    fn moods_and_starters_are_valid() {
        let all: Vec<Zone> = Subject::ALL
            .iter()
            .enumerate()
            .map(|(i, s)| zone(&format!("z{i}"), *s))
            .collect();
        for mood in MOODS {
            for zones in [vec![], all.clone()] {
                let mut scene = Scene {
                    zones,
                    ..Scene::default()
                };
                mood.add_to(&mut scene);
                assert!(!scene.layers.is_empty(), "{} vide", mood.id);
                let before = scene.clone();
                assert!(scene.clean().is_empty(), "{}", mood.id);
                assert_eq!(scene, before, "{} : réglage hors bornes", mood.id);
                crate::shader::Program::build(&scene).validate().unwrap();
            }
        }
        for starter in STARTERS {
            let mut scene = starter.scene();
            let before = scene.clone();
            assert!(scene.clean().is_empty());
            assert_eq!(scene, before, "{}", starter.world);
        }
    }

    #[test]
    fn a_mood_never_puts_water_on_a_dry_picture() {
        let mut scene = Scene::default();
        for mood in MOODS {
            mood.add_to(&mut scene);
        }
        for needy in [
            "water", "clouds", "fire", "lamp", "candle", "foliage", "gaze",
        ] {
            assert!(scene.layers.iter().all(|l| l.effect != needy), "{needy}");
        }
    }

    #[test]
    fn adding_twice_replaces() {
        let mut scene = Scene::default();
        add(&mut scene, Layer::new("vignette"));
        add(&mut scene, Layer::new("rain"));
        add(&mut scene, Layer::new("rain").with("amount", 0.9));
        let ids: Vec<_> = scene.layers.iter().map(|l| l.effect.as_str()).collect();
        assert_eq!(ids, ["rain", "vignette"]);
        assert_eq!(scene.layers[0].settings["amount"], Value::Number(0.9));
    }

    #[test]
    fn a_detected_picture_comes_alive() {
        let mut scene = Scene {
            zones: vec![
                zone("ciel", Subject::Sky),
                zone("yeux", Subject::Eyes),
                zone("mer", Subject::Water),
            ],
            ..Scene::default()
        };
        assert_eq!(
            animate(&mut scene, Style::Calm),
            ["clouds", "blink", "gaze", "water"]
        );
        assert_eq!(scene.layers[0].settings["strength"], Value::Number(0.6));
        assert!(animate(&mut scene, Style::Calm).is_empty());
    }
}
