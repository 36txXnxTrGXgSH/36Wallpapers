//! Intégration au bureau : fenêtres placées derrière les icônes.
//!
//! # Deux dispositions selon la version de Windows
//!
//! On envoie d'abord le message non documenté `0x052C` à `Progman`, qui demande à
//! Explorer de créer une fenêtre `WorkerW` dédiée au fond d'écran. Ensuite :
//!
//! - **Disposition historique** (Windows 10, Windows 11 jusqu'à 23H2) : les icônes
//!   (`SHELLDLL_DefView`) migrent dans une `WorkerW` de premier niveau, et une seconde
//!   `WorkerW`, juste derrière, sert de toile. On devient enfant de cette seconde `WorkerW`.
//! - **Disposition moderne** (Windows 11 24H2 et suivants, dont les builds Insider) :
//!   `SHELLDLL_DefView` et la `WorkerW` restent **enfants** de `Progman`. On devient enfant
//!   de `Progman`, inséré dans l'ordre Z entre les icônes (au-dessus) et la `WorkerW`
//!   (en dessous). Windows exige alors `WS_EX_LAYERED` pour qu'une fenêtre enfant soit
//!   composée correctement à cet endroit.
//!
//! La disposition est détectée à chaque construction : rien n'est supposé d'après le
//! numéro de build, qui change trop souvent sur les canaux Insider.

use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    Win32WindowHandle, WindowHandle,
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow, ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowExW, FindWindowW,
    GW_CHILD, GW_HWNDNEXT, GetWindow, GetWindowRect, GetWindowThreadProcessId, HTTRANSPARENT,
    HWND_BOTTOM, IsWindow, LWA_ALPHA, PostMessageW, RegisterClassExW, SMTO_NORMAL, SW_HIDE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageTimeoutW, SetLayeredWindowAttributes,
    SetWindowPos, ShowWindowAsync, WM_CLOSE, WM_ERASEBKGND, WM_NCHITTEST, WNDCLASSEXW, WS_CHILD,
    WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT, WS_VISIBLE,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::monitors::PixelRect;
use crate::util::{class_name, hwnd_to_isize, isize_to_hwnd};
use crate::{FfiError, Result};

/// Message privé d'Explorer qui crée la `WorkerW` du fond d'écran.
const MSG_SPAWN_WORKERW: u32 = 0x052C;
const WALLPAPER_CLASS: PCWSTR = w!("36WallpapersSurface");

/// Disposition des fenêtres du bureau détectée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopLayout {
    /// Windows 11 24H2+ : on s'insère dans `Progman`, sous `SHELLDLL_DefView`.
    Modern,
    /// Windows 10 / 11 ≤ 23H2 : on devient enfant de la `WorkerW` derrière les icônes.
    Legacy,
}

/// Fenêtres d'Explorer qui accueillent nos surfaces. Les HWND sont stockés en entiers
/// (Send + Sync) ; ils appartiennent à Explorer et peuvent mourir à tout moment.
#[derive(Debug, Clone, Copy)]
pub struct DesktopHost {
    layout: DesktopLayout,
    progman: isize,
    /// Fenêtre parente de nos surfaces.
    parent: isize,
    /// Fenêtre des icônes (disposition moderne uniquement).
    defview: Option<isize>,
    /// `WorkerW` à garder sous nos surfaces (disposition moderne uniquement).
    workerw: Option<isize>,
}

impl DesktopHost {
    /// Localise (et au besoin fait créer par Explorer) l'hôte du fond d'écran.
    ///
    /// Réessaie pendant ~2 s : juste après un redémarrage d'Explorer, `Progman` existe
    /// avant que la `WorkerW` ne soit prête.
    pub fn locate() -> Result<Self> {
        let mut last_error = FfiError::DesktopNotFound("Progman");
        for _ in 0..20 {
            match Self::try_locate() {
                Ok(host) => return Ok(host),
                Err(err) => last_error = err,
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err(last_error)
    }

    fn try_locate() -> Result<Self> {
        // SAFETY: chaînes statiques terminées par zéro (macro `w!`).
        let progman = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }
            .map_err(|_| FfiError::DesktopNotFound("Progman"))?;

        // Les deux variantes de paramètres circulent selon les versions ; envoyer les deux
        // est sans effet de bord (Explorer ignore la seconde si la WorkerW existe déjà).
        for (wparam, lparam) in [(0xD, 0x1), (0, 0)] {
            let mut result = 0usize;
            // SAFETY: `progman` vient d'être trouvé ; un HWND périmé fait juste échouer l'appel.
            // Timeout de 1 s pour ne jamais rester bloqué si Explorer ne répond pas.
            unsafe {
                SendMessageTimeoutW(
                    progman,
                    MSG_SPAWN_WORKERW,
                    WPARAM(wparam),
                    LPARAM(lparam),
                    SMTO_NORMAL,
                    1000,
                    Some(&raw mut result),
                )
            };
        }

        // Disposition moderne : les icônes sont restées dans Progman.
        if let Some(defview) = find_child(progman, w!("SHELLDLL_DefView")) {
            let workerw = find_child(progman, w!("WorkerW"));
            return Ok(Self {
                layout: DesktopLayout::Modern,
                progman: hwnd_to_isize(progman),
                parent: hwnd_to_isize(progman),
                defview: Some(hwnd_to_isize(defview)),
                workerw: workerw.map(hwnd_to_isize),
            });
        }

        // Disposition historique : la WorkerW qui suit celle des icônes.
        let icons_host = find_top_level_hosting_defview().ok_or(FfiError::DesktopNotFound(
            "WorkerW contenant SHELLDLL_DefView",
        ))?;
        // SAFETY: recherche de fenêtre de premier niveau après `icons_host`, chaînes statiques.
        let canvas =
            unsafe { FindWindowExW(None, Some(icons_host), w!("WorkerW"), PCWSTR::null()) }
                .map_err(|_| FfiError::DesktopNotFound("WorkerW du fond d'écran"))?;
        Ok(Self {
            layout: DesktopLayout::Legacy,
            progman: hwnd_to_isize(progman),
            parent: hwnd_to_isize(canvas),
            defview: None,
            workerw: None,
        })
    }

    /// Disposition détectée.
    pub fn layout(&self) -> DesktopLayout {
        self.layout
    }

    /// Vrai tant que les fenêtres d'Explorer utilisées existent encore.
    pub fn is_alive(&self) -> bool {
        is_window(self.progman) && is_window(self.parent)
    }

    /// Crée une surface couvrant `rect` (coordonnées écran physiques), derrière les icônes.
    ///
    /// La fenêtre appartient au thread appelant, qui doit pomper ses messages
    /// (voir [`crate::events::MessagePump`]) et la détruire (voir `Drop`).
    pub fn create_surface_window(&self, rect: PixelRect) -> Result<WallpaperWindow> {
        let class = register_wallpaper_class()?;
        let parent = isize_to_hwnd(self.parent);

        // Les coordonnées d'une fenêtre enfant sont relatives à la zone client du parent.
        let mut origin = POINT {
            x: rect.x,
            y: rect.y,
        };
        // SAFETY: `origin` est un POINT valide ; un parent mort fait juste échouer l'appel.
        if !unsafe { ScreenToClient(parent, &raw mut origin) }.as_bool() {
            return Err(FfiError::DesktopNotFound(
                "parent disparu pendant la création",
            ));
        }

        // WS_EX_TRANSPARENT seulement avec WS_EX_LAYERED (clics traversants) : seul, il
        // changerait l'ordre de peinture des fenêtres sœurs dans la disposition historique.
        let mut ex_style = WS_EX_NOACTIVATE;
        if self.layout == DesktopLayout::Modern {
            ex_style |= WS_EX_LAYERED | WS_EX_TRANSPARENT;
        }
        let width = i32::try_from(rect.width).unwrap_or(i32::MAX);
        let height = i32::try_from(rect.height).unwrap_or(i32::MAX);

        // SAFETY: classe enregistrée juste avant, parent vérifié vivant par ScreenToClient,
        // chaînes statiques. WS_DISABLED : la surface ne reçoit jamais d'entrée clavier/souris.
        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                WALLPAPER_CLASS,
                w!("36Wallpapers"),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_DISABLED,
                origin.x,
                origin.y,
                width,
                height,
                Some(parent),
                None,
                Some(class.hinstance),
                None,
            )
        }
        .map_err(|source| FfiError::Win32 {
            context: "CreateWindowExW (surface)",
            source,
        })?;

        // Construit tout de suite le garde RAII : en cas d'erreur plus bas, Drop détruit la fenêtre.
        let window = WallpaperWindow {
            hwnd: hwnd_to_isize(hwnd),
            hinstance: class.hinstance.0 as isize,
            owner_thread: current_thread_id(),
            width: rect.width,
            height: rect.height,
        };

        if self.layout == DesktopLayout::Modern {
            // SAFETY: `hwnd` est notre fenêtre fraîchement créée, avec WS_EX_LAYERED.
            unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA) }.map_err(
                |source| FfiError::Win32 {
                    context: "SetLayeredWindowAttributes",
                    source,
                },
            )?;
            self.order_below_icons(hwnd);
        }
        Ok(window)
    }

    /// Ordre Z dans Progman : icônes > nos surfaces (toutes) > WorkerW.
    ///
    /// La WorkerW est envoyée tout en bas (`HWND_BOTTOM`) et non « juste sous la
    /// surface » : avec plusieurs écrans, ce second choix la remontait au-dessus des
    /// surfaces créées avant, qui devenaient invisibles.
    fn order_below_icons(&self, hwnd: HWND) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        if let Some(defview) = self.defview {
            // SAFETY: HWND valides ou périmés ; dans le second cas l'appel échoue sans effet.
            let result =
                unsafe { SetWindowPos(hwnd, Some(isize_to_hwnd(defview)), 0, 0, 0, 0, flags) };
            if let Err(err) = result {
                tracing::warn!(%err, "impossible de placer la surface sous les icônes");
            }
        }
        if let Some(workerw) = self.workerw {
            // SAFETY: idem ; on envoie la WorkerW d'Explorer en bas de ses sœurs.
            let result = unsafe {
                SetWindowPos(isize_to_hwnd(workerw), Some(HWND_BOTTOM), 0, 0, 0, 0, flags)
            };
            if let Err(err) = result {
                tracing::warn!(%err, "impossible de placer la WorkerW sous les surfaces");
            }
        }
    }

    /// Force Explorer à repeindre le bureau (après destruction de nos surfaces), pour
    /// ne pas laisser la dernière image figée à la place du fond Windows.
    pub fn repaint_desktop(&self) {
        let flags = RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME;
        for hwnd in [Some(self.progman), Some(self.parent), self.workerw]
            .into_iter()
            .flatten()
        {
            if is_window(hwnd) {
                // SAFETY: HWND vérifié juste avant ; RedrawWindow tolère un HWND devenu invalide.
                let _ = unsafe { RedrawWindow(Some(isize_to_hwnd(hwnd)), None, None, flags) };
            }
        }
    }

    /// Décrit l'arbre des fenêtres du bureau, pour les logs de diagnostic.
    pub fn describe(&self) -> String {
        let mut out = format!("disposition {:?}\n", self.layout);
        let parent = isize_to_hwnd(self.parent);
        out.push_str(&format!(
            "parent {:#x} [{}]\n",
            self.parent,
            class_name(parent)
        ));
        // SAFETY: parcours en lecture seule des enfants ; un HWND invalide renvoie une erreur.
        let mut child = unsafe { GetWindow(parent, GW_CHILD) }.ok();
        let mut depth = 0;
        while let Some(hwnd) = child {
            let mut rect = RECT::default();
            // SAFETY: `rect` valide ; lecture seule.
            let _ = unsafe { GetWindowRect(hwnd, &raw mut rect) };
            let mut pid = 0u32;
            // SAFETY: `pid` valide ; lecture seule.
            unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
            // SAFETY: aucune précondition.
            let ours = pid == unsafe { GetCurrentProcessId() };
            out.push_str(&format!(
                "  z{depth} {:#x} [{}] ({},{})-({},{}){}\n",
                hwnd_to_isize(hwnd),
                class_name(hwnd),
                rect.left,
                rect.top,
                rect.right,
                rect.bottom,
                if ours { "  <- 36Wallpapers" } else { "" }
            ));
            depth += 1;
            // SAFETY: parcours en lecture seule.
            child = unsafe { GetWindow(hwnd, GW_HWNDNEXT) }.ok();
            if depth > 64 {
                break;
            }
        }
        out
    }
}

/// Fenêtre de rendu du fond d'écran (une par écran).
///
/// Implémente les traits `raw-window-handle` pour être donnée directement à wgpu.
/// Détruite dans `Drop` : directement si on est sur le thread créateur, sinon via
/// `WM_CLOSE` posté (DestroyWindow est interdit depuis un autre thread).
#[derive(Debug)]
pub struct WallpaperWindow {
    hwnd: isize,
    hinstance: isize,
    owner_thread: u32,
    width: u32,
    height: u32,
}

impl WallpaperWindow {
    /// Taille en pixels physiques.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Faux si Windows a détruit la fenêtre (typiquement : Explorer a redémarré).
    pub fn is_alive(&self) -> bool {
        is_window(self.hwnd)
    }

    /// Cache la fenêtre sans la détruire (thread de rendu abandonné : son image figée
    /// ne doit pas rester sur le bureau). Asynchrone, sûr depuis n'importe quel thread.
    pub fn hide(&self) {
        if self.is_alive() {
            // SAFETY: fenêtre vivante ; ShowWindowAsync ne bloque jamais l'appelant.
            let _ = unsafe { ShowWindowAsync(isize_to_hwnd(self.hwnd), SW_HIDE) };
        }
    }
}

impl Drop for WallpaperWindow {
    fn drop(&mut self) {
        if !self.is_alive() {
            return;
        }
        let hwnd = isize_to_hwnd(self.hwnd);
        if current_thread_id() == self.owner_thread {
            // SAFETY: fenêtre créée par ce thread et encore vivante.
            if let Err(err) = unsafe { DestroyWindow(hwnd) } {
                tracing::warn!(%err, "DestroyWindow a échoué");
            }
        } else {
            // SAFETY: PostMessageW est sûr depuis n'importe quel thread ; DefWindowProc
            // traitera WM_CLOSE en détruisant la fenêtre sur son thread propriétaire.
            let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
    }
}

impl HasWindowHandle for WallpaperWindow {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        let hwnd = std::num::NonZeroIsize::new(self.hwnd).ok_or(HandleError::Unavailable)?;
        let mut handle = Win32WindowHandle::new(hwnd);
        handle.hinstance = std::num::NonZeroIsize::new(self.hinstance);
        // SAFETY: le HWND reste valide tant que `self` existe (détruit seulement dans Drop).
        // Si Explorer le détruit avant, les appels DXGI échouent proprement (surface perdue),
        // ce que le rendu gère en s'arrêtant.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(handle)) })
    }
}

impl HasDisplayHandle for WallpaperWindow {
    fn display_handle(&self) -> std::result::Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::windows())
    }
}

// ---------------------------------------------------------------------------------------
// Fonctions internes
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct RegisteredClass {
    hinstance: HINSTANCE,
}

// SAFETY (Send/Sync implicites) : HINSTANCE est l'adresse du module, constante pour le processus.
fn register_wallpaper_class() -> Result<RegisteredClass> {
    static CLASS: OnceLock<std::result::Result<isize, String>> = OnceLock::new();
    let result = CLASS.get_or_init(|| {
        // SAFETY: None = module de l'exécutable courant.
        let module = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wallpaper_wndproc),
            hInstance: module.into(),
            lpszClassName: WALLPAPER_CLASS,
            ..Default::default()
        };
        // SAFETY: structure entièrement initialisée, nom de classe statique.
        let atom = unsafe { RegisterClassExW(&raw const class) };
        if atom == 0 {
            return Err(windows::core::Error::from_win32().to_string());
        }
        Ok(module.0 as isize)
    });
    match result {
        Ok(h) => Ok(RegisteredClass {
            hinstance: HINSTANCE(*h as *mut core::ffi::c_void),
        }),
        Err(msg) => Err(FfiError::Win32 {
            context: "RegisterClassExW (surface)",
            source: windows::core::Error::new(windows::core::HRESULT(-1), msg.as_str()),
        }),
    }
}

unsafe extern "system" fn wallpaper_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        // Le GPU peint tout : on évite le flash blanc de l'effacement GDI.
        WM_ERASEBKGND => LRESULT(1),
        // Invisible pour la souris : les clics traversent vers le bureau.
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        // SAFETY: transmission standard des messages non traités.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn find_child(parent: HWND, class: PCWSTR) -> Option<HWND> {
    // SAFETY: recherche en lecture seule, `class` est une chaîne statique.
    unsafe { FindWindowExW(Some(parent), None, class, PCWSTR::null()) }.ok()
}

fn find_top_level_hosting_defview() -> Option<HWND> {
    let mut found: Option<HWND> = None;

    unsafe extern "system" fn callback(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` pointe sur `found`, vivant pendant l'appel synchrone d'EnumWindows.
        let found = unsafe { &mut *(data.0 as *mut Option<HWND>) };
        if find_child(hwnd, w!("SHELLDLL_DefView")).is_some() {
            *found = Some(hwnd);
            return BOOL(0); // arrêter
        }
        BOOL(1)
    }

    // SAFETY: callback conforme à WNDENUMPROC, `found` survit à l'appel. EnumWindows
    // renvoie une erreur quand le callback arrête l'énumération : c'est attendu.
    let _ = unsafe { EnumWindows(Some(callback), LPARAM(&raw mut found as isize)) };
    found
}

fn is_window(hwnd: isize) -> bool {
    // SAFETY: IsWindow accepte n'importe quelle valeur, y compris invalide.
    unsafe { IsWindow(Some(isize_to_hwnd(hwnd))) }.as_bool()
}

fn current_thread_id() -> u32 {
    // SAFETY: aucune précondition.
    unsafe { GetCurrentThreadId() }
}
