//! Détection des moments forts d'une capture (calcul pur, testable) : à partir du volume
//! sonore par tranche et des changements d'image, on repère les passages où « il se passe
//! quelque chose » (tirs, explosions, cris, changements de scène) et on propose les
//! meilleurs extraits.

/// Un moment fort proposé.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Highlight {
    /// Début et fin de l'extrait proposé (s).
    pub start: f64,
    pub end: f64,
    /// Instant le plus intense (s).
    pub peak: f64,
    /// Intensité relative (0..1, 1 = le moment le plus fort de la vidéo).
    pub score: f32,
}

/// Durée d'une tranche d'analyse du son (s).
pub const BLOCK: f64 = 0.25;

/// Choisit au plus `max` extraits de `window` secondes qui ne se chevauchent pas.
///
/// - `loudness` : volume (dB) de chaque tranche de [`BLOCK`] secondes ;
/// - `visual` : (instant, changement d'image 0..1) aux images analysées.
pub fn pick(
    loudness: &[f32],
    visual: &[(f64, f32)],
    duration: f64,
    window: f64,
    max: usize,
) -> Vec<Highlight> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let blocks = ((duration / BLOCK).ceil() as usize)
        .max(loudness.len())
        .max(1);
    // Son : au-dessus du niveau habituel (médiane), rapporté à l'écart médiane → 90e centile.
    let audio = normalized(loudness, blocks);
    // Image : changement interpolé sur la grille des tranches.
    let mut image = vec![0.0f32; blocks];
    for pair in visual.windows(2) {
        let ((t0, v0), (t1, v1)) = (pair[0], pair[1]);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (first, last) = ((t0 / BLOCK) as usize, ((t1 / BLOCK) as usize).min(blocks));
        for (b, slot) in image.iter_mut().enumerate().take(last).skip(first) {
            #[allow(clippy::cast_precision_loss)]
            let t = b as f64 * BLOCK;
            #[allow(clippy::cast_possible_truncation)]
            let k = ((t - t0) / (t1 - t0).max(1e-6)) as f32;
            *slot = v0 + (v1 - v0) * k;
        }
    }
    let image = normalized(&image, blocks);
    let raw: Vec<f32> = audio.iter().zip(&image).map(|(a, v)| a + 0.5 * v).collect();
    // Lissage sur 2 s : un pic isolé (clic) compte moins qu'une action soutenue.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let half = ((1.0 / BLOCK) as usize).max(1);
    let smooth: Vec<f32> = (0..blocks)
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(blocks));
            #[allow(clippy::cast_precision_loss)]
            let n = (b - a) as f32;
            raw[a..b].iter().sum::<f32>() / n
        })
        .collect();
    let best = smooth.iter().copied().fold(0.0f32, f32::max);
    if best <= 0.0 {
        return Vec::new();
    }
    let mut order: Vec<usize> = (0..blocks).collect();
    order.sort_by(|a, b| smooth[*b].total_cmp(&smooth[*a]));
    let mut picked: Vec<Highlight> = Vec::new();
    let window = window.min(duration).max(1.0);
    for i in order {
        if picked.len() >= max || smooth[i] < best * 0.35 {
            break;
        }
        #[allow(clippy::cast_precision_loss)]
        let peak = (i as f64 + 0.5) * BLOCK;
        // L'extrait commence un peu avant le pic (on voit venir l'action).
        let start = (peak - window * 0.6).clamp(0.0, (duration - window).max(0.0));
        let end = (start + window).min(duration);
        if picked.iter().any(|h| start < h.end && h.start < end) {
            continue;
        }
        picked.push(Highlight {
            start,
            end,
            peak,
            score: smooth[i] / best,
        });
    }
    picked.sort_by(|a, b| a.start.total_cmp(&b.start));
    picked
}

/// Valeurs ramenées à « 0 = habituel, 1 = fort » (médiane → 90e centile), sans négatif.
fn normalized(values: &[f32], len: usize) -> Vec<f32> {
    let mut v: Vec<f32> = values
        .iter()
        .copied()
        .chain(std::iter::repeat(f32::NAN))
        .take(len)
        .collect();
    let mut sorted: Vec<f32> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if sorted.is_empty() {
        return vec![0.0; len];
    }
    sorted.sort_by(f32::total_cmp);
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let at = |q: f32| sorted[((sorted.len() - 1) as f32 * q) as usize];
    let (median, high) = (at(0.5), at(0.9));
    let spread = (high - median).max(1e-3);
    for x in &mut v {
        *x = if x.is_finite() {
            ((*x - median) / spread).max(0.0)
        } else {
            0.0
        };
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_loud_moments_without_overlap() {
        // 120 s de fond calme à −40 dB, deux explosions (à 30 s et 90 s) et un bruit bref.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let n = (120.0 / BLOCK) as usize;
        let mut loud = vec![-40.0f32; n];
        for (t, len) in [(30.0, 3.0), (90.0, 2.0)] {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            loud[((t / BLOCK) as usize)..(((t + len) / BLOCK) as usize)].fill(-8.0);
        }
        loud[200] = -10.0; // 50 s : un clic isolé
        let visual = vec![(0.0, 0.1), (60.0, 0.1), (62.0, 0.1), (120.0, 0.1)];
        let found = pick(&loud, &visual, 120.0, 10.0, 3);
        assert!(found.len() >= 2, "{found:?}");
        assert!(found.iter().any(|h| h.peak > 29.0 && h.peak < 34.0));
        assert!(found.iter().any(|h| h.peak > 89.0 && h.peak < 93.0));
        for h in &found {
            assert!((h.end - h.start - 10.0).abs() < 1e-6 && h.start >= 0.0 && h.end <= 120.0);
        }
        for w in found.windows(2) {
            assert!(w[0].end <= w[1].start, "chevauchement : {found:?}");
        }
        // L'explosion la plus longue est la plus forte.
        let best = found
            .iter()
            .max_by(|a, b| a.score.total_cmp(&b.score))
            .unwrap();
        assert!(best.peak < 40.0);
    }

    #[test]
    fn silent_video_gives_nothing() {
        assert!(pick(&[-60.0; 40], &[], 10.0, 5.0, 3).is_empty());
    }
}
