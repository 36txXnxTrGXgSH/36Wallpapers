//! Emplacements des fichiers de l'application.
//!
//! Tout reste dans le dossier de l'application (portable) : la racine est le premier
//! dossier parent de l'exécutable qui contient `LISEZ-MOI.md`. En développement, c'est
//! la racine du workspace (l'exe est dans `target\release`) ; en version portable, c'est
//! le dossier de l'exe lui-même.

use std::path::{Path, PathBuf};

/// Fichier qui marque la racine de l'application.
const ROOT_MARKER: &str = "LISEZ-MOI.md";

/// Racine des données de l'application (voir l'en-tête du module).
pub fn app_root() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    find_root(&exe_dir)
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA").map(|dir| PathBuf::from(dir).join("36Wallpapers"))
        })
        .unwrap_or(exe_dir)
}

/// Vrai en mode portable (ou développement) : tout est dans le dossier de l'appli.
pub fn is_portable() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .and_then(|dir| find_root(&dir))
        .is_some()
}

/// Dossier des journaux.
pub fn logs_dir() -> PathBuf {
    app_root().join("logs")
}

/// Dossier des données utilisateur (configuration, bibliothèque, captures).
pub fn data_dir() -> PathBuf {
    app_root().join("donnees")
}

/// Fichier de configuration.
pub fn config_path() -> PathBuf {
    data_dir().join("config.toml")
}

/// Base de la bibliothèque.
pub fn library_path() -> PathBuf {
    data_dir().join("bibliotheque.sqlite")
}

/// Dossier des vignettes (`<id>.png`).
pub fn thumbnails_dir() -> PathBuf {
    data_dir().join("vignettes")
}

/// Dossier des enregistrements d'écran.
pub fn captures_dir() -> PathBuf {
    data_dir().join("captures")
}

/// Scènes créées dans l'onglet Créer (`.36scene`).
pub fn scenes_dir() -> PathBuf {
    data_dir().join("scenes")
}

/// Dossier des presets de l'utilisateur.
pub fn presets_dir() -> PathBuf {
    data_dir().join("presets")
}

/// Dossier des modèles de détection : celui des réglages, sinon `modeles` à côté de l'exe
/// (application installée ou portable) ou à la racine.
pub fn models_dir(chosen: Option<&Path>) -> PathBuf {
    if let Some(dir) = chosen {
        return dir.to_owned();
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("modeles")))
        .filter(|d| d.is_dir())
        .unwrap_or_else(|| app_root().join("modeles"))
}

fn find_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|dir| dir.join(ROOT_MARKER).is_file())
        .map(Path::to_path_buf)
}

/// Statistiques publiées par l'appli pour la fenêtre.
pub fn stats_path() -> PathBuf {
    data_dir().join("etat.toml")
}

/// Médias importés depuis des packs `.36wp`.
pub fn packs_dir() -> PathBuf {
    data_dir().join("packs")
}

/// Exports (vidéos MP4/WebM, packs) par défaut.
pub fn exports_dir() -> PathBuf {
    data_dir().join("exports")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_marker_in_ancestor() {
        let base = std::env::temp_dir().join(format!("36wp-paths-{}", std::process::id()));
        let deep = base.join("target").join("release");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(base.join(ROOT_MARKER), "").unwrap();
        assert_eq!(find_root(&deep), Some(base.clone()));
        std::fs::remove_dir_all(&base).unwrap();
    }
}
