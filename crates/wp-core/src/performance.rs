//! Pause intelligente et profils de performance.
//!
//! Le fond ne sert à rien quand personne ne le voit : jeu ou vidéo en plein écran,
//! fenêtre agrandie, session verrouillée. Il se met alors en pause (plus de décodage ni
//! de rendu), écran par écran quand c'est possible, et repart là où il en était.

use serde::{Deserialize, Serialize};

/// Profil de performance : un jeu de règles prêt à l'emploi.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    /// Le fond reste visible le plus possible : pause seulement en plein écran.
    Quality,
    /// Pause dès que le fond est caché (plein écran, fenêtre agrandie, verrouillage,
    /// batterie).
    #[default]
    Balanced,
    /// Comme Équilibré, cadence limitée à 30 i/s, et un plein écran met en pause tous
    /// les écrans (jeu : toute la carte graphique pour lui).
    Saver,
    /// Règles choisies une à une.
    Custom,
}

impl Profile {
    pub const ALL: [Self; 4] = [Self::Quality, Self::Balanced, Self::Saver, Self::Custom];
}

/// Pourquoi un écran est en pause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseReason {
    /// Jeu ou vidéo en plein écran sur cet écran.
    Fullscreen,
    /// Plein écran sur un autre écran (profil Économie).
    FullscreenElsewhere,
    /// Fenêtre agrandie sur cet écran.
    Maximized,
    /// Plusieurs fenêtres (ou une grande) cachent tout le fond de cet écran.
    Hidden,
    /// Session verrouillée.
    Locked,
    /// PC sur batterie.
    Battery,
    /// Pause demandée depuis l'icône.
    Manual,
}

impl PauseReason {
    /// Le fond est caché par de simples fenêtres : il peut réapparaître à tout instant
    /// (déplacement, réduction, fermeture), la reprise doit donc être immédiate.
    pub fn is_window_cover(self) -> bool {
        matches!(self, Self::Maximized | Self::Hidden)
    }
}

/// Peut-on libérer les décodeurs et leur mémoire graphique ? `reasons` : l'état de chaque
/// écran. Oui si tous sont en pause et que l'un l'est pour une raison durable (jeu,
/// verrouillage, batterie, pause manuelle). Jamais si seules des fenêtres cachent le fond :
/// tout reste alors prêt. La dernière image reste affichée dans tous les cas.
pub fn can_release(reasons: impl IntoIterator<Item = Option<PauseReason>>) -> bool {
    let mut lasting = false;
    for reason in reasons {
        match reason {
            None => return false,
            Some(r) => lasting |= !r.is_window_cover(),
        }
    }
    lasting
}

/// Ce qui recouvre un écran (miroir de `wp_ffi::activity::Cover`, sans dépendance Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Covered {
    /// Fenêtres ordinaires qui, ensemble, cachent tout le fond.
    Hidden,
    Maximized,
    Fullscreen,
}

/// Réglages de performance (section `[performance]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceConfig {
    pub profile: Profile,
    /// Pause d'un écran quand une appli y est en plein écran.
    pub pause_fullscreen: bool,
    /// … et dans ce cas, pause de **tous** les écrans.
    pub fullscreen_pauses_all: bool,
    /// Pause d'un écran quand une fenêtre agrandie, ou plusieurs fenêtres, en cachent le
    /// fond.
    pub pause_maximized: bool,
    /// Pause quand la session est verrouillée.
    pub pause_locked: bool,
    /// Pause sur batterie.
    pub pause_battery: bool,
    /// Plafond de cadence (i/s) ; 0 = celui des Paramètres seulement.
    pub fps_cap: u32,
    /// Veille profonde : après ce délai (s) avec **tous** les écrans en pause, dont un au
    /// moins pour une raison durable ([`can_release`]), les décodeurs et leur mémoire
    /// graphique sont libérés. La dernière image reste affichée. 0 = jamais.
    pub deep_sleep_s: u32,
}

impl Default for PerformanceConfig {
    fn default() -> Self {
        Self::for_profile(Profile::Balanced)
    }
}

impl PerformanceConfig {
    /// Règles d'un profil (`Custom` part des règles Équilibré).
    pub fn for_profile(profile: Profile) -> Self {
        let base = Self {
            profile,
            pause_fullscreen: true,
            fullscreen_pauses_all: false,
            pause_maximized: true,
            pause_locked: true,
            pause_battery: true,
            fps_cap: 0,
            deep_sleep_s: 30,
        };
        match profile {
            Profile::Quality => Self {
                pause_maximized: false,
                pause_battery: false,
                deep_sleep_s: 300,
                ..base
            },
            Profile::Balanced | Profile::Custom => base,
            Profile::Saver => Self {
                fullscreen_pauses_all: true,
                fps_cap: 30,
                deep_sleep_s: 10,
                ..base
            },
        }
    }

    /// Profil correspondant exactement aux règles, sinon `Custom`.
    pub fn detect_profile(&self) -> Profile {
        [Profile::Quality, Profile::Balanced, Profile::Saver]
            .into_iter()
            .find(|p| {
                let preset = Self::for_profile(*p);
                Self {
                    profile: *p,
                    ..self.clone()
                } == preset
            })
            .unwrap_or(Profile::Custom)
    }

    /// Cadence effective : la plus basse du réglage général et du plafond du profil.
    pub fn effective_fps(&self, max_fps: u32) -> u32 {
        if self.fps_cap > 0 {
            max_fps.min(self.fps_cap)
        } else {
            max_fps
        }
    }

    /// Faut-il mettre en pause un écran ? `cover` : ce qui le recouvre ; `any_fullscreen` :
    /// un plein écran existe quelque part.
    pub fn decide(
        &self,
        cover: Option<Covered>,
        any_fullscreen: bool,
        locked: bool,
        on_battery: bool,
    ) -> Option<PauseReason> {
        if self.pause_locked && locked {
            Some(PauseReason::Locked)
        } else if self.pause_battery && on_battery {
            Some(PauseReason::Battery)
        } else if self.pause_fullscreen && cover == Some(Covered::Fullscreen) {
            Some(PauseReason::Fullscreen)
        } else if self.pause_fullscreen && self.fullscreen_pauses_all && any_fullscreen {
            Some(PauseReason::FullscreenElsewhere)
        } else if self.pause_maximized && cover == Some(Covered::Maximized) {
            Some(PauseReason::Maximized)
        } else if self.pause_maximized && cover == Some(Covered::Hidden) {
            Some(PauseReason::Hidden)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_and_detection() {
        for p in [Profile::Quality, Profile::Balanced, Profile::Saver] {
            assert_eq!(PerformanceConfig::for_profile(p).detect_profile(), p);
        }
        let custom = PerformanceConfig {
            pause_locked: false,
            ..PerformanceConfig::default()
        };
        assert_eq!(custom.detect_profile(), Profile::Custom);
        let saver = PerformanceConfig::for_profile(Profile::Saver);
        assert_eq!(saver.effective_fps(144), 30);
        assert_eq!(PerformanceConfig::default().effective_fps(144), 144);
    }

    #[test]
    fn windows_never_release_the_decoders() {
        use PauseReason::{Fullscreen, Hidden, Locked, Maximized};
        // Fenêtres seulement : tout reste prêt pour une reprise immédiate.
        assert!(!can_release([Some(Maximized)]));
        assert!(!can_release([Some(Hidden), Some(Maximized)]));
        // Jeu sur un écran, navigateur agrandi sur l'autre : la mémoire va au jeu.
        assert!(can_release([Some(Fullscreen), Some(Maximized)]));
        assert!(can_release([Some(Locked), Some(Locked)]));
        // Un écran encore visible, ou aucun écran : rien à libérer.
        assert!(!can_release([Some(Fullscreen), None]));
        assert!(!can_release([]));
    }

    #[test]
    fn pause_rules() {
        let balanced = PerformanceConfig::default();
        let quality = PerformanceConfig::for_profile(Profile::Quality);
        let saver = PerformanceConfig::for_profile(Profile::Saver);
        // Jeu plein écran sur cet écran : pause partout.
        for c in [&balanced, &quality, &saver] {
            assert_eq!(
                c.decide(Some(Covered::Fullscreen), true, false, false),
                Some(PauseReason::Fullscreen)
            );
        }
        // Plein écran sur un autre écran : seule l'Économie met celui-ci en pause.
        assert_eq!(balanced.decide(None, true, false, false), None);
        assert_eq!(
            saver.decide(None, true, false, false),
            Some(PauseReason::FullscreenElsewhere)
        );
        // Fenêtre agrandie : pas en Qualité.
        assert_eq!(
            balanced.decide(Some(Covered::Maximized), false, false, false),
            Some(PauseReason::Maximized)
        );
        assert_eq!(
            quality.decide(Some(Covered::Maximized), false, false, false),
            None
        );
        // Fenêtres côte à côte : même règle que la fenêtre agrandie.
        assert_eq!(
            balanced.decide(Some(Covered::Hidden), false, false, false),
            Some(PauseReason::Hidden)
        );
        assert_eq!(
            quality.decide(Some(Covered::Hidden), false, false, false),
            None
        );
        // Verrouillage prime sur tout.
        assert_eq!(
            quality.decide(Some(Covered::Maximized), true, true, true),
            Some(PauseReason::Locked)
        );
        assert_eq!(
            balanced.decide(None, false, false, true),
            Some(PauseReason::Battery)
        );
        assert_eq!(quality.decide(None, false, false, true), None);
    }
}
