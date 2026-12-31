//! Demandes écrites (« pluie légère et lucioles vertes, enlève la brume ») : des mots-clés
//! en français et en anglais, sans modèle d'IA ni connexion.

use crate::catalog::{EFFECTS, Effect, Kind, SPEED};
use crate::presets::{self, MOODS, Style};
use crate::scene::{Background, Layer, Scene, Settings, Value};

/// Ce qui a été compris et fait.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Effets ajoutés ou réglés (identifiants).
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// Ambiances appliquées.
    pub moods: Vec<String>,
    /// Effets demandés qui attendent une zone (à peindre ou à détecter).
    pub need_zone: Vec<String>,
    /// Mots non reconnus.
    pub unknown: Vec<String>,
}

impl Outcome {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.moods.is_empty()
    }
}

/// Minuscules, sans accents ni ponctuation.
fn plain(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .flat_map(|c| {
            let s: &str = match c {
                'à' | 'â' | 'ä' | 'á' => "a",
                'é' | 'è' | 'ê' | 'ë' => "e",
                'î' | 'ï' => "i",
                'ô' | 'ö' => "o",
                'ù' | 'û' | 'ü' => "u",
                'ç' => "c",
                'œ' => "oe",
                'æ' => "ae",
                '\'' | '’' | '-' => " ",
                c if c.is_alphanumeric() => return vec![c],
                ',' | ';' | '.' | '\n' | '+' | '!' | '?' | ':' => " , ",
                _ => " ",
            };
            s.chars().collect()
        })
        .collect()
}

/// Mots qui terminent un groupe : ce qui suit concerne un autre effet.
const BREAKS: [&str; 12] = [
    ",", "et", "and", "avec", "with", "puis", "then", "ensuite", "mais", "but", "ainsi", "plus",
];
const REMOVE: [&str; 18] = [
    "sans",
    "enleve",
    "enlever",
    "enlevez",
    "retire",
    "retirer",
    "supprime",
    "supprimer",
    "ote",
    "arrete",
    "coupe",
    "without",
    "remove",
    "no",
    "delete",
    "stop",
    "pas",
    "aucun",
];
/// Mots de liaison, ignorés.
const SMALL: [&str; 70] = [
    "le",
    "la",
    "les",
    "l",
    "un",
    "une",
    "des",
    "du",
    "de",
    "d",
    "au",
    "aux",
    "a",
    "dans",
    "sur",
    "sous",
    "en",
    "qui",
    "que",
    "ajoute",
    "ajouter",
    "ajoutez",
    "mets",
    "met",
    "mettre",
    "fais",
    "faire",
    "fait",
    "je",
    "j",
    "veux",
    "voudrais",
    "aimerais",
    "avoir",
    "il",
    "y",
    "ait",
    "moi",
    "s",
    "te",
    "plait",
    "stp",
    "the",
    "an",
    "of",
    "in",
    "on",
    "add",
    "make",
    "put",
    "i",
    "want",
    "would",
    "like",
    "please",
    "some",
    "it",
    "effet",
    "effets",
    "effect",
    "ambiance",
    "mood",
    "scene",
    "image",
    "fond",
    "background",
    "comme",
    "style",
    "toute",
    "tout",
];

/// Règle demandée par un mot.
#[derive(Clone, Copy)]
enum Word {
    /// Multiplie la force ou la quantité.
    Force(f32),
    Speed(f32),
    Size(f32),
    Color(&'static str),
    Style(Style),
}

fn word(w: &str) -> Option<Word> {
    use Word::{Color, Force, Size, Speed};
    Some(match w {
        "leger" | "legere" | "legers" | "legeres" | "peu" | "doux" | "douce" | "douces"
        | "doucement" | "fin" | "fine" | "fines" | "discret" | "discrete" | "light" | "soft"
        | "gentle" | "few" | "slight" | "faible" | "petit" | "petite" | "subtle" => Force(0.5),
        "fort" | "forte" | "forts" | "fortes" | "beaucoup" | "intense" | "intenses" | "heavy"
        | "strong" | "lots" | "many" | "dense" | "grosse" | "gros" | "battante" => Force(1.6),
        "enorme" | "enormement" | "violent" | "violente" | "huge" | "extreme" | "maximum"
        | "max" => Force(2.4),
        "lent" | "lente" | "lents" | "lentes" | "lentement" | "slow" | "slowly" => Speed(0.5),
        "rapide" | "rapides" | "vite" | "rapidement" | "fast" | "quick" => Speed(1.9),
        "geant" | "geants" | "geante" | "geantes" | "grand" | "grands" | "grande" | "grandes"
        | "big" | "large" | "giant" => Size(1.7),
        "minuscule" | "minuscules" | "petits" | "petites" | "tiny" | "small" => Size(0.6),
        "rouge" | "rouges" | "red" => Color("#ff4433"),
        "orange" | "oranges" | "orangee" => Color("#ff8c26"),
        "jaune" | "jaunes" | "yellow" => Color("#ffe14d"),
        "dore" | "doree" | "dores" | "dorees" | "or" | "gold" | "golden" => Color("#ffcf66"),
        "vert" | "verte" | "verts" | "vertes" | "green" => Color("#59e66b"),
        "bleu" | "bleue" | "bleus" | "bleues" | "blue" => Color("#4da6ff"),
        "cyan" | "turquoise" | "turquoises" => Color("#40e6e0"),
        "violet" | "violette" | "violets" | "violettes" | "mauve" | "mauves" | "purple" => {
            Color("#a366ff")
        }
        "rose" | "roses" | "pink" => Color("#ff80bf"),
        "blanc" | "blanche" | "blancs" | "blanches" | "white" => Color("#ffffff"),
        "noir" | "noire" | "noirs" | "noires" | "black" => Color("#14141a"),
        "calme" | "calm" | "paisible" | "peaceful" => Word::Style(Style::Calm),
        "naturel" | "natural" => Word::Style(Style::Natural),
        "vif" | "vive" | "dynamique" | "anime" | "lively" | "energetic" => {
            Word::Style(Style::Lively)
        }
        _ => return None,
    })
}

/// Écart entre deux mots (fautes de frappe).
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = last + usize::from(x != y);
            last = row[j + 1];
            row[j + 1] = cost.min(last + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

fn matches(words: &str, w: &str, typos: bool) -> bool {
    words.split(' ').any(|k| {
        k == w
            || (typos
                && w.len() >= 5
                && k.len() >= 5
                && k.as_bytes()[0] == w.as_bytes()[0]
                && distance(k, w) == 1)
    })
}

/// Effet désigné par un mot. Sans image, les mondes 3D passent d'abord.
fn find(scene: &Scene, w: &str) -> Option<&'static Effect> {
    let has_picture = matches!(scene.background, Background::Picture { .. });
    for typos in [false, true] {
        let mut found = EFFECTS.iter().filter(|e| matches(e.words, w, typos));
        let candidates: Vec<&Effect> = found.by_ref().collect();
        let pick = if has_picture {
            candidates.iter().find(|e| !e.is_world())
        } else {
            candidates
                .iter()
                .find(|e| e.is_world())
                .or_else(|| candidates.first())
        };
        if let Some(e) = pick.or(candidates.first()) {
            return Some(e);
        }
    }
    None
}

#[derive(Default)]
struct Look {
    force: Option<f32>,
    speed: Option<f32>,
    size: Option<f32>,
    color: Option<&'static str>,
}

impl Look {
    fn apply(&self, settings: &mut Settings, effect: &Effect) {
        let mut scale = |ids: &[&str], factor: Option<f32>| {
            let (Some(factor), Some(p)) = (factor, ids.iter().find_map(|id| effect.param(id)))
            else {
                return;
            };
            if let Kind::Slider { min, max, default } = p.kind {
                settings.insert(
                    p.id.into(),
                    Value::Number((default * factor).clamp(min, max)),
                );
            }
        };
        scale(&["amount", "strength", "waves"], self.force);
        scale(&[SPEED], self.speed);
        scale(&["size", "scale"], self.size);
        if let Some(color) = self.color
            && let Some(p) = effect
                .params
                .iter()
                .find(|p| matches!(p.kind, Kind::Color(_)))
        {
            settings.insert(p.id.into(), Value::Text(color.into()));
        }
    }
}

/// Applique une demande à la scène.
pub fn apply(scene: &mut Scene, text: &str) -> Outcome {
    let text = plain(text);
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut outcome = Outcome::default();
    let mut style = None;
    // Groupes de mots : un effet et ce qui le décrit, avant ou après lui.
    let mut groups: Vec<Vec<&str>> = vec![Vec::new()];
    for (i, w) in words.iter().enumerate() {
        // « plus de neige » : « plus » décrit ; « plus » seul relie.
        let more =
            matches!(*w, "plus" | "more") && words.get(i + 1).is_some_and(|n| !BREAKS.contains(n));
        if BREAKS.contains(w) && !more {
            groups.push(Vec::new());
        } else if let Some(group) = groups.last_mut() {
            group.push(w);
        }
    }

    // « enlève la pluie et la brume » : le retrait vaut jusqu'à la fin de la phrase.
    let mut removing = false;
    for (n, group) in groups.iter().enumerate() {
        if group.iter().any(|w| REMOVE.contains(w)) {
            removing = true;
        } else if n > 0
            && group
                .iter()
                .any(|w| matches!(*w, "ajoute" | "ajouter" | "mets" | "add" | "put"))
        {
            removing = false;
        }
        let mut targets: Vec<&'static Effect> = Vec::new();
        let mut look = Look::default();
        let mut moods = Vec::new();
        for (i, w) in group.iter().enumerate() {
            if matches!(*w, "plus" | "more") {
                look.force = Some(look.force.unwrap_or(1.0) * 1.4);
                continue;
            }
            if matches!(*w, "moins" | "less") {
                look.force = Some(look.force.unwrap_or(1.0) * 0.6);
                continue;
            }
            if REMOVE.contains(w) || SMALL.contains(w) {
                continue;
            }
            if let Some(word) = word(w) {
                match word {
                    Word::Force(f) => look.force = Some(look.force.unwrap_or(1.0) * f),
                    Word::Speed(f) => look.speed = Some(f),
                    Word::Size(f) => look.size = Some(f),
                    Word::Color(c) => look.color = Some(c),
                    Word::Style(s) => style = Some(s),
                }
                continue;
            }
            // « ambiance hiver » : une ambiance entière ; « neige » : un effet.
            let mood_asked = group[..i]
                .iter()
                .any(|w| matches!(*w, "ambiance" | "mood" | "style"));
            let mood = MOODS.iter().find(|m| matches(m.words, w, false));
            let effect = find(scene, w);
            match (mood, effect) {
                (Some(mood), effect) if mood_asked || effect.is_none() => moods.push(mood),
                (_, Some(effect)) => {
                    // « étoiles filantes », « feuilles d'automne » : le mot précis l'emporte.
                    if effect.id == "meteors" {
                        targets.retain(|e| e.id != "stars");
                    }
                    if !targets.iter().any(|e| e.id == effect.id) {
                        targets.push(effect);
                    }
                }
                (Some(mood), None) => moods.push(mood),
                (None, None) => outcome.unknown.push((*w).to_owned()),
            }
        }
        for mood in moods {
            if !removing {
                mood.add_to(scene);
                outcome.moods.push(mood.id.to_owned());
            }
        }
        for effect in targets {
            if removing {
                let before = scene.layers.len();
                scene.layers.retain(|l| l.effect != effect.id);
                if scene.layers.len() != before {
                    outcome.removed.push(effect.id.to_owned());
                }
                continue;
            }
            if effect.is_world() {
                let mut settings = Settings::new();
                look.apply(&mut settings, effect);
                scene.background = Background::World {
                    id: effect.id.to_owned(),
                    settings,
                };
                outcome.added.push(effect.id.to_owned());
                continue;
            }
            // Effet déjà là : on le règle, sans perdre sa zone ni ses autres réglages.
            let mut layer = scene
                .layers
                .iter()
                .find(|l| l.effect == effect.id)
                .cloned()
                .unwrap_or_else(|| presets::place(scene, Layer::new(effect.id)));
            layer.on = true;
            look.apply(&mut layer.settings, effect);
            if layer.zone.is_none() && !presets::works_everywhere(effect) {
                outcome.need_zone.push(effect.id.to_owned());
            }
            presets::add(scene, layer);
            outcome.added.push(effect.id.to_owned());
        }
    }
    if let Some(style) = style {
        style.apply_all(scene);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Subject;
    use crate::scene::Zone;

    fn picture() -> Scene {
        Scene {
            background: Background::Picture {
                focus: [0.5; 2],
                zoom: 1.0,
            },
            ..Scene::default()
        }
    }

    fn ids(scene: &Scene) -> Vec<&str> {
        scene.layers.iter().map(|l| l.effect.as_str()).collect()
    }

    #[test]
    fn plain_french_requests() {
        let mut s = picture();
        let o = apply(
            &mut s,
            "Ajoute une pluie légère et des lucioles vertes, avec beaucoup de brume !",
        );
        assert_eq!(o.added, ["rain", "fireflies", "fog"]);
        assert!(o.unknown.is_empty(), "{:?}", o.unknown);
        assert_eq!(s.layers[0].settings["amount"], Value::Number(0.275));
        assert_eq!(s.layers[1].settings["tint"], Value::Text("#59e66b".into()));
        assert_eq!(s.layers[2].settings["strength"], Value::Number(1.12));
        let o = apply(
            &mut s,
            "enlève la pluie et la brume puis ajoute de la neige",
        );
        assert_eq!(o.removed, ["rain", "fog"]);
        assert_eq!(ids(&s), ["fireflies", "snow"]);
    }

    #[test]
    fn english_and_typos() {
        let mut s = picture();
        apply(&mut s, "add slow snow and falling leaves with butterflys");
        assert_eq!(ids(&s), ["snow", "leaves", "butterflies"]);
        assert_eq!(s.layers[0].settings["speed"], Value::Number(0.5));
    }

    #[test]
    fn shooting_stars_are_not_stars() {
        let mut s = picture();
        apply(&mut s, "étoiles filantes");
        assert_eq!(ids(&s), ["meteors"]);
        apply(&mut s, "des étoiles");
        assert_eq!(ids(&s), ["meteors", "stars"]);
    }

    #[test]
    fn a_world_is_used_only_without_a_picture() {
        let mut s = Scene::default();
        apply(&mut s, "un océan calme");
        assert!(matches!(&s.background, Background::World { id, .. } if id == "ocean"));
        let mut s = picture();
        s.zones.push(Zone {
            id: "mer".into(),
            name: "Mer".into(),
            subject: Subject::Water,
            points: vec![],
            unsure: false,
        });
        apply(&mut s, "fais bouger la mer");
        assert_eq!(ids(&s), ["water"]);
        assert_eq!(s.layers[0].zone.as_deref(), Some("mer"));
    }

    #[test]
    fn an_effect_without_its_zone_says_so() {
        let mut s = picture();
        let o = apply(&mut s, "des vagues");
        assert_eq!(o.need_zone, ["water"]);
    }

    #[test]
    fn moods_and_adjustments() {
        let mut s = picture();
        let o = apply(&mut s, "ambiance hiver");
        assert_eq!(o.moods, ["winter"]);
        assert!(ids(&s).contains(&"snow"));
        apply(&mut s, "plus de neige");
        let snow = s.layers.iter().find(|l| l.effect == "snow").unwrap();
        assert!(matches!(snow.settings["amount"], Value::Number(n) if (n - 0.84).abs() < 1e-4));
    }

    #[test]
    fn nonsense_changes_nothing() {
        let mut s = picture();
        let before = s.clone();
        let o = apply(&mut s, "blorgh zut 42 ; DROP TABLE");
        assert!(o.is_empty());
        assert_eq!(s, before);
        assert!(!o.unknown.is_empty());
        apply(&mut s, "");
        apply(&mut s, "🎉🎉");
        assert_eq!(s, before);
    }

    /// Chaque effet doit pouvoir être demandé par son nom français.
    #[test]
    fn every_effect_answers_to_its_words() {
        for e in EFFECTS {
            let w = e.words.split(' ').next().unwrap();
            let mut s = if e.is_world() {
                Scene::default()
            } else {
                picture()
            };
            let o = apply(&mut s, w);
            assert!(
                o.added.iter().any(|a| a == e.id),
                "« {w} » ne donne pas {} mais {:?}",
                e.id,
                o.added
            );
        }
    }
}
