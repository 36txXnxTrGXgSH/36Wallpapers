//! Opérations du shell Windows sur les fichiers.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
    SHFileOperationW,
};
use windows::core::PCWSTR;

/// Petit son système : `true` = succès (« astérisque »), `false` = refus (« exclamation »).
/// Utile en jeu, où Windows masque les notifications.
pub fn beep(ok: bool) {
    use windows::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_ICONEXCLAMATION};
    let kind = if ok {
        MB_ICONASTERISK
    } else {
        MB_ICONEXCLAMATION
    };
    // SAFETY: appel sans pointeur ; un échec (pas de carte son) est sans conséquence.
    let _ = unsafe { MessageBeep(kind) };
}

/// Envoie un fichier à la corbeille (récupérable), sans boîte de dialogue.
///
/// Renvoie `false` si le shell a refusé (fichier ouvert ailleurs, chemin absent…).
pub fn recycle(path: &Path) -> bool {
    // SHFileOperation attend une liste de chemins terminée par un double zéro.
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        #[allow(clippy::cast_possible_truncation)] // drapeaux 16 bits par définition
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    // SAFETY: `op` est entièrement initialisée ; `from` (double zéro final) vit jusqu'à la
    // fin de l'appel, synchrone.
    let code = unsafe { SHFileOperationW(&mut op) };
    code == 0 && !op.fAnyOperationsAborted.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Met un vrai fichier à la corbeille : ignoré par défaut (laisse une trace dans la
    /// corbeille de l'utilisateur).
    #[test]
    #[ignore = "écrit dans la corbeille"]
    fn recycles_a_file() {
        let path = std::env::temp_dir().join(format!("36wp-corbeille-{}.txt", std::process::id()));
        std::fs::write(&path, b"test").unwrap();
        assert!(recycle(&path));
        assert!(!path.exists());
        assert!(!recycle(&path), "un fichier absent n'est pas « recyclé »");
    }
}
