//! Décor : ciel, eau, végétation, et l'emplacement des personnes et des animaux.

use std::path::Path;

use wp_scene::Picture;
use wp_scene::catalog::Subject;

use crate::models::Model;
use crate::net::Net;
use crate::patch::{Frame, MEAN, Pyramid, SPREAD, planes};
use crate::refine::{Guide, Map};
use crate::{Found, Place, VisionError, lights};

/// Petit côté de l'image donnée au réseau ; l'autre suit, par multiples de 32.
const SIDE: f32 = 512.0;
/// Au-delà (image très allongée), le petit côté diminue.
const LONGEST: f32 = 1536.0;
const CLASSES: usize = 150;

/// Confiance moyenne et désaccord avec le miroir au-delà desquels une zone est sûre.
const SURE: f32 = 0.78;
const ARGUE: f32 = 0.14;

/// Groupes de l'ADE20K (numéros à partir de zéro).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum Group {
    Sky,
    /// Mer, rivière, lac, piscine, fontaine, cascade.
    Water,
    /// Arbres, plantes, fleurs, palmiers.
    Foliage,
    Person,
    Animal,
    /// Murs, maisons, immeubles, tours.
    Home,
    Lamp,
    Hearth,
    /// Vitres et rideaux : de la lumière y passe le jour.
    Pane,
    /// Choses souvent jaunes ou rouges : plantes, montagnes, terre, tapis, animaux.
    Still,
}

const GROUPS: [&[usize]; 10] = [
    &[2],
    &[21, 26, 60, 104, 109, 113, 128],
    &[4, 17, 66, 72],
    &[12],
    &[126],
    &[1, 25, 48, 79, 84],
    &[36, 82, 85, 87, 134],
    &[49],
    &[8, 18],
    &[4, 9, 12, 13, 16, 17, 29, 34, 46, 66, 72, 126],
];

/// Avis du réseau, un par groupe.
#[derive(Debug)]
pub struct View {
    maps: Vec<Map>,
}

impl View {
    pub fn group(&self, group: Group) -> &Map {
        &self.maps[group as usize]
    }
}

/// Résultat du premier passage.
#[derive(Debug)]
pub struct Decor {
    pub found: Vec<Found>,
    pub person: Map,
    pub animal: Map,
}

/// Taille d'entrée : (hauteur, largeur).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn input_size(w: f32, h: f32) -> (usize, usize) {
    let long = (w / h).max(h / w);
    let short = SIDE.min(LONGEST / long);
    let round = |v: f32| ((v / 32.0).ceil() as usize).max(4) * 32;
    if w >= h {
        (round(short), round(short * long))
    } else {
        (round(short * long), round(short))
    }
}

fn ask(
    net: &Net,
    pyramid: &Pyramid,
    h: usize,
    w: usize,
    mirror: bool,
) -> Result<View, VisionError> {
    let (pw, ph) = pyramid.size();
    let frame = Frame {
        x: pw / 2.0,
        y: ph / 2.0,
        width: pw,
        height: ph,
        turn: 0.0,
    };
    let mut colors = pyramid.cut(frame, w, h);
    if mirror {
        colors.chunks_exact_mut(w).for_each(<[_]>::reverse);
    }
    let out = net.run(planes(&colors, MEAN, SPREAD))?.swap_remove(0);
    let (gh, gw) = (h / 8, w / 8);
    let n = gh * gw;
    if out.len() != CLASSES * n {
        return Err(VisionError::Model {
            name: Model::Decor.file(),
            reason: format!("{} valeurs au lieu de {}", out.len(), CLASSES * n),
        });
    }
    // Part de chaque groupe (exponentielle normalisée, point par point).
    let mut maps = vec![vec![0.0f32; n]; GROUPS.len()];
    for i in 0..n {
        let top = (0..CLASSES)
            .map(|k| out[k * n + i])
            .fold(f32::MIN, f32::max);
        let share = |k: usize| (out[k * n + i] - top).exp();
        let sum: f32 = (0..CLASSES).map(share).sum();
        let to = if mirror {
            i / gw * gw + gw - 1 - i % gw
        } else {
            i
        };
        for (map, group) in maps.iter_mut().zip(GROUPS) {
            map[to] = group.iter().map(|k| share(*k)).sum::<f32>() / sum;
        }
    }
    Ok(View {
        maps: maps
            .into_iter()
            .map(|data| Map {
                width: gw,
                height: gh,
                data,
            })
            .collect(),
    })
}

/// Ce que valent les deux avis sur un groupe.
struct Opinion {
    share: f32,
    sure: bool,
}

#[allow(clippy::cast_precision_loss)]
fn compare(a: &Map, b: &Map) -> Opinion {
    let (mut on, mut sum, mut argue) = (0.0f32, 0.0f32, 0.0f32);
    for (a, b) in a.data.iter().zip(&b.data) {
        let p = (a + b) / 2.0;
        if p > 0.5 {
            on += 1.0;
            sum += p;
        }
        argue += f32::from((*a > 0.5) != (*b > 0.5));
    }
    let all = on.max(1.0);
    Opinion {
        share: on / a.data.len() as f32,
        sure: sum / all >= SURE && argue / all <= ARGUE,
    }
}

pub fn look(dir: &Path, picture: &Picture, guide: &Guide) -> Result<Decor, VisionError> {
    let pyramid = Pyramid::new(picture);
    let (pw, ph) = pyramid.size();
    let (h, w) = input_size(pw, ph);
    let net = Net::load(dir, Model::Decor, [1, 3, h, w])?;
    // Les deux regards en même temps : deux cœurs au plus, une seconde environ.
    let (a, b) = std::thread::scope(|s| {
        let other = s.spawn(|| ask(&net, &pyramid, h, w, true));
        let one = ask(&net, &pyramid, h, w, false);
        let other = other.join().unwrap_or_else(|_| {
            Err(VisionError::Model {
                name: Model::Decor.file(),
                reason: "calcul interrompu".into(),
            })
        });
        Ok::<_, VisionError>((one?, other?))
    })?;
    drop(net);

    let both = View {
        maps: a
            .maps
            .iter()
            .zip(&b.maps)
            .map(|(a, b)| Map {
                width: a.width,
                height: a.height,
                data: a
                    .data
                    .iter()
                    .zip(&b.data)
                    .map(|(a, b)| (a + b) / 2.0)
                    .collect(),
            })
            .collect(),
    };
    let mut found = Vec::new();
    let mut sky = None;
    for (group, subject, least) in [
        (Group::Sky, Subject::Sky, 0.02),
        (Group::Water, Subject::Water, 0.015),
        (Group::Foliage, Subject::Foliage, 0.03),
        (Group::Person, Subject::Person, 0.004),
        (Group::Animal, Subject::Animal, 0.004),
    ] {
        let opinion = compare(a.group(group), b.group(group));
        if opinion.share < least {
            continue;
        }
        let mask = guide.mask(&guide.spread(both.group(group)), 0.0008);
        if mask.coverage() < least * 0.6 {
            continue;
        }
        if group == Group::Sky {
            sky = Some(mask.clone());
        }
        found.push(Found {
            subject,
            place: Place::Area(mask),
            sure: opinion.sure,
        });
    }
    found.extend(lights::look(guide, &both, sky.as_ref()));
    let mut maps = both.maps;
    let animal = maps.swap_remove(Group::Animal as usize);
    let person = maps.swap_remove(Group::Person as usize);
    Ok(Decor {
        found,
        person,
        animal,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_network_gets_multiples_of_32_and_a_bounded_size() {
        for (w, h) in [
            (1920.0, 1080.0),
            (3440.0, 1440.0),
            (1080.0, 2400.0),
            (5120.0, 700.0),
        ] {
            let (ih, iw) = input_size(w, h);
            assert!(ih % 32 == 0 && iw % 32 == 0, "{ih}×{iw}");
            assert!(iw.max(ih) <= 1568, "{ih}×{iw}");
            #[allow(clippy::cast_precision_loss)]
            let kept = (iw as f32 / ih as f32) / (w / h);
            assert!((0.8..1.25).contains(&kept), "{w}×{h} → {iw}×{ih}");
        }
        assert_eq!(input_size(1920.0, 1080.0), (512, 928));
    }

    #[test]
    fn two_views_that_differ_are_not_trusted() {
        let map = |v: Vec<f32>| Map {
            width: v.len(),
            height: 1,
            data: v,
        };
        let sure = map(vec![0.95, 0.9, 0.9, 0.0]);
        assert!(compare(&sure, &sure).sure);
        let other = map(vec![0.95, 0.9, 0.2, 0.0]);
        assert!(!compare(&sure, &other).sure);
        let shy = map(vec![0.6, 0.6, 0.6, 0.0]);
        assert!(!compare(&shy, &shy).sure);
    }
}
