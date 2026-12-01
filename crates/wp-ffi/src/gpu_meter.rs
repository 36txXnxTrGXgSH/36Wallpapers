//! Charge de la carte graphique due à **ce** processus, comme le Gestionnaire des
//! tâches : compteurs de performance Windows « GPU Engine » (utilisation 3D, vidéo…)
//! et « GPU Process Memory » (mémoire dédiée), filtrés sur notre identifiant.

use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW,
    PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::core::{HSTRING, PCWSTR};

/// Mesure de la charge GPU du processus (deux relevés espacés sont nécessaires).
#[derive(Debug)]
pub struct GpuMeter {
    query: PDH_HQUERY,
    engines: PDH_HCOUNTER,
    memory: PDH_HCOUNTER,
}

// SAFETY: la requête PDH n'est utilisée que par le thread qui possède le compteur.
unsafe impl Send for GpuMeter {}

/// Relevé.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GpuUsage {
    /// Utilisation du moteur le plus chargé (3D, décodage vidéo, copie…), en %.
    pub percent: f32,
    /// Mémoire graphique dédiée (octets).
    pub dedicated_bytes: u64,
}

impl GpuMeter {
    /// Ouvre la mesure pour le processus courant. `None` si les compteurs manquent.
    pub fn open() -> Option<Self> {
        let pid = std::process::id();
        let engines = HSTRING::from(format!(r"\GPU Engine(pid_{pid}_*)\Utilization Percentage"));
        let memory = HSTRING::from(format!(r"\GPU Process Memory(pid_{pid}_*)\Dedicated Usage"));
        // SAFETY: requête et compteurs PDH créés ici, fermés par Drop ; chemins valides le
        // temps des appels.
        unsafe {
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &raw mut query) != 0 {
                return None;
            }
            let mut engines_counter = PDH_HCOUNTER::default();
            let mut memory_counter = PDH_HCOUNTER::default();
            if PdhAddEnglishCounterW(query, &engines, 0, &raw mut engines_counter) != 0
                || PdhAddEnglishCounterW(query, &memory, 0, &raw mut memory_counter) != 0
            {
                let _ = PdhCloseQuery(query);
                return None;
            }
            let _ = PdhCollectQueryData(query);
            Some(Self {
                query,
                engines: engines_counter,
                memory: memory_counter,
            })
        }
    }

    /// Relevé depuis l'appel précédent.
    pub fn sample(&mut self) -> GpuUsage {
        // SAFETY: requête ouverte ; les tableaux sont dimensionnés par un premier appel
        // (taille en octets), puis lus dans la limite renvoyée.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return GpuUsage::default();
            }
            let engines = read_array(self.engines);
            // Plusieurs moteurs (3D, VideoDecode, Copy…) : le plus chargé, comme le
            // Gestionnaire des tâches.
            let mut by_engine: std::collections::HashMap<String, f64> =
                std::collections::HashMap::new();
            for (name, value) in &engines {
                let engine = name.split("engtype_").nth(1).unwrap_or(name).to_owned();
                *by_engine.entry(engine).or_default() += value;
            }
            let percent = by_engine.values().copied().fold(0.0, f64::max);
            let memory: f64 = read_array(self.memory).iter().map(|(_, v)| v).sum();
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            GpuUsage {
                percent: percent.clamp(0.0, 100.0) as f32,
                dedicated_bytes: memory.max(0.0) as u64,
            }
        }
    }
}

/// Valeurs d'un compteur à joker (nom de l'instance, valeur).
///
/// # Safety
/// `counter` doit appartenir à une requête ouverte et relevée.
unsafe fn read_array(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
    let mut bytes = 0u32;
    let mut count = 0u32;
    // SAFETY: premier appel sans tampon pour connaître la taille (garanti par l'appelant).
    unsafe {
        let _ = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &raw mut bytes,
            &raw mut count,
            None,
        );
    }
    if bytes == 0 {
        return Vec::new();
    }
    let items = (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
    let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); items + 1];
    // SAFETY: tampon d'au moins `bytes` octets, aligné pour le type des éléments.
    let status = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &raw mut bytes,
            &raw mut count,
            Some(buffer.as_mut_ptr()),
        )
    };
    if status != 0 {
        return Vec::new();
    }
    buffer
        .iter()
        .take(count as usize)
        .map(|item| {
            // SAFETY: nom écrit par PDH dans le tampon, terminé par un zéro ; valeur
            // formatée en double (PDH_FMT_DOUBLE).
            unsafe {
                let name = item.szName.to_string().unwrap_or_default();
                (name, item.FmtValue.Anonymous.doubleValue)
            }
        })
        .collect()
}

impl Drop for GpuMeter {
    fn drop(&mut self) {
        // SAFETY: requête ouverte par `open`, fermée une seule fois.
        let _ = unsafe { PdhCloseQuery(self.query) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_without_error() {
        // Ce processus n'utilise pas le GPU : 0 % attendu, mais la mesure doit aboutir.
        let Some(mut meter) = GpuMeter::open() else {
            eprintln!("compteurs GPU indisponibles");
            return;
        };
        std::thread::sleep(std::time::Duration::from_millis(200));
        let usage = meter.sample();
        println!("{usage:?}");
        assert!(usage.percent >= 0.0 && usage.percent <= 100.0);
    }
}
