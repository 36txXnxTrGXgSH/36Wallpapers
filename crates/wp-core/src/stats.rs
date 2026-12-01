//! Statistiques publiées par l'appli pour la fenêtre (`donnees\etat.toml`).
//!
//! L'appli ne les écrit que lorsque la fenêtre est ouverte (elle l'interroge toutes les
//! 2 s) : rien n'est écrit sur le disque le reste du temps.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::performance::PauseReason;

/// État d'un écran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScreenStats {
    /// Clé de l'écran (« modèle:LxH »).
    pub key: String,
    pub name: String,
    /// Images présentées par seconde sur la dernière mesure.
    pub fps: f32,
    /// Raison de la pause en cours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<PauseReason>,
    /// Temps passé en pause depuis le démarrage (s).
    pub paused_s: u64,
    pub own: bool,
}

/// Statistiques de l'appli principale.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    /// Horodatage de l'écriture (secondes depuis 1970).
    pub updated: i64,
    /// Temps écoulé depuis le démarrage de l'appli (s).
    pub uptime_s: u64,
    /// CPU utilisé par l'appli (% du PC entier).
    pub cpu_percent: f32,
    /// Mémoire privée (Mo).
    pub memory_mb: f32,
    /// Utilisation de la carte graphique par l'appli (%, moteur le plus chargé).
    pub gpu_percent: f32,
    /// Mémoire graphique dédiée de l'appli (Mo).
    pub gpu_memory_mb: f32,
    /// Décodeurs vidéo actifs (un par fond affiché).
    pub decoders: u32,
    /// Cadence maximale effective (profil compris).
    pub fps_cap: u32,
    pub session_locked: bool,
    pub on_battery: bool,
    /// Veille profonde : tout est libéré, reprise dès qu'un écran redevient visible.
    pub deep_sleep: bool,
    pub screens: Vec<ScreenStats>,
}

impl Stats {
    /// Écrit le fichier (remplacement atomique : la fenêtre ne lit jamais un fichier à moitié écrit).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }

    /// Lit le fichier ; `None` s'il est absent ou illisible.
    pub fn load(path: &Path) -> Option<Self> {
        toml::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }

    /// Âge des données (s) à l'instant `now` (secondes depuis 1970).
    pub fn age(&self, now: i64) -> i64 {
        now - self.updated
    }
}

/// Durée lisible : « 45 s », « 12 min », « 3 h 05 ».
pub fn format_uptime(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds} s")
    } else if seconds < 3600 {
        format!("{} min", seconds / 60)
    } else {
        format!("{} h {:02}", seconds / 3600, (seconds % 3600) / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_format() {
        let dir = std::env::temp_dir().join(format!("36wp-stats-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("etat.toml");
        let stats = Stats {
            updated: 100,
            uptime_s: 3700,
            cpu_percent: 1.5,
            memory_mb: 210.0,
            decoders: 2,
            fps_cap: 60,
            screens: vec![
                ScreenStats {
                    key: "A:1x1".into(),
                    name: "A".into(),
                    fps: 59.9,
                    paused: Some(PauseReason::Fullscreen),
                    paused_s: 12,
                    own: false,
                },
                ScreenStats {
                    key: "B:2x2".into(),
                    name: "B".into(),
                    fps: 24.0,
                    paused: None,
                    paused_s: 0,
                    own: true,
                },
            ],
            ..Stats::default()
        };
        stats.save(&path).unwrap();
        assert_eq!(Stats::load(&path), Some(stats));
        assert_eq!(format_uptime(45), "45 s");
        assert_eq!(format_uptime(3700), "1 h 01");
        let _ = std::fs::remove_dir_all(dir);
    }
}
