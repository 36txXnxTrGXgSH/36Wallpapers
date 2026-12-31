//! Ce qui bouge dans une scène, côté processeur : horloges, souris, touches, musique.
//! En sort le bloc d'uniformes lu par le shader (`Env` dans `commun.wgsl`).

use crate::catalog::{self, Effect, Kind, Param, SPEED};
use crate::framing;
use crate::scene::{self, Background, MAX_POINTS, Scene, Settings, Signal, Value};
use crate::shader::{Program, Slots};
use crate::sound::{BANDS, SoundState};

/// Blocs `vec4` avant le tableau des réglages.
const HEAD: usize = 10 + CLICKS + BANDS / 4;
const CLICKS: usize = 4;
/// Au-delà, les horloges repartent de zéro (précision des nombres du shader). Le retour se
/// fait de préférence pendant une pause, quand personne ne regarde.
const CLOCK_LIMIT: f64 = 10_800.0;
const CLOCK_RESET_IN_PAUSE: f64 = 1_800.0;
/// Durée du fondu d'ouverture (s).
const FADE_IN: f32 = 0.7;

/// Taille du bloc d'uniformes, en octets.
pub fn uniform_size(program: &Program) -> usize {
    (HEAD + program.params) * 16
}

/// Ce qui vient du PC à chaque image.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    /// Secondes depuis l'image précédente.
    pub dt: f32,
    /// Heure locale (0..24).
    pub hour: f32,
    pub sound: SoundState,
    /// Position de la souris sur l'écran (0..1) ; `None` si elle est ailleurs.
    pub mouse: Option<(f32, f32)>,
    /// Clics sur le bureau depuis l'image précédente.
    pub clicks: Vec<(f32, f32)>,
    /// Touches choisies frappées depuis l'image précédente.
    pub keys: [bool; scene::MAX_KEYS],
}

/// Dimensions de l'image à calculer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Définition calculée (px).
    pub size: (u32, u32),
    /// Image de la scène (px).
    pub picture: (u32, u32),
    /// Panorama : canevas (px) et position de cet écran dedans.
    #[allow(clippy::type_complexity)]
    pub span: Option<((u32, u32), (u32, u32), (u32, u32))>,
}

#[derive(Debug, Clone)]
pub struct Stage {
    time: f64,
    clocks: Vec<f64>,
    world: f64,
    mouse: (f32, f32),
    /// Position précédente (vitesse).
    last_mouse: Option<(f32, f32)>,
    present: f32,
    mouse_speed: f32,
    clicks: [(f32, f32, f32); CLICKS],
    next_click: usize,
    keys: [f32; scene::MAX_KEYS],
    sound: SoundState,
    hour: f32,
    fade: f32,
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            time: 0.0,
            clocks: Vec::new(),
            world: 0.0,
            mouse: (0.5, 0.5),
            last_mouse: None,
            present: 0.0,
            mouse_speed: 0.0,
            clicks: [(0.5, 0.5, 100.0); CLICKS],
            next_click: 0,
            keys: [100.0; scene::MAX_KEYS],
            sound: SoundState::default(),
            hour: 12.0,
            fade: 1.0,
        }
    }
}

impl Stage {
    /// Scène qui apparaît en fondu.
    pub fn fading_in() -> Self {
        Self {
            fade: 0.0,
            ..Self::default()
        }
    }

    /// Avance d'une image.
    pub fn advance(&mut self, scene: &Scene, inputs: &Inputs) {
        let dt = if inputs.dt.is_finite() {
            // Un long arrêt (pause, veille) ne fait pas sauter la scène.
            inputs.dt.clamp(0.0, 0.1)
        } else {
            0.0
        };
        let step = f64::from(dt);
        self.time += step;
        self.clocks.resize(scene.layers.len(), self.time);
        for (clock, layer) in self.clocks.iter_mut().zip(&scene.layers) {
            let speed = layer
                .entry()
                .and_then(|e| e.param(SPEED))
                .map_or(1.0, |p| scene::number(&layer.settings, p));
            *clock += step * f64::from(speed);
        }
        if let Some((effect, settings)) = scene.world() {
            let speed = effect
                .param(SPEED)
                .map_or(1.0, |p| scene::number(settings, p));
            self.world += step * f64::from(speed);
        }
        if self.time > CLOCK_LIMIT {
            self.restart_clocks();
        }

        // Souris : suivie en douceur, sans à-coup quand elle change d'écran.
        let follow = 1.0 - (-dt * 9.0).exp();
        let (target, there) = match inputs.mouse {
            Some((x, y)) if x.is_finite() && y.is_finite() => {
                ((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)), 1.0)
            }
            _ => ((0.5, 0.5), 0.0),
        };
        if there > 0.0 && self.present < 0.02 {
            self.mouse = target;
        }
        let moved = match (self.last_mouse, inputs.mouse) {
            (Some(a), Some(b)) => ((b.0 - a.0).hypot(b.1 - a.1) / dt.max(0.001)).min(4.0),
            _ => 0.0,
        };
        self.last_mouse = inputs.mouse;
        let quick = if moved > self.mouse_speed { 0.35 } else { 0.05 };
        self.mouse_speed += ((moved / 1.2).min(1.0) - self.mouse_speed) * quick;
        self.mouse.0 += (target.0 - self.mouse.0) * follow;
        self.mouse.1 += (target.1 - self.mouse.1) * follow;
        self.present += (there - self.present) * (1.0 - (-dt * 4.0).exp());

        for click in &mut self.clicks {
            click.2 = (click.2 + dt).min(100.0);
        }
        for (x, y) in &inputs.clicks {
            self.clicks[self.next_click] = (*x, *y, 0.0);
            self.next_click = (self.next_click + 1) % CLICKS;
        }
        for (age, hit) in self.keys.iter_mut().zip(inputs.keys) {
            *age = if hit { 0.0 } else { (*age + dt).min(100.0) };
        }
        self.sound = inputs.sound;
        self.hour = inputs.hour;
        self.fade = (self.fade + dt / FADE_IN).min(1.0);
    }

    /// Place la scène à `seconds` d'un coup (vignettes, essais).
    pub fn seek(&mut self, scene: &Scene, seconds: f32) {
        self.time = f64::from(seconds);
        self.clocks = vec![self.time; scene.layers.len()];
        self.world = self.time;
    }

    /// À appeler à la reprise après une pause.
    pub fn resumed(&mut self) {
        if self.time > CLOCK_RESET_IN_PAUSE {
            self.restart_clocks();
        }
        self.last_mouse = None;
    }

    fn restart_clocks(&mut self) {
        self.time = 0.0;
        self.world = 0.0;
        self.clocks.fill(0.0);
    }

    fn signal(&self, signal: Signal) -> f32 {
        match signal {
            Signal::None => 1.0,
            Signal::Volume => (self.sound.volume * 1.6).min(1.0),
            Signal::Bass => self.sound.bass,
            Signal::Mid => self.sound.mid,
            Signal::Treble => self.sound.treble,
            Signal::Beat => self.sound.beat,
            Signal::Mouse => self.mouse_speed,
            Signal::Key => self
                .keys
                .iter()
                .map(|age| (-age * 2.2).exp())
                .fold(0.0, f32::max),
        }
    }

    /// Bloc d'uniformes de l'image en cours.
    pub fn uniforms(&self, scene: &Scene, program: &Program, frame: &Frame) -> Vec<f32> {
        let mut out = vec![0.0f32; (HEAD + program.params) * 4];
        let (canvas, part, offset) = frame.span.unwrap_or((frame.size, frame.size, (0, 0)));
        let f = |v: u32| {
            #[allow(clippy::cast_precision_loss)]
            {
                v.max(1) as f32
            }
        };
        let aspect = f(canvas.0) / f(canvas.1);
        let picture_aspect = f(frame.picture.0) / f(frame.picture.1);
        let view = framing::view(scene, aspect, picture_aspect);
        // Densité de l'image à l'écran → niveau de détail à lire.
        let shown = f(frame.picture.0) * view[0] * f(part.0) / f(canvas.0);
        let lod = (shown / f(frame.size.0)).log2().max(0.0);

        let mut at = 0;
        let mut put = |v: [f32; 4]| {
            out[at..at + 4].copy_from_slice(&v);
            at += 4;
        };
        #[allow(clippy::cast_precision_loss)]
        let beats = (self.sound.beats % 4096) as f32;
        let s = &self.sound;
        put([
            f(frame.size.0),
            f(frame.size.1),
            aspect,
            1.0 / f(frame.size.1),
        ]);
        put([f(frame.picture.0), f(frame.picture.1), picture_aspect, lod]);
        #[allow(clippy::cast_possible_truncation)]
        put([self.time as f32, self.hour, smooth(self.fade), 0.0]);
        put([s.volume, s.bass, s.mid, s.treble]);
        put([
            s.beat,
            beats,
            f32::from(u8::from(s.playing)),
            s.since_beat.min(100.0),
        ]);
        put([self.mouse.0, self.mouse.1, self.present, self.mouse_speed]);
        put(view);
        #[allow(clippy::cast_precision_loss)]
        put([
            f(part.0) / f(canvas.0),
            f(part.1) / f(canvas.1),
            offset.0 as f32 / f(canvas.0),
            offset.1 as f32 / f(canvas.1),
        ]);
        put(around(scene));
        put(self.keys);
        for (x, y, age) in self.clicks {
            put([x, y, age, 0.0]);
        }
        for i in 0..BANDS / 4 {
            put([
                s.bands[i * 4],
                s.bands[i * 4 + 1],
                s.bands[i * 4 + 2],
                s.bands[i * 4 + 3],
            ]);
        }

        let params = &mut out[HEAD * 4..];
        for (i, (layer, slots)) in scene.layers.iter().zip(&program.layers).enumerate() {
            let effect = layer.entry();
            let known = effect.map_or(crate::custom::PARAMS, |e| e.params);
            write_settings(params, slots, known, &layer.settings);
            let zone = layer.zone.as_deref().and_then(|id| scene.zone(id));
            let share = layer.signal_share;
            let mut opacity = if layer.on { layer.opacity } else { 0.0 };
            if layer.signal != Signal::None {
                opacity *= 1.0 - share + share * self.signal(layer.signal);
            }
            // Rang de la surface dans la texture des zones.
            let area = zone
                .filter(|z| !z.is_points())
                .and_then(|z| scene.areas().position(|a| a.id == z.id));
            #[allow(clippy::cast_precision_loss)]
            let area = area.map_or(-1.0, |i| i as f32);
            let mut count = 0.0;
            if let Some(first) = slots.points {
                let fallback = [scene::Point {
                    x: 0.5,
                    y: 0.5,
                    radius: 0.12,
                    ratio: 1.0,
                }];
                let points = zone.map_or(&fallback[..], |z| &z.points);
                for (k, p) in points.iter().take(MAX_POINTS).enumerate() {
                    let o = (first + k) * 4;
                    params[o..o + 4].copy_from_slice(&[p.x, p.y, p.radius, p.ratio]);
                    count += 1.0;
                }
            }
            #[allow(clippy::cast_possible_truncation)]
            let clock = self.clocks.get(i).copied().unwrap_or(self.time) as f32;
            let o = slots.header * 4;
            params[o..o + 4].copy_from_slice(&[opacity, clock, area, count]);
        }
        if let (Some(slots), Some((effect, settings))) = (&program.world, scene.world()) {
            write_settings(params, slots, effect.params, settings);
            #[allow(clippy::cast_possible_truncation)]
            {
                params[slots.header * 4 + 1] = self.world as f32;
            }
        }
        out
    }
}

/// Ce qu'on voit là où l'image s'arrête : couleur, et 1 pour une couleur, 0 pour l'image
/// floue, -1 pour prolonger ses bords (sans cadre, seuls les effets en débordent).
fn around(scene: &Scene) -> [f32; 4] {
    let framed = matches!(scene.background, Background::Picture { .. });
    match scene.canvas.as_ref().filter(|_| framed) {
        Some(canvas) => match canvas.around.as_deref().and_then(scene::parse_hex) {
            Some([r, g, b]) => [r, g, b, 1.0],
            None => [0.0; 4],
        },
        None => [0.0, 0.0, 0.0, -1.0],
    }
}

fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

fn write_settings(out: &mut [f32], slots: &Slots, params: &[Param], settings: &Settings) {
    for (id, slot, part) in &slots.numbers {
        if let Some(p) = params.iter().find(|p| p.id == *id) {
            out[slot * 4 + part] = scene::number(settings, p);
        }
    }
    for (id, slot) in &slots.colors {
        if let Some(p) = params.iter().find(|p| p.id == *id) {
            out[slot * 4..slot * 4 + 3].copy_from_slice(&scene::color(settings, p));
        }
    }
}

/// Met un réglage au hasard dans ses bornes (bouton « Surprends-moi »), `r` entre 0 et 1.
pub fn random_value(param: &Param, r: f32) -> Option<Value> {
    match param.kind {
        Kind::Slider { min, max, default } => {
            // Autour de la valeur conseillée, pas aux extrêmes.
            let low = default - (default - min) * 0.6;
            let high = default + (max - default) * 0.6;
            Some(Value::Number(low + (high - low) * r))
        }
        _ => None,
    }
}

/// Le connecteur d'un monde, s'il existe.
pub fn world(id: &str) -> Option<&'static Effect> {
    catalog::effect(id).filter(|e| e.is_world())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::Subject;
    use crate::scene::{Layer, Point, Zone};

    fn frame() -> Frame {
        Frame {
            size: (1920, 1080),
            picture: (4000, 3000),
            span: None,
        }
    }

    fn header(scene: &Scene, stage: &Stage, layer: usize) -> [f32; 4] {
        let program = Program::build(scene);
        let u = stage.uniforms(scene, &program, &frame());
        let o = (HEAD + program.layers[layer].header) * 4;
        [u[o], u[o + 1], u[o + 2], u[o + 3]]
    }

    #[test]
    fn uniforms_match_the_shader_block() {
        let scene = Scene {
            layers: vec![Layer::new("rain"), Layer::new("lamp"), Layer::new("aurora")],
            ..Scene::default()
        };
        let program = Program::build(&scene);
        let u = Stage::default().uniforms(&scene, &program, &frame());
        assert_eq!(u.len() * 4, uniform_size(&program));
        // La structure du shader a la même taille.
        let module = naga::front::wgsl::parse_str(&program.source).unwrap();
        let mut layouter = naga::proc::Layouter::default();
        layouter.update(module.to_ctx()).unwrap();
        let env = module
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some("Env"))
            .unwrap()
            .0;
        assert_eq!(layouter[env].size as usize, uniform_size(&program));
    }

    #[test]
    fn changing_speed_never_jumps() {
        let mut scene = Scene {
            layers: vec![Layer::new("rain")],
            ..Scene::default()
        };
        let mut stage = Stage::default();
        let step = Inputs {
            dt: 0.1,
            ..Inputs::default()
        };
        for _ in 0..600 {
            stage.advance(&scene, &step);
        }
        let before = header(&scene, &stage, 0)[1];
        scene.layers[0] = scene.layers[0].clone().with("speed", 3.0);
        stage.advance(&scene, &step);
        let after = header(&scene, &stage, 0)[1];
        assert!((after - before - 0.3).abs() < 0.01, "{before} → {after}");
    }

    #[test]
    fn a_long_pause_does_not_jump() {
        let scene = Scene::default();
        let mut stage = Stage::default();
        stage.advance(
            &scene,
            &Inputs {
                dt: 3600.0,
                ..Inputs::default()
            },
        );
        assert!(stage.time <= 0.101);
    }

    #[test]
    fn opacity_follows_the_chosen_signal() {
        let mut layer = Layer::new("snow");
        layer.signal = Signal::Beat;
        layer.signal_share = 0.8;
        let scene = Scene {
            layers: vec![layer],
            ..Scene::default()
        };
        let mut stage = Stage::default();
        stage.advance(
            &scene,
            &Inputs {
                dt: 0.016,
                ..Inputs::default()
            },
        );
        assert!((header(&scene, &stage, 0)[0] - 0.2).abs() < 1e-4);
        let sound = SoundState {
            beat: 1.0,
            ..SoundState::default()
        };
        stage.advance(
            &scene,
            &Inputs {
                dt: 0.016,
                sound,
                ..Inputs::default()
            },
        );
        assert!((header(&scene, &stage, 0)[0] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn zones_reach_their_layers() {
        let area = |id: &str| Zone {
            id: id.into(),
            name: id.into(),
            subject: Subject::Custom,
            points: vec![],
            unsure: false,
        };
        let lamps = Zone {
            points: vec![
                Point {
                    x: 0.1,
                    y: 0.2,
                    radius: 0.03,
                    ratio: 1.0
                };
                2
            ],
            ..area("lampes")
        };
        let mut off = Layer::new("snow");
        off.on = false;
        let scene = Scene {
            zones: vec![area("a"), lamps, area("b")],
            layers: vec![
                Layer::new("rain").on_zone("b"),
                Layer::new("lamp").on_zone("lampes"),
                Layer::new("fog"),
                off,
            ],
            ..Scene::default()
        };
        let stage = Stage::default();
        assert_eq!(header(&scene, &stage, 0)[2], 1.0);
        assert_eq!(header(&scene, &stage, 1)[3], 2.0);
        assert_eq!(header(&scene, &stage, 2)[2], -1.0);
        assert_eq!(header(&scene, &stage, 3)[0], 0.0);
    }
}
