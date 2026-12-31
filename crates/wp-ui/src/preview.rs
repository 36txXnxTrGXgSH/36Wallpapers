//! Aperçu animé d'une scène, calculé sur un fil à part avec le même moteur que le bureau.
//!
//! La fenêtre dépose la dernière scène voulue ; le fil dessine à 30 images par seconde tant
//! qu'on la regarde, et s'arrête tout seul sinon.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage};
use wp_render::scene::{SceneImage, trial};
use wp_render::{Backend, GpuContext};
use wp_scene::scene::MAX_KEYS;
use wp_scene::sound::SoundState;
use wp_scene::stage::{Inputs, Stage};
use wp_scene::{Bundle, Picture};
use wp_system::listen::Listener;

const FRAME: Duration = Duration::from_millis(33);
/// Sans nouvelle de la fenêtre pendant ce temps, l'aperçu s'arrête.
const AWAY: Duration = Duration::from_millis(700);

/// Ce que la fenêtre demande de montrer.
#[derive(Debug, Clone, Default)]
pub struct Order {
    pub bundle: Bundle,
    /// Change à chaque modification de la scène.
    pub version: u64,
    /// Change quand l'image ou les zones changent.
    pub images: u64,
    pub size: (u32, u32),
    pub playing: bool,
    /// Musique simulée, pour régler sans rien écouter.
    pub fake_music: bool,
    pub mouse: Option<(f32, f32)>,
}

#[derive(Debug, Default)]
struct Inbox {
    order: Option<Order>,
    seen: Option<Instant>,
    clicks: Vec<(f32, f32)>,
    keys: [bool; MAX_KEYS],
    /// Vignettes demandées : clé et scène.
    thumbs: Vec<(String, Bundle)>,
    /// Scène dont un effet sur mesure est à essayer.
    trial: Option<Bundle>,
    stop: bool,
}

#[derive(Debug, Default)]
struct Outbox {
    image: Option<Picture>,
    error: Option<String>,
    thumbs: Vec<(String, Picture)>,
    trial: Option<Result<(), String>>,
}

type Shared = Arc<(Mutex<Inbox>, Condvar, Mutex<Outbox>)>;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Aperçu en cours.
#[derive(Debug)]
pub struct ScenePreview {
    shared: Shared,
    thread: Option<JoinHandle<()>>,
}

impl ScenePreview {
    pub fn spawn(ctx: egui::Context) -> Self {
        let shared: Shared = Arc::default();
        let inner = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("apercu-scene".into())
            .spawn(move || run(&inner, &ctx))
            .map_err(|err| tracing::error!(%err, "aperçu de scène impossible"))
            .ok();
        Self { shared, thread }
    }

    /// Demande cette scène ; à appeler à chaque image de la fenêtre.
    pub fn show(&self, order: Order) {
        let mut inbox = lock(&self.shared.0);
        inbox.order = Some(order);
        inbox.seen = Some(Instant::now());
        drop(inbox);
        self.shared.1.notify_one();
    }

    pub fn close(&self) {
        lock(&self.shared.0).order = None;
        lock(&self.shared.2).image = None;
    }

    pub fn click(&self, at: (f32, f32)) {
        lock(&self.shared.0).clicks.push(at);
    }

    pub fn press(&self, key: usize) {
        if let Some(k) = lock(&self.shared.0).keys.get_mut(key) {
            *k = true;
        }
    }

    pub fn request_thumb(&self, key: &str, bundle: Bundle) {
        lock(&self.shared.0).thumbs.push((key.to_owned(), bundle));
        self.shared.1.notify_one();
    }

    /// Lance l'essai caché d'une scène qui contient un effet sur mesure.
    pub fn request_trial(&self, bundle: Bundle) {
        lock(&self.shared.2).trial = None;
        lock(&self.shared.0).trial = Some(bundle);
        self.shared.1.notify_one();
    }

    /// Dernière image prête.
    pub fn take_image(&self) -> Option<Picture> {
        lock(&self.shared.2).image.take()
    }

    pub fn take_thumbs(&self) -> Vec<(String, Picture)> {
        std::mem::take(&mut lock(&self.shared.2).thumbs)
    }

    pub fn take_trial(&self) -> Option<Result<(), String>> {
        lock(&self.shared.2).trial.take()
    }

    /// Problème en cours (scène refusée, carte graphique perdue).
    pub fn error(&self) -> Option<String> {
        lock(&self.shared.2).error.clone()
    }
}

impl Drop for ScenePreview {
    fn drop(&mut self) {
        lock(&self.shared.0).stop = true;
        self.shared.1.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Image prête pour egui.
pub fn color_image(p: &Picture) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([p.width as usize, p.height as usize], &p.rgba)
}

/// Ce qu'on dessine en ce moment.
struct Running {
    image: SceneImage,
    stage: Stage,
    version: u64,
    images: u64,
}

fn run(shared: &Shared, ctx: &egui::Context) {
    let gpu = match GpuContext::new(Backend::Dx12) {
        Ok(gpu) => gpu,
        Err(err) => {
            lock(&shared.2).error = Some(err.to_string());
            ctx.request_repaint();
            return;
        }
    };
    let listener = Listener::default();
    let mut running: Option<Running> = None;
    let mut last = Instant::now();
    let started = Instant::now();
    loop {
        // Attend du travail.
        let mut inbox = lock(&shared.0);
        let mut idle = false;
        while !inbox.stop
            && inbox.thumbs.is_empty()
            && inbox.trial.is_none()
            && (inbox.order.is_none() || inbox.seen.is_none_or(|s| s.elapsed() > AWAY))
        {
            if inbox.order.is_none() {
                running = None;
            }
            idle = true;
            inbox = shared.1.wait(inbox).unwrap_or_else(PoisonError::into_inner);
        }
        if inbox.stop {
            return;
        }
        let thumb = (!inbox.thumbs.is_empty()).then(|| inbox.thumbs.remove(0));
        let test = inbox.trial.take();
        let order = inbox.order.clone();
        let clicks = std::mem::take(&mut inbox.clicks);
        let keys = std::mem::take(&mut inbox.keys);
        drop(inbox);

        if let Some(bundle) = test {
            let result = trial(&gpu, &bundle).map_err(|e| e.to_string());
            lock(&shared.2).trial = Some(result);
            ctx.request_repaint();
        }
        if let Some((key, bundle)) = thumb {
            match still(&gpu, &bundle, (384, 216)) {
                Ok(picture) => lock(&shared.2).thumbs.push((key, picture)),
                Err(err) => tracing::warn!(%err, "vignette de scène impossible"),
            }
            ctx.request_repaint();
        }
        let Some(order) = order else { continue };

        if idle {
            last = Instant::now();
        }
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        match step(&gpu, &mut running, &order, |scene| {
            let mut inputs = Inputs {
                dt: if order.playing { dt } else { 0.0 },
                hour: local_hour(),
                mouse: order.mouse,
                clicks,
                keys,
                ..Inputs::default()
            };
            if order.fake_music {
                inputs.sound = fake_music(started.elapsed().as_secs_f32());
            } else if scene.needs_sound() {
                inputs.sound = listener.state();
            }
            inputs
        }) {
            Ok(picture) => {
                let mut out = lock(&shared.2);
                out.image = Some(picture);
                out.error = None;
            }
            Err(err) => {
                running = None;
                lock(&shared.2).error = Some(err);
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        ctx.request_repaint();
        std::thread::sleep(FRAME.saturating_sub(last.elapsed()));
    }
}

fn step(
    gpu: &Arc<GpuContext>,
    running: &mut Option<Running>,
    order: &Order,
    inputs: impl FnOnce(&wp_scene::Scene) -> Inputs,
) -> Result<Picture, String> {
    let r = match running {
        Some(r) => {
            r.image.resize(order.size);
            if r.version != order.version || r.images != order.images {
                r.image
                    .update(&order.bundle, r.images != order.images)
                    .map_err(|e| e.to_string())?;
                (r.version, r.images) = (order.version, order.images);
            }
            r
        }
        None => running.insert(Running {
            image: SceneImage::new(Arc::clone(gpu), &order.bundle, order.size)
                .map_err(|e| e.to_string())?,
            stage: Stage::default(),
            version: order.version,
            images: order.images,
        }),
    };
    let scene = &order.bundle.scene;
    r.stage.advance(scene, &inputs(scene));
    r.image.render(&r.stage).map_err(|e| e.to_string())
}

/// Une image seule, scène déjà en route depuis quelques secondes.
fn still(gpu: &Arc<GpuContext>, bundle: &Bundle, size: (u32, u32)) -> Result<Picture, String> {
    let mut image = SceneImage::new(Arc::clone(gpu), bundle, size).map_err(|e| e.to_string())?;
    let mut stage = Stage::default();
    stage.seek(&bundle.scene, 12.0);
    image.render(&stage).map_err(|e| e.to_string())
}

fn local_hour() -> f32 {
    let t = wp_ffi::time::LocalTime::now();
    f32::from(t.hour) + f32::from(t.minute) / 60.0
}

/// Une boucle rythmée à 110 battements par minute.
fn fake_music(t: f32) -> SoundState {
    let since = t % (60.0 / 110.0);
    let beat = (-since * 6.0).exp();
    let mut s = SoundState {
        volume: 0.45 + 0.25 * beat,
        bass: 0.25 + 0.7 * beat,
        mid: 0.45 + 0.25 * (t * 1.7).sin(),
        treble: 0.35 + 0.25 * (t * 3.1).sin().abs(),
        beat,
        since_beat: since,
        playing: true,
        ..SoundState::default()
    };
    for (i, b) in s.bands.iter_mut().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let x = i as f32 / 64.0;
        let low = beat * (1.0 - x).powi(4) * 0.6;
        let body = 0.45 + 0.4 * (t * (1.3 + x * 4.0) + x * 21.0).sin() * (t * 0.9 + x * 9.0).cos();
        *b = ((body * (1.0 - 0.6 * x)) + low).clamp(0.0, 1.0);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_music_stays_in_range() {
        for i in 0..500 {
            let s = fake_music(i as f32 * 0.03);
            assert!(s.bands.iter().all(|b| (0.0..=1.0).contains(b)));
            assert!((0.0..=1.0).contains(&s.volume) && (0.0..=1.0).contains(&s.mid));
        }
    }
}
