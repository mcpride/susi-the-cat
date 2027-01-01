//! Tool logic of the MCP server, independent of the transport (unit-testable).
//!
//! Rows are addressed by `key` (context: node names and row id joined by `/`, as shown in the
//! GUI's "Kontext" column) and, if the key is ambiguous, the `source` index.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use susi_core::custom_data::{self, DataKind, PictureInfo};
use susi_core::exchange::{self, ExportOptions, ImportOptions, ScreenshotExport};
use susi_core::filter::{DateField, RowFilter, SearchIn, parse_date};
use susi_core::fingerprint::Fingerprint;
use susi_core::formats::markdown::Dialect;
use susi_core::keys::{KeyError, RowKeys};
use susi_core::model::{Project, RowRef, Source, SourceKind, display_stamp};
use susi_core::screenshots::{Area, Link, ScreenshotIndex, ScreenshotStore};
use susi_core::status::{RowStatus, TranslationStatus};
use susi_core::tm::{self, TranslateOptions, TranslationMemory};
use susi_core::validate::{self, ValidateOptions, ValidationKind};
use susi_core::{lang, ops, pseudo, slp, stats};
use susi_workflow::{FetchOptions, StatusOptions, Workflow, workflow_id};

pub type ToolResult = Result<Value, String>;

#[derive(Debug, Default)]
pub struct Session {
    pub project: Option<Project>,
    pub dirty: bool,
    /// Version on disk the open project corresponds to: loaded or saved.
    known: Option<Fingerprint>,
    pub tm: Option<TranslationMemory>,
    /// TM file; default from the user settings.
    pub tm_path: Option<PathBuf>,
    /// Screenshots of the project (`<project>.files/`), saved with it.
    pub shots: Option<ScreenshotStore>,
    /// Why the screenshots could not be loaded.
    pub shots_error: Option<String>,
    /// DeepL client, created on first use with the key of the user (`DEEPL_AUTH_KEY` or stored).
    pub deepl: Option<susi_deepl::Client>,
}

/// Rows to translate with DeepL.
#[derive(Debug, Clone, Default, serde::Deserialize, schemars::JsonSchema)]
pub struct DeeplTranslateInput {
    /// Target languages (default: all languages except pseudo languages).
    #[serde(default)]
    pub langs: Vec<String>,
    /// Row keys (default: all rows).
    #[serde(default)]
    pub keys: Vec<String>,
    /// Source index (only needed if a key is ambiguous).
    pub source: Option<usize>,
    /// Replace existing translations (default false: only untranslated cells).
    #[serde(default)]
    pub overwrite: bool,
    /// default | more (formal) | less (informal).
    pub formality: Option<String>,
    /// Id of a DeepL glossary.
    pub glossary: Option<String>,
    /// Send row comments to DeepL as context (default true).
    pub use_comments: Option<bool>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Whether two paths name the same existing file, however they are written.
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// The dialect key (`gfm`, `mdbook`, `commonmark`) of a Markdown source.
fn markdown_dialect_of(s: &Source) -> Option<&'static str> {
    (s.kind() == SourceKind::Markdown).then(|| s.markdown_dialect().key())
}

pub fn parse_status(s: &str) -> Result<TranslationStatus, String> {
    TranslationStatus::from_keyword(s).ok_or_else(|| format!("unknown status '{s}' (use untranslated|best|auto|translated|review|complete)"))
}

fn parse_statuses(v: &[String]) -> Result<Vec<TranslationStatus>, String> {
    v.iter().map(|s| parse_status(s)).collect()
}

/// Row lookup table for one project state: context first, then the plain row id (see [`RowKeys`]).
struct Keys(RowKeys);

impl Keys {
    fn new(p: &Project) -> Self {
        Self(RowKeys::new(p))
    }

    fn find(&self, key: &str, source: Option<usize>) -> Result<RowRef, String> {
        self.0.find(key, source).map_err(|e| match e {
            KeyError::NotFound => format!("row '{key}' not found"),
            KeyError::Ambiguous(n) => format!("row key '{key}' is ambiguous ({n} matches) – pass 'source'"),
        })
    }
}

fn date_bound(s: Option<&str>, end: bool) -> Result<Option<String>, String> {
    s.map(|v| parse_date(v, end).ok_or_else(|| format!("invalid date '{v}' (use e.g. 2026-11-01, \"2026-11-01 14:30\", today, 7d)"))).transpose()
}

/// Picture or binary data: `{format: picture|binary, size, type, width, height}` (only what is known;
/// the original of binary data is not stored in the project).
fn data_json(kind: DataKind, bytes: Option<&[u8]>) -> Value {
    let mut v = json!({ "format": kind.keyword() });
    if let Some(b) = bytes {
        v["size"] = json!(b.len());
        if let Some(i) = PictureInfo::of(b) {
            v["type"] = json!(i.format.name());
            v["width"] = json!(i.width);
            v["height"] = json!(i.height);
        }
    }
    v
}

pub fn row_json(p: &Project, r: &RowRef, langs: &[String]) -> Value {
    let Some(row) = p.row(r) else {
        return Value::Null;
    };
    let orig = p.original_lang(r);
    let kind = row.data_kind();
    let mut tr = serde_json::Map::new();
    for l in langs.iter().filter(|l| l.as_str() != orig) {
        let mut o = match kind {
            // Pictures and binary data: a description instead of hex text.
            Some(k) => json!({ "data": data_json(k, row.translation_bytes(l).as_deref()), "status": row.tstatus(l).keyword() }),
            None => json!({ "text": row.text(l).unwrap_or(""), "status": row.tstatus(l).keyword() }),
        };
        if let Some(t) = row.translation(l) {
            if let Some(f) = t.linked_file().filter(|_| kind.is_some()) {
                o["file"] = json!(f);
            }
            if !t.comment().is_empty() {
                o["comment"] = json!(t.comment());
            }
            if t.attrs.get("invalidated") == Some("1") {
                o["invalidated"] = json!(true);
            }
            if let Some(d) = row.translation_date(l) {
                o["date"] = json!(display_stamp(d));
            }
        }
        tr.insert(l.clone(), o);
    }
    let mut v = json!({
        "source": r.source,
        "key": p.context(r),
        "original": if kind.is_some() { Value::Null } else { json!(row.original()) },
        "original_lang": orig,
        "row_status": row.status().keyword(),
        "translations": tr,
    });
    if let Some(k) = kind {
        v["data"] = data_json(k, row.original_bytes().as_deref());
    }
    if !row.note().is_empty() {
        v["comment"] = json!(row.note());
    }
    if row.max_chars() > 0 {
        v["max_chars"] = json!(row.max_chars());
    }
    if row.locked() {
        v["do_not_translate"] = json!(true);
    }
    for name in ["created", "changed"] {
        if let Some(d) = row.attrs.get(name).filter(|d| !d.is_empty()) {
            v[name] = json!(display_stamp(d));
        }
    }
    let ph = validate::placeholders(row.original());
    if !ph.is_empty() {
        v["placeholders"] = json!(ph);
    }
    v
}

/// Adds `screenshots: [{id, title, area}]` to a row object if the row has screenshots.
fn add_screenshots(v: &mut Value, shots: &ScreenshotStore, idx: &ScreenshotIndex, r: &RowRef) {
    let list: Vec<Value> = shots
        .links_of(idx, r)
        .iter()
        .map(|(s, l)| {
            let mut o = json!({ "id": s.id, "title": s.label() });
            if let Some(a) = l.area {
                o["area"] = json!(<[u32; 4]>::from(a));
            }
            o
        })
        .collect();
    if !list.is_empty() {
        v["screenshots"] = json!(list);
    }
}

/// Rows of a screenshot link.
#[derive(Debug, Clone, Default, serde::Deserialize, schemars::JsonSchema)]
pub struct ScreenshotKeyInput {
    /// Row key (context as returned by list_rows, or a row id); wildcards * and ? select several rows.
    pub key: String,
    /// Source index, only needed if the key is ambiguous.
    pub source: Option<usize>,
    /// Area of the text in the image in pixels: [x, y, width, height].
    pub area: Option<[u32; 4]>,
}

#[derive(Debug, Clone, Default, serde::Deserialize, schemars::JsonSchema)]
pub struct TranslationInput {
    /// Row key (context) as returned by list_rows.
    pub key: String,
    /// Source index, only needed if the key is ambiguous.
    pub source: Option<usize>,
    /// Target language id (e.g. "de").
    pub lang: String,
    /// Translated text. An empty string removes the translation.
    pub text: String,
    /// Status: untranslated|best|auto|translated|review|complete. Default: auto.
    pub status: Option<String>,
    /// Optional translator comment.
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Default, serde::Deserialize, schemars::JsonSchema)]
pub struct ListRowsInput {
    /// Languages to include (default: all project languages).
    #[serde(default)]
    pub langs: Vec<String>,
    /// Only rows where any of `langs` has one of these statuses (untranslated|best|auto|translated|review|complete).
    #[serde(default)]
    pub status: Vec<String>,
    /// Only rows with these row statuses (new|unused|inuse|changed).
    #[serde(default)]
    pub row_status: Vec<String>,
    /// Text search in original, translations, key and comments (case-insensitive).
    pub text: Option<String>,
    /// Restrict to one source (index).
    pub source: Option<usize>,
    /// Only rows whose timestamp (see `date_field`) is at or after this local date/time:
    /// "2026-11-01", "2026-11-01 14:30", "today", "yesterday", "7d" (days ago), "12h" (hours ago).
    pub since: Option<String>,
    /// Only rows whose timestamp is at or before this local date/time (a date includes the whole day).
    pub until: Option<String>,
    /// Timestamp for since/until: any (default) | created (row added by a scan) | changed (original changed) | translated (translation of `langs` edited).
    pub date_field: Option<String>,
    /// Only rows with (true) or without (false) a linked screenshot.
    pub has_screenshot: Option<bool>,
    #[serde(default)]
    pub offset: usize,
    /// Maximum rows to return (default 100, max 1000).
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Default, serde::Deserialize, schemars::JsonSchema)]
pub struct WorkflowFetchInput {
    /// Id of the workflow to change to, see workflow_list (default: keep the selected one). Stored only if fetching works.
    pub workflow: Option<String>,
    /// Branch to check out (default: the base branch of the workflow).
    pub branch: Option<String>,
    /// Specific commit, tag or remote branch to check out read-only (overrides `branch`).
    pub commit: Option<String>,
    /// Discard unsaved changes of the open project (default false: refuse when there are unsaved changes).
    pub discard_changes: Option<bool>,
}

#[derive(Debug, Clone, Default, serde::Deserialize, schemars::JsonSchema)]
pub struct WorkflowSaveInput {
    /// Commit message without prefix (default: from the workflow configuration).
    pub message: Option<String>,
    /// Conventional commit type for semantic-release: fix | feat | chore | "" (default: configuration).
    pub prefix: Option<String>,
    /// Skip the CI pipeline (default: configuration).
    pub ci_skip: Option<bool>,
    /// Name of a new branch (default: generated from the configured pattern when on the default branch).
    pub branch: Option<String>,
    /// Build the localized files first (default: configuration).
    pub build: Option<bool>,
}

#[derive(Debug, Clone, Default, serde::Deserialize, schemars::JsonSchema)]
pub struct WorkflowPublishInput {
    /// Merge request title (default: configuration).
    pub title: Option<String>,
    /// Merge request description (default: configuration).
    pub description: Option<String>,
    /// Reviewer usernames (default: configuration).
    pub reviewers: Option<Vec<String>>,
    /// Target branch (default: configuration or default branch).
    pub target: Option<String>,
}

impl Session {
    pub fn new() -> Self {
        Self::default()
    }

    fn project(&self) -> Result<&Project, String> {
        self.project.as_ref().ok_or_else(|| "no project open – call open_project first".to_string())
    }

    fn project_mut(&mut self) -> Result<&mut Project, String> {
        self.project.as_mut().ok_or_else(|| "no project open – call open_project first".to_string())
    }

    fn tm_mut(&mut self) -> Result<&mut TranslationMemory, String> {
        if self.tm.is_none() {
            let path = self.tm_path.clone().unwrap_or_else(|| susi_core::settings::Settings::load().tm_path());
            self.tm = Some(TranslationMemory::open(&path).map_err(err)?);
        }
        self.tm.as_mut().ok_or_else(|| "translation memory unavailable".to_string())
    }

    /// Loads the project file and remembers its version on disk.
    fn load(&mut self, path: &Path) -> Result<(), String> {
        // Taken first: a change while loading makes saving fail instead of being overwritten.
        let known = Fingerprint::of(path);
        self.project = Some(slp::load(path).map_err(err)?);
        self.known = known;
        self.dirty = false;
        Ok(())
    }

    /// Fails if another program (the GUI, Sisulizer, git) has changed the project file since it was
    /// loaded or saved here: saving would discard those changes.
    fn check_unchanged(&self) -> Result<(), String> {
        // A file that no longer exists holds nothing that could be lost.
        let Some(known) = self.known.as_ref().filter(|k| Fingerprint::of(k.path()).is_some_and(|now| !now.same_content(k))) else {
            return Ok(());
        };
        let hint = if self.dirty { "; your unsaved changes will be lost, repeat them afterwards" } else { "" };
        Err(format!(
            "not saved: another program has changed {} since it was opened – call open_project to load the current version{hint}",
            known.path().display()
        ))
    }

    pub fn open(&mut self, path: &Path) -> ToolResult {
        self.load(path)?;
        (self.shots, self.shots_error) = match ScreenshotStore::open(path) {
            Ok(s) => (Some(s), None),
            Err(e) => (None, Some(e.to_string())),
        };
        self.info()
    }

    pub fn create(&mut self, path: &Path, langs: &[String]) -> ToolResult {
        let mut p = Project::new();
        for l in langs {
            p.add_language(l);
        }
        p.path = Some(path.to_path_buf());
        slp::save(&mut p, path).map_err(err)?;
        self.known = Fingerprint::of(path);
        self.project = Some(p);
        self.dirty = false;
        (self.shots, self.shots_error) = (Some(ScreenshotStore::new(path)), None);
        self.info()
    }

    pub fn save(&mut self, path: Option<&Path>) -> ToolResult {
        let target = path.map(Path::to_path_buf).or(self.project()?.path.clone()).ok_or("project has no file name – pass 'path'")?;
        if self.known.as_ref().is_some_and(|k| same_file(k.path(), &target)) {
            self.check_unchanged()?;
        }
        let p = self.project_mut()?;
        p.touch();
        slp::save(p, &target).map_err(err)?;
        p.path = Some(target.clone());
        // At once, as saving the screenshots can fail: the file on disk is ours now.
        self.known = Fingerprint::of(&target);
        if let Some(shots) = self.shots.as_mut() {
            shots.relocate(&target).map_err(err)?;
            shots.save().map_err(err)?;
        }
        self.dirty = false;
        if let Some(tm) = self.tm.as_mut().filter(|t| t.dirty) {
            tm.save().map_err(err)?;
        }
        Ok(json!({ "saved": target }))
    }

    pub fn info(&self) -> ToolResult {
        let p = self.project()?;
        let sources: Vec<Value> = p
            .sources
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let (dir, file) = s.output_pattern();
                let mut v = json!({ "index": i, "name": s.name(), "type": s.kind().label(), "original_lang": s.original(), "rows": s.row_count(), "output_dir": dir, "output_file": file, "write_method": format!("{:?}", s.write_method()) });
                if let Some(d) = markdown_dialect_of(s) {
                    v["markdown_dialect"] = json!(d);
                }
                v
            })
            .collect();
        let st = stats::statistics(p, None);
        let langs: Vec<Value> = st.languages.iter().map(|l| json!({ "id": l.lang, "name": lang::name_en(&l.lang), "translated_percent": (l.percent() * 10.0).round() / 10.0, "untranslated": l.status[0] })).collect();
        let mut v = json!({ "path": p.path, "dirty": self.dirty, "rows": st.rows, "words": st.words, "languages": langs, "sources": sources });
        if let Some(shots) = self.shots.as_ref().filter(|s| !s.is_empty()) {
            let idx = shots.index(p);
            v["screenshots"] =
                json!({ "count": shots.len(), "rows_with_screenshots": idx.rows().len(), "orphaned_links": idx.orphan_count(), "dir": shots.dir() });
        }
        if let Some(e) = &self.shots_error {
            v["screenshot_error"] = json!(e);
        }
        Ok(v)
    }

    /// Screenshot links resolved against the project (`None` without screenshots).
    fn shot_index(&self, p: &Project) -> Option<(&ScreenshotStore, ScreenshotIndex)> {
        self.shots.as_ref().filter(|s| !s.is_empty()).map(|s| (s, s.index(p)))
    }

    pub fn list_rows(&self, q: &ListRowsInput) -> ToolResult {
        let p = self.project()?;
        let f = RowFilter {
            text: q.text.clone().unwrap_or_default(),
            search_in: SearchIn::All,
            langs: q.langs.clone(),
            statuses: parse_statuses(&q.status)?,
            row_statuses: q
                .row_status
                .iter()
                .map(|s| RowStatus::from_keyword(s).ok_or_else(|| format!("unknown row status '{s}'")))
                .collect::<Result<_, _>>()?,
            sources: q.source.into_iter().collect(),
            date_field: q
                .date_field
                .as_deref()
                .map(|s| DateField::from_keyword(s).ok_or_else(|| format!("unknown date_field '{s}' (any|created|changed|translated)")))
                .transpose()?
                .unwrap_or_default(),
            since: date_bound(q.since.as_deref(), false)?,
            until: date_bound(q.until.as_deref(), true)?,
            has_screenshot: q.has_screenshot,
            ..Default::default()
        };
        let shots = self.shot_index(p);
        let f = RowFilter { screenshot_rows: std::sync::Arc::new(shots.as_ref().map(|(_, i)| i.rows()).unwrap_or_default()), ..f };
        let rows = f.apply(p);
        let langs = if q.langs.is_empty() { p.language_ids() } else { q.langs.clone() };
        let limit = q.limit.unwrap_or(100).clamp(1, 1000);
        let page: Vec<Value> = rows
            .iter()
            .skip(q.offset)
            .take(limit)
            .map(|r| {
                let mut v = row_json(p, r, &langs);
                if let Some((s, i)) = &shots {
                    add_screenshots(&mut v, s, i, r);
                }
                v
            })
            .collect();
        Ok(json!({ "total": rows.len(), "offset": q.offset, "returned": page.len(), "rows": page }))
    }

    pub fn get_row(&self, key: &str, source: Option<usize>) -> ToolResult {
        let p = self.project()?;
        let r = Keys::new(p).find(key, source)?;
        let mut v = row_json(p, &r, &p.language_ids());
        if let Some((s, i)) = self.shot_index(p) {
            add_screenshots(&mut v, s, &i, &r);
        }
        Ok(v)
    }

    /// Image of screenshot `id` (bytes, MIME type) and its rows with areas.
    pub fn screenshot(&self, id: &str) -> Result<(Vec<u8>, &'static str, Value), String> {
        let p = self.project()?;
        let shots = self.shots.as_ref().ok_or("the project has no screenshots")?;
        let s = shots.get(id).ok_or_else(|| format!("screenshot '{id}' not found"))?;
        let path = shots.image_dir().join(&s.file);
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mime = if susi_core::screenshots::image_kind(&bytes) == Some("png") { "image/png" } else { "image/jpeg" };
        let idx = shots.index(p);
        let rows: Vec<Value> = idx
            .rows()
            .into_iter()
            .flat_map(|r| shots.links_of(&idx, &r).into_iter().filter(|(x, _)| x.id == s.id).map(move |(_, l)| (r.clone(), l.area)))
            .map(|(r, area)| {
                let mut o = json!({ "key": p.context(&r), "source": r.source, "original": p.row(&r).map(|x| x.original()).unwrap_or("") });
                if let Some(a) = area {
                    o["area"] = json!(<[u32; 4]>::from(a));
                }
                o
            })
            .collect();
        let info = json!({ "id": s.id, "title": s.title, "width": s.width, "height": s.height, "rows": rows, "orphaned_links": shots.orphans(&idx).len() });
        Ok((bytes, mime, info))
    }

    /// Adds an image file as screenshot (or replaces the image of `id`) and links it to rows.
    pub fn attach_screenshot(&mut self, path: &Path, keys: &[ScreenshotKeyInput], id: Option<&str>, title: Option<&str>) -> ToolResult {
        let p = self.project.as_ref().ok_or("no project open – call open_project first")?;
        let index = RowKeys::new(p);
        let mut links = Vec::new();
        let mut errors = Vec::new();
        for k in keys {
            let rows = index.select(&k.key, k.source);
            if rows.is_empty() {
                errors.push(format!("no row matches '{}'", k.key));
            }
            links.extend(rows.iter().map(|r| Link::to_row(p, r, k.area.map(Area::from).and_then(|a| (a.w > 0 && a.h > 0).then_some(a)))));
        }
        let shots = match (&self.shots_error, self.shots.as_mut()) {
            (Some(e), _) => return Err(format!("screenshots unavailable: {e}")),
            (None, None) => return Err("project has no file name – save it first".into()),
            (None, Some(s)) => s,
        };
        let id = shots.add_file(path, id, title).map_err(err)?;
        let linked = shots.link(&id, links).map_err(err)?;
        self.dirty = true;
        Ok(json!({ "id": id, "linked_rows": linked, "errors": errors }))
    }

    /// Removes the links of screenshot `id` to the given rows, or the screenshot without keys.
    pub fn detach_screenshot(&mut self, id: &str, keys: &[ScreenshotKeyInput]) -> ToolResult {
        let p = self.project.as_ref().ok_or("no project open – call open_project first")?;
        let shots = self.shots.as_mut().ok_or("the project has no screenshots")?;
        if shots.get(id).is_none() {
            return Err(format!("screenshot '{id}' not found"));
        }
        if keys.is_empty() {
            shots.remove(id);
            self.dirty = true;
            return Ok(json!({ "removed": id }));
        }
        let index = RowKeys::new(p);
        let n: usize = keys.iter().flat_map(|k| index.select(&k.key, k.source)).map(|r| shots.unlink_row(p, id, &r)).sum();
        self.dirty |= n > 0;
        Ok(json!({ "unlinked": n }))
    }

    pub fn set_translations(&mut self, items: &[TranslationInput]) -> ToolResult {
        let p = self.project_mut()?;
        let keys = Keys::new(p);
        let mut ok = 0;
        let mut errors = Vec::new();
        for it in items {
            let res = (|| -> Result<(), String> {
                if !p.has_language(&it.lang) {
                    return Err(format!("language '{}' is not part of the project", it.lang));
                }
                let r = keys.find(&it.key, it.source)?;
                if p.original_lang(&r) == it.lang {
                    return Err(format!("'{}' is the original language of this row", it.lang));
                }
                let status = it.status.as_deref().map(parse_status).transpose()?.unwrap_or(TranslationStatus::AutoTranslated);
                let row = p.row_mut(&r).ok_or("row vanished")?;
                if row.locked() {
                    return Err("row is marked 'do not translate'".into());
                }
                if row.is_data() {
                    return Err("the row holds a picture or binary data: use load_translation_file".into());
                }
                row.set_translation(&it.lang, &it.text, status);
                if let (Some(c), Some(t)) = (&it.comment, row.translation_mut(&it.lang)) {
                    t.set_comment(c);
                }
                Ok(())
            })();
            match res {
                Ok(()) => ok += 1,
                Err(e) => errors.push(json!({ "key": it.key, "lang": it.lang, "error": e })),
            }
        }
        if ok > 0 {
            self.dirty = true;
        }
        Ok(json!({ "updated": ok, "errors": errors }))
    }

    pub fn set_status(&mut self, keys_in: &[String], source: Option<usize>, lang: &str, status: &str) -> ToolResult {
        let st = parse_status(status)?;
        let p = self.project_mut()?;
        let keys = Keys::new(p);
        let mut n = 0;
        let mut errors = Vec::new();
        for k in keys_in {
            match keys.find(k, source) {
                Ok(r) => {
                    if p.row_mut(&r).is_some_and(|row| row.set_tstatus(lang, st)) {
                        n += 1;
                    } else {
                        errors.push(json!({ "key": k, "error": "no translation to change" }));
                    }
                }
                Err(e) => errors.push(json!({ "key": k, "error": e })),
            }
        }
        self.dirty |= n > 0;
        Ok(json!({ "updated": n, "errors": errors }))
    }

    /// Copies the original (`from` = `None`) or the translations in `from` into `lang` for the rows
    /// of `keys_in` (all rows, or all rows of `source`, without keys).
    pub fn copy_translations(&mut self, from: Option<&str>, lang: &str, keys_in: &[String], source: Option<usize>, overwrite: bool) -> ToolResult {
        let p = self.project_mut()?;
        if let Some(l) = std::iter::once(lang).chain(from).find(|l| !p.has_language(l)) {
            return Err(format!("language '{l}' is not part of the project"));
        }
        if from == Some(lang) {
            return Err("from and lang must be different languages".into());
        }
        if let Some(si) = source.filter(|&si| si >= p.sources.len()) {
            return Err(format!("source {si} does not exist ({} sources)", p.sources.len()));
        }
        let mut errors = Vec::new();
        let rows: Vec<RowRef> = if keys_in.is_empty() {
            p.rows().into_iter().filter(|r| source.is_none_or(|si| r.source == si)).collect()
        } else {
            let keys = Keys::new(p);
            keys_in
                .iter()
                .filter_map(|k| match keys.find(k, source) {
                    Ok(r) => Some(r),
                    Err(e) => {
                        errors.push(json!({ "key": k, "error": e }));
                        None
                    }
                })
                .collect()
        };
        let kept = if overwrite { 0 } else { ops::copy_targets(p, &rows, from, lang).translated };
        let copied = ops::copy_cells(p, &rows, from, lang, overwrite).len();
        self.dirty |= copied > 0;
        Ok(json!({ "copied": copied, "kept": kept, "errors": errors }))
    }

    pub fn set_row_props(
        &mut self,
        key: &str,
        source: Option<usize>,
        comment: Option<&str>,
        do_not_translate: Option<bool>,
        max_chars: Option<usize>,
    ) -> ToolResult {
        let p = self.project_mut()?;
        let r = Keys::new(p).find(key, source)?;
        let row = p.row_mut(&r).ok_or("row vanished")?;
        if let Some(c) = comment {
            row.set_note(c);
        }
        if let Some(l) = do_not_translate {
            row.set_locked(l);
        }
        if let Some(m) = max_chars {
            row.set_max_chars(m);
        }
        let v = row_json(p, &r, &p.language_ids());
        self.dirty = true;
        Ok(v)
    }

    pub fn add_language(&mut self, id: &str) -> ToolResult {
        let added = self.project_mut()?.add_language(id);
        self.dirty |= added;
        Ok(json!({ "added": added, "name": lang::name_en(id) }))
    }

    /// Adds and scans a source; `dialect` (Markdown only) overrides the detected dialect.
    pub fn add_source(&mut self, file: &Path, original_lang: &str, dialect: Option<&str>) -> ToolResult {
        let markdown_dialect = match dialect {
            None => None,
            Some(d) => Some(Dialect::parse(d).ok_or_else(|| format!("Markdown dialect '{d}' is not supported (gfm, mdbook, commonmark)"))?),
        };
        let p = self.project_mut()?;
        let (i, rep) = ops::add_source_with(p, file, original_lang, ops::AddOptions { markdown_dialect }).map_err(err)?;
        let dialect = p.sources.get(i).and_then(markdown_dialect_of);
        self.dirty = true;
        let mut v = json!({ "source": i, "scan": rep.summary(), "new_rows": rep.new });
        if let Some(d) = dialect {
            v["markdown_dialect"] = json!(d);
        }
        Ok(v)
    }

    /// Reads translations of pictures and binary data again whose linked file changed.
    fn refresh_linked(&mut self) -> Result<Value, String> {
        let p = self.project_mut()?;
        let rep = custom_data::refresh_linked(p);
        let updated: Vec<String> = rep.updated.iter().map(|(r, lang)| format!("{} ({lang})", p.context(r))).collect();
        self.dirty |= !updated.is_empty();
        Ok(json!({ "updated": updated, "missing": rep.missing }))
    }

    pub fn scan(&mut self, sources: Option<&[usize]>) -> ToolResult {
        let linked = self.refresh_linked()?;
        let p = self.project_mut()?;
        let rep = ops::scan_project(p, sources).map_err(err)?;
        self.dirty = true;
        Ok(json!({ "new": rep.new, "changed": rep.changed, "unused": rep.unused, "summary": rep.summary(), "linked_files": linked }))
    }

    pub fn build(&mut self, langs: &[String], sources: Option<&[usize]>) -> ToolResult {
        let linked = self.refresh_linked()?;
        let rep = ops::build_project(self.project()?, langs, sources);
        Ok(json!({ "written": rep.written, "unchanged": rep.unchanged.len(), "errors": rep.errors, "summary": rep.summary(), "linked_files": linked }))
    }

    /// Picture of a row (the original, or the translation in `lang`) with its description.
    pub fn picture(&self, key: &str, source: Option<usize>, lang: Option<&str>) -> Result<(Vec<u8>, &'static str, Value), String> {
        let p = self.project()?;
        let r = Keys::new(p).find(key, source)?;
        let row = p.row(&r).ok_or("row vanished")?;
        let bytes = match (row.data_kind(), lang) {
            (None, _) => return Err(format!("'{key}' is a text row, not a picture")),
            (Some(_), Some(l)) => row.translation_bytes(l).ok_or_else(|| format!("'{key}' has no translation in '{l}'"))?,
            (Some(DataKind::Binary), None) => return Err("the original of binary data is not stored in the project".into()),
            (Some(DataKind::Picture), None) => row.original_bytes().ok_or("the picture has no original data")?,
        };
        let info = PictureInfo::of(&bytes).ok_or_else(|| format!("the data is no supported picture ({})", custom_data::summary(&bytes)))?;
        Ok((bytes, info.format.mime(), row_json(p, &r, &p.language_ids())))
    }

    /// Sets the translation of a picture or binary row from a file, optionally linked to it.
    pub fn load_translation_file(&mut self, key: &str, source: Option<usize>, lang: &str, path: &Path, link: bool) -> ToolResult {
        let p = self.project_mut()?;
        if !p.has_language(lang) {
            return Err(format!("language '{lang}' is not part of the project"));
        }
        let r = Keys::new(p).find(key, source)?;
        custom_data::load_translation_file(p, &r, lang, path, link).map_err(err)?;
        self.dirty = true;
        let p = self.project()?;
        Ok(row_json(p, &r, &[lang.to_string()]))
    }

    pub fn validate(&self, langs: &[String], kinds: &[String]) -> ToolResult {
        let p = self.project()?;
        let mut opts = ValidateOptions { langs: langs.to_vec(), ..Default::default() };
        if !kinds.is_empty() {
            opts.kinds = kinds.iter().map(|k| ValidationKind::from_keyword(k).ok_or_else(|| format!("unknown validation '{k}'"))).collect::<Result<_, _>>()?;
        }
        let mut issues = validate::validate(p, &opts, None);
        if let Some(shots) = self.shots.as_ref().filter(|_| opts.kinds.contains(&ValidationKind::Screenshot)) {
            issues.extend(shots.issues(p, None));
        }
        let excluded = validate::remove_excluded(p, &mut issues);
        Ok(json!({ "count": issues.len(), "excluded": excluded, "issues": issues }))
    }

    pub fn statistics(&self) -> ToolResult {
        let st = stats::statistics(self.project()?, None);
        serde_json::to_value(&st).map_err(err)
    }

    pub fn tm_translate(&mut self, langs: &[String], overwrite: bool, fuzzy: Option<u8>) -> ToolResult {
        self.tm_mut()?;
        let (Some(p), Some(tm)) = (self.project.as_mut(), self.tm.as_ref()) else {
            return Err("no project open".into());
        };
        let rep = tm::translate_project(p, tm, &TranslateOptions { langs: langs.to_vec(), overwrite, fuzzy }, None);
        self.dirty = true;
        Ok(json!({ "exact": rep.exact, "fuzzy": rep.fuzzy, "not_found": rep.not_found }))
    }

    fn ensure_deepl(&mut self) -> Result<(), String> {
        if self.deepl.is_none() {
            let endpoint = susi_core::settings::Settings::load().deepl.endpoint;
            self.deepl = Some(susi_deepl::key::client(&endpoint).map_err(err)?);
        }
        Ok(())
    }

    pub fn deepl_translate(&mut self, i: &DeeplTranslateInput) -> ToolResult {
        let formality = match i.formality.as_deref() {
            Some(f) => susi_deepl::Formality::from_keyword(f).ok_or_else(|| format!("invalid formality '{f}' (default, more, less)"))?,
            None => susi_deepl::Formality::Default,
        };
        let opts = susi_deepl::Options {
            langs: i.langs.clone(),
            overwrite: i.overwrite,
            formality,
            glossary: i.glossary.clone().filter(|g| !g.trim().is_empty()),
            use_comments: i.use_comments.unwrap_or(true),
        };
        let p = self.project()?;
        if let Some(l) = opts.langs.iter().find(|l| !p.has_language(l)) {
            return Err(format!("language '{l}' is not part of the project"));
        }
        let rows = match i.keys.is_empty() {
            true => None,
            false => {
                let keys = Keys::new(p);
                Some(i.keys.iter().map(|k| keys.find(k, i.source)).collect::<Result<Vec<_>, _>>()?)
            }
        };
        let plan = susi_deepl::translate::plan(p, &opts, rows.as_deref());
        if !plan.is_empty() {
            self.ensure_deepl()?;
        }
        let (Some(p), client) = (self.project.as_mut(), self.deepl.as_ref()) else {
            return Err("no project open".into());
        };
        let rep = match client {
            Some(c) if !plan.is_empty() => susi_deepl::translate::translate_plan(p, c, &opts, &plan).map_err(err)?,
            _ => susi_deepl::translate::apply(p, &plan, &susi_deepl::Outcome::default()),
        };
        self.dirty |= rep.translated + rep.best_guess > 0;
        let mut v = serde_json::to_value(&rep).map_err(err)?;
        v["notes"] = json!(rep.notes());
        Ok(v)
    }

    pub fn deepl_usage(&mut self) -> ToolResult {
        self.ensure_deepl()?;
        let c = self.deepl.as_ref().ok_or_else(|| "DeepL unavailable".to_string())?;
        let u = c.usage().map_err(err)?;
        Ok(json!({
            "plan": if c.is_free() { "free" } else { "pro" },
            "character_count": u.character_count,
            "character_limit": u.character_limit,
            "summary": u.summary(c.is_free()),
        }))
    }

    pub fn tm_lookup(&mut self, text: &str, src_lang: &str, tgt_lang: &str, min_score: u8) -> ToolResult {
        let tm = self.tm_mut()?;
        let mut m: Vec<tm::TmMatch> = tm.lookup(src_lang, text, tgt_lang).into_iter().collect();
        if m.is_empty() {
            m = tm.fuzzy(src_lang, text, tgt_lang, min_score, 5);
        }
        Ok(json!({ "matches": m }))
    }

    pub fn tm_save(&mut self, langs: &[String]) -> ToolResult {
        self.tm_mut()?;
        let (Some(p), Some(tm)) = (self.project.as_mut(), self.tm.as_mut()) else {
            return Err("no project open".into());
        };
        let n = tm::save_to_tm(p, tm, langs, &[], true);
        tm.save().map_err(err)?;
        self.dirty = true;
        Ok(json!({ "added": n, "tm_size": tm.len(), "tm_path": tm.path }))
    }

    pub fn export(&self, path: &Path, langs: &[String], statuses: &[String], screenshots: Option<&str>) -> ToolResult {
        let screenshots = match screenshots {
            Some(m) => ScreenshotExport::from_keyword(m).ok_or_else(|| format!("unknown screenshots mode '{m}' (auto|none|link|embed)"))?,
            None => ScreenshotExport::Auto,
        };
        let opts = ExportOptions { langs: langs.to_vec(), statuses: parse_statuses(statuses)?, screenshots, ..Default::default() };
        let files = exchange::export_file(self.project()?, path, &opts, self.shots.as_ref()).map_err(err)?;
        Ok(json!({ "files": files }))
    }

    pub fn import(&mut self, path: &Path, opts: &ImportOptions) -> ToolResult {
        let rep = exchange::import_file(self.project_mut()?, path, opts).map_err(err)?;
        self.dirty |= rep.updated > 0;
        let mut v = serde_json::to_value(&rep).map_err(err)?;
        v["summary"] = json!(rep.summary());
        Ok(v)
    }

    fn workflow(&self) -> Result<Workflow, String> {
        let path = self.project()?.path.clone().ok_or("project has no file name")?;
        Workflow::open_unattended(&path).map_err(err)
    }

    pub fn workflow_status(&self, online: bool) -> ToolResult {
        let wf = self.workflow()?;
        let s = wf.status(self.project()?, StatusOptions { fetch: online, online }).map_err(err)?;
        let mut v = serde_json::to_value(&s).map_err(err)?;
        v["changed"] = json!(s.changed.iter().map(|c| &c.path).collect::<Vec<_>>());
        // Files outside of the project do not matter here and can be many.
        if let Some(o) = v.as_object_mut() {
            o.remove("other_changes");
        }
        v["unsaved_project_changes"] = json!(self.dirty);
        Ok(v)
    }

    pub fn workflow_list(&self) -> ToolResult {
        let wf = self.workflow()?;
        let list: Vec<_> = wf
            .workflows()
            .iter()
            .map(|w| json!({ "id": workflow_id(w), "label": w.label, "description": w.description, "base_branch": w.base_branch, "selected": w.selected }))
            .collect();
        Ok(json!({ "workflows": list }))
    }

    pub fn workflow_select(&self, id: &str) -> ToolResult {
        if id.trim().is_empty() {
            return Err("the id of the workflow is missing – see workflow_list".into());
        }
        let wf = self.workflow()?;
        wf.select_workflow(id.trim()).map_err(err)?;
        self.workflow_status(false)
    }

    pub fn workflow_fetch(&mut self, i: &WorkflowFetchInput) -> ToolResult {
        if self.dirty && !i.discard_changes.unwrap_or(false) {
            return Err("the open project has unsaved changes – call save_project and workflow_save first, or pass discard_changes=true".into());
        }
        let wf = self.workflow()?;
        let opts = FetchOptions { branch: i.branch.clone(), commit: i.commit.clone(), ..Default::default() };
        let r = match i.workflow.as_deref().map(str::trim).filter(|id| !id.is_empty()) {
            Some(id) => wf.fetch_workflow(id, &opts),
            None => wf.fetch(&opts),
        }
        .map_err(err)?;
        let path = self.project()?.path.clone().unwrap_or_default();
        self.load(&path)?;
        Ok(json!({ "fetched": r, "git": wf.take_log() }))
    }

    pub fn workflow_save(&mut self, i: &WorkflowSaveInput) -> ToolResult {
        let wf = self.workflow()?;
        // Before the build: it would write localized files from an outdated project.
        self.check_unchanged()?;
        let mut build_errors = Vec::new();
        if i.build.unwrap_or_else(|| wf.build_before_saving()) {
            let p = self.project()?;
            build_errors = ops::build_project(p, &p.language_ids(), None).errors;
        }
        if self.dirty {
            self.save(None)?;
        }
        let mut opts = wf.save_defaults();
        if let Some(m) = &i.message {
            opts.message.clone_from(m);
        }
        if let Some(p) = &i.prefix {
            opts.prefix.clone_from(p);
        }
        opts.ci_skip = i.ci_skip.unwrap_or(opts.ci_skip);
        opts.branch.clone_from(&i.branch);
        let r = wf.save(self.project()?, &opts).map_err(err)?;
        Ok(json!({ "saved": r, "build_errors": build_errors, "git": wf.take_log() }))
    }

    pub fn workflow_publish(&self, i: &WorkflowPublishInput) -> ToolResult {
        let wf = self.workflow()?;
        let mut opts = wf.publish_defaults();
        if let Some(v) = &i.title {
            opts.title.clone_from(v);
        }
        if let Some(v) = &i.description {
            opts.description.clone_from(v);
        }
        if let Some(v) = &i.reviewers {
            opts.reviewers.clone_from(v);
        }
        if let Some(v) = &i.target {
            opts.target.clone_from(v);
        }
        let r = wf.publish(&opts).map_err(err)?;
        Ok(json!({ "published": r }))
    }

    pub fn fill_pseudo(&mut self, lang: &str) -> ToolResult {
        let p = self.project_mut()?;
        if !p.has_language(lang) {
            pseudo::set_pseudo_language(p, lang, pseudo::PseudoKind::Emulation);
        }
        let n = pseudo::fill_pseudo(p, lang, &pseudo::PseudoOptions::default(), None, false);
        self.dirty = true;
        Ok(json!({ "filled": n }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app.json"), "{\n  \"menu\": { \"open\": \"Open {0}\", \"close\": \"Close\" }\n}").unwrap();
        (dir, PathBuf::new())
    }

    #[test]
    fn translate_via_session() {
        let (dir, _) = fixture();
        let slp_path = dir.path().join("app.slp");
        let mut s = Session::new();
        s.tm_path = Some(dir.path().join("tm.tmx"));
        s.create(&slp_path, &["en".into(), "de".into()]).unwrap();
        s.add_source(&dir.path().join("app.json"), "en", None).unwrap();
        let rows = s.list_rows(&ListRowsInput { status: vec!["untranslated".into()], langs: vec!["de".into()], ..Default::default() }).unwrap();
        assert_eq!(rows["total"], 2);
        assert_eq!(rows["rows"][0]["key"], "app.json/menu.open");
        assert_eq!(rows["rows"][0]["placeholders"][0], "{0}");
        let r = s
            .set_translations(&[
                TranslationInput { key: "menu.open".into(), lang: "de".into(), text: "{0} öffnen".into(), ..Default::default() },
                TranslationInput { key: "nope".into(), lang: "de".into(), text: "x".into(), ..Default::default() },
            ])
            .unwrap();
        assert_eq!(r["updated"], 1);
        assert_eq!(r["errors"].as_array().unwrap().len(), 1);
        assert_eq!(s.get_row("menu.open", None).unwrap()["translations"]["de"]["status"], "auto");
        s.set_status(&["menu.open".into()], None, "de", "complete").unwrap();
        s.save(None).unwrap();
        let built = s.build(&[], None).unwrap();
        assert!(built["errors"].as_array().unwrap().is_empty(), "{built}");
        let de = std::fs::read_to_string(dir.path().join("de").join("app.json")).unwrap();
        assert!(de.contains("{0} öffnen"), "{de}");
        let saved = s.tm_save(&[]).unwrap();
        assert_eq!(saved["added"], 1);
        let e = s.workflow_status(false).unwrap_err();
        assert!(e.contains("not in a git working copy"), "{e}");
    }

    /// A saved project with two rows, and a change of it by another program (like the GUI).
    fn shared_project() -> (tempfile::TempDir, PathBuf, Session) {
        let (dir, _) = fixture();
        let slp_path = dir.path().join("app.slp");
        let mut s = Session::new();
        s.tm_path = Some(dir.path().join("tm.tmx"));
        s.create(&slp_path, &["en".into(), "de".into()]).unwrap();
        s.add_source(&dir.path().join("app.json"), "en", None).unwrap();
        s.save(None).unwrap();
        (dir, slp_path, s)
    }

    fn set(s: &mut Session, key: &str, text: &str) {
        let r = s.set_translations(&[TranslationInput { key: key.into(), lang: "de".into(), text: text.into(), ..Default::default() }]).unwrap();
        assert_eq!(r["updated"], 1, "{r}");
    }

    /// Another program translates `key` and saves the project.
    fn change_elsewhere(slp_path: &Path, key: &str, text: &str) {
        let mut other = Session::new();
        other.open(slp_path).unwrap();
        set(&mut other, key, text);
        other.save(None).unwrap();
    }

    fn german(slp_path: &Path, key: &str) -> Value {
        let mut s = Session::new();
        s.open(slp_path).unwrap();
        s.get_row(key, None).unwrap()["translations"]["de"]["text"].clone()
    }

    /// Changes made by another program since the project was opened are not overwritten.
    #[test]
    fn save_keeps_changes_of_others() {
        let (_dir, slp_path, mut s) = shared_project();
        // Own saves, one after the other.
        set(&mut s, "menu.open", "{0} aufmachen");
        s.save(None).unwrap();
        set(&mut s, "menu.open", "{0} öffnen");
        s.save(None).unwrap();

        change_elsewhere(&slp_path, "menu.close", "Schließen");
        let before = std::fs::read(&slp_path).unwrap();
        set(&mut s, "menu.open", "{0} laden");
        let e = s.save(None).unwrap_err();
        assert!(e.contains("another program") && e.contains("open_project") && e.contains("unsaved changes will be lost"), "{e}");
        assert!(s.dirty, "the changes are still unsaved");
        assert_eq!(std::fs::read(&slp_path).unwrap(), before, "file written all the same");
        assert!(s.save(None).is_err(), "refused only once");

        // Opened again, both changes can be saved.
        s.open(&slp_path).unwrap();
        set(&mut s, "menu.open", "{0} laden");
        s.save(None).unwrap();
        assert_eq!((german(&slp_path, "menu.open"), german(&slp_path, "menu.close")), (json!("{0} laden"), json!("Schließen")));
    }

    /// Saving a project without changes of its own would bring back the old version as well.
    #[test]
    fn save_without_changes_keeps_changes_of_others() {
        let (_dir, slp_path, mut s) = shared_project();
        change_elsewhere(&slp_path, "menu.close", "Schließen");
        let e = s.save(None).unwrap_err();
        assert!(e.contains("open_project") && !e.contains("unsaved"), "{e}");
        assert_eq!(german(&slp_path, "menu.close"), "Schließen");
    }

    /// The path given to `save_project` may name the opened file in another way.
    #[test]
    fn save_recognizes_the_opened_file() {
        let (dir, slp_path, mut s) = shared_project();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        change_elsewhere(&slp_path, "menu.close", "Schließen");
        s.save(Some(&dir.path().join("sub").join("..").join("app.slp"))).unwrap_err();
        assert_eq!(german(&slp_path, "menu.close"), "Schließen");

        // Another file holds nothing of this project that could be lost, and is the project from then on.
        let copy = dir.path().join("copy.slp");
        s.save(Some(&copy)).unwrap();
        set(&mut s, "menu.open", "{0} öffnen");
        s.save(None).unwrap();
        change_elsewhere(&copy, "menu.close", "Zu");
        s.save(None).unwrap_err();
        assert_eq!(german(&slp_path, "menu.close"), "Schließen");
    }

    /// No reason to refuse: the same content written again, or a file that no longer exists.
    #[test]
    fn save_ignores_files_without_changes() {
        let (_dir, slp_path, mut s) = shared_project();
        let bytes = std::fs::read(&slp_path).unwrap();
        std::fs::write(&slp_path, bytes).unwrap();
        s.save(None).unwrap();
        std::fs::remove_file(&slp_path).unwrap();
        s.save(None).unwrap();
        assert!(slp_path.is_file());
    }

    /// The git workflow refuses before it builds localized files from the old version.
    #[test]
    fn workflow_save_keeps_changes_of_others() {
        let (dir, slp_path, mut s) = shared_project();
        let git = std::process::Command::new("git").arg("-C").arg(dir.path()).args(["init", "-q", "-b", "main"]).status().unwrap();
        assert!(git.success());
        std::fs::create_dir(dir.path().join(".susi")).unwrap();
        std::fs::write(dir.path().join(".susi").join("workflow.toml"), "[forge]\nprovider = \"none\"\n").unwrap();
        // The workflows of the configuration.
        let file = dir.path().join(".susi").join("workflow.toml");
        std::fs::write(&file, "[forge]\nprovider = \"none\"\n[git]\ndefault_branch = \"main\"\n[workflows.translations]\ngit.default_branch = \"l10n\"\n")
            .unwrap();
        let list = s.workflow_list().unwrap();
        let of = |i: usize| (list["workflows"][i]["id"].clone(), list["workflows"][i]["base_branch"].clone(), list["workflows"][i]["selected"].clone());
        assert_eq!(of(0), (json!("standard"), json!("main"), json!(false)));
        assert_eq!(of(1), (json!("translations"), json!("l10n"), json!(true)));
        assert!(s.workflow_select("").is_err() && s.workflow_select("typo").unwrap_err().contains("typo"));
        assert_eq!(s.workflow_select("standard").unwrap()["next_workflow"], Value::Null);
        assert_eq!(s.workflow_list().unwrap()["workflows"][0]["selected"], true);

        change_elsewhere(&slp_path, "menu.close", "Schließen");
        let e = s.workflow_save(&WorkflowSaveInput { build: Some(true), ..Default::default() }).unwrap_err();
        assert!(e.contains("another program"), "{e}");
        assert!(!dir.path().join("de").exists(), "built from the old version");
    }

    /// `dialect` overrides the detected Markdown dialect (mdBook in a book) before the first scan.
    #[test]
    fn markdown_dialect() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        std::fs::write(d.join("book.toml"), "[book]\n").unwrap();
        for name in ["a.md", "b.md"] {
            std::fs::write(d.join(name), "{{#include other.md}}\n\nText.\n").unwrap();
        }
        let mut s = Session::new();
        s.create(&d.join("docs.slp"), &["en".into(), "de".into()]).unwrap();
        let a = s.add_source(&d.join("a.md"), "en", None).unwrap();
        assert_eq!((a["markdown_dialect"].as_str(), a["new_rows"].as_u64()), (Some("mdbook"), Some(2)), "{a}");
        let b = s.add_source(&d.join("b.md"), "en", Some("GFM")).unwrap();
        assert_eq!((b["markdown_dialect"].as_str(), b["new_rows"].as_u64()), (Some("gfm"), Some(2)), "{b}");
        // mdBook reads `{{#include …}}` as a directive, not translated as a rule.
        let rows = s.list_rows(&ListRowsInput::default()).unwrap();
        let locked: Vec<(u64, bool)> =
            rows["rows"].as_array().unwrap().iter().map(|r| (r["source"].as_u64().unwrap(), r["do_not_translate"] == true)).collect();
        assert_eq!(locked, [(0, true), (0, false), (1, false), (1, false)]);
        let e = s.add_source(&d.join("b.md"), "en", Some("asciidoc")).unwrap_err();
        assert!(e.contains("'asciidoc' is not supported"), "{e}");
        let info = s.info().unwrap();
        let dialects: Vec<_> = info["sources"].as_array().unwrap().iter().map(|s| s["markdown_dialect"].as_str()).collect();
        assert_eq!(dialects, [Some("mdbook"), Some("gfm")]);

        std::fs::write(d.join("app.json"), r#"{"a":"A"}"#).unwrap();
        let j = s.add_source(&d.join("app.json"), "en", Some("gfm")).unwrap();
        assert!(j.get("markdown_dialect").is_none(), "{j}");
    }
}
