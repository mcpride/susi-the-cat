//! A project whose text belongs to a VS Code document.
//!
//! Every change of the project returns the lines to replace in the document ([`Change`]). If the
//! document changes in another way (undo, git, an agent), [`Session::sync`] reads it again.
//!
//! Rows are addressed by ids made of their position (`source:item.item`). They are valid until the
//! project is read again or scanned, which raises the [`Session::info`] revision.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use susi_core::custom_data::{self, DataKind, PictureInfo};
use susi_core::files::{self, Memory, MemoryFile, Missing};
use susi_core::filter::RowFilter;
use susi_core::i18n::{t, trn};
use susi_core::keys::RowKeys;
use susi_core::model::display_stamp;
use susi_core::ops::{self, BuildReport};
use susi_core::sort::SheetSort;
use susi_core::validate::{self, Severity, ValidateOptions, ValidationKind};
use susi_core::{Item, Node, NodeRef, Project, Row, RowRef, RowStatus, TranslationStatus, lang, sds, slp, stats, tf};

use crate::lines::{self, LineEdit};

/// Longest text shown in a cell of the sheet; the editor shows all of it.
const CELL_CHARS: usize = 400;
/// Largest picture shown in the editor.
const PICTURE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct LangInfo {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub revision: u32,
    pub rows: usize,
    pub languages: Vec<LangInfo>,
    pub statuses: Vec<&'static str>,
    pub row_statuses: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub struct TreeNode {
    pub label: String,
    pub count: usize,
    pub node: NodeRef,
    pub children: Vec<TreeNode>,
}

/// Rows shown in the sheet. Without a list of statuses all of them are shown.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct View {
    pub lang: String,
    pub text: String,
    pub case_sensitive: bool,
    pub statuses: Option<Vec<u32>>,
    pub row_statuses: Option<Vec<u32>>,
    pub node: Option<NodeRef>,
    pub only_marked: bool,
    pub only_locked: bool,
    pub show_excluded: bool,
    pub sort: Option<SheetSort>,
}

#[derive(Debug, Serialize)]
pub struct ViewInfo {
    pub revision: u32,
    pub rows: usize,
    pub total: usize,
    /// Translated cells of the language in the whole project, in percent.
    pub percent: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowView {
    pub id: String,
    pub context: String,
    pub status: u32,
    pub row_status: u32,
    pub original: String,
    pub text: String,
    /// The text can be edited in the sheet: one line and not shortened.
    pub inline: bool,
    pub date: String,
    pub note: String,
    pub locked: bool,
    pub excluded: bool,
    pub marked: bool,
    pub data: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub id: String,
    pub context: String,
    pub source: String,
    pub original_lang: String,
    pub lang: String,
    pub lang_label: String,
    pub original: String,
    pub text: String,
    pub note: String,
    pub comment: String,
    pub status: u32,
    pub has_translation: bool,
    pub editable: bool,
    pub locked: bool,
    pub max_chars: usize,
    /// Pictures and binary data: description and data URL of original and translation.
    pub data: Option<[DataView; 2]>,
}

#[derive(Debug, Default, Serialize)]
pub struct DataView {
    pub summary: String,
    pub url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Edit {
    Text {
        row: String,
        lang: String,
        text: String,
    },
    Note {
        row: String,
        text: String,
    },
    Comment {
        row: String,
        lang: String,
        text: String,
    },
    Status {
        rows: Vec<String>,
        lang: String,
        status: u32,
    },
    /// Copies the original (`from` = `null`) or the translations of a language.
    Copy {
        rows: Vec<String>,
        lang: String,
        from: Option<String>,
    },
    Clear {
        rows: Vec<String>,
        lang: String,
    },
    /// "Do not translate" of all rows, switched to the opposite of the first one.
    ToggleLocked {
        rows: Vec<String>,
    },
}

/// Result of a change.
#[derive(Debug, Default, Serialize)]
pub struct Change {
    pub edit: Option<LineEdit>,
    pub message: Option<String>,
    pub warning: bool,
}

/// A file or folder to load before an operation can be repeated.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Needed {
    pub path: String,
    pub folder: bool,
}

/// Result of an operation on files: either something is `missing`, or it is done.
#[derive(Debug, Default, Serialize)]
pub struct Outcome {
    pub missing: Vec<Needed>,
    pub edit: Option<LineEdit>,
    pub summary: String,
    pub errors: Vec<String>,
    /// Paths of the files a build has to write.
    pub files: Vec<String>,
    /// Written files, as log lines.
    pub log: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct IssueView {
    /// See [`Session::key_of`]: results stay in the list while the project changes.
    pub key: String,
    pub context: String,
    pub lang: String,
    pub error: bool,
    pub check: String,
    pub message: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Validation {
    pub missing: Vec<Needed>,
    pub summary: String,
    pub issues: Vec<IssueView>,
}

#[derive(Debug, Serialize)]
pub struct Statistics {
    pub summary: String,
    pub languages: Vec<LangStatistics>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LangStatistics {
    pub label: String,
    pub percent: f64,
    pub status: [usize; 6],
    pub open_words: usize,
}

#[derive(Debug, Serialize)]
pub struct CommentView {
    pub key: String,
    pub context: String,
    pub original: String,
    pub comment: String,
}

pub struct Session {
    project: Project,
    /// Lines of the document that correspond to the project.
    lines: Vec<String>,
    revision: u32,
    view: View,
    rows: Vec<RowRef>,
    memory: Memory,
    built: BTreeMap<PathBuf, Vec<u8>>,
    report: BuildReport,
    /// Missing linked files of the last build, as messages.
    unlinked: Vec<String>,
}

fn row_id(r: &RowRef) -> String {
    let path: Vec<String> = r.path.iter().map(usize::to_string).collect();
    format!("{}:{}", r.source, path.join("."))
}

fn row_ref(id: &str) -> Option<RowRef> {
    let (source, path) = id.split_once(':')?;
    let path = path.split('.').map(str::parse).collect::<Result<Vec<usize>, _>>().ok()?;
    Some(RowRef { source: source.parse().ok()?, path })
}

/// Path as in a VS Code URI.
fn uri_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn shorten(s: &str) -> String {
    match s.char_indices().nth(CELL_CHARS) {
        Some((i, _)) => format!("{}…", s.get(..i).unwrap_or_default()),
        None => s.to_string(),
    }
}

fn parse(path: &Path, text: &str) -> Result<Project, String> {
    let mut p = slp::parse(text.as_bytes()).map_err(|e| e.to_string())?;
    p.path = Some(path.to_path_buf());
    Ok(p)
}

impl Session {
    pub fn open(path: &str, text: &str) -> Result<Self, String> {
        let project = parse(Path::new(path), text)?;
        let mut s = Self {
            project,
            lines: lines::split(text.strip_prefix('\u{feff}').unwrap_or(text)),
            revision: 1,
            view: View::default(),
            rows: Vec::new(),
            memory: Memory::default(),
            built: BTreeMap::new(),
            report: BuildReport::default(),
            unlinked: Vec::new(),
        };
        s.refresh_view();
        Ok(s)
    }

    pub fn sync(&mut self, text: &str) -> Result<bool, String> {
        let new = lines::split(text.strip_prefix('\u{feff}').unwrap_or(text));
        if new == self.lines {
            return Ok(false);
        }
        self.project = parse(&self.project.path.clone().unwrap_or_default(), text)?;
        self.lines = new;
        self.structure_changed();
        Ok(true)
    }

    /// Row ids of before are no longer valid.
    fn structure_changed(&mut self) {
        self.revision += 1;
        if self.view.node.as_ref().is_some_and(|n| self.project.items_at(n).is_none()) {
            self.view.node = None;
        }
        self.refresh_view();
    }

    /// Writes the project and returns the lines that changed.
    fn commit(&mut self) -> Option<LineEdit> {
        let bytes = slp::to_bytes(&self.project);
        let text = String::from_utf8_lossy(&bytes);
        let new = lines::split(text.strip_prefix('\u{feff}').unwrap_or(&text));
        let edit = lines::diff(&self.lines, &new);
        self.lines = new;
        edit
    }

    pub fn info(&self) -> Info {
        Info {
            revision: self.revision,
            rows: self.project.rows().len(),
            languages: self.project.language_ids().into_iter().map(|id| LangInfo { label: lang::label(&id), id }).collect(),
            statuses: TranslationStatus::ALL.into_iter().map(TranslationStatus::label).collect(),
            row_statuses: RowStatus::ALL.into_iter().map(RowStatus::label).collect(),
        }
    }

    pub fn tree(&self) -> Vec<TreeNode> {
        fn children(p: &Project, items: &[Item], parent: &NodeRef) -> Vec<TreeNode> {
            let nodes = items.iter().enumerate().filter_map(|(i, item)| match item {
                Item::Node(n) => Some((i, n)),
                _ => None,
            });
            nodes.map(|(i, n)| node(p, parent, i, n)).collect()
        }
        fn node(p: &Project, parent: &NodeRef, i: usize, n: &Node) -> TreeNode {
            let mut path = parent.path.clone();
            path.push(i);
            let node = NodeRef { source: parent.source, path };
            TreeNode { label: n.name().to_string(), count: p.rows_in(&node).len(), children: children(p, &n.items, &node), node }
        }
        let sources = self.project.sources.iter().enumerate().map(|(i, s)| {
            let node = NodeRef { source: i, path: Vec::new() };
            TreeNode { label: s.name().to_string(), count: s.row_count(), children: children(&self.project, &s.items, &node), node }
        });
        sources.collect()
    }

    pub fn set_view(&mut self, view: View) -> ViewInfo {
        self.view = view;
        self.refresh_view();
        self.view_info()
    }

    /// The view as it is: after an edit, the rows stay although the filter may no longer match.
    pub fn view_info(&self) -> ViewInfo {
        let p = &self.project;
        let langs = stats::statistics(p, None).languages;
        ViewInfo {
            revision: self.revision,
            rows: self.rows.len(),
            total: p.rows().len(),
            percent: langs.iter().find(|l| l.lang == self.view.lang).map_or(0.0, stats::LangStats::percent),
        }
    }

    fn refresh_view(&mut self) {
        let v = &self.view;
        let filter = RowFilter {
            text: v.text.clone(),
            case_sensitive: v.case_sensitive,
            langs: if v.lang.is_empty() { Vec::new() } else { vec![v.lang.clone()] },
            statuses: v.statuses.iter().flatten().filter_map(|i| TranslationStatus::from_index(*i)).collect(),
            row_statuses: v.row_statuses.iter().flatten().filter_map(|i| RowStatus::from_index(*i)).collect(),
            node: v.node.clone(),
            marked: v.only_marked.then_some(true),
            locked: v.only_locked.then_some(true),
            include_excluded: v.show_excluded,
            ..Default::default()
        };
        // The filter of the core takes an empty list for no restriction.
        let none = [&v.statuses, &v.row_statuses].into_iter().any(|l| l.as_ref().is_some_and(Vec::is_empty));
        self.rows = if none { Vec::new() } else { filter.apply(&self.project) };
        if let Some(sort) = v.sort {
            sort.apply(&self.project, &mut self.rows, Some(&v.lang));
        }
    }

    pub fn rows(&self, offset: usize, count: usize) -> Vec<RowView> {
        self.rows.iter().skip(offset).take(count).filter_map(|r| self.project.row(r).map(|row| self.row_view(r, row))).collect()
    }

    fn row_view(&self, r: &RowRef, row: &Row) -> RowView {
        let lang = &self.view.lang;
        let data = row.is_data_or_raw();
        let (original, text) = if row.is_data() {
            let translation = row.translation_bytes(lang).map(|b| custom_data::summary(&b)).unwrap_or_default();
            (row.original_bytes().map(|b| custom_data::summary(&b)).unwrap_or_default(), translation)
        } else {
            (row.original().to_string(), row.text(lang).unwrap_or_default().to_string())
        };
        RowView {
            id: row_id(r),
            context: self.project.context(r),
            status: row.tstatus(lang).index(),
            row_status: row.status().as_index(),
            inline: !data && !text.contains(['\n', '\r']) && !row.original().contains(['\n', '\r']) && text.chars().nth(CELL_CHARS).is_none(),
            original: shorten(&original),
            text: shorten(&text),
            date: row.translation_date(lang).map(display_stamp).unwrap_or_default(),
            note: shorten(row.note()),
            locked: row.locked() || lang == self.project.original_lang(r),
            excluded: row.excluded(),
            marked: row.marked(),
            data,
        }
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        let r = row_ref(id)?;
        self.rows.iter().position(|x| *x == r)
    }

    pub fn row_range(&self, from: usize, to: usize) -> Vec<String> {
        let (from, to) = (from.min(to), from.max(to));
        self.rows.iter().skip(from).take(to - from + 1).map(row_id).collect()
    }

    pub fn key_of(&self, id: &str) -> Option<String> {
        let r = row_ref(id)?;
        self.project.row(&r)?;
        Some(self.key(&r))
    }

    fn key(&self, r: &RowRef) -> String {
        serde_json::json!([r.source, self.project.context(r)]).to_string()
    }

    pub fn find_key(&self, key: &str) -> Option<String> {
        let (source, context): (usize, String) = serde_json::from_str(key).ok()?;
        RowKeys::new(&self.project).candidates(&context, Some(source)).0.first().map(row_id)
    }

    fn row_of(&self, id: &str) -> Result<(RowRef, &Row), String> {
        let not_found = || susi_core::Error::NotFound(t("row").into()).to_string();
        let r = row_ref(id).ok_or_else(not_found)?;
        let row = self.project.row(&r).ok_or_else(not_found)?;
        Ok((r, row))
    }

    pub fn detail(&self, id: &str, lang: &str) -> Result<Detail, String> {
        let (r, row) = self.row_of(id)?;
        let tr = row.translation(lang);
        let data = row.is_data().then(|| {
            let view = |bytes: Option<Vec<u8>>| bytes.map(|b| data_view(row, &b)).unwrap_or_default();
            [view(row.original_bytes()), view(row.translation_bytes(lang))]
        });
        let raw = row.is_data_or_raw();
        let original_lang = self.project.original_lang(&r).to_string();
        Ok(Detail {
            id: id.to_string(),
            context: self.project.context(&r),
            source: self.project.sources.get(r.source).map(|s| s.name().to_string()).unwrap_or_default(),
            lang: lang.to_string(),
            lang_label: lang::label(lang),
            original: if raw { String::new() } else { row.original().to_string() },
            text: if raw { String::new() } else { tr.map(|t| t.text.clone()).unwrap_or_default() },
            note: row.note().to_string(),
            comment: tr.map(|t| t.comment().to_string()).unwrap_or_default(),
            status: row.tstatus(lang).index(),
            has_translation: tr.is_some(),
            editable: !raw && !row.locked() && original_lang != lang,
            original_lang,
            locked: row.locked(),
            max_chars: row.max_chars(),
            data,
        })
    }

    /// `revision`: of the row ids in `edit`; an edit of rows that may have moved is refused.
    pub fn edit(&mut self, revision: u32, edit: Edit) -> Result<Change, String> {
        if revision != self.revision {
            return Err(t("The project has changed in the meantime. Please try again.").to_string());
        }
        let (message, warning) = self.apply(edit)?;
        Ok(Change { edit: self.commit(), message, warning })
    }

    fn apply(&mut self, edit: Edit) -> Result<(Option<String>, bool), String> {
        match edit {
            Edit::Text { row, lang, text } => {
                let (r, data) = self.row_of(&row)?;
                if data.locked() {
                    return Err(tf!("Row \"{row}\" is marked as \"Do not translate\"", row = data.id()));
                }
                if data.is_data_or_raw() || self.project.original_lang(&r) == lang {
                    return Err(t("The cell cannot be translated").to_string());
                }
                ops::edit_translation(&mut self.project, &r, &lang, &text);
                Ok((None, false))
            }
            Edit::Note { row, text } => {
                let (r, _) = self.row_of(&row)?;
                if let Some(row) = self.project.row_mut(&r) {
                    row.set_note(&text);
                }
                Ok((None, false))
            }
            Edit::Comment { row, lang, text } => {
                let (r, _) = self.row_of(&row)?;
                if let Some(tr) = self.project.row_mut(&r).and_then(|row| row.translation_mut(&lang)) {
                    tr.set_comment(&text);
                }
                Ok((None, false))
            }
            Edit::Status { rows, lang, status } => {
                let status = TranslationStatus::from_index(status).ok_or("unknown status")?;
                let refs = self.refs(&rows);
                let set = |p: &mut Project, r: &RowRef| p.row_mut(r).is_some_and(|row| row.set_tstatus(&lang, status));
                let n = refs.iter().filter(|r| set(&mut self.project, r)).count();
                if n == 0 {
                    return Ok((Some(t("The cell contains no translation; the status cannot be set").to_string()), true));
                }
                let count = trn(n, "{n} translation", "{n} translations");
                Ok(((n > 1).then(|| tf!("Status \"{status}\" set for {count} ({lang})", status = status.label(), count = count, lang = lang)), false))
            }
            Edit::Copy { rows, lang, from } => {
                let refs = self.refs(&rows);
                let done = ops::copy_cells(&mut self.project, &refs, from.as_deref(), &lang, true).len();
                if done == 0 {
                    return Ok((Some(tf!("Nothing to copy in the column {lang}", lang = lang)), true));
                }
                let count = trn(done, "{n} cell", "{n} cells");
                let message = match from {
                    None => tf!("Original copied into {count} ({lang})", count = count, lang = lang),
                    Some(from) => tf!("Translations of {from} copied into {count} ({lang})", from = from, count = count, lang = lang),
                };
                Ok(((done > 1).then_some(message), false))
            }
            Edit::Clear { rows, lang } => {
                let refs = self.refs(&rows);
                let done = ops::clear_translations(&mut self.project, &refs, &lang).len();
                let message = tf!("{count} deleted ({lang})", count = trn(done, "{n} translation", "{n} translations"), lang = lang);
                Ok(((done > 1).then_some(message), false))
            }
            Edit::ToggleLocked { rows } => {
                let refs = self.refs(&rows);
                let Some(on) = refs.first().and_then(|r| self.project.row(r)).map(|r| !r.locked()) else {
                    return Ok((Some(t("No row selected").to_string()), true));
                };
                for r in &refs {
                    if let Some(row) = self.project.row_mut(r) {
                        row.set_locked(on);
                    }
                }
                Ok(((refs.len() > 1).then(|| trn(refs.len(), "{n} row changed", "{n} rows changed")), false))
            }
        }
    }

    fn refs(&self, ids: &[String]) -> Vec<RowRef> {
        ids.iter().filter_map(|id| row_ref(id)).filter(|r| self.project.row(r).is_some()).collect()
    }

    pub fn touch(&mut self) -> Change {
        self.project.touch();
        Change { edit: self.commit(), ..Default::default() }
    }

    pub fn statistics(&self) -> Statistics {
        let s = stats::statistics(&self.project, None);
        let summary = tf!(
            "{rows} rows, {words} words, {chars} characters, {locked} \"Do not translate\"",
            rows = s.rows,
            words = s.words,
            chars = s.characters,
            locked = s.locked
        );
        let languages = s
            .languages
            .iter()
            .map(|l| LangStatistics {
                label: lang::label(&l.lang),
                percent: l.percent(),
                status: l.status,
                open_words: l.words.first().copied().unwrap_or_default(),
            })
            .collect();
        Statistics { summary, languages }
    }

    /// Commented rows of the view.
    pub fn comments(&self, lang: &str) -> Vec<CommentView> {
        let rows = self.rows.iter().filter_map(|r| self.project.row(r).map(|row| (r, row)));
        rows.filter_map(|(r, row)| {
            let comment = row.translation(lang).map(|t| t.comment()).unwrap_or_default();
            let comment = match (row.note().is_empty(), comment.is_empty()) {
                (true, true) => return None,
                (false, true) => row.note().to_string(),
                (true, false) => format!("{lang}: {comment}"),
                (false, false) => format!("{} | {lang}: {comment}", row.note()),
            };
            Some(CommentView { key: self.key(r), context: self.project.context(r), original: shorten(row.original()), comment: shorten(&comment) })
        })
        .collect()
    }

    pub fn clear_files(&mut self) {
        self.memory = Memory::default();
    }

    /// `modified` in milliseconds since 1970; 0 if the file system does not know it.
    pub fn add_file(&mut self, path: &str, bytes: Option<Vec<u8>>, modified: f64) {
        let modified = (modified >= 1.0).then(|| Duration::try_from_secs_f64(modified / 1000.0).ok()).flatten().map(|d| UNIX_EPOCH + d);
        self.memory.add_file(Path::new(path), bytes.map(|bytes| MemoryFile { bytes, modified }));
    }

    pub fn add_folder(&mut self, path: &str, entries: Option<Vec<(String, bool)>>) {
        self.memory.add_dir(Path::new(path), entries);
    }

    /// Runs `f` on a copy of the project and the loaded files. The copy is lost if files are missing.
    fn run<R>(&mut self, f: impl FnOnce(&mut Project) -> R) -> Result<(Project, R), Vec<Needed>> {
        let mut p = self.project.clone();
        let result = files::with_memory(&mut self.memory, || f(&mut p));
        let missing: Vec<Needed> = self
            .memory
            .missing()
            .map(|m| match m {
                Missing::File(p) => Needed { path: uri_path(p), folder: false },
                Missing::Dir(p) => Needed { path: uri_path(p), folder: true },
            })
            .collect();
        if missing.is_empty() { Ok((p, result)) } else { Err(missing) }
    }

    pub fn scan(&mut self, sources: Option<&[usize]>) -> Outcome {
        let run = self.run(|p| {
            let linked = refresh_linked(p);
            (linked, ops::scan_project(p, sources))
        });
        let (p, (mut errors, report)) = match run {
            Ok(done) => done,
            Err(missing) => return Outcome { missing, ..Default::default() },
        };
        self.project = p;
        let summary = match report {
            Ok(rep) => {
                errors.extend(rep.errors.iter().cloned());
                tf!("Scan: {summary}", summary = rep.summary())
            }
            Err(e) => {
                errors.push(e.to_string());
                tf!("Scan failed: {error}", error = e)
            }
        };
        self.structure_changed();
        Outcome { edit: self.commit(), summary, errors, ..Default::default() }
    }

    pub fn build(&mut self, sources: Option<&[usize]>) -> Outcome {
        let run = self.run(|p| {
            let linked = refresh_linked(p);
            (linked, ops::build_project(p, &p.language_ids(), sources))
        });
        let (p, (unlinked, report)) = match run {
            Ok(done) => done,
            Err(missing) => return Outcome { missing, ..Default::default() },
        };
        self.project = p;
        self.built = self.memory.take_written();
        self.report = report;
        self.unlinked = unlinked;
        Outcome { edit: self.commit(), files: self.built.keys().map(|p| uri_path(p)).collect(), ..Default::default() }
    }

    pub fn built_file(&self, path: &str) -> Option<&[u8]> {
        self.built.get(&ops::normalize(Path::new(path))).map(Vec::as_slice)
    }

    pub fn finish_build(&mut self, failed: &[(String, String)]) -> Outcome {
        self.built.clear();
        let mut rep = std::mem::take(&mut self.report);
        for (path, message) in failed {
            let file = ops::normalize(Path::new(path));
            rep.written.retain(|w| ops::normalize(w) != file);
            rep.errors.push(format!("{path}: {message}"));
        }
        let log = rep.written.iter().map(|f| tf!("Written: {path}", path = uri_path(f))).collect();
        let summary = tf!("Build: {summary}", summary = rep.summary());
        let mut errors = std::mem::take(&mut self.unlinked);
        errors.extend(rep.errors);
        Outcome { summary, log, errors, ..Default::default() }
    }

    /// `missing`: also report cells without a translation.
    pub fn validate(&mut self, missing: bool) -> Validation {
        let mut opts = ValidateOptions::default();
        if missing {
            opts.kinds = ValidationKind::ALL.to_vec();
        }
        let run = self.run(|p| {
            // The exclusions are read each time: Susi or Sisulizer may have changed them.
            let desktop = p.path.as_deref().map(sds::path);
            p.desktop = desktop.and_then(|f| sds::Desktop::load(&f).ok()).unwrap_or_default();
            let mut issues = validate::validate(p, &opts, None);
            let excluded = validate::remove_excluded(p, &mut issues);
            (issues, excluded)
        });
        let (issues, excluded) = match run {
            Ok((_, done)) => done,
            Err(missing) => return Validation { missing, ..Default::default() },
        };
        let errors = issues.iter().filter(|i| i.severity == Severity::Error).count();
        let mut summary = tf!(
            "Validation: {errors}, {warnings}",
            errors = trn(errors, "{n} error", "{n} errors"),
            warnings = trn(issues.len() - errors, "{n} warning", "{n} warnings")
        );
        if excluded > 0 {
            summary = format!("{summary} ({})", trn(excluded, "{n} excluded", "{n} excluded"));
        }
        let view = |i: &validate::Issue| IssueView {
            key: self.key(&i.row),
            context: i.context.clone(),
            lang: i.lang.clone(),
            error: i.severity == Severity::Error,
            check: i.kind.label().to_string(),
            message: i.message.clone(),
        };
        Validation { missing: Vec::new(), summary, issues: issues.iter().map(view).collect() }
    }
}

/// Reads changed linked files again; returns the ones that do not exist, as messages.
fn refresh_linked(p: &mut Project) -> Vec<String> {
    let rep = custom_data::refresh_linked(p);
    rep.missing.iter().map(|f| tf!("Linked file {file} not found.", file = uri_path(f))).collect()
}

fn data_view(row: &Row, bytes: &[u8]) -> DataView {
    let picture = PictureInfo::of(bytes).filter(|_| row.data_kind() == Some(DataKind::Picture) && bytes.len() <= PICTURE_BYTES);
    let url = picture.map(|i| format!("data:{};base64,{}", i.format.mime(), base64::engine::general_purpose::STANDARD.encode(bytes)));
    DataView { summary: custom_data::summary(bytes), url }
}
