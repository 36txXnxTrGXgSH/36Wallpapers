//! Personnages et animaux : visage, yeux, cheveux, vêtements, poitrine, queue.
//!
//! Le réseau du décor dit où est la silhouette ; les autres ne regardent que là. Un vrai
//! visage est cherché d'abord, un visage dessiné ensuite.

use std::path::Path;

use wp_scene::catalog::Subject;
use wp_scene::scene::MAX_POINTS;
use wp_scene::{Mask, Picture, Point};

use crate::models::Model;
use crate::net::Net;
use crate::patch::{Frame, MEAN, Pyramid, SPREAD, planes};
use crate::refine::{Guide, Map};
use crate::{Found, Place, VisionError};

/// Silhouettes analysées, de la plus grande à la plus petite.
const MOST: usize = 3;
/// Plus petite silhouette utile (part de l'image).
const LEAST: f32 = 0.004;

/// Position trouvée par un réseau, en points de l'image, et sa confiance.
#[derive(Debug, Clone, Copy, Default)]
struct Mark {
    x: f32,
    y: f32,
    trust: f32,
}

/// Rectangle (points de l'image).
#[derive(Debug, Clone, Copy)]
struct Bounds {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Bounds {
    fn center(self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

/// Un œil : centre, demi-largeur, hauteur / largeur.
#[derive(Debug, Clone, Copy)]
struct Eye {
    x: f32,
    y: f32,
    half: f32,
    ratio: f32,
}

#[derive(Debug, Clone)]
struct Face {
    /// Centre, demi-largeur et demi-hauteur du visage.
    x: f32,
    y: f32,
    half: (f32, f32),
    eyes: Vec<Eye>,
    sure: bool,
    /// Visage dessiné (sinon photo ou peinture).
    drawn: bool,
}

pub fn look(
    dir: &Path,
    picture: &Picture,
    guide: &Guide,
    person: &Map,
    animal: &Map,
) -> Result<Vec<Found>, VisionError> {
    let pyramid = Pyramid::new(picture);
    let mut found = Vec::new();
    let people = silhouettes(person, pyramid.size());
    if !people.is_empty() {
        found.extend(look_at_people(dir, &pyramid, guide, person, &people)?);
    }
    let animals = silhouettes(animal, pyramid.size());
    if !animals.is_empty() {
        found.extend(look_at_animals(dir, &pyramid, &animals)?);
    }
    Ok(found)
}

/// Cadres des silhouettes d'un seul tenant.
#[allow(clippy::cast_precision_loss)]
fn silhouettes(map: &Map, (pw, ph): (f32, f32)) -> Vec<Bounds> {
    let mask = Mask {
        width: u32::try_from(map.width).unwrap_or(1),
        height: u32::try_from(map.height).unwrap_or(1),
        data: map
            .data
            .iter()
            .map(|v| if *v > 0.4 { 255 } else { 0 })
            .collect(),
    };
    let mut islands = mask.islands(true);
    islands.retain(|i| i.len() as f32 > LEAST * map.data.len() as f32);
    islands.sort_by_key(|i| std::cmp::Reverse(i.len()));
    islands.truncate(MOST);
    let (sx, sy) = (pw / map.width as f32, ph / map.height as f32);
    islands
        .into_iter()
        .map(|list| {
            let xs = || list.iter().map(|i| i % map.width);
            let ys = || list.iter().map(|i| i / map.width);
            let (x0, x1) = (xs().min().unwrap_or(0), xs().max().unwrap_or(0) + 1);
            let (y0, y1) = (ys().min().unwrap_or(0), ys().max().unwrap_or(0) + 1);
            Bounds {
                x: x0 as f32 * sx,
                y: y0 as f32 * sy,
                w: (x1 - x0) as f32 * sx,
                h: (y1 - y0) as f32 * sy,
            }
        })
        .collect()
}

// --- articulations ----------------------------------------------------------------------

/// RTMPose : une probabilité par demi-point en largeur, une autre en hauteur.
#[allow(clippy::cast_precision_loss)]
fn joints(
    net: &Net,
    pyramid: &Pyramid,
    bounds: Bounds,
    (w, h): (usize, usize),
) -> Result<Vec<Mark>, VisionError> {
    let shape = w as f32 / h as f32;
    let (mut width, mut height) = (bounds.w * 1.25, bounds.h * 1.25);
    if width / height > shape {
        height = width / shape;
    } else {
        width = height * shape;
    }
    let (x, y) = bounds.center();
    let frame = Frame {
        x,
        y,
        width,
        height,
        turn: 0.0,
    };
    let out = net.run(planes(&pyramid.cut(frame, w, h), MEAN, SPREAD))?;
    let [xs, ys] = out.as_slice() else {
        return Ok(Vec::new());
    };
    Ok(xs
        .chunks_exact(2 * w)
        .zip(ys.chunks_exact(2 * h))
        .map(|(a, b)| {
            let ((u, p), (v, q)) = (peak(a), peak(b));
            let (x, y) = frame.to_picture(u / a.len() as f32, v / b.len() as f32);
            Mark {
                x,
                y,
                trust: p.min(q),
            }
        })
        .collect())
}

/// Sommet d'une courbe, affiné par ses voisins.
#[allow(clippy::cast_precision_loss)]
fn peak(v: &[f32]) -> (f32, f32) {
    let (at, top) =
        v.iter().enumerate().fold(
            (0, f32::MIN),
            |best, (i, v)| if *v > best.1 { (i, *v) } else { best },
        );
    let (mut sum, mut place) = (0.0, 0.0);
    for (i, v) in v
        .iter()
        .enumerate()
        .skip(at.saturating_sub(1))
        .take(2 + at.min(1))
    {
        let weight = v.max(0.0);
        sum += weight;
        place += weight * i as f32;
    }
    (if sum > 0.0 { place / sum } else { at as f32 }, top)
}

fn middle(a: Mark, b: Mark) -> (f32, f32) {
    ((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

fn apart(a: Mark, b: Mark) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

// --- personnes --------------------------------------------------------------------------

#[allow(clippy::too_many_lines)]
fn look_at_people(
    dir: &Path,
    pyramid: &Pyramid,
    guide: &Guide,
    person: &Map,
    people: &[Bounds],
) -> Result<Vec<Found>, VisionError> {
    let size = pyramid.size();
    let body = Net::load(dir, Model::Body, [1, 3, 256, 192])?;
    let real = Net::load(dir, Model::Face, [1, 256, 256, 3])?;
    let mut bodies = Vec::new();
    for bounds in people {
        let marks = joints(&body, pyramid, *bounds, (192, 256))?;
        let mut face = None;
        for frame in head_frames(&marks, *bounds) {
            face = real_face(&real, pyramid, frame)?;
            if let Some(face) = &mut face {
                // Un dessin réaliste trompe le premier réseau : ses aplats le trahissent.
                face.drawn = flatness(pyramid, face) > 0.28;
                break;
            }
        }
        bodies.push((*bounds, marks, face));
    }
    drop((body, real));
    // Visages dessinés, seulement pour ceux que le premier réseau n'a pas vus.
    if bodies.iter().any(|(_, _, face)| face.is_none()) {
        let drawn = Net::load(dir, Model::DrawnFace, [1, 3, 256, 256])?;
        for (bounds, marks, face) in &mut bodies {
            if face.is_none() {
                *face = drawn_face(&drawn, pyramid, &head_frames(marks, *bounds))?;
            }
        }
    }

    let parts = Net::load(dir, Model::Parts, [1, 3, PARTS_SIDE, PARTS_SIDE])?;
    let gate = guide.spread(person);
    let mut hair = vec![0.0f32; guide.width * guide.height];
    let mut cloth = hair.clone();
    let (mut eyes, mut faces, mut chests) = (Vec::new(), Vec::new(), Vec::new());
    let mut sure_faces = true;
    // Zones des vrais visages, déjà triées ; celles des visages dessinés vont à part.
    let (mut real_hair, mut real_cloth) = (hair.clone(), hair.clone());
    let mut drawn_faces = Vec::new();
    let mut drawn_sure = true;
    for (bounds, marks, face) in &bodies {
        // Le réseau des parties ne connaît que les dessins : sur une photo, la silhouette et
        // les couleurs font mieux. De dos, il propose, sans certitude.
        let head = match face {
            Some(f) if f.drawn => Some((f.x, f.y, f.half.1 * 2.0)),
            Some(f) => {
                dress_real(guide, &gate, size, f, &mut real_hair, &mut real_cloth);
                None
            }
            None => {
                let seen = marks.len() > 6 && marks[..7].iter().all(|m| m.trust > 0.3);
                drawn_sure &= !seen;
                head_frames(marks, *bounds)
                    .into_iter()
                    .next()
                    .filter(|_| seen)
                    .map(|frame| (frame.x, frame.y, frame.height / 1.6))
            }
        };
        if let Some((x, y, tall)) = head {
            dress(
                &parts,
                pyramid,
                guide,
                *bounds,
                (x, y, tall),
                [&mut hair, &mut cloth],
            )?;
        }
        if let Some(face) = face {
            sure_faces &= face.sure;
            let place = to_point(size, face.x, face.y, face.half.0, face.half.1 / face.half.0);
            if face.drawn {
                drawn_faces.push(place);
            }
            faces.push(place);
            for eye in &face.eyes {
                eyes.push(to_point(size, eye.x, eye.y, eye.half, eye.ratio));
            }
        }
        chests.extend(chest(size, marks, face.as_ref(), *bounds));
    }

    let mut found = Vec::new();
    for map in [&mut hair, &mut cloth] {
        for (v, gate) in map.iter_mut().zip(&gate) {
            *v *= ((gate - 0.12) / 0.25).clamp(0.0, 1.0);
        }
    }
    if let Some(face) = drawn_faces.first() {
        sort_by_color(guide, *face, false, &mut hair, &mut cloth);
    }
    for (map, real) in [(&mut hair, real_hair), (&mut cloth, real_cloth)] {
        for (v, real) in map.iter_mut().zip(real) {
            *v = v.max(real);
        }
    }
    for (subject, map) in [(Subject::Hair, hair), (Subject::Clothes, cloth)] {
        let (mut on, mut sum) = (0.0f32, 0.0f32);
        for v in map.iter().filter(|v| **v > 0.5) {
            on += 1.0;
            sum += v;
        }
        let mut mask = guide.mask(&map, 0.0004);
        if subject == Subject::Hair && !faces.is_empty() {
            near_a_face(&mut mask, &faces);
        }
        if mask.coverage() > 0.0015 {
            found.push(Found {
                subject,
                place: Place::Area(mask),
                sure: drawn_sure && sum / on.max(1.0) > 0.75,
            });
        }
    }
    for (subject, mut points) in [
        (Subject::Eyes, eyes),
        (Subject::Face, faces),
        (Subject::Chest, chests),
    ] {
        points.truncate(MAX_POINTS);
        if !points.is_empty() {
            found.push(Found {
                subject,
                place: Place::Points(points),
                sure: sure_faces,
            });
        }
    }
    Ok(found)
}

fn to_point((pw, ph): (f32, f32), x: f32, y: f32, half: f32, ratio: f32) -> Point {
    Point {
        x: x / pw,
        y: y / ph,
        radius: half / ph,
        ratio,
    }
}

/// Endroits où chercher la tête, du plus probable au moins probable.
fn head_frames(marks: &[Mark], bounds: Bounds) -> Vec<Frame> {
    let mut frames = Vec::new();
    if let [nose, left, right, left_ear, right_ear, ls, rs, ..] = marks {
        let seen: Vec<&Mark> = [nose, left, right]
            .into_iter()
            .filter(|m| m.trust > 0.3)
            .collect();
        if seen.len() == 3 {
            #[allow(clippy::cast_precision_loss)]
            let n = seen.len() as f32;
            let x = seen.iter().map(|m| m.x).sum::<f32>() / n;
            let y = seen.iter().map(|m| m.y).sum::<f32>() / n;
            let mut side = apart(*left, *right) * 4.2;
            if left_ear.trust > 0.3 && right_ear.trust > 0.3 {
                side = side.max(apart(*left_ear, *right_ear) * 1.9);
            }
            if ls.trust > 0.3 && rs.trust > 0.3 {
                side = side.max(apart(*ls, *rs) * 0.75);
            }
            let turn = (left.y - right.y).atan2(left.x - right.x);
            // Vu de dos ou de travers, gauche et droite s'inversent : on ne penche pas.
            let turn = if turn.abs() < 0.9 { turn } else { 0.0 };
            for scale in [1.0, 1.45, 0.75] {
                frames.push(Frame {
                    turn,
                    ..Frame::square(x, y, side * scale)
                });
            }
        }
    }
    let short = bounds.w.min(bounds.h);
    let (x, _) = bounds.center();
    for part in [1.0, 0.65, 0.42] {
        let side = short * part;
        for aside in [0.0, -0.22, 0.22] {
            if part > 0.9 && aside != 0.0 {
                continue;
            }
            frames.push(Frame::square(
                x + aside * bounds.w,
                bounds.y + side * 0.52,
                side * 1.15,
            ));
        }
    }
    frames.retain(|f| f.width > 24.0);
    frames
}

/// Coins, paupière du haut et du bas de chaque œil, dans les 478 points du visage.
const REAL_EYES: [([usize; 2], [usize; 3], [usize; 3]); 2] = [
    ([33, 133], [158, 159, 160], [144, 145, 153]),
    ([362, 263], [385, 386, 387], [373, 374, 380]),
];
/// Haut, menton et côtés du visage.
const REAL_OVAL: [usize; 4] = [10, 152, 234, 454];

#[allow(clippy::cast_precision_loss)]
fn real_face(net: &Net, pyramid: &Pyramid, first: Frame) -> Result<Option<Face>, VisionError> {
    let ask = |frame: Frame| -> Result<Option<(f32, Vec<Mark>)>, VisionError> {
        let colors = pyramid.cut(frame, 256, 256);
        let input = colors.iter().flatten().map(|v| v / 255.0).collect();
        let out = net.run(input)?;
        let (Some(points), Some(score)) = (out.first(), out.get(1).and_then(|s| s.first())) else {
            return Ok(None);
        };
        let marks = points
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| {
                let (x, y) = frame.to_picture(p[0] / 256.0, p[1] / 256.0);
                Mark {
                    x,
                    y,
                    trust: *score,
                }
            })
            .collect();
        Ok(Some((*score, marks)))
    };
    let Some((score, marks)) = ask(first)? else {
        return Ok(None);
    };
    tracing::debug!(
        score,
        x = first.x,
        y = first.y,
        cote = first.width,
        "vrai visage ?"
    );
    if score < 0.5 || marks.len() < 468 {
        return Ok(None);
    }
    // Second passage, bien cadré et redressé : les paupières tombent juste.
    let [top, chin, side_a, side_b] = REAL_OVAL.map(|i| marks[i]);
    let turn = (marks[263].y - marks[33].y).atan2(marks[263].x - marks[33].x);
    let (x, y) = {
        let (a, b) = (middle(top, chin), middle(side_a, side_b));
        ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0)
    };
    let side = apart(top, chin).max(apart(side_a, side_b)) * 1.5;
    let better = ask(Frame {
        turn,
        ..Frame::square(x, y, side)
    })?;
    let (score, marks) = match better {
        Some((again, marks)) if again >= score * 0.8 => (again, marks),
        _ => (score, marks),
    };
    let [top, chin, side_a, side_b] = REAL_OVAL.map(|i| marks[i]);
    let (wide, tall) = (apart(side_a, side_b), apart(top, chin));
    let (x, y) = middle(top, chin);
    let mut eyes = Vec::new();
    for ([a, b], up, low) in REAL_EYES {
        let (a, b) = (marks[a], marks[b]);
        let mean = |list: [usize; 3]| list.iter().map(|i| marks[*i].y).sum::<f32>() / 3.0;
        let width = apart(a, b);
        let open = (mean(low) - mean(up)).abs();
        let ratio = open / width.max(1.0);
        // Œil fermé, ou de profil : ni clignement ni regard.
        if ratio < 0.16 || width < 0.12 * wide || width < 5.0 {
            continue;
        }
        eyes.push(Eye {
            x: f32::midpoint(a.x, b.x),
            y: f32::midpoint(mean(low), mean(up)),
            half: width * 0.52,
            ratio: ratio * 1.08,
        });
    }
    Ok(Some(Face {
        x,
        y,
        half: (wide * 0.56, tall * 0.56),
        eyes,
        sure: score > 0.75,
        drawn: false,
    }))
}

/// Yeux du visage dessiné, dans ses 28 points.
const DRAWN_EYES: [std::ops::Range<usize>; 2] = [11..17, 17..23];

#[allow(clippy::cast_precision_loss)]
fn drawn_face(net: &Net, pyramid: &Pyramid, frames: &[Frame]) -> Result<Option<Face>, VisionError> {
    let ask = |frame: Frame| -> Result<(f32, Vec<Mark>), VisionError> {
        let out = net.run(planes(&pyramid.cut(frame, 256, 256), MEAN, SPREAD))?;
        let marks: Vec<Mark> = out
            .first()
            .map(|out| {
                out.as_chunks::<{ 64 * 64 }>()
                    .0
                    .iter()
                    .map(|map| {
                        let (u, v, trust) = summit(map);
                        let (x, y) = frame.to_picture((u + 0.5) / 64.0, (v + 0.5) / 64.0);
                        Mark { x, y, trust }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut trusts: Vec<f32> = marks.iter().map(|m| m.trust).collect();
        trusts.sort_by(f32::total_cmp);
        // Les points du tiers le moins bon : un vrai visage les a presque tous.
        let trust = trusts.get(trusts.len() / 3).copied().unwrap_or(0.0);
        Ok((trust, marks))
    };
    let mut best: Option<(f32, Vec<Mark>)> = None;
    for frame in frames {
        let mut frame = Frame {
            turn: 0.0,
            ..*frame
        };
        // Les points trouvés recadrent la recherche.
        for _ in 0..3 {
            let (trust, marks) = ask(frame)?;
            tracing::debug!(
                trust,
                x = frame.x,
                y = frame.y,
                cote = frame.width,
                "visage dessiné ?"
            );
            if marks.len() < 28 || trust < 0.2 {
                break;
            }
            let bounds = around(&marks);
            let (x, y) = bounds.center();
            let next = Frame::square(x, y - 0.05 * bounds.h, bounds.w.max(bounds.h) * 1.35);
            let still =
                (next.width - frame.width).abs() + (next.x - frame.x).abs() < 0.06 * frame.width;
            if best.as_ref().is_none_or(|(t, _)| trust > *t) {
                best = Some((trust, marks));
            }
            if still || next.width < 24.0 {
                break;
            }
            frame = next;
        }
        if best.as_ref().is_some_and(|(t, _)| *t > 0.7) {
            break;
        }
    }
    let Some((trust, marks)) = best.filter(|(t, _)| *t > 0.45) else {
        return Ok(None);
    };
    let bounds = around(&marks);
    let mut eyes = Vec::new();
    for range in DRAWN_EYES {
        let eye = &marks[range];
        if eye.iter().map(|m| m.trust).sum::<f32>() / (eye.len() as f32) < 0.5 {
            continue;
        }
        let b = around(eye);
        let ratio = b.h / b.w.max(1.0);
        if ratio < 0.2 || b.w < 5.0 {
            continue;
        }
        let (x, y) = b.center();
        eyes.push(Eye {
            x,
            y,
            half: b.w * 0.54,
            ratio: ratio.min(2.2),
        });
    }
    // Les 28 points s'arrêtent aux sourcils : le crâne est au-dessus.
    let tall = bounds.h * 1.45;
    Ok(Some(Face {
        x: bounds.x + bounds.w / 2.0,
        y: bounds.y + bounds.h - tall / 2.0,
        half: (bounds.w * 0.58, tall * 0.54),
        eyes,
        sure: trust > 0.55,
        drawn: true,
    }))
}

fn around(marks: &[Mark]) -> Bounds {
    let fold = |f: fn(&Mark) -> f32| {
        marks
            .iter()
            .map(f)
            .fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)))
    };
    let ((x0, x1), (y0, y1)) = (fold(|m| m.x), fold(|m| m.y));
    Bounds {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    }
}

/// Sommet d'une carte de 64 × 64, affiné par ses voisins.
#[allow(clippy::cast_precision_loss)]
fn summit(map: &[f32]) -> (f32, f32, f32) {
    let (at, top) = map.iter().enumerate().fold(
        (0, f32::MIN),
        |b, (i, v)| if *v > b.1 { (i, *v) } else { b },
    );
    let (cx, cy) = (at % 64, at / 64);
    let (mut sum, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for y in cy.saturating_sub(2)..(cy + 3).min(64) {
        for x in cx.saturating_sub(2)..(cx + 3).min(64) {
            let v = map[y * 64 + x].max(0.0);
            sum += v;
            sx += v * x as f32;
            sy += v * y as f32;
        }
    }
    if sum > 0.0 {
        (sx / sum, sy / sum, top)
    } else {
        (cx as f32, cy as f32, top)
    }
}

// --- cheveux et vêtements ---------------------------------------------------------------

const PARTS_SIDE: usize = 512;
const HAIR: usize = 1;
const CLOTH: usize = 6;

/// Colorie la silhouette. Le réseau voit le mieux quand la tête occupe le tiers du cadre ;
/// un second regard, plus large, couvre le reste du corps.
fn dress(
    net: &Net,
    pyramid: &Pyramid,
    guide: &Guide,
    bounds: Bounds,
    (x, y, tall): (f32, f32, f32),
    maps: [&mut Vec<f32>; 2],
) -> Result<(), VisionError> {
    let near = Frame::square(x, y + tall * 0.55, tall * 3.2);
    let (cx, cy) = bounds.center();
    let whole = Frame::square(cx, cy, bounds.w.max(bounds.h) * 1.15);
    let mut looks = Vec::new();
    if whole.width > near.width * 1.15 {
        looks.push(whole);
    }
    looks.push(near);
    let [hair, cloth] = maps;
    for frame in looks {
        let colors = pyramid.cut(frame, PARTS_SIDE, PARTS_SIDE);
        let out = net
            .run(planes(&colors, [0.0; 3], [255.0; 3]))?
            .swap_remove(0);
        let n = PARTS_SIDE * PARTS_SIDE;
        for (map, class) in [(&mut *hair, HAIR), (&mut *cloth, CLOTH)] {
            let part = Map {
                width: PARTS_SIDE,
                height: PARTS_SIDE,
                data: out[class * n..(class + 1) * n].to_vec(),
            };
            lay(map, guide, pyramid.size(), frame, &part);
        }
    }
    Ok(())
}

/// Part du visage peinte en aplats : la peau d'une photo ou d'un tableau a du grain.
#[allow(clippy::cast_precision_loss)]
fn flatness(pyramid: &Pyramid, face: &Face) -> f32 {
    const SIDE: usize = 96;
    let colors = pyramid.cut(Frame::square(face.x, face.y, face.half.1 * 1.2), SIDE, SIDE);
    let mut flat = 0usize;
    for y in 0..SIDE - 1 {
        for x in 0..SIDE - 1 {
            let i = y * SIDE + x;
            let step: f32 = (0..3)
                .map(|k| {
                    (colors[i][k] - colors[i + 1][k]).abs()
                        + (colors[i][k] - colors[i + SIDE][k]).abs()
                })
                .sum();
            flat += usize::from(step < 6.0);
        }
    }
    flat as f32 / ((SIDE - 1) * (SIDE - 1)) as f32
}

/// Cheveux et vêtements d'une photo : la silhouette autour du visage et sous le menton,
/// départagée ensuite par les couleurs (mèches, habit, peau).
#[allow(clippy::cast_precision_loss)]
fn dress_real(
    guide: &Guide,
    gate: &[f32],
    (pw, ph): (f32, f32),
    face: &Face,
    hair: &mut [f32],
    cloth: &mut [f32],
) {
    let mut own_hair = vec![0.0f32; hair.len()];
    let mut own_cloth = own_hair.clone();
    for y in 0..guide.height {
        for x in 0..guide.width {
            let i = y * guide.width + x;
            let body = ((gate[i] - 0.25) / 0.3).clamp(0.0, 1.0);
            if body <= 0.0 {
                continue;
            }
            // En demi-visages : (0, 1) est le menton.
            let dx = ((x as f32 + 0.5) / guide.width as f32 * pw - face.x) / face.half.0;
            let dy = ((y as f32 + 0.5) / guide.height as f32 * ph - face.y) / face.half.1;
            let out = dx.hypot(dy);
            if out < 0.95 {
                continue;
            }
            if dy < 1.0 && dx.abs() < 2.3 && dy > -2.4 {
                own_hair[i] = body;
            } else if dy < 4.5 && dx.abs() < 2.3 {
                own_hair[i] = 0.4 * body;
            } else if dy > -2.4 && dy < 1.3 && dx.abs() < 7.0 {
                // Mèches au vent, loin de la tête : la couleur doit être la même.
                own_hair[i] = 0.6 * body;
            }
            if dy > 1.2 || dx.abs() > 2.0 {
                own_cloth[i] = body * ((dy - 0.8) / 0.5).clamp(0.0, 1.0);
            }
        }
    }
    let place = to_point(
        (pw, ph),
        face.x,
        face.y,
        face.half.0,
        face.half.1 / face.half.0,
    );
    sort_by_color(guide, place, true, &mut own_hair, &mut own_cloth);
    for (map, own) in [(hair, own_hair), (cloth, own_cloth)] {
        for (v, own) in map.iter_mut().zip(own) {
            *v = v.max(own);
        }
    }
}

/// Garde les mèches qui touchent une tête : le reste est une erreur.
#[allow(clippy::cast_precision_loss)]
fn near_a_face(mask: &mut Mask, faces: &[Point]) {
    let (w, h) = (mask.width as f32, mask.height as f32);
    for island in mask.islands(true) {
        let touches = island.iter().any(|i| {
            let x = ((i % mask.width as usize) as f32 + 0.5) / w;
            let y = ((i / mask.width as usize) as f32 + 0.5) / h;
            faces.iter().any(|f| {
                let dx = (x - f.x) * w / h / f.radius;
                let dy = (y - f.y) / (f.radius * f.ratio);
                dx.hypot(dy) < 1.5
            })
        });
        if !touches {
            for i in island {
                mask.data[i] = 0;
            }
        }
    }
}

/// Le réseau confond parfois une cape avec une chevelure. La couleur tranche : celle des
/// mèches au-dessus du visage contre celle de l'habit sous le menton.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn sort_by_color(guide: &Guide, face: Point, photo: bool, hair: &mut [f32], cloth: &mut [f32]) {
    const BINS: usize = 10;
    let bin = |i: usize| {
        let c = |k: usize| ((guide.rgb[k][i] * BINS as f32) as usize).min(BINS - 1);
        (c(0) * BINS + c(1)) * BINS + c(2)
    };
    let aspect = guide.width as f32 / guide.height as f32;
    let (mut top, mut low) = (vec![0.0f32; BINS.pow(3)], vec![0.0f32; BINS.pow(3)]);
    let (mut tops, mut lows) = (0.0f32, 0.0f32);
    let (mut skin, mut skins) = (vec![0.0f32; BINS.pow(3)], 0.0f32);
    let tall = face.radius * face.ratio;
    for y in 0..guide.height {
        for x in 0..guide.width {
            let i = y * guide.width + x;
            let dx = ((x as f32 + 0.5) / guide.width as f32 - face.x) * aspect / face.radius;
            let dy = ((y as f32 + 0.5) / guide.height as f32 - face.y) / tall;
            // Joues, nez et front, sans les yeux ni la bouche au bord de l'ovale.
            if photo && dx.hypot(dy) < 0.75 {
                skin[bin(i)] += 1.0;
                skins += 1.0;
            }
            if hair[i] > 0.7 && dy < 0.3 && dx.abs() < 1.9 && dy > -2.2 {
                top[bin(i)] += 1.0;
                tops += 1.0;
            } else if hair[i].max(cloth[i]) > 0.5 && dy > 1.7 {
                // Une longue chevelure descend aussi sous le menton : elle garde sa couleur
                // du dessus, donc ne se retrouve pas ici en majorité.
                let share = cloth[i] / (hair[i] + cloth[i]);
                low[bin(i)] += 0.15 + share;
                lows += 0.15 + share;
            }
        }
    }
    if tops < 60.0 || lows < 60.0 {
        return;
    }
    // Un peu de flou entre cases voisines : les dégradés ne tombent pas dans un trou.
    let soften = |bins: &[f32], sum: f32| -> Vec<f32> {
        let mut out = vec![1e-5f32; bins.len()];
        for (i, v) in bins.iter().enumerate().filter(|(_, v)| **v > 0.0) {
            let at = [i / BINS / BINS, i / BINS % BINS, i % BINS];
            for r in at[0].saturating_sub(1)..(at[0] + 2).min(BINS) {
                for g in at[1].saturating_sub(1)..(at[1] + 2).min(BINS) {
                    for b in at[2].saturating_sub(1)..(at[2] + 2).min(BINS) {
                        let far = r.abs_diff(at[0]) + g.abs_diff(at[1]) + b.abs_diff(at[2]);
                        out[(r * BINS + g) * BINS + b] += v / sum * 0.35f32.powi(far as i32);
                    }
                }
            }
        }
        out
    };
    let (top, low) = (soften(&top, tops), soften(&low, lows));
    let skin = soften(&skin, skins.max(1.0));
    for i in 0..hair.len() {
        let both = hair[i] + cloth[i];
        if both < 0.1 {
            continue;
        }
        let (a, b) = (top[bin(i)], low[bin(i)]);
        let color = a / (a + b);
        // Une couleur jamais vue près du crâne n'est pas celle des cheveux.
        let color = if photo { color * a / (a + 4e-4) } else { color };
        let (h, c) = (hair[i] * color, cloth[i].max(0.12) * (1.0 - color));
        let share = h / (h + c).max(1e-6);
        // La peau (cou, mains, oreilles) n'est ni l'un ni l'autre.
        let bare = if photo {
            let s = skin[bin(i)];
            ((s / (s + a.max(b)) - 0.45) / 0.2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let all = both.min(1.0) * (1.0 - bare);
        (hair[i], cloth[i]) = (all * share, all * (1.0 - share));
    }
}

/// Pose une carte à sa place dans l'image ; son bord se fond dans ce qui y était.
#[allow(clippy::cast_precision_loss)]
fn lay(map: &mut [f32], guide: &Guide, (pw, ph): (f32, f32), frame: Frame, part: &Map) {
    for y in 0..guide.height {
        for x in 0..guide.width {
            let (u, v) = frame.inside(
                (x as f32 + 0.5) / guide.width as f32 * pw,
                (y as f32 + 0.5) / guide.height as f32 * ph,
            );
            let inside = u.min(v).min(1.0 - u).min(1.0 - v);
            if inside > 0.0 {
                let share = (inside / 0.06).min(1.0);
                let old = &mut map[y * guide.width + x];
                *old += (part.at(u, v) - *old) * share;
            }
        }
    }
}

/// Poitrine : entre les épaules, un peu plus bas.
fn chest(size: (f32, f32), marks: &[Mark], face: Option<&Face>, bounds: Bounds) -> Option<Point> {
    let shoulders = marks.get(5).zip(marks.get(6)).map(|(a, b)| (*a, *b));
    if let Some((a, b)) = shoulders.filter(|(a, b)| a.trust.min(b.trust) > 0.35) {
        let wide = apart(a, b);
        let (x, y) = middle(a, b);
        // De profil, les épaules se superposent : la taille du visage sert de repère.
        let wide = wide.max(face.map_or(0.0, |f| f.half.0 * 2.2));
        if y < size.1 * 0.93 && wide > 12.0 {
            // Portrait coupé sous les épaules : le centre reste dans l'image.
            let center = (y + wide * 0.42).min(size.1 - wide * 0.15).max(y);
            return Some(to_point(size, x, center, wide * 0.62, 1.0));
        }
        return None;
    }
    // Corps caché par un habit : juste sous le menton.
    let face = face?;
    let y = face.y + face.half.1 * 2.5;
    let below = bounds.y + bounds.h - y > face.half.1 * 0.6;
    (below && y < size.1).then(|| to_point(size, face.x, y, face.half.0 * 2.0, 0.9))
}

// --- animaux ----------------------------------------------------------------------------

fn look_at_animals(
    dir: &Path,
    pyramid: &Pyramid,
    animals: &[Bounds],
) -> Result<Vec<Found>, VisionError> {
    let size = pyramid.size();
    let net = Net::load(dir, Model::Animal, [1, 3, 256, 256])?;
    let (mut bodies, mut tails) = (Vec::new(), Vec::new());
    for bounds in animals {
        let marks = joints(&net, pyramid, *bounds, (256, 256))?;
        // AP-10K : 3 cou, 4 base de la queue, 5 et 8 épaules, 11 et 14 hanches.
        let trusted = |i: usize| marks.get(i).copied().filter(|m| m.trust > 0.35);
        let front = trusted(5).or(trusted(8)).or(trusted(3));
        let back = trusted(11).or(trusted(14)).or(trusted(4));
        if let (Some(front), Some(back)) = (front, back) {
            let long = apart(front, back);
            if long > 0.12 * bounds.w.max(bounds.h) {
                let (x, y) = middle(front, back);
                bodies.push(to_point(size, x, y, long * 0.60, 0.8));
            }
        } else {
            let (x, y) = bounds.center();
            bodies.push(to_point(size, x, y, bounds.w.min(bounds.h) * 0.36, 0.9));
        }
        if let Some(tail) = trusted(4) {
            tails.push(to_point(
                size,
                tail.x,
                tail.y,
                bounds.w.max(bounds.h) * 0.3,
                1.0,
            ));
        }
    }
    let mut found = Vec::new();
    if !bodies.is_empty() {
        found.push(Found {
            subject: Subject::Chest,
            place: Place::Points(bodies),
            sure: true,
        });
    }
    if !tails.is_empty() {
        found.push(Found {
            subject: Subject::Custom,
            place: Place::Points(tails),
            sure: false,
        });
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_peak_is_found_between_two_samples() {
        let (at, top) = peak(&[0.0, 0.1, 0.8, 0.8, 0.1]);
        assert!((2.0..3.0).contains(&at) && (top - 0.8).abs() < 1e-6);
        let mut map = vec![0.0; 64 * 64];
        map[20 * 64 + 30] = 1.0;
        map[20 * 64 + 31] = 0.5;
        let (x, y, top) = summit(&map);
        assert!((x - 30.33).abs() < 0.01 && (y - 20.0).abs() < 1e-4 && top > 0.99);
    }

    #[test]
    fn silhouettes_come_back_in_picture_points() {
        let mut map = Map {
            width: 40,
            height: 20,
            data: vec![0.0; 800],
        };
        for y in 5..15 {
            for x in 10..20 {
                map.data[y * 40 + x] = 0.9;
            }
        }
        map.data[0] = 0.9; // miette
        let found = silhouettes(&map, (400.0, 200.0));
        assert_eq!(found.len(), 1);
        let b = found[0];
        assert_eq!((b.x, b.y, b.w, b.h), (100.0, 50.0, 100.0, 100.0));
    }

    #[test]
    fn hair_stays_near_a_head() {
        let mut mask = Mask {
            width: 100,
            height: 100,
            data: vec![0; 10_000],
        };
        for (x, y) in [(50, 28), (90, 90)] {
            for dy in 0..6 {
                for dx in 0..6 {
                    mask.data[(y + dy) * 100 + x + dx] = 255;
                }
            }
        }
        let face = Point {
            x: 0.5,
            y: 0.45,
            radius: 0.1,
            ratio: 1.3,
        };
        near_a_face(&mut mask, &[face]);
        assert_eq!(mask.data[30 * 100 + 52], 255);
        assert_eq!(mask.data[92 * 100 + 92], 0);
    }

    #[test]
    fn a_photo_is_split_by_its_colors() {
        // Cheveux noirs, peau claire, habit rouge, fond bleu.
        let (w, h) = (200u32, 200u32);
        let mut picture = Picture::plain(w, h, [40, 60, 200]);
        let mut gate = vec![0.0f32; (w * h) as usize];
        for y in 0..200usize {
            for x in 0..200usize {
                let (dx, dy) = ((x as f32 - 100.0) / 24.0, (y as f32 - 70.0) / 32.0);
                let color = if dx.hypot(dy) < 1.0 || (dx.abs() < 0.45 && (0.0..1.6).contains(&dy)) {
                    [225, 180, 155]
                } else if dx.hypot(dy) < 1.5 && dy < 0.9 {
                    [25, 20, 18]
                } else if dy > 1.4 && dx.abs() < 2.5 {
                    [190, 30, 35]
                } else {
                    continue;
                };
                gate[y * 200 + x] = 1.0;
                picture.rgba[(y * 200 + x) * 4..][..3].copy_from_slice(&color);
            }
        }
        let guide = Guide::new(&picture);
        assert_eq!((guide.width, guide.height), (200, 200));
        let face = Face {
            x: 100.0,
            y: 70.0,
            half: (24.0, 32.0),
            eyes: Vec::new(),
            sure: true,
            drawn: false,
        };
        let (mut hair, mut cloth) = (vec![0.0; 40_000], vec![0.0; 40_000]);
        dress_real(&guide, &gate, (200.0, 200.0), &face, &mut hair, &mut cloth);
        let at = |map: &[f32], x: usize, y: usize| map[y * 200 + x];
        assert!(at(&hair, 100, 30) > 0.7, "mèches au-dessus du front");
        assert!(at(&cloth, 100, 150) > 0.7, "habit sous le menton");
        assert!(at(&hair, 100, 150) < 0.2 && at(&cloth, 100, 30) < 0.2);
        assert!(at(&hair, 100, 70) + at(&cloth, 100, 70) < 0.1, "visage");
        assert!(at(&hair, 100, 112) + at(&cloth, 100, 112) < 0.3, "cou");
        assert!(at(&cloth, 10, 150) < 0.1, "fond");
    }

    #[test]
    fn the_head_is_searched_where_the_body_says() {
        let bounds = Bounds {
            x: 100.0,
            y: 100.0,
            w: 200.0,
            h: 600.0,
        };
        // Sans articulations : en haut de la silhouette.
        assert!(head_frames(&[], bounds).iter().all(|f| f.y < 320.0));
        let mark = |x, y| Mark { x, y, trust: 0.9 };
        let mut marks = vec![mark(200.0, 180.0), mark(220.0, 160.0), mark(180.0, 160.0)];
        marks.extend([
            mark(240.0, 165.0),
            mark(160.0, 165.0),
            mark(270.0, 280.0),
            mark(130.0, 280.0),
        ]);
        let first = head_frames(&marks, bounds)[0];
        assert!((first.x - 200.0).abs() < 1.0 && first.width > 140.0 && first.turn.abs() < 0.01);
    }
}
