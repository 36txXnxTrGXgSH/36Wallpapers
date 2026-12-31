//! Écrit des scènes d'exemple (`.36scene`) avec leur vignette, pour les essais et les
//! captures de présentation : aucune image extérieure, tout est calculé.
//!
//! `cargo run -p wp-render --example scenes -- <dossier>`

use std::sync::Arc;

use wp_render::scene::SceneImage;
use wp_render::{Backend, GpuContext};
use wp_scene::stage::Stage;
use wp_scene::{Bundle, presets, sample};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).ok_or("dossier manquant")?);
    std::fs::create_dir_all(&dir)?;
    let gpu = GpuContext::new(Backend::Dx12)?;
    let mut lake = sample::scene(2560, 1440)?;
    presets::animate(&mut lake.scene, presets::Style::Natural);
    let mut list = vec![lake];
    list.extend(presets::STARTERS.iter().map(|s| Bundle {
        scene: s.scene(),
        ..Bundle::default()
    }));
    for mut bundle in list {
        let mut image = SceneImage::new(Arc::clone(&gpu), &bundle, (960, 540))?;
        let mut stage = Stage::default();
        stage.seek(&bundle.scene, 12.0);
        bundle.preview = Some(image.render(&stage)?.to_jpeg(88)?.into());
        let path = dir.join(format!("{}.{}", bundle.scene.title, wp_scene::EXTENSION));
        bundle.save(&path)?;
        println!("{}", path.display());
    }
    Ok(())
}
