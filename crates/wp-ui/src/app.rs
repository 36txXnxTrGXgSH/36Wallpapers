//! Application egui : onglets Accueil, Bibliothèque, Créer, Capture et Paramètres.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Context as _;
use eframe::egui::{self, Color32, RichText, Sense, Vec2};
use wp_core::config::Config;
use wp_core::i18n::{Language, Texts};
use wp_core::library::{self, AnalysisStatus, Category, Library, Query, SortKey, VideoEntry};
use wp_core::media::{self, Aspect, MediaKind};
use wp_core::paths;
use wp_ffi::monitors::Monitor;
use wp_system::{autostart, dialog};

use capture_tab::{CaptureState, RECORD_RED};
// Onglet Capture : module enfant, pour accéder à l'état de la fenêtre.
#[path = "capture_tab.rs"]
mod capture_tab;
#[path = "create.rs"]
mod create;
#[path = "create_assistant.rs"]
mod create_assistant;
#[path = "create_frame.rs"]
mod create_frame;
#[path = "create_panels.rs"]
mod create_panels;
#[path = "create_search.rs"]
mod create_search;
#[path = "create_settings.rs"]
mod create_settings;
#[path = "create_words.rs"]
mod create_words;
#[path = "editor.rs"]
mod editor;
#[path = "home.rs"]
mod home;
#[path = "info.rs"]
mod info;
#[path = "tools.rs"]
mod tools;

use crate::thumbs;
use crate::worker::Worker;

/// Taille d'une carte de la grille (points logiques).
const CARD_WIDTH: f32 = 240.0;
const THUMB_SIZE: Vec2 = Vec2::new(CARD_WIDTH, CARD_WIDTH * 9.0 / 16.0);
const CARD_SPACING: f32 = 12.0;
/// Fréquence de relecture de `config.toml` (modifiée aussi par l'icône de notification).
const CONFIG_POLL: Duration = Duration::from_secs(1);
const ACCENT: Color32 = Color32::from_rgb(120, 170, 255);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Home,
    Library,
    Create,
    Capture,
    Settings,
}

/// Action demandée depuis une carte (appliquée après le dessin de la grille).
#[derive(Debug, Clone)]
enum CardAction {
    /// Appliquer sur tous les écrans (`None`) ou sur un écran (clé).
    Apply(PathBuf, Option<String>),
    Edit(i64),
    ToggleFavorite(i64, bool),
    EditTags(i64, String),
    ShowInFolder(PathBuf),
    ExportVideo(i64),
    Info(i64),
    /// Animer une image (ou reprendre une scène) dans l'onglet Créer.
    Create(PathBuf),
    /// Réglages mis en avant d'une scène.
    QuickSettings(PathBuf),
    ExportPack(i64),
    Highlights(i64),
    Remove(i64),
}

/// Retrait d'une vidéo en attente de confirmation.
struct RemoveConfirm {
    id: i64,
    title: String,
    path: PathBuf,
    /// Envoyer aussi le fichier à la corbeille (coché d'office pour les captures).
    trash: bool,
}

/// État de la fenêtre.
pub struct UiApp {
    config: Config,
    config_path: PathBuf,
    config_mtime: Option<SystemTime>,
    last_config_poll: Instant,
    library: Library,
    entries: Vec<VideoEntry>,
    query: Query,
    tab: Tab,
    textures: HashMap<i64, egui::TextureHandle>,
    /// Vignettes absentes ou illisibles (pour ne pas réessayer à chaque image).
    missing_textures: HashSet<i64>,
    worker: Worker,
    tag_editor: Option<(i64, String)>,
    /// Retrait en attente de confirmation.
    remove_confirm: Option<RemoveConfirm>,
    /// Réglage du son modifié, pas encore enregistré (envoi limité à ~7 par seconde).
    audio_dirty: bool,
    audio_pushed: Option<Instant>,
    /// Écrans branchés (relus toutes les 2 s).
    monitors: Vec<Monitor>,
    monitors_at: Option<Instant>,
    /// Programme dont le bureau cache le nôtre (relu de temps en temps sur l'Accueil).
    cover: home::Cover,
    /// Filtre « adapté à l'écran » (clé d'écran).
    fits_screen: Option<String>,
    /// Écran pour lequel on choisit un fond dans la bibliothèque (depuis l'Accueil).
    library_target: Option<String>,
    /// Contexte egui (pour lancer des tâches depuis les actions).
    ctx: egui::Context,
    /// Vérification des pistes audio déjà lancée (une fois par ouverture).
    audio_check_started: bool,
    /// Tâches en arrière-plan (export, pack, moments forts, sauvegarde).
    jobs: Vec<crate::jobs::Job>,
    /// Dernier fichier produit (bouton « Afficher »).
    last_output: Option<PathBuf>,
    export_dialog: Option<tools::ExportDialog>,
    /// Fenêtre « Infos » ouverte.
    info_view: Option<info::InfoView>,
    highlights: Option<tools::HighlightsView>,
    restore_confirm: Option<(PathBuf, wp_core::backup::Manifest)>,
    /// Nom lisible des écrans déjà vus (clé → « ECRAN34UW »).
    screen_names: HashMap<String, String>,
    autostart: bool,
    exe: PathBuf,
    /// Message temporaire en bas de fenêtre.
    notice: Option<(String, Instant)>,
    capture: CaptureState,
    /// Raccourcis en cours de saisie (enregistrés dès qu'ils sont valides).
    hotkey_draft: Option<wp_core::config::HotkeyConfig>,
    /// Vidéo en cours d'édition (remplace la grille de l'onglet Bibliothèque).
    editor: Option<editor::EditorState>,
    /// Scène ouverte dans l'onglet Créer.
    create: create::CreateState,
    frame_preview: crate::worker::FramePreview,
}

impl UiApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> anyhow::Result<Self> {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        install_fallback_fonts(&cc.egui_ctx);
        let library =
            Library::open(&paths::library_path()).context("ouverture de la bibliothèque")?;
        let mut app = Self::with(&cc.egui_ctx, paths::config_path(), library)?;
        for m in wp_ffi::monitors::enumerate().unwrap_or_default() {
            app.screen_names.insert(m.key(), m.name);
        }
        // La vidéo choisie depuis l'icône rejoint la bibliothèque.
        if let Some(video) = app.config.video.clone() {
            app.import(&[video]);
        }
        app.reload_entries();
        // Reprend les analyses interrompues et régénère les vignettes supprimées.
        for entry in &app.entries {
            let thumb_missing =
                entry.status == AnalysisStatus::Done && !thumbs::path_for(entry.id).exists();
            if (entry.status == AnalysisStatus::Pending || thumb_missing) && entry.path.exists() {
                app.worker.submit(entry.id, entry.path.clone());
            }
        }
        Ok(app)
    }

    /// Fenêtre prête à dessiner, sans rien lire d'autre que `config_path`.
    fn with(ctx: &egui::Context, config_path: PathBuf, library: Library) -> anyhow::Result<Self> {
        let config = Config::load(&config_path).unwrap_or_default();
        Ok(Self {
            config_mtime: mtime(&config_path),
            config,
            config_path,
            last_config_poll: Instant::now(),
            library,
            entries: Vec::new(),
            query: Query {
                captures_dir: paths::captures_dir(),
                ..Query::default()
            },
            tab: Tab::Home,
            textures: HashMap::new(),
            missing_textures: HashSet::new(),
            worker: Worker::spawn(ctx.clone()),
            tag_editor: None,
            remove_confirm: None,
            screen_names: HashMap::new(),
            ctx: ctx.clone(),
            audio_check_started: false,
            jobs: Vec::new(),
            last_output: None,
            export_dialog: None,
            info_view: None,
            highlights: None,
            restore_confirm: None,
            monitors: Vec::new(),
            monitors_at: None,
            cover: home::Cover::default(),
            fits_screen: None,
            library_target: None,
            audio_dirty: false,
            audio_pushed: None,
            autostart: autostart::is_enabled(),
            exe: std::env::current_exe().context("chemin de l'exécutable")?,
            notice: None,
            capture: CaptureState::default(),
            hotkey_draft: None,
            editor: None,
            create: create::CreateState::default(),
            frame_preview: crate::worker::FramePreview::spawn(ctx.clone()),
        })
    }

    fn texts(&self) -> &'static Texts {
        self.config.language.texts()
    }

    fn reload_entries(&mut self) {
        match self.library.list() {
            Ok(entries) => self.entries = entries,
            Err(err) => tracing::error!(%err, "lecture de la bibliothèque"),
        }
        self.check_audio_tracks();
    }

    /// Médias importés avant que la bibliothèque note la piste audio : vérification une
    /// fois, en arrière-plan (lecture des en-têtes seulement).
    fn check_audio_tracks(&mut self) {
        if self.audio_check_started {
            return;
        }
        let pending: Vec<(i64, PathBuf)> = self
            .entries
            .iter()
            .filter(|e| !e.audio_known && e.status == AnalysisStatus::Done && e.path.exists())
            .map(|e| (e.id, e.path.clone()))
            .collect();
        if pending.is_empty() {
            return;
        }
        self.audio_check_started = true;
        let label = self.texts().job_audio_check.to_owned();
        let ctx = self.ctx.clone();
        self.jobs.push(crate::jobs::Job::spawn(
            label,
            &ctx,
            move |progress, cancel| {
                let mut found = Vec::new();
                for (i, (id, path)) in pending.iter().enumerate() {
                    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(meta) = wp_codec::probe(path) {
                        found.push((*id, meta.has_audio));
                    }
                    #[allow(clippy::cast_possible_truncation)]
                    progress.store(
                        ((i + 1) * 1000 / pending.len()) as u32,
                        std::sync::atomic::Ordering::Relaxed,
                    );
                }
                crate::jobs::Outcome::AudioChecked(found)
            },
        ));
    }

    /// Ajoute des fichiers (les doublons et les non-vidéos sont ignorés) et les met en analyse.
    fn import(&mut self, paths: &[PathBuf]) {
        // Dossier déposé : séquence d'images.
        for dir in paths.iter().filter(|p| p.is_dir()) {
            if !wp_codec::sequence_files(dir).is_empty() {
                let ctx = self.ctx.clone();
                self.import_sequence(&ctx, dir.clone());
            }
        }
        for pack in paths.iter().filter(|p| media::is_pack(p)) {
            let ctx = self.ctx.clone();
            self.import_pack(&ctx, pack.clone());
        }
        let paths: Vec<PathBuf> = paths
            .iter()
            .filter(|p| !media::is_pack(p))
            .cloned()
            .collect();
        let paths = paths.as_slice();
        let mut added = 0;
        for path in paths.iter().filter(|p| MediaKind::is_supported(p)) {
            match self.library.add(path) {
                Ok(Some(id)) => {
                    self.worker.submit(id, path.clone());
                    added += 1;
                }
                Ok(None) => {}
                Err(err) => tracing::error!(fichier = %path.display(), %err, "import impossible"),
            }
        }
        if added > 0 {
            tracing::info!(nombre = added, "vidéos importées");
            self.notice = Some((
                format!("+{added} {}", self.texts().videos_count),
                Instant::now(),
            ));
            self.reload_entries();
        }
    }

    /// Relit la configuration, la modifie, l'enregistre et prévient l'appli principale
    /// (lancée si elle ne tourne pas).
    fn update_config(&mut self, change: impl FnOnce(&mut Config)) {
        let mut config = Config::load(&self.config_path).unwrap_or_else(|_| self.config.clone());
        change(&mut config);
        if let Err(err) = config.save(&self.config_path) {
            tracing::error!(%err, "configuration non enregistrée");
            return;
        }
        self.config = config;
        self.config_mtime = mtime(&self.config_path);
        if !wp_ffi::ipc::notify_config_changed() {
            tracing::info!("appli principale absente : lancement");
            if let Err(err) = std::process::Command::new(&self.exe).spawn() {
                tracing::error!(%err, "lancement de l'appli principale impossible");
            }
        }
    }

    /// Reprend les changements faits ailleurs (icône de notification).
    /// Onglet demandé par l'icône (« Bibliothèque… », « Paramètres… »).
    fn poll_requested_tab(&mut self) {
        let path = paths::data_dir().join("onglet.txt");
        if let Ok(tab) = std::fs::read_to_string(&path) {
            let _ = std::fs::remove_file(&path);
            // Seconde ligne facultative : fichier à ouvrir dans l'onglet Créer.
            let mut lines = tab.lines().map(str::trim);
            let tab = lines.next().unwrap_or_default();
            if let Some(file) = lines.next().filter(|f| tab == "creer" && !f.is_empty()) {
                self.open_in_create(Path::new(file));
            }
            self.tab = match tab {
                "bibliotheque" => Tab::Library,
                "parametres" => Tab::Settings,
                "creer" => Tab::Create,
                "capture" => Tab::Capture,
                _ => Tab::Home,
            };
            self.editor = None;
        }
    }

    fn poll_config(&mut self) {
        if self.last_config_poll.elapsed() < CONFIG_POLL {
            return;
        }
        self.last_config_poll = Instant::now();
        let current = mtime(&self.config_path);
        if current != self.config_mtime {
            self.config_mtime = current;
            if let Ok(config) = Config::load(&self.config_path) {
                self.config = config;
            }
            self.autostart = autostart::is_enabled();
        }
    }

    fn apply_results(&mut self) {
        let results = self.worker.poll();
        if results.is_empty() {
            return;
        }
        for result in results {
            let saved = match &result.outcome {
                Ok(meta) => self.library.set_meta(result.id, meta),
                Err(_) => self.library.set_failed(result.id),
            };
            if let Err(err) = saved {
                tracing::error!(%err, "résultat d'analyse non enregistré");
            }
            self.textures.remove(&result.id);
            self.missing_textures.remove(&result.id);
        }
        self.reload_entries();
    }

    fn texture(&mut self, ctx: &egui::Context, id: i64) -> Option<egui::TextureHandle> {
        if let Some(texture) = self.textures.get(&id) {
            return Some(texture.clone());
        }
        if self.missing_textures.contains(&id) {
            return None;
        }
        let path = thumbs::path_for(id);
        match path.exists().then(|| thumbs::load(&path)) {
            Some(Ok(image)) => {
                let texture = ctx.load_texture(
                    format!("vignette-{id}"),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                self.textures.insert(id, texture.clone());
                Some(texture)
            }
            Some(Err(err)) => {
                tracing::warn!(%err, "vignette illisible");
                self.missing_textures.insert(id);
                None
            }
            None => {
                self.missing_textures.insert(id);
                None
            }
        }
    }

    /// Vrai si le média est affiché sur au moins un écran (fond commun ou propre).
    fn is_current(&self, path: &Path) -> bool {
        self.config
            .video
            .as_deref()
            .is_some_and(|v| same_path(v, path))
            || self
                .config
                .displays
                .iter()
                .any(|d| same_path(&d.video, path))
    }

    /// Vrai si le média est le fond commun de tous les écrans (aucun fond propre).
    fn is_everywhere(&self, path: &Path) -> bool {
        self.config.displays.is_empty()
            && self
                .config
                .video
                .as_deref()
                .is_some_and(|v| same_path(v, path))
    }

    /// Écrans branchés, relus au plus toutes les 2 s (branchements à chaud).
    fn monitors(&mut self) -> &[Monitor] {
        if self
            .monitors_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.monitors = wp_ffi::monitors::enumerate().unwrap_or_default();
            self.monitors_at = Some(Instant::now());
            for m in &self.monitors {
                self.screen_names.insert(m.key(), m.name.clone());
            }
        }
        &self.monitors
    }

    fn run_action(&mut self, action: CardAction) {
        match action {
            CardAction::Apply(path, screen) => {
                tracing::info!(fichier = %path.display(), écran = ?screen, "application du fond");
                // Réglages enregistrés dans l'éditeur pour cette vidéo (neutres sinon).
                let settings = self
                    .library
                    .find(&path)
                    .ok()
                    .flatten()
                    .and_then(|id| self.library.settings(id).ok().flatten())
                    .unwrap_or_default();
                self.update_config(|c| {
                    match &screen {
                        Some(key) => c.set_screen_wallpaper(key, path, settings),
                        None => c.set_common_wallpaper(path, settings),
                    }
                    c.active = true;
                });
                self.library_target = None;
            }
            CardAction::Edit(id) => {
                if let Some(entry) = self.entries.iter().find(|e| e.id == id).cloned() {
                    if entry.kind() == MediaKind::Scene {
                        self.open_in_create(&entry.path);
                    } else {
                        self.open_editor(&entry);
                    }
                }
            }
            CardAction::Create(path) => self.open_in_create(&path),
            CardAction::QuickSettings(path) => self.open_quick_settings(&path),
            CardAction::ToggleFavorite(id, favorite) => {
                if let Err(err) = self.library.set_favorite(id, favorite) {
                    tracing::error!(%err, "favori non enregistré");
                }
                self.reload_entries();
            }
            CardAction::EditTags(id, current) => self.tag_editor = Some((id, current)),
            CardAction::ShowInFolder(path) => show_in_explorer(&path),
            CardAction::Info(id) => {
                if let Some(entry) = self.entries.iter().find(|e| e.id == id) {
                    self.info_view = Some(info::InfoView::load(entry));
                }
            }
            CardAction::ExportVideo(id) => {
                if let Some(entry) = self.entries.iter().find(|e| e.id == id).cloned() {
                    let settings = self.settings_of(&entry);
                    self.open_export(&entry, settings);
                }
            }
            CardAction::ExportPack(id) => {
                if let Some(entry) = self.entries.iter().find(|e| e.id == id).cloned() {
                    self.export_pack(&self.ctx.clone(), &entry);
                }
            }
            CardAction::Highlights(id) => {
                if let Some(entry) = self.entries.iter().find(|e| e.id == id).cloned() {
                    self.find_highlights(&self.ctx.clone(), &entry);
                }
            }
            CardAction::Remove(id) => {
                if let Some(entry) = self.entries.iter().find(|e| e.id == id) {
                    let in_captures = entry.path.starts_with(paths::captures_dir());
                    self.remove_confirm = Some(RemoveConfirm {
                        id,
                        title: entry.title.clone(),
                        path: entry.path.clone(),
                        trash: in_captures && entry.path.exists(),
                    });
                }
            }
        }
    }

    // --- Dessin -------------------------------------------------------------------------

    fn top_bar(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        egui::TopBottomPanel::top("onglets").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading(RichText::new("36Wallpapers").color(ACCENT).strong());
                ui.add_space(16.0);
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Home,
                    RichText::new(t.tab_home).size(16.0),
                );
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Library,
                    RichText::new(t.tab_library).size(16.0),
                );
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Create,
                    RichText::new(t.tab_create).size(16.0),
                );
                // Point rouge sur l'onglet tant qu'un enregistrement tourne.
                let capture_label = if self.capture.recording {
                    RichText::new(format!("● {}", t.tab_capture))
                        .size(16.0)
                        .color(RECORD_RED)
                } else {
                    RichText::new(t.tab_capture).size(16.0)
                };
                ui.selectable_value(&mut self.tab, Tab::Capture, capture_label);
                ui.selectable_value(
                    &mut self.tab,
                    Tab::Settings,
                    RichText::new(t.tab_settings).size(16.0),
                );
            });
            ui.add_space(4.0);
        });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        let mut active = self.config.active;
        egui::TopBottomPanel::bottom("etat").show(ctx, |ui| {
            ui.add_space(3.0);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut active, t.animated_on).changed() {
                    let value = active;
                    self.update_config(|c| c.active = value);
                }
                self.screens_menu(ui);
                let mut sound = self.config.audio.enabled;
                let icon = if sound {
                    format!("♪ {} ✔", t.sound_short)
                } else {
                    format!("♪ {} ✖", t.sound_short)
                };
                if ui
                    .toggle_value(&mut sound, icon)
                    .on_hover_text(t.settings_sound)
                    .changed()
                {
                    self.update_config(|c| c.audio.enabled = sound);
                }
                ui.separator();
                let current = self.config.video.as_ref().map_or_else(
                    || t.gradient.to_owned(),
                    |p| {
                        p.file_stem().map_or_else(
                            || p.display().to_string(),
                            |s| s.to_string_lossy().into_owned(),
                        )
                    },
                );
                ui.label(format!("{} {current}", t.current_wallpaper));
                if !wp_ffi::ipc::is_main_running() {
                    ui.separator();
                    ui.colored_label(Color32::from_rgb(230, 170, 60), t.service_missing);
                }
                if let Some((text, since)) = &self.notice
                    && since.elapsed() < Duration::from_secs(4)
                {
                    ui.separator();
                    ui.label(text);
                }
            });
            ui.add_space(3.0);
        });
    }

    /// Choix des écrans qui affichent le fond (les autres gardent le fond Windows).
    fn screens_menu(&mut self, ui: &mut egui::Ui) {
        let t = self.texts();
        let chosen = self.config.screens.clone();
        let summary = if chosen.is_empty() {
            t.screens_all.to_owned()
        } else {
            chosen
                .iter()
                .map(|k| self.screen_name(k))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut new_choice: Option<Vec<String>> = None;
        ui.menu_button(format!("🖵 {} : {summary}", t.screens_label), |ui| {
            // Énuméré à chaque image tant que le menu est ouvert : branchements à chaud.
            let monitors = wp_ffi::monitors::enumerate().unwrap_or_default();
            let connected: Vec<String> = monitors
                .iter()
                .map(wp_ffi::monitors::Monitor::key)
                .collect();
            for (m, key) in monitors.iter().zip(&connected) {
                self.screen_names.insert(key.clone(), m.name.clone());
            }
            if ui.radio(chosen.is_empty(), t.screens_all).clicked() {
                new_choice = Some(Vec::new());
            }
            ui.separator();
            for (monitor, key) in monitors.iter().zip(&connected) {
                let mut on = chosen.is_empty() || chosen.contains(key);
                // On ne décoche pas le dernier écran : c'est le rôle de « Fond animé activé ».
                let last = on && !chosen.is_empty() && chosen.len() == 1;
                let label = format!(
                    "{} — {}×{}{}",
                    monitor.name,
                    monitor.rect.width,
                    monitor.rect.height,
                    if monitor.primary { " ★" } else { "" }
                );
                if ui
                    .add_enabled(!last, egui::Checkbox::new(&mut on, label))
                    .changed()
                {
                    let mut next = if chosen.is_empty() {
                        connected.clone()
                    } else {
                        chosen.clone()
                    };
                    next.retain(|k| k != key);
                    if on {
                        next.push(key.clone());
                    }
                    new_choice = Some(normalize_screens(next, &connected));
                }
            }
            // Écrans choisis mais absents : on les garde, décochables.
            for key in chosen.iter().filter(|k| !connected.contains(k)) {
                let mut on = true;
                let label = format!("{} ({})", self.screen_name(key), t.screen_unplugged);
                if ui.checkbox(&mut on, label).changed() {
                    let next: Vec<String> = chosen.iter().filter(|k| *k != key).cloned().collect();
                    new_choice = Some(normalize_screens(next, &connected));
                }
            }
            ui.separator();
            ui.weak(t.screens_help);
        });
        if let Some(screens) = new_choice
            && screens != self.config.screens
        {
            self.update_config(|c| c.screens = screens);
        }
    }

    /// Nom lisible d'un écran choisi : « ECRAN34UW », sinon « ABC1234 3440×1440 ».
    fn screen_name(&self, key: &str) -> String {
        self.screen_names
            .get(key)
            .filter(|n| !n.is_empty())
            .cloned()
            .unwrap_or_else(|| key.replace(':', " ").replace('x', "×"))
    }

    /// Volet de gauche : catégories (tout, vidéos, GIF, images) avec leur nombre.
    fn categories_panel(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        let captures = paths::captures_dir();
        let count = |category: Category| {
            self.entries
                .iter()
                .filter(|e| category == Category::All || e.category(&captures) == category)
                .count()
        };
        let items = [
            (Category::All, format!("📁  {}", t.cat_all)),
            (Category::Videos, format!("🎞  {}", t.cat_videos)),
            (Category::Clips, format!("⏺  {}", t.cat_clips)),
            (Category::Gifs, format!("🌀  {}", t.cat_gifs)),
            (Category::Images, format!("🖼  {}", t.cat_images)),
            (Category::Scenes, format!("✨  {}", t.cat_scenes)),
        ];
        let counts: Vec<usize> = items.iter().map(|(k, _)| count(*k)).collect();
        egui::SidePanel::left("categories")
            .resizable(false)
            .exact_width(170.0)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                ui.weak(t.categories);
                ui.add_space(4.0);
                for ((category, label), n) in items.into_iter().zip(counts) {
                    let selected = self.query.category == category;
                    let text = RichText::new(format!("{label}  ({n})")).size(15.0);
                    if ui
                        .add_sized([150.0, 28.0], egui::Button::selectable(selected, text))
                        .clicked()
                    {
                        self.query.category = category;
                    }
                }
                ui.add_space(12.0);
                ui.separator();
                ui.toggle_value(
                    &mut self.query.favorites_only,
                    format!("★ {}", t.favorites_only),
                );
            });
    }

    /// Filtres format / définition / écran (cumulables).
    fn filters_row(&mut self, ui: &mut egui::Ui) {
        let t = self.texts();
        // Format d'image.
        let counts = library::aspect_counts(&self.entries);
        let aspect_text = |a: Option<Aspect>| match a {
            None => t.filter_any.to_owned(),
            Some(Aspect::Other) => t.aspect_other.to_owned(),
            Some(a) => a.label().to_owned(),
        };
        ui.label(t.filter_aspect);
        egui::ComboBox::from_id_salt("format")
            .selected_text(aspect_text(self.query.aspect))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.query.aspect, None, t.filter_any);
                for (title, portrait) in [(t.aspect_landscape, false), (t.aspect_portrait, true)] {
                    ui.separator();
                    ui.weak(title);
                    for a in Aspect::ALL
                        .iter()
                        .filter(|a| **a != Aspect::Other && a.is_portrait() == portrait)
                    {
                        let n = counts.get(a).copied().unwrap_or(0);
                        let label = RichText::new(format!("{}  ({n})", a.label()));
                        let label = if n == 0 { label.weak() } else { label };
                        ui.selectable_value(&mut self.query.aspect, Some(*a), label);
                    }
                }
                ui.separator();
                let n = counts.get(&Aspect::Other).copied().unwrap_or(0);
                ui.selectable_value(
                    &mut self.query.aspect,
                    Some(Aspect::Other),
                    format!("{}  ({n})", t.aspect_other),
                );
            });

        // Définition exacte.
        let sizes = library::all_resolutions(&self.entries);
        let size_text = |size: (u32, u32)| match media::resolution_name(size.0, size.1) {
            Some(name) => format!("{}×{} · {name}", size.0, size.1),
            None => format!("{}×{}", size.0, size.1),
        };
        ui.label(t.filter_resolution);
        egui::ComboBox::from_id_salt("definition")
            .selected_text(
                self.query
                    .resolution
                    .map_or_else(|| t.filter_any.to_owned(), size_text),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.query.resolution, None, t.filter_any);
                for (size, n) in sizes {
                    ui.selectable_value(
                        &mut self.query.resolution,
                        Some(size),
                        format!("{}  ({n})", size_text(size)),
                    );
                }
            });

        // Adapté à un écran (mêmes proportions).
        let monitors = self.monitors().to_vec();
        let screen_text = |key: &Option<String>| {
            key.as_ref()
                .and_then(|k| monitors.iter().find(|m| &m.key() == k))
                .map_or_else(
                    || t.filter_any.to_owned(),
                    |m| format!("{} — {}×{}", m.name, m.rect.width, m.rect.height),
                )
        };
        ui.label(t.filter_fits);
        let mut fits = self.fits_screen.clone();
        egui::ComboBox::from_id_salt("adapte")
            .selected_text(screen_text(&fits))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut fits, None, t.filter_any);
                for m in &monitors {
                    let key = Some(m.key());
                    let label = screen_text(&key);
                    ui.selectable_value(&mut fits, key, label);
                }
            });
        self.fits_screen = fits;
        self.query.fits = self.fits_screen.as_ref().and_then(|k| {
            monitors
                .iter()
                .find(|m| &m.key() == k)
                .map(|m| (m.rect.width, m.rect.height))
        });

        let any = self.query.aspect.is_some()
            || self.query.resolution.is_some()
            || self.fits_screen.is_some();
        if ui
            .add_enabled(any, egui::Button::new(t.clear_filters))
            .clicked()
        {
            self.query.aspect = None;
            self.query.resolution = None;
            self.fits_screen = None;
            self.query.fits = None;
        }
    }

    /// Profils de performance et règles de pause.
    fn performance_ui(&mut self, ui: &mut egui::Ui) {
        use wp_core::performance::{PerformanceConfig, Profile};
        let t = self.texts();
        ui.heading(t.settings_performance);
        let mut perf = self.config.performance.clone();
        ui.horizontal(|ui| {
            for (profile, label) in [
                (Profile::Quality, t.profile_quality),
                (Profile::Balanced, t.profile_balanced),
                (Profile::Saver, t.profile_saver),
                (Profile::Custom, t.profile_custom),
            ] {
                if ui
                    .selectable_label(perf.profile == profile, label)
                    .clicked()
                    && perf.profile != profile
                {
                    perf = if profile == Profile::Custom {
                        PerformanceConfig {
                            profile,
                            ..perf.clone()
                        }
                    } else {
                        PerformanceConfig::for_profile(profile)
                    };
                }
            }
        });
        ui.add(egui::Label::new(RichText::new(t.profile_help).weak()).wrap());
        let before = perf.clone();
        ui.checkbox(&mut perf.pause_fullscreen, t.pause_fullscreen);
        ui.add_enabled(
            perf.pause_fullscreen,
            egui::Checkbox::new(&mut perf.fullscreen_pauses_all, t.fullscreen_pauses_all),
        );
        ui.checkbox(&mut perf.pause_maximized, t.pause_maximized);
        ui.checkbox(&mut perf.pause_locked, t.pause_locked);
        ui.checkbox(&mut perf.pause_battery, t.pause_battery);
        ui.horizontal(|ui| {
            ui.label(t.fps_cap_label);
            let text = |v: u32| {
                if v == 0 {
                    t.fps_cap_none.to_owned()
                } else {
                    format!("{v} i/s")
                }
            };
            egui::ComboBox::from_id_salt("plafond")
                .selected_text(text(perf.fps_cap))
                .show_ui(ui, |ui| {
                    for v in [0, 30, 60, 120] {
                        ui.selectable_value(&mut perf.fps_cap, v, text(v));
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label(t.deep_sleep_label);
            let text = |v: u32| match v {
                0 => t.deep_sleep_never.to_owned(),
                v if v < 60 => format!("{v} s"),
                v => format!("{} min", v / 60),
            };
            egui::ComboBox::from_id_salt("veille")
                .selected_text(text(perf.deep_sleep_s))
                .show_ui(ui, |ui| {
                    for v in [0, 10, 30, 120, 300] {
                        ui.selectable_value(&mut perf.deep_sleep_s, v, text(v));
                    }
                });
        });
        ui.add(egui::Label::new(RichText::new(t.deep_sleep_help).weak()).wrap());
        // Une règle changée à la main : le profil devient « Personnalisé » (ou celui qui
        // correspond exactement).
        if perf != before {
            perf.profile = perf.detect_profile();
        }
        if perf != self.config.performance {
            self.update_config(|c| c.performance = perf);
        }
    }

    fn library_tab(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        self.categories_panel(ctx);
        egui::TopBottomPanel::top("outils").show(ctx, |ui| {
            ui.add_space(6.0);
            // Choix d'un fond pour un écran précis (depuis l'Accueil).
            if let Some(target) = self.library_target.clone() {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "🖵 {} {}",
                            t.pick_for_screen,
                            self.screen_name(&target)
                        ))
                        .color(ACCENT)
                        .strong(),
                    );
                    if ui.button(t.cancel).clicked() {
                        self.library_target = None;
                    }
                });
                ui.add_space(4.0);
            }
            ui.horizontal(|ui| {
                if ui.button(format!("+ {}", t.import)).clicked() {
                    let files = dialog::pick_videos();
                    self.import(&files);
                }
                if ui.button(format!("+ {}", t.import_sequence)).clicked()
                    && let Some(dir) = dialog::pick_folder(t.import_sequence)
                {
                    let ctx = self.ctx.clone();
                    self.import_sequence(&ctx, dir);
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.query.text)
                        .hint_text(t.search_hint)
                        .desired_width(220.0),
                );
                let tags = library::all_tags(&self.entries);
                let selected = self
                    .query
                    .tag
                    .clone()
                    .unwrap_or_else(|| t.all_tags.to_owned());
                egui::ComboBox::from_id_salt("tag")
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.query.tag, None, t.all_tags);
                        for tag in tags {
                            ui.selectable_value(&mut self.query.tag, Some(tag.clone()), tag);
                        }
                    });

                ui.label(t.sort_by);
                egui::ComboBox::from_id_salt("tri")
                    .selected_text(sort_label(t, self.query.sort))
                    .show_ui(ui, |ui| {
                        for key in [SortKey::Name, SortKey::Added, SortKey::Duration] {
                            ui.selectable_value(&mut self.query.sort, key, sort_label(t, key));
                        }
                    });
                // Sens du tri : ▲ = ordre naturel du critère, ▼ = inversé.
                let arrow = if self.query.reverse { "▼" } else { "▲" };
                if ui.button(arrow).on_hover_text(t.sort_reverse).clicked() {
                    self.query.reverse = !self.query.reverse;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.weak(format!("{} {}", self.entries.len(), t.videos_count));
                });
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| self.filters_row(ui));
            ui.add_space(6.0);
        });

        let mut action = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            let visible: Vec<VideoEntry> = library::filter_and_sort(&self.entries, &self.query)
                .into_iter()
                .cloned()
                .collect();
            if visible.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(80.0);
                    let message = if self.entries.is_empty() {
                        t.empty_library
                    } else {
                        t.no_result
                    };
                    ui.heading(message);
                    ui.label(t.drop_hint);
                });
                return;
            }
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(CARD_SPACING);
                    let width = ui.available_width();
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                    // petite valeur positive
                    let columns = ((width + CARD_SPACING) / (CARD_WIDTH + CARD_SPACING))
                        .floor()
                        .max(1.0) as usize;
                    for row in visible.chunks(columns) {
                        ui.horizontal_top(|ui| {
                            for entry in row {
                                if let Some(a) = self.card(ui, ctx, entry) {
                                    action = Some(a);
                                }
                            }
                        });
                    }
                });
        });
        if let Some(action) = action {
            self.run_action(action);
        }
    }

    /// Une carte de la grille. Renvoie l'action éventuellement demandée.
    fn card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        entry: &VideoEntry,
    ) -> Option<CardAction> {
        let t = self.texts();
        let mut action = None;
        let current = self.is_current(&entry.path);
        let exists = entry.path.exists();
        let texture = self.texture(ctx, entry.id);

        let frame = egui::Frame::group(ui.style())
            .fill(ui.visuals().extreme_bg_color)
            .stroke(if current {
                egui::Stroke::new(2.0_f32, ACCENT)
            } else {
                ui.visuals().widgets.noninteractive.bg_stroke
            })
            .corner_radius(8.0)
            .inner_margin(6.0);
        // La carte écoute les clics **sous** ses boutons : écoutés après coup, sur toute sa
        // surface, ils ne leur parvenaient plus.
        let below = egui::UiBuilder::new()
            .id_salt(("carte", entry.id))
            .sense(Sense::click());
        let card = ui.scope_builder(below, |ui| {
            // La rangée parente est horizontale : on force un empilement vertical dans la carte.
            let content = frame.show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(CARD_WIDTH);
                    // Texte non sélectionnable : le clic droit y ouvre aussi le menu.
                    ui.style_mut().interaction.selectable_labels = false;
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);

                    // Vignette (double-clic : appliquer).
                    let thumb = match &texture {
                        Some(texture) => ui.add(
                            egui::Image::new(texture)
                                .fit_to_exact_size(THUMB_SIZE)
                                .corner_radius(4.0)
                                .sense(Sense::click()),
                        ),
                        None => {
                            let (rect, response) =
                                ui.allocate_exact_size(THUMB_SIZE, Sense::click());
                            ui.painter().rect_filled(rect, 4.0, Color32::from_gray(28));
                            let label = if !exists {
                                t.missing_file
                            } else {
                                match entry.status {
                                    AnalysisStatus::Pending => t.analyzing,
                                    AnalysisStatus::Failed => t.unreadable,
                                    AnalysisStatus::Done => "",
                                }
                            };
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                label,
                                egui::FontId::proportional(14.0),
                                Color32::from_gray(150),
                            );
                            response
                        }
                    };
                    // Bande sonore : petite note dans le coin de la vignette.
                    if entry.meta.as_ref().is_some_and(|m| m.has_audio) {
                        let corner = thumb.rect.right_top() + Vec2::new(-24.0, 4.0);
                        let badge = egui::Rect::from_min_size(corner, Vec2::splat(20.0));
                        ui.painter()
                            .rect_filled(badge, 5.0, Color32::from_black_alpha(170));
                        ui.painter().text(
                            badge.center(),
                            egui::Align2::CENTER_CENTER,
                            "♪",
                            egui::FontId::proportional(14.0),
                            Color32::WHITE,
                        );
                        ui.interact(badge, ui.id().with(("son", entry.id)), Sense::hover())
                            .on_hover_text(t.has_audio_hint);
                    }
                    if thumb.double_clicked() && exists {
                        action = Some(CardAction::Apply(
                            entry.path.clone(),
                            self.library_target.clone(),
                        ));
                    }

                    ui.horizontal(|ui| {
                        let star = if entry.favorite { "★" } else { "☆" };
                        let star_color = if entry.favorite {
                            Color32::GOLD
                        } else {
                            Color32::from_gray(140)
                        };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(star).color(star_color).size(16.0))
                                    .frame(false),
                            )
                            .on_hover_text(t.favorite)
                            .clicked()
                        {
                            action = Some(CardAction::ToggleFavorite(entry.id, !entry.favorite));
                        }
                        ui.add(egui::Label::new(RichText::new(&entry.title).strong()).truncate())
                            .on_hover_text(entry.path.display().to_string());
                    });

                    let details = entry.meta.as_ref().map_or_else(String::new, |m| {
                        let aspect = match Aspect::classify(m.width, m.height) {
                            Aspect::Other => String::new(),
                            a => format!(" · {}", a.label()),
                        };
                        match entry.kind() {
                            MediaKind::Image => {
                                format!("{} · {}×{}{aspect}", t.kind_image, m.width, m.height)
                            }
                            MediaKind::Scene if m.width == 0 => {
                                format!("{} · {}", t.kind_scene, t.kind_world)
                            }
                            MediaKind::Scene => {
                                format!("{} · {}×{}{aspect}", t.kind_scene, m.width, m.height)
                            }
                            MediaKind::Gif => format!(
                                "{} · {} · {}×{}{aspect}",
                                t.kind_gif,
                                library::format_duration(m.duration),
                                m.width,
                                m.height
                            ),
                            MediaKind::Video => format!(
                                "{} · {}×{}{aspect} · {:.0} {}",
                                library::format_duration(m.duration),
                                m.width,
                                m.height,
                                m.fps,
                                t.fps_unit
                            ),
                        }
                    });
                    ui.weak(if exists {
                        details
                    } else {
                        t.missing_file.to_owned()
                    });
                    if !entry.tags.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(entry.tags.join(" · ")).small().color(ACCENT),
                            )
                            .truncate(),
                        );
                    }

                    ui.horizontal(|ui| {
                        let everywhere =
                            self.library_target.is_none() && self.is_everywhere(&entry.path);
                        if everywhere {
                            ui.label(RichText::new(format!("✔ {}", t.applied)).color(ACCENT));
                        } else if ui.add_enabled(exists, egui::Button::new(t.apply)).clicked() {
                            action = Some(CardAction::Apply(
                                entry.path.clone(),
                                self.library_target.clone(),
                            ));
                        }
                        let analysed = entry.status == AnalysisStatus::Done;
                        if ui
                            .add_enabled(exists && analysed, egui::Button::new(t.edit_short))
                            .on_hover_text(t.edit)
                            .clicked()
                        {
                            action = Some(CardAction::Edit(entry.id));
                        }
                    });
                    thumb
                })
            });
            content.inner.inner
        });
        let response = card.response.union(card.inner);

        let monitors = self.monitors().to_vec();
        response.context_menu(|ui| {
            if ui.add_enabled(exists, egui::Button::new(t.apply)).clicked() {
                action = Some(CardAction::Apply(entry.path.clone(), None));
                ui.close();
            }
            ui.add_enabled_ui(exists, |ui| {
                ui.menu_button(format!("🖵 {}", t.apply_on), |ui| {
                    if ui.button(t.screens_all).clicked() {
                        action = Some(CardAction::Apply(entry.path.clone(), None));
                        ui.close();
                    }
                    ui.separator();
                    for m in &monitors {
                        let fits = entry.size().is_some_and(|size| {
                            media::same_shape(size, (m.rect.width, m.rect.height))
                        });
                        let label = format!(
                            "{} — {}×{}{}{}",
                            m.name,
                            m.rect.width,
                            m.rect.height,
                            if m.primary { " ★" } else { "" },
                            if fits { "  ✔" } else { "" }
                        );
                        if ui.button(label).clicked() {
                            action = Some(CardAction::Apply(entry.path.clone(), Some(m.key())));
                            ui.close();
                        }
                    }
                });
            });
            if ui
                .add_enabled(
                    exists && entry.status == AnalysisStatus::Done,
                    egui::Button::new(t.edit),
                )
                .clicked()
            {
                action = Some(CardAction::Edit(entry.id));
                ui.close();
            }
            let lang = self.config.language;
            if entry.kind() == MediaKind::Scene {
                if ui
                    .add_enabled(exists, egui::Button::new(create_words::QUICK.get(lang)))
                    .clicked()
                {
                    action = Some(CardAction::QuickSettings(entry.path.clone()));
                    ui.close();
                }
            } else if ui
                .add_enabled(
                    exists && entry.status == AnalysisStatus::Done,
                    egui::Button::new(format!("✨ {}", create_words::ANIMATE_IMAGE.get(lang))),
                )
                .clicked()
            {
                action = Some(CardAction::Create(entry.path.clone()));
                ui.close();
            }
            if ui.button(format!("★ {}", t.favorite)).clicked() {
                action = Some(CardAction::ToggleFavorite(entry.id, !entry.favorite));
                ui.close();
            }
            if ui.button(t.edit_tags).clicked() {
                action = Some(CardAction::EditTags(entry.id, entry.tags.join(", ")));
                ui.close();
            }
            if ui
                .add_enabled(exists, egui::Button::new(t.show_in_folder))
                .clicked()
            {
                action = Some(CardAction::ShowInFolder(entry.path.clone()));
                ui.close();
            }
            if ui.button(format!("ℹ {}", t.info_menu)).clicked() {
                action = Some(CardAction::Info(entry.id));
                ui.close();
            }
            ui.separator();
            let analysed = exists && entry.status == AnalysisStatus::Done;
            let animated = matches!(entry.kind(), MediaKind::Video | MediaKind::Gif);
            if ui
                .add_enabled(analysed && animated, egui::Button::new(t.export_video))
                .clicked()
            {
                action = Some(CardAction::ExportVideo(entry.id));
                ui.close();
            }
            if ui
                .add_enabled(exists, egui::Button::new(t.export_pack))
                .clicked()
            {
                action = Some(CardAction::ExportPack(entry.id));
                ui.close();
            }
            if ui
                .add_enabled(
                    analysed && entry.kind() == MediaKind::Video,
                    egui::Button::new(t.find_highlights),
                )
                .clicked()
            {
                action = Some(CardAction::Highlights(entry.id));
                ui.close();
            }
            ui.separator();
            if ui.button(t.remove).clicked() {
                action = Some(CardAction::Remove(entry.id));
                ui.close();
            }
        });
        action
    }

    fn remove_window(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        let Some(mut pending) = self.remove_confirm.take() else {
            return;
        };
        let mut open = true;
        let mut confirmed = false;
        let mut cancelled = false;
        egui::Window::new(t.remove)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(t.remove_question);
                ui.strong(&pending.title);
                ui.add_space(6.0);
                ui.add_enabled(
                    pending.path.exists(),
                    egui::Checkbox::new(&mut pending.trash, t.remove_trash),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    confirmed = ui.button(t.remove_confirm).clicked();
                    cancelled = ui.button(t.cancel).clicked();
                });
            });
        if confirmed {
            self.remove_entry(&pending);
        } else if open && !cancelled {
            self.remove_confirm = Some(pending);
        }
    }

    /// Retire la vidéo (mémorisé : l'import automatique ne la ré-ajoute pas) et, si demandé,
    /// met le fichier à la corbeille.
    fn remove_entry(&mut self, pending: &RemoveConfirm) {
        let t = self.texts();
        if let Err(err) = self.library.remove(pending.id) {
            tracing::error!(%err, "retrait impossible");
        }
        let _ = std::fs::remove_file(thumbs::path_for(pending.id));
        self.textures.remove(&pending.id);
        if pending.trash && pending.path.exists() {
            if wp_ffi::shell::recycle(&pending.path) {
                tracing::info!(path = %pending.path.display(), "fichier mis à la corbeille");
                // Plus de fichier : le fond ne peut plus le lire.
                if self.config.video.as_deref() == Some(pending.path.as_path()) {
                    self.update_config(|c| c.video = None);
                }
            } else {
                self.notice = Some((t.trash_failed.to_owned(), Instant::now()));
            }
        }
        self.reload_entries();
    }

    fn tag_editor_window(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        let Some((id, mut text)) = self.tag_editor.take() else {
            return;
        };
        let mut open = true;
        let mut done = false;
        egui::Window::new(t.edit_tags)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut text)
                        .hint_text(t.tags_hint)
                        .desired_width(320.0),
                );
                edit.request_focus();
                ui.horizontal(|ui| {
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button(t.save).clicked() || enter {
                        if let Err(err) = self.library.set_tags(id, &library::parse_tags(&text)) {
                            tracing::error!(%err, "tags non enregistrés");
                        }
                        done = true;
                    }
                    if ui.button(t.cancel).clicked() {
                        done = true;
                    }
                });
            });
        if done {
            self.reload_entries();
        } else if open {
            self.tag_editor = Some((id, text));
        }
    }

    fn settings_tab(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.set_max_width(640.0);
                    ui.add_space(8.0);

                    ui.heading(t.settings_display);
                    let mut fps = self.config.max_fps;
                    let slider = ui.add(egui::Slider::new(&mut fps, 10..=144).text(t.max_fps));
                    if slider.changed() {
                        self.config.max_fps = fps;
                    }
                    // Enregistrer au relâchement seulement : chaque enregistrement redémarre le rendu.
                    if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                        let value = self.config.max_fps;
                        self.update_config(|c| c.max_fps = value);
                    }
                    ui.weak(t.max_fps_help);
                    ui.add_space(16.0);

                    ui.heading(t.settings_sound);
                    let mut sound = self.config.audio.clone();
                    ui.checkbox(&mut sound.enabled, t.sound_enabled);
                    ui.add_enabled_ui(sound.enabled, |ui| {
                        ui.add(
                            egui::Slider::new(&mut sound.volume, 0.0..=1.0)
                                .text(t.sound_volume)
                                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0)),
                        );
                        ui.checkbox(&mut sound.ducking, t.sound_ducking);
                        ui.add_enabled(
                            sound.ducking,
                            egui::Slider::new(&mut sound.duck_level, 0.0..=1.0)
                                .text(t.sound_duck_level)
                                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0)),
                        );
                    });
                    ui.weak(t.sound_help);
                    // Appliqué en direct pendant le glissement, au plus toutes les 150 ms.
                    if sound != self.config.audio {
                        self.config.audio = sound;
                        self.audio_dirty = true;
                    }
                    if self.audio_dirty
                        && self
                            .audio_pushed
                            .is_none_or(|t| t.elapsed() >= Duration::from_millis(150))
                    {
                        self.audio_dirty = false;
                        self.audio_pushed = Some(Instant::now());
                        let value = self.config.audio.clone();
                        self.update_config(|c| c.audio = value);
                    } else if self.audio_dirty {
                        ui.ctx().request_repaint_after(Duration::from_millis(150));
                    }
                    ui.add_space(16.0);

                    self.performance_ui(ui);
                    ui.add_space(16.0);

                    self.creation_ui(ui);
                    ui.add_space(16.0);

                    self.backup_ui(ui);
                    ui.add_space(16.0);

                    ui.heading(t.settings_system);
                    let mut autostart = self.autostart;
                    if ui.checkbox(&mut autostart, t.autostart).changed() {
                        match autostart::set(autostart, &self.exe) {
                            Ok(()) => self.autostart = autostart,
                            Err(err) => tracing::error!(%err, "démarrage avec Windows non modifié"),
                        }
                    }
                    let mut notifications = self.config.notifications;
                    if ui.checkbox(&mut notifications, t.notifications).changed() {
                        self.update_config(|c| c.notifications = notifications);
                    }
                    ui.horizontal(|ui| {
                        ui.label(t.language);
                        let mut language = self.config.language;
                        egui::ComboBox::from_id_salt("langue")
                            .selected_text(language.native_name())
                            .show_ui(ui, |ui| {
                                for l in Language::ALL {
                                    ui.selectable_value(&mut language, l, l.native_name());
                                }
                            });
                        if language != self.config.language {
                            self.update_config(|c| c.language = language);
                        }
                    });
                    ui.add_space(16.0);

                    // --- Raccourcis : brouillon validé à la volée, enregistré quand il est valide ---
                    ui.heading(t.settings_hotkeys);
                    let mut draft = self
                        .hotkey_draft
                        .clone()
                        .unwrap_or_else(|| self.config.hotkeys.clone());
                    let mut all_valid = true;
                    egui::Grid::new("raccourcis")
                        .num_columns(3)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            for (label, value) in [
                                (t.hotkey_save_replay, &mut draft.save_replay),
                                (t.hotkey_toggle_recording, &mut draft.toggle_recording),
                            ] {
                                ui.label(label);
                                ui.add(egui::TextEdit::singleline(value).desired_width(160.0));
                                match wp_system::hotkeys::validate(value) {
                                    Ok(()) => {
                                        ui.colored_label(Color32::from_rgb(90, 190, 120), "✔")
                                    }
                                    Err(err) => {
                                        all_valid = false;
                                        ui.colored_label(Color32::from_rgb(230, 90, 90), "✖")
                                            .on_hover_text(err)
                                    }
                                };
                                ui.end_row();
                            }
                        });
                    ui.weak(t.hotkey_help);
                    if all_valid && draft != self.config.hotkeys {
                        let hotkeys = draft.clone();
                        self.update_config(|c| c.hotkeys = hotkeys);
                    }
                    self.hotkey_draft = Some(draft);
                    ui.add_space(16.0);

                    ui.heading(t.settings_about);
                    ui.label(format!("36Wallpapers {}", env!("CARGO_PKG_VERSION")));
                    ui.horizontal(|ui| {
                        let dir = paths::data_dir();
                        ui.label(format!("{} : {}", t.data_folder, dir.display()));
                        if ui.button(t.open_folder).clicked() {
                            let _ = std::fs::create_dir_all(&dir);
                            if let Err(err) =
                                std::process::Command::new("explorer").arg(&dir).spawn()
                            {
                                tracing::warn!(%err, "ouverture de l'explorateur");
                            }
                        }
                    });
                });
        });
    }
}

impl eframe::App for UiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_config();
        self.poll_requested_tab();
        self.poll_capture();
        self.poll_jobs();
        self.apply_results();

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            // Une image déposée sur l'onglet Créer s'ouvre pour être animée.
            let still =
                |p: &PathBuf| matches!(MediaKind::of(p), MediaKind::Image | MediaKind::Scene);
            if self.tab == Tab::Create && dropped.len() == 1 && still(&dropped[0]) {
                self.open_in_create(&dropped[0]);
            } else {
                self.import(&dropped);
                self.tab = Tab::Library;
            }
        }

        self.top_bar(ctx);
        self.status_bar(ctx);
        self.jobs_bar(ctx);
        if self.tab != Tab::Create {
            self.refresh_card();
        }
        match self.tab {
            Tab::Library if self.editor.is_some() => self.editor_ui(ctx),
            Tab::Library => self.library_tab(ctx),
            Tab::Create => self.create_tab(ctx),
            Tab::Home => self.home_tab(ctx),
            Tab::Capture => self.capture_tab(ctx),
            Tab::Settings => self.settings_tab(ctx),
        }
        self.tag_editor_window(ctx);
        self.remove_window(ctx);
        self.export_window(ctx);
        self.info_window(ctx);
        self.highlights_window(ctx);
        self.restore_window(ctx);
        self.quick_settings_window(ctx);

        // Rafraîchissement lent pour suivre config.toml et l'état de l'appli principale.
        ctx.request_repaint_after(CONFIG_POLL);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.close_create();
    }
}

/// Polices Windows ajoutées en secours de celles d'egui, qui ne couvrent ni le japonais,
/// ni le chinois, ni le coréen (noms de fichiers en « □□□ » sinon). Chargées depuis
/// `C:\Windows\Fonts` (rien d'embarqué dans l'exe) ; une police absente est ignorée.
pub(crate) fn install_fallback_fonts(ctx: &egui::Context) {
    const CANDIDATES: [&str; 3] = ["YuGothM.ttc", "msyh.ttc", "malgun.ttf"];
    let fonts_dir = std::env::var_os("WINDIR")
        .map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
        .join("Fonts");
    let mut definitions = egui::FontDefinitions::default();
    for name in CANDIDATES {
        match std::fs::read(fonts_dir.join(name)) {
            Ok(bytes) => {
                definitions.font_data.insert(
                    name.to_owned(),
                    std::sync::Arc::new(egui::FontData::from_owned(bytes)),
                );
                for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                    definitions
                        .families
                        .entry(family)
                        .or_default()
                        .push(name.to_owned());
                }
            }
            Err(err) => tracing::debug!(police = name, %err, "police de secours absente"),
        }
    }
    ctx.set_fonts(definitions);
}

fn sort_label(t: &Texts, key: SortKey) -> &'static str {
    match key {
        SortKey::Name => t.sort_name,
        SortKey::Added => t.sort_added,
        SortKey::Duration => t.sort_duration,
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
}

fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Ouvre l'explorateur sur le fichier, sélectionné.
fn show_in_explorer(path: &Path) {
    use std::os::windows::process::CommandExt as _;
    let result = std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn();
    if let Err(err) = result {
        tracing::warn!(%err, "ouverture de l'explorateur");
    }
}

/// Une sélection qui couvre tous les écrans branchés (et rien d'autre) redevient « tous ».
fn normalize_screens(mut screens: Vec<String>, connected: &[String]) -> Vec<String> {
    screens.sort();
    screens.dedup();
    if !connected.is_empty()
        && screens.len() == connected.len()
        && connected.iter().all(|k| screens.contains(k))
    {
        Vec::new()
    } else {
        screens
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_compare_case_insensitively() {
        assert!(same_path(
            Path::new(r"D:\Vidéos\A.mp4"),
            Path::new(r"d:\Vidéos\a.MP4")
        ));
    }

    /// Une carte de la bibliothèque, et une souris pour cliquer dessus.
    struct CardBench {
        ctx: egui::Context,
        app: UiApp,
        entry: VideoEntry,
        time: f64,
        rect: egui::Rect,
    }

    impl CardBench {
        fn new() -> Self {
            let ctx = egui::Context::default();
            let library = Library::open_in_memory().unwrap();
            let app = UiApp::with(&ctx, PathBuf::from("absent.toml"), library).unwrap();
            let entry = VideoEntry {
                id: -1,
                // N'importe quel fichier qui existe.
                path: PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")),
                title: "Essai".into(),
                added_at: 0,
                status: AnalysisStatus::Done,
                meta: Some(library::MediaMeta {
                    duration: 12.0,
                    width: 1920,
                    height: 1080,
                    fps: 60.0,
                    codec: "H264".into(),
                    has_audio: true,
                }),
                favorite: false,
                tags: vec!["essai".into()],
                audio_known: true,
            };
            let mut bench = Self {
                ctx,
                app,
                entry,
                time: 0.0,
                rect: egui::Rect::NOTHING,
            };
            for _ in 0..3 {
                bench.frame(Vec::new());
            }
            bench
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> Option<CardAction> {
            self.time += 0.02;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(900.0, 700.0),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let (app, entry) = (&mut self.app, &self.entry);
            let (mut action, mut rect) = (None, egui::Rect::NOTHING);
            let _ = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    action = app.card(ui, ctx, entry);
                    rect = ui.min_rect();
                });
            });
            self.rect = rect;
            action
        }

        fn click(&mut self, at: egui::Pos2, button: egui::PointerButton) -> Option<CardAction> {
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button,
                pressed,
                modifiers: egui::Modifiers::default(),
            };
            let moved = self.frame(vec![egui::Event::PointerMoved(at)]);
            let down = self.frame(vec![press(true)]);
            moved.or(down).or(self.frame(vec![press(false)]))
        }

        /// Un clic tous les huit points de la carte, assez espacés pour rester simples.
        fn everywhere(&self) -> Vec<egui::Pos2> {
            let mut out = Vec::new();
            let mut y = self.rect.top() + 4.0;
            while y < self.rect.bottom() {
                let mut x = self.rect.left() + 4.0;
                while x < self.rect.left() + CARD_WIDTH + 8.0 {
                    out.push(egui::Pos2::new(x, y));
                    x += 8.0;
                }
                y += 8.0;
            }
            out
        }
    }

    #[test]
    fn every_button_of_a_card_answers() {
        let mut bench = CardBench::new();
        let (mut apply, mut edit, mut favorite) = (0, 0, 0);
        for at in bench.everywhere() {
            bench.time += 1.0;
            match bench.click(at, egui::PointerButton::Primary) {
                Some(CardAction::Apply(..)) => apply += 1,
                Some(CardAction::Edit(_)) => edit += 1,
                Some(CardAction::ToggleFavorite(..)) => favorite += 1,
                Some(other) => panic!("action inattendue : {other:?}"),
                None => {}
            }
        }
        assert!(
            apply >= 4 && edit >= 4 && favorite >= 1,
            "Appliquer {apply}, Modifier {edit}, favori {favorite}"
        );
    }

    #[test]
    fn a_double_click_on_the_picture_applies_it() {
        let mut bench = CardBench::new();
        let at = bench.rect.left_top() + Vec2::new(120.0, 70.0);
        assert!(bench.click(at, egui::PointerButton::Primary).is_none());
        let second = bench.click(at, egui::PointerButton::Primary);
        assert!(matches!(second, Some(CardAction::Apply(..))), "{second:?}");
    }

    #[test]
    fn a_right_click_opens_the_menu_anywhere_on_a_card() {
        let mut bench = CardBench::new();
        // Vignette, titre, détails.
        for y in [70.0, 156.0, 176.0] {
            let at = bench.rect.left_top() + Vec2::new(60.0, y);
            bench.time += 1.0;
            bench.click(at, egui::PointerButton::Secondary);
            bench.frame(Vec::new());
            assert!(egui::Popup::is_any_open(&bench.ctx), "pas de menu à {y}");
            egui::Popup::close_all(&bench.ctx);
            bench.frame(Vec::new());
        }
    }

    #[test]
    fn screen_selection_covering_everything_means_all() {
        let connected = vec!["A:1x1".to_owned(), "B:2x2".to_owned()];
        assert!(normalize_screens(vec!["B:2x2".into(), "A:1x1".into()], &connected).is_empty());
        assert_eq!(
            normalize_screens(vec!["B:2x2".into()], &connected),
            vec!["B:2x2"]
        );
        // Un écran débranché reste dans la sélection.
        let with_unplugged = vec!["A:1x1".into(), "B:2x2".into(), "C:3x3".into()];
        assert_eq!(normalize_screens(with_unplugged, &connected).len(), 3);
    }
}
