//! Raccourcis clavier globaux (actifs même quand une autre appli, un jeu par exemple,
//! a le focus).
//!
//! À créer sur le thread qui pompe les messages Win32 (le thread principal) : Windows
//! y envoie `WM_HOTKEY`, et les événements sont lus avec [`Hotkeys::poll`].

use std::str::FromStr;
use std::time::{Duration, Instant};

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use wp_core::config::HotkeyConfig;

/// Délai minimal entre deux déclenchements d'une même action.
const MIN_INTERVAL: Duration = Duration::from_millis(500);

/// Action déclenchée par un raccourci.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyAction {
    SaveReplay,
    ToggleRecording,
}

/// Raccourcis enregistrés auprès de Windows.
pub struct Hotkeys {
    manager: GlobalHotKeyManager,
    bindings: Vec<(HotKey, HotkeyAction)>,
    /// Raccourcis enfoncés (identifiants), en attente de relâchement.
    held: Vec<u32>,
    /// Dernier déclenchement de chaque action.
    last_fired: Vec<(HotkeyAction, Instant)>,
}

impl std::fmt::Debug for Hotkeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hotkeys")
            .field("bindings", &self.bindings.len())
            .finish_non_exhaustive()
    }
}

impl Hotkeys {
    pub fn new() -> Result<Self, String> {
        let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        Ok(Self {
            manager,
            bindings: Vec::new(),
            held: Vec::new(),
            last_fired: Vec::new(),
        })
    }

    /// Remplace les raccourcis par ceux de `config`. Renvoie les erreurs (raccourci
    /// invalide, ou déjà pris par une autre appli) sans bloquer les autres.
    pub fn apply(&mut self, config: &HotkeyConfig) -> Vec<String> {
        for (hotkey, _) in self.bindings.drain(..) {
            let _ = self.manager.unregister(hotkey);
        }
        let mut errors = Vec::new();
        for (text, action) in [
            (&config.save_replay, HotkeyAction::SaveReplay),
            (&config.toggle_recording, HotkeyAction::ToggleRecording),
        ] {
            if text.trim().is_empty() {
                continue;
            }
            match parse(text) {
                Ok(hotkey) => match self.manager.register(hotkey) {
                    Ok(()) => {
                        tracing::info!(raccourci = %text, ?action, "raccourci actif");
                        self.bindings.push((hotkey, action));
                    }
                    Err(err) => errors.push(format!("{text} : {err}")),
                },
                Err(err) => errors.push(err),
            }
        }
        for error in &errors {
            tracing::warn!(%error, "raccourci non enregistré");
        }
        errors
    }

    /// Actions déclenchées depuis le dernier appel.
    ///
    /// Une combinaison maintenue enfoncée ne compte qu'**une fois** : Windows répète
    /// `WM_HOTKEY` comme une touche normale, ce qui démarrait puis arrêtait aussitôt un
    /// enregistrement. On ignore donc les appuis tant que la touche n'est pas relâchée,
    /// et deux déclenchements d'une même action à moins de `MIN_INTERVAL` d'écart.
    pub fn poll(&mut self) -> Vec<HotkeyAction> {
        let mut actions = Vec::new();
        for event in GlobalHotKeyEvent::receiver().try_iter() {
            let Some(action) = self
                .bindings
                .iter()
                .find(|(h, _)| h.id() == event.id)
                .map(|(_, a)| *a)
            else {
                continue;
            };
            if event.state == HotKeyState::Released {
                self.held.retain(|id| *id != event.id);
                continue;
            }
            let repeat = self.held.contains(&event.id);
            let too_soon = self
                .last_fired
                .iter()
                .any(|(a, t)| *a == action && t.elapsed() < MIN_INTERVAL);
            if !repeat {
                self.held.push(event.id);
            }
            if repeat || too_soon {
                tracing::debug!(?action, repeat, too_soon, "appui ignoré");
                continue;
            }
            self.last_fired.retain(|(a, _)| *a != action);
            self.last_fired.push((action, Instant::now()));
            actions.push(action);
        }
        actions
    }
}

/// Vérifie un raccourci saisi (« Ctrl+Alt+R », « F9 »…) ; message d'erreur sinon.
pub fn validate(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        Ok(())
    } else {
        parse(text).map(|_| ())
    }
}

/// Lit « Ctrl+Alt+R » : modificateurs usuels en français ou en anglais, touche simple
/// (« R » devient « KeyR », « 5 » devient « Digit5 », comme l'attend global-hotkey).
fn parse(text: &str) -> Result<HotKey, String> {
    let parts: Vec<String> = text
        .split('+')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|part| match part.to_lowercase().as_str() {
            "ctrl" | "control" | "contrôle" => "Control".to_owned(),
            "alt" => "Alt".to_owned(),
            "shift" | "maj" => "Shift".to_owned(),
            "win" | "super" | "windows" => "Super".to_owned(),
            other if other.len() == 1 && other.chars().all(|c| c.is_ascii_alphabetic()) => {
                format!("Key{}", other.to_uppercase())
            }
            other if other.len() == 1 && other.chars().all(|c| c.is_ascii_digit()) => {
                format!("Digit{other}")
            }
            _ => part.to_owned(),
        })
        .collect();
    if parts.is_empty() {
        return Err("raccourci vide".to_owned());
    }
    HotKey::from_str(&parts.join("+")).map_err(|e| format!("« {text} » : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_usual_spellings() {
        for ok in [
            "F9",
            "Ctrl+Alt+R",
            "ctrl + alt + r",
            "Maj+F10",
            "Win+Shift+5",
            "Alt+PrintScreen",
        ] {
            assert!(validate(ok).is_ok(), "{ok} : {:?}", validate(ok));
        }
        assert_eq!(
            parse("Ctrl+Alt+R").unwrap(),
            parse("control+alt+KeyR").unwrap()
        );
    }

    #[test]
    fn rejects_nonsense_and_allows_empty() {
        assert!(validate("Ctrl+Truc").is_err());
        assert!(validate("").is_ok());
    }
}
