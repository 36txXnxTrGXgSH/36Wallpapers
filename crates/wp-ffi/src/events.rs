//! Événements système et pompe de messages du thread principal.
//!
//! Une fenêtre cachée **de premier niveau** (pas `HWND_MESSAGE` : celles-ci ne reçoivent
//! pas les diffusions) écoute :
//! - `TaskbarCreated` : Explorer vient de redémarrer, nos surfaces ont disparu avec lui ;
//! - `WM_DISPLAYCHANGE` : écran branché/débranché (la tablette 36Screenlink par exemple),
//!   résolution ou mise à l'échelle modifiée.
//!
//! Des crochets d'accessibilité (`SetWinEventHook`, hors contexte : aucun code injecté
//! dans les autres applis) préviennent quand une fenêtre passe devant, est déplacée,
//! réduite ou change de bureau virtuel : la pause et la reprise du fond suivent aussitôt.

use std::cell::RefCell;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WAIT_FAILED, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EVENT_OBJECT_CLOAKED,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZESTART, MSG,
    MsgWaitForMultipleObjects, OBJID_WINDOW, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    RegisterClassExW, RegisterWindowMessageW, TranslateMessage, WINDOW_EX_STYLE,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_COPYDATA, WM_DISPLAYCHANGE, WM_QUIT,
    WNDCLASSEXW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::{FfiError, Result};

pub(crate) const EVENT_CLASS: PCWSTR = w!("36WallpapersEvenements");

/// Événement système pertinent pour le fond d'écran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemEvent {
    /// Explorer a redémarré : il faut reconstruire les surfaces.
    ExplorerRestarted,
    /// La configuration des écrans a changé.
    DisplayChanged,
    /// Commande de l'interface (message `WM_COPYDATA`, voir [`crate::ipc`]).
    Command(crate::ipc::Command),
    /// Des fenêtres ont bougé, changé de plan, été réduites ou restaurées.
    WindowsChanged,
    /// `WM_QUIT` reçu.
    Quit,
}

thread_local! {
    /// Événements accumulés par la procédure de fenêtre, vidés par [`MessagePump::wait`].
    static PENDING: RefCell<Vec<SystemEvent>> = const { RefCell::new(Vec::new()) };
    /// Identifiant du message enregistré « TaskbarCreated » pour ce processus.
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Pompe de messages du thread principal + fenêtre d'écoute des événements.
///
/// N'est pas `Send` : doit rester sur le thread qui l'a créée (contrainte Win32).
#[derive(Debug)]
pub struct MessagePump {
    hwnd: HWND,
    hooks: Vec<HWINEVENTHOOK>,
}

/// Événements de fenêtres suivis (premier et dernier de chaque plage). Peu bavards, à la
/// différence de `EVENT_OBJECT_LOCATIONCHANGE`, émis à chaque mouvement de la souris.
const WINDOW_EVENTS: [(u32, u32); 4] = [
    (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
    (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
    (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
    (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
];

impl MessagePump {
    /// Crée la fenêtre d'écoute sur le thread courant.
    pub fn new() -> Result<Self> {
        // SAFETY: chaîne statique ; renvoie 0 en cas d'échec, géré ci-dessous.
        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        TASKBAR_CREATED.with(|c| c.set(taskbar_created));

        // SAFETY: None = module de l'exécutable.
        let module = unsafe { GetModuleHandleW(None) }.map_err(|source| FfiError::Win32 {
            context: "GetModuleHandleW",
            source,
        })?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(event_wndproc),
            hInstance: module.into(),
            lpszClassName: EVENT_CLASS,
            ..Default::default()
        };
        // SAFETY: structure initialisée. Un second enregistrement échoue (classe existante),
        // ce qui n'empêche pas la création de fenêtre : on ignore donc le résultat.
        unsafe { RegisterClassExW(&raw const class) };

        // SAFETY: classe enregistrée, fenêtre popup jamais affichée (pas de WS_VISIBLE).
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                EVENT_CLASS,
                w!("36Wallpapers - evenements"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(module.into()),
                None,
            )
        }
        .map_err(|source| FfiError::Win32 {
            context: "CreateWindowExW (événements)",
            source,
        })?;
        let hooks = WINDOW_EVENTS
            .iter()
            .filter_map(|&(first, last)| {
                // SAFETY: callback conforme à WINEVENTPROC, appelé sur ce thread pendant
                // la pompe de messages (hors contexte) ; retiré dans Drop.
                let hook = unsafe {
                    SetWinEventHook(
                        first,
                        last,
                        None,
                        Some(window_event),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    )
                };
                (!hook.is_invalid()).then_some(hook)
            })
            .collect::<Vec<_>>();
        if hooks.len() < WINDOW_EVENTS.len() {
            // Sans gravité : la surveillance périodique prend le relais.
            tracing::warn!(actifs = hooks.len(), "suivi des fenêtres incomplet");
        }
        Ok(Self { hwnd, hooks })
    }

    /// Traite les messages en attente puis attend au plus `timeout_ms` qu'il en arrive
    /// d'autres. Renvoie les événements système survenus.
    pub fn wait(&self, timeout_ms: u32) -> Vec<SystemEvent> {
        // SAFETY: aucun handle passé ; réveil sur tout message du thread ou au timeout.
        let r = unsafe { MsgWaitForMultipleObjects(None, false, timeout_ms, QS_ALLINPUT) };
        if r == WAIT_FAILED {
            tracing::warn!("MsgWaitForMultipleObjects a échoué");
        }
        let mut msg = MSG::default();
        // SAFETY: `msg` est une structure valide, pompe standard de tous les messages du thread
        // (dont ceux de nos surfaces, créées sur ce même thread).
        while unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                PENDING.with(|p| p.borrow_mut().push(SystemEvent::Quit));
                continue;
            }
            // SAFETY: message tout juste retiré de la file.
            unsafe {
                let _ = TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }
        PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()))
    }
}

impl Drop for MessagePump {
    fn drop(&mut self) {
        for hook in self.hooks.drain(..) {
            // SAFETY: crochet posé par ce thread, retiré une seule fois.
            let _ = unsafe { UnhookWinEvent(hook) };
        }
        // SAFETY: fenêtre créée par ce thread (MessagePump n'est pas Send).
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

/// Une rafale d'événements ne donne qu'un seul [`SystemEvent::WindowsChanged`].
unsafe extern "system" fn window_event(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    PENDING.with(|p| {
        let mut pending = p.borrow_mut();
        if !pending.contains(&SystemEvent::WindowsChanged) {
            pending.push(SystemEvent::WindowsChanged);
        }
    });
}

unsafe extern "system" fn event_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_created = TASKBAR_CREATED.with(std::cell::Cell::get);
    let event = if taskbar_created != 0 && msg == taskbar_created {
        Some(SystemEvent::ExplorerRestarted)
    } else if msg == WM_DISPLAYCHANGE {
        Some(SystemEvent::DisplayChanged)
    } else if msg == WM_COPYDATA
        && let Some((command, status)) = crate::ipc::decode(lparam)
    {
        PENDING.with(|p| p.borrow_mut().push(SystemEvent::Command(command)));
        // La réponse renvoie l'état publié par l'appli (voir `ipc::publish_status`).
        return LRESULT(status);
    } else {
        None
    };
    if let Some(event) = event {
        PENDING.with(|p| p.borrow_mut().push(event));
    }
    // SAFETY: transmission standard.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
