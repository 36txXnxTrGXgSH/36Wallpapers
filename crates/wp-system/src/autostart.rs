//! Lancement automatique à l'ouverture de session.
//!
//! Clé `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` : propre à l'utilisateur,
//! aucun droit administrateur nécessaire, visible et désactivable dans le Gestionnaire
//! des tâches (onglet « Applications de démarrage »).

use std::path::Path;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "36Wallpapers";

/// Erreur d'accès au registre.
#[derive(Debug, thiserror::Error)]
#[error("registre Windows : {0}")]
pub struct AutostartError(#[from] windows_result::Error);

/// Vrai si 36Wallpapers est inscrit au démarrage (quel que soit le chemin inscrit).
pub fn is_enabled() -> bool {
    windows_registry::CURRENT_USER
        .open(RUN_KEY)
        .and_then(|key| key.get_string(VALUE_NAME))
        .is_ok()
}

/// Vrai si l'inscription pointe vers `exe` (sinon il faut la mettre à jour, l'appli
/// ayant pu être déplacée).
pub fn points_to(exe: &Path) -> bool {
    windows_registry::CURRENT_USER
        .open(RUN_KEY)
        .and_then(|key| key.get_string(VALUE_NAME))
        .is_ok_and(|value| value == command_line(exe))
}

/// Inscrit ou désinscrit `exe` au démarrage.
pub fn set(enabled: bool, exe: &Path) -> Result<(), AutostartError> {
    let key = windows_registry::CURRENT_USER.create(RUN_KEY)?;
    if enabled {
        key.set_string(VALUE_NAME, command_line(exe))?;
    } else if key.get_string(VALUE_NAME).is_ok() {
        key.remove_value(VALUE_NAME)?;
    }
    Ok(())
}

/// Commande inscrite : chemin entre guillemets (il contient des espaces).
fn command_line(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_is_quoted() {
        let exe = Path::new(r"D:\AI\Application Windows\36Wallpapers\36Wallpapers.exe");
        assert_eq!(
            command_line(exe),
            r#""D:\AI\Application Windows\36Wallpapers\36Wallpapers.exe""#
        );
    }
}
