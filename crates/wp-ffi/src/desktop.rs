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
//!
//! # Rester devant
//!
//! Explorer recrée sa `WorkerW` quand l'utilisateur change de fond Windows, et la pose
//! devant nos surfaces : [`DesktopHost::keep_in_front`] remet l'ordre. D'autres programmes
//! dessinent leur propre bureau par-dessus tout celui de Windows : [`desktop_cover`] les
//! reconnaît.

use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle,
    Win32WindowHandle, WindowHandle,
};
use windows::Win32::Foundation::{
    COLORREF, CloseHandle, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow, RDW_ALLCHILDREN,
    RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow, ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowExW, FindWindowW,
    GW_CHILD, GW_HWNDNEXT, GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, HTTRANSPARENT, IsIconic, IsWindow, IsWindowVisible, LWA_ALPHA,
    PostMessageW, RegisterClassExW, SMTO_NORMAL, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SendMessageTimeoutW, SetLayeredWindowAttributes, SetWindowPos, ShowWindowAsync, WM_CLOSE,
    WM_ERASEBKGND, WM_NCHITTEST, WNDCLASSEXW, WS_CHILD, WS_CLIPSIBLINGS, WS_DISABLED,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_VISIBLE,
};
use windows::core::{BOOL, PCWSTR, PWSTR, w};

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
            return Ok(Self {
                layout: DesktopLayout::Modern,
                progman: hwnd_to_isize(progman),
                parent: hwnd_to_isize(progman),
                defview: Some(hwnd_to_isize(defview)),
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
    /// Seules nos fenêtres bougent. Déplacer la WorkerW la remontait, avec plusieurs
    /// écrans, au-dessus des surfaces créées avant ; et Explorer, bloqué, nous bloquerait.
    fn order_below_icons(&self, hwnd: HWND) {
        // Relue à chaque fois : Explorer peut avoir recréé la fenêtre des icônes.
        let icons = find_child(isize_to_hwnd(self.parent), w!("SHELLDLL_DefView"))
            .or_else(|| self.defview.map(isize_to_hwnd));
        let Some(icons) = icons else { return };
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: HWND valides ou périmés ; dans le second cas l'appel échoue sans effet.
        if let Err(err) = unsafe { SetWindowPos(hwnd, Some(icons), 0, 0, 0, 0, flags) } {
            tracing::warn!(%err, "impossible de placer la surface sous les icônes");
        }
    }

    /// Remet nos surfaces entre les icônes et le fond de Windows si l'ordre a changé
    /// (fond Windows remplacé, icônes recréées). Vrai s'il a fallu corriger.
    ///
    /// Quelques lectures seulement quand tout est en place : peut être appelé souvent.
    pub fn keep_in_front(&self, windows: &[&WallpaperWindow]) -> bool {
        if self.layout != DesktopLayout::Modern {
            return false;
        }
        let ours: Vec<isize> = windows.iter().map(|w| w.hwnd).collect();
        let layers: Vec<Layer> = children(isize_to_hwnd(self.parent))
            .into_iter()
            .map(|child| {
                if ours.contains(&hwnd_to_isize(child)) {
                    return Layer::Ours;
                }
                match class_name(child).as_str() {
                    "SHELLDLL_DefView" => Layer::Icons,
                    "WorkerW" => Layer::Backdrop,
                    _ => Layer::Other,
                }
            })
            .collect();
        if in_order(&layers) {
            return false;
        }
        for window in windows.iter().filter(|w| w.is_alive()) {
            self.order_below_icons(isize_to_hwnd(window.hwnd));
        }
        true
    }

    /// Force Explorer à repeindre le bureau (après destruction de nos surfaces), pour
    /// ne pas laisser la dernière image figée à la place du fond Windows.
    pub fn repaint_desktop(&self) {
        let flags = RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME;
        let backdrop = find_child(isize_to_hwnd(self.progman), w!("WorkerW"));
        for hwnd in [
            Some(self.progman),
            Some(self.parent),
            backdrop.map(hwnd_to_isize),
        ]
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
        for (depth, hwnd) in children(parent).into_iter().enumerate() {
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

/// Rôle d'un enfant de `Progman` dans l'ordre d'affichage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    Icons,
    Ours,
    /// Fond de Windows.
    Backdrop,
    /// Fenêtre d'un autre programme : on n'y touche pas.
    Other,
}

/// L'ordre (du premier plan au fond) montre-t-il nos surfaces : sous les icônes, devant le
/// fond de Windows ?
fn in_order(layers: &[Layer]) -> bool {
    let Some(first) = layers.iter().position(|l| *l == Layer::Ours) else {
        return true; // rien à nous : rien à corriger
    };
    let last = layers
        .iter()
        .rposition(|l| *l == Layer::Ours)
        .unwrap_or(first);
    let icons = layers.iter().rposition(|l| *l == Layer::Icons);
    let backdrop = layers.iter().position(|l| *l == Layer::Backdrop);
    icons.is_none_or(|i| i < first) && backdrop.is_none_or(|b| b > last)
}

/// Enfants directs, du premier plan au fond.
fn children(parent: HWND) -> Vec<HWND> {
    // SAFETY: parcours en lecture seule ; un HWND invalide renvoie une erreur.
    let mut next = unsafe { GetWindow(parent, GW_CHILD) }.ok();
    let mut out = Vec::new();
    while let Some(hwnd) = next.filter(|_| out.len() < 64) {
        out.push(hwnd);
        // SAFETY: idem.
        next = unsafe { GetWindow(hwnd, GW_HWNDNEXT) }.ok();
    }
    out
}

/// Programme qui dessine son propre bureau par-dessus celui de Windows (RustyFiles…) : le
/// fond animé est bien là, mais derrière.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopCover {
    /// Nom de l'exécutable, en minuscules.
    pub program: String,
}

/// Cherche un tel programme : la première grande fenêtre posée juste devant le bureau.
pub fn desktop_cover() -> Option<DesktopCover> {
    // SAFETY: chaînes statiques terminées par zéro.
    let progman = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }.ok()?;
    let desktop = if find_child(progman, w!("SHELLDLL_DefView")).is_some() {
        progman
    } else {
        find_top_level_hosting_defview()?
    };
    let mut above = desktop;
    for _ in 0..200 {
        // SAFETY: parcours en lecture seule de l'ordre Z.
        above = unsafe { GetWindow(above, GW_HWNDPREV) }.ok()?;
        match cover_kind(above) {
            CoverKind::Desktop(program) => return Some(DesktopCover { program }),
            CoverKind::Window => return None, // une fenêtre ordinaire : le bureau s'arrête là
            CoverKind::Nothing => {}
        }
    }
    None
}

/// Cette fenêtre de premier niveau est-elle un bureau dessiné par un autre programme ?
pub(crate) fn is_desktop_cover(hwnd: HWND) -> bool {
    matches!(cover_kind(hwnd), CoverKind::Desktop(_))
}

enum CoverKind {
    Nothing,
    Window,
    Desktop(String),
}

fn cover_kind(hwnd: HWND) -> CoverKind {
    // SAFETY: lectures sur un HWND au pire périmé (elles échouent alors), structures de
    // sortie locales à la taille annoncée.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return CoverKind::Nothing;
        }
        let mut cloaked = 0u32;
        let known = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        if known.is_ok() && cloaked != 0 {
            return CoverKind::Nothing;
        }
        #[allow(clippy::cast_sign_loss)] // drapeaux de bits
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        // Surimpressions (NVIDIA, Discord…) : elles couvrent l'écran sans rien cacher.
        if ex & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) != 0 {
            return CoverKind::Nothing;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut rect = RECT::default();
        if monitor.is_invalid()
            || !GetMonitorInfoW(monitor, &raw mut info).as_bool()
            || GetWindowRect(hwnd, &raw mut rect).is_err()
        {
            return CoverKind::Nothing;
        }
        if !fills(rect, info.rcMonitor) {
            return CoverKind::Nothing;
        }
        if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0 || ex & WS_EX_TOPMOST.0 != 0 {
            return CoverKind::Window;
        }
        match program_of(hwnd) {
            Some(program) if program != "explorer.exe" => CoverKind::Desktop(program),
            _ => CoverKind::Nothing,
        }
    }
}

/// `rect` couvre-t-il l'écran, à quelques points près ? (RustyFiles laisse la dernière
/// ligne libre.)
fn fills(rect: RECT, screen: RECT) -> bool {
    const SLACK: i32 = 4;
    rect.left <= screen.left + SLACK
        && rect.top <= screen.top + SLACK
        && rect.right >= screen.right - SLACK
        && rect.bottom >= screen.bottom - SLACK
}

/// Nom de l'exécutable d'une fenêtre, en minuscules ; `None` pour les nôtres.
fn program_of(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    // SAFETY: pointeur vers une variable locale.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    // SAFETY: aucune précondition.
    if pid == 0 || pid == unsafe { GetCurrentProcessId() } {
        return None;
    }
    let mut buffer = [0u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: droit de lecture minimal ; le handle est refermé avant de sortir, et la
    // taille du tampon est transmise.
    let path = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut len,
        );
        let _ = CloseHandle(process);
        result.ok()?;
        String::from_utf16_lossy(&buffer[..len as usize])
    };
    path.rsplit('\\').next().map(str::to_lowercase)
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

#[cfg(test)]
mod tests {
    use super::*;
    use Layer::{Backdrop, Icons, Other, Ours};

    #[test]
    fn our_surfaces_stay_between_icons_and_windows_wallpaper() {
        assert!(in_order(&[Icons, Ours, Backdrop]));
        assert!(in_order(&[Icons, Ours, Ours, Other, Backdrop]));
        assert!(in_order(&[Icons, Backdrop]));
        // Fond Windows recréé devant nous.
        assert!(!in_order(&[Icons, Backdrop, Ours]));
        assert!(!in_order(&[Icons, Ours, Backdrop, Ours]));
        // Icônes cachées par notre surface.
        assert!(!in_order(&[Ours, Icons, Backdrop]));
    }

    #[test]
    fn a_desktop_drawn_by_another_program_may_leave_a_line_free() {
        let screen = RECT {
            left: 0,
            top: 0,
            right: 3440,
            bottom: 1440,
        };
        let short = RECT {
            bottom: 1439,
            ..screen
        };
        let window = RECT {
            bottom: 1400,
            ..screen
        };
        assert!(fills(screen, screen) && fills(short, screen));
        assert!(!fills(window, screen));
    }

    #[test]
    fn looking_for_a_covered_desktop() {
        // Pas d'attente sur l'état du PC, juste l'affichage. L'ordre des fenêtres se vérifie
        // avec l'appli : outils\tester-bureau.ps1 (sans son manifeste, Windows refuse les
        // fenêtres enfants en couches).
        println!("bureau recouvert par : {:?}", desktop_cover());
    }
}
