//! Machine translation with DeepL: the dialog "Translate with DeepL", translating the selected
//! cells (menu "Row", context menu), the group "DeepL" of the options (API key, endpoint), the job
//! running in a background thread (progress and cancel in the status bar) and the DeepL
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

use egui::RichText;
use elegance::{Callout, CalloutTone, Checkbox};
use susi_core::i18n::t;
use susi_core::model::RowRef;
use susi_core::settings::DeeplSettings;
use susi_core::tf;
use susi_core::tm::{self, TranslateOptions};
use susi_deepl::Client;
use susi_deepl::client::normalize_endpoint;
use susi_deepl::key::{self, KeySource};
use susi_deepl::translate::{self, Formality, Options, Outcome, Plan, Progress, Report};

use crate::actions::Action;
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
    /// Key stored or characters asked for: the message for the output; `stored`: the key in use
    /// may have changed.
    Account {
        result: Result<String, String>,
        stored: bool,
    },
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
type PreviewKey = (bool, bool, bool, bool);

/// Which cells are translated and how: the common part of the dialogs "Translate with DeepL" and
/// "Translate with chat assistant".
pub struct Selection {
    pub overwrite: bool,
    pub only_view: bool,
    /// Only the language [`Selection::lang`] (on by default).
    pub only_lang: bool,
    /// The current language, or the column the dialog was opened for.
    pub lang: String,
    pub tm_first: bool,
    pub formality: Formality,
    pub use_comments: bool,
    /// Cells and characters, computed again when the selection changes.
    preview: Option<(PreviewKey, usize, usize)>,
}

impl Selection {
    /// For the current language with the remembered choices.
    pub fn new(app: &SusiApp, tm_first: bool, formality: &str, use_comments: bool) -> Self {
        let lang = app.lang.clone().unwrap_or_default();
        Self {
            overwrite: false,
            only_view: false,
            only_lang: !lang.is_empty(),
            lang,
            tm_first,
            formality: Formality::from_keyword(formality).unwrap_or_default(),
            use_comments,
            preview: None,
        }
    }

    /// For the visible rows of the language column `lang`.
    pub fn for_column(mut self, lang: String) -> Self {
        self.lang = lang;
        self.only_lang = true;
        self.only_view = true;
        self
    }

    pub(crate) fn options(&self, app: &SusiApp, glossary: Option<String>) -> (Options, Option<Vec<RowRef>>) {
        let langs = if self.only_lang && !self.lang.is_empty() { vec![self.lang.clone()] } else { Vec::new() };
        let opts = Options { langs, overwrite: self.overwrite, formality: self.formality, glossary, use_comments: self.use_comments };
        (opts, self.only_view.then(|| app.rows.clone()))
    }

    /// The options; `extra` adds rows to the grid below the formality (label, widget, `end_row`).
    pub(crate) fn show(&mut self, app: &SusiApp, ui: &mut egui::Ui, comments: &str, extra: impl FnOnce(&mut egui::Ui)) {
        ui.add(Checkbox::new(&mut self.overwrite, t("Replace existing translations")));
        ui.add(Checkbox::new(&mut self.tm_first, t("Take exact matches of the translation memory first")));
        ui.add(Checkbox::new(&mut self.only_view, tf!("Only rows of the current view ({count})", count = app.rows.len())));
        let label = SusiApp::lang_label(&self.lang);
        let only = if app.lang.as_deref() == Some(self.lang.as_str()) {
            tf!("Only current language ({lang})", lang = label)
        } else {
            tf!("Only the language {lang}", lang = label)
        };
        ui.add_enabled(!self.lang.is_empty(), Checkbox::new(&mut self.only_lang, only));
        egui::Grid::new("translate-options").num_columns(2).show(ui, |ui| {
            ui.label(t("Formality:"));
            egui::ComboBox::from_id_salt("translate-formality").width(260.0).selected_text(self.formality.label()).show_ui(ui, |ui| {
                for f in Formality::ALL {
                    ui.selectable_value(&mut self.formality, f, f.label());
                }
            });
            ui.end_row();
            extra(ui);
        });
        ui.add(Checkbox::new(&mut self.use_comments, comments));
    }

    /// Cells and characters that would be sent.
    pub(crate) fn preview(&mut self, app: &SusiApp) -> (usize, usize) {
        let key = (self.overwrite, self.only_view, self.only_lang, self.use_comments);
        match self.preview {
            Some((k, cells, characters)) if k == key => (cells, characters),
            _ => {
                let (opts, rows) = self.options(app, None);
                let plan = app.project.as_ref().map(|p| translate::plan(p, &opts, rows.as_deref())).unwrap_or_default();
                self.preview = Some((key, plan.cells(), plan.characters()));
                (plan.cells(), plan.characters())
            }
        }
    }

    /// The cells to translate: after the exact matches of the translation memory if chosen.
    pub(crate) fn plan(&self, app: &mut SusiApp, opts: &Options, rows: Option<&[RowRef]>) -> Option<Plan> {
        app.commit_cell_edit();
        let cells = if self.tm_first { tm_first(app, opts, rows) } else { None };
        let p = app.project.as_ref()?;
        Some(match &cells {
            Some(c) => translate::plan_cells(p, opts, c),
            None => translate::plan(p, opts, rows),
        })
    }
}

/// Options of the dialog "Translate with DeepL".
pub struct DeeplDialog {
    pub sel: Selection,
    pub glossary: String,
}

impl DeeplDialog {
    /// The dialog for the current language with the choices of the last translation.
    pub fn new(app: &SusiApp) -> Self {
        let s = &app.settings.deepl;
        Self { sel: Selection::new(app, s.tm_first, &s.formality, s.use_comments), glossary: s.glossary.clone() }
    }

    fn options(&self, app: &SusiApp) -> (Options, Option<Vec<RowRef>>) {
        self.sel.options(app, Some(self.glossary.trim().to_string()).filter(|g| !g.is_empty()))
    }
}

/// Where the key in use comes from, looked up in the background (git runs for it).
#[derive(Default)]
enum Lookup {
    #[default]
    Start,
    Pending(Receiver<Option<(String, KeySource)>>),
    /// The key (shortened) and its origin.
    Done(Option<(String, KeySource)>),
}

/// State of the group "DeepL" in the options: the key typed in and the key in use.
#[derive(Default)]
pub struct KeyState {
    pub key: String,
    lookup: Lookup,
}

impl KeyState {
    /// With a known key in use (tests).
    #[cfg(test)]
    pub fn known(current: Option<(String, KeySource)>) -> Self {
        Self { key: String::new(), lookup: Lookup::Done(current) }
    }

    /// Looks the key in use up again.
    pub fn refresh(&mut self) {
        self.lookup = Lookup::Start;
    }

    /// The key in use, `None` while it is looked up.
    fn current(&mut self, ctx: &egui::Context) -> Option<Option<(String, KeySource)>> {
        if matches!(self.lookup, Lookup::Start) {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _ = tx.send(key::resolve().map(|(k, s)| (key::mask(&k), s)));
            });
            self.lookup = Lookup::Pending(rx);
        }
        if let Lookup::Pending(rx) = &self.lookup {
            match rx.try_recv() {
                Ok(v) => self.lookup = Lookup::Done(v),
                Err(TryRecvError::Disconnected) => self.lookup = Lookup::Done(None),
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }
        match &self.lookup {
            Lookup::Done(v) => Some(v.clone()),
            _ => None,
        }
    }
}

fn busy(app: &SusiApp) -> bool {
    app.deepl.job.is_some()
}

/// The client for a job: the test client, otherwise one with the user's key on `endpoint`
/// (resolved in the background thread, as it runs git).
fn client_source(app: &SusiApp, endpoint: String) -> impl FnOnce() -> Result<Arc<Client>, String> + Send + 'static {
    let injected = app.deepl.client.clone();
    move || match injected {
        Some(c) => Ok(c),
        None => key::client(&endpoint).map(Arc::new).map_err(|e| e.to_string()),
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

/// The choices of the last translation as translation options (cell commands, suggestions).
fn saved_options(s: &DeeplSettings, langs: Vec<String>, overwrite: bool) -> Options {
    Options {
        langs,
        overwrite,
        formality: Formality::from_keyword(&s.formality).unwrap_or_default(),
        glossary: Some(s.glossary.trim().to_string()).filter(|g| !g.is_empty()),
        use_comments: s.use_comments,
    }
}

pub fn open_dialog(app: &mut SusiApp) {
    app.dialog = Some(Dialog::Deepl(DeeplDialog::new(app)));
}

/// The dialog for the visible rows of the language column `lang` (`None`: the current language).
pub fn open_column_dialog(app: &mut SusiApp, lang: Option<String>) {
    let Some(lang) = lang.or_else(|| app.lang.clone()) else {
        app.warn(t("No row or language selected"));
        return;
    };
    let mut d = DeeplDialog::new(app);
    d.sel = d.sel.for_column(lang);
    app.dialog = Some(Dialog::Deepl(d));
}

pub fn translate_dialog(app: &mut SusiApp, ui: &mut egui::Ui, d: &mut DeeplDialog) -> bool {
    ui.heading(t("Translate with DeepL"));
    ui.label(t(
        "DeepL translates the cells and sets them to \"Auto translated\", or to \"Best guess\" if placeholders, tags or line breaks did not come back exactly. The texts are sent to DeepL and use the characters of your DeepL plan.",
    ));
    ui.separator();
    let glossary = &mut d.glossary;
    d.sel.show(app, ui, t("Send row comments as context (not billed)"), |ui| {
        ui.label(t("Glossary ID:"));
        ui.add(egui::TextEdit::singleline(glossary).desired_width(260.0).hint_text(t("(none)")));
        ui.end_row();
    });
    let (cells, characters) = d.sel.preview(app);
    ui.label(tf!("At most {cells} cells with {characters} characters are sent to DeepL.", cells = cells, characters = characters));
    if busy(app) {
        Callout::new(CalloutTone::Warning).title(t("Please wait until the current DeepL request has finished.")).multiline().show(ui, |_| {});
    }
    if ui.link(t("API key and endpoint…")).on_hover_text(t("Tools › Options… › Translation providers")).clicked() {
        app.actions.push(Action::ProviderSettings);
        return true;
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
    let s = DeeplSettings {
        formality: d.sel.formality.keyword().into(),
        glossary: d.glossary.trim().into(),
        use_comments: d.sel.use_comments,
        tm_first: d.sel.tm_first,
        endpoint: app.settings.deepl.endpoint.clone(),
    };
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
    remember(app, d);
    let (opts, rows) = d.options(app);
    if let Some(plan) = d.sel.plan(app, &opts, rows.as_deref()) {
        run_plan(app, plan, opts);
    }
}

/// Translates the selected cells (selected rows, current language) at once, replacing their
/// translations like *Copy from*; menu "Row" and the context menu of a cell.
pub fn translate_selection(app: &mut SusiApp) {
    let rows = app.selected_rows();
    let Some(lang) = app.lang.clone().filter(|_| !rows.is_empty()) else {
        app.warn(t("No row or language selected"));
        return;
    };
    if busy(app) {
        app.warn(t("Please wait until the current DeepL request has finished."));
        return;
    }
    app.commit_cell_edit();
    let opts = saved_options(&app.settings.deepl, vec![lang], true);
    let Some(p) = app.project.as_ref() else {
        return;
    };
    let plan = translate::plan(p, &opts, Some(&rows));
    run_plan(app, plan, opts);
}

/// Sends the plan to DeepL in the background; an empty plan is only reported.
fn run_plan(app: &mut SusiApp, plan: Plan, opts: Options) {
    if plan.is_empty() {
        let rep = app.project.as_mut().map(|p| translate::apply(p, &plan, &Outcome::default())).unwrap_or_default();
        report(app, &rep);
        return;
    }
    app.info(tf!("DeepL: {cells} cells, {texts} texts, {characters} characters", cells = plan.cells(), texts = plan.texts(), characters = plan.characters()));
    let project = app.path().map(Path::to_path_buf);
    let client = client_source(app, app.settings.deepl.endpoint.clone());
    spawn(app, Kind::Translate, move |progress| {
        let result = client().and_then(|c| translate::run(&c, &plan, &opts, progress).map_err(|e| e.to_string()));
        Done::Translated { plan, project, result }
    });
}

fn report(app: &mut SusiApp, rep: &Report) {
    app.success(tf!("DeepL: {details}", details = rep.summary()));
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
        Done::Account { result, stored } => {
            if stored && let Some(Dialog::Settings(d)) = app.dialog.as_mut() {
                d.deepl.refresh();
            }
            match result {
                Ok(msg) => app.info(msg),
                Err(e) => app.error(e),
            }
        }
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

/// Group "DeepL" of the options tab *Translation providers*: the key in use, storing and
/// removing a key, the characters used and the endpoint (saved with the options).
pub fn provider_group(app: &mut SusiApp, ui: &mut egui::Ui, s: &mut DeeplSettings, k: &mut KeyState) {
    ui.group(|ui| {
        ui.set_width(ui.available_width());
        ui.strong("DeepL");
        ui.label(t(
            "Create an API key in your DeepL account (DeepL API Free or Pro, \"API Keys\") and paste it here. Susi checks it with DeepL and stores it in the credential manager of the operating system, not in the project or the settings.",
        ));
        let current = k.current(ui.ctx());
        match &current {
            None => {
                ui.spinner();
            }
            Some(Some((masked, source))) => {
                ui.label(tf!("DeepL API key: {key} ({source})", key = masked, source = source.label()));
            }
            Some(None) => {
                ui.label(t("No DeepL API key is stored yet."));
            }
        }
        let source = current.flatten().map(|(_, s)| s);
        if source == Some(KeySource::Environment) {
            ui.small(tf!("The environment variable {env} takes precedence over a stored key.", env = key::ENV_KEY));
        }
        egui::Grid::new("deepl-provider").num_columns(2).show(ui, |ui| {
            ui.label(t("New key:"));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut k.key).password(true).desired_width(300.0));
                if ui.add_enabled(!k.key.trim().is_empty() && !busy(app), egui::Button::new(t("Check and store"))).clicked() {
                    store(app, std::mem::take(&mut k.key), s.endpoint.clone());
                }
            });
            ui.end_row();
            ui.label(t("Endpoint:"));
            ui.add(egui::TextEdit::singleline(&mut s.endpoint).desired_width(300.0).hint_text(t("automatic")));
            ui.end_row();
        });
        match normalize_endpoint(&s.endpoint) {
            Err(e) => {
                Callout::new(CalloutTone::Danger).title(e.to_string()).multiline().show(ui, |_| {});
            }
            Ok(_) => {
                ui.small(tf!(
                    "Automatic: api.deepl.com, for Free keys (ending in :fx) api-free.deepl.com. Another server, e.g. a regional endpoint or a proxy, is also used without a key. The environment variable {env} takes precedence.",
                    env = susi_deepl::client::ENV_URL
                ));
            }
        }
        let custom = normalize_endpoint(&s.endpoint).ok().flatten().is_some();
        ui.horizontal(|ui| {
            if ui.add_enabled((source.is_some() || custom) && !busy(app), egui::Button::new(t("Show characters used"))).clicked() {
                usage(app, s.endpoint.clone());
            }
            if source == Some(KeySource::CredentialManager) && ui.button(t("Remove stored key")).clicked() {
                match key::forget() {
                    Ok(()) => app.info(t("The stored DeepL API key was removed.")),
                    Err(e) => app.error(e.to_string()),
                }
                k.refresh();
            }
        });
    });
}

/// Checks the key with DeepL (characters used, on `endpoint`) and stores it; a rejected key is
/// not stored.
fn store(app: &mut SusiApp, k: String, endpoint: String) {
    spawn(app, Kind::Account, move |_| {
        let stored = || -> susi_deepl::Result<String> {
            let k = key::check_format(&k)?;
            let client = Client::with_endpoint(k, &endpoint);
            let usage = client.usage()?;
            key::store(k)?;
            Ok(format!("{} {}", t("DeepL API key stored in the credential manager."), usage.summary(client.is_free())))
        };
        Done::Account { result: stored().map_err(|e| e.to_string()), stored: true }
    });
}

fn usage(app: &mut SusiApp, endpoint: String) {
    let client = client_source(app, endpoint);
    spawn(app, Kind::Account, move |_| {
        let result = client().and_then(|c| c.usage().map(|u| u.summary(c.is_free())).map_err(|e| e.to_string()));
        Done::Account { result, stored: false }
    });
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
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        // Like *Apply* of the TM suggestions: a small button in a row (the columns of the editor
        // would stretch it to their width).
        None if app.deepl.job.as_ref().is_some_and(|j| j.kind == Kind::Suggest) => {
            ui.horizontal(|ui| {
                ui.add_enabled(false, egui::Button::new(t("Suggest a translation")).small());
                ui.spinner();
            });
        }
        None => {
            let clicked = ui
                .horizontal(|ui| {
                    ui.add_enabled(!busy(app), egui::Button::new(t("Suggest a translation")).small()).on_hover_text(t("Sends the original to DeepL")).clicked()
                })
                .inner;
            if clicked {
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
    let opts = saved_options(s, Vec::new(), false);
    let client = client_source(app, s.endpoint.clone());
    spawn(app, Kind::Suggest, move |_| {
        let result = client()
            .and_then(|c| translate::suggest(&c, &cell.2, &source, &cell.1, hotkeys, &opts, context.as_deref()).map(|r| r.text).map_err(|e| e.to_string()));
        Done::Suggested { cell, result }
    });
}
