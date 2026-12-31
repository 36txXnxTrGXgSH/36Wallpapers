//! Montre ce que la détection trouve : `detecter <modèles> <dossier de sortie> <image…>`.
//! Chaque image ressort avec ses zones en couleur (rayées si elles ne sont pas sûres).

use wp_scene::Picture;
use wp_scene::catalog::Subject;
use wp_vision::{Detector, Place};

fn color(s: Subject) -> [u8; 3] {
    match s {
        Subject::Sky => [60, 140, 255],
        Subject::Water => [0, 220, 220],
        Subject::Foliage => [60, 220, 60],
        Subject::Fire => [255, 90, 0],
        Subject::Windows => [255, 230, 0],
        Subject::Person => [255, 255, 255],
        Subject::Hair => [255, 0, 200],
        Subject::Clothes => [150, 60, 255],
        Subject::Animal => [255, 170, 90],
        Subject::Moon | Subject::Candle | Subject::Lamp => [255, 255, 120],
        Subject::Eyes => [0, 255, 120],
        Subject::Face => [255, 60, 60],
        _ => [255, 160, 255],
    }
}

#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [models, out, pictures @ ..] = args.as_slice() else {
        return Err("detecter <modèles> <sortie> <image…>".into());
    };
    let detector = Detector::new(std::path::Path::new(models))?;
    for path in pictures {
        let picture = Picture::decode(&std::fs::read(path)?)?;
        let start = std::time::Instant::now();
        let found = detector.scan(&picture)?;
        let name = std::path::Path::new(path)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        println!(
            "{name} {}×{} en {:?}",
            picture.width,
            picture.height,
            start.elapsed()
        );
        let mut view = picture.fitted(960);
        let (w, h) = (view.width, view.height);
        for f in &found {
            let rgb = color(f.subject);
            let label = f.subject.label().fr;
            match &f.place {
                Place::Area(mask) => {
                    println!(
                        "  {label:<18} {:>5.1} %{}",
                        mask.coverage() * 100.0,
                        if f.sure { "" } else { "  (pas sûr)" }
                    );
                    if f.subject == Subject::Person || f.subject == Subject::Animal {
                        continue;
                    }
                    for y in 0..h {
                        for x in 0..w {
                            let v = mask
                                .sample((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
                            if f.sure || (x + y) % 8 < 3 {
                                let i = ((y * w + x) * 4) as usize;
                                for (k, tint) in rgb.iter().enumerate() {
                                    let old = f32::from(view.rgba[i + k]);
                                    view.rgba[i + k] =
                                        (old + (f32::from(*tint) - old) * v * 0.5) as u8;
                                }
                            }
                        }
                    }
                }
                Place::Points(points) => {
                    println!(
                        "  {label:<18} {} point(s){}",
                        points.len(),
                        if f.sure { "" } else { "  (pas sûr)" }
                    );
                    for p in points {
                        for k in 0..720 {
                            let a = k as f32 * std::f32::consts::TAU / 720.0;
                            let x = p.x * w as f32 + a.cos() * p.radius * h as f32;
                            let y = p.y * h as f32 + a.sin() * p.radius * p.ratio * h as f32;
                            for (dx, dy) in [(0, 0), (1, 0), (0, 1)] {
                                let (x, y) = (x as i64 + dx, y as i64 + dy);
                                if x >= 0 && y >= 0 && x < i64::from(w) && y < i64::from(h) {
                                    let i = ((y as u32 * w + x as u32) * 4) as usize;
                                    view.rgba[i..i + 3].copy_from_slice(&rgb);
                                }
                            }
                        }
                    }
                }
            }
        }
        std::fs::create_dir_all(out)?;
        save_scene(&found, path, &format!("{out}/{name}.36scene"))?;
        std::fs::write(format!("{out}/{name}.jpg"), view.to_jpeg(88)?)?;
    }
    Ok(())
}

/// La même image, animée comme le ferait l'onglet Créer.
fn save_scene(
    found: &[wp_vision::Found],
    picture: &str,
    out: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut bundle = wp_scene::Bundle::from_picture(std::fs::read(picture)?, "essai")?;
    for (n, f) in found.iter().enumerate() {
        let id = format!("z{n}");
        let points = match &f.place {
            Place::Points(points) => points.clone(),
            Place::Area(mask) => {
                bundle
                    .areas
                    .insert(id.clone(), std::sync::Arc::new(mask.clone()));
                Vec::new()
            }
        };
        bundle.scene.zones.push(wp_scene::scene::Zone {
            id,
            name: f.subject.label().fr.to_owned(),
            subject: f.subject,
            points,
            unsure: !f.sure,
        });
    }
    wp_scene::presets::animate(&mut bundle.scene, wp_scene::presets::Style::Lively);
    bundle.save(std::path::Path::new(out))?;
    Ok(())
}
