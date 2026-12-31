//! Planche d'une scène à plusieurs instants, pour juger un mouvement sans l'afficher :
//! `cargo run -p wp-render --example film -- <scène.36scene> <sortie.jpg> [secondes…]`

use std::sync::Arc;

use wp_render::scene::SceneImage;
use wp_render::{Backend, GpuContext};
use wp_scene::stage::Stage;
use wp_scene::{Bundle, Picture};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [scene, out, times @ ..] = args.as_slice() else {
        return Err("usage : film <scène> <sortie.jpg> [secondes…]".into());
    };
    let times: Vec<f32> = times.iter().filter_map(|t| t.parse().ok()).collect();
    let bundle = Bundle::load(std::path::Path::new(scene))?;
    let picture = bundle.decode_picture();
    // Même forme que l'image, pour ne rien rogner.
    let height = 480u32;
    let width = (picture.width * height / picture.height.max(1)).clamp(120, 1200) & !1;
    let gpu = GpuContext::new(Backend::Dx12)?;
    let mut image = SceneImage::new(Arc::clone(&gpu), &bundle, (width, height))?;
    let count = u32::try_from(times.len().max(1))?;
    let mut sheet = Picture::plain(width * count, height, [0; 3]);
    for (n, t) in times.iter().enumerate() {
        let mut stage = Stage::default();
        // La souris fait un tour : regard et parallaxe se voient.
        stage.seek(&bundle.scene, *t);
        let shot = image.render(&stage)?;
        for y in 0..height as usize {
            let row = width as usize * 4;
            let to = (y * width as usize * count as usize + n * width as usize) * 4;
            sheet.rgba[to..to + row].copy_from_slice(&shot.rgba[y * row..(y + 1) * row]);
        }
    }
    std::fs::write(out, sheet.to_jpeg(88)?)?;
    Ok(())
}
