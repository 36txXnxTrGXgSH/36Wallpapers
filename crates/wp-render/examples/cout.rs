//! Coût de chaque effet sur la carte graphique, seul, en 3440 × 1440 (ms par image).
//!
//! `cargo run --release -p wp-render --example cout [-- logiciel|carte 240x135]`

use std::sync::Arc;

use wp_render::scene::{ScenePainter, measure};
use wp_render::{Backend, GpuContext};
use wp_scene::catalog::EFFECTS;
use wp_scene::stage::{Inputs, Stage};
use wp_scene::{Background, Layer, presets, sample};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let software = std::env::args().nth(1).is_some_and(|a| a == "logiciel");
    let gpu = if software {
        GpuContext::software()?
    } else {
        GpuContext::new(Backend::Dx12)?
    };
    // Taille au choix (« 240x135 ») : dit si le coût vient du nombre de points.
    let size = std::env::args()
        .nth(2)
        .and_then(|a| {
            a.split_once('x')
                .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        })
        .unwrap_or(if software { (960, 540) } else { (3440, 1440) });
    println!("{} — {} × {}", gpu.describe(), size.0, size.1);
    let base = sample::scene(1920, 1080)?;
    let mut list: Vec<(String, wp_scene::Bundle)> = vec![("image seule".into(), base.clone())];
    for e in EFFECTS {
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
        list.push((e.id.into(), bundle));
    }
    for style in [
        presets::Style::Calm,
        presets::Style::Natural,
        presets::Style::Lively,
    ] {
        let mut bundle = base.clone();
        presets::animate(&mut bundle.scene, style);
        list.push((format!("style {style:?}"), bundle));
    }
    let mut costs = Vec::new();
    for (name, bundle) in list {
        let mut painter = ScenePainter::new(
            Arc::clone(&gpu),
            &bundle,
            wgpu::TextureFormat::Rgba8Unorm,
            size,
        )?;
        let mut stage = Stage::default();
        stage.advance(
            &bundle.scene,
            &Inputs {
                dt: 5.0,
                ..Inputs::default()
            },
        );
        let ms = measure(&gpu, &mut painter, size, &stage, 8) * 1000.0;
        costs.push((ms, name));
    }
    costs.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (ms, name) in costs {
        println!("{ms:>7.2} ms  {name}");
    }
    Ok(())
}
