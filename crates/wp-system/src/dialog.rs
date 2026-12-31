//! Boîtes de dialogue Windows natives.

use std::path::{Path, PathBuf};

use wp_core::media;

/// Ouvre le sélecteur de fichier vidéo. `None` si l'utilisateur annule.
///
/// Bloquant (boîte modale) : à appeler depuis le thread principal. Les rendus continuent
/// pendant ce temps sur leurs propres threads, et la boîte pompe elle-même les messages.
pub fn pick_video(start_dir: Option<&Path>) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("36Wallpapers — choisir une vidéo ou une image")
        .add_filter("Vidéos, GIF, images", &media::all_extensions())
        .add_filter("Tous les fichiers", &["*"]);
    if let Some(dir) = start_dir {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_file()
}

/// Sélecteur multiple (import dans la bibliothèque). Vide si l'utilisateur annule.
pub fn pick_videos() -> Vec<PathBuf> {
    rfd::FileDialog::new()
        .set_title("36Wallpapers")
        .add_filter(
            "Vidéos, GIF, images / Videos, GIFs, images",
            &media::all_extensions(),
        )
        .add_filter("*", &["*"])
        .pick_files()
        .unwrap_or_default()
}

/// « Enregistrer sous » : `None` si l'utilisateur annule.
pub fn save_file(
    title: &str,
    start_dir: &Path,
    default_name: &str,
    filter: &str,
    extensions: &[&str],
) -> Option<PathBuf> {
    let _ = std::fs::create_dir_all(start_dir);
    rfd::FileDialog::new()
        .set_title(title)
        .set_directory(start_dir)
        .set_file_name(default_name)
        .add_filter(filter, extensions)
        .save_file()
}

/// Choix d'un fichier d'un type donné : `None` si l'utilisateur annule.
pub fn pick_file(title: &str, filter: &str, extensions: &[&str]) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter(filter, extensions)
        .pick_file()
}

/// Choix de l'image à animer (ou d'une scène à ouvrir).
pub fn pick_picture(title: &str) -> Option<PathBuf> {
    let extensions: Vec<&str> = media::IMAGE_EXTENSIONS
        .iter()
        .chain(&media::SCENE_EXTENSIONS)
        .copied()
        .collect();
    pick_file(title, "Images, scènes / Images, scenes", &extensions)
}

/// Choix d'un dossier : `None` si l'utilisateur annule.
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).pick_folder()
}
