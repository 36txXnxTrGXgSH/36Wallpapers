//! 36Wallpapers — fond d'écran animé pour Windows.
//!
//! Affiche une vidéo en boucle (ou un dégradé animé) derrière les icônes de chaque
//! écran, se reconstruit seul quand Explorer redémarre ou qu'un écran change, et se
//! pilote depuis l'icône de la zone de notification.

// En release, pas de fenêtre console : l'appli vit dans la zone de notification et
// écrit ses journaux dans `logs\`. En debug, la console reste pour voir les logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod recording;
mod scene;
mod session;
mod watch;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use clap::{Parser, ValueEnum};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::prelude::*;
use wp_codec::SharedSettings;
use wp_core::config::Config;
use wp_core::effects::WallpaperSettings;
use wp_core::paths;
use wp_ffi::events::{MessagePump, SystemEvent};
use wp_ffi::instance::SingleInstance;
use wp_ffi::ipc::{Command, MainStatus};
use wp_render::{Backend, GpuContext};
use wp_system::hotkeys::{HotkeyAction, Hotkeys};
use wp_system::notify;
use wp_system::tray::{Tray, TrayCommand, TrayState};
use wp_system::{autostart, dialog};

use crate::recording::RecordingControl;
use crate::session::{Plan, RenderOptions, Session, Source};

/// Délai avant reconstruction après un événement : Explorer et les écrans envoient
/// souvent plusieurs notifications d'affilée.
const REBUILD_DEBOUNCE: Duration = Duration::from_millis(1500);
/// Fréquence de vérification de l'état des surfaces.
const HEALTH_CHECK: Duration = Duration::from_secs(2);
/// Attente maximale de l'appli déjà lancée quand elle est encore en train de démarrer.
const START_PATIENCE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, ValueEnum)]
enum BackendArg {
    Dx12,
    Vulkan,
}

/// Fond d'écran animé pour Windows.
#[derive(Debug, Parser)]
#[command(name = "36Wallpapers", version)]
struct Cli {
    /// Backend graphique.
    #[arg(long, value_enum, default_value = "dx12")]
    backend: BackendArg,
    /// Cadence maximale par écran (images/s) ; sinon celle de la configuration.
    #[arg(long)]
    fps: Option<u32>,
    /// Vidéo à afficher pour cette exécution (sans modifier la configuration).
    #[arg(long)]
    video: Option<PathBuf>,
    /// Quitte automatiquement après N secondes (tests).
    #[arg(long)]
    duree: Option<u64>,
    /// Démarre avec le fond Windows d'origine (fond animé désactivé).
    #[arg(long)]
    inactif: bool,
    /// Ouvre la fenêtre (bibliothèque, paramètres) au lieu du fond d'écran.
    /// Lancé par l'icône de notification, dans un processus séparé.
    #[arg(long)]
    ui: bool,

    /// (essais) Ouvre l'interface derrière les autres fenêtres, sans prendre le clavier.
    #[arg(long, hide = true)]
    en_retrait: bool,
    /// Niveau de logs (error, warn, info, debug, trace) ; RUST_LOG est prioritaire.
    #[arg(long, default_value = "info")]
    logs: String,
    /// Désactive l'affichage zéro copie (images rapatriées en RAM, comme avant l'étape 10).
    #[arg(long)]
    sans_zero_copie: bool,
    /// Tests : la pause ne tient compte que des fenêtres de ce processus.
    #[arg(long, hide = true)]
    fenetres_de: Option<u32>,
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let log_name = if cli.ui {
        "36wallpapers-ui.log"
    } else {
        "36wallpapers.log"
    };
    let _log_guard = init_logging(&cli.logs, log_name)?;
    tracing::info!(version = env!("CARGO_PKG_VERSION"), racine = %paths::app_root().display(), interface = cli.ui, "démarrage");

    // Sans console en release, une erreur fatale n'est visible que dans les logs.
    let result = if cli.ui {
        wp_ui::run(cli.en_retrait)
    } else {
        run(&cli)
    };
    if let Err(err) = &result {
        tracing::error!(err = format!("{err:#}"), "arrêt sur erreur");
    }
    result
}

/// État de l'application piloté par l'icône.
struct App {
    gpu: Arc<GpuContext>,
    /// Backend graphique, pour recréer le contexte GPU après un thread bloqué.
    backend: Backend,
    options: RenderOptions,
    config: Config,
    config_path: PathBuf,
    /// Vidéo imposée en ligne de commande (prioritaire sur la configuration).
    video_override: Option<PathBuf>,
    exe: PathBuf,
    session: Option<Session>,
    rebuild_at: Option<Instant>,
    recording: RecordingControl,
    /// Raccourcis globaux (absents si Windows les refuse).
    hotkeys: Option<Hotkeys>,
    /// Réglages de l'éditeur, lus en continu par le décodeur et les rendus.
    look: SharedSettings,
    /// Réglages du son, lus en continu par le thread audio.
    sound: audio::SharedAudio,
    /// Réglages des fonds propres à un écran (clé d'écran → réglages partagés).
    screen_looks: HashMap<String, SharedSettings>,
    /// Pause intelligente et statistiques.
    watch: watch::Watch,
    /// `--sans-zero-copie`.
    no_zero_copy: bool,
    /// Pause manuelle (icône).
    manual_pause: bool,
}

impl App {
    fn video(&self) -> Option<&Path> {
        self.video_override
            .as_deref()
            .or(self.config.video.as_deref())
    }

    fn tray_state(&self) -> TrayState {
        TrayState {
            active: self.config.active,
            has_video: self.video().is_some(),
            paused: self.manual_pause,
            sound: self.config.audio.enabled,
            autostart: autostart::is_enabled(),
            recording: self.recording.is_recording(),
            replay: self.recording.is_replay_active(),
            replay_enabled: self.config.replay.enabled,
            language: self.config.language,
        }
    }

    /// Relit `config.toml` après une modification par la fenêtre, et redémarre le rendu
    /// si ce qui est affiché a changé.
    fn reload_config(&mut self) {
        let config = match Config::load(&self.config_path) {
            Ok(config) => config,
            Err(err) => {
                tracing::error!(%err, "relecture de la configuration impossible");
                return;
            }
        };
        let display_changed = config.active != self.config.active
            || config.video != self.config.video
            || config.max_fps != self.config.max_fps
            || config.performance.effective_fps(config.max_fps)
                != self.config.performance.effective_fps(self.config.max_fps)
            || config.screens != self.config.screens
            || config.span != self.config.span
            || config.desync != self.config.desync
            || config.layout_signature() != self.config.layout_signature()
            || self.video_override.is_some();
        tracing::info!(rendu_modifie = display_changed, "configuration relue");
        let hotkeys_changed = config.hotkeys != self.config.hotkeys;
        if config.wallpaper != self.config.wallpaper {
            tracing::info!("réglages du fond modifiés (appliqués en direct)");
        }
        self.config = config;
        if hotkeys_changed {
            self.apply_hotkeys();
        }
        self.recording.sync_replay(&self.config);
        self.publish_look();
        self.video_override = None;
        self.options.max_fps = self
            .config
            .performance
            .effective_fps(self.config.max_fps)
            .clamp(1, 240);
        if display_changed {
            self.restart();
        }
    }

    /// Commande reçue de la fenêtre.
    fn handle_ipc(&mut self, command: Command) {
        // Toute commande vient de la fenêtre : elle est ouverte (statistiques utiles).
        self.watch.ui_seen();
        match command {
            Command::ConfigChanged => self.reload_config(),
            Command::StartRecording => {
                // Les réglages de capture viennent d'être enregistrés par la fenêtre.
                if let Ok(config) = Config::load(&self.config_path) {
                    self.config.capture = config.capture;
                }
                self.recording.start(&self.config);
            }
            Command::StopRecording => self.recording.stop(&self.config),
            Command::SaveReplay => self.recording.save_replay(&self.config),
            Command::Status => {}
            Command::OpenWindow => self.open_window(),
        }
        self.publish_status();
    }

    /// Met à jour l'état renvoyé à la fenêtre.
    fn publish_status(&self) {
        wp_ffi::ipc::publish_status(MainStatus {
            recording: self.recording.is_recording(),
            replay: self.recording.is_replay_active(),
        });
    }

    /// Transmet les réglages de l'éditeur au décodeur et aux rendus (sans recharger).
    fn publish_look(&mut self) {
        *self.look.write().unwrap_or_else(PoisonError::into_inner) = self.config.wallpaper.clone();
        *self.sound.write().unwrap_or_else(PoisonError::into_inner) = self.config.audio.clone();
        // Fonds propres : même principe, un jeu de réglages partagé par écran.
        for display in &self.config.displays {
            let shared = self
                .screen_looks
                .entry(display.screen.clone())
                .or_insert_with(|| SharedSettings::new(RwLock::new(display.settings.clone())));
            *shared.write().unwrap_or_else(PoisonError::into_inner) = display.settings.clone();
        }
        let config = &self.config;
        self.screen_looks
            .retain(|key, _| config.displays.iter().any(|d| &d.screen == key));
    }

    /// Ce que la session doit afficher, d'après la configuration.
    fn plan(&mut self) -> Plan {
        self.publish_look();
        Plan {
            screens: self.config.screens.clone(),
            common: Source {
                video: self.video().map(Path::to_path_buf),
                settings: Arc::clone(&self.look),
            },
            own: self
                .config
                .displays
                .iter()
                .filter_map(|d| {
                    let settings = Arc::clone(self.screen_looks.get(&d.screen)?);
                    Some((
                        d.screen.clone(),
                        Source {
                            video: Some(d.video.clone()),
                            settings,
                        },
                    ))
                })
                .collect(),
            span: self.config.span,
            resume: HashMap::new(),
            zero_copy: !self.no_zero_copy,
            desync: self.config.desync,
        }
    }

    /// (Ré)enregistre les raccourcis globaux de la configuration.
    fn apply_hotkeys(&mut self) {
        if let Some(hotkeys) = self.hotkeys.as_mut() {
            hotkeys.apply(&self.config.hotkeys);
        }
    }

    /// Ouvre la fenêtre de bibliothèque (processus séparé, instance unique).
    fn open_window(&self) {
        open_window(&self.exe);
    }

    fn save_config(&self) {
        if let Err(err) = self.config.save(&self.config_path) {
            tracing::error!(%err, "configuration non enregistrée");
        }
    }

    /// Arrête une session. Si un de ses threads a dû être abandonné (bloqué dans le
    /// pilote), le contexte GPU est recréé : l'ancien peut être resté verrouillé.
    fn stop_session(&mut self, session: Session) {
        let before = wp_core::threads::abandoned_count();
        session.stop();
        self.renew_gpu_after(before);
    }

    /// Recrée le contexte GPU si des threads ont été abandonnés depuis que leur compteur
    /// valait `before`. Renvoie vrai dans ce cas.
    fn renew_gpu_after(&mut self, before: usize) -> bool {
        let stuck = wp_core::threads::abandoned_count() > before;
        if stuck {
            match GpuContext::new(self.backend) {
                Ok(gpu) => {
                    tracing::warn!(gpu = %gpu.describe(), "contexte GPU recréé après un thread bloqué");
                    self.gpu = gpu;
                }
                Err(err) => tracing::error!(%err, "contexte GPU non recréé"),
            }
        }
        stuck
    }

    /// Libère les décodeurs (jeu, session verrouillée…) en gardant les fenêtres et la
    /// dernière image.
    fn rest(&mut self) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let before = wp_core::threads::abandoned_count();
        session.rest();
        tracing::info!("veille profonde : décodeurs libérés, dernière image gardée");
        if self.renew_gpu_after(before) {
            // Les rendus tiennent encore l'ancien contexte GPU : tout reconstruire.
            self.restart();
        }
    }

    /// Rouvre les décodeurs après [`Self::rest`].
    fn wake(&mut self) {
        let started = Instant::now();
        if let Some(session) = self.session.as_mut() {
            session.wake(&self.gpu, &self.sound);
            tracing::info!(
                ms = started.elapsed().as_millis(),
                "sortie de veille profonde"
            );
        }
    }

    /// (Re)démarre la session si le fond animé est actif.
    fn restart(&mut self) {
        self.rebuild_at = None;
        // Reconstruction pendant la veille (écran éteint…) : reprise au même endroit.
        let mut resume = HashMap::new();
        if let Some(old) = self.session.take() {
            if old.is_resting() {
                resume = old.positions();
            }
            self.stop_session(old);
        }
        if !self.config.active {
            return;
        }
        let mut plan = self.plan();
        plan.resume = resume;
        match Session::start(&self.gpu, self.options, &plan, &self.sound) {
            Ok(s) => self.session = Some(s),
            // Le contrôle de santé réessaiera (Explorer peut être encore en démarrage).
            Err(err) => tracing::error!(err = format!("{err:#}"), "démarrage de la session échoué"),
        }
    }

    fn handle(&mut self, command: TrayCommand, quit: &AtomicBool) {
        match command {
            TrayCommand::Quit => quit.store(true, Ordering::Relaxed),
            TrayCommand::OpenWindow => self.open_window(),
            TrayCommand::OpenTab(tab) => {
                // La fenêtre lit ce fichier (au lancement ou si elle est déjà ouverte).
                let _ = std::fs::write(paths::data_dir().join("onglet.txt"), tab);
                self.open_window();
            }
            TrayCommand::SetPaused(paused) => {
                tracing::info!(pause = paused, "pause manuelle");
                self.manual_pause = paused;
            }
            TrayCommand::SetActive(active) if active != self.config.active => {
                tracing::info!(actif = active, "bascule du fond animé");
                self.config.active = active;
                self.save_config();
                self.restart();
            }
            TrayCommand::SetActive(_) => {}
            TrayCommand::SetReplay(enabled) => {
                tracing::info!(replay = enabled, "bascule du replay");
                self.config.replay.enabled = enabled;
                self.save_config();
                self.recording.sync_replay(&self.config);
                self.publish_status();
            }
            TrayCommand::SetSound(enabled) => {
                tracing::info!(son = enabled, "bascule du son du fond");
                self.config.audio.enabled = enabled;
                self.publish_look();
                self.save_config();
            }
            TrayCommand::ChooseVideo => {
                let start_dir = self.video().and_then(Path::parent).map(Path::to_path_buf);
                if let Some(path) = dialog::pick_video(start_dir.as_deref()) {
                    tracing::info!(fichier = %path.display(), "vidéo choisie");
                    self.video_override = None;
                    self.config.video = Some(path);
                    // Nouvelle vidéo choisie depuis l'icône : réglages neutres.
                    self.config.wallpaper = WallpaperSettings::default();
                    self.publish_look();
                    // Choisir une vidéo, c'est vouloir la voir.
                    self.config.active = true;
                    self.save_config();
                    self.restart();
                }
            }
            TrayCommand::ClearVideo => {
                tracing::info!("retour au dégradé");
                self.video_override = None;
                self.config.video = None;
                self.config.wallpaper = WallpaperSettings::default();
                self.publish_look();
                self.save_config();
                self.restart();
            }
            TrayCommand::ToggleRecording => {
                self.recording.toggle(&self.config);
                self.publish_status();
            }
            TrayCommand::SaveReplay => self.recording.save_replay(&self.config),
            TrayCommand::SetAutostart(enabled) => match autostart::set(enabled, &self.exe) {
                Ok(()) => tracing::info!(actif = enabled, "démarrage avec Windows"),
                Err(err) => tracing::error!(%err, "démarrage avec Windows non modifié"),
            },
        }
    }
}

/// Lance la fenêtre (`--ui`), qui revient au premier plan si elle est déjà ouverte.
fn open_window(exe: &Path) {
    wp_ffi::ipc::allow_foreground_for_children();
    match std::process::Command::new(exe).arg("--ui").spawn() {
        Ok(_) => tracing::info!("fenêtre ouverte"),
        Err(err) => tracing::error!(%err, "ouverture de la fenêtre impossible"),
    }
}

fn run(cli: &Cli) -> anyhow::Result<()> {
    let Some(_instance) = SingleInstance::acquire().context("verrou d'instance unique")? else {
        // Relancer l'appli, c'est vouloir la voir : celle qui tourne ouvre sa fenêtre.
        tracing::info!("36Wallpapers tourne déjà : ouverture de sa fenêtre");
        if !wp_ffi::ipc::ask_open_window(START_PATIENCE) {
            // Bloquée, ou version plus ancienne : la fenêtre est un processus à part.
            tracing::warn!("l'appli en marche ne répond pas : fenêtre ouverte directement");
            open_window(&std::env::current_exe().context("chemin de l'exécutable")?);
        }
        return Ok(());
    };

    // Avant toute fenêtre : coordonnées en pixels physiques sur chaque écran.
    wp_ffi::enable_per_monitor_dpi_awareness();

    let quit = Arc::new(AtomicBool::new(false));
    {
        let quit = Arc::clone(&quit);
        ctrlc::set_handler(move || quit.store(true, Ordering::Relaxed))
            .context("installation du gestionnaire Ctrl+C")?;
    }

    let config_path = paths::config_path();
    let mut config = Config::load(&config_path).unwrap_or_else(|err| {
        tracing::error!(%err, "configuration illisible, valeurs par défaut");
        Config::default()
    });
    if cli.inactif {
        config.active = false;
    }
    let exe = std::env::current_exe().context("chemin de l'exécutable")?;
    // L'appli a pu être déplacée depuis l'inscription au démarrage : on corrige le chemin.
    if autostart::is_enabled() && !autostart::points_to(&exe) {
        tracing::info!("chemin de démarrage automatique mis à jour");
        if let Err(err) = autostart::set(true, &exe) {
            tracing::warn!(%err, "mise à jour du démarrage automatique impossible");
        }
    }

    let backend = match cli.backend {
        BackendArg::Dx12 => Backend::Dx12,
        BackendArg::Vulkan => Backend::Vulkan,
    };
    let gpu = GpuContext::new(backend).context("initialisation du GPU")?;
    tracing::info!(gpu = %gpu.describe(), "GPU prêt");

    // La pompe et l'icône vivent sur ce thread, qui possède aussi les fenêtres de rendu.
    let pump = MessagePump::new().context("fenêtre d'événements")?;
    let options = RenderOptions {
        max_fps: cli
            .fps
            .unwrap_or_else(|| config.performance.effective_fps(config.max_fps))
            .clamp(1, 240),
    };
    let config_wallpaper = config.wallpaper.clone();
    let config_audio = config.audio.clone();
    let mut app = App {
        gpu,
        backend,
        options,
        config,
        config_path,
        video_override: cli.video.clone(),
        exe,
        session: None,
        rebuild_at: None,
        recording: RecordingControl::default(),
        look: SharedSettings::new(RwLock::new(config_wallpaper)),
        sound: audio::SharedAudio::new(RwLock::new(config_audio)),
        screen_looks: HashMap::new(),
        watch: watch::Watch::default(),
        no_zero_copy: cli.sans_zero_copie,
        manual_pause: false,
        hotkeys: match Hotkeys::new() {
            Ok(h) => Some(h),
            Err(err) => {
                tracing::warn!(%err, "raccourcis globaux indisponibles");
                None
            }
        },
    };
    let mut tray = Tray::new(app.tray_state()).context("icône de la zone de notification")?;
    notify::register(&paths::data_dir().join("icone-36wallpapers.png"));
    app.apply_hotkeys();
    app.recording.sync_replay(&app.config);
    app.publish_status();
    tray.set_state(app.tray_state());
    app.restart();

    if let Some(pid) = cli.fenetres_de {
        wp_ffi::activity::watch_only_process(pid);
    }
    let deadline = cli.duree.map(|s| Instant::now() + Duration::from_secs(s));
    let mut last_check = Instant::now();

    loop {
        for event in pump.wait(app.watch.max_wait_ms()) {
            match event {
                SystemEvent::Quit => quit.store(true, Ordering::Relaxed),
                SystemEvent::ExplorerRestarted | SystemEvent::DisplayChanged
                    if app.config.active =>
                {
                    tracing::info!(?event, "reconstruction programmée");
                    app.rebuild_at = Some(Instant::now() + REBUILD_DEBOUNCE);
                }
                SystemEvent::ExplorerRestarted | SystemEvent::DisplayChanged => {}
                SystemEvent::WindowsChanged => app.watch.windows_changed(),
                SystemEvent::Command(command) => {
                    app.handle_ipc(command);
                    tray.set_state(app.tray_state());
                }
            }
        }

        let commands = tray.poll();
        if !commands.is_empty() {
            for command in commands {
                app.handle(command, &quit);
            }
            tray.set_state(app.tray_state());
        }

        if quit.load(Ordering::Relaxed) || deadline.is_some_and(|d| Instant::now() >= d) {
            break;
        }

        let actions = app.hotkeys.as_mut().map(Hotkeys::poll).unwrap_or_default();
        for action in actions {
            tracing::info!(?action, "raccourci clavier");
            match action {
                HotkeyAction::SaveReplay => app.recording.save_replay(&app.config),
                HotkeyAction::ToggleRecording => app.recording.toggle(&app.config),
            }
            app.publish_status();
            tray.set_state(app.tray_state());
        }

        match app
            .watch
            .tick(app.session.as_mut(), &app.config, app.manual_pause)
        {
            watch::WatchEvent::Sleep => app.rest(),
            watch::WatchEvent::Wake => app.wake(),
            watch::WatchEvent::None => {}
        }

        if app.recording.poll(&app.config) {
            app.publish_status();
            tray.set_state(app.tray_state());
        }

        if app.config.active && last_check.elapsed() >= HEALTH_CHECK {
            last_check = Instant::now();
            if app.rebuild_at.is_none() && app.session.as_ref().is_none_or(|s| !s.is_healthy()) {
                tracing::warn!("surfaces perdues, reconstruction programmée");
                app.rebuild_at = Some(Instant::now() + REBUILD_DEBOUNCE);
            }
        }

        if app.rebuild_at.is_some_and(|t| Instant::now() >= t) {
            app.restart();
        }
    }

    app.recording.stop_all(&app.config);
    if let Some(s) = app.session.take() {
        tracing::debug!("arbre du bureau à l'arrêt :\n{}", s.describe());
        s.stop();
    }
    tracing::info!("arrêt");
    Ok(())
}

/// Logs vers la console et vers `logs\36wallpapers.log.AAAA-MM-JJ` (rotation quotidienne).
fn init_logging(
    level: &str,
    file_name: &str,
) -> anyhow::Result<tracing_appender::non_blocking::WorkerGuard> {
    let dir = paths::logs_dir();
    std::fs::create_dir_all(&dir).with_context(|| format!("création de {}", dir.display()))?;
    let file = tracing_appender::rolling::daily(&dir, file_name);
    let (file_writer, guard) = tracing_appender::non_blocking(file);
    let filter = EnvFilter::try_from_default_env()
        // Nos crates au niveau demandé ; wgpu/naga limités aux erreurs (très bavards en warn).
        .or_else(|_| {
            EnvFilter::try_new(format!("{level},wgpu_core=error,wgpu_hal=error,naga=error"))
        })
        .context("filtre de logs invalide")?;
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_target(false))
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(file_writer),
        )
        .init();
    Ok(guard)
}
