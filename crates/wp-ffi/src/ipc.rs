//! Communication entre l'interface (`36Wallpapers.exe --ui`) et l'appli principale.
//!
//! Pas de port réseau ni de tube nommé : l'interface envoie un `WM_COPYDATA` à la fenêtre
//! d'événements cachée de l'appli principale (retrouvée par son nom de classe). Le champ
//! `dwData` porte la commande ; la réponse (synchrone) porte l'état de l'appli. Les
//! réglages eux-mêmes passent par `config.toml`, écrit avant l'envoi.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, FindWindowW, IsIconic, SMTO_ABORTIFHUNG, SW_RESTORE,
    SW_SHOW, SendMessageTimeoutW, SetForegroundWindow, ShowWindow, WM_COPYDATA,
};
use windows::core::{HSTRING, PCWSTR};

use crate::events::EVENT_CLASS;

/// Préfixe des commandes 36Wallpapers (« 6WP » + code), pour ignorer tout autre WM_COPYDATA.
const MAGIC: usize = 0x3657_5000;

/// Commande envoyée par l'interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// `config.toml` a changé : le relire.
    ConfigChanged,
    /// Démarrer l'enregistrement avec les réglages `[capture]` de la configuration.
    StartRecording,
    StopRecording,
    /// Sauvegarder le replay buffer (« clip instantané »).
    SaveReplay,
    /// Simple demande d'état.
    Status,
    /// Ouvrir la fenêtre (l'appli vient d'être relancée alors qu'elle tournait déjà).
    OpenWindow,
}

impl Command {
    fn code(self) -> usize {
        MAGIC
            + match self {
                Self::ConfigChanged => 1,
                Self::StartRecording => 2,
                Self::StopRecording => 3,
                Self::Status => 4,
                Self::SaveReplay => 5,
                Self::OpenWindow => 6,
            }
    }

    fn from_code(code: usize) -> Option<Self> {
        match code.checked_sub(MAGIC)? {
            1 => Some(Self::ConfigChanged),
            2 => Some(Self::StartRecording),
            3 => Some(Self::StopRecording),
            4 => Some(Self::Status),
            5 => Some(Self::SaveReplay),
            6 => Some(Self::OpenWindow),
            _ => None,
        }
    }
}

/// État de l'appli principale, renvoyé à chaque commande.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MainStatus {
    pub recording: bool,
    /// Replay buffer actif (prêt pour un clip instantané).
    pub replay: bool,
}

/// Bits d'état publiés par l'appli principale (bit 0 = vivante, bit 1 = enregistrement,
/// bit 2 = replay actif).
static STATUS: AtomicIsize = AtomicIsize::new(1);

/// Côté appli principale : publie l'état renvoyé aux commandes.
pub fn publish_status(status: MainStatus) {
    STATUS.store(
        1 | (isize::from(status.recording) << 1) | (isize::from(status.replay) << 2),
        Ordering::Relaxed,
    );
}

/// Côté interface : envoie `command`. `None` si l'appli principale ne tourne pas ou ne
/// répond pas dans les 2 s.
pub fn send(command: Command) -> Option<MainStatus> {
    let hwnd = find_main()?;
    let data = COPYDATASTRUCT {
        dwData: command.code(),
        cbData: 0,
        lpData: std::ptr::null_mut(),
    };
    let mut result = 0usize;
    // SAFETY: `data` vit pendant tout l'appel synchrone ; Windows le recopie vers le
    // processus destinataire. Délai de 2 s : jamais de blocage si l'appli est figée.
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&raw const data as isize),
            SMTO_ABORTIFHUNG,
            2000,
            Some(&raw mut result),
        )
    };
    (sent.0 != 0 && result & 1 == 1).then_some(MainStatus {
        recording: result & 2 != 0,
        replay: result & 4 != 0,
    })
}

/// Raccourci : prévient l'appli que `config.toml` a changé. `false` si elle ne tourne pas.
pub fn notify_config_changed() -> bool {
    send(Command::ConfigChanged).is_some()
}

/// Demande à l'appli déjà en marche d'ouvrir sa fenêtre. `false` si elle ne répond pas.
///
/// Attend jusqu'à `patience` qu'elle ait créé sa fenêtre d'événements : elle peut être
/// encore en train de démarrer.
pub fn ask_open_window(patience: Duration) -> bool {
    // Ce processus vient d'être lancé par l'utilisateur : lui seul a le droit de passer
    // devant, il le cède à l'appli en marche et à la fenêtre qu'elle va ouvrir.
    allow_foreground_for_children();
    let start = Instant::now();
    while !is_main_running() {
        if start.elapsed() >= patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    send(Command::OpenWindow).is_some()
}

/// Vrai si l'appli principale tourne (sa fenêtre d'événements existe).
pub fn is_main_running() -> bool {
    find_main().is_some()
}

/// Autorise n'importe quel processus lancé ensuite (l'interface) à passer au premier plan.
pub fn allow_foreground_for_children() {
    // SAFETY: aucune précondition ; échoue sans effet si ce processus n'a pas ce droit.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Ramène au premier plan la fenêtre de premier niveau portant ce titre. `false` si absente.
pub fn focus_window_by_title(title: &str) -> bool {
    let title = HSTRING::from(title);
    // SAFETY: chaîne HSTRING valide pendant l'appel.
    let Ok(hwnd) = (unsafe { FindWindowW(PCWSTR::null(), &title) }) else {
        return false;
    };
    // SAFETY: HWND tout juste trouvé ; ces appels échouent sans effet s'il a disparu.
    unsafe {
        let _ = ShowWindow(
            hwnd,
            if IsIconic(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

/// Utilisé par la procédure de fenêtre : décode un WM_COPYDATA 36Wallpapers.
/// Renvoie la commande et la valeur de retour à donner au message.
pub(crate) fn decode(lparam: LPARAM) -> Option<(Command, isize)> {
    let data = lparam.0 as *const COPYDATASTRUCT;
    if data.is_null() {
        return None;
    }
    // SAFETY: pour WM_COPYDATA, Windows garantit que lParam pointe sur un COPYDATASTRUCT
    // valide pendant le traitement du message.
    let code = unsafe { (*data).dwData };
    Command::from_code(code).map(|c| (c, STATUS.load(Ordering::Relaxed)))
}

fn find_main() -> Option<HWND> {
    // SAFETY: nom de classe statique.
    unsafe { FindWindowW(EVENT_CLASS, PCWSTR::null()) }.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_codes_roundtrip() {
        for c in [
            Command::ConfigChanged,
            Command::StartRecording,
            Command::StopRecording,
            Command::SaveReplay,
            Command::Status,
            Command::OpenWindow,
        ] {
            assert_eq!(Command::from_code(c.code()), Some(c));
        }
        assert_eq!(Command::from_code(0x1234), None);
        assert_eq!(Command::from_code(MAGIC + 99), None);
    }
}
