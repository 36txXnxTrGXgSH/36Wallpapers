//! Configuration persistante (`donnees\config.toml`).
//!
//! - Champs manquants → valeurs par défaut (`#[serde(default)]`) : un fichier écrit par une
//!   version plus ancienne se charge toujours.
//! - Fichier illisible → mis de côté en `config.toml.corrompu`, et l'appli repart des
//!   valeurs par défaut au lieu de refuser de démarrer.
//! - Écriture atomique (fichier temporaire puis renommage) : une coupure de courant ne
//!   laisse jamais un fichier à moitié écrit.
//! - `version` permet les migrations futures (voir `Config::migrate`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::effects::WallpaperSettings;
use crate::i18n::Language;

/// Version actuelle du format de configuration.
pub const CURRENT_VERSION: u32 = 1;

/// Erreurs de configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("lecture/écriture de {path} impossible : {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("sérialisation de la configuration impossible : {0}")]
    Serialize(#[from] toml::ser::Error),
}

/// Configuration de l'application.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Version du format (migrations).
    pub version: u32,
    /// Fond animé actif (sinon fond Windows d'origine).
    pub active: bool,
    /// Vidéo affichée ; `None` = dégradé animé de démonstration.
    pub video: Option<PathBuf>,
    /// Cadence maximale par écran (images/s).
    pub max_fps: u32,
    /// Langue de l'interface et du menu de l'icône.
    pub language: Language,
    /// Notifications Windows (fin d'enregistrement, clip sauvegardé, erreurs).
    pub notifications: bool,
    /// Écrans qui affichent le fond (clés `Monitor::key` de wp-ffi : « modèle:LxH ») ;
    /// vide = tous. Les autres gardent le fond Windows.
    pub screens: Vec<String>,
    /// Panorama : le fond commun s'étend sur l'ensemble des écrans qui l'affichent, comme
    /// une seule image, au lieu d'être répété sur chacun.
    pub span: bool,
    /// Fond commun désynchronisé : chaque écran le lit avec un décalage (ignoré en
    /// panorama).
    pub desync: bool,
    /// Réglages d'enregistrement (section `[capture]`, toujours en dernier : en TOML, les
    /// tables suivent les valeurs simples).
    pub capture: CaptureConfig,
    /// Replay buffer (section `[replay]`).
    pub replay: ReplayConfig,
    /// Raccourcis clavier globaux (section `[hotkeys]`).
    pub hotkeys: HotkeyConfig,
    /// Son du fond d'écran (section `[audio]`).
    pub audio: AudioConfig,
    /// Pause intelligente et profil (section `[performance]`).
    pub performance: crate::performance::PerformanceConfig,
    /// Réglages de l'éditeur appliqués au fond d'écran actuel (section `[wallpaper]`).
    pub wallpaper: WallpaperSettings,
    /// Onglet Créer (section `[creation]`).
    pub creation: CreationConfig,
    /// Fonds propres à certains écrans (sections `[[displays]]`) ; les autres écrans
    /// affichent le fond commun (`video` + `wallpaper`).
    pub displays: Vec<ScreenWallpaper>,
}

/// Fond propre à un écran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScreenWallpaper {
    /// Clé de l'écran (« modèle:LxH », voir `Monitor::key` dans wp-ffi).
    pub screen: String,
    pub video: PathBuf,
    #[serde(default)]
    pub settings: WallpaperSettings,
}

impl Config {
    /// Fond affiché sur l'écran `screen` : le sien s'il en a un, sinon le fond commun.
    /// Le booléen indique un fond propre à l'écran.
    pub fn wallpaper_for(&self, screen: &str) -> (Option<&Path>, &WallpaperSettings, bool) {
        match self.displays.iter().find(|d| d.screen == screen) {
            Some(d) => (Some(d.video.as_path()), &d.settings, true),
            None => (self.video.as_deref(), &self.wallpaper, false),
        }
    }

    /// Donne à l'écran `screen` son propre fond (et l'affiche s'il était masqué).
    pub fn set_screen_wallpaper(
        &mut self,
        screen: &str,
        video: PathBuf,
        settings: WallpaperSettings,
    ) {
        self.displays.retain(|d| d.screen != screen);
        self.displays.push(ScreenWallpaper {
            screen: screen.to_owned(),
            video,
            settings,
        });
        if !self.screens.is_empty() && !self.screens.iter().any(|s| s == screen) {
            self.screens.push(screen.to_owned());
        }
    }

    /// L'écran `screen` revient au fond commun.
    pub fn clear_screen_wallpaper(&mut self, screen: &str) {
        self.displays.retain(|d| d.screen != screen);
    }

    /// Le fond commun devient `video` sur tous les écrans (les fonds propres sont retirés).
    pub fn set_common_wallpaper(&mut self, video: PathBuf, settings: WallpaperSettings) {
        self.video = Some(video);
        self.wallpaper = settings;
        self.displays.clear();
    }

    /// Reporte les réglages de l'éditeur partout où `video` est affichée.
    pub fn update_settings_of(&mut self, video: &Path, settings: &WallpaperSettings) {
        if self.video.as_deref() == Some(video) {
            self.wallpaper = settings.clone();
        }
        for d in self.displays.iter_mut().filter(|d| d.video == video) {
            d.settings = settings.clone();
        }
    }

    /// Vrai si `video` est affichée quelque part (fond commun ou fond d'un écran).
    pub fn shows(&self, video: &Path) -> bool {
        self.video.as_deref() == Some(video) || self.displays.iter().any(|d| d.video == video)
    }

    /// Ce qui oblige à reconstruire la session (et non à changer des réglages en direct).
    pub fn layout_signature(&self) -> Vec<(String, PathBuf)> {
        let mut sig: Vec<_> = self
            .displays
            .iter()
            .map(|d| (d.screen.clone(), d.video.clone()))
            .collect();
        sig.sort();
        sig
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            active: true,
            video: None,
            max_fps: 60,
            language: Language::default(),
            notifications: true,
            screens: Vec::new(),
            span: false,
            desync: false,
            capture: CaptureConfig::default(),
            replay: ReplayConfig::default(),
            hotkeys: HotkeyConfig::default(),
            audio: AudioConfig::default(),
            performance: crate::performance::PerformanceConfig::default(),
            wallpaper: WallpaperSettings::default(),
            creation: CreationConfig::default(),
            displays: Vec::new(),
        }
    }
}

/// Création de fonds animés.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CreationConfig {
    /// Chercher tout seul le ciel, l'eau, les personnages… dans une image ouverte.
    pub auto_detect: bool,
    /// Dossier des modèles de détection ; absent = `modeles` à côté de l'application.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub models_dir: Option<PathBuf>,
    /// Recherche d'images libres sur internet. **Coupée d'origine** : tant qu'elle l'est,
    /// l'application n'ouvre aucune connexion.
    pub image_search: bool,
    /// Adresse d'un assistant local (Ollama ou LM Studio), sur ce PC.
    pub assistant_url: String,
    /// Modèle choisi dans cet assistant ; vide = le premier disponible.
    pub assistant_model: String,
}

impl Default for CreationConfig {
    fn default() -> Self {
        Self {
            auto_detect: true,
            models_dir: None,
            image_search: false,
            assistant_url: "http://127.0.0.1:11434".to_owned(),
            assistant_model: String::new(),
        }
    }
}

/// Codec vidéo d'enregistrement (encodage matériel NVENC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoCodec {
    /// Lisible partout (téléphones, navigateurs, montage).
    #[default]
    H264,
    /// ~40 % plus compact à qualité égale, nécessaire au-delà de 4096 px de large.
    Hevc,
}

/// Source d'enregistrement.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum CaptureSource {
    /// Écran principal.
    #[default]
    Primary,
    /// Écran désigné par son nom système (`\\.\DISPLAY24`).
    Monitor { device: String },
    /// Fenêtre (handle valable jusqu'à sa fermeture ; le titre sert à l'affichage).
    Window { handle: i64, title: String },
    /// Zone rectangulaire de l'écran, en pixels physiques du bureau virtuel.
    Region {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
}

/// Réglages d'enregistrement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureConfig {
    pub source: CaptureSource,
    /// Cadence d'enregistrement maximale (images/s).
    pub fps: u32,
    /// Débit vidéo cible (Mb/s).
    pub bitrate_mbps: u32,
    pub codec: VideoCodec,
    /// Enregistrer le son système (ce qui sort des haut-parleurs).
    pub system_audio: bool,
    /// Sortie dont on enregistre le son (identifiant Windows) ; `None` = par défaut.
    pub system_device: Option<String>,
    /// Enregistrer aussi le micro (mélangé au son système).
    pub microphone: bool,
    /// Micro choisi (identifiant Windows) ; `None` = par défaut.
    pub microphone_device: Option<String>,
    /// Volume du micro dans le mélange (%, 0 à 200).
    pub microphone_volume: u32,
    /// Enregistrer en HDR10 (HEVC Main10) quand la source est sur un écran en mode HDR.
    pub hdr: bool,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            source: CaptureSource::Primary,
            fps: 60,
            bitrate_mbps: 40,
            codec: VideoCodec::H264,
            system_audio: true,
            system_device: None,
            microphone: false,
            microphone_device: None,
            microphone_volume: 100,
            hdr: true,
        }
    }
}

/// Replay buffer : les dernières secondes gardées en mémoire, sauvegardées sur demande.
///
/// Il utilise la source et les réglages de `[capture]`. Mémoire ≈ débit × durée
/// (40 Mb/s × 60 s ≈ 300 Mo).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplayConfig {
    /// Désactivé par défaut : il occupe NVENC et de la mémoire en permanence.
    pub enabled: bool,
    /// Durée gardée (s).
    pub seconds: u32,
}

impl Default for ReplayConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            seconds: 60,
        }
    }
}

impl ReplayConfig {
    /// Mémoire estimée (octets) pour un débit vidéo donné (Mb/s), son AAC compris.
    pub fn estimated_bytes(&self, bitrate_mbps: u32) -> u64 {
        // Débit vidéo + 192 kb/s de son, plus une image clé de marge (2 s).
        let bits_per_second = u64::from(bitrate_mbps) * 1_000_000 + 192_000;
        bits_per_second * (u64::from(self.seconds) + 2) / 8
    }
}

/// Raccourcis clavier globaux, au format « Ctrl+Alt+R », « F9 », « Shift+F10 ».
/// Une chaîne vide désactive le raccourci.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    /// Sauvegarder le replay (« clip instantané »).
    pub save_replay: String,
    /// Démarrer / arrêter l'enregistrement.
    pub toggle_recording: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            save_replay: "F9".to_owned(),
            toggle_recording: "Ctrl+Alt+R".to_owned(),
        }
    }
}

/// Son du fond d'écran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    /// Jouer le son des vidéos (désactivé par défaut : un fond qui se met à parler au
    /// démarrage de Windows surprend).
    pub enabled: bool,
    /// Volume général (0..1).
    pub volume: f32,
    /// Baisser le fond quand une autre application joue du son.
    pub ducking: bool,
    /// Volume relatif pendant le ducking (0 = silence, 1 = aucune baisse).
    pub duck_level: f32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            volume: 0.5,
            ducking: true,
            duck_level: 0.15,
        }
    }
}

impl Config {
    /// Charge la configuration ; ne échoue jamais sur un contenu invalide (voir doc du module).
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                tracing::info!(chemin = %path.display(), "pas de configuration, valeurs par défaut");
                return Ok(Self::default());
            }
            Err(source) => {
                return Err(ConfigError::Io {
                    path: path.to_path_buf(),
                    source,
                });
            }
        };
        match toml::from_str::<Self>(&text) {
            Ok(mut config) => {
                config.migrate();
                config.sanitize();
                Ok(config)
            }
            Err(err) => {
                let backup = path.with_extension("toml.corrompu");
                tracing::warn!(%err, sauvegarde = %backup.display(), "configuration illisible, valeurs par défaut");
                std::fs::rename(path, &backup).map_err(|source| ConfigError::Io {
                    path: backup,
                    source,
                })?;
                Ok(Self::default())
            }
        }
    }

    /// Enregistre la configuration (écriture atomique).
    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let io = |source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let text = format!(
            "# Configuration de 36Wallpapers (modifiable à la main, appli fermée).\n{}",
            toml::to_string_pretty(self)?
        );
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).map_err(io)?;
        std::fs::rename(&tmp, path).map_err(io)
    }

    /// Met à niveau une configuration écrite par une version antérieure.
    fn migrate(&mut self) {
        if self.version > CURRENT_VERSION {
            tracing::warn!(
                version = self.version,
                "configuration plus récente que l'appli"
            );
        }
        // Version 0 = fichier sans champ `version` (aucune différence de format avec la v1).
        self.version = self.version.max(CURRENT_VERSION);
    }

    /// Ramène les valeurs hors bornes dans un intervalle sûr.
    fn sanitize(&mut self) {
        self.max_fps = self.max_fps.clamp(1, 240);
        self.capture.fps = self.capture.fps.clamp(10, 240);
        self.capture.bitrate_mbps = self.capture.bitrate_mbps.clamp(2, 400);
        self.capture.microphone_volume = self.capture.microphone_volume.min(200);
        self.replay.seconds = self.replay.seconds.clamp(10, 600);
        self.wallpaper = std::mem::take(&mut self.wallpaper).sanitized();
        for d in &mut self.displays {
            d.settings = std::mem::take(&mut d.settings).sanitized();
        }
        // Un seul fond propre par écran (le dernier l'emporte).
        let mut seen = std::collections::HashSet::new();
        self.displays.reverse();
        self.displays.retain(|d| seen.insert(d.screen.clone()));
        self.displays.reverse();
        let unit = |v: f32, default: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                default
            }
        };
        self.audio.volume = unit(self.audio.volume, 0.5);
        self.audio.duck_level = unit(self.audio.duck_level, 0.15);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("36wp-config-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn roundtrip() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("config.toml");
        let config = Config {
            active: false,
            video: Some(PathBuf::from(r"D:\Vidéos\océan 4K.mp4")),
            max_fps: 30,
            ..Config::default()
        };
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn capture_section_roundtrip() {
        let dir = temp_dir("capture");
        let path = dir.join("config.toml");
        let mut config = Config::default();
        config.capture.source = CaptureSource::Window {
            handle: 0x1234,
            title: "Jeu « test »".into(),
        };
        config.capture.codec = VideoCodec::Hevc;
        config.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("[capture]"), "{text}");
        assert_eq!(Config::load(&path).unwrap(), config);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn replay_hotkeys_and_region_roundtrip() {
        let dir = temp_dir("replay");
        let path = dir.join("config.toml");
        let mut config = Config::default();
        config.capture.source = CaptureSource::Region {
            x: -1920,
            y: 0,
            width: 800,
            height: 600,
        };
        config.replay = ReplayConfig {
            enabled: true,
            seconds: 120,
        };
        config.hotkeys.save_replay = "Shift+F10".to_owned();
        config.notifications = false;
        config.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), config);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn replay_memory_estimate() {
        let replay = ReplayConfig {
            enabled: true,
            seconds: 60,
        };
        // 40 Mb/s × 62 s ≈ 311 Mo.
        let mb = replay.estimated_bytes(40) / 1_000_000;
        assert!((300..320).contains(&mb), "{mb} Mo");
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = temp_dir("missing");
        assert_eq!(
            Config::load(&dir.join("absent.toml")).unwrap(),
            Config::default()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_fields_and_old_version_are_filled() {
        let dir = temp_dir("partial");
        let path = dir.join("config.toml");
        std::fs::write(&path, "active = false\n").unwrap();
        let config = Config::load(&path).unwrap();
        assert!(!config.active);
        assert_eq!(config.version, CURRENT_VERSION);
        assert_eq!(config.max_fps, 60);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn corrupt_file_is_set_aside() {
        let dir = temp_dir("corrupt");
        let path = dir.join("config.toml");
        std::fs::write(&path, "ceci n'est pas = = du toml").unwrap();
        assert_eq!(Config::load(&path).unwrap(), Config::default());
        assert!(!path.exists());
        assert!(dir.join("config.toml.corrompu").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn out_of_range_fps_is_clamped() {
        let dir = temp_dir("clamp");
        let path = dir.join("config.toml");
        std::fs::write(&path, "max_fps = 0\n").unwrap();
        assert_eq!(Config::load(&path).unwrap().max_fps, 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn per_screen_wallpapers_roundtrip_and_resolve() {
        let dir = temp_dir("ecrans");
        let path = dir.join("config.toml");
        let mut config = Config {
            video: Some(PathBuf::from("C:/v/commun.mp4")),
            screens: vec!["A:1x1".into()],
            span: true,
            ..Config::default()
        };
        let own = WallpaperSettings {
            speed: 2.0,
            ..WallpaperSettings::default()
        };
        config.set_screen_wallpaper("B:2x2", PathBuf::from("C:/v/b.gif"), own);
        // L'écran choisi est ajouté aux écrans affichés.
        assert_eq!(config.screens, vec!["A:1x1", "B:2x2"]);
        config.save(&path).unwrap();
        let loaded = Config::load(&path).unwrap();
        assert_eq!(loaded, config);
        let (video, settings, mine) = loaded.wallpaper_for("B:2x2");
        assert_eq!(video, Some(Path::new("C:/v/b.gif")));
        assert!(mine && (settings.speed - 2.0).abs() < f32::EPSILON);
        let (video, _, mine) = loaded.wallpaper_for("A:1x1");
        assert_eq!(video, Some(Path::new("C:/v/commun.mp4")));
        assert!(!mine);

        // Les réglages de l'éditeur suivent la vidéo partout où elle est affichée.
        let mut c = loaded;
        let edited = WallpaperSettings {
            contrast: 1.5,
            ..WallpaperSettings::default()
        };
        c.update_settings_of(Path::new("C:/v/b.gif"), &edited);
        assert!((c.displays[0].settings.contrast - 1.5).abs() < f32::EPSILON);
        assert!((c.wallpaper.contrast - 1.0).abs() < f32::EPSILON);
        c.set_common_wallpaper(PathBuf::from("C:/v/x.mp4"), WallpaperSettings::default());
        assert!(c.displays.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
