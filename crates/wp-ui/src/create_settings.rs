//! Paramètres, partie « Création » : détection, images libres, assistant local.

use eframe::egui::{self, Color32};
use wp_system::dialog;
use wp_vision::models::Model;

use super::UiApp;
use super::create_words as w;

impl UiApp {
    pub(super) fn creation_ui(&mut self, ui: &mut egui::Ui) {
        let lang = self.config.language;
        let mut creation = self.config.creation.clone();
        ui.heading(w::SET_TITLE.get(lang));

        ui.checkbox(&mut creation.auto_detect, w::SET_AUTO.get(lang));
        let dir = self.models_dir();
        let missing = Model::ALL
            .into_iter()
            .filter(|m| !dir.join(m.file()).is_file())
            .count();
        ui.horizontal(|ui| {
            if missing == 0 {
                ui.colored_label(Color32::from_rgb(90, 190, 120), w::SET_MODELS_OK.get(lang));
            } else {
                ui.colored_label(
                    Color32::from_rgb(230, 170, 60),
                    format!(
                        "{} ({missing}/{})",
                        w::SET_MODELS_NONE.get(lang),
                        Model::ALL.len()
                    ),
                );
            }
            if ui.button(w::SET_MODELS_DIR.get(lang)).clicked()
                && let Some(chosen) = dialog::pick_folder(w::SET_MODELS_DIR.get(lang))
            {
                creation.models_dir = Some(chosen);
            }
            if creation.models_dir.is_some() && ui.button(w::RESET.get(lang)).clicked() {
                creation.models_dir = None;
            }
        });
        ui.weak(dir.display().to_string());
        ui.collapsing(w::SET_MODELS_LIST.get(lang), |ui| {
            egui::Grid::new("modeles")
                .num_columns(3)
                .striped(true)
                .show(ui, |ui| {
                    for model in Model::ALL {
                        let card = model.card();
                        let size = std::fs::metadata(dir.join(model.file())).map_or_else(
                            |_| "—".to_owned(),
                            |m| format!("{} Mo", m.len().div_ceil(1_000_000)),
                        );
                        ui.label(card.name).on_hover_text(card.usage);
                        ui.label(size);
                        ui.weak(card.license);
                        ui.end_row();
                    }
                });
        });
        ui.add_space(8.0);

        ui.checkbox(&mut creation.image_search, w::SET_SEARCH.get(lang));
        ui.weak(w::SET_SEARCH_HELP.get(lang));
        ui.add_space(8.0);

        ui.label(w::SET_ASSISTANT.get(lang));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut creation.assistant_url).desired_width(220.0));
            for (name, url) in [
                ("Ollama", "http://127.0.0.1:11434"),
                ("LM Studio", "http://127.0.0.1:1234"),
            ] {
                if ui.button(name).clicked() {
                    url.clone_into(&mut creation.assistant_url);
                    creation.assistant_model.clear();
                }
            }
        });
        ui.weak(w::SET_ASSISTANT_HELP.get(lang));

        if creation != self.config.creation {
            self.config.creation = creation.clone();
            self.update_config(|c| c.creation = creation);
        }
    }
}
