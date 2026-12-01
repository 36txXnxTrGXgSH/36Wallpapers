//! Fenêtre de 36Wallpapers : bibliothèque de vidéos et paramètres (egui).
//!
//! Elle tourne dans **son propre processus** (`36Wallpapers.exe --ui`), lancé depuis
//! l'icône de notification :
//! - fermer la fenêtre rend toute sa mémoire (aucun coût permanent pour le fond d'écran) ;
//! - un plantage de l'interface n'interrompt jamais le fond d'écran.
//!
//! Elle partage avec l'appli principale `config.toml` (qu'elle modifie avant de la
//! prévenir par [`wp_ffi::ipc::notify_config_changed`]) et la bibliothèque SQLite, dont
//! elle est la seule utilisatrice.

mod app;
mod jobs;
mod thumbs;
mod worker;

use anyhow::Context as _;
use wp_ffi::instance::SingleInstance;

/// Titre (fixe, indépendant de la langue) qui permet de retrouver la fenêtre.
pub const WINDOW_TITLE: &str = "36Wallpapers · Studio";

/// Ouvre la fenêtre et rend la main quand elle est fermée.
///
/// Si elle est déjà ouverte, la ramène au premier plan et rend la main immédiatement.
pub fn run() -> anyhow::Result<()> {
    let Some(_instance) =
        SingleInstance::acquire_named("Interface").context("verrou de l'interface")?
    else {
        tracing::info!("interface déjà ouverte : mise au premier plan");
        wp_ffi::ipc::focus_window_by_title(WINDOW_TITLE);
        return Ok(());
    };

    let (rgba, width, height) = wp_system::tray::app_icon_rgba();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([620.0, 420.0])
            .with_icon(eframe::egui::IconData {
                rgba,
                width,
                height,
            })
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(|cc| Ok(Box::new(app::UiApp::new(cc)?))),
    )
    .map_err(|err| anyhow::anyhow!("fenêtre egui : {err}"))
}
