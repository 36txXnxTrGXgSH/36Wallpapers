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
mod preview;
mod project;
mod thumbs;
mod worker;

use anyhow::Context as _;
use wp_ffi::instance::SingleInstance;

/// Titre (fixe, indépendant de la langue) qui permet de retrouver la fenêtre.
pub const WINDOW_TITLE: &str = "36Wallpapers · Studio";

/// Ouvre la fenêtre et rend la main quand elle est fermée.
///
/// Si elle est déjà ouverte, la ramène au premier plan et rend la main immédiatement.
///
/// `aside` : reste derrière les autres fenêtres, sans prendre le clavier (essais).
pub fn run(aside: bool) -> anyhow::Result<()> {
    let Some(_instance) =
        SingleInstance::acquire_named("Interface").context("verrou de l'interface")?
    else {
        tracing::info!("interface déjà ouverte : mise au premier plan");
        wp_ffi::ipc::focus_window_by_title(WINDOW_TITLE);
        return Ok(());
    };

    let (rgba, width, height) = wp_system::tray::app_icon_rgba();
    let mut viewport = eframe::egui::ViewportBuilder::default()
        .with_title(WINDOW_TITLE)
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([620.0, 420.0])
        .with_icon(eframe::egui::IconData {
            rgba,
            width,
            height,
        })
        .with_drag_and_drop(true);
    if aside {
        viewport = viewport
            .with_active(false)
            .with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        WINDOW_TITLE,
        options,
        Box::new(|cc| Ok(Box::new(app::UiApp::new(cc)?))),
    )
    .map_err(|err| anyhow::anyhow!("fenêtre egui : {err}"))
}

#[cfg(test)]
mod tests {
    use eframe::egui;

    /// Une icône absente des polices s'affiche en carré vide : tout texte écrit dans
    /// l'interface doit être dessinable (hors noms de fichiers, qui ont leurs polices).
    #[test]
    fn every_character_can_be_drawn() {
        const SOURCES: &[(&str, &str)] = &[
            ("app", include_str!("app.rs")),
            ("capture_tab", include_str!("capture_tab.rs")),
            ("create", include_str!("create.rs")),
            ("create_panels", include_str!("create_panels.rs")),
            ("create_words", include_str!("create_words.rs")),
            ("editor", include_str!("editor.rs")),
            ("home", include_str!("home.rs")),
            ("info", include_str!("info.rs")),
            ("tools", include_str!("tools.rs")),
            ("i18n", include_str!("../../wp-core/src/i18n.rs")),
            ("catalog", include_str!("../../wp-scene/src/catalog.rs")),
            ("presets", include_str!("../../wp-scene/src/presets.rs")),
        ];
        let ctx = egui::Context::default();
        crate::app::install_fallback_fonts(&ctx);
        let mut missing = Vec::new();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            for (name, source) in SOURCES {
                for (n, line) in source.lines().enumerate() {
                    if line.trim_start().starts_with("//") {
                        continue;
                    }
                    for c in line.chars().filter(|c| *c as u32 > 0x7F) {
                        if !ctx.fonts(|f| f.has_glyph(&egui::FontId::default(), c)) {
                            missing.push(format!("{name}:{} {c:?} U+{:04X}", n + 1, c as u32));
                        }
                    }
                }
            }
        });
        assert!(missing.is_empty(), "caractères sans dessin : {missing:#?}");
    }
}
