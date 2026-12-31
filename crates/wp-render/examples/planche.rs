//! Planche de contrôle : chaque effet sur le paysage d'exemple, dans un dossier au choix.
//!
//! `cargo run --release -p wp-render --example planche -- <dossier> [largeur] [effet…]`

use std::sync::Arc;
use std::time::Instant;

use wp_render::scene::SceneImage;
use wp_render::{Backend, GpuContext};
use wp_scene::catalog::EFFECTS;
use wp_scene::stage::{Inputs, Stage};
use wp_scene::{Background, Bundle, Layer, Picture, presets, sample};

fn stage(bundle: &Bundle, seconds: f32) -> Stage {
    let mut stage = Stage::default();
    stage.seek(&bundle.scene, seconds);
    let mut inputs = Inputs {
        dt: 1.0 / 30.0,
        hour: 21.0,
        mouse: Some((0.7, 0.35)),
        ..Inputs::default()
    };
    inputs.sound.playing = true;
    inputs.sound.volume = 0.6;
    inputs.sound.bass = 0.7;
    inputs.sound.mid = 0.5;
    inputs.sound.treble = 0.4;
    inputs.sound.beat = 0.8;
    inputs.sound.since_beat = 0.15;
    for (i, b) in inputs.sound.bands.iter_mut().enumerate() {
        let x = i as f32;
        *b = (0.55 + 0.35 * (x * 0.9).sin() * (x * 0.37).cos()) * (1.0 - x / 90.0);
    }
    inputs.clicks = vec![(0.35, 0.75)];
    inputs.keys = [false, true, false, true];
    stage.advance(&bundle.scene, &inputs);
    inputs.clicks.clear();
    inputs.keys = [false; 4];
    for i in 0..15 {
        inputs.mouse = Some((0.6 + 0.01 * i as f32, 0.35));
        stage.advance(&bundle.scene, &inputs);
    }
    stage
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let dir = std::path::PathBuf::from(args.next().ok_or("dossier manquant")?);
    let width: u32 = args.next().and_then(|a| a.parse().ok()).unwrap_or(640);
    let only: Vec<String> = args.collect();
    std::fs::create_dir_all(&dir)?;
    let size = (width, width * 9 / 16);
    let gpu = GpuContext::new(Backend::Dx12)?;
    println!("{}", gpu.describe());
    let base = sample::scene(1920, 1080)?;
    let mut sheets: Vec<(String, Picture)> = Vec::new();
    for e in EFFECTS {
        if !only.is_empty() && !only.iter().any(|o| o == e.id) {
            continue;
        }
        let mut bundle = base.clone();
        if e.is_world() {
            bundle.scene.background = Background::World {
                id: e.id.into(),
                settings: Default::default(),
            };
            bundle.scene.zones.clear();
        } else {
            bundle.scene.layers = vec![presets::place(&bundle.scene, Layer::new(e.id))];
        }
        let started = Instant::now();
        let mut image = SceneImage::new(Arc::clone(&gpu), &bundle, size)?;
        let ready = started.elapsed();
        let picture = image.render(&stage(&bundle, 12.0))?;
        println!("{:<12} {:>5} ms", e.id, ready.as_millis());
        sheets.push((e.id.to_owned(), picture));
    }
    if only.is_empty() {
        // Planches de 3 × 4.
        for (n, group) in sheets.chunks(12).enumerate() {
            let (w, h) = size;
            let mut sheet = Picture::plain(w * 3, h * 4, [0; 3]);
            for (i, (_, p)) in group.iter().enumerate() {
                let (cx, cy) = (i as u32 % 3 * w, i as u32 / 3 * h);
                for y in 0..h {
                    let to = (((cy + y) * w * 3 + cx) * 4) as usize;
                    let from = (y * w * 4) as usize;
                    sheet.rgba[to..to + (w * 4) as usize]
                        .copy_from_slice(&p.rgba[from..from + (w * 4) as usize]);
                }
            }
            std::fs::write(dir.join(format!("planche-{n}.jpg")), sheet.to_jpeg(88)?)?;
            println!(
                "planche {n} : {}",
                group
                    .iter()
                    .map(|g| g.0.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
    } else {
        for (id, p) in sheets {
            std::fs::write(dir.join(format!("{id}.jpg")), p.to_jpeg(92)?)?;
        }
    }
    Ok(())
}
