//! Documents translated segment by segment: the part shared by the document formats (Markdown,
//! AsciiDoc).
//!
//! A document format splits a text into [`Segment`]s, byte ranges of the original with the text a
//! translator sees: headings, paragraphs, list items, table cells. Everything between them (block
//! markup, blank lines) stays as it is: a localized document is a copy of the original with the
//! translated segments put in their places ([`splice`]).
//!
//! - Code, literal text, front matter and the like are segments too, written as they are
//!   ([`Layout::Verbatim`]): their rows are marked "Do not translate" when the scan adds them, with
//!   a comment that says what they are. A translator can still localize one of them (a link
//!   target, a screenshot, a comment in code) by clearing the mark.
//! - Row ids are the segment texts, as in gettext: moving or inserting a paragraph keeps the
//!   translations of the others, and equal texts in a file share one row (a translated one, if
//!   the text is also running text).
//! - [`rekey`] hands the row of a text that disappeared on to a new text of the same kind in the
//!   same place (between the same unchanged neighbours): a changed paragraph keeps its
//!   translation, marked *For review*, instead of becoming a new row.
//! - [`wrap`] breaks a translated paragraph into lines like the original: same width, same prefix
//!   of the continuation lines (indentation, quote markers).
//! - [`directive`]s in comments of the document skip a text or add a comment for the translator.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::ScannedString;
use crate::model::Item;
use crate::status::RowStatus;

/// A part of a document with a text for the translator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Bytes of the document the segment replaces.
    pub range: Range<usize>,
    /// The text for the translator: the inline markup of the original with its lines joined.
    pub text: String,
    /// Comment for the translator: what a verbatim text is, and the comment written in the
    /// document.
    pub comment: Option<String>,
    pub layout: Layout,
}

impl Segment {
    /// Not translated as a rule: the row is marked "Do not translate" when it is added.
    pub fn locked(&self) -> bool {
        matches!(self.layout, Layout::Verbatim(_))
    }

    /// Adds the comments written in the document for the segment.
    pub fn add_comments(&mut self, comments: &[String]) {
        if comments.is_empty() {
            return;
        }
        let written = comments.join(" ");
        self.comment = Some(match self.comment.take() {
            Some(what) => format!("{what}\n{written}"),
            None => written,
        });
    }
}

/// How a translation is written into the place of a segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layout {
    /// A single line, such as a heading.
    Line,
    /// A table cell: a single line in which the cell separator has to be escaped.
    Cell,
    /// Running text (paragraph, list item) that may span lines.
    Flow(Flow),
    /// Text that is not translated as a rule (code, literal text, markup): its lines are written as
    /// they are, those after the first behind the prefix of the original (indentation, quote
    /// markers).
    Verbatim(String),
}

/// Line layout of running text in the original.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Flow {
    /// Column (in characters) at which the segment starts on its first line.
    pub column: usize,
    /// Start of every continuation line: indentation, quote markers.
    pub prefix: String,
    /// Line length the original was wrapped to; `None` if it is a single line.
    pub width: Option<usize>,
    /// Marker of a hard line break, written before the line end (`\` or two spaces).
    pub hard_break: String,
}

/// A directive in a comment of a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Directive {
    /// The next text is not translated.
    Skip,
    /// A comment for the translator of the next text.
    Comment(String),
}

/// The directive in the text of a comment, as mdbook-i18n-helpers writes them: `i18n:skip`,
/// `i18n:comment Text` (also `mdbook-xgettext:` instead of `i18n:`).
pub fn directive(body: &str) -> Option<Directive> {
    let body = body.trim();
    let command = body.strip_prefix("i18n").or_else(|| body.strip_prefix("mdbook-xgettext"))?.trim_start().strip_prefix(':')?.trim();
    let word_end = command.find(|c: char| c.is_whitespace() || c == ':' || c == '-').unwrap_or(command.len());
    match command.get(..word_end)? {
        "skip" => Some(Directive::Skip),
        "comment" => Some(Directive::Comment(command.get(word_end..).unwrap_or_default().trim_start_matches([':', '-']).trim().to_string())),
        _ => None,
    }
}

/// The rows of a document: one per distinct segment text, in the order of the document. A row
/// gets the first comment written for its text; it is translated as a rule if the text is running
/// text anywhere in the document.
pub fn scanned(segments: &[Segment]) -> Vec<ScannedString> {
    let mut out: Vec<ScannedString> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for s in segments {
        let locked = s.locked();
        match index.get(s.text.as_str()) {
            Some(&i) => {
                let Some(row) = out.get_mut(i) else { continue };
                // What the code block is does not fit the running text.
                if row.locked && !locked {
                    row.locked = false;
                    row.comment = None;
                }
                if row.comment.is_none() && row.locked == locked {
                    row.comment.clone_from(&s.comment);
                }
            }
            None => {
                index.insert(&s.text, out.len());
                out.push(ScannedString { id: s.text.clone(), text: s.text.clone(), comment: s.comment.clone(), locked });
            }
        }
    }
    out
}

/// `text` with the given ranges replaced. The ranges are sorted and do not overlap.
pub fn splice(text: &str, replacements: &[(Range<usize>, String)]) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut pos = 0;
    for (range, by) in replacements {
        if range.start < pos {
            continue;
        }
        out.push_str(text.get(pos..range.start).unwrap_or_default());
        out.push_str(by);
        pos = range.end;
    }
    out.push_str(text.get(pos..).unwrap_or_default());
    out
}

/// Writes running text in the layout of the original. `text` has `\n` at its hard line breaks;
/// `breaks` are the byte positions of the spaces at which a line may be broken. A line is not
/// broken before a word at which `starts_block` sees the start of a new block (a list item, a
/// heading, ...): that would change the structure of the document.
pub fn wrap(text: &str, flow: &Flow, newline: &str, breaks: &[usize], starts_block: &dyn Fn(&str) -> bool) -> String {
    let mut cuts: Vec<(usize, bool)> = breaks.iter().map(|&b| (b, false)).chain(text.match_indices('\n').map(|(i, _)| (i, true))).collect();
    cuts.sort_unstable();
    cuts.dedup_by_key(|c| c.0);
    cuts.push((text.len(), false));
    let prefix_len = flow.prefix.chars().count();
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    let mut col = flow.column;
    let mut line_start = true;
    let mut start = 0;
    for (pos, hard) in cuts {
        let word = text.get(start..pos).unwrap_or_default();
        let len = word.chars().count();
        let rest = text.get(start..).unwrap_or_default();
        if line_start {
            out.push_str(word);
            col += len;
        } else if flow.width.is_some_and(|w| col + 1 + len > w) && !starts_block(rest) {
            out.push_str(newline);
            out.push_str(&flow.prefix);
            out.push_str(word);
            col = prefix_len + len;
        } else {
            out.push(' ');
            out.push_str(word);
            col += 1 + len;
        }
        line_start = false;
        if hard {
            out.push_str(&flow.hard_break);
            out.push_str(newline);
            out.push_str(&flow.prefix);
            col = prefix_len;
            line_start = true;
        }
        start = pos + 1;
    }
    out
}

/// Writes verbatim text: its lines as they are, those after the first behind `prefix` (without
/// the white space at its end before an empty line).
pub fn verbatim(text: &str, prefix: &str, newline: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    for (k, line) in text.split('\n').enumerate() {
        if k > 0 {
            out.push_str(newline);
            out.push_str(if line.is_empty() { prefix.trim_end() } else { prefix });
        }
        out.push_str(line);
    }
    out
}

/// Ids of the rows that are unchanged (scanned again) and stand around a gap.
type Gap<'a> = (Option<&'a str>, Option<&'a str>);

/// Hands the rows of texts that disappeared on to new texts in the same place before the scan is
/// merged: a row that was in use and is no longer scanned takes the id of a new text with the
/// same unchanged neighbours, so the merge sees a changed original (row *Changed*, translations
/// *For review*). Several changes between the same neighbours are paired in order when their
/// numbers match, otherwise by similar wording. Only texts of one kind are paired, so the
/// translation of a paragraph never ends up in a code block: verbatim texts with the rows of such
/// texts (marked "Do not translate", with the comment of the scan), other texts with the other
/// rows. Returns the number of rows taken over.
pub fn rekey(items: &mut [Item], scanned: &[ScannedString]) -> usize {
    let verbatim_texts: HashSet<&str> = scanned.iter().filter(|s| s.locked).map(|s| s.id.as_str()).collect();
    let mut seen = HashSet::new();
    let scanned: Vec<&str> = scanned.iter().map(|s| s.id.as_str()).filter(|id| seen.insert(*id)).collect();
    let rows: Vec<(usize, String, RowStatus)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| match item {
            Item::Row(r) => Some((i, r.id().to_string(), r.status())),
            _ => None,
        })
        .collect();
    let verbatim_rows: HashSet<usize> = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| match item {
            Item::Row(r) if r.locked() && r.attrs.get("notereadonly").is_some() => Some(i),
            _ => None,
        })
        .collect();
    let known: HashSet<&str> = rows.iter().map(|(_, id, _)| id.as_str()).collect();
    let in_use: Vec<(usize, &str)> = rows.iter().filter(|(_, _, s)| *s != RowStatus::Unused).map(|(i, id, _)| (*i, id.as_str())).collect();
    let in_use_ids: HashSet<&str> = in_use.iter().map(|(_, id)| *id).collect();
    // Unchanged rows (in use and scanned again) are the anchors of the gaps on both sides.
    let anchors: HashSet<&str> = scanned.iter().copied().filter(|id| in_use_ids.contains(id)).collect();
    let vanished = gaps(in_use.iter().map(|&(i, id)| (id, i)), &anchors, |id| !seen.contains(id));
    let added = gaps(scanned.iter().enumerate().map(|(i, &id)| (id, i)), &anchors, |id| !known.contains(id));
    let mut renames: Vec<(usize, String)> = Vec::new();
    for (gap, new) in &added {
        let Some(old) = vanished.get(gap) else { continue };
        for verbatim in [false, true] {
            let old: Vec<(&str, usize)> = old.iter().copied().filter(|(_, item)| verbatim_rows.contains(item) == verbatim).collect();
            let new: Vec<(&str, usize)> = new.iter().copied().filter(|(id, _)| verbatim_texts.contains(id) == verbatim).collect();
            let old_texts: Vec<&str> = old.iter().map(|&(id, _)| id).collect();
            let new_texts: Vec<&str> = new.iter().map(|&(id, _)| id).collect();
            for (o, n) in pair(&old_texts, &new_texts) {
                if let (Some(&(_, item)), Some(&(id, _))) = (old.get(o), new.get(n)) {
                    renames.push((item, id.to_string()));
                }
            }
        }
    }
    for (item, id) in &renames {
        if let Some(Item::Row(r)) = items.get_mut(*item) {
            r.attrs.set("id", id.as_str());
        }
    }
    renames.len()
}

/// Groups the entries for which `wanted` holds by the anchors before and after them.
fn gaps<'a>(
    entries: impl Iterator<Item = (&'a str, usize)>,
    anchors: &HashSet<&str>,
    wanted: impl Fn(&str) -> bool,
) -> HashMap<Gap<'a>, Vec<(&'a str, usize)>> {
    let mut out: HashMap<Gap<'a>, Vec<(&'a str, usize)>> = HashMap::new();
    let mut before: Option<&'a str> = None;
    let mut open: Vec<(&'a str, usize)> = Vec::new();
    for (id, pos) in entries {
        if anchors.contains(id) {
            if !open.is_empty() {
                out.entry((before, Some(id))).or_default().append(&mut open);
            }
            before = Some(id);
        } else if wanted(id) {
            open.push((id, pos));
        }
    }
    if !open.is_empty() {
        out.entry((before, None)).or_default().append(&mut open);
    }
    out
}

/// Minimum similarity of two texts to be taken for versions of each other.
const SIMILAR: f64 = 0.5;

/// Pairs old and new texts of one gap, keeping their order: all of them in order when their
/// numbers match, otherwise each new text with the most similar old one that follows the last pair.
fn pair(old: &[&str], new: &[&str]) -> Vec<(usize, usize)> {
    if old.len() == new.len() {
        return (0..old.len()).map(|i| (i, i)).collect();
    }
    let mut out = Vec::new();
    let mut from = 0;
    for (n, text) in new.iter().enumerate() {
        let best = old.iter().enumerate().skip(from).map(|(o, t)| (o, similarity(t, text))).max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((o, score)) = best
            && score >= SIMILAR
        {
            out.push((o, n));
            from = o + 1;
        }
    }
    out
}

/// Dice coefficient of the words of two texts (case and punctuation ignored).
fn similarity(a: &str, b: &str) -> f64 {
    let words = |s: &str| -> HashSet<String> { s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect() };
    let (a, b) = (words(a), words(b));
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    2.0 * a.intersection(&b).count() as f64 / (a.len() + b.len()) as f64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Row;
    use crate::status::TranslationStatus;

    fn seg(text: &str) -> Segment {
        Segment { range: 0..0, text: text.into(), comment: None, layout: Layout::Line }
    }

    fn scan(texts: &[&str]) -> Vec<ScannedString> {
        scanned(&texts.iter().map(|t| seg(t)).collect::<Vec<_>>())
    }

    fn rows(texts: &[&str]) -> Vec<Item> {
        texts
            .iter()
            .map(|t| {
                let mut r = Row::new(t, t);
                r.set_translation("de", &format!("de:{t}"), TranslationStatus::Translated);
                Item::Row(r)
            })
            .collect()
    }

    fn ids(items: &[Item]) -> Vec<String> {
        items.iter().filter_map(|i| if let Item::Row(r) = i { Some(r.id().to_string()) } else { None }).collect()
    }

    #[test]
    fn equal_texts_share_a_row() {
        let mut segs = vec![seg("A"), seg("B"), seg("A")];
        segs[2].comment = Some("second".into());
        let s = scanned(&segs);
        assert_eq!(s.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert_eq!(s[0].comment.as_deref(), Some("second"));
        // Code that is also running text is translated, without the comment of the code.
        let code = Segment { comment: Some("Code block".into()), layout: Layout::Verbatim(String::new()), ..seg("A") };
        let s = scanned(&[code.clone(), seg("A"), code.clone(), Segment { text: "x()".into(), ..code }]);
        assert_eq!(
            s.iter().map(|s| (s.id.as_str(), s.comment.as_deref(), s.locked)).collect::<Vec<_>>(),
            [("A", None, false), ("x()", Some("Code block"), true)]
        );
    }

    #[test]
    fn verbatim_lines_get_the_prefix() {
        assert_eq!(verbatim("a\n\n  b", "> ", "\r\n"), "a\r\n>\r\n>   b");
        assert_eq!(verbatim("a", "    ", "\n"), "a");
        let mut s = Segment { comment: Some("Code block".into()), ..seg("x") };
        s.add_comments(&["Keep".into(), "it.".into()]);
        assert_eq!(s.comment.as_deref(), Some("Code block\nKeep it."));
    }

    #[test]
    fn splices_replacements() {
        assert_eq!(splice("Hello world, bye", &[(0..5, "Hallo".into()), (6..11, "Welt".into())]), "Hallo Welt, bye");
        assert_eq!(splice("abc", &[]), "abc");
    }

    #[test]
    fn wraps_like_the_original() {
        let flow = Flow { column: 2, prefix: "  ".into(), width: Some(20), hard_break: "\\".into() };
        let text = "one two three four five six seven";
        let breaks: Vec<usize> = text.match_indices(' ').map(|(i, _)| i).collect();
        let out = wrap(text, &flow, "\n", &breaks, &|_| false);
        assert_eq!(out, "one two three four\n  five six seven");
        // A hard break stays; a line never starts with a word that would begin a block.
        let text = "first - second\nthird";
        let breaks = vec![5, 7];
        let flow = Flow { column: 0, prefix: "> ".into(), width: Some(6), hard_break: "\\".into() };
        let out = wrap(text, &flow, "\r\n", &breaks, &|rest| rest.starts_with("- "));
        assert_eq!(out, "first -\r\n> second\\\r\n> third");
        // Unwrapped originals stay on one line.
        let flow = Flow { width: None, ..Flow::default() };
        assert_eq!(wrap("a b c", &flow, "\n", &[1, 3], &|_| false), "a b c");
    }

    #[test]
    fn rekey_keeps_the_rows_of_changed_texts() {
        // B changed to B2 and D to X, each between unchanged neighbours.
        let mut items = rows(&["A", "B", "C", "D", "E"]);
        let n = rekey(&mut items, &scan(&["A", "B2", "C", "X", "E"]));
        assert_eq!(n, 2);
        assert_eq!(ids(&items), ["A", "B2", "C", "X", "E"]);
        // Different numbers of texts in a gap: only similar ones are paired.
        let mut items = rows(&["A", "The quick brown fox", "C"]);
        let n = rekey(&mut items, &scan(&["A", "Something new", "The quick brown fox jumps", "C"]));
        assert_eq!(n, 1);
        assert_eq!(ids(&items), ["A", "The quick brown fox jumps", "C"]);
        // Rows that were already unused and texts that bring them back are left to the merge.
        let mut items = rows(&["A", "Old", "B"]);
        if let Some(Item::Row(r)) = items.get_mut(1) {
            r.set_status(RowStatus::Unused);
        }
        assert_eq!(rekey(&mut items, &scan(&["A", "New", "B"])), 0);
        let mut items = rows(&["A", "B"]);
        assert_eq!(rekey(&mut items, &scan(&["B", "A"])), 0);
    }

    #[test]
    fn rekey_pairs_texts_of_one_kind() {
        // A paragraph replaced by code, and code by a paragraph: no row is taken over.
        let mut items = rows(&["A", "Para", "B", "let x = 1;", "C"]);
        if let Some(Item::Row(r)) = items.get_mut(3) {
            r.set_locked(true);
            r.attrs.set("notereadonly", "1");
        }
        let code = |t: &str| Segment { comment: Some("Code block".into()), layout: Layout::Verbatim(String::new()), ..seg(t) };
        let new = scanned(&[seg("A"), code("let y = 2;"), seg("B"), seg("New paragraph"), seg("C")]);
        assert_eq!(rekey(&mut items, &new), 0);
        // Changed code keeps its row, and so does a paragraph a translator marked "Do not translate".
        if let Some(Item::Row(r)) = items.get_mut(1) {
            r.set_locked(true);
        }
        let new = scanned(&[seg("A"), seg("Para 2"), seg("B"), code("let x = 2;"), seg("C")]);
        assert_eq!(rekey(&mut items, &new), 2);
        assert_eq!(ids(&items), ["A", "Para 2", "B", "let x = 2;", "C"]);
    }
}
