//! Petits utilitaires internes autour des HWND.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;

/// Nom de classe Win32 d'une fenêtre (vide si inconnue).
pub(crate) fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: `buf` est un tampon valide et sa taille est transmise ; un HWND invalide
    // renvoie simplement 0.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    let len = usize::try_from(len).unwrap_or(0).min(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Convertit un HWND en entier, pour le stocker dans des types `Send + Sync`.
pub(crate) fn hwnd_to_isize(hwnd: HWND) -> isize {
    hwnd.0 as isize
}

/// Opération inverse de [`hwnd_to_isize`].
pub(crate) fn isize_to_hwnd(value: isize) -> HWND {
    HWND(value as *mut core::ffi::c_void)
}
