//! Assistant IA facultatif : une IA de ce PC (Ollama, LM Studio), ou n'importe quelle
//! autre par copier-coller. Dans les deux cas, seule une **description** revient ; elle est
//! contrôlée, et un effet écrit par l'IA passe un essai caché avant d'être montré.

use std::sync::mpsc;

use eframe::egui::{self, Color32};
use wp_core::i18n::Language;
use wp_scene::Bundle;
use wp_scene::assistant::{self, Applied};

use super::UiApp;
use super::create::CreateState;
use super::create_words as w;

#[derive(Debug, Default)]
pub(super) struct Assistant {
    pub open: bool,
    reply: String,
    /// Autoriser les effets écrits par l'IA.
    custom: bool,
    models: Vec<String>,
    looking: Option<mpsc::Receiver<Result<Vec<String>, String>>>,
    asking: Option<mpsc::Receiver<Result<String, String>>>,
    /// Scène en cours d'essai caché.
    trial: Option<(Box<Bundle>, Applied)>,
    copied: bool,
}

/// Lance un travail à part et réveille la fenêtre à la fin.
fn later<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<mpsc::Receiver<T>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("assistant".into())
        .spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        })
        .map_err(|err| tracing::error!(%err, "assistant impossible"))
        .ok()
        .map(|_| rx)
}

fn said(applied: &Applied, lang: Language) -> String {
    let mut out = if applied.message.is_empty() {
        w::REQUEST_ADDED.get(lang).to_owned()
    } else {
        applied.message.clone()
    };
    if !applied.dropped.is_empty() {
        out = format!(
            "{out} · {} : {}",
            w::AI_DROPPED.get(lang),
            applied.dropped.join(", ")
        );
    }
    out
}

impl CreateState {
    /// Contrôle une réponse. Sans effet écrit par l'IA, elle s'applique aussitôt.
    pub(super) fn take_reply(&mut self, ctx: &egui::Context, reply: &str, lang: Language) {
        let Some(project) = &self.project else { return };
        let mut next = project.bundle.clone();
        match assistant::apply(&mut next.scene, reply, self.ai.custom) {
            Err(err) => self.answer = format!("{} : {err}", w::AI_REFUSED.get(lang)),
            Ok(applied) if next.scene.custom.is_empty() => {
                self.answer = said(&applied, lang);
                if let Some(project) = &mut self.project {
                    project.bundle = next;
                }
                self.ai.reply.clear();
            }
            Ok(applied) => {
                self.answer = w::AI_TRIAL.get(lang).to_owned();
                self.preview(ctx).request_trial(next.clone());
                self.ai.trial = Some((Box::new(next), applied));
            }
        }
    }

    pub(super) fn poll_assistant(&mut self, ctx: &egui::Context, lang: Language) {
        if let Some(rx) = &self.ai.looking {
            match rx.try_recv() {
                Ok(Ok(models)) => {
                    if models.is_empty() {
                        w::AI_NO_MODEL.get(lang).clone_into(&mut self.answer);
                    }
                    self.ai.models = models;
                    self.ai.looking = None;
                }
                Ok(Err(err)) => {
                    self.answer = format!("{} ({err})", w::AI_ABSENT.get(lang));
                    self.ai.looking = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.ai.looking = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.ai.asking {
            match rx.try_recv() {
                Ok(Ok(reply)) => {
                    self.ai.asking = None;
                    self.take_reply(ctx, &reply, lang);
                }
                Ok(Err(err)) => {
                    self.answer = format!("{} ({err})", w::AI_ABSENT.get(lang));
                    self.ai.asking = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.ai.asking = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.ai.trial.is_some()
            && let Some(result) = self.preview.as_ref().and_then(|p| p.take_trial())
            && let Some((next, applied)) = self.ai.trial.take()
        {
            match result {
                Ok(()) => {
                    self.answer = said(&applied, lang);
                    if let Some(project) = &mut self.project {
                        project.bundle = *next;
                    }
                    self.ai.reply.clear();
                }
                Err(err) => {
                    tracing::warn!(%err, "effet sur mesure refusé");
                    self.answer = format!("{} : {err}", w::AI_REFUSED.get(lang));
                }
            }
        }
    }

    /// Une autre scène s'ouvre : les réponses attendues ne la concernent pas.
    pub(super) fn forget_assistant(&mut self) {
        self.ai.asking = None;
        self.ai.trial = None;
        self.ai.copied = false;
    }
}

impl UiApp {
    pub(super) fn assistant_ui(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        st: &mut CreateState,
        lang: Language,
    ) {
        let Some(project) = &st.project else { return };
        let ready = !st.request.trim().is_empty() && st.ai.trial.is_none();
        let prompt = |custom: bool| assistant::prompt(&project.bundle.scene, &st.request, custom);
        let mut apply = false;
        ui.weak(w::AI_HELP.get(lang));
        ui.checkbox(&mut st.ai.custom, w::AI_CUSTOM.get(lang))
            .on_hover_text(w::AI_CUSTOM_HELP.get(lang));
        ui.horizontal(|ui| {
            ui.label(w::AI_HERE.get(lang));
            let url = self.config.creation.assistant_url.clone();
            let mut model = self.config.creation.assistant_model.clone();
            egui::ComboBox::from_id_salt("modele-ia")
                .width(220.0)
                .selected_text(if model.is_empty() {
                    w::AI_FIRST.get(lang)
                } else {
                    &model
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut model, String::new(), w::AI_FIRST.get(lang));
                    for name in &st.ai.models {
                        ui.selectable_value(&mut model, name.clone(), name);
                    }
                });
            if model != self.config.creation.assistant_model {
                self.config.creation.assistant_model.clone_from(&model);
                let model = model.clone();
                self.update_config(|c| c.creation.assistant_model = model);
            }
            if ui
                .add_enabled(
                    st.ai.looking.is_none(),
                    egui::Button::new(w::AI_MODELS.get(lang)),
                )
                .clicked()
            {
                let url = url.clone();
                st.ai.looking = later(ctx, move || {
                    wp_system::assistant::models(&url).map_err(|err| err.to_string())
                });
            }
            if st.ai.asking.is_some() {
                ui.spinner();
                if ui.button(w::AI_STOP.get(lang)).clicked() {
                    st.ai.asking = None;
                }
            } else if ui
                .add_enabled(ready, egui::Button::new(w::AI_ASK.get(lang)))
                .clicked()
            {
                let text = prompt(st.ai.custom);
                st.ai.asking = later(ctx, move || {
                    wp_system::assistant::ask(&url, &model, &text).map_err(|err| err.to_string())
                });
            }
        });
        ui.separator();
        ui.label(w::AI_OTHER.get(lang));
        ui.horizontal(|ui| {
            if ui
                .add_enabled(ready, egui::Button::new(w::AI_COPY.get(lang)))
                .clicked()
            {
                ctx.copy_text(prompt(st.ai.custom));
                st.ai.copied = true;
            }
            if st.ai.copied {
                ui.colored_label(Color32::from_rgb(90, 190, 120), w::AI_COPIED.get(lang));
            }
        });
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 190.0).max(120.0);
            egui::ScrollArea::vertical()
                .id_salt("reponse-ia")
                .max_height(70.0)
                .max_width(width)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut st.ai.reply)
                            .hint_text(w::AI_PASTE.get(lang))
                            .desired_rows(3)
                            .desired_width(width),
                    );
                });
            apply = ui
                .add_enabled(
                    !st.ai.reply.trim().is_empty() && st.ai.trial.is_none(),
                    egui::Button::new(w::AI_APPLY.get(lang)),
                )
                .clicked();
        });
        if apply {
            let reply = std::mem::take(&mut st.ai.reply);
            st.take_reply(ctx, &reply, lang);
            // Réponse refusée : le texte reste, on peut le corriger.
            if st.answer.starts_with(w::AI_REFUSED.get(lang)) {
                st.ai.reply = reply;
            }
        }
    }
}
