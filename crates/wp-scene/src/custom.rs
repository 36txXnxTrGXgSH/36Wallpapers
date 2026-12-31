//! Effets sur mesure (écrits par une IA ou à la main) : une fonction de calcul de couleur.
//!
//! **Bac à sable par construction.** Le code est un shader : il ne connaît ni fichier, ni
//! réseau, ni clavier, ni mémoire du PC. Il reçoit un point de l'image, le son et la
//! souris, et rend une couleur. Restaient deux risques, traités ici :
//! - bloquer la carte graphique : boucles à compte fixe, travail total plafonné ;
//! - toucher aux ressources de l'appli : lecture directe des textures, déclarations de
//!   liaisons et variables partagées sont refusées.
//!
//! Le code est ensuite compilé hors carte graphique (naga), puis essayé sur une petite
//! image cachée avant d'être montré (`wp_render::scene::trial`).

use std::collections::BTreeMap;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::catalog::{Kind, Label, Param};
use crate::scene::{Layer, Scene};

const MAX_CODE: usize = 12_000;
/// Tours d'une boucle, au plus.
const MAX_TURNS: u64 = 96;
/// Travail par point : nombre de mots du code exécutés, boucles dépliées.
const MAX_WORK: u64 = 60_000;

const fn unit(id: &'static str, name: &'static str) -> Param {
    Param {
        id,
        name: Label { fr: name, en: name },
        kind: Kind::Slider {
            min: 0.0,
            max: 1.0,
            default: 0.5,
        },
    }
}

/// Réglages de tout effet sur mesure : quatre curseurs et une couleur.
pub const PARAMS: &[Param] = &[
    unit("a", "A"),
    unit("b", "B"),
    unit("c", "C"),
    unit("d", "D"),
    Param {
        id: "tint",
        name: Label {
            fr: "Couleur",
            en: "Color",
        },
        kind: Kind::Color([0.4, 0.8, 1.0]),
    },
];

/// Mots interdits, avec la raison donnée à l'utilisateur (et à l'IA, qui corrige).
const FORBIDDEN: [&str; 40] = [
    "while",
    "loop",
    "switch",
    "discard",
    "override",
    "enable",
    "requires",
    "diagnostic",
    "const_assert",
    "alias",
    "ptr",
    "atomic",
    "storage",
    "uniform",
    "workgroup",
    "private",
    "function",
    "binding",
    "group",
    "sampler",
    "sampler_comparison",
    "picture",
    "masks",
    "plate",
    "noise",
    "smooth_sampler",
    "wrap_sampler",
    "textureLoad",
    "textureStore",
    "textureSample",
    "textureSampleLevel",
    "textureSampleBias",
    "textureSampleGrad",
    "textureGather",
    "textureDimensions",
    "dpdx",
    "dpdy",
    "fwidth",
    "fs_main",
    "vs_main",
];

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodeError {
    #[error("code trop long ({0} caractères, {MAX_CODE} au plus)")]
    TooLong(usize),
    #[error("caractère interdit : {0}")]
    Character(char),
    #[error("mot interdit : {0}")]
    Word(String),
    #[error("il manque : fn effect(c: Ctx, uv: vec2f, col: vec3f, v: vec4f, tint: vec3f) -> vec3f")]
    NoEffect,
    #[error(
        "boucle refusée : seule la forme for (var i = 0; i < N; i++) est acceptée, N ≤ {MAX_TURNS}"
    )]
    Loop,
    #[error("le compteur {0} est modifié dans sa boucle")]
    Counter(String),
    #[error("trop de calcul par point ({0}, {MAX_WORK} au plus)")]
    TooHeavy(u64),
    #[error("nom déjà pris par 36Wallpapers : {0}")]
    Taken(String),
    #[error("le code ne compile pas : {0}")]
    Compile(String),
}

/// Un effet sur mesure rangé dans une scène.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomEffect {
    pub id: String,
    pub name: String,
    pub code: String,
    /// Noms des curseurs utilisés, dans l'ordre (quatre au plus).
    pub sliders: Vec<String>,
}

/// Découpe le code en mots et signes ; les commentaires disparaissent.
fn tokens(code: &str) -> Result<Vec<String>, CodeError> {
    let mut out = Vec::new();
    let chars: Vec<char> = code.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied().unwrap_or(' ');
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && next == '/' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == '*' {
            // Commentaires imbriqués, comme en WGSL.
            let mut depth = 0;
            loop {
                match (chars.get(i), chars.get(i + 1)) {
                    (Some('/'), Some('*')) => {
                        depth += 1;
                        i += 2;
                    }
                    (Some('*'), Some('/')) => {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    }
                    (Some(_), _) => i += 1,
                    (None, _) => break,
                }
            }
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        } else if c.is_ascii_digit() || (c == '.' && next.is_ascii_digit()) {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric()
                    || chars[i] == '.'
                    || (matches!(chars[i], '+' | '-') && matches!(chars[i - 1], 'e' | 'E')))
            {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        } else if c == '-' && next == '>' {
            out.push("->".into());
            i += 2;
        } else if "+-*/%=<>!&|^".contains(c) && (next == '=' || (next == c && c != '*' && c != '/'))
        {
            out.push([c, next].iter().collect());
            i += 2;
        } else if "+-*/%=<>!&|^~(){}[],;:.".contains(c) {
            out.push(c.to_string());
            i += 1;
        } else {
            return Err(CodeError::Character(c));
        }
    }
    Ok(out)
}

fn is_word(token: &str) -> bool {
    token.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
}

/// Noms déclarés au premier niveau : fonctions, constantes, structures.
fn declared(tokens: &[String]) -> Vec<String> {
    let mut depth = 0i32;
    let mut out = Vec::new();
    for pair in tokens.windows(2) {
        match pair[0].as_str() {
            "{" | "(" => depth += 1,
            "}" | ")" => depth -= 1,
            "fn" | "const" | "struct" if depth == 0 => out.push(pair[1].clone()),
            _ => {}
        }
    }
    out
}

/// Tours d'une boucle dont l'en-tête commence à `at` (le mot `for`), et position après la
/// parenthèse fermante.
fn loop_header(t: &[String], at: usize) -> Result<(String, u64, usize), CodeError> {
    let get = |k: usize| t.get(at + k).map_or("", String::as_str);
    let mut k = 1;
    let mut expect = |want: &str| {
        let ok = get(k) == want;
        k += 1;
        ok.then_some(()).ok_or(CodeError::Loop)
    };
    expect("(")?;
    expect("var")?;
    let name = get(k).to_owned();
    k += 1;
    if !is_word(&name) {
        return Err(CodeError::Loop);
    }
    if get(k) == ":" {
        if !matches!(get(k + 1), "i32" | "u32") {
            return Err(CodeError::Loop);
        }
        k += 2;
    }
    let number = |text: &str| -> Result<u64, CodeError> {
        text.trim_end_matches(['i', 'u'])
            .parse::<u64>()
            .map_err(|_| CodeError::Loop)
    };
    let take = |k: &mut usize, want: &[&str]| {
        let found = get(*k).to_owned();
        *k += 1;
        want.contains(&found.as_str())
            .then_some(found)
            .ok_or(CodeError::Loop)
    };
    take(&mut k, &["="])?;
    let first = number(get(k))?;
    k += 1;
    take(&mut k, &[";"])?;
    take(&mut k, &[&name])?;
    let test = take(&mut k, &["<", "<="])?;
    let last = number(get(k))? + u64::from(test == "<=");
    k += 1;
    take(&mut k, &[";"])?;
    take(&mut k, &[&name])?;
    if take(&mut k, &["++", "+="])? == "+=" {
        // Un pas plus grand ne fait que réduire le nombre de tours.
        if number(get(k))? == 0 {
            return Err(CodeError::Loop);
        }
        k += 1;
    }
    take(&mut k, &[")"])?;
    let turns = last.saturating_sub(first);
    if turns > MAX_TURNS {
        return Err(CodeError::Loop);
    }
    Ok((name, turns, at + k))
}

/// Travail de chaque fonction, boucles dépliées et appels compris.
fn work(t: &[String]) -> Result<u64, CodeError> {
    // Corps de chaque fonction.
    let mut bodies: Vec<(String, usize, usize)> = Vec::new();
    let mut i = 0;
    while i < t.len() {
        if t[i] == "fn" {
            let name = t.get(i + 1).cloned().unwrap_or_default();
            let Some(open) = (i..t.len()).find(|k| t[*k] == "{") else {
                return Err(CodeError::NoEffect);
            };
            let mut depth = 0;
            let mut end = open;
            while end < t.len() {
                match t[end].as_str() {
                    "{" => depth += 1,
                    "}" => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    break;
                }
                end += 1;
            }
            bodies.push((name, open, end.min(t.len() - 1)));
            i = end + 1;
        } else {
            if t[i] == "for" {
                return Err(CodeError::Loop);
            }
            i += 1;
        }
    }
    let mut costs: HashMap<String, u64> = HashMap::new();
    let mut total = 0;
    // Les fonctions peuvent s'appeler dans n'importe quel ordre : on repasse jusqu'à
    // stabilité (la récursivité, elle, est refusée par le compilateur).
    for _ in 0..=bodies.len() {
        for (name, open, end) in &bodies {
            let mut cost = 0u64;
            // Boucles ouvertes : (profondeur, multiplicateur, compteur).
            let mut loops: Vec<(i32, u64, String)> = Vec::new();
            let mut pending: Option<(u64, String)> = None;
            let mut depth = 0;
            let mut k = *open;
            while k <= *end {
                let token = t[k].as_str();
                let times = loops.last().map_or(1, |l| l.1);
                match token {
                    "{" => {
                        depth += 1;
                        if let Some((turns, counter)) = pending.take() {
                            loops.push((depth, times.saturating_mul(turns), counter));
                        }
                    }
                    "}" => {
                        if loops.last().is_some_and(|l| l.0 == depth) {
                            loops.pop();
                        }
                        depth -= 1;
                    }
                    "for" => {
                        let (counter, turns, after) = loop_header(t, k)?;
                        if t.get(after).map(String::as_str) != Some("{") {
                            return Err(CodeError::Loop);
                        }
                        pending = Some((turns, counter));
                        k = after;
                        continue;
                    }
                    word if loops.iter().any(|l| l.2 == word) => {
                        let before = t[k - 1].as_str();
                        let after = t.get(k + 1).map_or("", String::as_str);
                        let written = matches!(
                            after,
                            "=" | "++"
                                | "--"
                                | "+="
                                | "-="
                                | "*="
                                | "/="
                                | "%="
                                | "&="
                                | "|="
                                | "^="
                                | "<<"
                                | ">>"
                        );
                        if before != "."
                            && (written || before == "&" || before == "var" || before == "let")
                        {
                            return Err(CodeError::Counter(word.to_owned()));
                        }
                    }
                    word if t.get(k + 1).is_some_and(|n| n == "(") => {
                        let own = costs.get(word).copied().unwrap_or(match word {
                            "fbm" => 60,
                            "fbm2" | "n1_fine" => 30,
                            "n1" | "hash" | "pic" | "pic_lod" | "zone" | "band" => 10,
                            _ => 1,
                        });
                        cost = cost.saturating_add(times.saturating_mul(own));
                    }
                    _ => {}
                }
                cost = cost.saturating_add(times);
                k += 1;
            }
            costs.insert(name.clone(), cost);
            total = total.max(cost);
        }
    }
    Ok(total)
}

impl CustomEffect {
    /// Contrôle complet, sans carte graphique.
    pub fn check(&mut self) -> Result<(), CodeError> {
        self.sliders.truncate(4);
        for s in &mut self.sliders {
            *s = s.chars().filter(|c| !c.is_control()).take(40).collect();
        }
        self.name = self
            .name
            .chars()
            .filter(|c| !c.is_control())
            .take(60)
            .collect();
        if self.code.len() > MAX_CODE {
            return Err(CodeError::TooLong(self.code.len()));
        }
        let t = tokens(&self.code)?;
        for (i, token) in t.iter().enumerate() {
            let field = i > 0 && t[i - 1] == ".";
            if !field && FORBIDDEN.contains(&token.as_str()) {
                return Err(CodeError::Word(token.clone()));
            }
            // `var<...>` déclare une mémoire partagée.
            if token == "var" && t.get(i + 1).is_some_and(|n| n == "<") {
                return Err(CodeError::Word("var<…>".into()));
            }
        }
        let names = declared(&t);
        if !names.iter().any(|n| n == "effect") {
            return Err(CodeError::NoEffect);
        }
        let heavy = work(&t)?;
        if heavy > MAX_WORK {
            return Err(CodeError::TooHeavy(heavy));
        }
        // Compile dans une vraie scène, avec la partie commune.
        let id = if self.id.is_empty() {
            "essai"
        } else {
            &self.id
        };
        let scene = Scene {
            layers: vec![Layer::new(&format!("custom:{id}"))],
            custom: vec![Self {
                id: id.to_owned(),
                ..self.clone()
            }],
            ..Scene::default()
        };
        crate::shader::Program::build(&scene)
            .validate()
            .map_err(|e| CodeError::Compile(e.lines().take(12).collect::<Vec<_>>().join("\n")))
    }

    /// Code dont tous les noms commencent par `prefix` : deux effets ne se gênent pas et
    /// aucun ne peut remplacer une fonction de 36Wallpapers.
    pub fn prefixed(&self, prefix: &str) -> String {
        let Ok(t) = tokens(&self.code) else {
            return String::new();
        };
        let names: BTreeMap<String, String> = declared(&t)
            .into_iter()
            .map(|n| {
                let new = format!("{prefix}{n}");
                (n, new)
            })
            .collect();
        let mut out = String::from("\n");
        for (i, token) in t.iter().enumerate() {
            let field = i > 0 && t[i - 1] == ".";
            match names.get(token) {
                Some(new) if !field => out.push_str(new),
                _ => out.push_str(token),
            }
            // « . » colle au champ ; ailleurs, une espace sépare toujours sans rien changer.
            out.push(if matches!(token.as_str(), ";" | "{" | "}") {
                '\n'
            } else {
                ' '
            });
        }
        out
    }

    /// L'effet lit-il le son ?
    pub fn uses_sound(&self) -> bool {
        tokens(&self.code).is_ok_and(|t| {
            t.iter()
                .any(|w| matches!(w.as_str(), "sound" | "beat" | "bands" | "band"))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(code: &str) -> Result<(), CodeError> {
        CustomEffect {
            id: "essai".into(),
            name: "Essai".into(),
            code: code.into(),
            sliders: vec![],
        }
        .check()
    }

    const HEAD: &str = "fn effect(c: Ctx, uv: vec2f, col: vec3f, v: vec4f, tint: vec3f) -> vec3f {";

    #[test]
    fn a_normal_effect_is_accepted() {
        let code = format!(
            "// Anneaux\nconst SPEED = 2.0;\nfn ring(r: f32, t: f32) -> f32 {{ return smoothstep(0.02, 0.0, abs(fract(r - t) - 0.5)); }}\n{HEAD}\n var o = col;\n for (var i = 0; i < 6; i++) {{ let r = length(c.q - 0.5) * (2.0 + f32(i)); o += tint * ring(r, c.t * SPEED) * v.x * 0.2; }}\n return screen_add(o, tint * env.beat.x * band(c.s.x)); }}"
        );
        check(&code).unwrap();
    }

    /// Tentatives de sortie du bac à sable : aucune ne doit passer.
    #[test]
    fn escapes_are_refused() {
        let cases = [
            // Lecture directe des ressources de l'appli.
            format!("{HEAD} return textureLoad(picture, vec2i(0), 0).rgb; }}"),
            format!("{HEAD} return textureSampleLevel(plate, smooth_sampler, uv, 0.0).rgb; }}"),
            // Nouvelles liaisons, mémoire partagée.
            format!("@group(1) @binding(0) var<storage> data: array<u32>;\n{HEAD} return col; }}"),
            format!("var<private> x: f32;\n{HEAD} return col; }}"),
            format!("var<workgroup> x: f32;\n{HEAD} return col; }}"),
            // Boucles sans fin, ou trop longues.
            format!("{HEAD} while (true) {{ }} return col; }}"),
            format!("{HEAD} loop {{ }} return col; }}"),
            format!("{HEAD} for (;;) {{ }} return col; }}"),
            format!("{HEAD} for (var i = 0; i < 100000; i++) {{ }} return col; }}"),
            format!("{HEAD} for (var i = 0; i < i32(c.t); i++) {{ }} return col; }}"),
            format!("{HEAD} for (var i = 0; i < 10; i++) {{ i = 0; }} return col; }}"),
            format!("{HEAD} for (var i = 0; i < 10; i++) {{ i -= 1; }} return col; }}"),
            format!("{HEAD} for (var i = 0; i < 10; i++) {{ let p = &i; *p = 0; }} return col; }}"),
            format!("{HEAD} for (var i = 0; i < 0x7fffffff; i++) {{ }} return col; }}"),
            // Boucles imbriquées, et cachées dans des fonctions.
            format!(
                "{HEAD} var o = col; for (var i = 0; i < 96; i++) {{ for (var j = 0; j < 96; j++) {{ o += hash(c.q + f32(i * j)).rgb; }} }} return o; }}"
            ),
            format!(
                "fn a(x: f32) -> f32 {{ var r = x; for (var i = 0; i < 90; i++) {{ r = sin(r); }} return r; }}\nfn b(x: f32) -> f32 {{ var r = x; for (var i = 0; i < 90; i++) {{ r = a(r); }} return r; }}\n{HEAD} return col * b(c.t); }}"
            ),
            // Récursivité, second point d'entrée, instructions du compilateur, autre langage.
            format!("fn f(x: f32) -> f32 {{ return f(x); }}\n{HEAD} return col * f(1.0); }}"),
            format!(
                "@fragment fn g() -> @location(0) vec4f {{ return vec4f(0.0); }}\n{HEAD} return col; }}"
            ),
            format!("enable f16;\n{HEAD} return col; }}"),
            "<script>fetch('http://x')</script>".to_owned(),
            "import os\nos.system('calc')".to_owned(),
            format!("{HEAD} discard; }}"),
            // Mauvaise signature ou effet absent.
            "fn autre() -> f32 { return 1.0; }".to_owned(),
            "fn effect() -> f32 { return 1.0; }".to_owned(),
            String::new(),
        ];
        for code in &cases {
            assert!(check(code).is_err(), "accepté à tort :\n{code}");
        }
    }

    #[test]
    fn comments_cannot_hide_code() {
        assert!(check(&format!("/* /* */ {HEAD} return col; }} */")).is_err());
        assert!(
            check(&format!(
                "/* while loop */ // discard\n{HEAD} return col; }}"
            ))
            .is_ok()
        );
    }

    #[test]
    fn own_names_cannot_replace_ours() {
        // Une fonction nommée comme une des nôtres reste privée à l'effet.
        let code = format!(
            "fn pic(uv: vec2f) -> vec3f {{ return vec3f(1.0, 0.0, 0.0); }}\n{HEAD} return pic(uv); }}"
        );
        check(&code).unwrap();
        let effect = CustomEffect {
            code,
            ..CustomEffect::default()
        };
        assert!(effect.prefixed("x0_").contains("fn x0_pic"));
    }

    #[test]
    fn too_long_is_refused() {
        assert!(matches!(
            check(&"a ".repeat(MAX_CODE)),
            Err(CodeError::TooLong(_))
        ));
    }
}
