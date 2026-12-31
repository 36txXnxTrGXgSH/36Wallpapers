//! Instance unique : empêche deux 36Wallpapers de se superposer sur le bureau.

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::HSTRING;

use crate::{FfiError, Result};

/// Verrou d'instance unique, relâché quand il est détruit (ou à la fin du processus).
#[derive(Debug)]
pub struct SingleInstance {
    handle: HANDLE,
}

// SAFETY: un handle de mutex nommé est un simple identifiant noyau, utilisable et
// fermable depuis n'importe quel thread.
unsafe impl Send for SingleInstance {}

impl SingleInstance {
    /// Prend le verrou de l'appli principale. `Ok(None)` si elle tourne déjà dans la session.
    pub fn acquire() -> Result<Option<Self>> {
        Self::acquire_named("Instance")
    }

    /// Prend le verrou `name` (ex. `"Interface"` pour la fenêtre de bibliothèque).
    pub fn acquire_named(name: &str) -> Result<Option<Self>> {
        let full = HSTRING::from(format!("Local\\36Wallpapers.{name}{}", trial_suffix()));
        // SAFETY: chaîne valide pendant l'appel ; mutex local à la session (`Local\`),
        // pas de droits spéciaux.
        let handle =
            unsafe { CreateMutexW(None, false, &full) }.map_err(|source| FfiError::Win32 {
                context: "CreateMutexW",
                source,
            })?;
        // SAFETY: lu immédiatement après CreateMutexW, sur le même thread.
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let guard = Self { handle };
        Ok(if already { None } else { Some(guard) })
    }
}

/// Version de développement seulement : `WP36_ESSAI` donne à une copie d'essai (et aux
/// processus qu'elle lance) ses propres verrous, sans gêner l'appli de l'utilisateur.
fn trial_suffix() -> String {
    if cfg!(debug_assertions) {
        std::env::var("WP36_ESSAI").map_or_else(|_| String::new(), |name| format!(".{name}"))
    } else {
        String::new()
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: handle obtenu par CreateMutexW et fermé une seule fois.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}
