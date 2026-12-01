//! Énumération des écrans connectés.

use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW,
};
use windows::core::{BOOL, PCWSTR};

use crate::{FfiError, Result};

/// Rectangle en pixels physiques, coordonnées du bureau virtuel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl PixelRect {
    fn from_rect(r: RECT) -> Self {
        Self {
            x: r.left,
            y: r.top,
            width: u32::try_from(r.right - r.left).unwrap_or(0),
            height: u32::try_from(r.bottom - r.top).unwrap_or(0),
        }
    }
}

/// Un écran tel que vu par Windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    /// Nom système, ex. `\\.\DISPLAY1`. Stable tant que l'écran reste branché.
    pub device_name: String,
    /// Zone complète de l'écran (pas la zone de travail : le fond passe sous la barre des tâches).
    pub rect: PixelRect,
    pub primary: bool,
    /// Handle `HMONITOR` (valide tant que l'écran reste branché), pour la capture.
    pub handle: isize,
    /// Code matériel de l'écran (ex. `ABC1234`), vide si inconnu.
    pub model: String,
    /// Nom commercial lu dans l'EDID (ex. `ECRAN34UW`), sinon le code matériel.
    pub name: String,
}

impl Monitor {
    /// Identifiant stable d'un écran : modèle + définition. Contrairement à `DISPLAYxx`,
    /// il survit aux débranchements et aux redémarrages. Deux écrans identiques à la même
    /// définition partagent la même clé (et donc le même réglage).
    pub fn key(&self) -> String {
        format!("{}:{}x{}", self.model, self.rect.width, self.rect.height)
    }
}

/// Code matériel et nom commercial de l'écran rattaché à `device` (`\\.\DISPLAYn`).
fn identify(device: &[u16]) -> (String, String) {
    let mut dd = DISPLAY_DEVICEW {
        cb: size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    // 1 = EDD_GET_DEVICE_INTERFACE_NAME : DeviceID devient le chemin d'interface
    // `\\?\DISPLAY#ABC1234#5&1a2b3c4d&0&UID1000#{...}`.
    // SAFETY: `device` est terminé par un zéro (copie de szDevice) et `dd.cb` est renseigné.
    let ok = unsafe { EnumDisplayDevicesW(PCWSTR(device.as_ptr()), 0, &raw mut dd, 1) };
    if !ok.as_bool() {
        return (String::new(), String::new());
    }
    let len = dd
        .DeviceID
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(dd.DeviceID.len());
    let interface = String::from_utf16_lossy(&dd.DeviceID[..len]);
    let parts: Vec<&str> = interface.split('#').collect();
    let (Some(model), Some(instance)) = (parts.get(1), parts.get(2)) else {
        return (String::new(), String::new());
    };
    let name = edid_name(model, instance).unwrap_or_else(|| (*model).to_owned());
    ((*model).to_owned(), name)
}

/// Nom commercial (descripteur 0xFC de l'EDID), lu dans le registre.
fn edid_name(model: &str, instance: &str) -> Option<String> {
    let key = windows_registry::LOCAL_MACHINE
        .open(format!(
            r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{model}\{instance}\Device Parameters"
        ))
        .ok()?;
    parse_edid_name(&key.get_value("EDID").ok()?)
}

/// Extrait le nom du moniteur d'un bloc EDID (descripteurs de 18 octets à partir de 54).
fn parse_edid_name(edid: &[u8]) -> Option<String> {
    (0..4)
        .find_map(|i| {
            let d = edid.get(54 + i * 18..72 + i * 18)?;
            (d[..3] == [0, 0, 0] && d[3] == 0xFC).then(|| {
                let text: String = d[5..]
                    .iter()
                    .take_while(|&&b| b != 0x0A && b != 0)
                    .map(|&b| char::from(b))
                    .collect();
                text.trim().to_owned()
            })
        })
        .filter(|n| !n.is_empty())
}

/// Liste les écrans actifs, dans l'ordre renvoyé par Windows.
pub fn enumerate() -> Result<Vec<Monitor>> {
    let mut list: Vec<Monitor> = Vec::new();

    unsafe extern "system" fn callback(hmon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` est l'adresse de `list`, vivante pendant tout l'appel synchrone
        // à EnumDisplayMonitors, et seul ce callback y accède.
        let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: MONITORINFOEXW commence par MONITORINFO et cbSize annonce la taille étendue,
        // ce que GetMonitorInfoW documente explicitement.
        let ok = unsafe { GetMonitorInfoW(hmon, (&raw mut info).cast::<MONITORINFO>()) };
        if ok.as_bool() {
            let name_len = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let (model, name) = identify(&info.szDevice[..=name_len.min(info.szDevice.len() - 1)]);
            list.push(Monitor {
                model,
                name,
                device_name: String::from_utf16_lossy(&info.szDevice[..name_len]),
                rect: PixelRect::from_rect(info.monitorInfo.rcMonitor),
                primary: info.monitorInfo.dwFlags & 1 != 0, // MONITORINFOF_PRIMARY
                handle: hmon.0 as isize,
            });
        }
        BOOL(1) // continuer l'énumération
    }

    // SAFETY: le callback respecte la signature MONITORENUMPROC et `list` survit à l'appel.
    let ok =
        unsafe { EnumDisplayMonitors(None, None, Some(callback), LPARAM(&raw mut list as isize)) };
    if !ok.as_bool() {
        return Err(FfiError::Win32 {
            context: "EnumDisplayMonitors",
            source: windows::core::Error::from_win32(),
        });
    }
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixel_rect_from_rect() {
        let r = PixelRect::from_rect(RECT {
            left: 3440,
            top: 0,
            right: 4912,
            bottom: 920,
        });
        assert_eq!(
            r,
            PixelRect {
                x: 3440,
                y: 0,
                width: 1472,
                height: 920
            }
        );
    }

    #[test]
    fn pixel_rect_inverted_is_zero() {
        let r = PixelRect::from_rect(RECT {
            left: 10,
            top: 10,
            right: 0,
            bottom: 0,
        });
        assert_eq!((r.width, r.height), (0, 0));
    }

    #[test]
    fn edid_name_parsing() {
        let mut edid = vec![0u8; 128];
        edid[72..77].copy_from_slice(&[0, 0, 0, 0xFC, 0]);
        edid[77..90].copy_from_slice(b"ECRAN34UW\n   ");
        assert_eq!(parse_edid_name(&edid).as_deref(), Some("ECRAN34UW"));
        assert_eq!(parse_edid_name(&[0u8; 128]), None);
        assert_eq!(parse_edid_name(&[1, 2, 3]), None);
    }

    #[test]
    fn at_least_one_monitor() {
        // Test d'intégration léger : toute session Windows interactive a au moins un écran.
        let monitors = enumerate().unwrap();
        assert!(!monitors.is_empty());
        assert_eq!(monitors.iter().filter(|m| m.primary).count(), 1);
        for m in &monitors {
            println!("{} {} {} -> {}", m.device_name, m.model, m.name, m.key());
        }
    }
}
