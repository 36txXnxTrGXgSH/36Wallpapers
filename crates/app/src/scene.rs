//! Boucle d'affichage d'une scène (`.36scene`) sur un écran.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime};

use wp_ffi::desktop::WallpaperWindow;
use wp_ffi::input::{self, Presses};
use wp_ffi::monitors::PixelRect;
use wp_ffi::time::LocalTime;
use wp_render::GpuContext;
use wp_render::scene::{SceneRenderer, SceneSpan};
use wp_scene::Bundle;
use wp_scene::scene::MAX_KEYS;
use wp_scene::stage::{Inputs, Stage};
use wp_system::listen::Listener;

use crate::session::{FrameStats, OutputControl, PAUSE_NAP, RenderOptions};

/// Rythme auquel on regarde si l'éditeur a enregistré la scène.
const WATCH: Duration = Duration::from_millis(400);

/// Ce qu'il faut pour afficher une scène sur un écran.
#[derive(Debug)]
pub struct SceneView {
    pub bundle: Bundle,
    pub path: std::path::PathBuf,
    pub listener: Arc<Listener>,
    /// Surface suivie par la souris : l'écran, ou tout le panorama.
    pub area: PixelRect,
    pub span: Option<SceneSpan>,
}

/// Attend la prochaine image ; la cadence peut changer en route (qualité automatique).
#[derive(Debug)]
struct Beat(Instant);

impl Beat {
    fn wait(&mut self, fps: u32) {
        self.0 += Duration::from_secs_f64(1.0 / f64::from(fps.max(1)));
        let now = Instant::now();
        if self.0 > now {
            std::thread::sleep(self.0 - now);
        } else {
            self.0 = now;
        }
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn local_hour() -> f32 {
    let t = LocalTime::now();
    f32::from(t.hour) + f32::from(t.minute) / 60.0
}

pub fn scene_loop(
    gpu: &Arc<GpuContext>,
    window: Arc<WallpaperWindow>,
    control: &OutputControl,
    name: &str,
    view: SceneView,
    options: RenderOptions,
) {
    let size = window.size();
    let SceneView {
        mut bundle,
        path,
        listener,
        area,
        span,
    } = view;
    let mut renderer = match SceneRenderer::new(Arc::clone(gpu), window, size, span) {
        Ok(r) => r,
        Err(err) => {
            tracing::error!(écran = name, %err, "initialisation du rendu de scène impossible");
            return;
        }
    };
    if let Err(err) = renderer.load(&bundle, true) {
        tracing::error!(écran = name, %err, "scène impossible à afficher");
        return;
    }
    tracing::info!(
        écran = name,
        effets = bundle.scene.layers.len(),
        panorama = span.is_some(),
        "scène démarrée"
    );

    let mut stage = Stage::fading_in();
    let mut stats = FrameStats::new(name);
    let mut beat = Beat(Instant::now());
    let mut presses = Presses::default();
    let mut version = modified(&path);
    let mut last_watch = Instant::now();
    let mut last_frame = Instant::now();
    let mut was_paused = false;
    // Délai entre la reprise et la première image redessinée.
    let mut resumed_at: Option<Instant> = None;
    while !control.stop.load(Ordering::Relaxed) {
        if control.resting.load(Ordering::Relaxed) && renderer.is_loaded() {
            // Jeu, session verrouillée : la mémoire graphique est rendue, l'image reste.
            renderer.release();
            tracing::debug!(écran = name, "scène au repos");
        }
        if control.paused.load(Ordering::Relaxed) || control.resting.load(Ordering::Relaxed) {
            was_paused = true;
            std::thread::park_timeout(PAUSE_NAP);
            continue;
        }
        if was_paused {
            resumed_at = Some(Instant::now());
        }
        if last_watch.elapsed() >= WATCH || !renderer.is_loaded() {
            last_watch = Instant::now();
            let now = modified(&path);
            // Fichier absent : supprimé pendant l'affichage, on garde la scène en mémoire.
            if now.is_some() && now != version {
                match Bundle::load(&path) {
                    Ok(new) => {
                        version = now;
                        let images = new.picture != bundle.picture || new.areas != bundle.areas;
                        bundle = new;
                        tracing::debug!(écran = name, images, "scène rechargée");
                        if renderer.is_loaded()
                            && let Err(err) = renderer.load(&bundle, images)
                        {
                            tracing::warn!(écran = name, %err, "scène modifiée refusée");
                        }
                    }
                    // Écriture en cours ou fichier abîmé : l'ancienne scène reste.
                    Err(err) => tracing::debug!(écran = name, %err, "scène illisible"),
                }
            }
            if !renderer.is_loaded()
                && let Err(err) = renderer.load(&bundle, true)
            {
                tracing::error!(écran = name, %err, "scène impossible à rouvrir");
                return;
            }
        }
        if was_paused {
            was_paused = false;
            stage.resumed();
            presses = Presses::default();
            last_frame = Instant::now();
            beat = Beat(Instant::now());
        }

        let dt = last_frame.elapsed().as_secs_f32();
        last_frame = Instant::now();
        let scene = &bundle.scene;
        let mut inputs = Inputs {
            dt,
            hour: local_hour(),
            ..Inputs::default()
        };
        if scene.needs_sound() {
            inputs.sound = listener.state();
        }
        if scene.needs_mouse() {
            inputs.mouse = input::cursor_in(area);
            if presses.clicked() {
                inputs.clicks.extend(inputs.mouse);
            }
        }
        for (hit, pressed) in inputs
            .keys
            .iter_mut()
            .take(MAX_KEYS)
            .zip(presses.pressed(scene.watched_keys()))
        {
            *hit = pressed;
        }
        stage.advance(scene, &inputs);

        control.drawing.store(true, Ordering::Relaxed);
        let drawn = renderer.render(&stage, dt, options.max_fps);
        control.drawing.store(false, Ordering::Relaxed);
        match drawn {
            Ok(false) => {}
            Ok(true) => {
                let (tier, scale) = renderer.quality();
                tracing::info!(
                    écran = name,
                    palier = tier,
                    définition = scale,
                    "qualité adaptée"
                );
            }
            Err(err) => {
                tracing::warn!(écran = name, %err, "rendu interrompu");
                return;
            }
        }
        if let Some(since) = resumed_at.take() {
            tracing::debug!(
                écran = name,
                ms = since.elapsed().as_millis(),
                "première image après reprise"
            );
        }
        stats.frame_presented();
        control.frames.fetch_add(1, Ordering::Relaxed);
        beat.wait(renderer.fps(options.max_fps));
    }
}
