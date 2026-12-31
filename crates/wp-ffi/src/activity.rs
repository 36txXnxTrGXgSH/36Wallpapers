//! Ce qui se passe sur le PC, pour mettre le fond en pause quand personne ne le voit :
//! fenêtre plein écran ou agrandie sur un écran, session verrouillée, PC sur batterie.
//! Et la consommation du processus (statistiques).

use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{FILETIME, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, GetWindowRgnBox, HDC, HMONITOR, MONITOR_DEFAULTTONULL,
    MONITORINFO, MonitorFromWindow, RGN_ERROR,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, GetUserObjectInformationW,
    OpenInputDesktop, UOI_NAME,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};
use windows::core::BOOL;

use crate::util::class_name;

/// Ce qui recouvre un écran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cover {
    /// Une fenêtre agrandie (le fond n'est plus visible, sauf la barre des tâches).
    Maximized,
    /// Une fenêtre plein écran (jeu, vidéo, présentation).
    Fullscreen,
}

/// Rectangle (gauche, haut, droite, bas) en pixels physiques, bords droit et bas exclus.
pub type Bounds = (i32, i32, i32, i32);

/// Instantané de l'activité.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    /// Écrans recouverts (handle `HMONITOR`, ce qui les recouvre — le plus fort).
    pub covered: Vec<(isize, Cover)>,
    /// Zone de travail (sans la barre des tâches) de chaque écran, par handle `HMONITOR`.
    pub work_areas: Vec<(isize, Bounds)>,
    /// Fenêtres opaques visibles, telles que dessinées (sans leur ombre).
    pub windows: Vec<Bounds>,
    /// Session verrouillée (écran de connexion affiché).
    pub locked: bool,
    /// PC sur batterie (toujours faux sur un PC fixe).
    pub on_battery: bool,
}

impl Activity {
    /// Ce qui recouvre l'écran `monitor` (handle `HMONITOR`).
    pub fn cover_of(&self, monitor: isize) -> Option<Cover> {
        self.covered
            .iter()
            .filter(|(m, _)| *m == monitor)
            .map(|(_, c)| *c)
            .max()
    }

    /// Un écran au moins est en plein écran.
    pub fn any_fullscreen(&self) -> bool {
        self.covered.iter().any(|(_, c)| *c == Cover::Fullscreen)
    }
}

/// Classes du bureau lui-même (jamais considérées comme recouvrantes).
const SHELL_CLASSES: [&str; 5] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
];

/// Si non nul : seules les fenêtres de ce processus comptent (essais automatiques).
static ONLY_PROCESS: AtomicU32 = AtomicU32::new(0);

/// Ne tient compte que des fenêtres du processus `pid`. Sert à tester pause et reprise
/// avec des fenêtres témoins, sans toucher à celles de l'utilisateur.
pub fn watch_only_process(pid: u32) {
    ONLY_PROCESS.store(pid, Ordering::Relaxed);
}

struct Scan {
    foreground: HWND,
    covered: Vec<(isize, Cover)>,
    windows: Vec<Bounds>,
}

/// Observe les fenêtres, la session et l'alimentation.
pub fn sample() -> Activity {
    let mut scan = Scan {
        // SAFETY: appel sans paramètre.
        foreground: unsafe { GetForegroundWindow() },
        covered: Vec::new(),
        windows: Vec::new(),
    };

    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` est l'adresse de `scan`, vivante pendant l'appel synchrone à
        // EnumWindows, et seul ce callback y accède.
        let scan = unsafe { &mut *(data.0 as *mut Scan) };
        let seen = cover_of_window(hwnd, hwnd == scan.foreground);
        scan.covered.extend(seen.cover);
        scan.windows.extend(seen.opaque);
        BOOL(1)
    }

    // SAFETY: callback conforme à WNDENUMPROC ; `scan` survit à l'appel.
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut scan as isize)) };

    // Jeu en plein écran exclusif : Windows le signale directement.
    // SAFETY: appel sans pointeur d'entrée.
    if let Ok(state) = unsafe { SHQueryUserNotificationState() }
        && state == QUNS_RUNNING_D3D_FULL_SCREEN
        && !scan.foreground.is_invalid()
    {
        // SAFETY: HWND quelconque ; NULL si hors de tout écran.
        let monitor = unsafe { MonitorFromWindow(scan.foreground, MONITOR_DEFAULTTONULL) };
        if !monitor.is_invalid() {
            scan.covered.push((monitor.0 as isize, Cover::Fullscreen));
        }
    }

    Activity {
        covered: scan.covered,
        work_areas: work_areas(),
        windows: scan.windows,
        locked: is_locked(),
        on_battery: on_battery(),
    }
}

/// Zone de travail de chaque écran.
fn work_areas() -> Vec<(isize, Bounds)> {
    unsafe extern "system" fn visit(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` est l'adresse de `areas`, vivant pendant l'appel synchrone à
        // EnumDisplayMonitors, et seul ce callback y accède.
        let areas = unsafe { &mut *(data.0 as *mut Vec<(isize, Bounds)>) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: écran fourni par l'énumération, structure de sortie à la taille annoncée.
        if unsafe { GetMonitorInfoW(monitor, &raw mut info) }.as_bool() {
            areas.push((monitor.0 as isize, bounds(info.rcWork)));
        }
        BOOL(1)
    }

    let mut areas: Vec<(isize, Bounds)> = Vec::new();
    // SAFETY: callback conforme à MONITORENUMPROC ; `areas` survit à l'appel.
    let _ =
        unsafe { EnumDisplayMonitors(None, None, Some(visit), LPARAM(&raw mut areas as isize)) };
    areas
}

fn bounds(r: RECT) -> Bounds {
    (r.left, r.top, r.right, r.bottom)
}

/// Ce qu'une fenêtre de premier niveau cache.
#[derive(Debug, Default)]
struct Seen {
    /// Écran qu'elle recouvre à elle seule.
    cover: Option<(isize, Cover)>,
    /// Sa surface, si elle est opaque.
    opaque: Option<Bounds>,
}

fn cover_of_window(hwnd: HWND, foreground: bool) -> Seen {
    let nothing = Seen::default();
    // SAFETY: fonctions de lecture sur un HWND fourni par EnumWindows (au pire invalide
    // entre-temps : elles renvoient alors faux / zéro).
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return nothing;
        }
        let only = ONLY_PROCESS.load(Ordering::Relaxed);
        if only != 0 {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
            if pid != only {
                return nothing;
            }
        }
        let mut cloaked = 0u32;
        let cloaked_ok = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        if cloaked_ok.is_ok() && cloaked != 0 {
            return nothing; // fenêtre d'un autre bureau virtuel, appli UWP suspendue…
        }
        #[allow(clippy::cast_sign_loss)] // drapeaux de bits
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        // Calques transparents (surimpressions NVIDIA, Discord…) : ils couvrent tout l'écran
        // sans rien cacher. Une fenêtre en couches n'est retenue qu'au premier plan.
        if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) != 0
            || (ex & WS_EX_LAYERED.0 != 0 && !foreground)
        {
            return nothing;
        }
        let class = class_name(hwnd);
        if SHELL_CLASSES.contains(&class.as_str()) {
            return nothing;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        if monitor.is_invalid() {
            return nothing;
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &raw mut info).as_bool() {
            return nothing;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &raw mut rect).is_err() {
            return nothing;
        }
        // Une fenêtre en couches peut être translucide, une fenêtre découpée (région) ne
        // couvre pas son rectangle : elles ne comptent pas dans la surface cachée.
        let mut region = RECT::default();
        let shaped = GetWindowRgnBox(hwnd, &raw mut region) != RGN_ERROR;
        // GetWindowRect inclut l'ombre ; DWM donne le cadre dessiné.
        let opaque = (ex & WS_EX_LAYERED.0 == 0 && !shaped).then(|| {
            let mut frame = RECT::default();
            let ok = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut frame).cast(),
                size_of::<RECT>() as u32,
            );
            bounds(if ok.is_ok() { frame } else { rect })
        });
        let m = info.rcMonitor;
        let cover = if rect.left <= m.left
            && rect.top <= m.top
            && rect.right >= m.right
            && rect.bottom >= m.bottom
        {
            Some((monitor.0 as isize, Cover::Fullscreen))
        } else if IsZoomed(hwnd).as_bool() {
            Some((monitor.0 as isize, Cover::Maximized))
        } else {
            None
        };
        Seen { cover, opaque }
    }
}

/// Session verrouillée : le bureau qui reçoit les saisies n'est plus « Default ».
fn is_locked() -> bool {
    // 0x0001 = DESKTOP_READOBJECTS.
    // SAFETY: ouverture en lecture ; le handle est refermé avant de quitter le bloc.
    unsafe {
        let Ok(desktop) = OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(0x0001),
        ) else {
            // Accès refusé : le bureau sécurisé (Winlogon) est affiché.
            return true;
        };
        let mut name = [0u16; 64];
        let mut needed = 0u32;
        let ok = GetUserObjectInformationW(
            windows::Win32::Foundation::HANDLE(desktop.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            (name.len() * 2) as u32,
            Some(&raw mut needed),
        );
        let _ = CloseDesktop(desktop);
        if ok.is_err() {
            return false;
        }
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        !String::from_utf16_lossy(&name[..len]).eq_ignore_ascii_case("Default")
    }
}

fn on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: structure de sortie valide.
    if unsafe { GetSystemPowerStatus(&raw mut status) }.is_err() {
        return false;
    }
    // 0 = sur batterie, 1 = secteur, 255 = inconnu.
    status.ACLineStatus == 0
}

/// Temps CPU total (utilisateur + noyau) du processus courant, et sa mémoire privée.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProcessUsage {
    /// Temps CPU cumulé, en unités de 100 ns.
    pub cpu_100ns: u64,
    /// Mémoire privée (octets).
    pub private_bytes: u64,
}

pub fn process_usage() -> ProcessUsage {
    let ft = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    let (mut c, mut e, mut k, mut u) = Default::default();
    let mut mem = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: pseudo-handle du processus courant (sans fermeture) et structures de sortie
    // valides dont la taille est annoncée.
    unsafe {
        let process = GetCurrentProcess();
        let _ = GetProcessTimes(process, &raw mut c, &raw mut e, &raw mut k, &raw mut u);
        let _ = K32GetProcessMemoryInfo(process, &raw mut mem, mem.cb);
    }
    ProcessUsage {
        cpu_100ns: ft(k) + ft(u),
        private_bytes: mem.PagefileUsage as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_priority() {
        let a = Activity {
            covered: vec![
                (1, Cover::Maximized),
                (1, Cover::Fullscreen),
                (2, Cover::Maximized),
            ],
            ..Activity::default()
        };
        assert_eq!(a.cover_of(1), Some(Cover::Fullscreen));
        assert_eq!(a.cover_of(2), Some(Cover::Maximized));
        assert_eq!(a.cover_of(3), None);
        assert!(a.any_fullscreen());
    }

    #[test]
    fn sample_runs() {
        // Intégration légère : pas d'assertion sur l'état du PC, juste l'affichage.
        let a = sample();
        let monitors = crate::monitors::enumerate().unwrap();
        for m in &monitors {
            println!(
                "{} ({}) : {:?}",
                m.name,
                m.device_name,
                a.cover_of(m.handle)
            );
        }
        assert_eq!(a.work_areas.len(), monitors.len());
        println!(
            "{} fenêtres opaques, zones {:?}",
            a.windows.len(),
            a.work_areas
        );
        println!("verrouillé={} batterie={}", a.locked, a.on_battery);
        let u = process_usage();
        // Le temps CPU est compté par pas de 15,6 ms : il peut encore valoir 0 ici.
        assert!(u.private_bytes > 0);
    }
}
