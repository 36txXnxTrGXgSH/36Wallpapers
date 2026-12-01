//! Notifications Windows (« toasts ») : fin d'enregistrement, clip sauvegardé, erreurs.
//!
//! Pour qu'elles s'affichent au nom de **36Wallpapers** (et non de PowerShell), l'appli
//! déclare un identifiant (AUMID) dans `HKCU\Software\Classes\AppUserModelId` avec son
//! nom et son icône : méthode documentée pour les applis de bureau non empaquetées,
//! sans droits administrateur.

use std::path::Path;

use tauri_winrt_notification::{Duration, Toast};

/// Identifiant d'application (AUMID) de 36Wallpapers.
pub const APP_ID: &str = "36Wallpapers.App";
const AUMID_KEY: &str = r"Software\Classes\AppUserModelId\36Wallpapers.App";

/// Déclare l'appli auprès de Windows (nom affiché + icône PNG écrite dans `icon_path`).
pub fn register(icon_path: &Path) {
    if let Err(err) = write_icon(icon_path) {
        tracing::warn!(%err, "icône des notifications non écrite");
    }
    let result = windows_registry::CURRENT_USER
        .create(AUMID_KEY)
        .and_then(|key| {
            key.set_string("DisplayName", "36Wallpapers")?;
            key.set_string("IconUri", icon_path.to_string_lossy().as_ref())
        });
    if let Err(err) = result {
        tracing::warn!(%err, "enregistrement des notifications impossible");
    }
}

/// Affiche une notification courte. Les échecs sont journalisés, jamais bloquants.
pub fn show(title: &str, body: &str) {
    let result = Toast::new(APP_ID)
        .title(title)
        .text1(body)
        .duration(Duration::Short)
        .show();
    match result {
        Ok(()) => tracing::info!(titre = title, "notification envoyée"),
        Err(err) => tracing::warn!(%err, "notification non affichée"),
    }
}

fn write_icon(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let (rgba, width, height) = crate::tray::app_icon_rgba();
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(std::io::Error::other)?;
    writer
        .write_image_data(&rgba)
        .map_err(std::io::Error::other)
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "affiche une vraie notification"]
    fn shows_a_toast() {
        super::show(
            "Replay désactivé",
            "Activez-le dans 36Wallpapers, onglet Capture.",
        );
        super::show("Test simple", "abc");
    }
}
