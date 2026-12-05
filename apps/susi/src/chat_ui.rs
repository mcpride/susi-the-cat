//! Translating with a chat assistant (Microsoft 365 Copilot Chat, …) by copy and paste: the dialog
//! chooses the cells like the DeepL dialog, then shows a prompt per part to copy into the chat and
//! takes over the pasted answer. Translations are written at once, so closing the dialog loses
//! nothing; texts without answer are simply still untranslated.

use std::path::{Path, PathBuf};

use elegance::{Callout, CalloutTone};
use susi_core::i18n::t;
use susi_core::settings::ChatSettings;
use susi_core::tf;
use susi_deepl::chat::Bridge;
use susi_deepl::translate::{self, Outcome};

use crate::app::SusiApp;
use crate::deepl_ui::Selection;
use crate::dialogs::{Dialog, ok_cancel};

/// The dialog "Translate with chat assistant": first the options, then the exchange.
pub struct ChatDialog {
    pub sel: Selection,
    /// Characters of the texts per prompt.
    pub part_chars: usize,
    exchange: Option<Exchange>,
}

/// Prompts and answers of a started translation.
struct Exchange {
    bridge: Bridge,
    /// The project the cells belong to.
    project: Option<PathBuf>,
    answer: String,
    /// Part whose prompt was copied last.
    copied: Option<usize>,
    /// Message about the last answer, and whether it was usable.
    last: Option<(String, bool)>,
}

impl ChatDialog {
    /// The dialog for the current language with the choices of the last translation.
    pub fn new(app: &SusiApp) -> Self {
        let s = &app.settings.chat;
        Self { sel: Selection::new(app, s.tm_first, &s.formality, s.use_comments), part_chars: s.part_chars, exchange: None }
    }

    /// Prompts are exchanged: the dialog only closes with *Close* (the user works in another window).
    pub fn started(&self) -> bool {
        self.exchange.is_some()
    }

    /// The prompt of the current part (tests).
    #[cfg(test)]
    pub fn prompt(&self) -> Option<String> {
        let b = &self.exchange.as_ref()?.bridge;
        b.current().map(|p| b.prompt(p))
    }

    /// Pastes an answer (tests).
    #[cfg(test)]
    pub fn paste(&mut self, answer: &str) {
        if let Some(x) = self.exchange.as_mut() {
            x.answer = answer.to_string();
        }
    }
}

pub fn open_dialog(app: &mut SusiApp) {
    app.dialog = Some(Dialog::Chat(Box::new(ChatDialog::new(app))));
}

/// The dialog for the visible rows of the language column `lang` (`None`: the current language).
pub fn open_column_dialog(app: &mut SusiApp, lang: Option<String>) {
    let Some(lang) = lang.or_else(|| app.lang.clone()) else {
        app.warn(t("No row or language selected"));
        return;
    };
    let mut d = ChatDialog::new(app);
    d.sel = d.sel.for_column(lang);
    app.dialog = Some(Dialog::Chat(Box::new(d)));
}

pub fn dialog(app: &mut SusiApp, ui: &mut egui::Ui, d: &mut ChatDialog) -> bool {
    ui.heading(t("Translate with chat assistant"));
    if d.exchange.is_some() { exchange(app, ui, d) } else { setup(app, ui, d) }
}

fn setup(app: &mut SusiApp, ui: &mut egui::Ui, d: &mut ChatDialog) -> bool {
    ui.label(t(
        "Susi writes a prompt with the texts. Paste it into a chat assistant such as Microsoft 365 Copilot Chat and paste its answer back here. The translations get the status \"Auto translated\", or \"Best guess\" if placeholders, tags or line breaks did not come back exactly.",
    ));
    ui.separator();
    let part_chars = &mut d.part_chars;
    d.sel.show(app, ui, t("Send row comments as context"), |ui| {
        ui.label(t("Characters per prompt:"));
        ui.add(egui::DragValue::new(part_chars).range(500..=100_000).speed(100));
        ui.end_row();
    });
    let (cells, characters) = d.sel.preview(app);
    ui.label(tf!("At most {cells} cells with {characters} characters are translated.", cells = cells, characters = characters));
    match ok_cancel(ui, t("Start"), cells > 0) {
        Some(true) => {
            start(app, d);
            // Nothing left after the translation memory: the dialog closes.
            d.exchange.is_none()
        }
        Some(false) => true,
        None => false,
    }
}

/// Keeps the choices for the next translation.
fn remember(app: &mut SusiApp, d: &ChatDialog) {
    let s = ChatSettings { part_chars: d.part_chars, formality: d.sel.formality.keyword().into(), use_comments: d.sel.use_comments, tm_first: d.sel.tm_first };
    if app.settings.chat != s {
        app.settings.chat = s;
        if let Err(e) = app.settings.save() {
            app.warn(tf!("Settings could not be saved: {error}", error = e));
        }
    }
}

/// Collects the cells and starts the exchange (nothing to do: only the notes are reported).
pub(crate) fn start(app: &mut SusiApp, d: &mut ChatDialog) {
    remember(app, d);
    let (opts, rows) = d.sel.options(app, None);
    let Some(plan) = d.sel.plan(app, &opts, rows.as_deref()) else {
        return;
    };
    // Skipped texts (ICU messages, texts without words) are reported once, at the start.
    let notes = app.project.as_mut().map(|p| translate::apply(p, &plan, &Outcome::default()).notes()).unwrap_or_default();
    for n in notes {
        app.warn(n);
    }
    if plan.is_empty() {
        app.info(t("Nothing to translate with the chat assistant."));
        return;
    }
    let bridge = Bridge::new(plan, &opts, d.part_chars);
    app.info(tf!("Chat assistant: {texts} texts in {parts} prompts", texts = bridge.texts(), parts = bridge.parts()));
    d.exchange = Some(Exchange { bridge, project: app.path().map(Path::to_path_buf), answer: String::new(), copied: None, last: None });
}

fn exchange(app: &mut SusiApp, ui: &mut egui::Ui, d: &mut ChatDialog) -> bool {
    let Some(x) = d.exchange.as_mut() else {
        return true;
    };
    let (done, total) = (x.bridge.translated(), x.bridge.texts());
    ui.label(tf!("{done} of {total} texts translated", done = done, total = total));
    ui.add(egui::ProgressBar::new(done as f32 / total.max(1) as f32));
    ui.separator();
    match x.bridge.current() {
        Some(part) => {
            ui.strong(tf!("Prompt {part} of {parts}: {count} texts", part = part + 1, parts = x.bridge.parts(), count = x.bridge.open_in(part)));
            ui.horizontal(|ui| {
                if ui.button(t("1. Copy prompt")).clicked() {
                    ui.ctx().copy_text(x.bridge.prompt(part));
                    x.copied = Some(part);
                }
                if x.copied == Some(part) {
                    ui.label(t("Copied: paste it into the chat assistant and copy its answer."));
                }
            });
            ui.label(t("2. Paste the answer of the chat assistant:"));
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut x.answer).desired_rows(8).desired_width(f32::INFINITY).hint_text(t("Answer (Ctrl+V)")));
            });
            if ui.add_enabled(!x.answer.trim().is_empty(), egui::Button::new(t("3. Take over answer"))).clicked() {
                take(app, d);
            }
        }
        None => {
            ui.label(t("All texts are translated."));
        }
    }
    if let Some((msg, ok)) = d.exchange.as_ref().and_then(|x| x.last.as_ref()) {
        if *ok {
            ui.label(msg);
        } else {
            Callout::new(CalloutTone::Danger).title(msg.as_str()).multiline().show(ui, |_| {});
        }
    }
    crate::dialogs::close_button(ui)
}

/// Takes over the pasted answer: writes its translations into the project at once.
pub(crate) fn take(app: &mut SusiApp, d: &mut ChatDialog) {
    let Some(x) = d.exchange.as_mut() else {
        return;
    };
    if app.project.is_none() || app.path().map(Path::to_path_buf) != x.project {
        x.last = Some((t("Another project was opened in the meantime: the answer was not taken over.").to_string(), false));
        return;
    }
    let got = match x.bridge.answer(&x.answer) {
        Ok(got) => got,
        Err(e) => {
            x.last = Some((e.to_string(), false));
            return;
        }
    };
    let rep = app.project.as_mut().map(|p| translate::apply(p, x.bridge.plan(), &got.outcome)).unwrap_or_default();
    let open = x.bridge.texts() - x.bridge.translated();
    let msg = tf!(
        "Answer taken over: {translated} cells translated, {guess} as best guess; {unusable} unusable texts, {unknown} unknown ids, {open} texts still open",
        translated = rep.translated,
        guess = rep.best_guess,
        unusable = got.unusable,
        unknown = got.unknown,
        open = open
    );
    if got.received > 0 {
        x.answer.clear();
    }
    x.last = Some((msg.clone(), got.received > 0));
    app.info(msg);
    if rep.translated + rep.best_guess > 0 {
        app.structure_changed();
    }
}
