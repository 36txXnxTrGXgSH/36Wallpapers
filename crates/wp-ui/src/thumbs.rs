//! Vignettes PNG (`donnees\vignettes\<id>.png`).

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use eframe::egui::ColorImage;
use wp_codec::Thumbnail;

/// Chemin de la vignette d'une vidéo.
pub fn path_for(id: i64) -> PathBuf {
    wp_core::paths::thumbnails_dir().join(format!("{id}.png"))
}

/// Enregistre une vignette RGBA en PNG (fichier temporaire puis renommage).
pub fn save(path: &Path, thumb: &Thumbnail) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("création de {}", dir.display()))?;
    }
    let tmp = path.with_extension("png.tmp");
    {
        let file = File::create(&tmp).with_context(|| format!("création de {}", tmp.display()))?;
        let mut encoder = png::Encoder::new(BufWriter::new(file), thumb.width, thumb.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&thumb.rgba)?;
    }
    std::fs::rename(&tmp, path).with_context(|| format!("renommage vers {}", path.display()))
}

/// Charge une vignette PNG pour l'afficher.
pub fn load(path: &Path) -> anyhow::Result<ColorImage> {
    let file = File::open(path).with_context(|| format!("ouverture de {}", path.display()))?;
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf)?;
    anyhow::ensure!(
        info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight,
        "vignette au format inattendu"
    );
    buf.truncate(info.buffer_size());
    Ok(ColorImage::from_rgba_unmultiplied(
        [info.width as usize, info.height as usize],
        &buf,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_roundtrip() {
        let dir = std::env::temp_dir().join(format!("36wp-thumbs-{}", std::process::id()));
        let path = dir.join("1.png");
        // Pixels opaques, comme les vraies vignettes (egui prémultiplie l'alpha au chargement).
        let rgba: Vec<u8> = (0..32u8)
            .map(|i| if i % 4 == 3 { 255 } else { i })
            .collect();
        let thumb = Thumbnail {
            width: 4,
            height: 2,
            rgba,
        };
        save(&path, &thumb).unwrap();
        let image = load(&path).unwrap();
        assert_eq!(image.size, [4, 2]);
        assert_eq!(image.pixels[1].to_array(), [4, 5, 6, 255]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
