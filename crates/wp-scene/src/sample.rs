//! Paysage d'exemple entièrement calculé (lac de montagne au crépuscule), avec ses zones.
//! Sert de première scène à qui n'a pas d'image, et de modèle aux essais.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use crate::bundle::Bundle;
use crate::catalog::Subject;
use crate::mask::Mask;
use crate::picture::Picture;
use crate::scene::{Background, Point, Scene, Zone};

fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x.wrapping_mul(374_761_393)).wrapping_add(y.wrapping_mul(668_265_263)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65_535.0
}

fn noise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (ix, iy) = (ix as i32, iy as i32);
    let a = hash(ix, iy) + (hash(ix + 1, iy) - hash(ix, iy)) * s(fx);
    let b = hash(ix, iy + 1) + (hash(ix + 1, iy + 1) - hash(ix, iy + 1)) * s(fx);
    a + (b - a) * s(fy)
}

fn fbm(mut x: f32, mut y: f32, octaves: u32) -> f32 {
    let (mut sum, mut a, mut total) = (0.0, 0.5, 0.0);
    for _ in 0..octaves {
        sum += a * noise(x, y);
        total += a;
        (x, y) = (x * 1.62 - y * 1.21 + 9.7, x * 1.21 + y * 1.62 + 3.1);
        a *= 0.5;
    }
    sum / total
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

const SHORE: f32 = 0.62;
const MOON: (f32, f32) = (1.26, 0.20);
const CABIN: (f32, f32) = (0.42, 0.655);

fn sky(x: f32, y: f32) -> [f32; 3] {
    let mut c = mix(
        [0.10, 0.13, 0.33],
        [0.93, 0.56, 0.45],
        (y / SHORE).powf(1.5),
    );
    let d = (x - MOON.0).hypot(y - MOON.1);
    c = mix(c, [0.98, 0.93, 0.80], (-d * 7.0).exp() * 0.45);
    if d < 0.055 {
        let relief = fbm(x * 38.0, y * 38.0, 3);
        c = mix(
            [1.0, 0.97, 0.88],
            [0.83, 0.79, 0.70],
            step(0.45, 0.7, relief) * 0.6,
        );
    }
    let cloud = step(0.50, 0.78, fbm(x * 2.3 + 1.0, y * 6.5, 5));
    let shade = mix(
        [0.42, 0.36, 0.52],
        [1.0, 0.74, 0.62],
        fbm(x * 4.0, y * 11.0 + 4.0, 4),
    );
    mix(c, shade, cloud * 0.80)
}

fn ridge(x: f32, base: f32, high: f32, seed: f32) -> f32 {
    base - high * (fbm(x * 2.1 + seed, seed, 5) * 1.25 - 0.25).max(0.0)
}

/// Couleur du décor au-dessus de la rive, et ce qu'on y voit.
fn land(x: f32, y: f32) -> ([f32; 3], Subject) {
    let mut out = (sky(x, y), Subject::Sky);
    for (base, high, seed, near, far) in [
        (0.60, 0.40, 3.7, [0.36, 0.34, 0.52], [0.72, 0.52, 0.58]),
        (0.605, 0.22, 8.2, [0.18, 0.21, 0.36], [0.40, 0.34, 0.46]),
    ] {
        let top = ridge(x, base, high, seed);
        if y > top {
            let rock = fbm(x * 14.0 + seed, y * 26.0, 4);
            let mut c = mix(near, far, step(top - 0.02, top + 0.20, y) * 0.8);
            c = mix(
                c,
                [0.93, 0.88, 0.95],
                step(0.10, 0.0, y - top) * step(0.42, 0.62, rock) * step(0.44, 0.30, top),
            );
            out = (
                mix(c, [0.0; 3], (rock - 0.5) * 0.35 + 0.05),
                Subject::Custom,
            );
        }
    }
    // Forêt : une rangée de sapins sur la rive.
    for (row, size) in [(0, 0.125f32), (1, 0.085)] {
        let pitch = size * 0.36;
        for k in -1..=1 {
            let cell = (x / pitch).floor() as i32 + k;
            let h = hash(cell, 40 + row);
            if h < 0.16 || (cell as f32 * pitch - CABIN.0).abs() < 0.10 {
                continue;
            }
            let cx = (cell as f32 + 0.5 + (hash(cell, 41 + row) - 0.5) * 0.7) * pitch;
            let tall = size * (0.65 + 0.55 * h);
            let up = (SHORE + 0.008 - y) / tall;
            if !(0.0..=1.0).contains(&up) {
                continue;
            }
            let teeth = 0.78 + 0.22 * ((up * 9.0).fract() * 2.0 - 1.0).abs();
            if (x - cx).abs() < tall * 0.24 * (1.0 - up) * teeth {
                let c = mix(
                    [0.05, 0.12, 0.13],
                    [0.16, 0.25, 0.22],
                    up * 0.8 + fbm(x * 90.0, y * 90.0, 2) * 0.35,
                );
                out = (c, Subject::Foliage);
            }
        }
    }
    cabin(x, y).unwrap_or(out)
}

fn cabin(x: f32, y: f32) -> Option<([f32; 3], Subject)> {
    let (u, v) = (x - CABIN.0, y - CABIN.1);
    // Cheminée, toit, mur, fenêtres.
    if (0.028..0.044).contains(&u) && (-0.130..-0.070).contains(&v) {
        return Some(([0.26, 0.20, 0.21], Subject::Custom));
    }
    if (-0.112..-0.055).contains(&v) && u.abs() < 0.082 - (-0.055 - v) * 0.95 {
        let tile = ((v * 260.0).fract() - 0.5).abs() * 0.10;
        return Some(([0.30 + tile, 0.17 + tile, 0.17 + tile], Subject::Custom));
    }
    if (-0.055..0.0).contains(&v) && u.abs() < 0.066 {
        for w in [-0.034f32, 0.030] {
            if (u - w).abs() < 0.014 && (-0.042..-0.016).contains(&v) {
                let bar = (u - w).abs() < 0.0012 || (v + 0.029).abs() < 0.0012;
                let c = if bar {
                    [0.30, 0.18, 0.12]
                } else {
                    [1.0, 0.80, 0.42]
                };
                return Some((c, Subject::Windows));
            }
        }
        let plank = ((v * 150.0).fract() - 0.5).abs() * 0.16;
        return Some(([0.34 + plank, 0.22 + plank, 0.18 + plank], Subject::Custom));
    }
    None
}

/// Le paysage en `width` × `height`, et ses zones.
pub fn landscape(width: u32, height: u32) -> (Picture, Vec<(Subject, Mask)>) {
    let mut picture = Picture::plain(width, height, [0; 3]);
    let subjects = [
        Subject::Sky,
        Subject::Water,
        Subject::Foliage,
        Subject::Windows,
    ];
    let mut masks: Vec<(Subject, Mask)> = subjects
        .iter()
        .map(|s| (*s, Mask::new(width, height)))
        .collect();
    for py in 0..height {
        for px in 0..width {
            let (x, y) = (px as f32 / height as f32, (py as f32 + 0.5) / height as f32);
            let (mut c, subject) = if y < SHORE + 0.004 * (noise(x * 9.0, 1.0) - 0.5) {
                land(x, y)
            } else {
                // Lac : le paysage retourné, étiré et bleui, strié de vaguelettes.
                let depth = y - SHORE;
                let wave = (noise(x * 9.0, depth * 170.0 / (0.3 + depth * 2.5)) - 0.5) * 0.022;
                let (c, _) = land(x + wave, SHORE - depth * 0.95 - wave.abs());
                let streak = noise(x * 5.0, depth * 260.0 / (0.4 + depth * 3.0));
                let c = mix(c, [0.10, 0.17, 0.33], 0.30 + depth * 0.95);
                (
                    mix(c, [0.86, 0.78, 0.82], step(0.72, 0.95, streak) * 0.22),
                    Subject::Water,
                )
            };
            // Berge du premier plan, en bas à droite.
            let bank = 0.985 - 0.17 * step(0.95, 1.75, x) - 0.03 * fbm(x * 9.0, 7.0, 3);
            let subject = if y > bank {
                let grass = fbm(x * 70.0, y * 16.0, 3);
                c = mix(
                    [0.04, 0.08, 0.09],
                    [0.17, 0.25, 0.17],
                    grass * (1.0 - (y - bank) * 3.0),
                );
                Subject::Foliage
            } else {
                subject
            };
            let i = (py * width + px) as usize;
            for (k, v) in c.iter().enumerate() {
                picture.rgba[i * 4 + k] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            for (s, mask) in &mut masks {
                if *s == subject {
                    mask.data[i] = 255;
                }
            }
        }
    }
    let masks = masks
        .into_iter()
        .map(|(s, m)| {
            let side = Mask::for_picture(width, height);
            (s, m.resized(side.width, side.height))
        })
        .collect();
    (picture, masks)
}

/// La même chose, prête à animer.
pub fn scene(width: u32, height: u32) -> Result<Bundle, crate::BundleError> {
    let (picture, masks) = landscape(width, height);
    let mut bundle = Bundle {
        scene: Scene {
            title: "Lac au crépuscule".into(),
            background: Background::Picture {
                focus: [0.5, 0.5],
                zoom: 1.0,
            },
            ..Scene::default()
        },
        picture: Some(std::sync::Arc::new(picture.to_jpeg(93)?)),
        ..Bundle::default()
    };
    for (subject, mask) in masks {
        let id = format!("{subject:?}").to_lowercase();
        bundle.scene.zones.push(Zone {
            id: id.clone(),
            name: subject.label().fr.into(),
            subject,
            points: vec![],
            unsure: false,
        });
        bundle.areas.insert(id, std::sync::Arc::new(mask));
    }
    let aspect = width as f32 / height as f32;
    for (id, subject, x, y, radius) in [
        ("lune", Subject::Moon, MOON.0, MOON.1, 0.055),
        (
            "cheminee",
            Subject::Chimney,
            CABIN.0 + 0.036,
            CABIN.1 - 0.130,
            0.010,
        ),
    ] {
        bundle.scene.zones.push(Zone {
            id: id.into(),
            name: subject.label().fr.into(),
            subject,
            points: vec![Point {
                x: x / aspect,
                y,
                radius,
                ratio: 1.0,
            }],
            unsure: false,
        });
    }
    Ok(bundle)
}
