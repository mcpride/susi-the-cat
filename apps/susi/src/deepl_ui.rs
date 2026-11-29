//! Machine translation with DeepL: the dialogs "Translate with DeepL" and "DeepL API key", the
//! job running in a background thread (progress and cancel in the status bar) and the DeepL
//! suggestion in the text editor.
//!
//! The cells are collected on the UI thread ([`translate::plan`]), DeepL is asked in the
//! background ([`translate::run`], without the project) and the answers are written when the job
//! has finished ([`translate::apply`]): cells edited in the meantime are left alone.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use egui::{Color32, RichText};
use susi_core::i18n::t;
use susi_core::model::RowRef;
use susi_core::settings::DeeplSettings;
use susi_core::tf;
use susi_core::tm::{self, TranslateOptions};
use susi_deepl::Client;
use susi_deepl::key::{self, KeySource};
use susi_deepl::translate::{self, Formality, Options, Outcome, Plan, Progress, Report};

use crate::app::SusiApp;
use crate::dialogs::{Dialog, ok_cancel};

/// Row, language and original of the cell a suggestion is for.
type CellKey = (RowRef, String, String);

enum Done {
    Translated {
        plan: Plan,
        project: Option<PathBuf>,
        result: Result<Outcome, String>,
    },
    Suggested {
        cell: CellKey,
        result: Result<String, String>,
    },
    /// Key stored or characters asked for: the message for the output.
    Account(Result<String, String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Translate,
    Suggest,
    Account,
}

/// A DeepL request running in a background thread (one at a time).
pub struct Job {
    kind: Kind,
    progress: Arc<Progress>,
    rx: Receiver<Done>,
}

#[derive(Default)]
pub struct DeeplUi {
    pub job: Option<Job>,
    /// DeepL's suggestion (or the error) for a cell of the text editor.
    suggestion: Option<(CellKey, Result<String, String>)>,
    /// Client used instead of one with the user's key (tests).
    pub client: Option<Arc<Client>>,
}

/// The options that decide which cells are sent: overwrite, only view, only language, comments.
type Selection = (bool, bool, bool, bool);

/// Options of the dialog "Translate with DeepL".
pub struct DeeplDialog {
    pub overwrite: bool,
    pub only_view: bool,
    pub only_lang: bool,
    pub tm_first: bool,
    pub formality: Formality,
    pub glossary: String,
    pub use_comments: bool,
    /// Cells and characters of a selection, computed again when the selection changes.
    preview: Option<(Selection, usize, usize)>,
}

impl DeeplDialog {
    /// The dialog with the choices of the last translation.
    pub fn new(app: &SusiApp) -> Self {
        let s = &app.settings.deepl;
        Self {
            overwrite: false,
            only_view: false,
            only_lang: false,
            tm_first: s.tm_first,
            formality: Formality::from_keyword(&s.formality).unwrap_or_default(),
            glossary: s.glossary.clone(),
            use_comments: s.use_comments,
            preview: None,
        }
    }

    fn options(&self, app: &SusiApp) -> (Options, Option<Vec<RowRef>>) {
        let langs = if self.only_lang { app.lang.iter().cloned().collect() } else { Vec::new() };
        let glossary = Some(self.glossary.trim().to_string()).filter(|g| !g.is_empty());
        let opts = Options { langs, overwrite: self.overwrite, formality: self.formality, glossary, use_comments: self.use_comments };
        (opts, self.only_view.then(|| app.rows.clone()))
    }
}

/// The dialog "DeepL API key".
pub struct KeyDialog {
    pub key: String,
    /// The key in use (shortened) and where it comes from.
    pub current: Option<(String, KeySource)>,
}

fn busy(app: &SusiApp) -> bool {
    app.deepl.job.is_some()
}

/// The client for a job: the test client, otherwise one with the user's key (resolved in the
/// background thread, as it runs git).
fn client_source(app: &SusiApp) -> impl FnOnce() -> Result<Arc<Client>, String> + Send + 'static {
    let injected = app.deepl.client.clone();
    move || match injected {
        Some(c) => Ok(c),
        None => key::client().map(Arc::new).map_err(|e| e.to_string()),
    }
}

fn spawn(app: &mut SusiApp, kind: Kind, f: impl FnOnce(&Progress) -> Done + Send + 'static) {
    let (tx, rx) = channel();
    let progress = Arc::new(Progress::default());
    let shared = Arc::clone(&progress);
    let lang = app.ui_lang;
    std::thread::spawn(move || {
        susi_core::i18n::set_current(lang);
        let _ = tx.send(f(&shared));
    });
    app.deepl.job = Some(Job { kind, progress, rx });
}

pub fn open_dialog(app: &mut SusiApp) {
    app.dialog = Some(Dialog::Deepl(DeeplDialog::new(app)));
}

pub fn open_key_dialog(app: &mut SusiApp) {
    let current = key::resolve().map(|(k, s)| (key::mask(&k), s));
    app.dialog = Some(Dialog::DeeplKey(KeyDialog { key: String::new(), current }));
}

pub fn translate_dialog(app: &mut SusiApp, ui: &mut egui::Ui, d: &mut DeeplDialog) -> bool {
    ui.heading(t("Translate with DeepL"));
    ui.label(t(
        "DeepL translates the cells and sets them to \"Auto translated\", or to \"Best guess\" if placeholders, tags or line breaks did not come back exactly. The texts are sent to DeepL and use the characters of your DeepL plan.",
    ));
    ui.separator();
    ui.checkbox(&mut d.overwrite, t("Replace existing translations"));
    ui.checkbox(&mut d.tm_first, t("Take exact matches of the translation memory first"));
    ui.checkbox(&mut d.only_view, tf!("Only rows of the current view ({count})", count = app.rows.len()));
    let lang = app.lang.clone().unwrap_or_default();
    ui.add_enabled(!lang.is_empty(), egui::Checkbox::new(&mut d.only_lang, tf!("Only current language ({lang})", lang = SusiApp::lang_label(&lang))));
    egui::Grid::new("deepl-options").num_columns(2).show(ui, |ui| {
        ui.label(t("Formality:"));
        egui::ComboBox::from_id_salt("deepl-formality").width(260.0).selected_text(d.formality.label()).show_ui(ui, |ui| {
            for f in Formality::ALL {
                ui.selectable_value(&mut d.formality, f, f.label());
            }
        });
        ui.end_row();
        ui.label(t("Glossary ID:"));
        ui.add(egui::TextEdit::singleline(&mut d.glossary).desired_width(260.0).hint_text(t("(none)")));
        ui.end_row();
    });
    ui.checkbox(&mut d.use_comments, t("Send row comments as context (not billed)"));
    let key = (d.overwrite, d.only_view, d.only_lang, d.use_comments);
    if d.preview.is_none_or(|(k, ..)| k != key) {
        let (opts, rows) = d.options(app);
        let plan = app.project.as_ref().map(|p| translate::plan(p, &opts, rows.as_deref())).unwrap_or_default();
        d.preview = Some((key, plan.cells(), plan.characters()));
    }
    if let Some((_, cells, characters)) = d.preview {
        ui.label(tf!("At most {cells} cells with {characters} characters are sent to DeepL.", cells = cells, characters = characters));
    }
    if busy(app) {
        ui.colored_label(Color32::from_rgb(210, 120, 20), t("Please wait until the current DeepL request has finished."));
    }
    match ok_cancel(ui, t("Translate"), !busy(app)) {
        Some(true) => {
            start(app, d);
            true
        }
        Some(false) => true,
        None => false,
    }
}

/// Keeps the choices for the next translation (and `susi-cli translate -engine:deepl`).
fn remember(app: &mut SusiApp, d: &DeeplDialog) {
    let s = DeeplSettings { formality: d.formality.keyword().into(), glossary: d.glossary.trim().into(), use_comments: d.use_comments, tm_first: d.tm_first };
    if app.settings.deepl != s {
        app.settings.deepl = s;
        if let Err(e) = app.settings.save() {
            app.warn(tf!("Settings could not be saved: {error}", error = e));
        }
    }
}

/// Exact matches of the translation memory; returns the cells without match (`None` if the TM
/// cannot be loaded: then DeepL translates all cells).
fn tm_first(app: &mut SusiApp, opts: &Options, rows: Option<&[RowRef]>) -> Option<Vec<(RowRef, String)>> {
    let tm = std::mem::take(app.ensure_tm()?);
    let tm_opts = TranslateOptions { langs: opts.langs.clone(), overwrite: opts.overwrite, fuzzy: None };
    let rep = app.project.as_mut().map(|p| tm::translate_project(p, &tm, &tm_opts, rows));
    app.tm = Some(tm);
    let rep = rep?;
    if rep.exact > 0 {
        app.info(tf!("Translation memory: {details}", details = rep.summary()));
        app.structure_changed();
    }
    Some(rep.missed)
}

/// Starts the translation of the dialog's cells.
pub(crate) fn start(app: &mut SusiApp, d: &DeeplDialog) {
    app.commit_cell_edit();
    remember(app, d);
    let (opts, rows) = d.options(app);
    let cells = if d.tm_first { tm_first(app, &opts, rows.as_deref()) } else { None };
    let Some(p) = app.project.as_ref() else {
        return;
    };
    let plan = match &cells {
        Some(c) => translate::plan_cells(p, &opts, c),
        None => translate::plan(p, &opts, rows.as_deref()),
    };
    if plan.is_empty() {
        let rep = app.project.as_mut().map(|p| translate::apply(p, &plan, &Outcome::default())).unwrap_or_default();
        report(app, &rep);
        return;
    }
    app.info(tf!("DeepL: {cells} cells, {texts} texts, {characters} characters", cells = plan.cells(), texts = plan.texts(), characters = plan.characters()));
    let project = app.path().map(Path::to_path_buf);
    let client = client_source(app);
    spawn(app, Kind::Translate, move |progress| {
        let result = client().and_then(|c| translate::run(&c, &plan, &opts, progress).map_err(|e| e.to_string()));
        Done::Translated { plan, project, result }
    });
}

fn report(app: &mut SusiApp, rep: &Report) {
    app.info(tf!("DeepL: {details}", details = rep.summary()));
    for n in rep.notes() {
        app.warn(n);
    }
    for e in &rep.errors {
        app.error(e.clone());
    }
}

/// Collects the result of a finished job.
pub fn poll(app: &mut SusiApp, ctx: &egui::Context) {
    let Some(job) = &app.deepl.job else {
        return;
    };
    match job.rx.try_recv() {
        Ok(done) => {
            app.deepl.job = None;
            finish(app, done);
        }
        Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(150)),
        Err(TryRecvError::Disconnected) => {
            app.deepl.job = None;
            app.error(t("The DeepL request ended unexpectedly."));
        }
    }
}

fn finish(app: &mut SusiApp, done: Done) {
    match done {
        Done::Translated { plan, project, result: Ok(outcome) } => {
            if app.project.is_none() || app.path().map(Path::to_path_buf) != project {
                app.warn(t("Another project was opened in the meantime: the translations of DeepL were discarded."));
                return;
            }
            let rep = app.project.as_mut().map(|p| translate::apply(p, &plan, &outcome)).unwrap_or_default();
            if rep.translated + rep.best_guess > 0 {
                app.structure_changed();
            }
            report(app, &rep);
        }
        Done::Translated { result: Err(e), .. } => app.error(tf!("DeepL: {details}", details = e)),
        Done::Suggested { cell, result } => app.deepl.suggestion = Some((cell, result)),
        Done::Account(Ok(msg)) => app.info(msg),
        Done::Account(Err(e)) => app.error(e),
    }
}

/// Status bar: the running request; a translation shows its progress and can be cancelled.
pub fn status_bar(app: &SusiApp, ui: &mut egui::Ui) {
    let Some(job) = &app.deepl.job else {
        return;
    };
    ui.spinner();
    if job.kind == Kind::Translate {
        let (done, total) = (job.progress.done.load(Ordering::Relaxed), job.progress.total.load(Ordering::Relaxed));
        ui.label(tf!("DeepL: {done} of {total} texts", done = done, total = total));
        if job.progress.cancelled() {
            ui.label(t("cancelling…"));
        } else if ui.small_button(t("Cancel")).clicked() {
            job.progress.cancel.store(true, Ordering::Relaxed);
        }
    } else {
        ui.label(t("Asking DeepL…"));
    }
    ui.separator();
}

pub fn key_dialog(app: &mut SusiApp, ui: &mut egui::Ui, d: &mut KeyDialog) -> bool {
    ui.heading(t("DeepL API key"));
    ui.label(t(
        "Create an API key in your DeepL account (DeepL API Free or Pro, \"API Keys\") and paste it here. Susi checks it with DeepL and stores it in the credential manager of the operating system, not in the project or the settings.",
    ));
    ui.separator();
    match &d.current {
        Some((masked, source)) => ui.label(tf!("DeepL API key: {key} ({source})", key = masked, source = source.label())),
        None => ui.label(t("No DeepL API key is stored yet.")),
    };
    let source = d.current.as_ref().map(|(_, s)| *s);
    if source == Some(KeySource::Environment) {
        ui.small(tf!("The environment variable {env} takes precedence over a stored key.", env = key::ENV_KEY));
    }
    ui.horizontal(|ui| {
        ui.label(t("New key:"));
        ui.add(egui::TextEdit::singleline(&mut d.key).password(true).desired_width(320.0));
    });
    ui.horizontal(|ui| {
        if ui.add_enabled(source.is_some() && !busy(app), egui::Button::new(t("Show characters used"))).clicked() {
            usage(app);
        }
        if source == Some(KeySource::CredentialManager) && ui.button(t("Remove stored key")).clicked() {
            match key::forget() {
                Ok(()) => app.info(t("The stored DeepL API key was removed.")),
                Err(e) => app.error(e.to_string()),
            }
            d.current = key::resolve().map(|(k, s)| (key::mask(&k), s));
        }
    });
    match ok_cancel(ui, t("Check and store"), !d.key.trim().is_empty() && !busy(app)) {
        Some(true) => {
            store(app, std::mem::take(&mut d.key));
            true
        }
        Some(false) => true,
        None => false,
    }
}

/// Checks the key with DeepL (characters used) and stores it; a rejected key is not stored.
fn store(app: &mut SusiApp, k: String) {
    spawn(app, Kind::Account, move |_| {
        let stored = || -> susi_deepl::Result<String> {
            let k = key::check_format(&k)?;
            let client = Client::new(k);
            let usage = client.usage()?;
            key::store(k)?;
            Ok(format!("{} {}", t("DeepL API key stored in the credential manager."), usage.summary(client.is_free())))
        };
        Done::Account(stored().map_err(|e| e.to_string()))
    });
}

fn usage(app: &mut SusiApp) {
    let client = client_source(app);
    spawn(app, Kind::Account, move |_| Done::Account(client().and_then(|c| c.usage().map(|u| u.summary(c.is_free())).map_err(|e| e.to_string()))));
}

/// DeepL suggestion for the cell of the text editor: a button, the running request, the
/// translation (with *Apply*) or the error.
pub fn suggestion(app: &mut SusiApp, ui: &mut egui::Ui, row: &RowRef, lang: &str, original: &str, take: &mut Option<String>) {
    let Some(p) = &app.project else {
        return;
    };
    if lang == p.original_lang(row) || original.trim().is_empty() {
        return;
    }
    let cell: CellKey = (row.clone(), lang.to_string(), original.to_string());
    ui.separator();
    ui.label(RichText::new("DeepL").strong());
    match app.deepl.suggestion.as_ref().filter(|(k, _)| *k == cell) {
        Some((_, Ok(text))) => {
            ui.horizontal(|ui| {
                if ui.small_button(t("Apply")).clicked() {
                    *take = Some(text.clone());
                }
                ui.label(text.replace('\n', " ¶ "));
            });
        }
        Some((_, Err(e))) => {
            ui.colored_label(Color32::from_rgb(200, 40, 40), e);
        }
        None if app.deepl.job.as_ref().is_some_and(|j| j.kind == Kind::Suggest) => {
            ui.spinner();
        }
        None => {
            if ui.add_enabled(!busy(app), egui::Button::new(t("Suggest a translation"))).on_hover_text(t("Sends the original to DeepL")).clicked() {
                suggest(app, cell);
            }
        }
    }
}

fn suggest(app: &mut SusiApp, cell: CellKey) {
    let Some(p) = &app.project else {
        return;
    };
    let source = p.original_lang(&cell.0).to_string();
    let hotkeys = p.sources.get(cell.0.source).is_some_and(|s| translate::uses_hotkeys(s.kind()));
    let s = &app.settings.deepl;
    let context = if s.use_comments { p.row(&cell.0).map(|r| r.note().to_string()) } else { None };
    let opts = Options {
        formality: Formality::from_keyword(&s.formality).unwrap_or_default(),
        glossary: Some(s.glossary.clone()).filter(|g| !g.trim().is_empty()),
        ..Default::default()
    };
    let client = client_source(app);
    spawn(app, Kind::Suggest, move |_| {
        let result = client()
            .and_then(|c| translate::suggest(&c, &cell.2, &source, &cell.1, hotkeys, &opts, context.as_deref()).map(|r| r.text).map_err(|e| e.to_string()));
        Done::Suggested { cell, result }
    });
}
