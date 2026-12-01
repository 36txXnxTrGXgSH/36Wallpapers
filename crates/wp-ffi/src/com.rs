//! Initialisation COM et horloge haute précision.

use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

use crate::{FfiError, Result};

/// COM initialisé en mode multithread (MTA) sur le thread courant, libéré à la destruction.
///
/// Requis par WASAPI et Windows Graphics Capture. Les threads qui en ont besoin
/// (capture, audio) sont dédiés : on ne touche jamais au mode COM du thread principal.
#[derive(Debug)]
pub struct ComGuard {
    _not_send: std::marker::PhantomData<*const ()>,
}

impl ComGuard {
    pub fn init_mta() -> Result<Self> {
        // SAFETY: appelé sur le thread courant, apparié avec CoUninitialize dans Drop.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .map_err(|source| FfiError::Win32 {
                context: "CoInitializeEx",
                source,
            })?;
        Ok(Self {
            _not_send: std::marker::PhantomData,
        })
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        // SAFETY: CoInitializeEx a réussi sur ce même thread (le garde n'est pas Send).
        unsafe { CoUninitialize() };
    }
}

/// Instant présent en unités de 100 ns sur l'horloge QPC — la même base de temps que
/// les horodatages de Windows Graphics Capture (`SystemRelativeTime`) et de WASAPI.
pub fn qpc_now_100ns() -> i64 {
    let mut counter = 0i64;
    let mut frequency = 0i64;
    // SAFETY: pointeurs vers des entiers locaux ; ces appels ne peuvent pas échouer
    // depuis Windows XP.
    unsafe {
        let _ = QueryPerformanceCounter(&raw mut counter);
        let _ = QueryPerformanceFrequency(&raw mut frequency);
    }
    if frequency <= 0 {
        return 0;
    }
    // i128 : pas de débordement même après des mois de fonctionnement.
    i64::try_from(i128::from(counter) * 10_000_000 / i128::from(frequency)).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qpc_is_monotonic_and_in_100ns() {
        let a = qpc_now_100ns();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let b = qpc_now_100ns();
        let elapsed_ms = (b - a) / 10_000;
        assert!((15..200).contains(&elapsed_ms), "{elapsed_ms} ms");
    }
}
