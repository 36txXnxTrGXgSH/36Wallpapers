//! Onglet Créer : page de départ, aperçu animé, outils posés sur l'image.
//! Les panneaux de réglages sont dans [`super::create_panels`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Vec2};
use wp_core::i18n::Language;
use wp_core::library::VideoEntry;
use wp_core::media::MediaKind;
use wp_core::paths;
use wp_scene::catalog::Subject;
use wp_scene::{Bundle, Canvas, Picture, framing, presets};
use wp_system::dialog;
use wp_vision::{Detector, Found, Place, VisionError};

use super::create_words as w;
use super::{ACCENT, CardAction, UiApp};
use crate::preview::{Order, ScenePreview, color_image};
use crate::project::{Project, Tool, picture_bytes};

/// Largeur de l'aperçu calculé (px).
const PREVIEW_WIDTH: f32 = 1280.0;

/// Panneau de droite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Side {
    #[default]
    Effects,
    Zones,
    Scene,
    User,
}

/// Enregistre les scènes sur un fil à part, dans l'ordre.
#[derive(Debug)]
struct Saver {
    jobs: mpsc::Sender<(Bundle, PathBuf)>,
    pending: Arc<AtomicUsize>,
}

impl Saver {
    fn spawn(ctx: egui::Context) -> Self {
        let (jobs, rx) = mpsc::channel::<(Bundle, PathBuf)>();
        let pending = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&pending);
        let thread = std::thread::Builder::new()
            .name("enregistre-scene".into())
            .spawn(move || {
                for (bundle, path) in rx {
                    if let Err(err) = bundle.save(&path) {
                        tracing::error!(fichier = %path.display(), %err, "scène non enregistrée");
                    }
                    count.fetch_sub(1, Ordering::Release);
                    ctx.request_repaint();
                }
            });
        if let Err(err) = thread {
            tracing::error!(%err, "enregistrement des scènes impossible");
        }
        Self { jobs, pending }
    }

    fn save(&self, bundle: Bundle, path: PathBuf) {
        self.pending.fetch_add(1, Ordering::Acquire);
        if let Err(mpsc::SendError((bundle, path))) = self.jobs.send((bundle, path)) {
            self.pending.fetch_sub(1, Ordering::Release);
            let _ = bundle.save(&path);
        }
    }

    fn busy(&self) -> bool {
        self.pending.load(Ordering::Acquire) > 0
    }

    /// Attend la fin des enregistrements en cours (deux secondes au plus).
    fn wait(&self) {
        let start = Instant::now();
        while self.busy() && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// État de l'onglet.
#[derive(Default)]
pub(super) struct CreateState {
    pub(super) project: Option<Project>,
    pub(super) preview: Option<ScenePreview>,
    texture: Option<egui::TextureHandle>,
    last_picture: Option<Picture>,
    /// Zone montrée en couleur : identifiant, version, texture.
    overlay: Option<(String, u64, egui::TextureHandle)>,
    /// Zone survolée dans la liste.
    pub(super) hovered_zone: Option<String>,
    worlds: HashMap<String, egui::TextureHandle>,
    worlds_asked: bool,
    paused: bool,
    compare: bool,
    fake_music: bool,
    pub(super) side: Side,
    pub(super) search: String,
    pub(super) request: String,
    pub(super) answer: String,
    saver: Option<Saver>,
    /// Enregistrée depuis que sa carte a été dessinée dans la bibliothèque.
    stale_card: bool,
    /// Dernier point du pinceau.
    stroke: Option<(f32, f32)>,
    /// Point en cours de déplacement.
    dragged: Option<usize>,
    pub(super) waiting_key: bool,
    /// Réglages rapides d'une scène, sans ouvrir l'éditeur.
    pub(super) quick: Option<Project>,
    pub(super) random: u32,
    problem: Option<String>,
    /// Image ou scène en cours d'ouverture, sur un fil à part.
    opening: Option<mpsc::Receiver<Result<Project, String>>>,
    pub(super) free: super::create_search::Search,
    pub(super) ai: super::create_assistant::Assistant,
    pub(super) frame: super::create_frame::FrameState,
    /// Détection en cours ; vrai : animer ce qui est trouvé.
    detecting: Option<(mpsc::Receiver<Detected>, bool)>,
}

type Detected = Result<Vec<Found>, String>;

impl std::fmt::Debug for CreateState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreateState")
            .field("project", &self.project)
            .finish_non_exhaustive()
    }
}

impl CreateState {
    /// Prépare une scène sans figer la fenêtre (grande image, paysage calculé).
    pub(super) fn open_later(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce() -> Result<Project, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let thread = std::thread::Builder::new()
            .name("ouvre-scene".into())
            .spawn(move || {
                let _ = tx.send(work());
                ctx.request_repaint();
            });
        match thread {
            Ok(_) => {
                self.problem = None;
                self.opening = Some(rx);
            }
            Err(err) => tracing::error!(%err, "ouverture impossible"),
        }
    }

    pub(super) fn is_detecting(&self) -> bool {
        self.detecting.is_some()
    }

    /// Cherche le décor et les personnages sur un fil à part.
    pub(super) fn detect(
        &mut self,
        ctx: &egui::Context,
        models: PathBuf,
        animate: bool,
        lang: Language,
    ) {
        let Some(project) = &self.project else { return };
        if self.detecting.is_some() || project.bundle.picture.is_none() {
            return;
        }
        let bundle = project.bundle.clone();
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("detection".into())
            .spawn(move || {
                let found = Detector::new(&models)
                    .and_then(|d| d.scan(&bundle.decode_picture()))
                    .map_err(|err| {
                        tracing::warn!(%err, "détection impossible");
                        match err {
                            VisionError::Missing(_) => w::MODELS_MISSING.get(lang).to_owned(),
                            VisionError::Model { .. } => {
                                format!("{} : {err}", w::DETECT_FAILED.get(lang))
                            }
                        }
                    });
                let _ = tx.send(found);
                ctx.request_repaint();
            });
        match thread {
            Ok(_) => self.detecting = Some((rx, animate)),
            Err(err) => tracing::error!(%err, "détection impossible"),
        }
    }

    fn finish_detection(&mut self, lang: Language) {
        let Some((rx, animate)) = &self.detecting else {
            return;
        };
        let animate = *animate;
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(w::DETECT_FAILED.get(lang).to_owned()),
        };
        self.detecting = None;
        let Some(project) = &mut self.project else {
            return;
        };
        self.answer = match result {
            Ok(found) => put_found(project, found, animate, lang),
            Err(problem) => problem,
        };
    }

    /// Vrai si une scène vient de s'ouvrir.
    fn finish_opening(&mut self) -> bool {
        let Some(rx) = &self.opening else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(project)) => {
                self.opening = None;
                self.open(project);
                return true;
            }
            Ok(Err(problem)) => {
                self.opening = None;
                self.problem = Some(problem);
            }
            Err(mpsc::TryRecvError::Disconnected) => self.opening = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
        false
    }

    fn open(&mut self, project: Project) {
        self.problem = None;
        self.answer.clear();
        self.texture = None;
        self.last_picture = None;
        self.overlay = None;
        self.frame = super::create_frame::FrameState::default();
        self.compare = false;
        self.paused = false;
        self.waiting_key = false;
        self.detecting = None;
        self.forget_assistant();
        self.side = Side::Effects;
        self.project = Some(project);
    }

    pub(super) fn preview(&mut self, ctx: &egui::Context) -> &ScenePreview {
        self.preview
            .get_or_insert_with(|| ScenePreview::spawn(ctx.clone()))
    }
}

impl UiApp {
    pub(super) fn create_tab(&mut self, ctx: &egui::Context) {
        let mut st = std::mem::take(&mut self.create);
        if st.finish_opening() && self.config.creation.auto_detect {
            // Image neuve : le décor se cherche et s'anime tout seul, Ctrl+Z l'annule.
            let blank = st.project.as_ref().is_some_and(|p| {
                p.path.is_none() && p.bundle.scene.zones.is_empty() && p.bundle.picture.is_some()
            });
            if blank {
                st.detect(ctx, self.models_dir(), true, self.config.language);
            }
        }
        st.finish_detection(self.config.language);
        st.poll_assistant(ctx, self.config.language);
        if st.project.is_some() {
            self.workshop(ctx, &mut st);
        } else {
            self.start_page(ctx, &mut st);
        }
        // Une action a pu ouvrir autre chose entre-temps : elle a priorité.
        if let Some(project) = self.create.project.take() {
            st.open(project);
        }
        self.create = st;
    }

    pub(super) fn models_dir(&self) -> PathBuf {
        paths::models_dir(self.config.creation.models_dir.as_deref())
    }

    /// Ouvre une image, une vidéo (sa première image) ou une scène dans l'onglet Créer.
    pub(super) fn open_in_create(&mut self, path: &Path) {
        self.close_project();
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let path = path.to_path_buf();
        let failed = w::OPEN_FAILED.get(self.config.language);
        self.create.open_later(&self.ctx, move || {
            let opened = if wp_scene::is_scene(&path) {
                Project::open(&path)
            } else {
                picture_bytes(&path)
                    .and_then(|bytes| Ok(Bundle::from_picture(bytes, &title)?))
                    .map(|bundle| Project::new(bundle, None))
            };
            opened.map_err(|err| {
                tracing::warn!(fichier = %path.display(), %err, "ouverture impossible");
                format!("{failed} : {err:#}")
            })
        });
        self.tab = super::Tab::Create;
    }

    pub(super) fn open_project(&mut self, project: Project) {
        self.create.open(project);
    }

    /// Referme la scène : enregistre ce qui reste, avec une vignette à jour.
    pub(super) fn close_project(&mut self) {
        let Some(mut project) = self.create.project.take() else {
            return;
        };
        self.create.stale_card = false;
        if let Some(preview) = &self.create.preview {
            preview.close();
        }
        // Jamais modifiée ni enregistrée : rien à garder.
        if project.path.is_none() && !project.is_dirty() {
            return;
        }
        if let Some(picture) = self.create.last_picture.take() {
            project.set_preview(&picture);
        }
        let (bundle, path) = project.take_save(&paths::scenes_dir());
        if let Some(saver) = &self.create.saver {
            saver.wait();
        }
        if let Err(err) = std::fs::create_dir_all(paths::scenes_dir())
            .map_err(anyhow::Error::from)
            .and_then(|()| Ok(bundle.save(&path)?))
        {
            tracing::error!(%err, "scène non enregistrée");
            return;
        }
        match self.library.find(&path) {
            Ok(Some(id)) => self.worker.submit(id, path),
            _ => self.import(&[path]),
        }
    }

    /// Enregistre tout de suite (avant d'appliquer, ou en quittant).
    pub(super) fn save_now(&mut self, st: &mut CreateState) -> Option<PathBuf> {
        let project = st.project.as_mut()?;
        if let Some(picture) = &st.last_picture {
            project.set_preview(picture);
        }
        let (bundle, path) = project.take_save(&paths::scenes_dir());
        if let Some(saver) = &st.saver {
            saver.wait();
        }
        let saved = std::fs::create_dir_all(paths::scenes_dir())
            .map_err(anyhow::Error::from)
            .and_then(|()| Ok(bundle.save(&path)?));
        if let Err(err) = saved {
            tracing::error!(%err, "scène non enregistrée");
            st.problem = Some(format!("{err:#}"));
            return None;
        }
        if self.library.find(&path).ok().flatten().is_none() {
            self.import(std::slice::from_ref(&path));
        } else {
            st.stale_card = true;
        }
        Some(path)
    }

    /// Hors de l'onglet : enregistre ce qui attendait, et remet la carte de la scène à jour.
    pub(super) fn refresh_card(&mut self) {
        let waiting = self
            .create
            .project
            .as_ref()
            .is_some_and(|p| p.is_dirty() || (self.create.stale_card && p.path.is_some()));
        if !waiting {
            return;
        }
        let mut st = std::mem::take(&mut self.create);
        let saved = self.save_now(&mut st);
        st.stale_card = false;
        self.create = st;
        if let Some(path) = saved
            && let Ok(Some(id)) = self.library.find(&path)
        {
            self.worker.submit(id, path);
        }
    }

    // --- page de départ -----------------------------------------------------------------

    fn start_page(&mut self, ctx: &egui::Context, st: &mut CreateState) {
        let lang = self.config.language;
        if !st.worlds_asked {
            st.worlds_asked = true;
            for s in presets::STARTERS {
                let bundle = Bundle {
                    scene: s.scene(),
                    ..Bundle::default()
                };
                st.preview(ctx).request_thumb(s.world, bundle);
            }
        }
        if let Some(preview) = &st.preview {
            for (key, picture) in preview.take_thumbs() {
                let texture = ctx.load_texture(
                    format!("monde-{key}"),
                    color_image(&picture),
                    egui::TextureOptions::LINEAR,
                );
                st.worlds.insert(key, texture);
            }
        }
        let mut open: Option<PathBuf> = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.add_space(8.0);
                    ui.heading(w::TITLE.get(lang));
                    ui.label(w::INTRO.get(lang));
                    if let Some(problem) = &st.problem {
                        ui.colored_label(Color32::from_rgb(230, 120, 90), problem);
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let big = |text: &str| {
                            egui::Button::new(RichText::new(text).size(16.0))
                                .min_size(Vec2::new(210.0, 40.0))
                        };
                        if ui
                            .add(
                                big(&format!("🖼  {}", w::FROM_PICTURE.get(lang)))
                                    .fill(ACCENT.gamma_multiply(0.35)),
                            )
                            .clicked()
                        {
                            open = dialog::pick_picture(w::FROM_PICTURE.get(lang));
                        }
                        if ui
                            .add(big(&format!("🌄  {}", w::FROM_SAMPLE.get(lang))))
                            .clicked()
                        {
                            st.open_later(ctx, || {
                                wp_scene::sample::scene(2560, 1440)
                                    .map(|mut bundle| {
                                        bundle.scene.canvas = Some(Canvas::new(2560, 1440));
                                        Project::new(bundle, None)
                                    })
                                    .map_err(|err| err.to_string())
                            });
                        }
                    });
                    if st.opening.is_some() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(self.texts().loading);
                        });
                    } else {
                        ui.weak(w::DROP.get(lang));
                    }
                    ui.add_space(14.0);

                    self.search_ui(ui, ctx, st, lang);
                    ui.add_space(14.0);

                    ui.heading(w::WORLDS.get(lang));
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for s in presets::STARTERS {
                            let clicked = tile(ui, st.worlds.get(s.world), s.name.get(lang));
                            if clicked {
                                let scene = s.scene();
                                let mut project = Project::new(
                                    Bundle {
                                        scene,
                                        ..Bundle::default()
                                    },
                                    None,
                                );
                                project.bundle.scene.title = s.name.get(lang).to_owned();
                                self.open_project(project);
                            }
                        }
                    });
                    for (kind, title, limit) in [
                        (MediaKind::Scene, w::MY_SCENES, 60),
                        (MediaKind::Image, w::FROM_LIBRARY, 24),
                    ] {
                        let entries: Vec<VideoEntry> = self
                            .entries
                            .iter()
                            .filter(|e| e.kind() == kind && e.path.exists())
                            .take(limit)
                            .cloned()
                            .collect();
                        if entries.is_empty() {
                            continue;
                        }
                        ui.add_space(14.0);
                        ui.heading(title.get(lang));
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for e in &entries {
                                let texture = self.texture(ctx, e.id);
                                if tile(ui, texture.as_ref(), &e.title) {
                                    open = Some(e.path.clone());
                                }
                            }
                        });
                    }
                    ui.add_space(20.0);
                });
        });
        if let Some(path) = open {
            self.create = std::mem::take(st);
            self.open_in_create(&path);
            *st = std::mem::take(&mut self.create);
        }
    }

    // --- atelier ------------------------------------------------------------------------

    fn workshop(&mut self, ctx: &egui::Context, st: &mut CreateState) {
        let lang = self.config.language;
        let mut close = false;
        self.shortcuts(ctx, st);
        self.workshop_bar(ctx, st, &mut close);
        self.request_bar(ctx, st, lang);
        let models = self.models_dir();
        super::create_panels::catalog_panel(ctx, st, &models, lang);
        super::create_panels::side_panel(ctx, st, lang);
        self.stage_panel(ctx, st, lang);

        let busy =
            ctx.input(|i| i.pointer.any_down()) || super::create_frame::is_scrolling(ctx, st);
        if let Some(project) = &mut st.project {
            project.track(busy);
            if project.save_due() && !busy {
                let new = project.path.is_none();
                if new {
                    let _ = std::fs::create_dir_all(paths::scenes_dir());
                    self.save_now(st);
                } else {
                    let (bundle, path) = project.take_save(&paths::scenes_dir());
                    st.stale_card = true;
                    st.saver
                        .get_or_insert_with(|| Saver::spawn(ctx.clone()))
                        .save(bundle, path);
                }
            } else if project.is_dirty() {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }
        if close {
            self.create = std::mem::take(st);
            self.close_project();
            *st = std::mem::take(&mut self.create);
        }
    }

    fn shortcuts(&self, ctx: &egui::Context, st: &mut CreateState) {
        if ctx.wants_keyboard_input() || st.waiting_key {
            return;
        }
        let Some(project) = &mut st.project else {
            return;
        };
        let (undo, redo) = ctx.input(|i| {
            let ctrl = i.modifiers.command;
            (
                ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                ctrl && (i.key_pressed(egui::Key::Y)
                    || i.modifiers.shift && i.key_pressed(egui::Key::Z)),
            )
        });
        if undo {
            project.undo();
        }
        if redo {
            project.redo();
        }
        // Touches de la scène : l'aperçu réagit comme le bureau.
        for (i, code) in project.bundle.scene.keys.iter().enumerate() {
            if let Some(key) = super::create_panels::key_of(*code)
                && ctx.input(|i| i.key_pressed(key))
                && let Some(preview) = &st.preview
            {
                preview.press(i);
            }
        }
    }

    fn workshop_bar(&mut self, ctx: &egui::Context, st: &mut CreateState, close: &mut bool) {
        let lang = self.config.language;
        let t = self.texts();
        let monitors = self.monitors().to_vec();
        let mut apply: Option<Option<String>> = None;
        let mut copy = false;
        egui::TopBottomPanel::top("creer-barre").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                *close = ui.button(w::BACK.get(lang)).clicked();
                let Some(project) = &mut st.project else {
                    return;
                };
                ui.add(
                    egui::TextEdit::singleline(&mut project.bundle.scene.title)
                        .hint_text(w::SCENE_TITLE.get(lang))
                        .font(egui::TextStyle::Heading)
                        .desired_width(260.0),
                );
                if ui
                    .add_enabled(project.can_undo(), egui::Button::new("⟲"))
                    .on_hover_text(w::UNDO.get(lang))
                    .clicked()
                {
                    project.undo();
                }
                if ui
                    .add_enabled(project.can_redo(), egui::Button::new("⟳"))
                    .on_hover_text(w::REDO.get(lang))
                    .clicked()
                {
                    project.redo();
                }
                let saving = project.is_dirty() || st.saver.as_ref().is_some_and(Saver::busy);
                let live = project.path.as_deref().is_some_and(|p| self.is_current(p));
                if live {
                    ui.colored_label(Color32::from_rgb(90, 190, 120), w::LIVE.get(lang));
                }
                if project.path.is_some() {
                    let text = if saving { w::SAVING } else { w::SAVED };
                    ui.weak(text.get(lang));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = RichText::new(w::APPLY.get(lang)).strong();
                    if monitors.len() > 1 {
                        ui.menu_button(label, |ui| {
                            if ui.button(t.screens_all).clicked() {
                                apply = Some(None);
                                ui.close();
                            }
                            ui.separator();
                            for m in &monitors {
                                let star = if m.primary { " ★" } else { "" };
                                let (w, h) = (m.rect.width, m.rect.height);
                                if ui.button(format!("{} — {w}×{h}{star}", m.name)).clicked() {
                                    apply = Some(Some(m.key()));
                                    ui.close();
                                }
                            }
                        });
                    } else if ui.add_enabled(!live, egui::Button::new(label)).clicked() {
                        apply = Some(None);
                    }
                    copy = ui.button(w::COPY.get(lang)).clicked();
                });
            });
            ui.add_space(4.0);
        });
        if copy && self.save_now(st).is_some() {
            // La suite se fait dans la copie : l'original reste tel qu'il est.
            if let Some(project) = &mut st.project {
                let title = project.bundle.scene.title.clone();
                project.path = Some(crate::project::free_path(&paths::scenes_dir(), &title));
            }
            self.save_now(st);
        }
        if let Some(screen) = apply
            && let Some(path) = self.save_now(st)
        {
            self.run_action(CardAction::Apply(path, screen));
        }
    }

    /// Demande écrite, sous l'aperçu.
    fn request_bar(&mut self, ctx: &egui::Context, st: &mut CreateState, lang: Language) {
        egui::TopBottomPanel::bottom("creer-demande").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 210.0).max(120.0);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut st.request)
                        .hint_text(w::REQUEST_HINT.get(lang))
                        .desired_width(width),
                );
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let go = ui.button(w::REQUEST_GO.get(lang)).clicked() || enter;
                if go
                    && !st.request.trim().is_empty()
                    && let Some(project) = &mut st.project
                {
                    let done = wp_scene::request::apply(&mut project.bundle.scene, &st.request);
                    st.answer = answer(&done, lang);
                    if !done.is_empty() {
                        st.request.clear();
                    }
                    if enter {
                        edit.request_focus();
                    }
                }
                ui.toggle_value(&mut st.ai.open, format!("✨ {}", w::AI.get(lang)));
            });
            if st.ai.open {
                self.assistant_ui(ui, ctx, st, lang);
            }
            if !st.answer.is_empty() {
                ui.add(egui::Label::new(RichText::new(&st.answer).weak()).wrap());
            }
            ui.add_space(6.0);
        });
    }

    fn stage_panel(&mut self, ctx: &egui::Context, st: &mut CreateState, lang: Language) {
        let monitors = self.monitors().to_vec();
        let screen = monitors
            .iter()
            .find(|m| m.primary)
            .map_or((1920, 1080), |m| (m.rect.width, m.rect.height));
        #[allow(clippy::cast_precision_loss)]
        let screen = screen.0 as f32 / screen.1.max(1) as f32;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                let label = if st.paused { w::PLAY } else { w::PAUSE };
                if ui.button(label.get(lang)).clicked() {
                    st.paused = !st.paused;
                }
                ui.toggle_value(&mut st.compare, w::COMPARE.get(lang));
                let sound = st
                    .project
                    .as_ref()
                    .is_some_and(|p| p.bundle.scene.needs_sound());
                if sound {
                    ui.toggle_value(&mut st.fake_music, w::FAKE_MUSIC.get(lang));
                }
                if let Some(error) = st.preview.as_ref().and_then(ScenePreview::error) {
                    ui.colored_label(
                        Color32::from_rgb(230, 120, 90),
                        format!("{} : {error}", w::PREVIEW_FAILED.get(lang)),
                    );
                }
            });
            super::create_frame::bar(ui, st, &monitors, lang);
            // L'aperçu a la forme du cadre, ou celle de l'écran.
            let aspect = super::create_frame::aspect(st, screen);
            ui.add_space(4.0);
            let room = (ui.available_size() - Vec2::new(0.0, 26.0)).max(Vec2::splat(64.0));
            let (outer, size) = super::create_frame::layout(st, room, aspect);
            // Écran très large : l'aperçu reste au milieu de la place disponible.
            ui.add_space(((room.y - outer.y) / 2.0).clamp(0.0, 160.0));
            ui.vertical_centered(|ui| {
                let (outer, rect, response) = super::create_frame::allocate(ui, outer, size);
                ui.painter().rect_filled(outer, 4.0, Color32::from_gray(16));
                super::create_frame::picture_around(ui, st, outer, rect);
                self.show_preview(ctx, st, rect, aspect);
                if let Some(texture) = &st.texture {
                    ui.painter().image(
                        texture.id(),
                        rect,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        self.texts().loading,
                        egui::FontId::proportional(16.0),
                        Color32::GRAY,
                    );
                }
                tools_on_preview(ui, st, rect, &response, aspect);
                super::create_frame::tool(ui, st, outer, rect, &response);
                let hint = match st.project.as_ref().map(|p| &p.tool) {
                    Some(Tool::Paint { .. }) => w::PAINT_HELP.get(lang),
                    Some(Tool::Points { .. }) => w::POINTS_HELP.get(lang),
                    Some(Tool::Frame) => w::FRAME_TOOL_HINT.get(lang),
                    _ => "",
                };
                ui.weak(hint);
            });
        });
    }

    /// Envoie la scène au fil d'aperçu et reprend sa dernière image.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn show_preview(&self, ctx: &egui::Context, st: &mut CreateState, rect: Rect, aspect: f32) {
        // Taille par paliers : redimensionner la fenêtre ne recrée pas tout à chaque image.
        let wide = (rect.width() * ctx.pixels_per_point()).clamp(320.0, PREVIEW_WIDTH);
        let wide = ((wide / 64.0).round() * 64.0).max(320.0);
        let size = (wide as u32, ((wide / aspect).round() as u32).max(64));
        let playing_tool = st.project.as_ref().is_some_and(|p| p.tool == Tool::Play);
        let mouse = ctx
            .input(|i| i.pointer.hover_pos())
            .filter(|p| playing_tool && rect.contains(*p))
            .map(|p| {
                (
                    (p.x - rect.left()) / rect.width(),
                    (p.y - rect.top()) / rect.height(),
                )
            });
        let Some(project) = &st.project else { return };
        let mut bundle = project.bundle.clone();
        let mut version = project.version * 2;
        if st.compare {
            for layer in &mut bundle.scene.layers {
                layer.on = false;
            }
            version += 1;
        }
        let order = Order {
            bundle,
            version,
            images: project.images,
            size,
            playing: !st.paused,
            fake_music: st.fake_music,
            mouse,
        };
        let preview = st.preview(ctx);
        preview.show(order);
        let image = preview.take_image();
        if let Some(picture) = image {
            let color = color_image(&picture);
            match &mut st.texture {
                Some(texture) => texture.set(color, egui::TextureOptions::LINEAR),
                None => {
                    st.texture =
                        Some(ctx.load_texture("apercu-scene", color, egui::TextureOptions::LINEAR));
                }
            }
            if !st.compare {
                st.last_picture = Some(picture);
            }
        }
    }
}

impl UiApp {
    /// « Réglages rapides » d'une scène de la bibliothèque : agit en direct sur le bureau.
    pub(super) fn open_quick_settings(&mut self, path: &Path) {
        match Project::open(path) {
            Ok(project) => self.create.quick = Some(project),
            Err(err) => tracing::warn!(%err, "scène illisible"),
        }
    }

    pub(super) fn quick_settings_window(&mut self, ctx: &egui::Context) {
        let Some(mut project) = self.create.quick.take() else {
            return;
        };
        let lang = self.config.language;
        let mut open = true;
        egui::Window::new(format!(
            "{} — {}",
            w::TAB_USER.get(lang),
            project.bundle.scene.title
        ))
        .collapsible(false)
        .default_width(340.0)
        .open(&mut open)
        .show(ctx, |ui| {
            super::create_panels::user_ui(ui, &mut project.bundle.scene, lang);
        });
        let busy = ctx.input(|i| i.pointer.any_down());
        project.track(busy);
        if project.is_dirty() && (project.save_due() || !open) {
            let (bundle, path) = project.take_save(&paths::scenes_dir());
            self.create
                .saver
                .get_or_insert_with(|| Saver::spawn(ctx.clone()))
                .save(bundle, path);
        } else if project.is_dirty() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
        if open {
            self.create.quick = Some(project);
        }
    }

    /// Fenêtre fermée : rien ne doit se perdre.
    pub(super) fn close_create(&mut self) {
        self.close_project();
        if let Some(saver) = &self.create.saver {
            saver.wait();
        }
    }
}

/// Range ce que la détection a trouvé dans la scène, et le dit en une phrase.
fn put_found(project: &mut Project, found: Vec<Found>, animate: bool, lang: Language) -> String {
    let (mut sure, mut unsure) = (Vec::new(), Vec::new());
    for f in found {
        let name = if f.subject == Subject::Custom {
            w::TAIL.get(lang)
        } else {
            f.subject.label().get(lang)
        };
        match f.place {
            Place::Area(mask) => {
                project.put_area(f.subject, name, mask, !f.sure);
            }
            Place::Points(points) => project.put_points(f.subject, name, points, !f.sure),
        }
        if f.sure { &mut sure } else { &mut unsure }.push(name);
    }
    if sure.is_empty() && unsure.is_empty() {
        return w::DETECT_NOTHING.get(lang).to_owned();
    }
    if animate {
        presets::animate(&mut project.bundle.scene, presets::Style::Natural);
    }
    let mut parts = Vec::new();
    if !sure.is_empty() {
        parts.push(format!(
            "{} : {}",
            w::DETECT_FOUND.get(lang),
            sure.join(", ")
        ));
    }
    if !unsure.is_empty() {
        parts.push(format!(
            "{} : {}",
            w::DETECT_UNSURE.get(lang),
            unsure.join(", ")
        ));
    }
    parts.join(" · ")
}

/// Ce que la demande écrite a fait, en une phrase.
fn answer(done: &wp_scene::request::Outcome, lang: Language) -> String {
    let names = |ids: &[String]| {
        ids.iter()
            .filter_map(|id| {
                wp_scene::catalog::effect(id)
                    .map(|e| e.name)
                    .or_else(|| presets::MOODS.iter().find(|m| m.id == id).map(|m| m.name))
            })
            .map(|n| n.get(lang))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if done.is_empty() {
        return w::REQUEST_NOTHING.get(lang).to_owned();
    }
    let mut parts = Vec::new();
    let added: Vec<String> = done.moods.iter().chain(&done.added).cloned().collect();
    if !added.is_empty() {
        parts.push(format!(
            "{} : {}",
            w::REQUEST_ADDED.get(lang),
            names(&added)
        ));
    }
    if !done.removed.is_empty() {
        parts.push(format!(
            "{} : {}",
            w::REQUEST_REMOVED.get(lang),
            names(&done.removed)
        ));
    }
    if !done.need_zone.is_empty() {
        parts.push(format!(
            "{} : {}",
            w::REQUEST_ZONE.get(lang),
            names(&done.need_zone)
        ));
    }
    if !done.unknown.is_empty() {
        parts.push(format!(
            "{} : {}",
            w::REQUEST_UNKNOWN.get(lang),
            done.unknown.join(", ")
        ));
    }
    parts.join(" · ")
}

/// Vignette cliquable avec son nom dessous.
pub(super) fn tile(ui: &mut egui::Ui, texture: Option<&egui::TextureHandle>, name: &str) -> bool {
    const SIZE: Vec2 = Vec2::new(200.0, 112.5);
    let mut clicked = false;
    // Taille annoncée d'avance : c'est ce qui fait passer les vignettes à la ligne.
    let room = Vec2::new(SIZE.x, SIZE.y + 30.0);
    ui.allocate_ui_with_layout(room, egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(SIZE.x);
        let (rect, response) = ui.allocate_exact_size(SIZE, Sense::click());
        ui.painter().rect_filled(rect, 6.0, Color32::from_gray(28));
        if let Some(texture) = texture {
            egui::Image::new(texture)
                .fit_to_exact_size(SIZE)
                .corner_radius(6.0)
                .paint_at(ui, rect);
        }
        if response.hovered() {
            ui.painter().rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(2.0_f32, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        clicked = response.clicked();
        ui.add(egui::Label::new(name).truncate());
        ui.add_space(6.0);
    });
    clicked
}

/// Pinceau, points et souris sur l'aperçu.
fn tools_on_preview(
    ui: &egui::Ui,
    st: &mut CreateState,
    rect: Rect,
    response: &egui::Response,
    aspect: f32,
) {
    let Some(project) = &mut st.project else {
        return;
    };
    let world = project.bundle.scene.world().is_some();
    let picture_aspect = if world {
        aspect
    } else {
        project.picture_aspect()
    };
    let view = framing::view(&project.bundle.scene, aspect, picture_aspect);
    let to_picture = |p: Pos2| {
        (
            (p.x - rect.left()) / rect.width() * view[0] + view[2],
            (p.y - rect.top()) / rect.height() * view[1] + view[3],
        )
    };
    let to_screen = |x: f32, y: f32| {
        Pos2::new(
            rect.left() + (x - view[2]) / view[0] * rect.width(),
            rect.top() + (y - view[3]) / view[1] * rect.height(),
        )
    };
    let tall = rect.height() / view[1];
    let painter = ui.painter().with_clip_rect(rect);

    // Zone en couleur : celle qu'on peint, ou celle survolée dans la liste.
    let shown = match &project.tool {
        Tool::Paint { zone, .. } => Some(zone.clone()),
        _ => st.hovered_zone.take(),
    };
    if let Some(id) = &shown
        && let Some(mask) = project.bundle.areas.get(id)
    {
        if st
            .overlay
            .as_ref()
            .is_none_or(|(z, v, _)| z != id || *v != project.images)
        {
            let image = overlay(mask);
            let texture = match st.overlay.take() {
                Some((_, _, mut texture)) => {
                    texture.set(image, egui::TextureOptions::LINEAR);
                    texture
                }
                None => ui
                    .ctx()
                    .load_texture("zone", image, egui::TextureOptions::LINEAR),
            };
            st.overlay = Some((id.clone(), project.images, texture));
        }
        if let Some((_, _, texture)) = &st.overlay {
            let picture = Rect::from_two_pos(to_screen(0.0, 0.0), to_screen(1.0, 1.0));
            let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            painter.image(texture.id(), picture, whole, Color32::WHITE);
        }
    }
    let points = match &project.tool {
        Tool::Points { zone } => Some(zone.clone()),
        _ => shown,
    };
    if let Some(zone) = points.and_then(|id| project.bundle.scene.zone(&id).cloned()) {
        for p in &zone.points {
            let radius = Vec2::new(p.radius, p.radius * p.ratio) * tall;
            painter.add(egui::Shape::ellipse_stroke(
                to_screen(p.x, p.y),
                radius,
                egui::Stroke::new(2.0_f32, ACCENT),
            ));
            painter.circle_filled(to_screen(p.x, p.y), 3.0, Color32::WHITE);
        }
    }

    let pointer = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos());
    // Dès l'appui : egui n'annonce un glissement qu'après quelques points, ce qui coupait
    // le début du trait et faisait manquer le point visé.
    let on_preview = response.is_pointer_button_down_on();
    let held = |button| on_preview && ui.input(|i| i.pointer.button_down(button));
    match project.tool.clone() {
        // Voir `create_frame::tool`.
        Tool::Frame => {}
        Tool::Play => {
            if response.clicked()
                && let (Some(p), Some(preview)) = (pointer, &st.preview)
            {
                preview.click((
                    (p.x - rect.left()) / rect.width(),
                    (p.y - rect.top()) / rect.height(),
                ));
            }
        }
        Tool::Paint { zone, erase } => {
            if response.hovered() {
                let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                project.brush = (project.brush * (wheel * 0.002).exp()).clamp(0.004, 0.4);
            }
            let secondary = held(egui::PointerButton::Secondary) || response.secondary_clicked();
            let primary = held(egui::PointerButton::Primary) || response.clicked();
            if let Some(p) = pointer {
                if primary || secondary {
                    let at = to_picture(p);
                    if secondary && !erase {
                        project.tool = Tool::Paint {
                            zone: zone.clone(),
                            erase: true,
                        };
                    }
                    project.paint(st.stroke.unwrap_or(at), at);
                    project.tool = Tool::Paint { zone, erase };
                    st.stroke = Some(at);
                } else {
                    st.stroke = None;
                }
                let color = if erase || secondary {
                    Color32::from_rgb(255, 140, 120)
                } else {
                    Color32::WHITE
                };
                painter.circle_stroke(p, project.brush * tall, egui::Stroke::new(1.5_f32, color));
            }
        }
        Tool::Points { zone } => {
            let Some(p) = pointer else { return };
            let at = to_picture(p);
            let held = held(egui::PointerButton::Primary);
            if st.dragged.is_none() && (held || response.clicked()) {
                st.dragged = project.grab_point(&zone, at, picture_aspect);
            }
            let target = project.bundle.scene.zones.iter_mut().find(|z| z.id == zone);
            if let Some(target) = target {
                if held && let Some(point) = st.dragged.and_then(|i| target.points.get_mut(i)) {
                    (point.x, point.y) = (at.0.clamp(0.0, 1.0), at.1.clamp(0.0, 1.0));
                }
                if response.secondary_clicked() && target.points.len() > 1 {
                    let far =
                        |a: &wp_scene::Point| ((a.x - at.0) * picture_aspect).hypot(a.y - at.1);
                    let nearest = (0..target.points.len())
                        .min_by(|a, b| far(&target.points[*a]).total_cmp(&far(&target.points[*b])));
                    if let Some(i) = nearest {
                        target.points.remove(i);
                    }
                }
            }
            if !held {
                st.dragged = None;
            }
        }
    }
}

/// Zone colorée, à moitié de sa définition (elle est redessinée à chaque coup de pinceau).
fn overlay(mask: &wp_scene::Mask) -> egui::ColorImage {
    let (w, h) = (mask.width.div_ceil(2), mask.height.div_ceil(2));
    let mut pixels = Vec::with_capacity(w as usize * h as usize);
    for y in 0..h {
        for x in 0..w {
            let v = u16::from(mask.get(x * 2, y * 2));
            let alpha = u8::try_from(v * 120 / 255).unwrap_or(120);
            pixels.push(Color32::from_rgba_unmultiplied(70, 150, 255, alpha));
        }
    }
    egui::ColorImage::new([w as usize, h as usize], pixels)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Vec2 = Vec2::new(800.0, 450.0);

    /// Atelier sans fenêtre : l'aperçu occupe tout l'écran, on y promène un pointeur.
    struct Bench {
        ctx: egui::Context,
        st: CreateState,
        time: f64,
        cadre: Rect,
    }

    impl Bench {
        fn new() -> Self {
            let mut st = CreateState::default();
            let bundle = wp_scene::sample::scene(640, 360).unwrap();
            st.open(Project::new(bundle, None));
            let mut bench = Self {
                ctx: egui::Context::default(),
                st,
                time: 0.0,
                cadre: Rect::NOTHING,
            };
            bench.frame(Vec::new());
            bench
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
                time: Some(self.time),
                events,
                ..egui::RawInput::default()
            };
            let (st, cadre) = (&mut self.st, &mut self.cadre);
            let _ = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        use super::super::create_frame as cf;
                        let aspect = cf::aspect(st, SIZE.x / SIZE.y);
                        let (outer, size) = cf::layout(st, SIZE, aspect);
                        let (outer, rect, response) = cf::allocate(ui, outer, size);
                        cf::picture_around(ui, st, outer, rect);
                        tools_on_preview(ui, st, rect, &response, aspect);
                        cf::tool(ui, st, outer, rect, &response);
                        *cadre = rect;
                    });
            });
            let busy = self.ctx.input(|i| i.pointer.any_down())
                || super::super::create_frame::is_scrolling(&self.ctx, &self.st);
            self.st.project.as_mut().unwrap().track(busy);
        }

        fn button(at: (f32, f32), button: egui::PointerButton, pressed: bool) -> egui::Event {
            egui::Event::PointerButton {
                pos: at.into(),
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }
        }

        fn drag(&mut self, button: egui::PointerButton, path: &[(f32, f32)]) {
            self.frame(vec![egui::Event::PointerMoved(path[0].into())]);
            self.frame(vec![Self::button(path[0], button, true)]);
            for p in path {
                self.frame(vec![egui::Event::PointerMoved((*p).into())]);
            }
            self.frame(vec![Self::button(path[path.len() - 1], button, false)]);
            self.frame(Vec::new());
        }

        fn project(&mut self) -> &mut Project {
            self.st.project.as_mut().unwrap()
        }

        fn mask(&mut self, zone: &str, x: f32, y: f32) -> u8 {
            let mask = &self.project().bundle.areas[zone];
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                clippy::cast_precision_loss
            )]
            mask.get(
                (x * mask.width as f32) as u32,
                (y * mask.height as f32) as u32,
            )
        }
    }

    #[test]
    fn the_brush_paints_erases_and_is_undone_in_one_step() {
        let mut b = Bench::new();
        // Bas de l'image : de l'eau, pas du ciel.
        assert_eq!(b.mask("sky", 0.5, 0.9), 0);
        b.project().tool = Tool::Paint {
            zone: "sky".into(),
            erase: false,
        };
        let path = [
            (300.0, 405.0),
            (350.0, 405.0),
            (400.0, 405.0),
            (450.0, 405.0),
        ];
        b.drag(egui::PointerButton::Primary, &path);
        assert!(b.mask("sky", 0.5, 0.9) > 200, "le pinceau n'a rien peint");
        assert!(b.mask("sky", 0.41, 0.9) > 200, "trait interrompu");

        // Clic droit : gomme, sans changer d'outil.
        b.drag(egui::PointerButton::Secondary, &path[2..]);
        assert!(b.mask("sky", 0.5, 0.9) < 60, "le clic droit ne gomme pas");
        assert!(matches!(b.project().tool, Tool::Paint { erase: false, .. }));

        b.project().undo();
        assert!(b.mask("sky", 0.5, 0.9) > 200);
        b.project().undo();
        assert_eq!(
            b.mask("sky", 0.5, 0.9),
            0,
            "un trait = une seule annulation"
        );
        assert!(!b.project().can_undo());
    }

    #[test]
    fn the_picture_is_moved_and_resized_inside_a_chosen_frame() {
        let mut b = Bench::new();
        // Image 16:9 dans un cadre 16:9, montré à 80 % au milieu de l'aperçu.
        b.project().set_canvas(Some((1920, 1080)));
        b.project().track(false);
        b.project().tool = Tool::Frame;
        b.frame(Vec::new());
        let frame = Rect::from_center_size(Pos2::new(400.0, 225.0), Vec2::new(640.0, 360.0));
        assert_eq!(b.cadre, frame);
        let placed = |b: &mut Bench| b.project().placed().unwrap();

        // Glisser de 64 points = un dixième du cadre.
        b.drag(
            egui::PointerButton::Primary,
            &[(400.0, 200.0), (430.0, 200.0), (464.0, 200.0)],
        );
        let place = placed(&mut b);
        assert!((place.x - 0.1).abs() < 0.002, "{place:?}");
        assert!(place.y.abs() < 0.002 && (place.width - 1.0).abs() < 0.002);
        // Un geste, une annulation.
        b.project().undo();
        b.project().track(false);
        assert!(placed(&mut b).x.abs() < 0.002);

        // Presque au bord : l'image s'y colle.
        b.drag(
            egui::PointerButton::Primary,
            &[(400.0, 200.0), (440.0, 200.0), (404.0, 203.0)],
        );
        let place = placed(&mut b);
        assert!(place.x.abs() < 1e-3 && place.y.abs() < 1e-3, "{place:?}");

        // Coin bas droit ramené au milieu : moitié plus petite, coin opposé en place.
        b.drag(
            egui::PointerButton::Primary,
            &[(720.0, 405.0), (600.0, 340.0), (400.0, 225.0)],
        );
        let place = placed(&mut b);
        assert!((place.width - 0.5).abs() < 0.005, "{place:?}");
        assert!(place.x.abs() < 0.005 && place.y.abs() < 0.005, "{place:?}");

        // Molette : agrandit autour de la souris, un seul geste.
        b.frame(vec![egui::Event::PointerMoved((240.0, 135.0).into())]);
        for _ in 0..4 {
            b.frame(vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, 60.0),
                modifiers: egui::Modifiers::NONE,
            }]);
        }
        for _ in 0..30 {
            b.frame(Vec::new());
        }
        let place = placed(&mut b);
        assert!(place.width > 0.6, "{place:?}");
        // La souris est au quart du cadre, donc au milieu de l'image.
        let under = (0.25 - place.x) / place.width;
        assert!(
            (under - 0.5).abs() < 0.01,
            "le point visé a bougé : {under}"
        );
        b.project().undo();
        assert!((placed(&mut b).width - 0.5).abs() < 0.005);
    }

    #[test]
    fn a_click_with_the_frame_tool_changes_nothing() {
        let mut b = Bench::new();
        b.project().set_canvas(Some((1080, 1920)));
        b.project().track(false);
        b.project().tool = Tool::Frame;
        b.frame(Vec::new());
        let before = b.project().bundle.scene.clone();
        b.drag(egui::PointerButton::Primary, &[(400.0, 200.0)]);
        assert_eq!(b.project().bundle.scene, before);
    }

    #[test]
    fn points_are_dragged_added_and_removed_with_the_mouse() {
        let mut b = Bench::new();
        b.project().tool = Tool::Points {
            zone: "lune".into(),
        };
        let moon = b.project().bundle.scene.zone("lune").unwrap().points[0];
        let at = (moon.x * SIZE.x, moon.y * SIZE.y);
        b.drag(
            egui::PointerButton::Primary,
            &[at, (at.0 - 40.0, at.1 + 20.0), (at.0 - 80.0, at.1 + 45.0)],
        );
        let points = &b.project().bundle.scene.zone("lune").unwrap().points;
        assert_eq!(points.len(), 1);
        assert!((points[0].x - (moon.x - 0.1)).abs() < 0.02, "{points:?}");
        assert!((points[0].y - (moon.y + 0.1)).abs() < 0.02, "{points:?}");

        // Clic loin de tout point : un nouveau, retiré ensuite par un clic droit.
        b.drag(egui::PointerButton::Primary, &[(100.0, 400.0)]);
        assert_eq!(
            b.project().bundle.scene.zone("lune").unwrap().points.len(),
            2
        );
        b.drag(egui::PointerButton::Secondary, &[(100.0, 400.0)]);
        let left = &b.project().bundle.scene.zone("lune").unwrap().points;
        assert_eq!(left.len(), 1);
        assert!(left[0].x > 0.3, "c'est le mauvais point qui est parti");
    }
}
