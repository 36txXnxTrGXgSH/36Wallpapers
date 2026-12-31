//! Cadrage : où se place l'image d'une scène dans son cadre, et le cadre sur l'écran.
//!
//! Sans cadre ([`Canvas`]), la scène épouse chaque écran : l'image le remplit toujours. Avec
//! un cadre, l'image s'y place librement ; un écran d'une autre forme montre le cadre
//! entier (l'image continue autour, puis une copie floue ou une couleur) ou se remplit.

use crate::scene::{Background, Canvas, Scene};

/// Bornes du zoom dans un cadre ; 1 = l'image remplit juste le cadre.
pub const ZOOM_MIN: f32 = 0.05;
pub const ZOOM_MAX: f32 = 8.0;
/// Part de l'image (ou du cadre) qui reste toujours en vue : elle ne se perd pas.
const REACH: f32 = 0.1;
/// Distance (en part de l'image) sur laquelle la marge des effets de mouvement s'efface.
const MARGIN_FADE: f32 = 0.03;

/// Partie de l'image montrée à l'écran : largeur, hauteur, gauche, haut (en part de
/// l'image). Déborde de 0..1 là où l'image ne couvre pas l'écran.
pub fn view(scene: &Scene, aspect: f32, picture_aspect: f32) -> [f32; 4] {
    let Background::Picture { focus, zoom } = &scene.background else {
        return [1.0, 1.0, 0.0, 0.0];
    };
    let margin = scene.margin();
    match &scene.canvas {
        Some(canvas) => {
            let own = canvas.aspect();
            let framed = in_frame(*focus, *zoom, own, picture_aspect);
            keep_margin(on_screen(framed, own, aspect, canvas.fill), margin)
        }
        None => {
            // L'écran est toujours rempli, et les effets de mouvement ont leur marge.
            let [w, h] = cover(aspect, picture_aspect);
            let shrink = (1.0 - 2.0 * margin) / zoom.max(1.0);
            let (w, h) = (w * shrink, h * shrink);
            let place = |size: f32, focus: f32| {
                (focus - size * 0.5).clamp(margin, (1.0 - margin - size).max(margin))
            };
            [w, h, place(w, focus[0]), place(h, focus[1])]
        }
    }
}

/// Plus grande partie de l'image de cette forme : c'est le zoom 1.
fn cover(aspect: f32, picture_aspect: f32) -> [f32; 2] {
    [
        (aspect / picture_aspect).min(1.0),
        (picture_aspect / aspect).min(1.0),
    ]
}

/// Partie de l'image que montre le cadre.
fn in_frame(focus: [f32; 2], zoom: f32, aspect: f32, picture_aspect: f32) -> [f32; 4] {
    let zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
    let [w, h] = cover(aspect, picture_aspect).map(|s| s / zoom);
    [w, h, start(focus[0], w), start(focus[1], h)]
}

/// Bord gauche (ou haut) d'une vue de taille `size` centrée sur `focus`.
fn start(focus: f32, size: f32) -> f32 {
    let seen = REACH * size.min(1.0);
    (focus - size * 0.5).clamp(seen - size, 1.0 - seen)
}

/// Passe du cadre à un écran d'une autre forme, sans déformer.
fn on_screen([w, h, x, y]: [f32; 4], own: f32, screen: f32, fill: bool) -> [f32; 4] {
    // Cadre entier : on élargit la vue dans le sens où l'écran dépasse. Remplir : on la
    // resserre dans l'autre.
    let ratio = screen / own;
    let (kw, kh) = if (ratio > 1.0) == fill {
        (1.0, 1.0 / ratio)
    } else {
        (ratio, 1.0)
    };
    let (nw, nh) = (w * kw, h * kh);
    [nw, nh, x + (w - nw) * 0.5, y + (h - nh) * 0.5]
}

/// Image qui couvre tout l'écran : garde la marge des effets de mouvement, pour que ses
/// bords ne se voient pas. La marge s'efface peu à peu dès qu'un bord entre dans l'écran.
fn keep_margin([w, h, x, y]: [f32; 4], margin: f32) -> [f32; 4] {
    let bare = [-x, -y, x + w - 1.0, y + h - 1.0]
        .into_iter()
        .fold(0.0, f32::max);
    let part = (1.0 - bare / MARGIN_FADE).max(0.0);
    if margin <= 0.0 || part <= 0.0 {
        return [w, h, x, y];
    }
    let room = 1.0 - 2.0 * margin;
    let shrink = (room / w).min(room / h).min(1.0);
    let place = |at: f32, size: f32| {
        let new = size * shrink;
        (at + (size - new) * 0.5).clamp(margin, (1.0 - margin - new).max(margin))
    };
    let blend = |from: f32, to: f32| from + (to - from) * part;
    [
        blend(w, w * shrink),
        blend(h, h * shrink),
        blend(x, place(x, w)),
        blend(y, place(y, h)),
    ]
}

/// Image posée sur le cadre : gauche, haut, largeur, hauteur, en part du cadre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Placed {
    /// D'après les réglages de la scène.
    pub fn of(focus: [f32; 2], zoom: f32, canvas: &Canvas, picture_aspect: f32) -> Self {
        let [w, h, x, y] = in_frame(focus, zoom, canvas.aspect(), picture_aspect);
        Self {
            x: -x / w,
            y: -y / h,
            width: 1.0 / w,
            height: 1.0 / h,
        }
    }

    /// Réglages (point au centre du cadre, zoom) qui donnent cette place.
    pub fn settings(&self, canvas: &Canvas, picture_aspect: f32) -> ([f32; 2], f32) {
        let [w, _] = cover(canvas.aspect(), picture_aspect);
        let zoom = (w * self.width).clamp(ZOOM_MIN, ZOOM_MAX);
        let focus = [(0.5 - self.x) / self.width, (0.5 - self.y) / self.height];
        // Mêmes bornes que l'affichage : la suite du geste repart de ce qui est montré.
        let [w, h, x, y] = in_frame(focus, zoom, canvas.aspect(), picture_aspect);
        ([x + w * 0.5, y + h * 0.5], zoom)
    }

    #[must_use]
    pub fn moved(&self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..*self
        }
    }

    /// Agrandit de `factor` autour d'un point du cadre, qui ne bouge pas.
    #[must_use]
    pub fn scaled(&self, factor: f32, around: (f32, f32)) -> Self {
        Self {
            x: around.0 + (self.x - around.0) * factor,
            y: around.1 + (self.y - around.1) * factor,
            width: self.width * factor,
            height: self.height * factor,
        }
    }

    /// Colle les bords et le milieu de l'image à ceux du cadre quand ils sont à moins de
    /// `near` (horizontal, vertical, en part du cadre).
    #[must_use]
    pub fn snapped(&self, near: (f32, f32)) -> Self {
        let pull = |at: f32, size: f32, near: f32| {
            [-at, 1.0 - at - size, 0.5 - at - size * 0.5]
                .into_iter()
                .filter(|gap| gap.abs() <= near)
                .min_by(|a, b| a.abs().total_cmp(&b.abs()))
                .map_or(at, |gap| at + gap)
        };
        Self {
            x: pull(self.x, self.width, near.0),
            y: pull(self.y, self.height, near.1),
            ..*self
        }
    }
}

/// Zoom qui montre l'image entière dans le cadre.
pub fn whole(canvas: &Canvas, picture_aspect: f32) -> f32 {
    let [w, h] = cover(canvas.aspect(), picture_aspect);
    w.min(h).max(ZOOM_MIN)
}

/// Zoom qui montre l'image à sa taille : un point de l'image par point du cadre.
#[allow(clippy::cast_precision_loss)]
pub fn natural(canvas: &Canvas, picture: (u32, u32)) -> f32 {
    let (pw, ph) = (picture.0.max(1) as f32, picture.1.max(1) as f32);
    let [w, _] = cover(canvas.aspect(), pw / ph);
    (w * pw / canvas.width.max(1) as f32).clamp(ZOOM_MIN, ZOOM_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Layer;

    fn scene(canvas: Option<Canvas>, focus: [f32; 2], zoom: f32) -> Scene {
        Scene {
            background: Background::Picture { focus, zoom },
            canvas,
            ..Scene::default()
        }
    }

    fn near(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    #[test]
    fn without_a_frame_the_screen_is_always_filled() {
        for (screen, picture) in [(3.55, 0.5), (0.56, 2.4), (1.77, 1.77), (2.39, 1.5)] {
            for focus in [0.0, 0.3, 1.0] {
                let mut scene = scene(None, [focus, focus], 1.0);
                scene.layers = vec![
                    Layer::new("camera"),
                    Layer::new("parallax").with("strength", 2.0),
                ];
                let [w, h, x, y] = view(&scene, screen, picture);
                let m = scene.margin();
                assert!(m > 0.05);
                assert!(x >= m - 1e-5 && y >= m - 1e-5);
                assert!(x + w <= 1.0 - m + 1e-5 && y + h <= 1.0 - m + 1e-5);
                // Pas d'étirement.
                assert!((w * picture / h / screen - 1.0).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn a_picture_keeps_its_own_frame() {
        // Portrait 800×1600 sur un écran 3200×1600 : entier, au milieu, quatre fois plus
        // large que lui.
        let own = scene(Some(Canvas::new(800, 1600)), [0.5; 2], 1.0);
        assert!(near(view(&own, 0.5, 0.5), [1.0, 1.0, 0.0, 0.0]));
        assert!(near(view(&own, 2.0, 0.5), [4.0, 1.0, -1.5, 0.0]));
        // Ou bien l'écran se remplit, quitte à couper le cadre.
        let mut fill = own.clone();
        fill.canvas.as_mut().unwrap().fill = true;
        assert!(near(view(&fill, 2.0, 0.5), [1.0, 0.25, 0.0, 0.375]));
        // Écran plus étroit que le cadre : même règle dans l'autre sens.
        let wide = scene(Some(Canvas::new(2000, 1000)), [0.5; 2], 1.0);
        assert!(near(view(&wide, 1.0, 2.0), [1.0, 2.0, 0.0, -0.5]));
    }

    #[test]
    fn nothing_is_ever_stretched() {
        for screen in [0.46f32, 1.0, 1.78, 2.39] {
            for picture in [0.5f32, 1.5, 2.4] {
                for zoom in [0.3, 1.0, 2.5] {
                    for fill in [false, true] {
                        let canvas = Canvas {
                            fill,
                            ..Canvas::new(1920, 1080)
                        };
                        let mut scene = scene(Some(canvas), [0.2, 0.9], zoom);
                        scene.layers = vec![Layer::new("camera")];
                        let [w, h, ..] = view(&scene, screen, picture);
                        assert!((w * picture / h / screen - 1.0).abs() < 1e-3);
                    }
                }
            }
        }
    }

    #[test]
    fn moving_effects_do_not_show_the_edges() {
        let mut scene = scene(Some(Canvas::new(1920, 1080)), [0.5; 2], 1.0);
        scene.layers = vec![Layer::new("parallax").with("strength", 2.0)];
        let m = scene.margin();
        let [w, h, x, y] = view(&scene, 16.0 / 9.0, 16.0 / 9.0);
        assert!(m > 0.02 && x >= m - 1e-5 && y >= m - 1e-5);
        assert!(x + w <= 1.0 - m + 1e-5 && y + h <= 1.0 - m + 1e-5);
        // Glisser l'image d'un rien ne la fait pas sauter.
        let mut last = view(&scene, 16.0 / 9.0, 16.0 / 9.0);
        for step in 0..200u8 {
            scene.background = Background::Picture {
                focus: [0.5 + f32::from(step) * 0.0005, 0.5],
                zoom: 1.0,
            };
            let now = view(&scene, 16.0 / 9.0, 16.0 / 9.0);
            for (a, b) in now.iter().zip(last) {
                assert!((a - b).abs() < 0.006, "saut de {last:?} à {now:?}");
            }
            last = now;
        }
        assert!((last[0] - 1.0).abs() < 1e-3, "image à sa taille : {last:?}");
    }

    #[test]
    fn the_picture_cannot_be_lost() {
        for focus in [[-50.0, 0.5], [0.5, 80.0], [9.0, -9.0]] {
            for zoom in [0.0, 0.2, 1.0, 100.0] {
                let scene = scene(Some(Canvas::new(1920, 1080)), focus, zoom);
                let [w, h, x, y] = view(&scene, 16.0 / 9.0, 0.7);
                assert!(x < 1.0 && x + w > 0.0 && y < 1.0 && y + h > 0.0);
            }
        }
    }

    #[test]
    fn a_place_and_its_settings_say_the_same_thing() {
        let canvas = Canvas::new(1920, 1080);
        for picture in [0.56, 1.0, 1.78, 2.4] {
            for (focus, zoom) in [([0.5, 0.5], 1.0), ([0.1, 0.7], 0.4), ([0.8, 0.2], 3.0)] {
                let place = Placed::of(focus, zoom, &canvas, picture);
                let (f, z) = place.settings(&canvas, picture);
                assert!((z - zoom).abs() < 1e-3, "{z} au lieu de {zoom}");
                assert!((f[0] - focus[0]).abs() < 1e-3 && (f[1] - focus[1]).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn dragging_scaling_and_snapping() {
        let canvas = Canvas::new(1000, 1000);
        let place = Placed::of([0.5; 2], 1.0, &canvas, 1.0);
        let moved = place.moved(0.25, 0.0);
        let (focus, _) = moved.settings(&canvas, 1.0);
        assert!((focus[0] - 0.25).abs() < 1e-4, "l'image suit la main");
        // Le coin opposé reste en place.
        let half = place.scaled(0.5, (1.0, 1.0));
        assert!((half.x + half.width - 1.0).abs() < 1e-5 && (half.x - 0.5).abs() < 1e-5);
        assert_eq!(half.moved(0.004, -0.003).snapped((0.01, 0.01)), half);
        let away = half.moved(-0.1, -0.1);
        assert_eq!(away.snapped((0.01, 0.01)), away);
    }

    #[test]
    fn ready_made_sizes() {
        let canvas = Canvas::new(1920, 1080);
        let fits = |zoom| {
            let p = Placed::of([0.5; 2], zoom, &canvas, 0.5);
            (p.width, p.height)
        };
        let (w, h) = fits(whole(&canvas, 0.5));
        assert!((h - 1.0).abs() < 1e-3 && w < 1.0);
        let (w, h) = fits(1.0);
        assert!((w - 1.0).abs() < 1e-3 && h > 1.0);
        let p = Placed::of([0.5; 2], natural(&canvas, (960, 1920)), &canvas, 0.5);
        assert!((p.width - 0.5).abs() < 1e-3);
    }
}
