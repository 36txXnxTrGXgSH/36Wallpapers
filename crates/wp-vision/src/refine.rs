//! Contours nets : un réseau répond par carrés de 8 points, l'image dit où est le bord.
//!
//! Filtre guidé en couleur (He, Sun, Tang) : la réponse suit les changements de couleur de
//! l'image, ce qui rend les cimes, les branches et les mèches sans les redessiner.

use wp_scene::{Mask, Picture};

const RADIUS: usize = 14;
/// Écart de couleur (au carré, 0..1) sous lequel l'image est considérée unie.
const SMOOTH: f32 = 4e-4;

/// Carte de valeurs réelles.
#[derive(Debug, Clone)]
pub struct Map {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

impl Map {
    /// Valeur interpolée en un point (0..1).
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub fn at(&self, u: f32, v: f32) -> f32 {
        let x = (u * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let y = (v * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x.fract(), y.fract());
        let g = |x: usize, y: usize| self.data[y * self.width + x];
        (g(x0, y0) * (1.0 - fx) + g(x1, y0) * fx) * (1.0 - fy)
            + (g(x0, y1) * (1.0 - fx) + g(x1, y1) * fx) * fy
    }
}

/// Image préparée une fois pour toutes les zones.
#[derive(Debug)]
pub struct Guide {
    pub width: usize,
    pub height: usize,
    /// Rouge, vert, bleu (0..1).
    pub rgb: [Vec<f32>; 3],
    mean: [Vec<f32>; 3],
    /// Inverse de la matrice de variance (rr, rg, rb, gg, gb, bb).
    inverse: [Vec<f32>; 6],
}

impl Guide {
    pub fn new(picture: &Picture) -> Self {
        let side = Mask::for_picture(picture.width, picture.height);
        let small = picture.resized(side.width, side.height);
        let (w, h) = (small.width as usize, small.height as usize);
        let rgb: [Vec<f32>; 3] = std::array::from_fn(|k| {
            small
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| f32::from(p[k]) / 255.0)
                .collect()
        });
        let blur = |v: &[f32]| boxed(v, w, h, RADIUS);
        let mean: [Vec<f32>; 3] = std::array::from_fn(|k| blur(&rgb[k]));
        let pairs = [(0, 0), (0, 1), (0, 2), (1, 1), (1, 2), (2, 2)];
        let var: [Vec<f32>; 6] = pairs.map(|(a, b)| {
            let product: Vec<f32> = rgb[a].iter().zip(&rgb[b]).map(|(x, y)| x * y).collect();
            let mut v = blur(&product);
            for (i, v) in v.iter_mut().enumerate() {
                *v -= mean[a][i] * mean[b][i];
                if a == b {
                    *v += SMOOTH;
                }
            }
            v
        });
        let mut inverse: [Vec<f32>; 6] = std::array::from_fn(|_| vec![0.0; w * h]);
        for i in 0..w * h {
            let [rr, rg, rb, gg, gb, bb] = std::array::from_fn(|k| var[k][i]);
            let c = [
                gg * bb - gb * gb,
                gb * rb - rg * bb,
                rg * gb - gg * rb,
                rr * bb - rb * rb,
                rb * rg - rr * gb,
                rr * gg - rg * rg,
            ];
            let det = (rr * c[0] + rg * c[1] + rb * c[2]).max(1e-14);
            for k in 0..6 {
                inverse[k][i] = c[k] / det;
            }
        }
        Self {
            width: w,
            height: h,
            rgb,
            mean,
            inverse,
        }
    }

    pub fn light(&self, i: usize) -> f32 {
        0.3 * self.rgb[0][i] + 0.59 * self.rgb[1][i] + 0.11 * self.rgb[2][i]
    }

    /// Écart type de la lumière.
    #[allow(clippy::cast_precision_loss)]
    pub fn contrast(&self) -> f32 {
        let n = self.width * self.height;
        let (sum, squares) = (0..n).fold((0.0f64, 0.0f64), |(s, q), i| {
            let v = f64::from(self.light(i));
            (s + v, q + v * v)
        });
        let mean = sum / n as f64;
        #[allow(clippy::cast_possible_truncation)]
        let spread = (squares / n as f64 - mean * mean).max(0.0).sqrt() as f32;
        spread
    }

    /// Carte agrandie à la taille de travail.
    #[allow(clippy::cast_precision_loss)]
    pub fn spread(&self, map: &Map) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.width * self.height);
        for y in 0..self.height {
            for x in 0..self.width {
                out.push(map.at(
                    (x as f32 + 0.5) / self.width as f32,
                    (y as f32 + 0.5) / self.height as f32,
                ));
            }
        }
        out
    }

    /// Accroche une carte (0..1) aux contours de l'image.
    pub fn follow(&self, p: &[f32]) -> Vec<f32> {
        let (w, h) = (self.width, self.height);
        let blur = |v: &[f32]| boxed(v, w, h, RADIUS);
        let mean_p = blur(p);
        let cov: [Vec<f32>; 3] = std::array::from_fn(|k| {
            let product: Vec<f32> = self.rgb[k].iter().zip(p).map(|(x, y)| x * y).collect();
            let mut v = blur(&product);
            for (i, v) in v.iter_mut().enumerate() {
                *v -= self.mean[k][i] * mean_p[i];
            }
            v
        });
        let mut a: [Vec<f32>; 3] = std::array::from_fn(|_| vec![0.0; w * h]);
        let mut b = vec![0.0; w * h];
        for i in 0..w * h {
            let [rr, rg, rb, gg, gb, bb] = std::array::from_fn(|k| self.inverse[k][i]);
            let c = [cov[0][i], cov[1][i], cov[2][i]];
            let k = [
                rr * c[0] + rg * c[1] + rb * c[2],
                rg * c[0] + gg * c[1] + gb * c[2],
                rb * c[0] + gb * c[1] + bb * c[2],
            ];
            b[i] = mean_p[i] - (0..3).map(|j| k[j] * self.mean[j][i]).sum::<f32>();
            for j in 0..3 {
                a[j][i] = k[j];
            }
        }
        let a: [Vec<f32>; 3] = std::array::from_fn(|k| blur(&a[k]));
        let b = blur(&b);
        (0..w * h)
            .map(|i| (b[i] + (0..3).map(|k| a[k][i] * self.rgb[k][i]).sum::<f32>()).clamp(0.0, 1.0))
            .collect()
    }

    /// Zone tirée d'une carte (0..1) : bord accroché à l'image, miettes enlevées.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn mask(&self, p: &[f32], least: f32) -> Mask {
        let sharp = |v: f32| {
            let t = ((v - 0.32) / 0.36).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        // Deux fois : le premier passage rapproche le bord, le second l'accroche.
        let near: Vec<f32> = self.follow(p).into_iter().map(sharp).collect();
        let data = self
            .follow(&near)
            .into_iter()
            .map(|v| (sharp(v) * 255.0) as u8)
            .collect();
        self.wrap(data).cleaned(least)
    }

    pub fn wrap(&self, data: Vec<u8>) -> Mask {
        Mask {
            width: u32::try_from(self.width).unwrap_or(1),
            height: u32::try_from(self.height).unwrap_or(1),
            data,
        }
    }
}

/// Moyenne sur un carré de côté `2 r + 1`, bords compris (somme glissante).
#[allow(clippy::cast_precision_loss)]
fn boxed(v: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut rows = vec![0.0f32; w * h];
    for y in 0..h {
        let line = &v[y * w..(y + 1) * w];
        let mut sum: f64 = line[..r.min(w)].iter().map(|v| f64::from(*v)).sum();
        for x in 0..w {
            if x + r < w {
                sum += f64::from(line[x + r]);
            }
            if x > r {
                sum -= f64::from(line[x - r - 1]);
            }
            let n = (x + r).min(w - 1) - x.saturating_sub(r) + 1;
            #[allow(clippy::cast_possible_truncation)]
            {
                rows[y * w + x] = (sum / n as f64) as f32;
            }
        }
    }
    let mut out = vec![0.0f32; w * h];
    let mut sums = vec![0.0f64; w];
    for row in rows.chunks_exact(w).take(r) {
        for (s, v) in sums.iter_mut().zip(row) {
            *s += f64::from(*v);
        }
    }
    for y in 0..h {
        if y + r < h {
            for x in 0..w {
                sums[x] += f64::from(rows[(y + r) * w + x]);
            }
        }
        if y > r {
            for x in 0..w {
                sums[x] -= f64::from(rows[(y - r - 1) * w + x]);
            }
        }
        let n = (y + r).min(h - 1) - y.saturating_sub(r) + 1;
        for x in 0..w {
            #[allow(clippy::cast_possible_truncation)]
            {
                out[y * w + x] = (sums[x] / n as f64) as f32;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_average_is_right_up_to_the_edges() {
        let v: Vec<f32> = (0..35).map(|i| (i * i % 11) as f32).collect();
        let out = boxed(&v, 7, 5, 2);
        for y in 0..5usize {
            for x in 0..7usize {
                let (mut sum, mut n) = (0.0, 0.0);
                for b in y.saturating_sub(2)..(y + 3).min(5) {
                    for a in x.saturating_sub(2)..(x + 3).min(7) {
                        sum += v[b * 7 + a];
                        n += 1.0;
                    }
                }
                assert!((out[y * 7 + x] - sum / n).abs() < 1e-4, "{x},{y}");
            }
        }
    }

    /// Réponse grossière et décalée : le bord revient sur celui de l'image.
    #[test]
    fn a_rough_answer_snaps_to_the_edge_of_the_picture() {
        let mut picture = Picture::plain(320, 200, [40, 60, 120]);
        for y in 0..200usize {
            for x in 163..320usize {
                picture.rgba[(y * 320 + x) * 4..][..3].copy_from_slice(&[200, 180, 90]);
            }
        }
        let guide = Guide::new(&picture);
        let rough: Vec<f32> = (0..200 * 320)
            .map(|i| if i % 320 < 156 { 1.0 } else { 0.0 })
            .collect();
        let mask = guide.mask(&rough, 0.001);
        assert!(mask.get(150, 100) > 230);
        assert!(mask.get(160, 100) > 200, "{}", mask.get(160, 100));
        assert!(mask.get(168, 100) < 40, "{}", mask.get(168, 100));
    }
}
