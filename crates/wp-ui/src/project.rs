//! Scène ouverte dans l'onglet Créer : modifications, annulation, enregistrement.
//! Sans interface : tout ce qui est ici est testé directement.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use wp_scene::catalog::{Effect, Subject, Target};
use wp_scene::framing::Placed;
use wp_scene::scene::{MAX_LAYERS, MAX_POINTS, MAX_ZONES};
use wp_scene::{Background, Bundle, Canvas, Layer, Mask, Picture, Point, Zone, presets};

/// Annulations gardées.
const HISTORY: usize = 80;
/// Calme attendu avant d'enregistrer (et donc de changer le bureau).
const QUIET: Duration = Duration::from_millis(350);

/// Ce que fait un clic sur l'aperçu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Tool {
    /// Rien : la souris anime la scène, comme sur le bureau.
    #[default]
    Play,
    /// Pinceau (ou gomme) sur une zone.
    Paint { zone: String, erase: bool },
    /// Place les points d'une zone.
    Points { zone: String },
    /// Déplace et agrandit l'image dans son cadre.
    Frame,
}

#[derive(Debug)]
pub struct Project {
    pub bundle: Bundle,
    /// Fichier de la scène (créé au premier enregistrement).
    pub path: Option<PathBuf>,
    /// Dernier état suivi, pour savoir ce qui change.
    stable: Bundle,
    past: Vec<Bundle>,
    future: Vec<Bundle>,
    /// Un geste (curseur, pinceau) est en cours : il ne compte que pour une annulation.
    gesture: bool,
    /// Compteurs suivis par l'aperçu.
    pub version: u64,
    pub images: u64,
    changed_at: Option<Instant>,
    pub tool: Tool,
    pub brush: f32,
    /// Effet déplié dans la liste.
    pub selected: Option<usize>,
    /// Taille de l'image, pour les proportions.
    pub picture_size: (u32, u32),
    /// Définition du fichier d'origine (l'image est réduite si elle est immense).
    pub original_size: (u32, u32),
    /// Petite copie de l'image, sans effets.
    pub still: Picture,
}

/// Côté de cette copie (px).
const STILL_SIDE: u32 = 1024;

/// Ce qu'il faut savoir d'une image : taille lue, taille d'origine, petite copie.
fn describe(bundle: &Bundle) -> ((u32, u32), (u32, u32), Picture) {
    let picture = bundle.decode_picture();
    let size = (picture.width, picture.height);
    let original = bundle
        .picture
        .as_ref()
        .and_then(|bytes| Picture::size_of(bytes))
        .unwrap_or(size);
    (size, original, picture.fitted(STILL_SIDE))
}

/// Identité de l'image d'une scène : change avec elle, jamais autrement.
fn picture_key(bundle: &Bundle) -> usize {
    bundle
        .picture
        .as_ref()
        .map_or(0, |p| Arc::as_ptr(p) as usize)
}

fn same_images(a: &Bundle, b: &Bundle) -> bool {
    let picture = match (&a.picture, &b.picture) {
        (Some(x), Some(y)) => Arc::ptr_eq(x, y),
        (None, None) => true,
        _ => false,
    };
    picture
        && a.areas.len() == b.areas.len()
        && a.areas
            .iter()
            .zip(&b.areas)
            .all(|((ka, ma), (kb, mb))| ka == kb && Arc::ptr_eq(ma, mb))
}

impl Project {
    pub fn new(bundle: Bundle, path: Option<PathBuf>) -> Self {
        let (picture_size, original_size, still) = describe(&bundle);
        Self {
            stable: bundle.clone(),
            picture_size,
            original_size,
            still,
            bundle,
            path,
            past: Vec::new(),
            future: Vec::new(),
            gesture: false,
            version: 1,
            images: 1,
            changed_at: None,
            tool: Tool::Play,
            brush: 0.05,
            selected: None,
        }
    }

    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let bundle =
            Bundle::load(path).with_context(|| format!("ouverture de {}", path.display()))?;
        Ok(Self::new(bundle, Some(path.to_path_buf())))
    }

    /// À appeler à chaque image, une fois l'interface dessinée. `busy` : un curseur ou le
    /// pinceau est en main.
    pub fn track(&mut self, busy: bool) {
        let images = !same_images(&self.bundle, &self.stable);
        if !images && self.bundle.scene == self.stable.scene {
            self.gesture &= busy;
            return;
        }
        if !self.gesture {
            self.past.push(self.stable.clone());
            if self.past.len() > HISTORY {
                self.past.remove(0);
            }
            self.future.clear();
        }
        self.gesture = busy;
        self.moved(images);
    }

    fn moved(&mut self, images: bool) {
        self.version += 1;
        self.images += u64::from(images);
        // Image remplacée, ou rendue par une annulation.
        if picture_key(&self.bundle) != picture_key(&self.stable) {
            (self.picture_size, self.original_size, self.still) = describe(&self.bundle);
        }
        self.stable = self.bundle.clone();
        self.changed_at = Some(Instant::now());
        if self
            .selected
            .is_some_and(|i| i >= self.bundle.scene.layers.len())
        {
            self.selected = None;
        }
        // Zone supprimée (ou annulée) : l'outil qui la visait s'arrête.
        if let Tool::Paint { zone, .. } | Tool::Points { zone } = &self.tool
            && self.bundle.scene.zone(zone).is_none()
        {
            self.tool = Tool::Play;
        }
        if self.tool == Tool::Frame && self.canvas().is_none() {
            self.tool = Tool::Play;
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(before) = self.past.pop() {
            self.future
                .push(std::mem::replace(&mut self.bundle, before));
            self.moved(true);
        }
    }

    pub fn redo(&mut self) {
        if let Some(after) = self.future.pop() {
            self.past.push(std::mem::replace(&mut self.bundle, after));
            self.moved(true);
        }
    }

    /// Des changements attendent-ils d'être enregistrés ?
    pub fn is_dirty(&self) -> bool {
        self.changed_at.is_some()
    }

    /// C'est le moment d'enregistrer : plus rien ne bouge depuis un instant.
    pub fn save_due(&self) -> bool {
        self.changed_at.is_some_and(|t| t.elapsed() >= QUIET)
    }

    /// Fige l'état à enregistrer, et choisit le fichier s'il n'y en a pas encore.
    pub fn take_save(&mut self, dir: &Path) -> (Bundle, PathBuf) {
        self.changed_at = None;
        let path = self
            .path
            .get_or_insert_with(|| free_path(dir, &self.bundle.scene.title))
            .clone();
        (self.bundle.clone(), path)
    }

    /// Remplace l'image. Les zones peintes ne correspondent plus : elles partent.
    pub fn set_picture(&mut self, bytes: Vec<u8>) {
        if Picture::decode(&bytes).is_err() {
            return;
        }
        self.bundle.picture = Some(Arc::new(bytes));
        (self.picture_size, self.original_size, self.still) = describe(&self.bundle);
        let scene = &mut self.bundle.scene;
        // La scène prend la définition de sa nouvelle image.
        let (width, height) = self.original_size;
        let before = scene.canvas.take();
        scene.canvas = Some(Canvas {
            fill: before.as_ref().is_some_and(|c| c.fill),
            around: before.and_then(|c| c.around),
            ..Canvas::new(width, height)
        });
        scene.background = Background::Picture {
            focus: [0.5; 2],
            zoom: 1.0,
        };
        scene.credit = None;
        scene.zones.clear();
        for layer in &mut scene.layers {
            layer.zone = None;
        }
        self.bundle.areas.clear();
        self.tool = Tool::Play;
    }

    // --- cadre --------------------------------------------------------------------------

    /// Cadre en service : seule une image en a un.
    pub fn canvas(&self) -> Option<&Canvas> {
        let scene = &self.bundle.scene;
        scene
            .canvas
            .as_ref()
            .filter(|_| matches!(scene.background, Background::Picture { .. }))
    }

    /// Change de cadre (`None` : la scène épouse chaque écran). L'image le remplit, au
    /// milieu : c'est le départ avant de l'ajuster à la main.
    pub fn set_canvas(&mut self, size: Option<(u32, u32)>) {
        let scene = &mut self.bundle.scene;
        if let Background::Picture { focus, zoom } = &mut scene.background {
            (*focus, *zoom) = ([0.5; 2], 1.0);
        }
        scene.canvas = size.map(|(width, height)| {
            let new = Canvas::new(width, height);
            match scene.canvas.take() {
                Some(old) => Canvas {
                    width: new.width,
                    height: new.height,
                    ..old
                },
                None => new,
            }
        });
    }

    #[allow(clippy::cast_precision_loss)]
    pub fn picture_aspect(&self) -> f32 {
        self.picture_size.0.max(1) as f32 / self.picture_size.1.max(1) as f32
    }

    pub fn picture_key(&self) -> usize {
        picture_key(&self.bundle)
    }

    pub fn zoom(&self) -> f32 {
        match self.bundle.scene.background {
            Background::Picture { zoom, .. } => zoom,
            _ => 1.0,
        }
    }

    /// Place de l'image dans le cadre.
    pub fn placed(&self) -> Option<Placed> {
        let canvas = self.canvas()?;
        match self.bundle.scene.background {
            Background::Picture { focus, zoom } => {
                Some(Placed::of(focus, zoom, canvas, self.picture_aspect()))
            }
            _ => None,
        }
    }

    /// Pose l'image à cette place.
    pub fn place(&mut self, at: Placed, canvas: &Canvas) {
        let aspect = self.picture_aspect();
        if let Background::Picture { focus, zoom } = &mut self.bundle.scene.background {
            (*focus, *zoom) = at.settings(canvas, aspect);
        }
    }

    // --- effets -------------------------------------------------------------------------

    /// Ajoute (ou remet) un effet et l'ouvre. S'il a besoin d'une zone que la scène n'a
    /// pas, une zone vide est créée et l'outil qui la dessine est pris en main.
    pub fn add_effect(&mut self, effect: &'static Effect) {
        let layer = presets::place(&self.bundle.scene, Layer::new(effect.id));
        self.add_layer(layer);
        let Some(index) = self.selected else { return };
        let layer = &self.bundle.scene.layers[index];
        if layer.zone.is_none() && !presets::works_everywhere(effect) {
            let subject = effect
                .target
                .subjects()
                .first()
                .copied()
                .unwrap_or(Subject::Custom);
            let points = matches!(effect.target, Target::Points(_));
            if let Some(id) = self.add_zone(subject, subject.label().fr, points) {
                self.bundle.scene.layers[index].zone = Some(id);
            }
        }
    }

    pub fn add_layer(&mut self, layer: Layer) {
        let id = layer.effect.clone();
        presets::add(&mut self.bundle.scene, layer);
        self.selected = self.bundle.scene.layers.iter().position(|l| l.effect == id);
    }

    /// Même effet une seconde fois (deux feux, deux personnages…).
    pub fn duplicate(&mut self, index: usize) {
        let layers = &mut self.bundle.scene.layers;
        if index < layers.len() && layers.len() < MAX_LAYERS {
            let copy = layers[index].clone();
            layers.insert(index + 1, copy);
            self.selected = Some(index + 1);
        }
    }

    // --- zones --------------------------------------------------------------------------

    /// Crée une zone vide et prend l'outil qui la dessine.
    pub fn add_zone(&mut self, subject: Subject, name: &str, points: bool) -> Option<String> {
        if self.bundle.scene.zones.len() >= MAX_ZONES {
            return None;
        }
        let id = self
            .bundle
            .scene
            .free_zone_id(&format!("{subject:?}").to_lowercase());
        self.bundle.scene.zones.push(Zone {
            id: id.clone(),
            name: name.to_owned(),
            subject,
            points: if points {
                vec![Point {
                    x: 0.5,
                    y: 0.5,
                    radius: 0.05,
                    ratio: 1.0,
                }]
            } else {
                Vec::new()
            },
            unsure: false,
        });
        if points {
            self.tool = Tool::Points { zone: id.clone() };
        } else {
            let (w, h) = self.picture_size;
            self.bundle
                .areas
                .insert(id.clone(), Arc::new(Mask::for_picture(w, h)));
            self.tool = Tool::Paint {
                zone: id.clone(),
                erase: false,
            };
        }
        Some(id)
    }

    /// Ajoute une zone trouvée par la détection, ou remplace celle du même sujet.
    pub fn put_area(
        &mut self,
        subject: Subject,
        name: &str,
        mask: Mask,
        unsure: bool,
    ) -> Option<String> {
        let known = self
            .bundle
            .scene
            .zones
            .iter()
            .find(|z| z.subject == subject && !z.is_points())
            .map(|z| z.id.clone());
        let id = match known {
            Some(id) => id,
            None => {
                let tool = self.tool.clone();
                let id = self.add_zone(subject, name, false)?;
                self.tool = tool;
                id
            }
        };
        self.bundle.areas.insert(id.clone(), Arc::new(mask));
        if let Some(zone) = self.bundle.scene.zones.iter_mut().find(|z| z.id == id) {
            zone.unsure = unsure;
        }
        Some(id)
    }

    /// Ajoute une zone à points trouvée par la détection, ou remplace celle du même sujet.
    pub fn put_points(&mut self, subject: Subject, name: &str, points: Vec<Point>, unsure: bool) {
        let known = self
            .bundle
            .scene
            .zones
            .iter()
            .position(|z| z.subject == subject && z.is_points());
        let index = match known {
            Some(i) => i,
            None => {
                let tool = self.tool.clone();
                if self.add_zone(subject, name, true).is_none() {
                    return;
                }
                self.tool = tool;
                self.bundle.scene.zones.len() - 1
            }
        };
        let zone = &mut self.bundle.scene.zones[index];
        zone.points = points;
        zone.unsure = unsure;
    }

    /// Supprime une zone ; les effets qui s'en servaient restent, sans zone et éteints
    /// s'ils ne veulent rien dire sur tout l'écran.
    pub fn remove_zone(&mut self, id: &str) {
        let scene = &mut self.bundle.scene;
        scene.zones.retain(|z| z.id != id);
        for layer in &mut scene.layers {
            if layer.zone.as_deref() == Some(id) {
                layer.zone = None;
                if !layer.entry().is_some_and(presets::works_everywhere) {
                    layer.on = false;
                }
            }
        }
        self.bundle.areas.remove(id);
        self.tool = Tool::Play;
    }

    /// Donne un coup de pinceau de `from` à `to` (0..1 dans l'image).
    pub fn paint(&mut self, from: (f32, f32), to: (f32, f32)) {
        let Tool::Paint { zone, erase } = &self.tool else {
            return;
        };
        if let Some(mask) = self.bundle.areas.get_mut(zone) {
            Arc::make_mut(mask).stroke(from, to, self.brush, *erase);
        }
    }

    pub fn edit_area(&mut self, id: &str, change: impl FnOnce(&Mask) -> Mask) {
        if let Some(mask) = self.bundle.areas.get_mut(id) {
            *mask = Arc::new(change(mask));
        }
    }

    /// Déplace le point le plus proche, ou en ajoute un si on clique loin de tous.
    /// Renvoie le rang du point.
    pub fn grab_point(&mut self, id: &str, at: (f32, f32), aspect: f32) -> Option<usize> {
        let zone = self.bundle.scene.zones.iter_mut().find(|z| z.id == id)?;
        let distance = |p: &Point| ((p.x - at.0) * aspect).hypot(p.y - at.1);
        let near = zone
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| (i, distance(p), p.radius))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, d, radius)) = near
            && (d < (radius * 1.2).max(0.03) || zone.points.len() >= MAX_POINTS)
        {
            return Some(i);
        }
        let (radius, ratio) = zone
            .points
            .last()
            .map_or((0.05, 1.0), |p| (p.radius, p.ratio));
        zone.points.push(Point {
            x: at.0,
            y: at.1,
            radius,
            ratio,
        });
        Some(zone.points.len() - 1)
    }

    /// Garde une image de l'aperçu comme vignette.
    pub fn set_preview(&mut self, picture: &Picture) {
        if let Ok(jpeg) = picture.fitted(640).to_jpeg(86) {
            let preview = Some(Arc::new(jpeg));
            self.bundle.preview.clone_from(&preview);
            self.stable.preview = preview;
        }
    }
}

/// Nom de fichier libre tiré du titre.
pub fn free_path(dir: &Path, title: &str) -> PathBuf {
    let mut name: String = title
        .chars()
        .map(|c| {
            if c.is_control() || r#"\/:*?"<>|"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .take(80)
        .collect();
    name = name.trim().trim_end_matches('.').to_owned();
    if name.is_empty() {
        "Scène".clone_into(&mut name);
    }
    (1..)
        .map(|n| {
            if n == 1 {
                dir.join(format!("{name}.{}", wp_scene::EXTENSION))
            } else {
                dir.join(format!("{name} ({n}).{}", wp_scene::EXTENSION))
            }
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(format!("{name}.{}", wp_scene::EXTENSION)))
}

/// Prépare une image pour une scène : JPEG, PNG et WebP restent tels quels ; les autres
/// formats (BMP, TIFF, première image d'une vidéo) sont convertis.
pub fn picture_bytes(path: &Path) -> anyhow::Result<Vec<u8>> {
    if wp_core::media::MediaKind::of(path) == wp_core::media::MediaKind::Image {
        let bytes =
            std::fs::read(path).with_context(|| format!("lecture de {}", path.display()))?;
        if wp_scene::picture::is_supported(&bytes).is_some() {
            return Ok(bytes);
        }
    }
    let frame = wp_codec::frame_at(path, 0.0, wp_scene::picture::MAX_SIDE)?;
    Ok(Picture {
        width: frame.width,
        height: frame.height,
        rgba: frame.rgba,
    }
    .to_jpeg(95)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wp_scene::catalog;

    fn project() -> Project {
        Project::new(wp_scene::sample::scene(320, 180).unwrap(), None)
    }

    #[test]
    fn a_scene_takes_the_size_of_its_picture() {
        let jpeg = |w, h| Picture::plain(w, h, [40, 80, 120]).to_jpeg(80).unwrap();
        let bundle = Bundle::from_picture(jpeg(816, 1451), "Portrait").unwrap();
        let mut p = Project::new(bundle, None);
        assert_eq!(p.canvas(), Some(&Canvas::new(816, 1451)));
        assert_eq!(p.original_size, (816, 1451));

        // Autre définition : l'image la remplit, puis se place à la main.
        p.set_canvas(Some((1920, 1080)));
        let place = p.placed().unwrap();
        assert!((place.width - 1.0).abs() < 1e-3 && place.height > 2.0);
        p.tool = Tool::Frame;
        p.track(false);
        assert_eq!(p.tool, Tool::Frame);
        p.undo();
        assert_eq!(p.canvas(), Some(&Canvas::new(816, 1451)));

        // Autre image : la scène suit, et l'annulation rend tout.
        p.track(false);
        p.set_picture(jpeg(640, 480));
        p.track(false);
        assert_eq!(p.canvas(), Some(&Canvas::new(640, 480)));
        p.undo();
        assert_eq!(p.canvas(), Some(&Canvas::new(816, 1451)));
        assert_eq!((p.picture_size, p.still.height), ((816, 1451), 1024));

        // Sans cadre, plus rien à cadrer.
        p.tool = Tool::Frame;
        p.set_canvas(None);
        p.track(false);
        assert_eq!(p.tool, Tool::Play);
    }

    #[test]
    fn a_gesture_is_one_undo() {
        let mut p = project();
        p.add_effect(catalog::effect("rain").unwrap());
        p.track(false);
        let index = p.selected.unwrap();
        for v in 0..10 {
            p.bundle.scene.layers[index].opacity = v as f32 / 10.0;
            p.track(true);
        }
        p.track(false);
        assert!((p.bundle.scene.layers[index].opacity - 0.9).abs() < 1e-6);
        p.undo();
        assert!((p.bundle.scene.layers[index].opacity - 1.0).abs() < 1e-6);
        p.undo();
        assert!(p.bundle.scene.layers.is_empty() && !p.can_undo());
        assert_eq!(p.selected, None);
        p.redo();
        p.redo();
        assert!((p.bundle.scene.layers[0].opacity - 0.9).abs() < 1e-6);
        assert!(!p.can_redo());
    }

    #[test]
    fn painting_is_undone_without_copying_everything() {
        let mut p = project();
        let sky = Arc::clone(&p.bundle.areas["sky"]);
        let before = p.images;
        p.tool = Tool::Paint {
            zone: "water".into(),
            erase: true,
        };
        p.paint((0.5, 0.8), (0.6, 0.8));
        p.track(true);
        p.track(false);
        assert!(p.images > before);
        // La zone non touchée est toujours la même en mémoire.
        assert!(Arc::ptr_eq(&sky, &p.bundle.areas["sky"]));
        let painted = p.bundle.areas["water"].coverage();
        p.undo();
        assert!(p.bundle.areas["water"].coverage() > painted);
    }

    #[test]
    fn effects_find_or_create_their_zone() {
        let mut p = project();
        p.add_effect(catalog::effect("water").unwrap());
        assert_eq!(p.bundle.scene.layers[0].zone.as_deref(), Some("water"));
        assert_eq!(p.tool, Tool::Play);
        // Pas de visage dans ce paysage : zone à placer, outil en main.
        p.add_effect(catalog::effect("blink").unwrap());
        let layer = &p.bundle.scene.layers[p.selected.unwrap()];
        let zone = layer.zone.clone().unwrap();
        assert_eq!(p.tool, Tool::Points { zone: zone.clone() });
        p.track(false);
        p.remove_zone(&zone);
        p.track(false);
        let blink = p
            .bundle
            .scene
            .layers
            .iter()
            .find(|l| l.effect == "blink")
            .unwrap();
        assert!(!blink.on && blink.zone.is_none());
    }

    #[test]
    fn points_are_moved_or_added() {
        let mut p = project();
        let moon = p.bundle.scene.zone("lune").unwrap().points[0];
        // Clic sur la lune : on la déplace. Clic ailleurs : un second point, même taille.
        assert_eq!(p.grab_point("lune", (moon.x, moon.y), 1.78), Some(0));
        assert_eq!(p.grab_point("lune", (0.1, 0.9), 1.78), Some(1));
        let points = &p.bundle.scene.zone("lune").unwrap().points;
        assert!((points[1].radius - moon.radius).abs() < 1e-6);
        assert_eq!(p.grab_point("absente", (0.1, 0.9), 1.78), None);
    }

    #[test]
    fn saving_waits_for_calm_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("36wp-projet-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = project();
        assert!(!p.is_dirty());
        p.bundle.scene.title = "Lac : a/b?".into();
        p.track(false);
        assert!(p.is_dirty() && !p.save_due());
        let (bundle, path) = p.take_save(&dir);
        bundle.save(&path).unwrap();
        assert_eq!(path.file_name().unwrap(), "Lac   a b.36scene");
        assert_eq!(
            free_path(&dir, "Lac : a/b?").file_name().unwrap(),
            "Lac   a b (2).36scene"
        );
        assert_eq!(Project::open(&path).unwrap().bundle.scene, p.bundle.scene);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
