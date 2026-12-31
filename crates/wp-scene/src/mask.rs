//! Zones de surface : une carte de gris de la taille de l'image (réduite), 255 = dedans.

use crate::picture::Picture;

/// Plus grand côté d'une zone.
pub const SIDE: u32 = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl Mask {
    pub fn new(width: u32, height: u32) -> Self {
        let (width, height) = (width.clamp(1, 4096), height.clamp(1, 4096));
        Self {
            width,
            height,
            data: vec![0; width as usize * height as usize],
        }
    }

    /// Zone vide aux proportions d'une image de `w` × `h`.
    pub fn for_picture(w: u32, h: u32) -> Self {
        let (w, h) = (w.max(1), h.max(1));
        let long = w.max(h);
        if long <= SIDE {
            return Self::new(w, h);
        }
        Self::new((w * SIDE / long).max(1), (h * SIDE / long).max(1))
    }

    fn index(&self, x: u32, y: u32) -> usize {
        y as usize * self.width as usize + x as usize
    }

    pub fn get(&self, x: u32, y: u32) -> u8 {
        self.data[self.index(x.min(self.width - 1), y.min(self.height - 1))]
    }

    /// Valeur en un point de l'image (0..1), interpolée.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn sample(&self, u: f32, v: f32) -> f32 {
        let x = (u.clamp(0.0, 1.0) * self.width as f32 - 0.5).max(0.0);
        let y = (v.clamp(0.0, 1.0) * self.height as f32 - 0.5).max(0.0);
        let (x0, y0) = (x as u32, y as u32);
        let (fx, fy) = (x.fract(), y.fract());
        let g = |x, y| f32::from(self.get(x, y)) / 255.0;
        let top = g(x0, y0) * (1.0 - fx) + g(x0 + 1, y0) * fx;
        let bottom = g(x0, y0 + 1) * (1.0 - fx) + g(x0 + 1, y0 + 1) * fx;
        top * (1.0 - fy) + bottom * fy
    }

    /// Coup de pinceau rond. Centre en part de l'image, rayon en part de sa hauteur.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn brush(&mut self, u: f32, v: f32, radius: f32, erase: bool) {
        let (cx, cy) = (u * self.width as f32, v * self.height as f32);
        let r = (radius * self.height as f32).max(0.75);
        let range = |c: f32, max: u32| {
            let first = (c - r - 1.0).floor().max(0.0) as u32;
            let last = ((c + r + 1.0).ceil().max(0.0) as u32).min(max);
            first..last
        };
        for y in range(cy, self.height) {
            for x in range(cx, self.width) {
                let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
                // Bord adouci sur un quart du rayon.
                let a = ((r - d) / (r * 0.25).max(1.0)).clamp(0.0, 1.0);
                let i = self.index(x, y);
                let old = f32::from(self.data[i]);
                let new = if erase {
                    old.min(255.0 * (1.0 - a))
                } else {
                    old.max(255.0 * a)
                };
                self.data[i] = new.round() as u8;
            }
        }
    }

    /// Trait de pinceau entre deux points.
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn stroke(&mut self, from: (f32, f32), to: (f32, f32), radius: f32, erase: bool) {
        let length = (to.0 - from.0).hypot(to.1 - from.1);
        let steps = ((length / (radius * 0.3).max(0.0005)).ceil() as u32).clamp(1, 400);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            self.brush(
                from.0 + (to.0 - from.0) * t,
                from.1 + (to.1 - from.1) * t,
                radius,
                erase,
            );
        }
    }

    /// Part de l'image couverte (0..1).
    #[allow(clippy::cast_precision_loss)]
    pub fn coverage(&self) -> f32 {
        let sum: u64 = self.data.iter().map(|v| u64::from(*v)).sum();
        (sum as f64 / 255.0 / self.data.len() as f64) as f32
    }

    /// Rectangle qui contient la zone : (gauche, haut, droite, bas), en part de l'image.
    #[allow(clippy::cast_precision_loss)]
    pub fn bounds(&self) -> Option<[f32; 4]> {
        let (mut l, mut t, mut r, mut b) = (self.width, self.height, 0, 0);
        for y in 0..self.height {
            for x in 0..self.width {
                if self.data[self.index(x, y)] > 127 {
                    l = l.min(x);
                    r = r.max(x + 1);
                    t = t.min(y);
                    b = b.max(y + 1);
                }
            }
        }
        (r > l).then(|| {
            let (w, h) = (self.width as f32, self.height as f32);
            [l as f32 / w, t as f32 / h, r as f32 / w, b as f32 / h]
        })
    }

    #[must_use]
    pub fn inverted(&self) -> Self {
        Self {
            data: self.data.iter().map(|v| 255 - v).collect(),
            ..self.clone()
        }
    }

    /// Combine deux zones de même taille, point par point.
    #[must_use]
    pub fn combine(&self, other: &Self, f: impl Fn(u8, u8) -> u8) -> Self {
        let other = other.resized(self.width, self.height);
        Self {
            data: self
                .data
                .iter()
                .zip(&other.data)
                .map(|(a, b)| f(*a, *b))
                .collect(),
            ..self.clone()
        }
    }

    /// Agrandit ou réduit (interpolé ; moyenne quand on réduit beaucoup).
    #[must_use]
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn resized(&self, width: u32, height: u32) -> Self {
        let mut out = Self::new(width, height);
        if (out.width, out.height) == (self.width, self.height) {
            return self.clone();
        }
        let blurred;
        let ratio = self.width / out.width.max(1);
        let from = if ratio >= 2 {
            blurred = self.blurred(ratio / 2);
            &blurred
        } else {
            self
        };
        for y in 0..out.height {
            for x in 0..out.width {
                let v = from.sample(
                    (x as f32 + 0.5) / out.width as f32,
                    (y as f32 + 0.5) / out.height as f32,
                );
                let i = out.index(x, y);
                out.data[i] = (v * 255.0).round() as u8;
            }
        }
        out
    }

    /// Flou de rayon `radius` (points), en deux passes.
    #[must_use]
    pub fn blurred(&self, radius: u32) -> Self {
        if radius == 0 {
            return self.clone();
        }
        let mut out = self.clone();
        for _ in 0..2 {
            out.data = box_blur(&out.data, self.width, self.height, radius, true);
            out.data = box_blur(&out.data, self.width, self.height, radius, false);
        }
        out
    }

    /// Agrandit (positif) ou rétrécit (négatif) la zone d'environ `pixels` points.
    #[must_use]
    pub fn grown(&self, pixels: i32) -> Self {
        if pixels == 0 {
            return self.clone();
        }
        let soft = self.blurred(pixels.unsigned_abs().max(1));
        Self {
            data: soft
                .data
                .iter()
                .map(|v| {
                    let v = i32::from(*v);
                    let edge = if pixels > 0 { 20 } else { 235 };
                    u8::try_from(((v - edge) * 8 + 128).clamp(0, 255)).unwrap_or(0)
                })
                .collect(),
            ..self.clone()
        }
    }

    /// Enlève les îlots plus petits que `part` de l'image, et bouche les trous de même taille.
    #[must_use]
    pub fn cleaned(&self, part: f32) -> Self {
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss
        )]
        let least = (self.data.len() as f32 * part) as usize;
        let mut out = self.clone();
        for inside in [true, false] {
            for island in out.islands(inside) {
                if island.len() < least {
                    for i in island {
                        out.data[i] = if inside { 0 } else { 255 };
                    }
                }
            }
        }
        out
    }

    /// Régions d'un seul tenant (`inside` : dans la zone, sinon les trous).
    pub fn islands(&self, inside: bool) -> Vec<Vec<usize>> {
        let w = self.width as usize;
        let mut seen = vec![false; self.data.len()];
        let mut all = Vec::new();
        for start in 0..self.data.len() {
            if seen[start] || (self.data[start] > 127) != inside {
                continue;
            }
            seen[start] = true;
            let mut island = vec![start];
            let mut k = 0;
            while k < island.len() {
                let i = island[k];
                k += 1;
                let x = i % w;
                let around = [
                    (x > 0).then(|| i - 1),
                    (x + 1 < w).then_some(i + 1),
                    i.checked_sub(w),
                    (i + w < self.data.len()).then_some(i + w),
                ];
                for n in around.into_iter().flatten() {
                    if !seen[n] && (self.data[n] > 127) == inside {
                        seen[n] = true;
                        island.push(n);
                    }
                }
            }
            all.push(island);
        }
        all
    }

    pub fn to_png(&self) -> Result<Vec<u8>, image::ImageError> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::write_buffer_with_format(
            &mut out,
            &self.data,
            self.width,
            self.height,
            image::ColorType::L8,
            image::ImageFormat::Png,
        )?;
        Ok(out.into_inner())
    }

    pub fn from_png(bytes: &[u8]) -> Result<Self, image::ImageError> {
        let gray = crate::picture::decode(bytes)?.into_luma8();
        let (width, height) = gray.dimensions();
        let mask = Self {
            width,
            height,
            data: gray.into_raw(),
        };
        Ok(if width.max(height) > SIDE {
            let side = Self::for_picture(width, height);
            mask.resized(side.width, side.height)
        } else {
            mask
        })
    }
}

#[allow(clippy::cast_possible_truncation)]
fn box_blur(data: &[u8], width: u32, height: u32, radius: u32, rows: bool) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let (lines, length) = if rows { (h, w) } else { (w, h) };
    let at = |line: usize, i: usize| if rows { line * w + i } else { i * w + line };
    let r = (radius as usize).min(length.saturating_sub(1));
    let span = (2 * r + 1) as u32;
    let mut out = vec![0; data.len()];
    for line in 0..lines {
        let read = |i: isize| {
            let i = i.clamp(0, length as isize - 1);
            u32::from(data[at(line, usize::try_from(i).unwrap_or(0))])
        };
        let r = r as isize;
        let mut sum: u32 = (-r..=r).map(read).sum();
        for i in 0..length {
            out[at(line, i)] = ((sum + span / 2) / span) as u8;
            sum = sum + read(i as isize + r + 1) - read(i as isize - r);
        }
    }
    out
}

/// Ciel prolongé derrière ce qui le cache : les nuages peuvent glisser sans laisser voir
/// la montagne ou le toit. Petite image (le ciel est doux), complétée de proche en proche.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
pub fn extend_behind(picture: &Picture, sky: &Mask) -> Picture {
    let small = picture.fitted(512);
    // On ne prend que le cœur du ciel : le bord contient déjà un peu de décor.
    let core = sky.resized(small.width, small.height).grown(-3);
    let (w, h) = (small.width as usize, small.height as usize);
    let mut level: Vec<[f32; 4]> = small
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(&core.data)
        .map(|(c, m)| {
            let a = f32::from(*m) / 255.0;
            [
                f32::from(c[0]) * a,
                f32::from(c[1]) * a,
                f32::from(c[2]) * a,
                a,
            ]
        })
        .collect();
    let mut sizes = vec![(w, h)];
    let mut pyramid = vec![std::mem::take(&mut level)];
    while let Some(&(w, h)) = sizes.last() {
        if w <= 1 && h <= 1 {
            break;
        }
        let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
        let from = &pyramid[pyramid.len() - 1];
        let mut next = vec![[0.0f32; 4]; nw * nh];
        for y in 0..h {
            for x in 0..w {
                for (sum, v) in next[y / 2 * nw + x / 2].iter_mut().zip(from[y * w + x]) {
                    *sum += v;
                }
            }
        }
        sizes.push((nw, nh));
        pyramid.push(next);
    }
    // Du plus grossier au plus fin : ce qui manque vient du niveau au-dessus.
    let mut coarse: Vec<[f32; 3]> = pyramid[pyramid.len() - 1]
        .iter()
        .map(|c| {
            if c[3] > 0.0 {
                [c[0] / c[3], c[1] / c[3], c[2] / c[3]]
            } else {
                [40.0, 50.0, 70.0]
            }
        })
        .collect();
    for k in (0..pyramid.len() - 1).rev() {
        let (w, h) = sizes[k];
        let (cw, ch) = sizes[k + 1];
        let mut fine = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                // Interpolation douce entre les quatre cases du niveau au-dessus.
                let fx = (x as f32 + 0.5) / 2.0 - 0.5;
                let fy = (y as f32 + 0.5) / 2.0 - 0.5;
                let (x0, y0) = (fx.max(0.0) as usize, fy.max(0.0) as usize);
                let (x1, y1) = ((x0 + 1).min(cw - 1), (y0 + 1).min(ch - 1));
                let (tx, ty) = ((fx - x0 as f32).max(0.0), (fy - y0 as f32).max(0.0));
                let c = pyramid[k][y * w + x];
                let a = if k == 0 { c[3] } else { c[3].min(1.0) };
                let mut o = [0.0; 3];
                for (i, o) in o.iter_mut().enumerate() {
                    let up = (coarse[y0 * cw + x0][i] * (1.0 - tx) + coarse[y0 * cw + x1][i] * tx)
                        * (1.0 - ty)
                        + (coarse[y1 * cw + x0][i] * (1.0 - tx) + coarse[y1 * cw + x1][i] * tx)
                            * ty;
                    let own = if c[3] > 0.0 { c[i] / c[3] } else { up };
                    *o = up + (own - up) * a;
                }
                fine.push(o);
            }
        }
        coarse = fine;
    }
    let rgba = coarse
        .iter()
        .flat_map(|c| {
            let b = |v: f32| v.round().clamp(0.0, 255.0) as u8;
            [b(c[0]), b(c[1]), b(c[2]), 255]
        })
        .collect();
    Picture {
        width: small.width,
        height: small.height,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brush_paints_and_erases() {
        let mut m = Mask::for_picture(1920, 1080);
        assert_eq!((m.width, m.height), (1024, 576));
        m.brush(0.5, 0.5, 0.1, false);
        assert_eq!(m.get(512, 288), 255);
        assert_eq!(m.get(10, 10), 0);
        // Un disque de rayon 0,1 hauteur : π·0,01·9/16 de l'image.
        assert!((m.coverage() - 0.0159).abs() < 0.003, "{}", m.coverage());
        m.brush(0.5, 0.5, 0.2, true);
        assert_eq!(m.coverage(), 0.0);
        assert!(m.bounds().is_none());
        // Hors de l'image : rien ne casse.
        m.stroke((-1.0, -1.0), (2.0, 2.0), 0.02, false);
        assert!(m.coverage() > 0.0);
    }

    #[test]
    fn png_round_trip() {
        let mut m = Mask::new(64, 40);
        m.brush(0.3, 0.4, 0.2, false);
        assert_eq!(Mask::from_png(&m.to_png().unwrap()).unwrap(), m);
    }

    #[test]
    fn small_islands_and_holes_disappear() {
        let mut m = Mask::new(200, 200);
        m.brush(0.5, 0.5, 0.3, false);
        m.brush(0.5, 0.5, 0.02, true);
        m.brush(0.05, 0.05, 0.02, false);
        let c = m.cleaned(0.01);
        assert_eq!(c.get(100, 100), 255);
        assert_eq!(c.get(10, 10), 0);
        assert_eq!(c.islands(true).len(), 1);
    }

    #[test]
    fn grown_moves_the_edge() {
        let mut m = Mask::new(200, 200);
        m.brush(0.5, 0.5, 0.2, false);
        assert!(m.grown(4).coverage() > m.coverage());
        assert!(m.grown(-4).coverage() < m.coverage());
    }

    #[test]
    fn the_sky_continues_behind_the_mountain() {
        // Ciel bleu au-dessus, montagne rouge dessous.
        let (w, h) = (64u32, 64u32);
        let mut picture = Picture::plain(w, h, [30, 90, 200]);
        let mut sky = Mask::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                if y < 32 {
                    sky.data[i] = 255;
                } else {
                    picture.rgba[i * 4..i * 4 + 3].copy_from_slice(&[220, 20, 20]);
                }
            }
        }
        let plate = extend_behind(&picture, &sky);
        for y in [2, 30, 40, 60] {
            let i = ((y * w + 32) * 4) as usize;
            let c = &plate.rgba[i..i + 3];
            assert!(c[0] < 60 && c[2] > 170, "ligne {y} : {c:?}");
        }
    }
}
