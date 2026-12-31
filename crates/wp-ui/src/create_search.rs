//! Recherche d'images libres sur la page de départ de l'onglet Créer.

use std::collections::HashMap;
use std::sync::mpsc;

use eframe::egui::{self, Color32, ColorImage};
use wp_core::i18n::Language;
use wp_scene::{Bundle, Picture};
use wp_system::gallery::{Found, Source};

use super::UiApp;
use super::create::{CreateState, tile};
use super::create_words as w;
use crate::preview::color_image;
use crate::project::Project;

/// Largeur des vignettes gardées en mémoire (px).
const THUMB_WIDTH: u32 = 320;

#[derive(Debug)]
enum Event {
    Found(Vec<Found>),
    /// Vignette d'une page, déjà réduite.
    Thumb(String, ColorImage),
    Failed(Source, String),
}

#[derive(Default)]
pub(super) struct Search {
    words: String,
    /// Mots de la recherche affichée (« Plus » les reprend).
    asked: String,
    source: Option<Source>,
    page: u32,
    running: Option<mpsc::Receiver<Event>>,
    items: Vec<(Found, Option<egui::TextureHandle>)>,
    problems: Vec<String>,
    /// Images déjà affichées avant cette page : elles ne bougent plus.
    shown: usize,
}

impl Search {
    fn start(&mut self, ctx: &egui::Context, page: u32) {
        if page == 0 {
            self.items.clear();
            self.asked = self.words.trim().to_owned();
        }
        self.problems.clear();
        self.shown = self.items.len();
        self.page = page;
        if self.asked.is_empty() {
            self.running = None;
            return;
        }
        // L'ancien récepteur est lâché : les fils de la recherche précédente s'arrêtent.
        let (tx, rx) = mpsc::channel();
        for source in Source::ALL {
            if self.source.is_some_and(|only| only != source) {
                continue;
            }
            let (tx, ctx, words) = (tx.clone(), ctx.clone(), self.asked.clone());
            let thread = std::thread::Builder::new()
                .name("images-libres".into())
                .spawn(move || look(source, &words, page, &tx, &ctx));
            if let Err(err) = thread {
                tracing::error!(%err, "recherche impossible");
            }
        }
        self.running = Some(rx);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.running else { return };
        loop {
            match rx.try_recv() {
                Ok(Event::Found(found)) => {
                    let before = self.shown;
                    for (rank, f) in found.into_iter().enumerate() {
                        if self.items.iter().any(|(old, _)| old.page == f.page) {
                            continue;
                        }
                        // Les sites se mêlent : le premier de chacun, puis le deuxième…
                        let at = self.items[before..]
                            .iter()
                            .scan(HashMap::new(), |seen, (old, _)| {
                                let n: &mut usize = seen.entry(old.source).or_default();
                                *n += 1;
                                Some(*n - 1)
                            })
                            .position(|other| other > rank)
                            .map_or(self.items.len(), |i| before + i);
                        self.items.insert(at, (f, None));
                    }
                }
                Ok(Event::Thumb(page, image)) => {
                    if let Some((_, slot)) = self.items.iter_mut().find(|(f, _)| f.page == page) {
                        *slot = Some(ctx.load_texture(page, image, egui::TextureOptions::LINEAR));
                    }
                }
                Ok(Event::Failed(source, problem)) => {
                    self.problems.push(format!("{} : {problem}", source.name()));
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.running = None;
                    return;
                }
            }
        }
    }
}

/// Cherche dans une source, puis charge ses vignettes une par une (un seul fil par site).
fn look(source: Source, words: &str, page: u32, tx: &mpsc::Sender<Event>, ctx: &egui::Context) {
    let mut found = match source.search(words, page) {
        Ok(found) => found,
        Err(err) => {
            tracing::warn!(source = source.name(), %err, "recherche d'images en échec");
            let _ = tx.send(Event::Failed(source, err.to_string()));
            ctx.request_repaint();
            return;
        }
    };
    // Les images en largeur d'abord : ce sont elles qui remplissent un écran.
    found.sort_by_key(|f| f.height > f.width);
    if tx.send(Event::Found(found.clone())).is_err() {
        return;
    }
    ctx.request_repaint();
    for f in found {
        let thumb = f
            .load_thumb()
            .map_err(|err| err.to_string())
            .and_then(|bytes| Picture::decode(&bytes).map_err(|err| err.to_string()));
        match thumb {
            Ok(picture) => {
                let height = (picture.height * THUMB_WIDTH / picture.width.max(1)).max(1);
                let small = picture.resized(THUMB_WIDTH, height);
                if tx.send(Event::Thumb(f.page, color_image(&small))).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            Err(err) => tracing::debug!(source = source.name(), %err, "vignette illisible"),
        }
    }
}

/// Télécharge l'image choisie et en fait une scène qui garde son origine.
fn fetch(found: &Found) -> Result<Project, String> {
    let bytes = found.load_picture().map_err(|err| err.to_string())?;
    let mut bundle = Bundle::from_picture(bytes, &found.title).map_err(|err| err.to_string())?;
    bundle.scene.credit = Some(found.credit());
    Ok(Project::new(bundle, None))
}

impl UiApp {
    pub(super) fn search_ui(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        st: &mut CreateState,
        lang: Language,
    ) {
        ui.heading(w::SEARCH_TITLE.get(lang));
        if !self.config.creation.image_search {
            ui.weak(w::SET_SEARCH_HELP.get(lang));
            if ui.button(w::SEARCH_ENABLE.get(lang)).clicked() {
                self.config.creation.image_search = true;
                self.update_config(|c| c.creation.image_search = true);
            }
            return;
        }
        st.free.poll(ctx);
        let mut start = None;
        ui.horizontal(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut st.free.words)
                    .hint_text(w::SEARCH_HINT.get(lang))
                    .desired_width(320.0),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            egui::ComboBox::from_id_salt("source-images")
                .selected_text(st.free.source.map_or(w::SEARCH_ALL.get(lang), Source::name))
                .width(190.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut st.free.source, None, w::SEARCH_ALL.get(lang));
                    for source in Source::ALL {
                        ui.selectable_value(&mut st.free.source, Some(source), source.name());
                    }
                });
            if ui
                .button(format!("🔍 {}", w::SEARCH_GO.get(lang)))
                .clicked()
                || enter
            {
                start = Some(0);
            }
            if st.free.running.is_some() {
                ui.spinner();
            }
        });
        for problem in &st.free.problems {
            ui.colored_label(Color32::from_rgb(230, 170, 60), problem);
        }
        if st.free.running.is_none()
            && st.free.items.is_empty()
            && !st.free.asked.is_empty()
            && st.free.problems.is_empty()
        {
            ui.weak(w::SEARCH_NOTHING.get(lang));
        }
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            for (found, texture) in &st.free.items {
                let room = egui::Vec2::new(200.0, 186.0);
                let layout = egui::Layout::top_down(egui::Align::Min);
                ui.allocate_ui_with_layout(room, layout, |ui| {
                    ui.set_width(200.0);
                    if tile(ui, texture.as_ref(), &found.title) {
                        chosen = Some(found.clone());
                    }
                    let author = if found.author.is_empty() {
                        found.source.name()
                    } else {
                        &found.author
                    };
                    ui.add(egui::Label::new(egui::RichText::new(author).weak()).truncate());
                    ui.add(egui::Label::new(egui::RichText::new(&found.license).weak()).truncate())
                        .on_hover_text(found.credit().line());
                    ui.add_space(6.0);
                });
            }
        });
        if !st.free.items.is_empty()
            && st.free.running.is_none()
            && ui.button(w::SEARCH_MORE.get(lang)).clicked()
        {
            start = Some(st.free.page + 1);
        }
        if let Some(page) = start {
            st.free.start(ctx, page);
        }
        if let Some(found) = chosen {
            let failed = w::OPEN_FAILED.get(lang);
            st.open_later(ctx, move || {
                fetch(&found).map_err(|err| format!("{failed} : {err}"))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(source: Source, n: usize) -> Found {
        Found {
            source,
            title: String::new(),
            author: String::new(),
            license: "CC0".into(),
            page: format!("{source:?}{n}"),
            thumb: String::new(),
            full: String::new(),
            width: 2000,
            height: 1000,
        }
    }

    #[test]
    fn sites_are_mixed_and_never_repeated() {
        let ctx = egui::Context::default();
        let mut search = Search::default();
        let (tx, rx) = mpsc::channel();
        search.running = Some(rx);
        for source in [Source::Met, Source::Commons] {
            tx.send(Event::Found((0..3).map(|n| found(source, n)).collect()))
                .unwrap();
        }
        tx.send(Event::Found(vec![found(Source::Met, 1)])).unwrap();
        drop(tx);
        search.poll(&ctx);
        let pages: Vec<&str> = search.items.iter().map(|(f, _)| f.page.as_str()).collect();
        assert_eq!(
            pages,
            ["Met0", "Commons0", "Met1", "Commons1", "Met2", "Commons2"]
        );
        assert!(search.running.is_none());
    }
}
