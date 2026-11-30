//! Translating project rows with DeepL in three steps:
//!
//! 1. [`plan`] collects the cells to translate (like the translation memory: rows marked
//!    "Do not translate", excluded rows, pictures and binary data are skipped, existing
//!    translations only replaced with `overwrite`). The same original in the same languages
//!    (and with the same context) is sent once.
//! 2. [`run`] asks DeepL, in requests of up to 50 texts, without access to the project (a
//!    background thread can do it); [`Progress`] reports how far it is and can cancel it.
//! 3. [`apply`] writes the translations: *Auto translated*, or *Best guess* when placeholders or
//!    line breaks did not come back exactly. A cell whose original or translation was changed in
//!    the meantime is left alone.
//!
//! ICU messages with `plural` or `select` arguments are not sent: DeepL would translate their
//! keywords and structure as text.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use serde::Serialize;
use susi_core::formats::po;
use susi_core::i18n::{t, trn};
use susi_core::model::{Item, NodeRef, Project, Row, RowRef, SourceKind};
use susi_core::status::TranslationStatus;
use susi_core::{icu, tf};

use crate::client::{Client, TranslateRequest};
use crate::markup::{Prepared, Restored};
use crate::{Error, Result, langs};

/// Texts per request (DeepL's limit).
const BATCH_TEXTS: usize = 50;
/// Bytes of text per request (DeepL's limit is 128 KiB for the whole request).
const BATCH_BYTES: usize = 100_000;

/// Formality of the translation. Sent as `prefer_more`/`prefer_less`, so languages without
/// formal and informal forms are translated as usual.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub enum Formality {
    #[default]
    Default,
    More,
    Less,
}

impl Formality {
    pub const ALL: [Formality; 3] = [Formality::Default, Formality::More, Formality::Less];

    pub fn keyword(self) -> &'static str {
        match self {
            Formality::Default => "default",
            Formality::More => "more",
            Formality::Less => "less",
        }
    }

    /// `default`, `more`/`formal`, `less`/`informal` (also DeepL's `prefer_more`, `prefer_less`).
    pub fn from_keyword(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "default" => Some(Formality::Default),
            "more" | "formal" | "prefer_more" => Some(Formality::More),
            "less" | "informal" | "prefer_less" => Some(Formality::Less),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Formality::Default => t("Default formality"),
            Formality::More => t("More formal (e.g. German \"Sie\")"),
            Formality::Less => t("Less formal (e.g. German \"du\")"),
        }
    }

    fn param(self) -> Option<String> {
        match self {
            Formality::Default => None,
            Formality::More => Some("prefer_more".into()),
            Formality::Less => Some("prefer_less".into()),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Target languages; empty = all languages of the project except pseudo languages.
    pub langs: Vec<String>,
    /// Also replace existing translations (default: only untranslated cells).
    pub overwrite: bool,
    pub formality: Formality,
    /// Id of a DeepL glossary.
    pub glossary: Option<String>,
    /// Send the row comment as context (one request per commented row; context is not billed).
    pub use_comments: bool,
}

/// Whether texts of `kind` mark hotkeys with `&` (Windows resources, Qt, Sisulizer's other sources).
pub fn uses_hotkeys(kind: SourceKind) -> bool {
    matches!(kind, SourceKind::Resx | SourceKind::QtTs | SourceKind::Other)
}

/// A cell to translate.
#[derive(Debug, Clone)]
struct Job {
    row: RowRef,
    lang: String,
    /// Original when planned: the result is only written if it is unchanged.
    original: String,
    /// Translation when planned (empty if none).
    before: String,
    unit: usize,
}

/// A text sent to DeepL or a chat assistant (shared by the cells with the same original,
/// languages and context).
#[derive(Debug, Clone)]
pub(crate) struct Unit {
    pub(crate) source: String,
    pub(crate) target: String,
    pub(crate) context: Option<String>,
    pub(crate) prepared: Prepared,
    chars: usize,
}

/// The cells to translate.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    jobs: Vec<Job>,
    pub(crate) units: Vec<Unit>,
    /// ICU messages with plural or select arguments.
    pub skipped_icu: usize,
    /// Texts of placeholders, digits and punctuation only.
    pub skipped_no_text: usize,
}

impl Plan {
    /// Cells to translate.
    pub fn cells(&self) -> usize {
        self.jobs.len()
    }

    /// Texts sent to DeepL (cells with the same original are sent once).
    pub fn texts(&self) -> usize {
        self.units.len()
    }

    /// Characters of the originals sent (about what DeepL bills).
    pub fn characters(&self) -> usize {
        self.units.iter().map(|u| u.chars).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }
}

/// Target languages of `opts`: all project languages except pseudo languages by default.
fn target_langs(p: &Project, opts: &Options) -> Vec<String> {
    if !opts.langs.is_empty() {
        return opts.langs.clone();
    }
    p.languages.iter().filter(|l| !l.is_pseudo()).map(|l| l.id().to_string()).collect()
}

/// Collects the cells of `rows` (default: all rows) in the languages of `opts`.
pub fn plan(p: &Project, opts: &Options, rows: Option<&[RowRef]>) -> Plan {
    let langs = target_langs(p, opts);
    let refs = rows.map(<[RowRef]>::to_vec).unwrap_or_else(|| p.rows());
    let cells: Vec<(RowRef, String)> = refs.iter().flat_map(|r| langs.iter().map(move |l| (r.clone(), l.clone()))).collect();
    plan_cells(p, opts, &cells)
}

/// Row ids and originals of the containers of PO rows, read once per container.
type Siblings = HashMap<(usize, Vec<usize>), HashMap<String, String>>;

/// The rows next to `r` (same container): id → original.
fn siblings<'a>(p: &Project, r: &RowRef, cache: &'a mut Siblings) -> &'a HashMap<String, String> {
    let path = r.path[..r.path.len().saturating_sub(1)].to_vec();
    cache.entry((r.source, path)).or_insert_with_key(|(source, path)| {
        let node = NodeRef { source: *source, path: path.clone() };
        let items = p.items_at(&node).map(Vec::as_slice).unwrap_or_default();
        items
            .iter()
            .filter_map(|i| match i {
                Item::Row(row) => Some((row.id().to_string(), row.original().to_string())),
                _ => None,
            })
            .collect()
    })
}

/// What a gettext row needs besides its text, for the translation into `lang`: its context
/// (`msgctxt`) and, for a plural message, which form the row holds and for which numbers.
/// `None`: not to be translated by machine, i.e. a header field (the translator's name, the team
/// name) or a plural row `lang` does not use.
fn po_context(p: &Project, r: &RowRef, row: &Row, lang: &str, plural_rows: usize, cache: &mut Siblings) -> Option<Vec<String>> {
    let id = row.id();
    if po::is_header_row(id) {
        return None;
    }
    let mut parts = Vec::new();
    let (mut base, mut msgid) = (id, row.original().to_string());
    if let Some((b, i)) = po::split_plural_row_id(id) {
        let rows = siblings(p, r, cache);
        let other = po::plural_row_id(b, usize::from(i == 0));
        if let Some(first) = rows.get(&po::plural_row_id(b, 0)).filter(|_| rows.contains_key(&other)) {
            (base, msgid) = (b, first.clone());
            const SAMPLES: usize = 6;
            let numbers = po::plural_row_numbers(lang, i, plural_rows, SAMPLES);
            if numbers.is_empty() {
                return None;
            }
            let mut list = numbers.iter().map(u64::to_string).collect::<Vec<_>>().join(", ");
            if numbers.len() == SAMPLES {
                list += ", …";
            }
            parts.push(format!("plural form msgstr[{i}] of a gettext message, used for n = {list}"));
        }
    }
    if let Some(ctx) = base.strip_suffix(msgid.as_str()).and_then(|c| c.strip_suffix('|')).filter(|c| !c.is_empty()) {
        parts.insert(0, format!("gettext context (msgctxt): {ctx}"));
    }
    Some(parts)
}

/// Collects the given cells (row, language) in the languages of `opts`, e.g. those the translation
/// memory had no match for.
pub fn plan_cells(p: &Project, opts: &Options, cells: &[(RowRef, String)]) -> Plan {
    let langs = target_langs(p, opts);
    let mut plan = Plan::default();
    let mut seen: HashMap<(String, String, Option<String>, String, bool), usize> = HashMap::new();
    let mut po_rows = Siblings::new();
    for (r, lang) in cells {
        let (Some(row), Some(src)) = (p.row(r), p.sources.get(r.source)) else {
            continue;
        };
        if !langs.contains(lang) {
            continue;
        }
        let source = src.original();
        if lang == source || row.locked() || row.excluded() || row.is_data_or_raw() || row.original().trim().is_empty() {
            continue;
        }
        if !opts.overwrite && row.tstatus(lang) != TranslationStatus::NotTranslated {
            continue;
        }
        if icu::looks_like_icu(row.original()) {
            plan.skipped_icu += 1;
            continue;
        }
        let hotkeys = uses_hotkeys(src.kind());
        let mut context = Vec::new();
        if src.kind() == SourceKind::Po {
            match po_context(p, r, row, lang, src.po_options().plural_rows, &mut po_rows) {
                Some(parts) => context = parts,
                None => continue,
            }
        }
        if opts.use_comments && !row.note().trim().is_empty() {
            context.push(row.note().trim().to_string());
        }
        let context = (!context.is_empty()).then(|| context.join("; "));
        let key = (source.to_string(), lang.clone(), context.clone(), row.original().to_string(), hotkeys);
        let unit = match seen.get(&key) {
            Some(&u) => u,
            None => {
                let prepared = Prepared::new(row.original(), hotkeys);
                if !prepared.has_text() {
                    plan.skipped_no_text += 1;
                    continue;
                }
                let chars = row.original().trim().chars().count();
                plan.units.push(Unit { source: source.to_string(), target: lang.clone(), context, prepared, chars });
                seen.insert(key, plan.units.len() - 1);
                plan.units.len() - 1
            }
        };
        let before = row.translation(lang).map(|t| t.text.clone()).unwrap_or_default();
        plan.jobs.push(Job { row: r.clone(), lang: lang.clone(), original: row.original().to_string(), before, unit });
    }
    plan
}

/// How far [`run`] is (texts), and a flag to cancel it between two requests.
#[derive(Debug, Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub cancel: AtomicBool,
}

impl Progress {
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// Result of a text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum UnitResult {
    /// Not sent (language not supported, cancelled, stopped after an error).
    #[default]
    Pending,
    Done(Restored),
    /// The request failed, or the answer did not fit the text (unknown tags).
    Failed,
}

/// DeepL's (or a chat assistant's) answers for a [`Plan`].
#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub(crate) results: Vec<UnitResult>,
    pub billed_characters: u64,
    /// Project languages DeepL does not translate into or from.
    pub unsupported: Vec<String>,
    pub errors: Vec<String>,
    pub cancelled: bool,
}

/// Texts with the same languages and context, translated in the same requests.
struct Group {
    source: String,
    target: String,
    context: Option<String>,
    units: Vec<usize>,
}

fn groups(plan: &Plan) -> Vec<Group> {
    let mut out: Vec<Group> = Vec::new();
    let mut index: HashMap<(&str, &str, Option<&str>), usize> = HashMap::new();
    for (i, u) in plan.units.iter().enumerate() {
        let key = (u.source.as_str(), u.target.as_str(), u.context.as_deref());
        match index.get(&key) {
            Some(&g) => out[g].units.push(i),
            None => {
                index.insert(key, out.len());
                out.push(Group { source: u.source.clone(), target: u.target.clone(), context: u.context.clone(), units: vec![i] });
            }
        }
    }
    out
}

/// Splits the texts of a group into requests of at most [`BATCH_TEXTS`] texts and [`BATCH_BYTES`].
fn batches(plan: &Plan, units: &[usize]) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut bytes = 0;
    for &u in units {
        let len = plan.units[u].prepared.xml.len();
        match out.last_mut() {
            Some(b) if b.len() < BATCH_TEXTS && bytes + len <= BATCH_BYTES => {
                b.push(u);
                bytes += len;
            }
            _ => {
                out.push(vec![u]);
                bytes = len;
            }
        }
    }
    out
}

/// Asks DeepL for the texts of `plan`. Errors after which no request can succeed (key, quota,
/// connection) stop the run; they are returned as error if nothing was translated yet, otherwise
/// the translations so far are kept and the error is listed in [`Outcome::errors`].
pub fn run(client: &Client, plan: &Plan, opts: &Options, progress: &Progress) -> Result<Outcome> {
    let mut out = Outcome { results: vec![UnitResult::Pending; plan.units.len()], ..Default::default() };
    progress.total.store(plan.units.len(), Ordering::Relaxed);
    if plan.units.is_empty() {
        return Ok(out);
    }
    let codes = client.languages()?;
    let mut translated_any = false;
    'groups: for g in groups(plan) {
        let (Some(target), Some(source)) = (codes.target_code(&g.target), codes.source_code(&g.source)) else {
            let lang = if codes.source_code(&g.source).is_none() { &g.source } else { &g.target };
            if !out.unsupported.contains(lang) {
                out.unsupported.push(lang.clone());
            }
            progress.done.fetch_add(g.units.len(), Ordering::Relaxed);
            continue;
        };
        for batch in batches(plan, &g.units) {
            if progress.cancelled() {
                out.cancelled = true;
                break 'groups;
            }
            let req = TranslateRequest {
                text: batch.iter().map(|&u| plan.units[u].prepared.xml.clone()).collect(),
                source_lang: Some(source.clone()),
                target_lang: target.clone(),
                context: g.context.clone(),
                formality: opts.formality.param(),
                glossary_id: opts.glossary.clone().filter(|g| !g.trim().is_empty()),
                tag_handling: Some("xml".into()),
                non_splitting_tags: vec!["x".into(), "g".into()],
                preserve_formatting: true,
                show_billed_characters: true,
            };
            match client.translate(&req) {
                Ok(tr) => {
                    translated_any = true;
                    out.billed_characters += tr.billed_characters;
                    for (&u, text) in batch.iter().zip(tr.texts) {
                        out.results[u] = match plan.units[u].prepared.restore(&text) {
                            Some(r) => UnitResult::Done(Restored { text: langs::adapt(&g.target, r.text), exact: r.exact }),
                            None => UnitResult::Failed,
                        };
                    }
                }
                Err(e) if e.is_fatal() => {
                    if !translated_any {
                        return Err(e);
                    }
                    out.errors.push(e.to_string());
                    break 'groups;
                }
                Err(e) => {
                    // The other requests of the group would fail the same way (e.g. a glossary
                    // without this language pair).
                    out.errors.push(format!("[{}] {e}", g.target));
                    let pending: Vec<usize> = g.units.iter().copied().filter(|&u| out.results[u] == UnitResult::Pending).collect();
                    for &u in &pending {
                        out.results[u] = UnitResult::Failed;
                    }
                    progress.done.fetch_add(pending.len(), Ordering::Relaxed);
                    continue 'groups;
                }
            }
            progress.done.fetch_add(batch.len(), Ordering::Relaxed);
        }
    }
    Ok(out)
}

/// What [`apply`] did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    /// Cells set to *Auto translated*.
    pub translated: usize,
    /// Cells set to *Best guess* (placeholders, tags or line breaks not back exactly).
    pub best_guess: usize,
    /// Cells whose request failed or whose answer did not fit.
    pub failed: usize,
    pub skipped_icu: usize,
    pub skipped_no_text: usize,
    /// Cells changed while DeepL was translating (left alone).
    pub changed: usize,
    pub unsupported: Vec<String>,
    pub errors: Vec<String>,
    pub billed_characters: u64,
    pub cancelled: bool,
}

impl Report {
    pub fn summary(&self) -> String {
        tf!(
            "{translated} translated, {guess} as best guess, {failed} failed ({characters} characters billed)",
            translated = self.translated,
            guess = self.best_guess,
            failed = self.failed,
            characters = self.billed_characters
        )
    }

    /// Notices beside the summary (skipped texts, languages, cancellation); errors are in [`Report::errors`].
    pub fn notes(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.skipped_icu > 0 {
            out.push(trn(
                self.skipped_icu,
                "{n} ICU message with plural or select cases was not sent to DeepL (translate it yourself)",
                "{n} ICU messages with plural or select cases were not sent to DeepL (translate them yourself)",
            ));
        }
        if self.skipped_no_text > 0 {
            out.push(trn(
                self.skipped_no_text,
                "{n} text without words was skipped (placeholders, numbers or punctuation only)",
                "{n} texts without words were skipped (placeholders, numbers or punctuation only)",
            ));
        }
        if self.changed > 0 {
            out.push(trn(self.changed, "{n} cell was changed meanwhile and is left as it is", "{n} cells were changed meanwhile and are left as they are"));
        }
        if !self.unsupported.is_empty() {
            out.push(tf!("DeepL does not support these languages: {langs}", langs = self.unsupported.join(", ")));
        }
        if self.cancelled {
            out.push(t("The translation with DeepL was cancelled.").to_string());
        }
        out
    }
}

/// Writes DeepL's translations into the project.
pub fn apply(p: &mut Project, plan: &Plan, outcome: &Outcome) -> Report {
    let mut rep = Report {
        skipped_icu: plan.skipped_icu,
        skipped_no_text: plan.skipped_no_text,
        unsupported: outcome.unsupported.clone(),
        errors: outcome.errors.clone(),
        billed_characters: outcome.billed_characters,
        cancelled: outcome.cancelled,
        ..Default::default()
    };
    for job in &plan.jobs {
        match outcome.results.get(job.unit) {
            Some(UnitResult::Done(r)) if !r.text.trim().is_empty() => {
                let Some(row) = p.row_mut(&job.row) else {
                    rep.changed += 1;
                    continue;
                };
                let current = row.translation(&job.lang).map(|t| t.text.as_str()).unwrap_or("");
                if row.original() != job.original || current != job.before {
                    rep.changed += 1;
                    continue;
                }
                let status = if r.exact { TranslationStatus::AutoTranslated } else { TranslationStatus::BestGuess };
                row.set_translation(&job.lang, &r.text, status);
                if r.exact {
                    rep.translated += 1;
                } else {
                    rep.best_guess += 1;
                }
            }
            Some(UnitResult::Done(_) | UnitResult::Failed) => rep.failed += 1,
            _ => {}
        }
    }
    rep
}

/// Plans, runs and applies in one go (command line, MCP).
pub fn translate_project(p: &mut Project, client: &Client, opts: &Options, rows: Option<&[RowRef]>) -> Result<Report> {
    translate_plan(p, client, opts, &plan(p, opts, rows))
}

/// Runs and applies a plan.
pub fn translate_plan(p: &mut Project, client: &Client, opts: &Options, plan: &Plan) -> Result<Report> {
    let outcome = run(client, plan, opts, &Progress::default())?;
    Ok(apply(p, plan, &outcome))
}

/// Translates one text (suggestion in the editor); `source`/`target` are project language ids.
pub fn suggest(client: &Client, text: &str, source: &str, target: &str, hotkeys: bool, opts: &Options, context: Option<&str>) -> Result<Restored> {
    if icu::looks_like_icu(text) {
        return Err(Error::Other(t("ICU messages with plural or select cases are not sent to DeepL.").to_string()));
    }
    let prepared = Prepared::new(text, hotkeys);
    if !prepared.has_text() {
        return Ok(Restored { text: text.to_string(), exact: true });
    }
    let codes = client.languages()?;
    let unsupported = |lang: &str| Error::Other(tf!("DeepL does not support these languages: {langs}", langs = lang));
    let target_code = codes.target_code(target).ok_or_else(|| unsupported(target))?;
    let source_code = codes.source_code(source).ok_or_else(|| unsupported(source))?;
    let req = TranslateRequest {
        text: vec![prepared.xml.clone()],
        source_lang: Some(source_code),
        target_lang: target_code,
        context: context.map(str::trim).filter(|c| !c.is_empty()).map(str::to_string),
        formality: opts.formality.param(),
        glossary_id: opts.glossary.clone().filter(|g| !g.trim().is_empty()),
        tag_handling: Some("xml".into()),
        non_splitting_tags: vec!["x".into(), "g".into()],
        preserve_formatting: true,
        show_billed_characters: false,
    };
    let answer = client.translate(&req)?.texts.into_iter().next().unwrap_or_default();
    let r = prepared.restore(&answer).ok_or_else(|| Error::Other(tf!("Unexpected answer of DeepL: {error}", error = answer)))?;
    Ok(Restored { text: langs::adapt(target, r.text), exact: r.exact })
}
