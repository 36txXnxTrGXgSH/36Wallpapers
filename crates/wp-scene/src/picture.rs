//! Images des scènes : lecture, réduction, écriture.

use std::io::Cursor;

use image::{DynamicImage, ImageError, ImageReader, Limits};

/// Plus grand côté gardé : au-delà, la mémoire de la carte graphique coûterait plus que
/// ce qu'un écran 5K peut montrer.
pub const MAX_SIDE: u32 = 5120;

/// Image RGBA, 8 bits par couleur.
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}×{})", self.width, self.height)
    }
}

/// Lit une image d'origine inconnue, sans dépasser une taille raisonnable en mémoire.
pub(crate) fn decode(bytes: &[u8]) -> Result<DynamicImage, ImageError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(ImageError::IoError)?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    limits.max_alloc = Some(1 << 30);
    reader.limits(limits);
    reader.decode()
}

impl Picture {
    pub fn plain(width: u32, height: u32, color: [u8; 3]) -> Self {
        let count = width as usize * height as usize;
        Self {
            width,
            height,
            rgba: [color[0], color[1], color[2], 255].repeat(count),
        }
    }

    /// Dégradé vertical de deux couleurs (0..1).
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn gradient(top: [f32; 3], bottom: [f32; 3]) -> Self {
        let (width, height) = (4u32, 256u32);
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            let t = y as f32 / (height - 1) as f32;
            for _ in 0..width {
                for i in 0..3 {
                    rgba.push(((top[i] + (bottom[i] - top[i]) * t) * 255.0).round() as u8);
                }
                rgba.push(255);
            }
        }
        Self {
            width,
            height,
            rgba,
        }
    }

    /// Largeur et hauteur d'un fichier JPEG, PNG ou WebP, sans le décoder.
    pub fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
        ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()
    }

    /// Lit un fichier JPEG, PNG ou WebP ; réduit au besoin à [`MAX_SIDE`].
    pub fn decode(bytes: &[u8]) -> Result<Self, ImageError> {
        let rgba = decode(bytes)?.into_rgba8();
        let (width, height) = rgba.dimensions();
        Ok(Self {
            width,
            height,
            rgba: rgba.into_raw(),
        }
        .fitted(MAX_SIDE))
    }

    /// Copie dont le plus grand côté ne dépasse pas `side`.
    #[must_use]
    pub fn fitted(&self, side: u32) -> Self {
        let long = self.width.max(self.height);
        if long <= side {
            return self.clone();
        }
        let scaled = |v: u32| {
            u32::try_from(u64::from(v) * u64::from(side) / u64::from(long))
                .unwrap_or(side)
                .max(1)
        };
        self.resized(scaled(self.width), scaled(self.height))
    }

    #[must_use]
    pub fn resized(&self, width: u32, height: u32) -> Self {
        let Some(view) = image::RgbaImage::from_raw(self.width, self.height, self.rgba.clone())
        else {
            return Self::plain(width, height, [0; 3]);
        };
        let out = image::imageops::resize(
            &view,
            width.max(1),
            height.max(1),
            image::imageops::FilterType::Triangle,
        );
        let (width, height) = out.dimensions();
        Self {
            width,
            height,
            rgba: out.into_raw(),
        }
    }

    pub fn to_jpeg(&self, quality: u8) -> Result<Vec<u8>, ImageError> {
        let rgb: Vec<u8> = self
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2]])
            .collect();
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(
            &rgb,
            self.width,
            self.height,
            image::ExtendedColorType::Rgb8,
        )?;
        Ok(out)
    }

    pub fn to_png(&self) -> Result<Vec<u8>, ImageError> {
        let mut out = Cursor::new(Vec::new());
        image::write_buffer_with_format(
            &mut out,
            &self.rgba,
            self.width,
            self.height,
            image::ColorType::Rgba8,
            image::ImageFormat::Png,
        )?;
        Ok(out.into_inner())
    }

    /// Couleur moyenne (0..1) d'une bande de l'image (`from`..`to`, part de la hauteur).
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn mean(&self, from: f32, to: f32) -> [f32; 3] {
        let row = |v: f32| (v.clamp(0.0, 1.0) * self.height as f32) as usize;
        let stride = self.width as usize * 4;
        let part = &self.rgba
            [row(from) * stride..row(to).max(row(from) + 1).min(self.height as usize) * stride];
        let mut sum = [0u64; 3];
        for c in part.as_chunks::<4>().0 {
            for i in 0..3 {
                sum[i] += u64::from(c[i]);
            }
        }
        let n = (part.len() / 4).max(1) as f32 * 255.0;
        sum.map(|s| s as f32 / n)
    }
}

/// Le fichier est-il une image que l'on garde telle quelle dans une scène ?
pub fn is_supported(bytes: &[u8]) -> Option<&'static str> {
    match image::guess_format(bytes).ok()? {
        image::ImageFormat::Jpeg => Some("jpg"),
        image::ImageFormat::Png => Some("png"),
        image::ImageFormat::WebP => Some("webp"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_and_jpeg_round_trip() {
        let p = Picture::plain(40, 30, [200, 100, 50]);
        assert_eq!(Picture::decode(&p.to_png().unwrap()).unwrap(), p);
        let j = Picture::decode(&p.to_jpeg(90).unwrap()).unwrap();
        assert_eq!((j.width, j.height), (40, 30));
        assert!((i32::from(j.rgba[0]) - 200).abs() < 6);
        assert_eq!(is_supported(&p.to_png().unwrap()), Some("png"));
        assert_eq!(is_supported(b"GIF89a....."), None);
    }

    #[test]
    fn garbage_is_refused() {
        assert!(Picture::decode(b"pas une image").is_err());
        assert!(Picture::decode(&[]).is_err());
    }

    #[test]
    fn fitted_keeps_proportions() {
        let p = Picture::plain(1000, 500, [1, 2, 3]).fitted(100);
        assert_eq!((p.width, p.height), (100, 50));
        assert_eq!(p.fitted(400), p);
    }
}
