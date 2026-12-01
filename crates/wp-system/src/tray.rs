//! Icône de la zone de notification (à côté de l'horloge).
//!
//! - **Clic gauche** : bascule entre le fond animé et le fond Windows d'origine.
//! - **Clic droit** : menu (ouvrir la fenêtre, fond animé, vidéo, démarrage avec
//!   Windows, quitter), en français ou en anglais.
//!
//! L'icône doit être créée sur le thread qui pompe les messages Win32 (le thread
//! principal) ; ses événements sont lus avec [`Tray::poll`] après chaque pompage.

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use wp_core::i18n::{Language, Texts};

/// Taille de l'icône générée (Windows la redimensionne selon le DPI).
const ICON_SIZE: u32 = 32;
/// Taille de l'icône de la fenêtre (barre des tâches, Alt+Tab).
const APP_ICON_SIZE: u32 = 64;

/// Erreurs de la zone de notification.
#[derive(Debug, thiserror::Error)]
pub enum TrayError {
    #[error("création de l'icône impossible : {0}")]
    Icon(#[from] tray_icon::BadIcon),
    #[error("création de l'icône de notification impossible : {0}")]
    Tray(#[from] tray_icon::Error),
    #[error("création du menu impossible : {0}")]
    Menu(#[from] tray_icon::menu::Error),
}

/// Action demandée par l'utilisateur via l'icône.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    /// Ouvrir la fenêtre (bibliothèque, paramètres).
    OpenWindow,
    /// Ouvrir la fenêtre sur un onglet (« bibliotheque », « parametres »).
    OpenTab(&'static str),
    /// Figer (`true`) ou relancer le fond (pause manuelle).
    SetPaused(bool),
    /// Activer (`true`) ou désactiver (`false`) le fond animé.
    SetActive(bool),
    /// Ouvrir le sélecteur de vidéo.
    ChooseVideo,
    /// Retirer la vidéo (retour au dégradé animé).
    ClearVideo,
    /// Activer (`true`) ou couper (`false`) le son du fond.
    SetSound(bool),
    /// Activer ou désactiver le replay buffer.
    SetReplay(bool),
    /// Lancer (`true`) ou non 36Wallpapers à l'ouverture de session.
    SetAutostart(bool),
    /// Démarrer ou arrêter l'enregistrement de l'écran.
    ToggleRecording,
    /// Sauvegarder le replay buffer (clip instantané).
    SaveReplay,
    /// Quitter l'application.
    Quit,
}

/// État affiché par l'icône et son menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayState {
    pub active: bool,
    pub has_video: bool,
    /// Pause manuelle en cours.
    pub paused: bool,
    /// Son du fond activé.
    pub sound: bool,
    pub autostart: bool,
    pub recording: bool,
    /// Replay buffer actif (l'entrée « Sauvegarder le replay » est alors cliquable).
    pub replay: bool,
    /// Replay activé dans la configuration (il peut ne pas tourner : écran absent…).
    pub replay_enabled: bool,
    pub language: Language,
}

/// Icône de notification et son menu.
pub struct Tray {
    icon: TrayIcon,
    open: MenuItem,
    library: MenuItem,
    settings: MenuItem,
    pause: CheckMenuItem,
    toggle: CheckMenuItem,
    choose_video: MenuItem,
    clear_video: MenuItem,
    sound: CheckMenuItem,
    record: MenuItem,
    save_replay: MenuItem,
    replay_toggle: CheckMenuItem,
    autostart: CheckMenuItem,
    quit: MenuItem,
    state: TrayState,
    icon_active: Icon,
    icon_inactive: Icon,
    icon_recording: Icon,
}

impl std::fmt::Debug for Tray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tray")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl Tray {
    /// Crée l'icône dans l'état donné.
    pub fn new(state: TrayState) -> Result<Self, TrayError> {
        let t = state.language.texts();
        let open = MenuItem::new(t.tray_open, true, None);
        let library = MenuItem::new(t.tray_library, true, None);
        let settings = MenuItem::new(t.tray_settings, true, None);
        let pause = CheckMenuItem::new(t.tray_pause, true, state.paused, None);
        let toggle = CheckMenuItem::new(t.tray_animated, true, state.active, None);
        let choose_video = MenuItem::new(t.tray_choose_video, true, None);
        let clear_video = MenuItem::new(t.tray_clear_video, state.has_video, None);
        let sound = CheckMenuItem::new(t.settings_sound, true, state.sound, None);
        let record = MenuItem::new(record_label(t, state.recording), true, None);
        let save_replay = MenuItem::new(t.tray_save_replay, state.replay, None);
        let replay_toggle = CheckMenuItem::new(t.tray_replay, true, state.replay_enabled, None);
        let autostart = CheckMenuItem::new(t.tray_autostart, true, state.autostart, None);
        let quit = MenuItem::new(t.tray_quit, true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &open,
            &library,
            &settings,
            &PredefinedMenuItem::separator(),
            &pause,
            &toggle,
            &choose_video,
            &clear_video,
            &sound,
            &PredefinedMenuItem::separator(),
            &record,
            &replay_toggle,
            &save_replay,
            &PredefinedMenuItem::separator(),
            &autostart,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;

        let icon_active = make_icon(IconStyle::Active)?;
        let icon_inactive = make_icon(IconStyle::Inactive)?;
        let icon_recording = make_icon(IconStyle::Recording)?;
        let mut tray = Self {
            icon: TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_menu_on_left_click(false)
                .with_icon(icon_inactive.clone())
                .build()?,
            open,
            library,
            settings,
            pause,
            toggle,
            choose_video,
            clear_video,
            sound,
            record,
            save_replay,
            replay_toggle,
            autostart,
            quit,
            state,
            icon_active,
            icon_inactive,
            icon_recording,
        };
        tray.refresh_icon();
        Ok(tray)
    }

    /// Icône et info-bulle selon l'état (l'enregistrement prime : point rouge).
    fn refresh_icon(&mut self) {
        let t = self.state.language.texts();
        let (icon, text) = if self.state.recording {
            (&self.icon_recording, t.tray_tooltip_recording)
        } else if self.state.active {
            (&self.icon_active, t.tray_tooltip_active)
        } else {
            (&self.icon_inactive, t.tray_tooltip_inactive)
        };
        if let Err(err) = self.icon.set_icon(Some(icon.clone())) {
            tracing::warn!(%err, "mise à jour de l'icône impossible");
        }
        if let Err(err) = self.icon.set_tooltip(Some(text)) {
            tracing::warn!(%err, "mise à jour de l'info-bulle impossible");
        }
    }

    /// Lit les clics et choix de menu survenus depuis le dernier appel.
    pub fn poll(&mut self) -> Vec<TrayCommand> {
        let mut commands = Vec::new();
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                commands.push(TrayCommand::SetActive(!self.state.active));
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            // Les cases sont déjà cochées/décochées par Windows au moment du clic.
            if event.id == *self.open.id() {
                commands.push(TrayCommand::OpenWindow);
            } else if event.id == *self.library.id() {
                commands.push(TrayCommand::OpenTab("bibliotheque"));
            } else if event.id == *self.settings.id() {
                commands.push(TrayCommand::OpenTab("parametres"));
            } else if event.id == *self.pause.id() {
                commands.push(TrayCommand::SetPaused(self.pause.is_checked()));
            } else if event.id == *self.toggle.id() {
                commands.push(TrayCommand::SetActive(self.toggle.is_checked()));
            } else if event.id == *self.choose_video.id() {
                commands.push(TrayCommand::ChooseVideo);
            } else if event.id == *self.clear_video.id() {
                commands.push(TrayCommand::ClearVideo);
            } else if event.id == *self.sound.id() {
                commands.push(TrayCommand::SetSound(self.sound.is_checked()));
            } else if event.id == *self.record.id() {
                commands.push(TrayCommand::ToggleRecording);
            } else if event.id == *self.replay_toggle.id() {
                commands.push(TrayCommand::SetReplay(self.replay_toggle.is_checked()));
            } else if event.id == *self.save_replay.id() {
                commands.push(TrayCommand::SaveReplay);
            } else if event.id == *self.autostart.id() {
                commands.push(TrayCommand::SetAutostart(self.autostart.is_checked()));
            } else if event.id == *self.quit.id() {
                commands.push(TrayCommand::Quit);
            }
        }
        commands
    }

    /// Reflète l'état réel (après succès ou échec des actions, ou changement de langue).
    pub fn set_state(&mut self, state: TrayState) {
        if state.language != self.state.language {
            let t = state.language.texts();
            self.open.set_text(t.tray_open);
            self.library.set_text(t.tray_library);
            self.settings.set_text(t.tray_settings);
            self.pause.set_text(t.tray_pause);
            self.toggle.set_text(t.tray_animated);
            self.choose_video.set_text(t.tray_choose_video);
            self.clear_video.set_text(t.tray_clear_video);
            self.sound.set_text(t.settings_sound);
            self.autostart.set_text(t.tray_autostart);
            self.quit.set_text(t.tray_quit);
            self.save_replay.set_text(t.tray_save_replay);
            self.replay_toggle.set_text(t.tray_replay);
        }
        if state.language != self.state.language || state.recording != self.state.recording {
            self.record
                .set_text(record_label(state.language.texts(), state.recording));
        }
        if state == self.state {
            return;
        }
        self.state = state;
        self.toggle.set_checked(state.active);
        self.pause.set_checked(state.paused);
        self.clear_video.set_enabled(state.has_video);
        self.sound.set_checked(state.sound);
        self.save_replay.set_enabled(state.replay);
        self.replay_toggle.set_checked(state.replay_enabled);
        self.autostart.set_checked(state.autostart);
        self.refresh_icon();
    }
}

fn record_label(t: &Texts, recording: bool) -> &'static str {
    if recording {
        t.tray_record_stop
    } else {
        t.tray_record_start
    }
}

/// Apparence de l'icône.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IconStyle {
    Active,
    Inactive,
    Recording,
}

/// Dessine l'icône : disque en dégradé (actif), gris (inactif) ou rouge (enregistrement).
fn make_icon(style: IconStyle) -> Result<Icon, TrayError> {
    let mut pixels = icon_pixels(style != IconStyle::Inactive, ICON_SIZE);
    if style == IconStyle::Recording {
        // Teinte rouge vif, alpha conservé.
        for px in pixels.as_chunks_mut::<4>().0 {
            let luma = (u16::from(px[0]) + u16::from(px[1]) + u16::from(px[2])) / 3;
            *px = [
                230,
                u8::try_from(luma / 5).unwrap_or(0),
                u8::try_from(luma / 5).unwrap_or(0),
                px[3],
            ];
        }
    }
    Ok(Icon::from_rgba(pixels, ICON_SIZE, ICON_SIZE)?)
}

/// Icône de l'application (fenêtre, barre des tâches) : pixels RGBA, largeur, hauteur.
pub fn app_icon_rgba() -> (Vec<u8>, u32, u32) {
    (
        icon_pixels(true, APP_ICON_SIZE),
        APP_ICON_SIZE,
        APP_ICON_SIZE,
    )
}

/// Pixels RGBA de l'icône, anticrénelés sur le bord du disque.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn icon_pixels(active: bool, size_px: u32) -> Vec<u8> {
    let size = size_px as f32;
    let center = size / 2.0;
    let radius = size / 2.0 - 1.0;
    let mut rgba = Vec::with_capacity((size_px * size_px * 4) as usize);
    for y in 0..size_px {
        for x in 0..size_px {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let dist = ((fx - center).powi(2) + (fy - center).powi(2)).sqrt();
            let alpha = (radius - dist + 0.5).clamp(0.0, 1.0);
            let t = (fx + fy) / (2.0 * size); // 0 en haut à gauche → 1 en bas à droite
            let (r, g, b) = if active {
                // violet → turquoise, dans l'esprit du dégradé affiché
                (0.55 - 0.45 * t, 0.25 + 0.6 * t, 0.95 - 0.2 * t)
            } else {
                let v = 0.55 - 0.15 * t;
                (v, v, v)
            };
            for c in [r, g, b, alpha] {
                rgba.push((c.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_expected_size_and_transparent_corners() {
        let px = icon_pixels(true, ICON_SIZE);
        assert_eq!(px.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
        assert_eq!(px[3], 0, "coin haut-gauche transparent");
        let mid = ((ICON_SIZE / 2 * ICON_SIZE + ICON_SIZE / 2) * 4 + 3) as usize;
        assert_eq!(px[mid], 255, "centre opaque");
    }

    #[test]
    fn inactive_icon_is_grey() {
        let px = icon_pixels(false, ICON_SIZE);
        let mid = ((ICON_SIZE / 2 * ICON_SIZE + ICON_SIZE / 2) * 4) as usize;
        assert_eq!(px[mid], px[mid + 1]);
        assert_eq!(px[mid + 1], px[mid + 2]);
    }
}
