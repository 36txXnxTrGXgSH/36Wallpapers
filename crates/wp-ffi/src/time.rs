//! Heure locale (noms de fichiers, dates de sauvegarde), lue auprès de Windows : pas
//! besoin d'une bibliothèque de dates pour ce seul usage.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

/// Date et heure locales.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

impl LocalTime {
    /// Maintenant.
    pub fn now() -> Self {
        // SAFETY: fonction sans paramètre, renvoie une structure par valeur.
        let t = unsafe { GetLocalTime() };
        Self {
            year: t.wYear,
            month: t.wMonth,
            day: t.wDay,
            hour: t.wHour,
            minute: t.wMinute,
            second: t.wSecond,
        }
    }

    /// Instant `time` (date d'un fichier…) en heure locale.
    pub fn from_system_time(time: std::time::SystemTime) -> Option<Self> {
        // FILETIME : intervalles de 100 ns depuis le 1er janvier 1601 (UTC).
        let since_unix = time.duration_since(std::time::UNIX_EPOCH).ok()?;
        let ticks = u64::try_from(since_unix.as_nanos() / 100).ok()? + 116_444_736_000_000_000;
        let ft = FILETIME {
            dwLowDateTime: (ticks & 0xFFFF_FFFF) as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let mut utc = SYSTEMTIME::default();
        let mut local = SYSTEMTIME::default();
        // SAFETY: structures d'entrée et de sortie valides ; fuseau courant (None).
        unsafe {
            FileTimeToSystemTime(&raw const ft, &raw mut utc).ok()?;
            SystemTimeToTzSpecificLocalTime(None, &raw const utc, &raw mut local).ok()?;
        }
        Some(Self {
            year: local.wYear,
            month: local.wMonth,
            day: local.wDay,
            hour: local.wHour,
            minute: local.wMinute,
            second: local.wSecond,
        })
    }

    /// `2026-12-01_18-42-05` (noms de fichiers).
    pub fn file_stamp(self) -> String {
        format!(
            "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `2026-12-01 18:42:05` (affichage).
    pub fn display(self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        let t = LocalTime {
            year: 2026,
            month: 12,
            day: 1,
            hour: 8,
            minute: 5,
            second: 9,
        };
        assert_eq!(t.file_stamp(), "2026-12-01_08-05-09");
        assert_eq!(t.display(), "2026-12-01 08:05:09");
        assert!(LocalTime::now().year >= 2024);
    }
}
