//! Tâches longues en arrière-plan (export, pack, moments forts, sauvegarde) : la fenêtre
//! reste fluide, affiche l'avancement et peut annuler.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};

use eframe::egui;
use wp_core::highlights::Highlight;
use wp_core::pack::ImportedPack;

/// Résultat d'une tâche.
#[derive(Debug)]
pub enum Outcome {
    Exported {
        path: PathBuf,
        seconds: f64,
    },
    Packed(PathBuf),
    /// Média créé, à ajouter à la bibliothèque (séquence d'images).
    Imported(PathBuf),
    PackImported(Box<ImportedPack>),
    Highlights {
        id: i64,
        list: Vec<Highlight>,
    },
    BackedUp(PathBuf),
    /// Pistes audio vérifiées (identifiant, présence).
    AudioChecked(Vec<(i64, bool)>),
    /// Annulée par l'utilisateur.
    Cancelled,
    Failed(String),
}

/// Une tâche en cours.
#[derive(Debug)]
pub struct Job {
    pub label: String,
    /// Avancement en millièmes.
    pub progress: Arc<AtomicU32>,
    pub cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Outcome>,
}

impl Job {
    /// Lance `work` sur un thread ; la fenêtre est repeinte à la fin.
    pub fn spawn(
        label: String,
        ctx: &egui::Context,
        work: impl FnOnce(&AtomicU32, &AtomicBool) -> Outcome + Send + 'static,
    ) -> Self {
        let progress = Arc::new(AtomicU32::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        {
            let (progress, cancel, ctx) = (Arc::clone(&progress), Arc::clone(&cancel), ctx.clone());
            let spawned = std::thread::Builder::new()
                .name("tache".into())
                .spawn(move || {
                    let outcome = work(&progress, &cancel);
                    let _ = tx.send(outcome);
                    ctx.request_repaint();
                });
            if let Err(err) = spawned {
                tracing::error!(%err, "tâche non lancée");
            }
        }
        Self {
            label,
            progress,
            cancel,
            rx,
        }
    }

    /// Résultat, si la tâche est terminée.
    pub fn poll(&self) -> Option<Outcome> {
        match self.rx.try_recv() {
            Ok(outcome) => Some(outcome),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Outcome::Failed("tâche interrompue".into()))
            }
        }
    }

    /// Avancement (0..1).
    pub fn fraction(&self) -> f32 {
        #[allow(clippy::cast_precision_loss)]
        let f = self.progress.load(Ordering::Relaxed) as f32 / 1000.0;
        f.clamp(0.0, 1.0)
    }
}
