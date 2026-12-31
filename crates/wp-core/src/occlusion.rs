//! Le bureau est-il encore visible ? Part d'un écran que les fenêtres ne cachent pas.
//!
//! Une seule fenêtre agrandie est facile à reconnaître ; deux fenêtres côte à côte, ou
//! une grande fenêtre simplement étirée, cachent pourtant tout autant le fond. On calcule
//! donc la surface réellement découverte (géométrie seule, sans dépendance Windows).

/// Rectangle en pixels physiques (`right` et `bottom` exclus).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    fn is_empty(self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    fn area(self) -> i64 {
        if self.is_empty() {
            0
        } else {
            (i64::from(self.right) - i64::from(self.left))
                * (i64::from(self.bottom) - i64::from(self.top))
        }
    }

    fn intersect(self, other: Self) -> Option<Self> {
        let r = Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );
        (!r.is_empty()).then_some(r)
    }
}

/// Part visible en dessous de laquelle le fond est considéré comme caché : les coins
/// arrondis de Windows 11 et un liseré entre deux fenêtres ne comptent pas.
pub const HIDDEN_BELOW: f64 = 0.005;

/// Part de `area` (0 à 1) qu'aucune fenêtre ne recouvre. Une zone vide compte comme cachée.
pub fn visible_fraction(area: Rect, windows: &[Rect]) -> f64 {
    let total = area.area();
    if total == 0 {
        return 0.0;
    }
    let covering: Vec<Rect> = windows.iter().filter_map(|w| w.intersect(area)).collect();
    // Balayage par bandes horizontales : entre deux ordonnées consécutives, l'ensemble
    // des fenêtres présentes ne change pas ; il reste à mesurer une union d'intervalles.
    let mut ys: Vec<i32> = covering.iter().flat_map(|r| [r.top, r.bottom]).collect();
    ys.sort_unstable();
    ys.dedup();
    let mut covered = 0i64;
    let mut spans: Vec<(i32, i32)> = Vec::with_capacity(covering.len());
    for band in ys.windows(2) {
        let (top, bottom) = (band[0], band[1]);
        spans.clear();
        spans.extend(
            covering
                .iter()
                .filter(|r| r.top <= top && r.bottom >= bottom)
                .map(|r| (r.left, r.right)),
        );
        spans.sort_unstable();
        let mut width = 0i64;
        let mut reached = i32::MIN;
        for &(left, right) in &spans {
            let from = left.max(reached);
            if right > from {
                width += i64::from(right) - i64::from(from);
                reached = right;
            }
        }
        covered += width * (i64::from(bottom) - i64::from(top));
    }
    #[allow(clippy::cast_precision_loss)] // surfaces d'écran, bien en deçà de 2^53
    let fraction = (total - covered) as f64 / total as f64;
    fraction
}

/// Vrai si les fenêtres cachent (presque) toute la zone.
pub fn is_hidden(area: Rect, windows: &[Rect]) -> bool {
    visible_fraction(area, windows) < HIDDEN_BELOW
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::new(0, 0, 1000, 500);

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn nothing_covers() {
        assert!(close(visible_fraction(SCREEN, &[]), 1.0));
        // Fenêtre sur un autre écran, ou de taille nulle.
        let elsewhere = [Rect::new(2000, 0, 3000, 500), Rect::new(10, 10, 10, 400)];
        assert!(close(visible_fraction(SCREEN, &elsewhere), 1.0));
    }

    #[test]
    fn side_by_side_windows_hide_the_desktop() {
        let halves = [Rect::new(0, 0, 500, 500), Rect::new(500, 0, 1000, 500)];
        assert!(is_hidden(SCREEN, &halves));
        // L'une des deux s'écarte de 60 px : le fond réapparaît.
        let moved = [Rect::new(0, 0, 500, 500), Rect::new(560, 0, 1060, 500)];
        assert!(!is_hidden(SCREEN, &moved));
        assert!(close(visible_fraction(SCREEN, &moved), 0.06));
    }

    #[test]
    fn overlaps_are_counted_once() {
        let stacked = [
            Rect::new(0, 0, 600, 500),
            Rect::new(100, 100, 600, 400),
            Rect::new(400, 0, 800, 250),
        ];
        // 600×500 + 200×250 = 350 000 sur 500 000.
        assert!(close(visible_fraction(SCREEN, &stacked), 0.3));
    }

    #[test]
    fn a_hole_between_windows_is_seen() {
        let around = [
            Rect::new(0, 0, 1000, 200),
            Rect::new(0, 300, 1000, 500),
            Rect::new(0, 200, 400, 300),
            Rect::new(600, 200, 1000, 300),
        ];
        assert!(close(visible_fraction(SCREEN, &around), 0.04));
        assert!(!is_hidden(SCREEN, &around));
    }

    #[test]
    fn rounded_corners_do_not_count() {
        // Liseré d'un pixel autour d'une fenêtre, sur la zone de travail d'un écran 1080p.
        let work = Rect::new(0, 0, 1920, 1040);
        assert!(is_hidden(work, &[Rect::new(1, 1, 1919, 1039)]));
    }

    #[test]
    fn negative_coordinates_and_overflowing_windows() {
        let left_screen = Rect::new(-1920, -200, 0, 880);
        assert!(is_hidden(left_screen, &[Rect::new(-1928, -208, 8, 888)]));
        assert!(is_hidden(
            left_screen,
            &[Rect::new(i32::MIN, i32::MIN, i32::MAX, i32::MAX)]
        ));
        assert!(close(visible_fraction(Rect::new(0, 0, 0, 0), &[]), 0.0));
    }
}
