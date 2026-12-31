//! Lune et soleil, flammes, bougies, lampes et fenêtres éclairées : par la couleur et la
//! lumière, là où le réseau du décor ne dit rien.

use wp_scene::catalog::Subject;
use wp_scene::scene::MAX_POINTS;
use wp_scene::{Mask, Point};

use crate::decor::{Group, View};
use crate::refine::Guide;
use crate::{Found, Place};

/// Tache d'un seul tenant et son cadre (points de la carte).
#[derive(Debug, Clone)]
struct Spot {
    list: Vec<usize>,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

#[allow(clippy::cast_precision_loss)]
impl Spot {
    fn new(list: Vec<usize>, w: usize) -> Self {
        let xs = || list.iter().map(|i| i % w);
        let ys = || list.iter().map(|i| i / w);
        Self {
            x0: xs().min().unwrap_or(0),
            x1: xs().max().unwrap_or(0),
            y0: ys().min().unwrap_or(0),
            y1: ys().max().unwrap_or(0),
            list,
        }
    }

    fn wide(&self) -> f32 {
        (self.x1 - self.x0 + 1) as f32
    }

    fn tall(&self) -> f32 {
        (self.y1 - self.y0 + 1) as f32
    }

    fn center(&self) -> (f32, f32) {
        (
            (self.x0 + self.x1) as f32 / 2.0,
            (self.y0 + self.y1) as f32 / 2.0,
        )
    }

    fn mean(&self, f: impl Fn(usize) -> f32) -> f32 {
        self.list.iter().map(|i| f(*i)).sum::<f32>() / self.list.len().max(1) as f32
    }
}

fn spots(guide: &Guide, on: impl Fn(usize) -> bool) -> Vec<Spot> {
    let data = (0..guide.width * guide.height)
        .map(|i| if on(i) { 255 } else { 0 })
        .collect();
    guide
        .wrap(data)
        .islands(true)
        .into_iter()
        .map(|list| Spot::new(list, guide.width))
        .collect()
}

#[allow(clippy::cast_precision_loss)]
pub fn look(guide: &Guide, view: &View, sky: Option<&Mask>) -> Vec<Found> {
    let n = guide.width * guide.height;
    let mean = (0..n).map(|i| guide.light(i)).sum::<f32>() / n as f32;
    let sky_light = sky.map_or(0.0, |sky| {
        let (sum, count) = (0..n)
            .filter(|i| sky.data[*i] > 127)
            .fold((0.0, 0.0f32), |(s, c), i| (s + guide.light(i), c + 1.0));
        sum / count.max(1.0)
    });
    // Le jour, lampes et flammes se voient à peine, et le jaune est partout.
    let night = mean < 0.41 && sky_light < 0.5;

    let mut found = Vec::new();
    if let Some(sky) = sky
        && let Some(disc) = disc(guide, sky, night)
    {
        found.push(Found {
            subject: Subject::Moon,
            place: Place::Points(vec![disc]),
            sure: true,
        });
    }
    if night {
        found.extend(warm(guide, view));
    }
    found
}

/// Point de la scène à partir d'un disque de la carte.
#[allow(clippy::cast_precision_loss)]
fn point(guide: &Guide, x: f32, y: f32, radius: f32) -> Point {
    Point {
        x: (x + 0.5) / guide.width as f32,
        y: (y + 0.5) / guide.height as f32,
        radius: radius / guide.height as f32,
        ratio: 1.0,
    }
}

/// Lune ou soleil : le disque clair le plus net du ciel, entouré de ciel plus sombre.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn disc(guide: &Guide, sky: &Mask, night: bool) -> Option<Point> {
    let (w, h) = (guide.width, guide.height);
    // La lune fait souvent un trou dans le ciel vu par le réseau : on le bouche.
    let sky = sky.cleaned(0.06);
    let mut lights: Vec<f32> = (0..w * h)
        .filter(|i| sky.data[*i] > 127)
        .map(|i| guide.light(i))
        .collect();
    if lights.len() < 100 {
        return None;
    }
    lights.sort_by(f32::total_cmp);
    let middle = lights[lights.len() / 2];
    let ring = |x: f32, y: f32, r: f32| -> Vec<Option<usize>> {
        (0..32)
            .map(|k| {
                let a = k as f32 * std::f32::consts::TAU / 32.0;
                let (px, py) = (x + r * a.cos(), y + r * a.sin());
                (px >= 0.0 && py >= 0.0 && px < w as f32 && py < h as f32)
                    .then(|| py as usize * w + px as usize)
            })
            .collect()
    };
    let mut best: Option<(f32, Point)> = None;
    for top in [0.96, 0.90, 0.84, 0.78, 0.72, 0.64] {
        if top < middle + 0.15 {
            break;
        }
        for spot in spots(guide, |i| sky.data[i] > 127 && guide.light(i) > top) {
            let (wide, tall) = (spot.wide(), spot.tall());
            let r = (spot.list.len() as f32 / std::f32::consts::PI).sqrt();
            let round =
                spot.list.len() as f32 / (std::f32::consts::FRAC_PI_4 * wide.max(tall).powi(2));
            if r < 0.011 * h as f32 || r > 0.17 * h as f32 || round < 0.78 {
                continue;
            }
            let (x, y) = spot.center();
            // Du ciel tout autour : un lampadaire tient à son mât.
            let around: Vec<usize> = ring(x, y, r * 1.45).into_iter().flatten().collect();
            let above = around.iter().filter(|i| sky.data[**i] > 127).count();
            if around.len() < 10 || above * 10 < around.len() * 8 {
                continue;
            }
            // Bord franc sur presque tout le tour (le reste peut être derrière un nuage).
            let steps: Vec<f32> = ring(x, y, r * 0.82)
                .into_iter()
                .zip(ring(x, y, r * 1.28))
                .filter_map(|(a, b)| Some(guide.light(a?) - guide.light(b?)))
                .collect();
            let least = if night { 0.03 } else { 0.06 };
            let clear = steps.iter().filter(|s| **s > least).count();
            if steps.len() < 14 || clear * 100 < steps.len() * 78 {
                continue;
            }
            let edge = steps.iter().sum::<f32>() / steps.len() as f32;
            let score = edge * round * (r / (0.03 * h as f32)).min(1.0);
            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, point(guide, x, y, r * 1.06)));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Lumières chaudes de nuit : fenêtres, lampes, bougies, flammes.
#[allow(clippy::cast_precision_loss)]
fn warm(guide: &Guide, view: &View) -> Vec<Found> {
    let (w, h) = (guide.width, guide.height);
    let n = (w * h) as f32;
    let [red, green, blue] = &guide.rgb;
    let maps = [
        Group::Sky,
        Group::Water,
        Group::Still,
        Group::Home,
        Group::Lamp,
        Group::Hearth,
        Group::Pane,
        Group::Person,
        Group::Animal,
    ]
    .map(|g| guide.spread(view.group(g)));
    let [sky, water, still, home, lamp, hearth, pane, person, animal] = &maps;

    let hot = |i: usize| {
        red[i] > 0.80
            && green[i] > 0.36
            && red[i] - blue[i] > 0.27
            && red[i] >= green[i]
            && sky[i] < 0.3
            && water[i] < 0.3
    };
    let mut candles: Vec<(f32, Point)> = white_flames(guide)
        .into_iter()
        .filter(|(_, _, i)| sky[*i] < 0.3 && water[*i] < 0.3 && home[*i] < 0.5)
        .map(|(share, p, _)| (share, p))
        .collect();
    let mut windows = vec![0u8; w * h];
    let mut lit = 0usize;
    let mut known_lamps = false;
    let mut fires: Vec<(Spot, bool)> = Vec::new();
    let mut lamps: Vec<(f32, Point)> = Vec::new();
    for spot in spots(guide, hot) {
        let share = spot.list.len() as f32 / n;
        if share < 0.00003 || spot.mean(|i| person[i].max(animal[i])) > 0.5 {
            continue;
        }
        let flame = flame(guide, &spot);
        if spot.mean(|i| hearth[i]) > 0.5 || (share > 0.002 && flame > 0.5) {
            let sure = spot.mean(|i| hearth[i]) > 0.5 || flame > 0.8;
            fires.push((spot, sure));
            continue;
        }
        if spot.mean(|i| home[i]) > 0.5 {
            lit += 1;
            for i in &spot.list {
                windows[*i] = 255;
            }
            continue;
        }
        let (x, y) = spot.center();
        let r = (spot.list.len() as f32 / std::f32::consts::PI)
            .sqrt()
            .max(1.5);
        let shaped = spot.wide() < 4.0 * spot.tall() && spot.tall() < 6.0 * spot.wide();
        if share > 0.015 || !shaped || spot.mean(|i| still[i]) > 0.5 || spot.mean(|i| pane[i]) > 0.5
        {
            continue;
        }
        let known = spot.mean(|i| lamp[i]);
        if known > 0.35 {
            known_lamps = true;
            lamps.push((share, point(guide, x, y, r * 1.3)));
        } else if glows(guide, x, y, r) {
            // Une flamme est plus haute que large ; un point rond est une lampe au loin.
            let list = if spot.tall() > 1.15 * spot.wide() {
                &mut candles
            } else {
                &mut lamps
            };
            list.push((share, point(guide, x, y, r * 1.3)));
        }
    }

    let mut found = Vec::new();
    if lit > 0 {
        let mask = guide.wrap(windows).grown(1);
        found.push(Found {
            subject: Subject::Windows,
            place: Place::Area(mask),
            // Une seule tache jaune sur un mur peut être une affiche.
            sure: lit >= 3,
        });
    }
    if !fires.is_empty() {
        let mut data = vec![0u8; w * h];
        for (spot, _) in &fires {
            for i in &spot.list {
                data[*i] = 255;
            }
        }
        found.push(Found {
            subject: Subject::Fire,
            place: Place::Area(guide.wrap(data).grown(3).blurred(2)),
            sure: fires.iter().all(|(_, sure)| *sure),
        });
    }
    for (subject, mut list) in [(Subject::Lamp, lamps), (Subject::Candle, candles)] {
        if list.is_empty() {
            continue;
        }
        list.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut points: Vec<Point> = Vec::new();
        for (_, p) in list {
            let near = |q: &Point| {
                ((q.x - p.x) * w as f32 / h as f32).hypot(q.y - p.y) < (q.radius + p.radius) * 1.2
            };
            if points.len() < MAX_POINTS && !points.iter().any(near) {
                points.push(p);
            }
        }
        found.push(Found {
            subject,
            sure: if subject == Subject::Lamp {
                known_lamps
            } else {
                points.len() < 4
            },
            place: Place::Points(points),
        });
    }
    found
}

/// Flamme de bougie vue de près : si vive qu'elle est blanche. Plus haute que large, en
/// pointe, entourée d'une lueur chaude puis de nuit. Rend sa part, sa place, son centre.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn white_flames(guide: &Guide) -> Vec<(f32, Point, usize)> {
    let (w, h) = (guide.width, guide.height);
    let [red, _, blue] = &guide.rgb;
    let mut out: Vec<(f32, Point, usize)> = Vec::new();
    for spot in spots(guide, |i| guide.light(i) > 0.95) {
        let share = spot.list.len() as f32 / (w * h) as f32;
        let (wide, tall) = (spot.wide(), spot.tall());
        if !(0.00004..0.02).contains(&share) || wide < 3.0 || !(1.35..8.0).contains(&(tall / wide))
        {
            continue;
        }
        // En pointe : le quart du haut est nettement plus étroit que le milieu.
        let row_width = |from: f32, to: f32| {
            let rows = (spot.y0 as f32 + from * tall)..(spot.y0 as f32 + to * tall);
            let count = spot
                .list
                .iter()
                .filter(|i| rows.contains(&((**i / w) as f32)))
                .count();
            count as f32 / ((to - from) * tall).max(1.0)
        };
        if row_width(0.0, 0.25) > 0.72 * row_width(0.4, 0.8) {
            continue;
        }
        let (x, y) = spot.center();
        // Au-dessus et sur les côtés (dessous, il y a la cire).
        let around = |far: f32| -> Vec<usize> {
            (0..=12)
                .map(|k| std::f32::consts::PI * (1.0 + k as f32 / 12.0))
                .filter_map(|a| {
                    let (px, py) = (x + far * wide * a.cos(), y + far * tall * a.sin());
                    (px >= 0.0 && py >= 0.0 && px < w as f32 && py < h as f32)
                        .then(|| py as usize * w + px as usize)
                })
                .collect()
        };
        let mean = |list: &[usize], f: &dyn Fn(usize) -> f32| {
            list.iter().map(|i| f(*i)).sum::<f32>() / list.len().max(1) as f32
        };
        let (near, far) = (around(0.75), around(2.2));
        let light = |i: usize| guide.light(i);
        let warmth = mean(&near, &|i| red[i] - blue[i]);
        if near.len() < 9
            || warmth < 0.05
            || mean(&near, &light) > 0.85
            || mean(&far, &light) > 0.45
            || mean(&far, &light) > mean(&near, &light)
        {
            continue;
        }
        let half = wide * 0.75;
        let place = Point {
            ratio: (tall / wide).min(2.5),
            ..point(guide, x, y, half)
        };
        out.push((share, place, y as usize * w + x as usize));
    }
    out
}

/// Ressemblance avec une flamme (0..1) : cœur jaune ou blanc, bord rouge, nuit autour.
#[allow(clippy::cast_precision_loss)]
fn flame(guide: &Guide, spot: &Spot) -> f32 {
    let [_, green, _] = &guide.rgb;
    let mut greens: Vec<f32> = spot.list.iter().map(|i| green[*i]).collect();
    greens.sort_by(f32::total_cmp);
    let at = |part: usize| greens[(greens.len() * part / 100).min(greens.len() - 1)];
    let range = at(95) - at(5);
    let own = spot.mean(|i| guide.light(i));
    let (mut dark, mut all) = (0.0f32, 0.0f32);
    let margin = 14;
    for y in spot.y0.saturating_sub(margin)..=(spot.y1 + margin).min(guide.height - 1) {
        for x in spot.x0.saturating_sub(margin)..=(spot.x1 + margin).min(guide.width - 1) {
            if x < spot.x0 || x > spot.x1 || y < spot.y0 || y > spot.y1 {
                all += 1.0;
                dark += f32::from(guide.light(y * guide.width + x) < 0.5 * own);
            }
        }
    }
    let colors = (range / 0.31).min(1.0);
    let around = (dark / all.max(1.0) / 0.6).min(1.0);
    let core = ((at(98) - 0.55) / 0.25).clamp(0.0, 1.0);
    // Une flamme est découpée ; une enseigne ou un écran remplit son cadre.
    let full = spot.list.len() as f32 / (spot.wide() * spot.tall());
    let ragged = ((0.92 - full) / 0.12).clamp(0.0, 1.0);
    colors * around * core * ragged
}

/// La lumière décroît régulièrement en s'éloignant : vraie source, pas un objet jaune.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn glows(guide: &Guide, x: f32, y: f32, r: f32) -> bool {
    let ring = |far: f32| {
        let mut sum = 0.0;
        let mut count = 0.0f32;
        for k in 0..24 {
            let a = k as f32 * std::f32::consts::TAU / 24.0;
            let (px, py) = (x + far * r * a.cos(), y + far * r * a.sin());
            if px >= 0.0 && py >= 0.0 && px < guide.width as f32 && py < guide.height as f32 {
                sum += guide.light(py as usize * guide.width + px as usize);
                count += 1.0;
            }
        }
        sum / count.max(1.0)
    };
    let steps = [0.3, 1.5, 2.2, 3.2, 4.6].map(ring);
    steps[0] > 0.72
        && steps.windows(2).all(|p| p[1] < p[0] + 0.015)
        && steps[2] < 0.75 * steps[0]
        && steps[4] < 0.55 * steps[0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp_scene::Picture;

    /// Flamme blanche en goutte, lueur chaude autour, nuit au loin.
    fn candle(pointed: bool) -> Guide {
        let (w, h) = (400u32, 300u32);
        let mut p = Picture::plain(w, h, [8, 7, 5]);
        for y in 0..h {
            for x in 0..w {
                let dx = (x as f32 - 200.0) / 9.0;
                let dy = (y as f32 - 120.0) / 26.0;
                let far = dx.hypot(dy);
                // Une goutte s'affine vers le haut ; un tube garde sa largeur.
                let wide = if pointed {
                    (0.62 + 0.38 * dy).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let inside = dx.abs() < wide && dy.abs() < 1.0;
                let glow = (1.0 - far / 7.0).max(0.0).powi(3) * 170.0;
                let color = if inside {
                    [255.0, 253.0, 246.0]
                } else {
                    [8.0 + glow, 7.0 + glow * 0.8, 5.0 + glow * 0.45]
                };
                let i = ((y * w + x) * 4) as usize;
                for (k, v) in color.iter().enumerate() {
                    p.rgba[i + k] = *v as u8;
                }
            }
        }
        Guide::new(&p)
    }

    #[test]
    fn a_close_candle_is_white_and_pointed() {
        let found = white_flames(&candle(true));
        assert_eq!(found.len(), 1);
        let p = found[0].1;
        assert!(
            (p.x - 0.5).abs() < 0.02 && (p.y - 0.4).abs() < 0.04,
            "{p:?}"
        );
        assert!(p.ratio > 1.5);
        // Un néon droit n'est pas une flamme.
        assert!(white_flames(&candle(false)).is_empty());
    }
}
