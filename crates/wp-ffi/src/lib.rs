//! Frontière Win32 de 36Wallpapers.
//!
//! Tout le code `unsafe` du projet vit ici, derrière des types sûrs :
//! - [`monitors`] : énumération des écrans (coordonnées physiques) ;
//! - [`desktop`] : localisation de Progman/WorkerW et fenêtres placées derrière les icônes ;
//! - [`events`] : fenêtre cachée qui reçoit les événements système (Explorer redémarré,
//!   changement d'affichage) et pompe des messages.
//!
//! Les autres crates du workspace ont `unsafe_code = "forbid"`.

pub mod activity;
pub mod audio;
pub mod audio_out;
pub mod capture;
pub mod com;
pub mod desktop;
pub mod events;
pub mod gpu_meter;
pub mod hdr;
pub mod http;
pub mod input;
pub mod instance;
pub mod ipc;
pub mod monitors;
pub mod region;
pub mod shell;
pub mod time;
mod util;

/// Erreurs de la couche Win32.
#[derive(Debug, thiserror::Error)]
pub enum FfiError {
    #[error("appel Win32 en échec : {context} ({source})")]
    Win32 {
        context: &'static str,
        #[source]
        source: windows::core::Error,
    },
    #[error("fenêtre du bureau introuvable : {0}")]
    DesktopNotFound(&'static str),
}

/// Raccourci pour les résultats de ce crate.
pub type Result<T> = std::result::Result<T, FfiError>;

/// Active la gestion DPI « par écran v2 » pour tout le processus.
///
/// À appeler une fois, au tout début de `main`, avant toute création de fenêtre :
/// sans cela, Windows virtualise les coordonnées sur les écrans à DPI différents
/// (ultrawide à 100 % + tablette à 150 % par exemple) et le fond serait flou ou mal placé.
pub fn enable_per_monitor_dpi_awareness() {
    use windows::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    // SAFETY: fonction sans pointeur ; échoue proprement (sans effet) si déjà appelée
    // ou si le manifeste fixe déjà le mode.
    let result =
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if let Err(err) = result {
        tracing::debug!(%err, "mode DPI déjà fixé");
    }
}
