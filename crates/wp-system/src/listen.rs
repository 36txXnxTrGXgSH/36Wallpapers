//! Écoute du son du PC pour les scènes qui réagissent à la musique.
//!
//! Un seul fil d'écoute pour toutes les scènes. Il ne tourne que si une scène visible
//! demande le son : deux secondes sans demande et la capture se ferme. Rien n'est
//! enregistré : seuls 64 niveaux et le battement en sortent.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use wp_ffi::audio::LoopbackCapture;
use wp_ffi::com::ComGuard;
use wp_scene::sound::{Analyzer, SoundState};

/// Sans demande pendant ce temps, l'écoute s'arrête.
const IDLE: Duration = Duration::from_secs(2);
/// Rythme d'analyse.
const TICK: Duration = Duration::from_millis(12);
/// Silence complet : la sortie par défaut a peut-être changé (casque branché…).
const REOPEN: Duration = Duration::from_secs(8);

#[derive(Debug)]
struct Shared {
    start: Instant,
    /// Dernière demande (ms depuis `start`).
    asked: AtomicU64,
    stop: AtomicBool,
    state: Mutex<SoundState>,
}

impl Shared {
    fn now(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn wanted(&self) -> bool {
        self.now() - self.asked.load(Ordering::Relaxed).min(self.now())
            < u64::try_from(IDLE.as_millis()).unwrap_or(2000)
    }

    fn set(&self, state: SoundState) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = state;
    }
}

/// Le son du PC, analysé. S'arrête à sa destruction.
#[derive(Debug)]
pub struct Listener {
    shared: Arc<Shared>,
    thread: OnceLock<Option<JoinHandle<()>>>,
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            shared: Arc::new(Shared {
                start: Instant::now(),
                asked: AtomicU64::new(0),
                stop: AtomicBool::new(false),
                state: Mutex::new(SoundState::default()),
            }),
            thread: OnceLock::new(),
        }
    }
}

impl Listener {
    /// État du son maintenant. Le premier appel démarre l'écoute.
    pub fn state(&self) -> SoundState {
        let was_idle = !self.shared.wanted();
        self.shared
            .asked
            .store(self.shared.now(), Ordering::Relaxed);
        let thread = self.thread.get_or_init(|| {
            let shared = Arc::clone(&self.shared);
            std::thread::Builder::new()
                .name("ecoute".into())
                .spawn(move || listen(&shared))
                .map_err(|err| tracing::warn!(%err, "écoute du son impossible"))
                .ok()
        });
        if was_idle && let Some(thread) = thread {
            thread.thread().unpark();
        }
        *self
            .shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(Some(thread)) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

fn listen(shared: &Shared) {
    let _com = match ComGuard::init_mta() {
        Ok(guard) => guard,
        Err(err) => {
            tracing::warn!(%err, "écoute du son impossible");
            return;
        }
    };
    while !shared.stop.load(Ordering::Relaxed) {
        if !shared.wanted() {
            shared.set(SoundState::default());
            std::thread::park();
            continue;
        }
        let opened = LoopbackCapture::open_default().and_then(|c| c.start().map(|()| c));
        match opened {
            Ok(capture) => run(shared, capture),
            Err(err) => {
                // Aucune sortie audio branchée : on réessaie sans insister.
                tracing::debug!(%err, "aucune sortie audio à écouter");
                std::thread::park_timeout(Duration::from_secs(3));
            }
        }
    }
}

/// Écoute jusqu'à ce que plus personne ne demande, ou que la sortie disparaisse.
fn run(shared: &Shared, mut capture: LoopbackCapture) {
    tracing::debug!(hz = capture.sample_rate(), "écoute du son démarrée");
    let mut analyzer = Analyzer::new(capture.sample_rate());
    let channels = capture.channels();
    let mut samples = Vec::new();
    let mut last = Instant::now();
    let mut heard = Instant::now();
    while shared.wanted() && !shared.stop.load(Ordering::Relaxed) {
        std::thread::sleep(TICK);
        samples.clear();
        let frames = match capture.read(&mut samples) {
            Ok(frames) => frames,
            Err(err) => {
                tracing::debug!(%err, "sortie audio perdue");
                return;
            }
        };
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        if frames > 0 {
            analyzer.push(&samples, channels);
            heard = Instant::now();
        } else if heard.elapsed() > Duration::from_millis(60) {
            // Windows n'envoie rien quand aucun programme ne joue.
            analyzer.push_silence(dt);
        }
        shared.set(*analyzer.analyze(dt));
        if heard.elapsed() > REOPEN {
            return;
        }
    }
    tracing::debug!("écoute du son arrêtée");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Démarre, s'arrête vite, et ne plante pas sans sortie audio (PC de test).
    #[test]
    fn starts_and_stops() {
        let listener = Listener::default();
        let first = listener.state();
        assert!(!first.playing);
        let started = Instant::now();
        drop(listener);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn unused_listener_costs_nothing() {
        let listener = Listener::default();
        assert!(listener.thread.get().is_none());
    }
}
