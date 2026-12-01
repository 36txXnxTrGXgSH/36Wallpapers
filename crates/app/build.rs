//! Intègre le manifeste Windows dans l'exécutable.
//!
//! Indispensable : sans déclaration de compatibilité Windows 8+ (`supportedOS`), Windows
//! refuse les fenêtres enfants `WS_EX_LAYERED`, dont dépend l'intégration au bureau de
//! Windows 11 24H2+ (CreateWindowExW renvoie NULL sans code d'erreur). Le manifeste fixe
//! aussi le DPI « par écran v2 » dès le lancement.

use embed_manifest::manifest::DpiAwareness;
use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        // Le manifeste par défaut déclare Windows 7 → 10/11 dans supportedOS.
        let manifest = new_manifest("36Wallpapers.App").dpi_awareness(DpiAwareness::PerMonitorV2);
        if let Err(err) = embed_manifest(manifest) {
            println!("cargo::error=impossible d'intégrer le manifeste : {err}");
        }
    }
    println!("cargo::rerun-if-changed=build.rs");
}
