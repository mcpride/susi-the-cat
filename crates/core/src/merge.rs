//! Three-way merge of projects: resolves the merge conflicts of git by rows and cells, not by lines.
//!
//! git compares lines, so it reports a conflict as soon as two branches have saved the project
//! (`date` of the document) or translated neighbouring cells. [`merge`] compares the projects
//! instead: what only one side has changed is taken over, timestamps are computed, and only what
//! both sides have changed differently remains as a [`Conflict`]. Every conflict has a suggestion.
//! The caller collects [`Decisions`] and merges again until it likes the result.
//!
//! [`check_sources`] scans the source files on a copy of the result to find out which of two
//! original texts is the current one. [`split_conflicts`] restores the versions from the conflict
//! markers in the text if git cannot be asked for them.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::formats::ScannedString;
use crate::model::{Item, Language, Node, NodeRef, Project, Row, Source, SourceKind, Translation, now_stamp};
use crate::status::{RowStatus, TranslationStatus};
use crate::xml::{Attrs, Element};
use crate::{custom_data, files, ops, slp};

/// The two versions of a merge, in the words of git: `Ours` is the checked out branch (in a rebase
/// the branch rebased onto), `Theirs` the one merged into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Ours,
    Theirs,
}

impl Side {
    const BOTH: [Side; 2] = [Side::Ours, Side::Theirs];

    fn other(self) -> Self {
        match self {
            Side::Ours => Side::Theirs,
            Side::Theirs => Side::Ours,
        }
    }

    fn of<T>(self, ours: T, theirs: T) -> T {
        match self {
            Side::Ours => ours,
            Side::Theirs => theirs,
        }
    }
}

/// How a conflict is resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Choice {
    Side(Side),
    /// Another text, if the conflict is [`Conflict::editable`].
    Text(String),
}

/// What the user and the source files say about the conflicts, by [`Conflict::id`].
#[derive(Debug, Clone, Default)]
pub struct Decisions {
    pub choices: BTreeMap<String, Choice>,
    /// Suggestions of [`check_sources`].
    pub sources: BTreeMap<String, Side>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictKind {
    Translation,
    /// Both sides have the same translation with another status.
    Status,
    TranslationComment,
    Original,
    RowComment,
    /// One side has removed the row, the other one has changed it. The same for the next three.
    Row,
    Node,
    Source,
    Language,
    /// An attribute of the document, a source, a node or a row, see [`Conflict::field`].
    Attribute,
    /// Another element, shown as XML.
    Element,
}

/// Why a side is suggested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// No reason: the user has to decide.
    None,
    Newer,
    /// The translation was made for the original text that is kept.
    Original,
    /// The original text is the one in the source file.
    SourceFile,
    /// The other side has removed it.
    Kept,
    /// The other side is only a best guess or translated automatically, or less advanced.
    Status,
}

/// One side of a conflict.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Version {
    /// The value; a description for pictures and binary data.
    pub text: String,
    pub status: Option<TranslationStatus>,
    /// Timestamp, empty if unknown.
    pub date: String,
    /// Id and original text of the row, to find it in the source files.
    row: Option<(String, String)>,
}

impl Version {
    fn text(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Default::default() }
    }

    fn of_original(row: &Row) -> Self {
        let text = if row.is_data() { row.original_bytes().map(|b| custom_data::summary(&b)).unwrap_or_default() } else { row.original().to_string() };
        let date = row.attrs.get("changed").or_else(|| row.attrs.get("created")).unwrap_or_default().to_string();
        Self { text, status: None, date, row: Some((row.id().to_string(), row.original().to_string())) }
    }

    fn of_translation(row: &Row, t: &Translation) -> Self {
        let text = if row.is_data() { row.translation_bytes(t.lang()).map(|b| custom_data::summary(&b)).unwrap_or_default() } else { t.text.clone() };
        Self { text, status: Some(t.status()), date: date_of(t).to_string(), row: None }
    }
}

#[derive(Debug, Clone)]
pub struct Conflict {
    /// Stays the same when the versions are merged again.
    pub id: String,
    pub kind: ConflictKind,
    /// Name of the source, empty for the document itself.
    pub source: String,
    /// Names of the nodes and the row id, as in [`Project::context`].
    pub context: String,
    pub lang: Option<String>,
    /// Name of the attribute or element.
    pub field: Option<String>,
    /// Original text of a translation, as it is after the merge.
    pub original: Option<String>,
    /// `None`: does not exist in this version.
    pub base: Option<Version>,
    pub ours: Option<Version>,
    pub theirs: Option<Version>,
    pub suggested: Side,
    pub reason: Reason,
    /// The decision of the user, if any.
    pub choice: Option<Choice>,
    /// Another text can be entered.
    pub editable: bool,
    /// Index of the source in the merged project and names of the nodes above the row.
    at: (usize, String),
}

impl Conflict {
    /// Nobody has decided, and there is no reason for the suggestion.
    pub fn is_open(&self) -> bool {
        self.choice.is_none() && self.reason == Reason::None
    }
}

#[derive(Debug, Clone, Default)]
pub struct Merge {
    pub project: Project,
    pub conflicts: Vec<Conflict>,
    /// Changes of the other side that were taken over without a conflict.
    pub taken: usize,
}

/// Merges two versions of a project. Without their common `base`, everything that differs is a
/// conflict and what only one side has is kept: it cannot be told from something new.
pub fn merge(base: Option<&Project>, ours: &Project, theirs: &Project, decisions: &Decisions) -> Merge {
    let empty = Project::default();
    let mut m = Merger { decisions, conflicts: Vec::new(), taken: 0, place: Place::default(), ids: HashMap::new() };
    let [base, ours, theirs] = m.languages(base.unwrap_or(&empty), ours, theirs);
    let (b, o, t) = (base.as_ref(), ours.as_ref(), theirs.as_ref());

    let attrs = m.attrs(&b.attrs, &o.attrs, &t.attrs, |m, key, b, o, t| match key {
        "date" | "scanned" | "scan" | "version" => later(o, t),
        "created" => earlier(o, t),
        _ => m.attribute(key, b, o, t),
    });
    let languages = m.keyed(&b.languages, &o.languages, &t.languages, |l, _| l.id().to_string(), Merger::language);
    let pre = m.keyed(&b.pre, &o.pre, &t.pre, |e, _| e.name.clone(), Merger::element);
    let sources = m.sources(b, o, t);
    m.place = Place::default();
    let post = m.keyed(&b.post, &o.post, &t.post, |e, _| e.name.clone(), Merger::element);
    let project = Project { path: o.path.clone(), attrs, languages, sources, pre, post, decl: o.decl.clone(), desktop: o.desktop.clone() };
    Merge { project, conflicts: m.conflicts, taken: m.taken }
}

/// The side to take, `None` if both have changed the value differently.
fn three_way<T: PartialEq + ?Sized>(base: &T, ours: &T, theirs: &T) -> Option<Side> {
    if ours == theirs || theirs == base {
        Some(Side::Ours)
    } else if ours == base {
        Some(Side::Theirs)
    } else {
        None
    }
}

/// Timestamps, versions and counters: shorter numbers are smaller.
fn later(a: Option<&str>, b: Option<&str>) -> Option<String> {
    a.into_iter().chain(b).max_by_key(|s| (s.len(), *s)).map(str::to_string)
}

fn earlier(a: Option<&str>, b: Option<&str>) -> Option<String> {
    a.into_iter().chain(b).min_by_key(|s| (s.len(), *s)).map(str::to_string)
}

fn date_of(t: &Translation) -> &str {
    t.attrs.get("date").unwrap_or_default()
}

/// The side with the later timestamp.
fn newer(ours: &str, theirs: &str) -> (Side, Reason) {
    match ours.cmp(theirs) {
        std::cmp::Ordering::Greater => (Side::Ours, Reason::Newer),
        std::cmp::Ordering::Less => (Side::Theirs, Reason::Newer),
        std::cmp::Ordering::Equal => (Side::Ours, Reason::None),
    }
}

/// Keys of all three lists in the order of the result: the order of ours, unless only theirs has
/// changed it. Entries that only the other side has follow the same neighbour as there.
fn merge_order(base: &[String], ours: &[String], theirs: &[String]) -> Vec<String> {
    let moved = |side: &[String]| {
        let (in_base, in_side): (HashSet<&String>, HashSet<&String>) = (base.iter().collect(), side.iter().collect());
        !base.iter().filter(|k| in_side.contains(k)).eq(side.iter().filter(|k| in_base.contains(k)))
    };
    let (first, second) = if !base.is_empty() && moved(theirs) && !moved(ours) { (theirs, ours) } else { (ours, theirs) };
    let in_first: HashSet<&String> = first.iter().collect();
    let in_second: HashSet<&String> = second.iter().collect();
    let mut after: HashMap<Option<&String>, Vec<&String>> = HashMap::new();
    let mut anchor = None;
    for k in second {
        if in_first.contains(k) {
            anchor = Some(k);
        } else {
            after.entry(anchor).or_default().push(k);
        }
    }
    let mut out = Vec::with_capacity(first.len());
    let mut pending = after.remove(&None).unwrap_or_default();
    for k in first {
        if in_second.contains(k) {
            out.extend(pending.drain(..).cloned());
            pending = after.remove(&Some(k)).unwrap_or_default();
        }
        out.push(k.clone());
    }
    out.extend(pending.into_iter().cloned());
    out
}

/// Entries of a list by key; equal keys are told apart by their number.
struct Keyed<'a, T> {
    order: Vec<String>,
    entries: HashMap<String, &'a T>,
}

impl<'a, T> Keyed<'a, T> {
    fn new(list: &'a [T], key: impl Fn(&T) -> String) -> Self {
        let mut count: HashMap<String, usize> = HashMap::new();
        let mut out = Self { order: Vec::with_capacity(list.len()), entries: HashMap::with_capacity(list.len()) };
        for entry in list {
            let mut k = key(entry);
            let n = count.entry(k.clone()).or_default();
            *n += 1;
            if *n > 1 {
                k = format!("{k}\u{1f}{n}");
            }
            out.order.push(k.clone());
            out.entries.insert(k, entry);
        }
        out
    }

    fn get(&self, key: &str) -> Option<&'a T> {
        self.entries.get(key).copied()
    }
}

/// Something that one side can remove while the other one changes it.
trait Entry: Clone + PartialEq {
    const KIND: ConflictKind;

    /// Whether nothing would be lost if this version of `base` was removed.
    fn unchanged(&self, base: &Self) -> bool {
        self == base
    }

    fn version(&self) -> Version;

    /// Name for the context.
    fn name(&self) -> String;

    /// Rows and other things that have more than one kind.
    fn kind(&self) -> ConflictKind {
        Self::KIND
    }
}

impl Entry for Language {
    const KIND: ConflictKind = ConflictKind::Language;

    fn version(&self) -> Version {
        Version::text(crate::lang::label(self.id()))
    }

    fn name(&self) -> String {
        self.id().to_string()
    }
}

impl Entry for Element {
    const KIND: ConflictKind = ConflictKind::Element;

    fn version(&self) -> Version {
        Version::text(xml(std::slice::from_ref(self)))
    }

    fn name(&self) -> String {
        self.name.clone()
    }
}

impl Entry for Source {
    const KIND: ConflictKind = ConflictKind::Source;

    fn unchanged(&self, base: &Self) -> bool {
        same_attrs(&self.attrs, &base.attrs, &["date"]) && same_items(&self.items, &base.items)
    }

    fn version(&self) -> Version {
        Version::text(self.name())
    }

    fn name(&self) -> String {
        self.name().to_string()
    }
}

impl Entry for Item {
    const KIND: ConflictKind = ConflictKind::Row;

    fn unchanged(&self, base: &Self) -> bool {
        same_item(self, base)
    }

    fn version(&self) -> Version {
        match self {
            Item::Row(r) => Version::of_original(r),
            Item::Node(n) => Version::text(n.name()),
            Item::Other(e) => e.version(),
        }
    }

    fn name(&self) -> String {
        match self {
            Item::Row(r) => r.id().to_string(),
            Item::Node(n) => n.name().to_string(),
            Item::Other(e) => e.name.clone(),
        }
    }

    fn kind(&self) -> ConflictKind {
        match self {
            Item::Row(_) => ConflictKind::Row,
            Item::Node(_) => ConflictKind::Node,
            Item::Other(_) => ConflictKind::Element,
        }
    }
}

fn same_attrs(a: &Attrs, b: &Attrs, ignored: &[&str]) -> bool {
    let relevant = |x: &Attrs| x.iter().filter(|(k, _)| !ignored.contains(k)).map(|(k, v)| (k.to_string(), v.to_string())).collect::<BTreeSet<_>>();
    relevant(a) == relevant(b)
}

/// Same text, status and comment, whenever they were entered.
fn same_cell(a: &Translation, b: &Translation) -> bool {
    a.text == b.text && a.status() == b.status() && a.comment() == b.comment()
}

fn same_items(a: &[Item], b: &[Item]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_item(a, b))
}

fn same_item(a: &Item, b: &Item) -> bool {
    match (a, b) {
        (Item::Row(a), Item::Row(b)) => {
            a.native == b.native
                && (a.status() == b.status() || a.status() == RowStatus::Unused)
                && a.translations.len() == b.translations.len()
                && a.translations.iter().all(|t| b.translation(t.lang()).is_some_and(|u| same_cell(t, u)))
                && same_attrs(&a.attrs, &b.attrs, &["state", "changed", "created"])
        }
        (Item::Node(a), Item::Node(b)) => same_attrs(&a.attrs, &b.attrs, &["state", "created"]) && same_items(&a.items, &b.items),
        _ => a == b,
    }
}

fn xml(elements: &[Element]) -> String {
    let mut s = String::new();
    for e in elements {
        slp::write_generic(&mut s, 0, e);
    }
    s.trim_end().to_string()
}

fn item_key(item: &Item) -> String {
    match item {
        Item::Row(r) => format!("row\u{1f}{}", r.id()),
        // The class of custom data follows its content.
        Item::Node(n) if custom_data::is_data_node(n) => format!("data\u{1f}{}", n.name()),
        Item::Node(n) => format!("{}\u{1f}{}\u{1f}{}", n.tag, n.class(), n.name()),
        Item::Other(e) => format!("other\u{1f}{}", e.name),
    }
}

fn source_key(s: &Source) -> String {
    s.name().replace('/', "\\").to_lowercase()
}

/// Rows of documents have their text as id. Finds the rows that a scan of one side has handed on to
/// a changed text: their id in `side` with the one in `base`.
fn renamed_rows(base: &[Item], side: &[Item]) -> HashMap<String, String> {
    let rows = |items: &[Item]| -> HashMap<String, Row> {
        items
            .iter()
            .filter_map(|i| match i {
                Item::Row(r) => Some((r.id().to_string(), r.clone())),
                _ => None,
            })
            .collect()
    };
    let scanned: Vec<ScannedString> = side
        .iter()
        .filter_map(|i| match i {
            Item::Row(r) => Some(ScannedString {
                id: r.id().to_string(),
                text: r.original().to_string(),
                comment: None,
                locked: r.locked() && r.attrs.get("notereadonly").is_some(),
            }),
            _ => None,
        })
        .collect();
    let mut renamed = base.to_vec();
    crate::formats::doc::rekey(&mut renamed, &scanned);
    let new = rows(side);
    let pairs = base.iter().zip(&renamed).filter_map(|(old, now)| match (old, now) {
        // Such a row keeps the time of its creation; a new one in its place has another.
        (Item::Row(old), Item::Row(now)) if old.id() != now.id() && new.get(now.id())?.attrs.get("created") == old.attrs.get("created") => {
            Some((now.id().to_string(), old.id().to_string()))
        }
        _ => None,
    });
    pairs.collect()
}

/// Lists in which only the presence of an entry counts.
const LISTS: [&str; 4] = ["excludedoriginals", "additionalfiles", "excludeddatatypes", "resources"];

/// Where the merge is: for the ids and the context of conflicts.
#[derive(Debug, Clone, Default)]
struct Place {
    source: usize,
    source_name: String,
    names: Vec<String>,
    lang: Option<String>,
    original: Option<String>,
}

/// The versions of a value in the order base, ours, theirs.
type Versions = [Option<Version>; 3];

struct Merger<'a> {
    decisions: &'a Decisions,
    conflicts: Vec<Conflict>,
    taken: usize,
    place: Place,
    /// Number of conflicts by id.
    ids: HashMap<String, usize>,
}

impl Merger<'_> {
    fn conflict(&mut self, kind: ConflictKind, field: Option<&str>, versions: Versions, suggestion: (Side, Reason), editable: bool) -> Choice {
        let p = &self.place;
        let context = p.names.join("/");
        let mut id = [&p.source_name, &context, p.lang.as_deref().unwrap_or_default(), &format!("{kind:?}"), field.unwrap_or_default()].join("\u{1f}");
        // Rows with the same id in one place.
        let n = self.ids.entry(id.clone()).or_default();
        *n += 1;
        if *n > 1 {
            id = format!("{id}\u{1f}{n}");
        }
        let (suggested, reason) = self.decisions.sources.get(&id).map_or(suggestion, |s| (*s, Reason::SourceFile));
        let choice = self.decisions.choices.get(&id).filter(|c| editable || matches!(c, Choice::Side(_))).cloned();
        let [base, ours, theirs] = versions;
        let parent = p.names.split_last().map(|(_, parent)| parent.join("/")).unwrap_or_default();
        self.conflicts.push(Conflict {
            id,
            kind,
            source: p.source_name.clone(),
            context,
            lang: p.lang.clone(),
            field: field.map(str::to_string),
            original: p.original.clone(),
            base,
            ours,
            theirs,
            suggested,
            reason,
            choice: choice.clone(),
            editable,
            at: (p.source, parent),
        });
        choice.unwrap_or(Choice::Side(suggested))
    }

    /// A conflict without another text to enter.
    fn side(&mut self, kind: ConflictKind, field: Option<&str>, versions: Versions, suggestion: (Side, Reason)) -> Side {
        match self.conflict(kind, field, versions, suggestion, false) {
            Choice::Side(s) => s,
            Choice::Text(_) => suggestion.0,
        }
    }

    fn take(&mut self, side: Side) -> Side {
        self.taken += usize::from(side == Side::Theirs);
        side
    }

    /// Merges the attributes; `both` decides on the ones both sides have changed.
    fn attrs(
        &mut self,
        base: &Attrs,
        ours: &Attrs,
        theirs: &Attrs,
        mut both: impl FnMut(&mut Self, &str, Option<&str>, Option<&str>, Option<&str>) -> Option<String>,
    ) -> Attrs {
        let keys = |a: &Attrs| a.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>();
        let mut out = Attrs::new();
        for k in merge_order(&keys(base), &keys(ours), &keys(theirs)) {
            let (b, o, t) = (base.get(&k), ours.get(&k), theirs.get(&k));
            let value = match three_way(&b, &o, &t) {
                Some(side) => side.of(o, t).map(str::to_string),
                None => both(self, &k, b, o, t),
            };
            if let Some(v) = value {
                out.set(&k, v);
            }
        }
        out
    }

    fn attribute(&mut self, key: &str, b: Option<&str>, o: Option<&str>, t: Option<&str>) -> Option<String> {
        let versions = [b, o, t].map(|v| v.map(Version::text));
        self.side(ConflictKind::Attribute, Some(key), versions, (Side::Ours, Reason::None)).of(o, t).map(str::to_string)
    }

    /// Merges lists whose entries have a key. `both` merges two versions of an entry.
    fn keyed<T: Entry>(
        &mut self,
        base: &[T],
        ours: &[T],
        theirs: &[T],
        key: impl Fn(&T, Option<Side>) -> String,
        mut both: impl FnMut(&mut Self, Option<&T>, &T, &T) -> T,
    ) -> Vec<T> {
        let base = Keyed::new(base, |e| key(e, None));
        let ours = Keyed::new(ours, |e| key(e, Some(Side::Ours)));
        let theirs = Keyed::new(theirs, |e| key(e, Some(Side::Theirs)));
        let mut out = Vec::with_capacity(ours.order.len());
        for k in merge_order(&base.order, &ours.order, &theirs.order) {
            let b = base.get(&k);
            let entry = match (ours.get(&k), theirs.get(&k)) {
                (Some(o), Some(t)) => Some(self.both_have(b, o, t, &mut both)),
                (Some(o), None) => self.one_has(Side::Ours, b, o),
                (None, Some(t)) => self.one_has(Side::Theirs, b, t),
                (None, None) => None,
            };
            out.extend(entry);
        }
        out
    }

    fn both_have<T: Entry>(&mut self, base: Option<&T>, ours: &T, theirs: &T, both: &mut impl FnMut(&mut Self, Option<&T>, &T, &T) -> T) -> T {
        if ours == theirs || base == Some(theirs) {
            return ours.clone();
        }
        both(self, base, ours, theirs)
    }

    /// `entry` is new on this side, or the other one has removed it.
    fn one_has<T: Entry>(&mut self, side: Side, base: Option<&T>, entry: &T) -> Option<T> {
        let Some(b) = base else {
            self.take(side);
            return Some(entry.clone());
        };
        if entry.unchanged(b) {
            self.take(side.other());
            return None;
        }
        let version = Some(entry.version());
        let versions = match side {
            Side::Ours => [Some(b.version()), version, None],
            Side::Theirs => [Some(b.version()), None, version],
        };
        self.place.names.push(entry.name());
        let chosen = self.side(entry.kind(), None, versions, (side, Reason::Kept));
        self.place.names.pop();
        (chosen == side).then(|| entry.clone())
    }

    /// Languages that one side has removed. They are taken out of all versions, or out of `base`
    /// alone to keep all translations of the other side, which then look like new ones.
    fn languages<'p>(&mut self, base: &'p Project, ours: &'p Project, theirs: &'p Project) -> [Cow<'p, Project>; 3] {
        let mut out = [Cow::Borrowed(base), Cow::Borrowed(ours), Cow::Borrowed(theirs)];
        for l in &base.languages {
            let id = l.id();
            let (side, left) = match (ours.has_language(id), theirs.has_language(id)) {
                (true, false) => (Side::Ours, ours),
                (false, true) => (Side::Theirs, theirs),
                _ => continue,
            };
            let changed = changed_cells(base, left, id);
            let keep = changed > 0 && {
                let text = crate::i18n::trn(changed, "{n} changed translation", "{n} changed translations");
                let version = Some(Version::text(format!("{}: {text}", crate::lang::label(id))));
                let known = Some(Version::text(crate::lang::label(id)));
                let versions = if side == Side::Ours { [known, version, None] } else { [known, None, version] };
                self.place.names.push(id.to_string());
                let chosen = self.side(ConflictKind::Language, None, versions, (side, Reason::Kept));
                self.place.names.pop();
                chosen == side
            };
            for (i, p) in out.iter_mut().enumerate() {
                if i == 0 || !keep {
                    remove_language(p.to_mut(), id);
                }
            }
        }
        out
    }

    fn language(&mut self, base: Option<&Language>, ours: &Language, theirs: &Language) -> Language {
        let empty = Language::default();
        let base = base.unwrap_or(&empty);
        self.place.names.push(ours.id().to_string());
        let attrs = self.attrs(&base.attrs, &ours.attrs, &theirs.attrs, Self::attribute);
        let children = self.elements("lang", &base.children, &ours.children, &theirs.children, (Side::Ours, Reason::None));
        self.place.names.pop();
        Language { attrs, children }
    }

    /// Elements that are only kept: all of them from one side.
    fn elements(&mut self, field: &str, base: &[Element], ours: &[Element], theirs: &[Element], suggestion: (Side, Reason)) -> Vec<Element> {
        let side = three_way(base, ours, theirs).unwrap_or_else(|| {
            let versions = [base, ours, theirs].map(|e| (!e.is_empty()).then(|| Version::text(xml(e))));
            self.side(ConflictKind::Element, Some(field), versions, suggestion)
        });
        side.of(ours, theirs).to_vec()
    }

    fn element(&mut self, base: Option<&Element>, ours: &Element, theirs: &Element) -> Element {
        if base == Some(ours) {
            self.take(Side::Theirs);
            return theirs.clone();
        }
        if LISTS.contains(&ours.name.as_str()) && ours.attrs == theirs.attrs {
            return merge_list(base, ours, theirs);
        }
        let versions = [base, Some(ours), Some(theirs)].map(|e| e.map(Entry::version));
        self.side(ConflictKind::Element, Some(&ours.name), versions, (Side::Ours, Reason::None)).of(ours, theirs).clone()
    }

    fn sources(&mut self, base: &Project, ours: &Project, theirs: &Project) -> Vec<Source> {
        // `at` of the conflicts needs the index of the source in the result.
        let [b, o, t] = [base, ours, theirs].map(|p| Keyed::new(&p.sources, source_key));
        let mut out = Vec::new();
        for k in merge_order(&b.order, &o.order, &t.order) {
            let base = b.get(&k);
            let any = o.get(&k).or_else(|| t.get(&k));
            self.place = Place { source: out.len(), source_name: any.map(|s| s.name().to_string()).unwrap_or_default(), ..Default::default() };
            let entry = match (o.get(&k), t.get(&k)) {
                (Some(o), Some(t)) => Some(self.both_have(base, o, t, &mut Self::source)),
                (Some(o), None) => self.one_has(Side::Ours, base, o),
                (None, Some(t)) => self.one_has(Side::Theirs, base, t),
                (None, None) => None,
            };
            out.extend(entry);
        }
        out
    }

    fn source(&mut self, base: Option<&Source>, ours: &Source, theirs: &Source) -> Source {
        let empty = Source::default();
        let base = base.unwrap_or(&empty);
        let attrs = self.attrs(&base.attrs, &ours.attrs, &theirs.attrs, |m, key, b, o, t| match key {
            // The merged file is newer than both: with the earlier date it is reported as changed.
            "date" => earlier(o, t),
            _ => m.attribute(key, b, o, t),
        });
        let document = matches!(ours.kind(), SourceKind::Markdown | SourceKind::AsciiDoc);
        Source { attrs, items: self.items(document, &base.items, &ours.items, &theirs.items) }
    }

    fn items(&mut self, document: bool, base: &[Item], ours: &[Item], theirs: &[Item]) -> Vec<Item> {
        let renamed = |side: &[Item]| if document { renamed_rows(base, side) } else { HashMap::new() };
        let (in_ours, in_theirs) = (renamed(ours), renamed(theirs));
        let key = |item: &Item, side: Option<Side>| {
            let renamed = side.map(|s| s.of(&in_ours, &in_theirs));
            match item {
                Item::Row(r) => format!("row\u{1f}{}", renamed.and_then(|m| m.get(r.id())).map_or(r.id(), String::as_str)),
                _ => item_key(item),
            }
        };
        self.keyed(base, ours, theirs, key, |m, base, ours, theirs| m.item(document, base, ours, theirs))
    }

    fn item(&mut self, document: bool, base: Option<&Item>, ours: &Item, theirs: &Item) -> Item {
        self.place.names.push(ours.name());
        let merged = match (ours, theirs) {
            (Item::Row(o), Item::Row(t)) => {
                let base = match base {
                    Some(Item::Row(b)) => Some(b),
                    _ => None,
                };
                Item::Row(self.row(base, o, t))
            }
            (Item::Node(o), Item::Node(t)) => {
                let empty = Node::default();
                let b = match base {
                    Some(Item::Node(b)) => b,
                    _ => &empty,
                };
                Item::Node(self.node(document, b, o, t))
            }
            (Item::Other(o), Item::Other(t)) => {
                let base = match base {
                    Some(Item::Other(b)) => Some(b),
                    _ => None,
                };
                Item::Other(self.element(base, o, t))
            }
            // The key contains the kind of the item.
            _ => ours.clone(),
        };
        self.place.names.pop();
        merged
    }

    fn node(&mut self, document: bool, base: &Node, ours: &Node, theirs: &Node) -> Node {
        let attrs = self.attrs(&base.attrs, &ours.attrs, &theirs.attrs, |m, key, b, o, t| match key {
            "created" => earlier(o, t),
            "state" | "class" => o.map(str::to_string),
            _ => m.attribute(key, b, o, t),
        });
        Node { tag: ours.tag.clone(), attrs, items: self.items(document, &base.items, &ours.items, &theirs.items) }
    }

    fn row(&mut self, base: Option<&Row>, ours: &Row, theirs: &Row) -> Row {
        if base == Some(ours) {
            self.take(Side::Theirs);
            return theirs.clone();
        }
        let empty = Row::default();
        let known = base;
        let base = base.unwrap_or(&empty);
        let native = match three_way(&base.native, &ours.native, &theirs.native) {
            Some(side) if ours.native == theirs.native => side,
            Some(side) => self.take(side),
            None => {
                let suggestion = newer(ours.attrs.get("changed").unwrap_or_default(), theirs.attrs.get("changed").unwrap_or_default());
                let versions = [known.map(Version::of_original), Some(Version::of_original(ours)), Some(Version::of_original(theirs))];
                self.side(ConflictKind::Original, None, versions, suggestion)
            }
        };
        // The side with the current original text.
        let current = native.of(ours, theirs);
        let attrs = self.attrs(&base.attrs, &ours.attrs, &theirs.attrs, |m, key, b, o, t| match key {
            "id" | "class" | "notereadonly" | "thumbnail" => current.attrs.get(key).map(str::to_string),
            "created" => earlier(o, t),
            "changed" => later(o, t),
            // Corrected by the next scan if wrong.
            "state" => merged_state(ours, theirs),
            // Written by the scan, too.
            "note" if [ours, theirs].iter().any(|r| r.attrs.get("notereadonly").is_some()) => current.attrs.get(key).map(str::to_string),
            "note" => m.comment(ConflictKind::RowComment, b, o, t, (Side::Ours, Reason::None)),
            _ => m.attribute(key, b, o, t),
        });
        let pre_native = self.elements("row", &base.pre_native, &ours.pre_native, &theirs.pre_native, (native, Reason::None));
        let extra = self.elements("row/lang", &base.extra, &ours.extra, &theirs.extra, (native, Reason::None));
        let mut row = Row {
            attrs,
            native: current.native.clone(),
            inline_native: current.inline_native,
            translations: Vec::new(),
            pre_native,
            extra,
            raw: ours.raw && theirs.raw,
        };
        let langs = |r: &Row| r.translations.iter().map(|t| t.lang().to_string()).collect::<Vec<_>>();
        for lang in merge_order(&langs(base), &langs(ours), &langs(theirs)) {
            self.place.lang = Some(lang.clone());
            self.place.original = Some(Version::of_original(&row).text);
            let translation = Cell { base, ours, theirs, native, lang: &lang }.merge(self);
            row.translations.extend(translation);
        }
        self.place.lang = None;
        self.place.original = None;
        row
    }

    fn comment(&mut self, kind: ConflictKind, b: Option<&str>, o: Option<&str>, t: Option<&str>, suggestion: (Side, Reason)) -> Option<String> {
        let suggestion = match (o, t) {
            (Some(_), None) => (Side::Ours, Reason::Kept),
            (None, Some(_)) => (Side::Theirs, Reason::Kept),
            _ => suggestion,
        };
        match self.conflict(kind, None, [b, o, t].map(|v| v.map(Version::text)), suggestion, true) {
            Choice::Side(side) => side.of(o, t).map(str::to_string),
            Choice::Text(text) => Some(text).filter(|t| !t.is_empty()),
        }
    }
}

/// The status of a row that both sides have changed: the one that hides nothing.
fn merged_state(ours: &Row, theirs: &Row) -> Option<String> {
    let rank = |r: &&Row| match r.status() {
        RowStatus::Unused => 0,
        RowStatus::InUse => 1,
        RowStatus::New => 2,
        RowStatus::Changed => 3,
    };
    [ours, theirs].into_iter().max_by_key(rank).and_then(|r| r.attrs.get("state")).map(str::to_string)
}

/// The translations of a row in one language.
struct Cell<'a> {
    base: &'a Row,
    ours: &'a Row,
    theirs: &'a Row,
    /// The side whose original text is kept.
    native: Side,
    lang: &'a str,
}

impl Cell<'_> {
    fn merge(&self, m: &mut Merger) -> Option<Translation> {
        let of = |r: &'_ Row| r.translation(self.lang).cloned();
        let (b, o, t) = (of(self.base), of(self.ours), of(self.theirs));
        let (merged, side) = match (&o, &t) {
            (Some(o), Some(t)) if o.text == t.text => (self.same_text(m, b.as_ref(), o, t), self.native),
            (Some(o), Some(t)) => match three_way(&b.as_ref().map(|b| &b.text), &Some(&o.text), &Some(&t.text)) {
                Some(side) => (self.of_side(m, Taken::Alone(side), b.as_ref(), o, t), side),
                None => return self.both_changed(m, b.as_ref(), Some(o), Some(t)),
            },
            (Some(x), None) | (None, Some(x)) => {
                let side = if o.is_some() { Side::Ours } else { Side::Theirs };
                match &b {
                    None => (x.clone(), m.take(side)),
                    Some(b) if same_cell(x, b) => {
                        m.take(side.other());
                        return None;
                    }
                    Some(_) => return self.both_changed(m, b.as_ref(), o.as_ref(), t.as_ref()),
                }
            }
            (None, None) => return None,
        };
        Some(self.for_original(merged, side))
    }

    /// A translation of another original text than the one kept has to be reviewed, as after a scan.
    fn for_original(&self, mut t: Translation, side: Side) -> Translation {
        if !t.text.is_empty() && side.of(self.ours, self.theirs).native != self.native.of(self.ours, self.theirs).native {
            t.attrs.set("invalidated", "1");
            t.set_status(TranslationStatus::ForReview);
        }
        t
    }

    fn same_text(&self, m: &mut Merger, b: Option<&Translation>, o: &Translation, t: &Translation) -> Translation {
        let empty = Attrs::new();
        // Without a text to compare with, the attributes of `base` say nothing.
        let base = b.map_or(&empty, |b| &b.attrs);
        // An absent status is a value, too. The status given to another original text does not count.
        let status = if self.ours.native == self.theirs.native {
            three_way(&b.map(Translation::status), &Some(o.status()), &Some(t.status()))
        } else {
            Some(self.native)
        };
        let suggestion = newer(date_of(o), date_of(t));
        let mut attrs = m.attrs(base, &o.attrs, &t.attrs, |m, key, b, o, t| match key {
            "date" => later(o, t),
            "comment" => m.comment(ConflictKind::TranslationComment, b, o, t, suggestion),
            _ => o.or(t).map(str::to_string),
        });
        let side = status.map(|s| if o.status() == t.status() { s } else { m.take(s) }).unwrap_or_else(|| {
            let versions = [b, Some(o), Some(t)].map(|t| t.map(|t| Version { text: String::new(), ..Version::of_translation(self.ours, t) }));
            // One review further is what the last of them has decided.
            let further = if o.status() > t.status() { Side::Ours } else { Side::Theirs };
            m.side(ConflictKind::Status, None, versions, (further, Reason::Status))
        });
        let from = side.of(o, t);
        for key in ["status", "invalidated"] {
            match from.attrs.get(key) {
                Some(v) => attrs.set(key, v),
                None => {
                    attrs.remove(key);
                }
            }
        }
        Translation { attrs, text: o.text.clone() }
    }

    /// The translation of one side with the merged comment.
    fn of_side(&self, m: &mut Merger, side: Taken, b: Option<&Translation>, o: &Translation, t: &Translation) -> Translation {
        let side = match side {
            Taken::Alone(side) => m.take(side),
            Taken::Chosen(side) => side,
        };
        let comment = |t: &Translation| Some(t.comment().to_string()).filter(|c| !c.is_empty());
        let (bc, oc, tc) = (b.and_then(comment), comment(o), comment(t));
        let merged = match three_way(&bc, &oc, &tc) {
            Some(from) => from.of(oc, tc),
            None => m.comment(ConflictKind::TranslationComment, bc.as_deref(), oc.as_deref(), tc.as_deref(), newer(date_of(o), date_of(t))),
        };
        let mut out = side.of(o, t).clone();
        out.set_comment(merged.as_deref().unwrap_or_default());
        out
    }

    fn both_changed(&self, m: &mut Merger, b: Option<&Translation>, o: Option<&Translation>, t: Option<&Translation>) -> Option<Translation> {
        let versions = [(self.base, b), (self.ours, o), (self.theirs, t)].map(|(r, t)| t.map(|t| Version::of_translation(r, t)));
        let editable = ![self.ours, self.theirs].iter().any(|r| r.is_data_or_raw());
        let choice = m.conflict(ConflictKind::Translation, None, versions, self.suggest(o, t), editable);
        match (choice, o, t) {
            (Choice::Side(side), Some(o), Some(t)) => Some(self.for_original(self.of_side(m, Taken::Chosen(side), b, o, t), side)),
            (Choice::Side(side), ..) => side.of(o, t).map(|t| self.for_original(t.clone(), side)),
            (Choice::Text(text), ..) if text.is_empty() => None,
            (Choice::Text(text), ..) => {
                let mut out = match (o, t) {
                    (Some(o), Some(t)) => self.of_side(m, Taken::Chosen(Side::Ours), b, o, t),
                    _ => o.or(t)?.clone(),
                };
                out.text = text;
                out.attrs.set("date", now_stamp());
                out.set_status(TranslationStatus::Translated);
                for key in ["savedtotm", "invalidated"] {
                    out.attrs.remove(key);
                }
                Some(out)
            }
        }
    }

    fn suggest(&self, o: Option<&Translation>, t: Option<&Translation>) -> (Side, Reason) {
        let text = |t: Option<&Translation>| t.is_some_and(|t| !t.text.is_empty());
        let by_hand = |t: Option<&Translation>| t.is_some_and(|t| t.status() >= TranslationStatus::Translated);
        if text(o) != text(t) {
            return (if text(o) { Side::Ours } else { Side::Theirs }, Reason::Kept);
        }
        if self.ours.native != self.theirs.native {
            return (self.native, Reason::Original);
        }
        if by_hand(o) != by_hand(t) {
            return (if by_hand(o) { Side::Ours } else { Side::Theirs }, Reason::Status);
        }
        newer(o.map(date_of).unwrap_or_default(), t.map(date_of).unwrap_or_default())
    }
}

/// Whether a side is taken because only it has changed something, or was chosen in a conflict.
enum Taken {
    Alone(Side),
    Chosen(Side),
}

/// Entries of both sides without the ones that one of them has removed.
fn merge_list(base: Option<&Element>, ours: &Element, theirs: &Element) -> Element {
    let list = |e: Option<&Element>| e.map(|e| e.elements().cloned().collect::<Vec<_>>()).unwrap_or_default();
    let (b, o, t) = (list(base), list(Some(ours)), list(Some(theirs)));
    let [b, o, t] = [&b, &o, &t].map(|l| Keyed::new(l, |e| xml(std::slice::from_ref(e))));
    let kept = merge_order(&b.order, &o.order, &t.order).into_iter().filter_map(|k| match (b.get(&k), o.get(&k), t.get(&k)) {
        (Some(_), Some(o), Some(_)) => Some(o.clone()),
        (Some(_), ..) => None,
        (None, o, t) => o.or(t).cloned(),
    });
    Element { name: ours.name.clone(), attrs: ours.attrs.clone(), children: kept.map(crate::xml::Node::Element).collect() }
}

fn remove_language(p: &mut Project, id: &str) {
    p.languages.retain(|l| l.id() != id);
    for r in p.rows() {
        if let Some(row) = p.row_mut(&r) {
            row.remove_translation(id);
        }
    }
}

/// Number of translations into `lang` that are not the ones of `base`.
fn changed_cells(base: &Project, side: &Project, lang: &str) -> usize {
    let cells = |p: &Project| -> HashMap<(String, String), Translation> {
        let rows = p.rows();
        let key = |r: &crate::RowRef| (p.sources.get(r.source).map(source_key).unwrap_or_default(), p.context(r));
        rows.iter().filter_map(|r| Some((key(r), p.row(r)?.translation(lang)?.clone()))).collect()
    };
    let old = cells(base);
    cells(side).iter().filter(|(k, t)| !old.get(*k).is_some_and(|o| same_cell(o, t))).count()
}

/// Looks the original texts and rows in conflict up in the source files, which git has merged
/// already. Returns the side that is right for the conflicts it can tell, and messages about files
/// that cannot be used.
pub fn check_sources(merge: &Merge) -> (BTreeMap<String, Side>, Vec<String>) {
    let mut p = merge.project.clone();
    let (mut found, mut errors) = (BTreeMap::new(), Vec::new());
    let asked: Vec<&Conflict> = merge.conflicts.iter().filter(|c| matches!(c.kind, ConflictKind::Original | ConflictKind::Row)).collect();
    let sources: BTreeSet<usize> = asked.iter().map(|c| c.at.0).collect();
    for si in sources {
        match scan_merged(&mut p, si) {
            Ok(false) => continue,
            Ok(true) => {}
            Err(e) => {
                errors.extend(e);
                continue;
            }
        }
        let rows = p.rows_in(&NodeRef { source: si, path: Vec::new() });
        let in_use = rows.iter().filter_map(|r| p.row(r).filter(|row| row.status() != RowStatus::Unused).map(|row| (p.context(r), row.original())));
        let in_use: HashMap<String, &str> = in_use.collect();
        for c in asked.iter().filter(|c| c.at.0 == si) {
            let text = |side: Side| {
                let (id, native) = side.of(&c.ours, &c.theirs).as_ref()?.row.as_ref()?;
                let context = if c.at.1.is_empty() { id.clone() } else { format!("{}/{id}", c.at.1) };
                Some((in_use.get(&context).copied(), native.as_str()))
            };
            let side = if c.kind == ConflictKind::Original {
                Side::BOTH.into_iter().find(|s| text(*s).is_some_and(|(scanned, native)| scanned == Some(native)))
            } else {
                let changed = if c.ours.is_some() { Side::Ours } else { Side::Theirs };
                text(changed).map(|(scanned, _)| if scanned.is_some() { changed } else { changed.other() })
            };
            found.extend(side.map(|s| (c.id.clone(), s)));
        }
    }
    (found, errors)
}

/// Scans a source unless its files are in conflict themselves. `false`: there is nothing to scan.
fn scan_merged(p: &mut Project, si: usize) -> Result<bool, Vec<String>> {
    let message = |e: crate::Error| vec![e.to_string()];
    let paths = ops::source_files(p, si).map_err(message)?;
    let conflict = |f: &Path| files::read(f).is_ok_and(|b| split_conflicts(&String::from_utf8_lossy(&b)).is_some());
    let conflicts: Vec<String> = paths
        .iter()
        .filter(|f| conflict(f))
        .map(|f| crate::tf!("{file} has merge conflicts itself. Resolve them first to compare the original texts with it.", file = f.display()))
        .collect();
    if !conflicts.is_empty() {
        return Err(conflicts);
    }
    let rep = ops::scan_source(p, si).map_err(message)?;
    if rep.errors.is_empty() { Ok(rep.files > 0) } else { Err(rep.errors) }
}

/// The versions of a text with the conflict markers of git.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkedText {
    pub ours: String,
    pub theirs: String,
    /// Only with `merge.conflictStyle` `diff3` or `zdiff3`.
    pub base: Option<String>,
    /// Names git gives the two sides, such as `HEAD` and the name of the merged branch.
    pub labels: [String; 2],
}

/// Splits a text with conflict markers into its versions. `None` without a complete conflict.
pub fn split_conflicts(text: &str) -> Option<MarkedText> {
    #[derive(PartialEq)]
    enum Part {
        Common,
        Ours,
        Base,
        Theirs,
    }
    /// Text behind a marker; markers of other lengths belong to conflicts inside of the base.
    fn marker(line: &str, c: char) -> Option<&str> {
        let rest = line.trim_end_matches(['\r', '\n']).strip_prefix(&c.to_string().repeat(7))?;
        if rest.is_empty() { Some(rest) } else { rest.strip_prefix(' ') }
    }
    let mut out = MarkedText::default();
    let mut base = String::new();
    let (mut conflicts, mut with_base) = (0, 0);
    let mut part = Part::Common;
    for line in text.split_inclusive('\n') {
        match part {
            Part::Common => {
                if let Some(label) = marker(line, '<') {
                    part = Part::Ours;
                    if conflicts == 0 {
                        out.labels[0] = label.to_string();
                    }
                    conflicts += 1;
                    continue;
                }
                out.ours.push_str(line);
                out.theirs.push_str(line);
                base.push_str(line);
            }
            Part::Ours if marker(line, '|').is_some() => {
                part = Part::Base;
                with_base += 1;
            }
            Part::Ours | Part::Base if marker(line, '=').is_some() => part = Part::Theirs,
            Part::Ours => out.ours.push_str(line),
            Part::Base => base.push_str(line),
            Part::Theirs => {
                if let Some(label) = marker(line, '>') {
                    part = Part::Common;
                    out.labels[1] = label.to_string();
                } else {
                    out.theirs.push_str(line);
                }
            }
        }
    }
    if conflicts == 0 || part != Part::Common {
        return None;
    }
    out.base = (with_base == conflicts).then_some(base);
    Some(out)
}
