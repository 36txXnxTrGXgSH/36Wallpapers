//! Souris et touches pour les scènes interactives.
//!
//! Aucun crochet global : on lit l'état du moment, seulement quand une scène s'en sert et
//! qu'elle est visible. Seules les touches choisies par l'utilisateur (quatre au plus) sont
//! regardées ; rien n'est mémorisé ni journalisé.

use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, WindowFromPoint,
};

use crate::monitors::PixelRect;
use crate::util::class_name;

/// La touche est-elle enfoncée en ce moment ?
fn is_down(key: u16) -> bool {
    // SAFETY: appel sans pointeur ; un code inconnu renvoie 0.
    let state = unsafe { GetAsyncKeyState(i32::from(key)) };
    state.cast_unsigned() & 0x8000 != 0
}

/// Position de la souris sur le bureau virtuel (px).
pub fn cursor() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: pointeur vers une structure locale ; échoue si la session est verrouillée.
    unsafe { GetCursorPos(&raw mut point) }.ok()?;
    Some((point.x, point.y))
}

/// Position dans `rect`, de 0 à 1 ; `None` si la souris est ailleurs.
#[allow(clippy::cast_precision_loss)]
pub fn cursor_in(rect: PixelRect) -> Option<(f32, f32)> {
    let (x, y) = cursor()?;
    let u = (x - rect.x) as f32 / rect.width.max(1) as f32;
    let v = (y - rect.y) as f32 / rect.height.max(1) as f32;
    ((0.0..1.0).contains(&u) && (0.0..1.0).contains(&v)).then_some((u, v))
}

/// La souris est-elle au-dessus du bureau (et non d'une fenêtre) ?
fn over_desktop() -> bool {
    let Some((x, y)) = cursor() else { return false };
    // SAFETY: appels sans pointeur ; une fenêtre absente donne un HWND nul, sans classe.
    let root = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
    // Bureau de Windows, ou celui qu'un autre programme dessine par-dessus.
    matches!(class_name(root).as_str(), "Progman" | "WorkerW")
        || crate::desktop::is_desktop_cover(root)
}

/// Repère les nouveaux clics sur le bureau et les frappes des touches choisies.
#[derive(Debug, Default)]
pub struct Presses {
    button: bool,
    keys: Vec<(u16, bool)>,
}

impl Presses {
    /// Un clic gauche vient-il de commencer sur le bureau ?
    pub fn clicked(&mut self) -> bool {
        let down = is_down(VK_LBUTTON.0);
        let new = down && !self.button;
        self.button = down;
        new && over_desktop()
    }

    /// Quelles touches de `keys` viennent d'être enfoncées ?
    pub fn pressed(&mut self, keys: &[u16]) -> Vec<bool> {
        if self.keys.len() != keys.len() || self.keys.iter().zip(keys).any(|(a, b)| a.0 != *b) {
            self.keys = keys.iter().map(|k| (*k, true)).collect();
        }
        self.keys
            .iter_mut()
            .map(|(key, before)| {
                let down = is_down(*key);
                let new = down && !*before;
                *before = down;
                new
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_is_relative_to_the_screen() {
        // Écran impossible à atteindre : toujours en dehors.
        let far = PixelRect {
            x: 900_000,
            y: 900_000,
            width: 10,
            height: 10,
        };
        assert_eq!(cursor_in(far), None);
    }

    #[test]
    fn keys_already_down_do_not_count() {
        let mut presses = Presses::default();
        // Première lecture : référence, jamais une frappe.
        assert_eq!(presses.pressed(&[0x87, 0x86]), [false, false]);
        assert!(presses.pressed(&[]).is_empty());
    }
}
