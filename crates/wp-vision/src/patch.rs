//! Morceaux d'image à la taille qu'attend un réseau, redressés au besoin.

use wp_scene::Picture;

/// Hors de l'image : gris moyen.
const OUTSIDE: [f32; 3] = [110.0; 3];

/// Cadre dans l'image d'origine (points), éventuellement penché.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Inclinaison (radians).
    pub turn: f32,
}

impl Frame {
    pub fn square(x: f32, y: f32, side: f32) -> Self {
        Self {
            x,
            y,
            width: side,
            height: side,
            turn: 0.0,
        }
    }

    /// Point du cadre (0..1) dans l'image.
    pub fn to_picture(self, u: f32, v: f32) -> (f32, f32) {
        let (s, c) = self.turn.sin_cos();
        let (a, b) = ((u - 0.5) * self.width, (v - 0.5) * self.height);
        (self.x + c * a - s * b, self.y + s * a + c * b)
    }

    /// Position dans le cadre (0..1) d'un point de l'image.
    pub fn inside(self, x: f32, y: f32) -> (f32, f32) {
        let (s, c) = self.turn.sin_cos();
        let (dx, dy) = (x - self.x, y - self.y);
        (
            (c * dx + s * dy) / self.width + 0.5,
            (-s * dx + c * dy) / self.height + 0.5,
        )
    }
}

/// Image et ses réductions par deux : lire de loin sans fourmillement.
#[derive(Debug)]
pub struct Pyramid {
    levels: Vec<Picture>,
}

impl Pyramid {
    pub fn new(picture: &Picture) -> Self {
        let mut levels = vec![picture.fitted(2048)];
        while let Some(last) = levels.last()
            && last.width.min(last.height) > 64
        {
            let half = halved(last);
            levels.push(half);
        }
        Self { levels }
    }

    pub fn size(&self) -> (f32, f32) {
        size(&self.levels[0])
    }

    /// Couleurs (0..255) du cadre, en `w` × `h` points, ligne par ligne.
    #[allow(clippy::cast_precision_loss)]
    pub fn cut(&self, frame: Frame, w: usize, h: usize) -> Vec<[f32; 3]> {
        // Réduction juste au-dessus de la finesse demandée.
        let step = (frame.width / w as f32)
            .max(frame.height / h as f32)
            .max(1.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let level = (step.log2().floor() as usize).min(self.levels.len() - 1);
        let picture = &self.levels[level];
        let full = self.size();
        let own = size(picture);
        let scale = (own.0 / full.0, own.1 / full.1);
        let mut out = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let (px, py) =
                    frame.to_picture((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
                out.push(sample(picture, px * scale.0 - 0.5, py * scale.1 - 0.5));
            }
        }
        out
    }
}

#[allow(clippy::cast_precision_loss)]
fn size(p: &Picture) -> (f32, f32) {
    (p.width as f32, p.height as f32)
}

fn at(p: &Picture, x: i64, y: i64) -> [f32; 3] {
    if x < 0 || y < 0 || x >= i64::from(p.width) || y >= i64::from(p.height) {
        return OUTSIDE;
    }
    let i = usize::try_from(y * i64::from(p.width) + x).unwrap_or(0) * 4;
    [
        f32::from(p.rgba[i]),
        f32::from(p.rgba[i + 1]),
        f32::from(p.rgba[i + 2]),
    ]
}

#[allow(clippy::cast_possible_truncation)]
fn sample(p: &Picture, x: f32, y: f32) -> [f32; 3] {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (a, b) = (at(p, x0, y0), at(p, x0 + 1, y0));
    let (c, d) = (at(p, x0, y0 + 1), at(p, x0 + 1, y0 + 1));
    std::array::from_fn(|k| {
        (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy
    })
}

fn halved(p: &Picture) -> Picture {
    let (w, h) = ((p.width / 2).max(1), (p.height / 2).max(1));
    let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
    let row = p.width as usize * 4;
    for y in 0..h as usize {
        for x in 0..w as usize {
            let i = 2 * y * row + 8 * x;
            for k in 0..4 {
                let sum: u32 = [i, i + 4, i + row, i + row + 4]
                    .iter()
                    .map(|j| u32::from(p.rgba.get(j + k).copied().unwrap_or(p.rgba[i + k])))
                    .sum();
                rgba.push(u8::try_from((sum + 2) / 4).unwrap_or(255));
            }
        }
    }
    Picture {
        width: w,
        height: h,
        rgba,
    }
}

/// Couches rouge, verte, bleue à la suite, ramenées par `(v - moyenne) / écart`.
pub fn planes(colors: &[[f32; 3]], mean: [f32; 3], spread: [f32; 3]) -> Vec<f32> {
    let mut out = Vec::with_capacity(colors.len() * 3);
    for k in 0..3 {
        out.extend(colors.iter().map(|c| (c[k] - mean[k]) / spread[k]));
    }
    out
}

/// Moyenne et écart habituels des réseaux entraînés sur ImageNet (échelle 0..255).
pub const MEAN: [f32; 3] = [123.675, 116.28, 103.53];
pub const SPREAD: [f32; 3] = [58.395, 57.12, 57.375];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_frame_finds_its_points_back() {
        let frame = Frame {
            x: 120.0,
            y: 80.0,
            width: 60.0,
            height: 40.0,
            turn: 0.4,
        };
        let (x, y) = frame.to_picture(0.2, 0.9);
        let (u, v) = frame.inside(x, y);
        assert!((u - 0.2).abs() < 1e-4 && (v - 0.9).abs() < 1e-4);
    }

    #[test]
    fn a_patch_keeps_the_colors_and_fills_the_outside() {
        let mut picture = Picture::plain(400, 200, [10, 200, 30]);
        for y in 0..200usize {
            for x in 200..400usize {
                picture.rgba[(y * 400 + x) * 4] = 250;
            }
        }
        let pyramid = Pyramid::new(&picture);
        let cut = pyramid.cut(Frame::square(200.0, 100.0, 200.0), 50, 50);
        assert!((cut[25 * 50 + 5][0] - 10.0).abs() < 1.0);
        assert!((cut[25 * 50 + 45][0] - 250.0).abs() < 1.0);
        let out = pyramid.cut(Frame::square(-300.0, 100.0, 100.0), 4, 4);
        assert_eq!(out[5], OUTSIDE);
    }
}
