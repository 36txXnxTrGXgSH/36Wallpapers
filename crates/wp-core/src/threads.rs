//! Arrêt borné des threads de travail.
//!
//! Un thread bloqué dans un appel natif (présentation GPU, décodage matériel, son) ne
//! doit jamais geler l'appli : on l'attend un temps limité, puis on l'abandonne.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Délai laissé à un thread pour s'arrêter avant d'être abandonné.
pub const STOP_TIMEOUT: Duration = Duration::from_secs(3);

/// Nombre de threads abandonnés depuis le lancement (voir [`abandoned_count`]).
static ABANDONED: AtomicUsize = AtomicUsize::new(0);

/// Threads abandonnés depuis le lancement : s'il augmente, une ressource partagée (le
/// contexte GPU par exemple) peut être restée verrouillée par le thread bloqué.
pub fn abandoned_count() -> usize {
    ABANDONED.load(Ordering::Relaxed)
}

/// Issue de l'attente d'un thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joined {
    /// Terminé normalement.
    Done,
    /// Terminé par une panique.
    Panicked,
    /// Toujours en cours après le délai : abandonné (il finira seul, ou jamais).
    Abandoned,
}

/// Attend la fin de `thread` au plus `timeout`. Au-delà, le thread est détaché.
pub fn join_within(thread: JoinHandle<()>, timeout: Duration) -> Joined {
    let deadline = Instant::now() + timeout;
    while !thread.is_finished() {
        if Instant::now() >= deadline {
            ABANDONED.fetch_add(1, Ordering::Relaxed);
            return Joined::Abandoned;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    if thread.join().is_ok() {
        Joined::Done
    } else {
        Joined::Panicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn finished_thread_is_joined() {
        let t = std::thread::spawn(|| {});
        assert_eq!(join_within(t, Duration::from_secs(1)), Joined::Done);
    }

    #[test]
    fn stuck_thread_is_abandoned_in_time() {
        let release = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&release);
        let t = std::thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let start = Instant::now();
        let before = abandoned_count();
        assert_eq!(
            join_within(t, Duration::from_millis(100)),
            Joined::Abandoned
        );
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(abandoned_count() > before);
        release.store(true, Ordering::Relaxed);
    }

    #[test]
    #[allow(clippy::panic)]
    fn panic_is_reported() {
        let t = std::thread::spawn(|| panic!("essai"));
        assert_eq!(join_within(t, Duration::from_secs(1)), Joined::Panicked);
    }
}
