//! Outils de l'étape 9 : export vidéo, pack `.36wp`, moments forts, sauvegarde et
//! restauration de la configuration, et barre des tâches en cours.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, RichText, Vec2};
use wp_codec::{ExportFormat, ExportOptions};
use wp_core::backup::{self, Manifest};
use wp_core::effects::WallpaperSettings;
use wp_core::highlights::Highlight;
use wp_core::library::{Library, VideoEntry, format_duration};
use wp_core::{pack, paths};
use wp_system::dialog;

use super::{ACCENT, UiApp, same_path};
use crate::jobs::{Job, Outcome};

/// Fenêtre « Exporter en vidéo ».
#[derive(Debug, Clone)]
pub(super) struct ExportDialog {
    path: PathBuf,
    title: String,
    settings: WallpaperSettings,
    format: ExportFormat,
    size: Option<(u32, u32)>,
    audio: bool,
}

/// Résultats d'une recherche de moments forts.
#[derive(Debug, Clone)]
pub(super) struct HighlightsView {
    id: i64,
    title: String,
    list: Vec<Highlight>,
}

fn now_stamp() -> String {
    wp_ffi::time::LocalTime::now().file_stamp()
}

impl UiApp {
    /// Réglages à appliquer à un média : ceux affichés s'il est à l'écran, sinon ceux
    /// enregistrés avec lui.
    pub(super) fn settings_of(&self, entry: &VideoEntry) -> WallpaperSettings {
        if let Some(d) = self
            .config
            .displays
            .iter()
            .find(|d| same_path(&d.video, &entry.path))
        {
            return d.settings.clone();
        }
        if self
            .config
            .video
            .as_deref()
            .is_some_and(|v| same_path(v, &entry.path))
        {
            return self.config.wallpaper.clone();
        }
        self.library
            .settings(entry.id)
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub(super) fn open_export(&mut self, entry: &VideoEntry, settings: WallpaperSettings) {
        self.export_dialog = Some(ExportDialog {
            path: entry.path.clone(),
            title: entry.title.clone(),
            settings,
            format: ExportFormat::Mp4,
            size: None,
            audio: true,
        });
    }

    pub(super) fn export_window(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        let Some(mut d) = self.export_dialog.take() else {
            return;
        };
        let monitors = self.monitors().to_vec();
        let mut open = true;
        let mut start = false;
        let mut cancelled = false;
        egui::Window::new(t.export_video)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.strong(&d.title);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(t.export_format);
                    ui.selectable_value(&mut d.format, ExportFormat::Mp4, "MP4 (H.264)");
                    ui.selectable_value(&mut d.format, ExportFormat::WebM, "WebM (VP9)");
                });
                ui.horizontal(|ui| {
                    ui.label(t.export_size);
                    let text = |s: Option<(u32, u32)>| {
                        s.map_or_else(
                            || t.export_size_source.to_owned(),
                            |(w, h)| format!("{w}×{h}"),
                        )
                    };
                    egui::ComboBox::from_id_salt("export-taille")
                        .selected_text(text(d.size))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut d.size, None, t.export_size_source);
                            for m in &monitors {
                                let size = Some((m.rect.width, m.rect.height));
                                ui.selectable_value(
                                    &mut d.size,
                                    size,
                                    format!("{} — {}", text(size), m.name),
                                );
                            }
                            for size in [
                                (3840, 2160),
                                (2560, 1440),
                                (1920, 1080),
                                (1280, 720),
                                (1080, 1920),
                            ] {
                                ui.selectable_value(&mut d.size, Some(size), text(Some(size)));
                            }
                        });
                });
                ui.checkbox(&mut d.audio, t.export_audio);
                ui.add(egui::Label::new(RichText::new(t.export_hint).weak()).wrap());
                if d.settings.trim_start > 0.0 || d.settings.trim_end.is_some() {
                    ui.label(format!(
                        "{} – {}",
                        format_duration(d.settings.trim_start),
                        d.settings
                            .trim_end
                            .map_or_else(|| "fin".to_owned(), format_duration)
                    ));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    start = ui.button(t.export_start).clicked();
                    cancelled = ui.button(t.cancel).clicked();
                });
            });
        if start {
            let ext = d.format.extension();
            if let Some(dest) = dialog::save_file(
                t.export_video,
                &paths::exports_dir(),
                &format!("{}.{ext}", d.title),
                ext,
                &[ext],
            ) {
                let options = ExportOptions {
                    format: d.format,
                    size: d.size,
                    audio: d.audio,
                };
                let (src, settings) = (d.path.clone(), d.settings.clone());
                let label = format!("{} : {}", t.job_export, d.title);
                self.jobs.push(Job::spawn(
                    label,
                    ctx,
                    move |progress, cancel| match wp_codec::export(
                        &src, &dest, &settings, options, progress, cancel,
                    ) {
                        Ok(report) => Outcome::Exported {
                            path: dest,
                            seconds: report.seconds,
                        },
                        Err(wp_codec::CodecError::Cancelled) => Outcome::Cancelled,
                        Err(err) => Outcome::Failed(err.to_string()),
                    },
                ));
            }
        } else if open && !cancelled {
            self.export_dialog = Some(d);
        }
    }

    pub(super) fn export_pack(&mut self, ctx: &egui::Context, entry: &VideoEntry) {
        let t = self.texts();
        let Some(dest) = dialog::save_file(
            t.export_pack,
            &paths::exports_dir(),
            &format!("{}.{}", entry.title, pack::EXTENSION),
            t.pack_filter,
            &[pack::EXTENSION],
        ) else {
            return;
        };
        let (media, settings, title, tags) = (
            entry.path.clone(),
            self.settings_of(entry),
            entry.title.clone(),
            entry.tags.clone(),
        );
        self.jobs.push(Job::spawn(
            format!("{} : {title}", t.job_pack),
            ctx,
            move |_, _| match pack::create(&media, &settings, &title, &tags, &dest) {
                Ok(_) => Outcome::Packed(dest),
                Err(err) => Outcome::Failed(err.to_string()),
            },
        ));
    }

    pub(super) fn import_pack(&mut self, ctx: &egui::Context, src: PathBuf) {
        let t = self.texts();
        let label = format!(
            "{} : {}",
            t.job_import_pack,
            src.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        );
        self.jobs.push(Job::spawn(label, ctx, move |_, _| {
            match pack::import(&src, &paths::packs_dir()) {
                Ok(imported) => Outcome::PackImported(Box::new(imported)),
                Err(err) => Outcome::Failed(err.to_string()),
            }
        }));
    }

    /// Convertit un dossier d'images numérotées en vidéo, ajoutée ensuite à la bibliothèque.
    pub(super) fn import_sequence(&mut self, ctx: &egui::Context, dir: PathBuf) {
        let t = self.texts();
        let name = dir.file_name().map_or_else(
            || "sequence".to_owned(),
            |n| n.to_string_lossy().into_owned(),
        );
        let imports = paths::data_dir().join("imports");
        let mut dest = imports.join(format!("{name}.mp4"));
        let mut i = 2;
        while dest.exists() {
            dest = imports.join(format!("{name} ({i}).mp4"));
            i += 1;
        }
        self.jobs.push(Job::spawn(
            format!("{} : {name}", t.job_sequence),
            ctx,
            move |progress, cancel| match wp_codec::import_sequence(
                &dir, 30, &dest, progress, cancel,
            ) {
                Ok(_) => Outcome::Imported(dest),
                Err(wp_codec::CodecError::Cancelled) => Outcome::Cancelled,
                Err(err) => Outcome::Failed(err.to_string()),
            },
        ));
    }

    pub(super) fn find_highlights(&mut self, ctx: &egui::Context, entry: &VideoEntry) {
        let t = self.texts();
        let (id, path) = (entry.id, entry.path.clone());
        self.jobs.push(Job::spawn(
            format!("{} : {}", t.job_highlights, entry.title),
            ctx,
            move |progress, cancel| match wp_codec::find_highlights(
                &path, 10.0, 6, progress, cancel,
            ) {
                Ok(list) => Outcome::Highlights { id, list },
                Err(wp_codec::CodecError::Cancelled) => Outcome::Cancelled,
                Err(err) => Outcome::Failed(err.to_string()),
            },
        ));
    }

    pub(super) fn highlights_window(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        let Some(view) = self.highlights.take() else {
            return;
        };
        let mut open = true;
        let mut chosen: Option<(Highlight, bool)> = None;
        egui::Window::new(format!("{} — {}", t.highlights_title, view.title))
            .collapsible(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.add(egui::Label::new(RichText::new(t.highlights_hint).weak()).wrap());
                ui.add_space(6.0);
                if view.list.is_empty() {
                    ui.label(t.highlights_none);
                }
                for h in &view.list {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} – {}",
                                format_duration(h.start),
                                format_duration(h.end)
                            ))
                            .monospace(),
                        );
                        ui.add(
                            egui::ProgressBar::new(h.score)
                                .desired_width(90.0)
                                .fill(ACCENT),
                        );
                        if ui.button(t.highlight_loop).clicked() {
                            chosen = Some((*h, false));
                        }
                        if ui.button(t.highlight_export).clicked() {
                            chosen = Some((*h, true));
                        }
                    });
                }
            });
        if let Some((h, export)) = chosen
            && let Some(entry) = self.entries.iter().find(|e| e.id == view.id).cloned()
        {
            let settings = WallpaperSettings {
                trim_start: h.start,
                trim_end: Some(h.end),
                ..self.settings_of(&entry)
            };
            if export {
                self.open_export(&entry, settings);
            } else {
                self.open_editor(&entry);
                if let Some(ed) = self.editor.as_mut() {
                    ed.set_trim(h.start, h.end);
                }
                self.tab = super::Tab::Library;
            }
            self.highlights = Some(view);
        } else if open {
            self.highlights = Some(view);
        }
    }

    /// Section « Sauvegarde de la configuration » des Paramètres.
    pub(super) fn backup_ui(&mut self, ui: &mut egui::Ui) {
        let t = self.texts();
        ui.heading(t.settings_backup);
        ui.horizontal(|ui| {
            if ui.button(t.backup_create).clicked()
                && let Some(dest) = dialog::save_file(
                    t.backup_create,
                    &backup::auto_dir(&paths::data_dir()),
                    &format!("36Wallpapers_sauvegarde_{}.zip", now_stamp()),
                    t.backup_filter,
                    &["zip"],
                )
            {
                let label = t.job_backup.to_owned();
                let ctx = ui.ctx().clone();
                self.jobs.push(Job::spawn(label, &ctx, move |_, _| {
                    let created = wp_ffi::time::LocalTime::now().display();
                    match backup::create(
                        &paths::data_dir(),
                        &dest,
                        env!("CARGO_PKG_VERSION"),
                        &created,
                    ) {
                        Ok(_) => Outcome::BackedUp(dest),
                        Err(err) => Outcome::Failed(err.to_string()),
                    }
                }));
            }
            if ui.button(t.backup_restore).clicked()
                && let Some(src) = dialog::pick_file(t.backup_restore, t.backup_filter, &["zip"])
            {
                match backup::inspect(&src) {
                    Ok(manifest) => self.restore_confirm = Some((src, manifest)),
                    Err(err) => {
                        self.notice = Some((
                            format!("{} : {err}", t.job_failed),
                            std::time::Instant::now(),
                        ))
                    }
                }
            }
        });
        ui.add(egui::Label::new(RichText::new(t.backup_help).weak()).wrap());
    }

    pub(super) fn restore_window(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        let Some((src, manifest)) = self.restore_confirm.take() else {
            return;
        };
        let mut open = true;
        let mut confirmed = false;
        let mut cancelled = false;
        egui::Window::new(t.backup_restore)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(t.restore_confirm);
                ui.strong(
                    src.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                );
                ui.weak(format!(
                    "{} {} · {} {} · {} {}",
                    manifest.media_count,
                    t.restore_media,
                    manifest.preset_count,
                    t.restore_presets,
                    t.restore_created,
                    manifest.created
                ));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    confirmed = ui.button(t.backup_restore).clicked();
                    cancelled = ui.button(t.cancel).clicked();
                });
            });
        if confirmed {
            self.restore(&src, &manifest);
        } else if open && !cancelled {
            self.restore_confirm = Some((src, manifest));
        }
    }

    /// Restaure une sauvegarde : l'état actuel est d'abord sauvegardé, la bibliothèque
    /// est fermée le temps de la remplacer, puis l'appli principale relit la configuration.
    fn restore(&mut self, src: &Path, _manifest: &Manifest) {
        let t = self.texts();
        let data = paths::data_dir();
        let safety =
            backup::auto_dir(&data).join(format!("avant-restauration_{}.zip", now_stamp()));
        let _ = std::fs::create_dir_all(backup::auto_dir(&data));
        let created = wp_ffi::time::LocalTime::now().display();
        if let Err(err) = backup::create(&data, &safety, env!("CARGO_PKG_VERSION"), &created) {
            self.notice = Some((
                format!("{} : {err}", t.job_failed),
                std::time::Instant::now(),
            ));
            return;
        }
        // Fermer notre connexion à la base pendant le remplacement.
        match Library::open_in_memory() {
            Ok(memory) => drop(std::mem::replace(&mut self.library, memory)),
            Err(err) => tracing::error!(%err, "bibliothèque en mémoire"),
        }
        let result = backup::restore(src, &data);
        match Library::open(&paths::library_path()) {
            Ok(lib) => self.library = lib,
            Err(err) => tracing::error!(%err, "réouverture de la bibliothèque"),
        }
        match result {
            Ok(_) => {
                tracing::info!(fichier = %src.display(), sauvegarde_precedente = %safety.display(), "configuration restaurée");
                self.textures.clear();
                self.missing_textures.clear();
                self.reload_entries();
                if let Ok(config) = wp_core::config::Config::load(&paths::config_path()) {
                    self.config = config;
                }
                let _ = wp_ffi::ipc::notify_config_changed();
                self.notice = Some((t.done_restore.to_owned(), std::time::Instant::now()));
            }
            Err(err) => {
                self.notice = Some((
                    format!("{} : {err}", t.job_failed),
                    std::time::Instant::now(),
                ));
            }
        }
    }

    /// Termine les tâches finies et affiche leur résultat.
    pub(super) fn poll_jobs(&mut self) {
        let t = self.texts();
        let mut finished = Vec::new();
        self.jobs.retain(|job| match job.poll() {
            Some(outcome) => {
                finished.push((job.label.clone(), outcome));
                false
            }
            None => true,
        });
        for (label, outcome) in finished {
            let message = match outcome {
                Outcome::Exported { path, seconds } => {
                    tracing::info!(fichier = %path.display(), secondes = seconds, "export terminé");
                    self.last_output = Some(path.clone());
                    format!("{} : {} ({seconds:.1} s)", t.done_export, file_name(&path))
                }
                Outcome::Imported(path) => {
                    if let Ok(Some(id)) = self.library.add(&path) {
                        self.worker.submit(id, path.clone());
                    }
                    self.reload_entries();
                    format!("+1 : {}", file_name(&path))
                }
                Outcome::Packed(path) => {
                    self.last_output = Some(path.clone());
                    format!("{} : {}", t.done_pack, file_name(&path))
                }
                Outcome::BackedUp(path) => {
                    self.last_output = Some(path.clone());
                    format!("{} : {}", t.done_backup, file_name(&path))
                }
                Outcome::PackImported(imported) => {
                    if let Ok(Some(id)) = self.library.add(&imported.media_path) {
                        let _ = self.library.set_tags(id, &imported.info.tags);
                        let _ = self.library.set_settings(id, &imported.settings);
                        self.worker.submit(id, imported.media_path.clone());
                    }
                    self.reload_entries();
                    format!("+1 : {}", imported.info.title)
                }
                Outcome::Highlights { id, list } => {
                    let title = self
                        .entries
                        .iter()
                        .find(|e| e.id == id)
                        .map(|e| e.title.clone())
                        .unwrap_or_default();
                    self.highlights = Some(HighlightsView { id, title, list });
                    continue;
                }
                Outcome::AudioChecked(found) => {
                    for (id, has_audio) in found {
                        let _ = self.library.set_has_audio(id, has_audio);
                    }
                    self.reload_entries();
                    continue;
                }
                Outcome::Cancelled => continue,
                Outcome::Failed(err) => {
                    tracing::error!(tâche = %label, %err, "tâche en échec");
                    format!("{} ({label}) : {err}", t.job_failed)
                }
            };
            self.notice = Some((message, std::time::Instant::now()));
        }
    }

    /// Tâches en cours (bas de fenêtre) : avancement et annulation.
    pub(super) fn jobs_bar(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        if self.jobs.is_empty() && self.last_output.is_none() {
            return;
        }
        egui::TopBottomPanel::bottom("taches").show(ctx, |ui| {
            for job in &self.jobs {
                ui.horizontal(|ui| {
                    ui.label(&job.label);
                    ui.add(
                        egui::ProgressBar::new(job.fraction())
                            .desired_width(220.0)
                            .show_percentage(),
                    );
                    if ui.button(t.cancel).clicked() {
                        job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                });
            }
            if self.jobs.is_empty()
                && let Some(path) = self.last_output.clone()
            {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("✔ {}", file_name(&path)))
                            .color(Color32::from_rgb(120, 200, 140)),
                    );
                    if ui.button(t.open_file_folder).clicked() {
                        super::show_in_explorer(&path);
                    }
                    if ui.small_button("✖").clicked() {
                        self.last_output = None;
                    }
                });
            }
        });
        if !self.jobs.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}
