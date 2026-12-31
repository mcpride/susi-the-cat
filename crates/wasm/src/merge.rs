//! The versions of a project with merge conflicts, while the user decides on them.
//!
//! The versions come from git if the extension can ask it, else from the conflict markers in the
//! document (browser, or git without the extension of VS Code).

use std::path::{Path, PathBuf};

use serde::Serialize;
use susi_core::files::{self, Memory};
use susi_core::i18n::{t, trn};
use susi_core::merge::{self, Choice, Conflict, ConflictKind, Decisions, MarkedText, Merge, Reason, Side, Version};
use susi_core::model::display_stamp;
use susi_core::{Project, lang, slp};

use crate::lines::{self, LineEdit};
use crate::session::{Needed, add_file, needed, parse};

#[derive(Debug, Serialize)]
pub struct VersionView {
    pub text: String,
    pub status: Option<String>,
    pub date: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictView {
    pub id: String,
    /// What is in conflict, for example the translation into a language.
    pub title: String,
    /// Source and context of the row.
    pub place: String,
    pub original: Option<String>,
    pub base: Option<VersionView>,
    pub ours: Option<VersionView>,
    pub theirs: Option<VersionView>,
    pub suggested: Side,
    /// Why, empty without a reason.
    pub reason: String,
    pub choice: Option<Choice>,
    pub open: bool,
    pub editable: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeView {
    /// Names of the two sides in git.
    pub labels: [String; 2],
    pub summary: String,
    /// What limits the merge, for example a missing common version.
    pub notes: Vec<String>,
    /// Number of conflicts without a decision or a reason for the suggestion.
    pub open: usize,
    pub conflicts: Vec<ConflictView>,
}

/// Result of comparing with the source files.
#[derive(Debug, Default, Serialize)]
pub struct SourceCheck {
    pub missing: Vec<Needed>,
    pub errors: Vec<String>,
}

/// The versions of a file in conflict in the index of git (stages 1 to 3).
#[derive(Debug, Default)]
pub struct Stages {
    pub base: Option<String>,
    pub ours: String,
    pub theirs: String,
}

pub struct MergeSession {
    base: Option<Project>,
    ours: Project,
    theirs: Project,
    labels: [String; 2],
    decisions: Decisions,
    merge: Merge,
    memory: Memory,
}

impl MergeSession {
    /// `text`: the document with conflict markers.
    pub fn open(path: &str, text: &str, stages: Option<Stages>) -> Result<Self, String> {
        let path = PathBuf::from(path);
        let marked = merge::split_conflicts(text);
        let labels = marked.as_ref().map(|m| m.labels.clone()).unwrap_or_default();
        let (base, ours, theirs) = versions(&path, marked.as_ref(), stages)?;
        let mut session = Self { base, ours, theirs, labels, decisions: Decisions::default(), merge: Merge::default(), memory: Memory::default() };
        session.run();
        Ok(session)
    }

    fn run(&mut self) {
        self.merge = merge::merge(self.base.as_ref(), &self.ours, &self.theirs, &self.decisions);
    }

    /// Decides on a conflict, or takes the decision back.
    pub fn choose(&mut self, id: &str, choice: Option<Choice>) {
        match choice {
            Some(c) => self.decisions.choices.insert(id.to_string(), c),
            None => self.decisions.choices.remove(id),
        };
        self.run();
    }

    /// Takes one side for all conflicts; `None`: back to the suggestions.
    pub fn choose_all(&mut self, side: Option<Side>) {
        let ids = self.merge.conflicts.iter().map(|c| c.id.clone());
        self.decisions.choices = side.map(|s| ids.map(|id| (id, Choice::Side(s))).collect()).unwrap_or_default();
        self.run();
    }

    pub fn clear_files(&mut self) {
        self.memory = Memory::default();
    }

    pub fn add_file(&mut self, path: &str, bytes: Option<Vec<u8>>, modified: f64) {
        add_file(&mut self.memory, path, bytes, modified);
    }

    pub fn add_folder(&mut self, path: &str, entries: Option<Vec<(String, bool)>>) {
        self.memory.add_dir(Path::new(path), entries);
    }

    /// Suggests the original texts that are in the source files.
    pub fn check_sources(&mut self) -> SourceCheck {
        // Without the last answers, so that it can be repeated.
        self.decisions.sources.clear();
        self.run();
        let (sources, errors) = files::with_memory(&mut self.memory, || merge::check_sources(&self.merge));
        let missing = needed(&self.memory);
        if !missing.is_empty() {
            return SourceCheck { missing, ..Default::default() };
        }
        self.decisions.sources = sources;
        self.run();
        SourceCheck { missing, errors }
    }

    pub fn view(&self) -> MergeView {
        let n = self.merge.conflicts.len();
        let taken = trn(self.merge.taken, "{n} change taken over automatically", "{n} changes taken over automatically");
        let mut notes = Vec::new();
        if self.base.is_none() {
            notes.push(t("The common version of both sides is unknown. Everything that only one side has is kept.").to_string());
        }
        MergeView {
            labels: self.labels.clone(),
            summary: format!("{}, {taken}", trn(n, "{n} conflict", "{n} conflicts")),
            notes,
            open: self.merge.conflicts.iter().filter(|c| c.is_open()).count(),
            conflicts: self.merge.conflicts.iter().map(conflict_view).collect(),
        }
    }

    /// The lines of the document to replace by the merged project.
    pub fn result(&self, document: &str) -> Option<LineEdit> {
        let merged = slp::to_bytes(&self.merge.project);
        let merged = String::from_utf8_lossy(&merged);
        lines::diff(&lines::split(document), &lines::split(merged.strip_prefix('\u{feff}').unwrap_or(&merged)))
    }
}

type Versions = (Option<Project>, Project, Project);

/// The best versions that can be read. The common version of git can have conflicts itself, if the
/// branches were merged crosswise before. Then the text with the markers says more than git: what
/// only one side has removed is already gone there.
fn versions(path: &Path, marked: Option<&MarkedText>, stages: Option<Stages>) -> Result<Versions, String> {
    let read = |text: &str| parse(path, text);
    let git = stages.map(|s| Ok::<_, String>((s.base.and_then(|b| read(&b).ok()), read(&s.ours)?, read(&s.theirs)?)));
    if let Some(Ok(v @ (Some(_), ..))) = git {
        return Ok(v);
    }
    let markers = marked.map(|m| Ok::<_, String>((m.base.as_ref().and_then(|b| read(b).ok()), read(&m.ours)?, read(&m.theirs)?)));
    match (markers, git) {
        (Some(Ok(v)), _) | (_, Some(Ok(v))) => Ok(v),
        (Some(Err(e)), _) | (_, Some(Err(e))) => Err(e),
        (None, None) => Err(t("The project has no merge conflicts.").to_string()),
    }
}

fn conflict_view(c: &Conflict) -> ConflictView {
    let mut title = match c.kind {
        ConflictKind::Translation => t("Translation"),
        ConflictKind::Status => t("Translation status"),
        ConflictKind::TranslationComment => t("Translation comment"),
        ConflictKind::Original => t("Original"),
        ConflictKind::RowComment => t("Row comment"),
        ConflictKind::Row => t("Row changed and removed"),
        ConflictKind::Node => t("Group of rows changed and removed"),
        ConflictKind::Source => t("Source changed and removed"),
        ConflictKind::Language => t("Language changed and removed"),
        ConflictKind::Attribute | ConflictKind::Element => t("Property"),
    }
    .to_string();
    if let Some(detail) = c.lang.as_deref().map(lang::label).or_else(|| c.field.clone()) {
        title = format!("{title}: {detail}");
    }
    let place: Vec<&str> = [c.source.as_str(), c.context.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
    ConflictView {
        id: c.id.clone(),
        title,
        place: place.join(" › "),
        original: c.original.clone(),
        base: c.base.as_ref().map(version_view),
        ours: c.ours.as_ref().map(version_view),
        theirs: c.theirs.as_ref().map(version_view),
        suggested: c.suggested,
        reason: match c.reason {
            Reason::None => "",
            Reason::Newer => t("newer"),
            Reason::Original => t("made for the original text that is kept"),
            Reason::SourceFile => t("matches the source file"),
            Reason::Kept => t("nothing is lost"),
            Reason::Status => t("higher status"),
        }
        .to_string(),
        choice: c.choice.clone(),
        open: c.is_open(),
        editable: c.editable,
    }
}

fn version_view(v: &Version) -> VersionView {
    VersionView {
        text: v.text.clone(),
        status: v.status.map(|s| s.label().to_string()),
        date: if v.date.is_empty() { String::new() } else { display_stamp(&v.date) },
    }
}
