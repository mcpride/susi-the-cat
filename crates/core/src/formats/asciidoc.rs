//! AsciiDoc documents (`.adoc`, Susi extension `TAsciiDocSource`), translated block by block like
//! Markdown documents, with a line-based reader of the block structure as Asciidoctor reads it.
//!
//! - Segments ([`segments`]): document and section titles, block titles (`.Title`), paragraphs,
//!   admonition paragraphs (`NOTE: …`), list items, terms and descriptions of description lists,
//!   table cells (AsciiDoc cells with the blocks in them), block images
//!   (`image::file.png[Alt text]`) and the attributes that hold texts of Asciidoctor
//!   (`:toc-title:`, `:figure-caption:`, `:description:`, …). A segment is the inline AsciiDoc of
//!   the original (`*bold*`, `` `code` ``, `link:url[text]`, `<<id,text>>`, `{attribute}`) with its
//!   lines joined; hard line breaks (` +` at the end of a line, `[%hardbreaks]`, verses) are line
//!   breaks of the text. Row ids are the texts (see [`super::doc`]).
//! - Not translated as a rule, but rows marked "Do not translate" whose text is written as it is
//!   (see [`super::doc`]): listing, literal and passthrough blocks, blocks and paragraphs in a
//!   verbatim style (`[source]`, `[literal]`, `[stem]`, diagrams), indented (literal) paragraphs,
//!   literal cells (`l|`), CSV and DSV tables, `include::` directives, block macros without alt text
//!   (`image::file.png[]`, `video::…[]`) and the other attribute entries (`:imagesdir: images`).
//!   The comment of the row says what the text is.
//! - Left out: comment blocks and line comments, block attribute lines, the author and revision
//!   lines of the header, conditional preprocessor directives (`ifdef::`, …; the texts in both
//!   branches are read), `toc::[]` and texts without letters.
//! - Directives as in Markdown, in line comments: `// i18n:skip` skips the next text,
//!   `// i18n:comment …` is a comment for the translator of the next text.
//! - Building copies the original and puts the translations in place of the segments; everything
//!   else (markup, code, blank lines, BOM, CRLF) stays as it is. Running text keeps the line style
//!   of the original: wrapped to the width of the paragraph, one sentence per line (if the document
//!   is written so) or a single line, with hard line breaks as in the original. A line is never
//!   broken where AsciiDoc would start a block or read a hard line break; block syntax at the start
//!   of a translation is escaped with `{empty}`, cell separators with `\`. The underline of a
//!   two-line section title gets the length of the translated title. Untranslated texts are
//!   written in the original language.

use std::ops::Range;

use super::ScannedString;
use super::doc::{self, Directive, Flow, Layout, Segment};
use crate::error::{Error, Result};

const BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// An empty attribute reference: put before block syntax, it makes AsciiDoc read text.
const EMPTY: &str = "{empty}";

fn decode(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes.strip_prefix(BOM).unwrap_or(bytes)).map_err(|e| Error::Format(format!("AsciiDoc file is not UTF-8: {e}")))
}

pub fn scan(bytes: &[u8]) -> Result<Vec<ScannedString>> {
    Ok(doc::scanned(&segments(decode(bytes)?)))
}

/// Builds a localized document. `translate(text)` returns the translation of a text or `None`
/// to keep the original.
pub fn build(original: &[u8], translate: &dyn Fn(&str) -> Option<String>) -> Result<Vec<u8>> {
    let text = decode(original)?;
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut replacements: Vec<(Range<usize>, String)> = Vec::new();
    for part in parts(text) {
        let Some(tr) = translate(&part.seg.text) else { continue };
        let tr = tr.replace("\r\n", "\n");
        // The indentation of code is part of it.
        let tr = if part.seg.locked() { tr.trim_end() } else { tr.trim() };
        if tr.is_empty() || tr == part.seg.text {
            continue;
        }
        let out = render(&part, tr, newline);
        if let Kind::Title(Some((underline, c))) = &part.kind {
            replacements.push((underline.clone(), c.to_string().repeat(out.chars().count())));
        }
        replacements.push((part.seg.range.clone(), out));
    }
    replacements.sort_by_key(|(range, _)| range.start);
    let mut out = Vec::with_capacity(original.len() + original.len() / 4);
    if original.starts_with(BOM) {
        out.extend_from_slice(BOM);
    }
    out.extend_from_slice(doc::splice(text, &replacements).as_bytes());
    Ok(out)
}

/// The translatable segments of a document, in document order.
pub fn segments(text: &str) -> Vec<Segment> {
    parts(text).into_iter().map(|p| p.seg).collect()
}

fn parts(text: &str) -> Vec<Part> {
    let mut r = Reader { src: text, out: Vec::new(), skip_next: false, comments: Vec::new(), hardbreaks: false };
    r.blocks(&lines(text), &Ctx { top: true, ..Ctx::default() });
    style(&mut r.out);
    r.out
}

/// A segment with what AsciiDoc needs to write its translation.
#[derive(Debug, Clone)]
struct Part {
    seg: Segment,
    kind: Kind,
    /// Cell separators of the enclosing tables, escaped in the translation.
    seps: String,
    /// Every line break is kept (`[%hardbreaks]`, verse).
    hardbreaks: bool,
    /// The original has more than one line.
    multiline: bool,
    /// Whether the original is written one sentence per line: `Some(true)` if every soft line
    /// break follows the end of a sentence, `Some(false)` if one does not or a line holds more than
    /// one sentence, `None` if the original does not tell.
    ventilated: Option<bool>,
    /// The translation is written one sentence per line.
    sentences: bool,
}

impl Part {
    fn new(seg: Segment, kind: Kind, ctx: &Ctx) -> Self {
        Self { seg, kind, seps: ctx.seps.clone(), hardbreaks: false, multiline: false, ventilated: None, sentences: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// Document or section title; a two-line title has the range and character of its underline.
    Title(Option<(Range<usize>, char)>),
    /// Block title (`.Title`).
    BlockTitle,
    /// Term of a description list.
    Term,
    /// Value of an attribute entry.
    Value,
    /// Block macro (`image::file.png[Alt text]`).
    Macro,
    /// Text that is not translated as a rule (code, literal text, a line of markup).
    Verbatim,
    /// Running text. At the start of a block, block syntax at the start of a translation is
    /// escaped; the continuation lines of list items follow the style of the document.
    Text { block_start: bool, list_item: bool },
}

/// A line of the document without its line end; the first and last line of a table cell can be
/// parts of lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Line {
    start: usize,
    end: usize,
}

fn lines(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    let mut start = 0;
    for l in text.split_inclusive('\n') {
        let content = l.trim_end_matches('\n').trim_end_matches('\r');
        out.push(Line { start, end: start + content.len() });
        start += l.len();
    }
    out
}

/// The text of a line of running text: from `start` (after a list marker or label) to `end`,
/// without the marker of a hard line break at the end of the line.
#[derive(Debug, Clone, Copy)]
struct Piece {
    start: usize,
    end: usize,
    /// End of the line without trailing white space.
    line_end: usize,
    /// The line ends with a hard line break (` +`).
    hard: bool,
}

/// Where the blocks being read are.
#[derive(Debug, Clone, Default)]
struct Ctx {
    /// Top level of the document: two-line section titles and the document header.
    top: bool,
    /// In a verse: every line break of a paragraph is kept.
    verse: bool,
    /// Cell separators of the enclosing tables.
    seps: String,
}

/// State of [`Reader::blocks`] between the lines.
#[derive(Debug, Default)]
struct State {
    attrs: BlockAttrs,
    /// After a list continuation (`+`): the next block belongs to a list item.
    attached: bool,
    /// In the document header, after the document title: author and revision lines.
    header: bool,
    /// A block has been read (the document title is the first block).
    seen_block: bool,
}

/// Block attribute lines before a block (`[source,rust]`, `[%hardbreaks]`, `[cols="1,2"]`).
#[derive(Debug, Default)]
struct BlockAttrs {
    /// The first positional attribute, in lower case.
    style: String,
    /// The language of source code (`[source,rust]`, `[,rust]`).
    language: Option<String>,
    hardbreaks: bool,
    separator: Option<char>,
    format: Option<String>,
}

/// Block styles whose content is not translated: code, literal text, passthrough, formulas,
/// comments and the diagrams of Asciidoctor Diagram.
const VERBATIM_STYLES: &[&str] = &[
    "source",
    "listing",
    "literal",
    "pass",
    "stem",
    "latexmath",
    "asciimath",
    "comment",
    "a2s",
    "actdiag",
    "blockdiag",
    "bpmn",
    "bytefield",
    "d2",
    "dbml",
    "ditaa",
    "dpic",
    "erd",
    "gnuplot",
    "graphviz",
    "lilypond",
    "mermaid",
    "msc",
    "nomnoml",
    "nwdiag",
    "packetdiag",
    "pikchr",
    "plantuml",
    "rackdiag",
    "seqdiag",
    "smcat",
    "structurizr",
    "svgbob",
    "symbolator",
    "syntrax",
    "tikz",
    "umlet",
    "vega",
    "vegalite",
    "wavedrom",
];

impl BlockAttrs {
    /// Adds the attributes of a block attribute line (`inner` is the text between the brackets).
    fn add(&mut self, inner: &str) {
        if inner.starts_with('[') {
            return; // block anchor [[id]]
        }
        let mut positional = inner.split(',').map(str::trim);
        let first = positional.next().unwrap_or_default();
        if !first.contains('=') {
            let style = first.get(..first.find(['.', '#', '%']).unwrap_or(first.len())).unwrap_or_default();
            if !style.is_empty() {
                self.style = style.to_ascii_lowercase();
            }
        }
        if let Some(language) = positional.next().filter(|l| !l.is_empty() && !l.contains('='))
            && (self.style == "source" || first.is_empty())
        {
            self.language = Some(language.to_string());
        }
        self.hardbreaks |= inner.contains("hardbreaks");
        if let Some(sep) = named(inner, "separator").and_then(|v| v.chars().next()) {
            self.separator = Some(sep);
        }
        if let Some(format) = named(inner, "format") {
            self.format = Some(format.to_ascii_lowercase());
        }
    }

    fn verbatim(&self) -> bool {
        VERBATIM_STYLES.contains(&self.style.as_str())
    }

    /// What the content of a verbatim block (`d`) or paragraph (`None`) is, for the comment of
    /// its row; `None` for comments and blocks whose content is read as blocks. `language`: of
    /// source code, also from a fence (```` ```rust ````).
    fn verbatim_what(&self, d: Option<Delim>, language: Option<&str>) -> Option<String> {
        let code = || language.map_or_else(|| "Code block".to_string(), |l| format!("Code block ({l})"));
        let style = self.style.as_str();
        Some(match style {
            "comment" => return None,
            "source" => code(),
            "listing" => "Listing block".to_string(),
            "literal" if d.is_none() => "Literal paragraph".to_string(),
            "literal" => "Literal block".to_string(),
            "pass" => "Passthrough block".to_string(),
            "stem" => "Formula".to_string(),
            "latexmath" | "asciimath" => format!("Formula ({style})"),
            _ if self.verbatim() => format!("Diagram ({style})"),
            _ => match d? {
                Delim::Listing if language.is_none() => "Listing block".to_string(),
                Delim::Listing | Delim::Fenced => code(),
                Delim::Literal => "Literal block".to_string(),
                Delim::Pass => "Passthrough block".to_string(),
                _ => return None,
            },
        })
    }
}

/// The value of the named attribute `name=value` or `name="value"` in an attribute list.
fn named<'s>(inner: &'s str, name: &str) -> Option<&'s str> {
    let at = inner.find(&format!("{name}="))?;
    let value = inner.get(at + name.len() + 1..)?;
    match value.strip_prefix(['"', '\'']) {
        Some(quoted) => quoted.split(['"', '\'']).next(),
        None => value.split(',').next().map(str::trim),
    }
}

struct Reader<'a> {
    src: &'a str,
    out: Vec<Part>,
    /// `// i18n:skip`: the next text is not translated.
    skip_next: bool,
    /// `// i18n:comment …` for the next text.
    comments: Vec<String>,
    /// The attribute `hardbreaks-option` is set: every line break of running text is kept.
    hardbreaks: bool,
}

impl<'a> Reader<'a> {
    /// A line without the white space at its end (Asciidoctor removes it).
    fn text(&self, l: Line) -> &'a str {
        self.src.get(l.start..l.end).unwrap_or_default().trim_end()
    }

    /// Reads the blocks in `lines`.
    fn blocks(&mut self, lines: &[Line], ctx: &Ctx) {
        let mut st = State::default();
        let mut i = 0;
        while let Some(&l) = lines.get(i) {
            if self.text(l).trim_start().is_empty() {
                st.header = false;
                i += 1;
                continue;
            }
            let next = match self.meta_line(lines, i, ctx, &mut st) {
                Some(next) => next,
                None => self.block(lines, i, ctx, &mut st),
            };
            i = next.max(i + 1);
        }
    }

    /// Lines between the blocks: preprocessor directives, comments, block attributes and titles,
    /// attribute entries, header lines and list continuations. Returns the index of the next line,
    /// `None` at the start of a block.
    fn meta_line(&mut self, lines: &[Line], i: usize, ctx: &Ctx, st: &mut State) -> Option<usize> {
        let l = *lines.get(i)?;
        let t = self.text(l);
        if preprocessor(t) {
            if t.starts_with("include::") {
                self.verbatim(&[l], "Include directive".to_string(), ctx);
            }
            return Some(i + 1);
        }
        if delimiter(t) == Some(Delim::Comment) {
            return Some(self.closing(lines, i, t) + 1);
        }
        if let Some(body) = line_comment(t) {
            match doc::directive(body) {
                Some(Directive::Skip) => self.skip_next = true,
                Some(Directive::Comment(c)) => self.comments.push(c),
                None => {}
            }
            return Some(i + 1);
        }
        if let Some(inner) = attribute_line(t) {
            st.attrs.add(inner);
            return Some(i + 1);
        }
        if block_title(t) {
            self.line_part(l.start + 1..l.start + t.len(), Kind::BlockTitle, ctx);
            return Some(i + 1);
        }
        if let Some(next) = self.attribute(lines, i, ctx) {
            return Some(next);
        }
        if st.header {
            return Some(i + 1);
        }
        if t == "+" {
            st.attached = true;
            return Some(i + 1);
        }
        None
    }

    /// Reads the block that starts at `lines[i]`; returns the index of the line after it.
    fn block(&mut self, lines: &[Line], i: usize, ctx: &Ctx, st: &mut State) -> usize {
        let attrs = std::mem::take(&mut st.attrs);
        let attached = std::mem::take(&mut st.attached);
        let first = !std::mem::replace(&mut st.seen_block, true);
        let Some(&l) = lines.get(i) else { return i + 1 };
        let t = self.text(l);
        if let Some((level, next)) = self.section_title(lines, i, ctx) {
            st.header = ctx.top && first && level == 0;
            return next;
        }
        if let Some(d) = delimiter(t) {
            return self.delimited(lines, i, d, &attrs, ctx);
        }
        if thematic_break(t) {
            return i + 1;
        }
        if let Some((name, attrlist)) = block_macro(t) {
            if name == "image" && has_words(t.get(attrlist).unwrap_or_default()) {
                self.line_part(l.start..l.start + t.len(), Kind::Macro, ctx);
            } else if name != "toc" {
                let what = match name {
                    "image" => "Image".to_string(),
                    "video" => "Video".to_string(),
                    "audio" => "Audio".to_string(),
                    _ => format!("Block macro ({name})"),
                };
                self.verbatim(&[l], what, ctx);
            }
            return i + 1;
        }
        if list_marker(t).is_some() {
            return self.list_item(lines, i, ctx);
        }
        if dlist(t).is_some() {
            return self.dlist_item(lines, i, ctx);
        }
        if t.starts_with([' ', '\t']) {
            let end = self.text_end(lines, i, false);
            self.literal_paragraph(lines.get(i..end).unwrap_or_default(), ctx);
            return end;
        }
        self.paragraph(lines, i, ctx, &attrs, attached)
    }

    /// An indented paragraph: literal text without the indentation its lines have in common.
    fn literal_paragraph(&mut self, body: &[Line], ctx: &Ctx) {
        let indent = |l: &Line| {
            let t = self.text(*l);
            t.len() - t.trim_start_matches([' ', '\t']).len()
        };
        let common = body.iter().map(indent).min().unwrap_or(0);
        let body: Vec<Line> = body.iter().map(|l| Line { start: l.start + common, end: l.end.max(l.start + common) }).collect();
        self.verbatim(&body, "Literal paragraph".to_string(), ctx);
    }

    /// A section title at `lines[i]`: its level and the index of the line after it.
    fn section_title(&mut self, lines: &[Line], i: usize, ctx: &Ctx) -> Option<(usize, usize)> {
        let l = *lines.get(i)?;
        let t = self.text(l);
        if ctx.top
            && let Some(&u) = lines.get(i + 1)
            && let Some(c) = setext_underline(t, self.text(u))
        {
            let underline = u.start..u.start + self.text(u).len();
            self.line_part(l.start..l.start + t.len(), Kind::Title(Some((underline, c))), ctx);
            return Some((SETEXT_UNDERLINES.find(c).unwrap_or(1), i + 2));
        }
        let (level, title) = atx_title(t)?;
        self.line_part(l.start + title.start..l.start + title.end, Kind::Title(None), ctx);
        Some((level, i + 1))
    }

    /// Index of the line `close` that ends the block opened at `lines[i]`, or the number of lines.
    fn closing(&self, lines: &[Line], i: usize, close: &str) -> usize {
        lines.iter().skip(i + 1).position(|l| self.text(*l) == close).map_or(lines.len(), |p| i + 1 + p)
    }

    fn delimited(&mut self, lines: &[Line], i: usize, d: Delim, attrs: &BlockAttrs, ctx: &Ctx) -> usize {
        let open = lines.get(i).map_or("", |l| self.text(*l));
        let c = self.closing(lines, i, if d == Delim::Fenced { "```" } else { open });
        let body = lines.get(i + 1..c).unwrap_or_default();
        let fence = open.trim_start_matches('`').split([',', ' ']).next().filter(|l| d == Delim::Fenced && !l.is_empty());
        if let Some(what) = attrs.verbatim_what(Some(d), fence.or(attrs.language.as_deref())) {
            self.verbatim(body, what, ctx);
        } else if !attrs.verbatim() {
            match d {
                Delim::Table(sep) => self.table(body, sep, attrs, ctx),
                Delim::Example | Delim::Sidebar | Delim::Quote | Delim::Open => {
                    self.blocks(body, &Ctx { top: false, verse: attrs.style == "verse", seps: ctx.seps.clone() });
                }
                _ => {}
            }
        }
        c + 1
    }

    /// A table in PSV format: the content of every cell is read as blocks (as in an AsciiDoc
    /// cell; in other cells it is a paragraph anyway).
    fn table(&mut self, body: &[Line], sep: char, attrs: &BlockAttrs, ctx: &Ctx) {
        if matches!(sep, ',' | ':') || matches!(attrs.format.as_deref(), Some("csv" | "dsv" | "tsv")) {
            let format = attrs.format.as_deref().unwrap_or(if sep == ':' { "dsv" } else { "csv" });
            self.verbatim(body, format!("{} table", format.to_ascii_uppercase()), ctx);
            return;
        }
        let sep = attrs.separator.unwrap_or(sep);
        let mut seps = ctx.seps.clone();
        seps.push(sep);
        let inner = Ctx { top: false, verse: false, seps };
        for (mut cell, style) in self.cells(body, sep) {
            // Asciidoctor strips the text of a cell.
            if let Some(first) = cell.iter_mut().find(|l| !self.text(**l).trim_start().is_empty()) {
                let t = self.src.get(first.start..first.end).unwrap_or_default();
                first.start += t.len() - t.trim_start().len();
            }
            if style == Some('l') {
                self.verbatim(&cell, "Literal cell".to_string(), &inner);
            } else {
                self.blocks(&cell, &inner);
            }
        }
    }

    /// The cells of a table: their lines (the first and last can be parts of lines) and their
    /// style (`a`, `l`, …). A cell starts at a separator; a cell specifier (`2+`, `.^a`) stands
    /// before it, at the start of the line or after white space.
    fn cells(&self, body: &[Line], sep: char) -> Vec<(Vec<Line>, Option<char>)> {
        let mut cells: Vec<(Vec<Line>, Option<char>)> = Vec::new();
        for &l in body {
            let t = self.text(l);
            let at = separators(t, sep);
            if at.is_empty() || line_comment(t).is_some() {
                if let Some(cell) = cells.last_mut() {
                    cell.0.push(l);
                }
                continue;
            }
            let mut from = 0;
            for (k, &p) in at.iter().enumerate() {
                let chunk = t.get(from..p).unwrap_or_default();
                let (end, spec) = match cell_spec(chunk.trim_start()) {
                    Some(spec) if k == 0 => (from, spec),
                    _ => end_spec(chunk).map_or((p, None), |(e, spec)| (from + e, spec)),
                };
                if let Some(cell) = cells.last_mut()
                    && (k > 0 || end > from)
                {
                    cell.0.push(Line { start: l.start + from, end: l.start + end });
                }
                cells.push((Vec::new(), spec));
                from = p + sep.len_utf8();
            }
            if let Some(cell) = cells.last_mut() {
                cell.0.push(Line { start: l.start + from, end: l.start + t.len() });
            }
        }
        cells
    }

    fn list_item(&mut self, lines: &[Line], i: usize, ctx: &Ctx) -> usize {
        let end = self.text_end(lines, i, true);
        let (Some(&l), Some(body)) = (lines.get(i), lines.get(i..end)) else { return end };
        let t = self.text(l);
        let at = list_marker(t).unwrap_or_default();
        let at = at + checkbox(t.get(at..).unwrap_or_default());
        let pieces = self.pieces(body, l.start + at, self.hardbreaks);
        self.text_part(&pieces, ctx, Kind::Text { block_start: false, list_item: true }, self.hardbreaks);
        end
    }

    /// A description list item: the term and the description on the same or the next lines.
    fn dlist_item(&mut self, lines: &[Line], i: usize, ctx: &Ctx) -> usize {
        let Some(&l) = lines.get(i) else { return i + 1 };
        let t = self.text(l);
        let Some((term, description)) = dlist(t) else { return i + 1 };
        self.line_part(l.start + term.start..l.start + term.end, Kind::Term, ctx);
        let next = lines.get(i + 1).filter(|n| continues_text(self.text(**n), true));
        let (from, start, block_start) = match (description, next) {
            (Some(at), _) => (i, l.start + at, false),
            (None, Some(n)) => (i + 1, n.start, true),
            (None, None) => return i + 1,
        };
        let end = self.text_end(lines, from, true);
        let pieces = self.pieces(lines.get(from..end).unwrap_or_default(), start, self.hardbreaks);
        self.text_part(&pieces, ctx, Kind::Text { block_start, list_item: true }, self.hardbreaks);
        end
    }

    fn paragraph(&mut self, lines: &[Line], i: usize, ctx: &Ctx, attrs: &BlockAttrs, list: bool) -> usize {
        let end = self.text_end(lines, i, list);
        let (Some(&l), Some(body)) = (lines.get(i), lines.get(i..end)) else { return end };
        if attrs.verbatim() {
            if let Some(what) = attrs.verbatim_what(None, attrs.language.as_deref()) {
                self.verbatim(body, what, ctx);
            }
            return end;
        }
        let t = self.text(l);
        if t == ">" || t.starts_with("> ") {
            self.quote(body, ctx);
            return end;
        }
        let label = admonition(t).unwrap_or_default();
        let hardbreaks = attrs.hardbreaks || self.hardbreaks || ctx.verse || attrs.style == "verse";
        let pieces = self.pieces(body, l.start + label, hardbreaks);
        // After an admonition label, too, `Term:: Text` would be a description list.
        self.text_part(&pieces, ctx, Kind::Text { block_start: true, list_item: false }, hardbreaks);
        end
    }

    /// A Markdown-style quote (`> …`): its lines without the markers are read as blocks; an
    /// attribution (`> -- Author`) in the last line stays.
    fn quote(&mut self, body: &[Line], ctx: &Ctx) {
        let mut inner: Vec<Line> = body
            .iter()
            .map(|&l| {
                let t = self.text(l);
                let marker = if t.starts_with("> ") { 2 } else { usize::from(t == ">") };
                Line { start: l.start + marker, end: l.end }
            })
            .collect();
        if inner.last().is_some_and(|l| self.text(*l).starts_with("-- ")) {
            inner.pop();
        }
        self.blocks(&inner, &Ctx { top: false, verse: false, seps: ctx.seps.clone() });
    }

    /// An attribute entry (`:name: value`, continued on the next lines by ` \`). The value of an
    /// attribute that holds a text of Asciidoctor is translated. Returns the index of the next line.
    fn attribute(&mut self, lines: &[Line], i: usize, ctx: &Ctx) -> Option<usize> {
        let l = *lines.get(i)?;
        let t = self.text(l);
        let (name, value) = attribute_entry(t)?;
        let continued = lines.iter().skip(i).take_while(|l| self.text(**l).ends_with(" \\")).count();
        let bare = name.trim_start_matches('!').trim_end_matches('!');
        if matches!(bare, "hardbreaks-option" | "hardbreaks") {
            self.hardbreaks = !name.starts_with('!') && !name.ends_with('!');
        }
        if let Some(value) = value {
            if continued == 0 && translatable_attribute(bare) {
                self.line_part(l.start + value.start..l.start + value.end, Kind::Value, ctx);
            } else if t.get(value).is_some_and(|v| v.chars().any(char::is_alphabetic)) {
                // The whole entry: its name tells what the value is.
                self.verbatim(lines.get(i..=i + continued).unwrap_or_default(), "Attribute entry".to_string(), ctx);
            }
        }
        Some(i + continued + 1)
    }

    /// Index of the line after running text that starts at `lines[i]`; `list`: in a list, where a
    /// list item ends the text.
    fn text_end(&self, lines: &[Line], i: usize, list: bool) -> usize {
        i + 1 + lines.iter().skip(i + 1).take_while(|l| continues_text(self.text(**l), list)).count()
    }

    /// The pieces of running text in `lines`, the first from `start`.
    fn pieces(&self, lines: &[Line], start: usize, hardbreaks: bool) -> Vec<Piece> {
        let last = lines.len().saturating_sub(1);
        lines
            .iter()
            .enumerate()
            .map(|(k, &l)| {
                let t = self.text(l);
                let line_end = l.start + t.len();
                let from = if k == 0 { start.clamp(l.start, line_end) } else { l.start };
                let content = self.src.get(from..line_end).unwrap_or_default();
                let start = from + (content.len() - content.trim_start().len());
                let hard = k < last && !hardbreaks && t.ends_with(" +");
                let end = if hard { l.start + t.get(..t.len() - 1).unwrap_or_default().trim_end().len() } else { line_end };
                Piece { start, end: end.max(start), line_end, hard }
            })
            .collect()
    }

    /// Adds running text made of `pieces`.
    fn text_part(&mut self, pieces: &[Piece], ctx: &Ctx, kind: Kind, hardbreaks: bool) {
        let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else { return };
        let texts: Vec<&str> = pieces.iter().map(|p| self.src.get(p.start..p.end).unwrap_or_default()).collect();
        let mut text = String::with_capacity(last.end.saturating_sub(first.start));
        for (k, t) in texts.iter().enumerate() {
            if k > 0 {
                text.push(if hardbreaks || pieces.get(k - 1).is_some_and(|b| b.hard) { '\n' } else { ' ' });
            }
            text.push_str(t);
        }
        if !has_words(&text) {
            return;
        }
        let ventilated = if hardbreaks { None } else { ventilated(pieces, &texts) };
        let seg = Segment { range: first.start..last.end, text, comment: None, layout: Layout::Flow(self.flow(pieces, hardbreaks)) };
        let part = Part { hardbreaks, multiline: pieces.len() > 1, ventilated, ..Part::new(seg, kind, ctx) };
        self.push(part);
    }

    /// Layout of running text in the original.
    fn flow(&self, pieces: &[Piece], hardbreaks: bool) -> Flow {
        let src = self.src;
        let start = pieces.first().map_or(0, |p| p.start);
        let end = pieces.last().map_or(start, |p| p.end);
        let first = line_start(src, start);
        let lead = src.get(first..start).unwrap_or_default();
        let prefix = match pieces.get(1) {
            Some(p) => src.get(line_start(src, p.start)..p.start).unwrap_or_default().to_string(),
            // Indentation and quote markers.
            None => lead.chars().take_while(|&c| c.is_whitespace() || c == '>').collect(),
        };
        let soft = !hardbreaks && pieces.iter().rev().skip(1).any(|p| !p.hard);
        let last = src.get(end..).and_then(|s| s.find('\n')).map_or(src.len(), |p| end + p);
        let width = soft.then(|| src.get(first..last).unwrap_or_default().lines().map(|l| l.trim_end().chars().count()).max()).flatten();
        let hard_break = match pieces.iter().find(|p| p.hard) {
            _ if hardbreaks => String::new(),
            Some(p) => src.get(p.end..p.line_end).unwrap_or(" +").to_string(),
            None => " +".to_string(),
        };
        Flow { column: lead.chars().count(), prefix, width, hard_break }
    }

    /// Adds a single line of text, such as a title.
    fn line_part(&mut self, range: Range<usize>, kind: Kind, ctx: &Ctx) {
        let raw = self.src.get(range.clone()).unwrap_or_default();
        let text = raw.trim();
        if !has_words(text) {
            return;
        }
        let start = range.start + (raw.len() - raw.trim_start().len());
        let seg = Segment { range: start..start + text.len(), text: text.to_string(), comment: None, layout: Layout::Line };
        self.push(Part::new(seg, kind, ctx));
    }

    /// Adds text that is not translated as a rule (code, literal text, a line of markup), `what`
    /// it is for the comment of the row: `lines` as they are, without the white space at their
    /// ends and the blank lines around them.
    fn verbatim(&mut self, lines: &[Line], what: String, ctx: &Ctx) {
        let filled: Vec<Line> = lines.iter().copied().filter(|l| !self.text(*l).trim().is_empty()).collect();
        let (Some(first), Some(last)) = (filled.first(), filled.last()) else { return };
        let lines = lines.iter().copied().skip_while(|l| l.start < first.start).take_while(|l| l.start <= last.start);
        let text = lines.map(|l| self.text(l)).collect::<Vec<_>>().join("\n");
        if !text.chars().any(char::is_alphabetic) {
            return;
        }
        // The lines after the first start with the prefix of the next line with text (a blank
        // line in a quote has only `>`).
        let lead = |l: &Line| self.src.get(line_start(self.src, l.start)..l.start).unwrap_or_default();
        let prefix = match filled.get(1) {
            Some(next) => lead(next).to_string(),
            None => lead(first).chars().take_while(|&c| c.is_whitespace() || c == '>').collect(),
        };
        let seg = Segment { range: first.start..last.start + self.text(*last).len(), text, comment: Some(what), layout: Layout::Verbatim(prefix) };
        self.push(Part::new(seg, Kind::Verbatim, ctx));
    }

    fn push(&mut self, mut part: Part) {
        if std::mem::take(&mut self.skip_next) {
            return;
        }
        part.seg.add_comments(&std::mem::take(&mut self.comments));
        self.out.push(part);
    }
}

/// Whether running text (`pieces` with their `texts`) is written one sentence per line (see
/// [`Part::ventilated`]).
fn ventilated(pieces: &[Piece], texts: &[&str]) -> Option<bool> {
    if texts.iter().any(|t| !sentence_breaks(t, &break_points(t)).is_empty()) {
        return Some(false);
    }
    let soft: Vec<bool> = pieces
        .iter()
        .zip(texts.windows(2))
        .filter(|(p, _)| !p.hard)
        .map(|(_, w)| match w {
            [t, next] => ends_sentence(t, true) && !next.starts_with(char::is_lowercase),
            _ => true,
        })
        .collect();
    if soft.is_empty() { None } else { Some(soft.iter().all(|&s| s)) }
}

/// Line style of the document: one sentence per line if more texts are written so than not;
/// continuation lines of list items indented to the text if they are in the first list item with
/// more than one line.
fn style(parts: &mut [Part]) {
    let yes = parts.iter().filter(|p| p.ventilated == Some(true)).count();
    let no = parts.iter().filter(|p| p.ventilated == Some(false)).count();
    let aligned = parts
        .iter()
        .find_map(|p| match (&p.kind, &p.seg.layout) {
            (Kind::Text { list_item: true, .. }, Layout::Flow(f)) if p.multiline => Some(f.column > 0 && f.prefix.chars().count() >= f.column),
            _ => None,
        })
        .unwrap_or(false);
    for p in parts.iter_mut() {
        let Layout::Flow(f) = &mut p.seg.layout else { continue };
        // Cells written on one line stay on one line.
        let cell = !p.seps.is_empty() && p.ventilated.is_none();
        p.sentences = yes > no && !p.hardbreaks && !cell && p.ventilated != Some(false);
        if aligned && !p.multiline && matches!(p.kind, Kind::Text { list_item: true, .. }) {
            let pad = f.column.saturating_sub(f.prefix.chars().count());
            f.prefix.push_str(&" ".repeat(pad));
        }
    }
}

fn line_start(src: &str, at: usize) -> usize {
    src.get(..at).and_then(|s| s.rfind('\n')).map_or(0, |p| p + 1)
}

/// Delimiters of blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delim {
    Open,
    Listing,
    Literal,
    Example,
    Sidebar,
    Quote,
    Pass,
    Comment,
    Fenced,
    /// A table with the first character of its delimiter: `|` and `!` (PSV), `,` (CSV), `:` (DSV).
    Table(char),
}

fn delimiter(t: &str) -> Option<Delim> {
    if t == "--" {
        return Some(Delim::Open);
    }
    if t.starts_with("```") {
        return Some(Delim::Fenced);
    }
    let first = t.chars().next()?;
    if t.len() < 4 {
        return None;
    }
    if matches!(first, '|' | '!' | ',' | ':') && t.get(1..).is_some_and(|r| r.chars().all(|c| c == '=')) {
        return Some(Delim::Table(first));
    }
    if !t.chars().all(|c| c == first) {
        return None;
    }
    match first {
        '-' => Some(Delim::Listing),
        '.' => Some(Delim::Literal),
        '=' => Some(Delim::Example),
        '*' => Some(Delim::Sidebar),
        '_' => Some(Delim::Quote),
        '+' => Some(Delim::Pass),
        '/' => Some(Delim::Comment),
        _ => None,
    }
}

/// `include::`, `ifdef::`, `ifndef::`, `ifeval::` and `endif::`.
fn preprocessor(t: &str) -> bool {
    ["include::", "ifdef::", "ifndef::", "ifeval::", "endif::"].iter().any(|d| t.starts_with(d)) && t.ends_with(']')
}

/// The text of a line comment (`// …`, not `///`).
fn line_comment(t: &str) -> Option<&str> {
    t.strip_prefix("//").filter(|r| !r.starts_with('/'))
}

/// The text between the brackets of a block attribute line (`[source,rust]`, `[[id]]`, `[#id]`).
fn attribute_line(t: &str) -> Option<&str> {
    let inner = t.strip_prefix('[')?.strip_suffix(']')?;
    (inner.is_empty() || inner.starts_with(|c: char| c.is_alphanumeric() || "_.#%{,\"'[".contains(c))).then_some(inner)
}

/// `.Title`, not `. item` or `....`.
fn block_title(t: &str) -> bool {
    t.strip_prefix('.').is_some_and(|r| r.starts_with(|c: char| !matches!(c, ' ' | '\t' | '.')))
}

/// An attribute entry: its name (with `!` if it unsets the attribute) and the range of its value.
fn attribute_entry(t: &str) -> Option<(&str, Option<Range<usize>>)> {
    let rest = t.strip_prefix(':')?;
    let name = rest.get(..rest.find(':')?)?;
    if !name.trim_start_matches('!').starts_with(|c: char| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let after = rest.get(name.len() + 1..)?;
    let value = after.trim_start_matches([' ', '\t']);
    if value.len() == after.len() && !after.is_empty() {
        return None;
    }
    Some((name, (!value.is_empty()).then(|| t.len() - value.len()..t.len())))
}

/// Attributes of Asciidoctor that hold texts of the document: captions, labels, titles.
fn translatable_attribute(name: &str) -> bool {
    matches!(name, "description" | "keywords" | "toc-title" | "preface-title" | "untitled-label" | "version-label" | "last-update-label" | "manname-title")
        || ["-caption", "-refsig", "-signifier"].iter().any(|s| name.ends_with(s))
}

/// Characters of the underlines of two-line section titles, by level.
const SETEXT_UNDERLINES: &str = "=-~^+";

/// The character of the underline of a two-line section title, if `underline` is one for `title`:
/// as long as the title (one character more or less).
fn setext_underline(title: &str, underline: &str) -> Option<char> {
    let c = underline.chars().next().filter(|c| SETEXT_UNDERLINES.contains(*c))?;
    let n = underline.chars().count();
    let fits = n >= 2 && underline.chars().all(|x| x == c) && title.chars().count().abs_diff(n) < 2;
    (fits && !title.starts_with(['.', ' ', '\t']) && title.chars().any(char::is_alphanumeric)).then_some(c)
}

/// A section title `== Title` (or `## Title`): its level and the range of the title.
fn atx_title(t: &str) -> Option<(usize, Range<usize>)> {
    let c = t.chars().next().filter(|c| matches!(c, '=' | '#'))?;
    let rest = t.trim_start_matches(c);
    let level = t.len() - rest.len();
    let title = rest.trim_start_matches([' ', '\t']);
    if level > 6 || title.len() == rest.len() || title.is_empty() {
        return None;
    }
    let start = t.len() - title.len();
    let marker = t.get(..level)?;
    let title = title.strip_suffix(marker).filter(|s| s.ends_with([' ', '\t'])).map_or(title, str::trim_end);
    Some((level - 1, start..start + title.len()))
}

/// `'''`, `<<<` and the thematic breaks of Markdown.
fn thematic_break(t: &str) -> bool {
    let uniform = |c: char| t.len() >= 3 && t.chars().all(|x| x == c);
    uniform('\'') || uniform('<') || matches!(t, "---" | "***" | "___" | "- - -" | "* * *" | "_ _ _")
}

/// A block macro `name::target[attributes]`: its name and the range of its attribute list.
fn block_macro(t: &str) -> Option<(&str, Range<usize>)> {
    let sep = t.find("::")?;
    let name = t.get(..sep)?;
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    if !name.starts_with(|c: char| c.is_alphanumeric() || c == '_') || !name.chars().all(word) || t.get(sep + 2..)?.starts_with([' ', '\t']) {
        return None;
    }
    let open = sep + 2 + t.get(sep + 2..)?.find('[')?;
    t.ends_with(']').then(|| (name, open + 1..t.len() - 1))
}

/// Offset of the text of a list item (`* `, `- `, `. `, `1. `, `a. `, `iv) `, `<1> `).
fn list_marker(t: &str) -> Option<usize> {
    let rest = t.trim_start_matches([' ', '\t']);
    let marker = marker_len(rest, rest.len() == t.len())?;
    let after = rest.get(marker..)?;
    let text = after.trim_start_matches([' ', '\t']);
    (text.len() < after.len() && !text.is_empty()).then_some(t.len() - text.len())
}

/// Length of the list marker at the start of `s`; callouts (`<1>`) only at the start of a line.
fn marker_len(s: &str, callout: bool) -> Option<usize> {
    let first = s.chars().next()?;
    let run = s.chars().take_while(|&c| c == first).count();
    match first {
        '-' => (run == 1).then_some(1),
        '*' | '.' | '•' => (run <= 5).then_some(run * first.len_utf8()),
        '<' if callout => {
            let inner = s.get(1..s.find('>')?)?;
            (inner == "." || !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit())).then_some(inner.len() + 2)
        }
        c if c.is_ascii_digit() => {
            let digits = s.chars().take_while(char::is_ascii_digit).count();
            s.get(digits..)?.starts_with('.').then_some(digits + 1)
        }
        c if c.is_ascii_alphabetic() => {
            let roman = s.chars().take_while(|c| "ivxIVX".contains(*c)).count();
            if roman > 0 && s.get(roman..)?.starts_with(')') {
                return Some(roman + 1);
            }
            s.get(1..)?.starts_with('.').then_some(2)
        }
        _ => None,
    }
}

/// Length of the check box of a checklist item (`[ ]`, `[x]`, `[*]`) at the start of its text.
fn checkbox(s: &str) -> usize {
    let boxed = ["[ ]", "[x]", "[*]"].iter().any(|b| s.starts_with(b));
    if boxed && s.get(3..).is_some_and(|r| r.starts_with([' ', '\t']) && !r.trim().is_empty()) { 3 } else { 0 }
}

/// A description list item `term:: description` (also `:::`, `::::`, `;;`): the range of the
/// term and the offset of the description, if it is on the same line.
fn dlist(t: &str) -> Option<(Range<usize>, Option<usize>)> {
    let lead = t.len() - t.trim_start_matches([' ', '\t']).len();
    for p in lead + 1..t.len() {
        let Some(rest) = t.get(p..) else { continue };
        let max = if rest.starts_with(";;") { 2 } else { rest.bytes().take_while(|&c| c == b':').count().min(4) };
        for n in (2..=max).rev() {
            let after = rest.get(n..).unwrap_or_default();
            if after.is_empty() || after.starts_with([' ', '\t']) {
                let term = t.get(lead..p)?.trim_end();
                let description = after.trim_start_matches([' ', '\t']);
                return Some((lead..lead + term.len(), (!description.is_empty()).then_some(t.len() - description.len())));
            }
        }
    }
    None
}

/// Offset of the text of an admonition paragraph (`NOTE: `).
fn admonition(t: &str) -> Option<usize> {
    ["NOTE", "TIP", "IMPORTANT", "WARNING", "CAUTION"].iter().find_map(|label| {
        let after = t.strip_prefix(label)?.strip_prefix(':')?;
        let text = after.trim_start_matches([' ', '\t']);
        (text.len() < after.len()).then_some(t.len() - text.len())
    })
}

/// Whether the line after running text still belongs to it; `list`: list items end it.
fn continues_text(t: &str, list: bool) -> bool {
    let ends = t.trim_start().is_empty() || t == "+" || delimiter(t).is_some() || attribute_line(t).is_some() || line_comment(t).is_some() || preprocessor(t);
    !ends && !(list && (list_marker(t).is_some() || dlist(t).is_some()))
}

/// Whether a text has words: letters outside attribute references, and is not an emoji
/// (`:bulb:`).
fn has_words(text: &str) -> bool {
    let emoji = text.len() > 2
        && text.starts_with(':')
        && text.ends_with(':')
        && text.get(1..text.len() - 1).is_some_and(|s| s.chars().all(|c| c.is_alphanumeric() || "_+-".contains(c)));
    !emoji && letters(text) > 0
}

/// Positions of the unescaped separators in a line of a table.
fn separators(t: &str, sep: char) -> Vec<usize> {
    t.match_indices(sep).map(|(p, _)| p).filter(|&p| !t.get(..p).is_some_and(|b| b.ends_with('\\'))).collect()
}

/// The style of a cell specifier (`2+`, `.3+^.^a`, `3*`, `h`; empty is valid), `None` if `s` is
/// none.
fn cell_spec(s: &str) -> Option<Option<char>> {
    let mut rest = s;
    let num = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    if rest.get(..num).is_some_and(|n| n.contains(|c: char| c.is_ascii_digit())) && rest.get(num..).is_some_and(|r| r.starts_with(['*', '+'])) {
        rest = rest.get(num + 1..)?;
    }
    if let Some(r) = rest.strip_prefix(['<', '^', '>']) {
        rest = r;
    }
    if let Some(r) = rest.strip_prefix('.').and_then(|r| r.strip_prefix(['<', '^', '>'])) {
        rest = r;
    }
    let style = rest.chars().next().filter(char::is_ascii_lowercase);
    if style.is_some() {
        rest = rest.get(1..)?;
    }
    rest.is_empty().then_some(style)
}

/// A cell specifier at the end of the text before a separator, after white space: where the
/// text ends and the style of the next cell.
fn end_spec(chunk: &str) -> Option<(usize, Option<char>)> {
    let (before, token) = chunk.rsplit_once([' ', '\t'])?;
    if token.is_empty() {
        return None;
    }
    let style = cell_spec(token)?;
    Some((before.trim_end_matches([' ', '\t']).len(), style))
}

fn render(part: &Part, tr: &str, newline: &str) -> String {
    let flow = match &part.seg.layout {
        Layout::Flow(flow) => flow,
        Layout::Verbatim(prefix) => return doc::verbatim(&escape_separators(tr, &part.seps), prefix, newline),
        Layout::Line | Layout::Cell => return escape_separators(&single_line(part, tr), &part.seps),
    };
    let mut tr = escape_separators(tr, &part.seps);
    if !part.seps.is_empty() && ends_with_cell_spec(&tr) {
        tr.push_str(EMPTY);
    }
    if matches!(part.kind, Kind::Text { block_start: true, .. }) && starts_block(&tr) {
        tr = escape_dlist(&tr);
        if starts_block(&tr) {
            tr.insert_str(0, EMPTY);
        }
    }
    let points = break_points(&tr);
    if part.sentences {
        // A width of 0 breaks the line at every sentence end.
        let flow = Flow { width: Some(0), ..flow.clone() };
        return doc::wrap(&tr, &flow, newline, &sentence_breaks(&tr, &points), &starts_block);
    }
    doc::wrap(&tr, flow, newline, &points, &starts_block)
}

/// A translation on a single line; escapes what would change the line into something else.
fn single_line(part: &Part, tr: &str) -> String {
    let s = tr.replace('\n', " ");
    match part.kind {
        Kind::BlockTitle if s.starts_with('.') => format!("{EMPTY}{s}"),
        // `1. Term::` would be a list item, `Term:::` a term of the next level, `:value \` would
        // continue on the next line.
        Kind::Term => {
            let s = escape_dlist(&s);
            let s = if starts_block(&s) { format!("{EMPTY}{s}") } else { s };
            if s.ends_with([':', ';']) { format!("{s}{EMPTY}") } else { s }
        }
        Kind::Value if s.ends_with('\\') => format!("{s}{EMPTY}"),
        _ => s,
    }
}

/// Hides the marker of a description list item (`Term:: Text` → `Term:{empty}: Text`) in the
/// first line of a text.
fn escape_dlist(s: &str) -> String {
    let mut s = s.to_string();
    // Every round takes a character from the marker.
    for _ in 0..4 {
        let Some((term, _)) = dlist(s.split('\n').next().unwrap_or_default()) else { break };
        let Some(marker) = s.get(term.end..).and_then(|r| r.find([':', ';'])).map(|p| term.end + p + 1) else { break };
        s.insert_str(marker, EMPTY);
    }
    s
}

/// Separators that do not end a table cell: `\|`.
fn escape_separators(s: &str, seps: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    let mut prev = ' ';
    for c in s.chars() {
        if seps.contains(c) && prev != '\\' {
            out.push('\\');
        }
        out.push(c);
        prev = c;
    }
    out
}

/// Whether a cell text ends with a word that a separator right after it would read as the
/// specifier of the next cell (` a`, ` 2+`).
fn ends_with_cell_spec(s: &str) -> bool {
    s.rsplit_once([' ', '\t']).is_some_and(|(_, last)| !last.is_empty() && cell_spec(last).is_some())
}

/// Spaces at which running text may be broken into lines: single spaces outside monospace and
/// passthrough text, macro attributes (`[…]`) and cross references (`<<…>>`), and not after a
/// lone `+` (a line ending in ` +` has a hard line break).
fn break_points(s: &str) -> Vec<usize> {
    let b = s.as_bytes();
    let at = |i: usize| b.get(i).copied().unwrap_or(b'\n');
    let gap = |i: usize| matches!(at(i), b' ' | b'\n');
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match at(i) {
            b'\\' => i += 1,
            // `'` after a backtick is a curved apostrophe.
            b'`' if at(i + 1) != b'\'' => i = span_end(s, i),
            b'+' if (i == 0 || gap(i - 1)) && !gap(i + 1) => i = span_end(s, i),
            b'[' => i = bracket_end(s, i).unwrap_or(i),
            b'<' if at(i + 1) == b'<' => i = s.get(i..).and_then(|r| r.find(">>")).map_or(i, |p| i + p + 1),
            b' ' if i > 0 && !gap(i - 1) && !gap(i + 1) && !(at(i - 1) == b'+' && (i < 2 || gap(i - 2))) => out.push(i),
            _ => {}
        }
        i += 1;
    }
    out
}

/// End of a span that starts with a run of a character at `i` and ends with a run of the same
/// length (`` `code` ``, `+text+`): the last byte of the closing run, or of the opening run if
/// there is no closing one.
fn span_end(s: &str, i: usize) -> usize {
    let b = s.as_bytes();
    let Some(&c) = b.get(i) else { return i };
    let at = |p: usize| b.get(p).copied().unwrap_or(b'\n');
    let n = b.iter().skip(i).take_while(|&&x| x == c).count();
    let fence = (c as char).to_string().repeat(n);
    let close = s.get(i + n..).and_then(|rest| rest.match_indices(&fence).map(|(p, _)| i + n + p).find(|&p| at(p + n) != c && at(p - 1) != c));
    close.map_or(i + n - 1, |p| p + n - 1)
}

/// The `]` that closes the `[` at `i`.
fn bracket_end(s: &str, i: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut escaped = false;
    for (p, c) in s.get(i..)?.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + p);
                }
            }
            _ => {}
        }
    }
    None
}

/// The break points after the end of a sentence, before a word that does not start with a small
/// letter (`e.g. the` is no end).
fn sentence_breaks(s: &str, points: &[usize]) -> Vec<usize> {
    points.iter().copied().filter(|&p| ends_sentence(s.get(..p).unwrap_or_default(), false) && starts_sentence(s.get(p + 1..).unwrap_or_default())).collect()
}

/// Closing quotes, brackets and markup after the end of a sentence.
const CLOSING: [char; 11] = [')', ']', '"', '\'', '”', '’', '»', '*', '_', '`', '#'];

/// Whether text ends with the end of a sentence (closing quotes, brackets and markup aside).
/// `lenient` (for the line ends of an original): `.`, `!`, `?`, `:` or `;`. Otherwise not `:` and
/// `;`, and a period after a word whose parts between periods have at most two letters ends an
/// abbreviation or a number (`z. B.`, `e.g.`, `Nr.`, `1.`, `2.0.`).
fn ends_sentence(s: &str, lenient: bool) -> bool {
    let s = s.trim_end_matches(CLOSING);
    if lenient {
        return s.ends_with(['.', '!', '?', '…', ':', ';', '。', '！', '？']);
    }
    match s.strip_suffix('.') {
        Some(rest) => {
            let word = rest.rsplit([' ', '\n', '(', '[', '"', '\'']).next().unwrap_or_default().trim_end_matches(CLOSING);
            !word.split('.').all(|part| letters(part) <= 2)
        }
        None => s.ends_with(['!', '?', '…', '。', '！', '？']),
    }
}

/// The number of letters outside attribute references.
fn letters(s: &str) -> usize {
    let mut depth = 0usize;
    s.chars()
        .filter(|&c| {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            depth == 0 && c.is_alphabetic()
        })
        .count()
}

/// Whether text starts like a sentence: not with a small letter or a sign such as `+` or `-`.
fn starts_sentence(s: &str) -> bool {
    s.chars().next().is_some_and(|c| !c.is_lowercase() && (c.is_alphanumeric() || "*_`\"'“„«‘([{<¿¡".contains(c)))
}

/// Whether a line starting with `rest` could be read as something else than the continuation of
/// running text: a block delimiter, a list item, a block attribute line, a title, a comment, a
/// directive, an attribute entry, an admonition label or a list continuation.
fn starts_block(rest: &str) -> bool {
    let line = rest.split('\n').next().unwrap_or_default().trim_end();
    let word = line.split([' ', '\t']).next().unwrap_or_default();
    let Some(first) = word.chars().next() else { return false };
    let only = |c: char| word.chars().all(|x| x == c);
    let block_word = match first {
        '.' | '[' | '>' => true,
        '/' => word.starts_with("//"),
        ':' => word.get(1..).is_some_and(|r| r.contains(':')),
        '=' => only('='),
        '#' => only('#') && word.len() <= 6,
        '\'' => only('\'') && word.len() >= 3,
        '<' => word.starts_with("<<<"),
        _ => false,
    };
    block_word
        || line == "+"
        || marker_len(word, true) == Some(word.len())
        || delimiter(word).is_some()
        || admonition(line).is_some()
        || block_macro_word(word)
        || dlist(line).is_some()
}

/// `name::…`: a block macro or preprocessor directive.
fn block_macro_word(word: &str) -> bool {
    word.find("::").is_some_and(|p| p > 0 && word.get(..p).is_some_and(|n| n.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\
= The Susi Manual
Jane Doe <jane@example.com>
v1.0, 2026-01-01
:toc-title: Contents
:url-repo: https://example.com/susi
:tip-caption: :bulb:

The window shows the texts of the project, one row per text. It has a menu
bar, a link:toolbar.html[toolbar] and a kbd:[Ctrl+S] shortcut.

== Getting started

.A block title
NOTE: Admonitions are translated
without their label.

* First item with *bold* text.
* [x] Done item
** Nested item
+
An attached paragraph.

. Ordered item
continued on the next line.

CPU:: The brain of the computer.
Hard drive::
Permanent storage for data.

Roses are red, +
violets are blue.

[%hardbreaks]
First line
second line

[source,rust]
----
let s = \"code is not translated\";
----

[source]
println!(\"a source paragraph\");

  An indented literal paragraph.

// i18n:comment Name of the product
Susi the CAT

// i18n:skip
Do not translate this.

[cols=\"1,2\"]
|===
|Column |Content

|Context
|Where the text comes from, a \\| b.

a|
* A list in a cell
|`Ctrl+S`
|===

ifdef::backend-html5[]
Text for HTML.
endif::[]
ifndef::backend-html5[]
Text for others.
endif::[]

include::chapter.adoc[]

image::screenshot.png[The main window]
image::diagram.svg[]

Second section
--------------

____
A quoted paragraph.
____

[verse]
____
A verse line
and another one
____
";

    fn texts(doc: &str) -> Vec<String> {
        segments(doc).into_iter().map(|s| s.text).collect()
    }

    #[test]
    fn segments_are_the_translatable_blocks() {
        let segs = segments(DOC);
        let t: Vec<&str> = segs.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            t,
            [
                "The Susi Manual",
                "Contents",
                ":url-repo: https://example.com/susi",
                "The window shows the texts of the project, one row per text. It has a menu bar, a link:toolbar.html[toolbar] and a kbd:[Ctrl+S] shortcut.",
                "Getting started",
                "A block title",
                "Admonitions are translated without their label.",
                "First item with *bold* text.",
                "Done item",
                "Nested item",
                "An attached paragraph.",
                "Ordered item continued on the next line.",
                "CPU",
                "The brain of the computer.",
                "Hard drive",
                "Permanent storage for data.",
                "Roses are red,\nviolets are blue.",
                "First line\nsecond line",
                "let s = \"code is not translated\";",
                "println!(\"a source paragraph\");",
                "An indented literal paragraph.",
                "Susi the CAT",
                "Column",
                "Content",
                "Context",
                "Where the text comes from, a \\| b.",
                "A list in a cell",
                "`Ctrl+S`",
                "Text for HTML.",
                "Text for others.",
                "include::chapter.adoc[]",
                "image::screenshot.png[The main window]",
                "image::diagram.svg[]",
                "Second section",
                "A quoted paragraph.",
                "A verse line\nand another one",
            ]
        );
        assert_eq!(segs[21].comment.as_deref(), Some("Name of the product"));
        // Code, literal text and markup are not translated as a rule; the comment says what they
        // are.
        let verbatim: Vec<Option<&str>> = segs.iter().filter(|s| s.locked()).map(|s| s.comment.as_deref()).collect();
        let what = ["Attribute entry", "Code block (rust)", "Code block", "Literal paragraph", "Include directive", "Image"];
        assert_eq!(verbatim, what.map(Some));
        // The texts are the source between the ranges, apart from the joined lines.
        assert_eq!(&DOC[segs[0].range.clone()], "The Susi Manual");
        assert_eq!(&DOC[segs[25].range.clone()], "Where the text comes from, a \\| b.");
        assert_eq!(&DOC[segs[20].range.clone()], "An indented literal paragraph.");
        assert!(matches!(&segs[3].layout, Layout::Flow(f) if f.prefix.is_empty() && f.column == 0 && f.width == Some(74)));
        assert!(matches!(&segs[11].layout, Layout::Flow(f) if f.column == 2 && f.width == Some(27)));
        assert!(matches!(&segs[16].layout, Layout::Flow(f) if f.hard_break == " +" && f.width.is_none()));
        assert!(matches!(&segs[17].layout, Layout::Flow(f) if f.hard_break.is_empty() && f.width.is_none()));
        assert_eq!((segs[0].layout.clone(), segs[5].layout.clone()), (Layout::Line, Layout::Line));
        assert_eq!(segs[20].layout, Layout::Verbatim("  ".into()));
    }

    #[test]
    fn tables_cells_and_specifiers() {
        let doc = "|===\n|A |B 2+|C\na|* item\n|D\nl|literal\n.2+^.^h|E|F\n|===\n\n[format=csv]\n|===\nG,H\n|===\n\n,===\nI,J\n,===\n";
        assert_eq!(texts(doc), ["A", "B", "C", "item", "D", "literal", "E", "F", "G,H", "I,J"]);
        // Literal cells and tables in CSV or DSV are not translated as a rule.
        let verbatim: Vec<Option<String>> = segments(doc).into_iter().filter(Segment::locked).map(|s| s.comment).collect();
        assert_eq!(verbatim, ["Literal cell", "CSV table", "CSV table"].map(|w| Some(w.to_string())));
        assert_eq!(cell_spec(""), Some(None));
        assert_eq!(cell_spec("2+a"), Some(Some('a')));
        assert_eq!(cell_spec(".3+^.^h"), Some(Some('h')));
        assert_eq!(cell_spec("3*"), Some(None));
        assert_eq!(cell_spec("ab"), None);
        assert_eq!(end_spec("text 2+"), Some((4, None)));
        assert_eq!(end_spec("text "), None);
        // A nested table separates its cells with `!`; both separators are escaped.
        let nested = "|===\na|\n!===\n!Inner cell\n!===\n|===\n";
        let segs = segments(nested);
        assert_eq!(segs.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["Inner cell"]);
        let out = String::from_utf8(build(nested.as_bytes(), &|_| Some("a | b ! c a".into())).unwrap()).unwrap();
        assert_eq!(out, "|===\na|\n!===\n!a \\| b \\! c a{empty}\n!===\n|===\n");
    }

    #[test]
    fn attributes_titles_and_lists() {
        let doc = "\
:description: A manual
:!sectnums:
:figure-caption: Figure

Title
=====
Author Name

== Section ==

Term 1:::
* [ ] Open task

<1> A callout
Note: see foo:: bar
";
        // In a list, a term ends the text of a list item.
        assert_eq!(texts(doc), ["A manual", "Figure", "Title", "Section", "Term 1", "Open task", "A callout", "Note: see foo", "bar"]);
        assert_eq!(attribute_entry(":name!:"), Some(("name!", None)));
        assert_eq!(attribute_entry(":a:b"), None);
        assert_eq!(dlist("CPU:: The brain"), Some((0..3, Some(6))));
        assert_eq!(dlist("a::: b"), Some((0..1, Some(5))));
        assert_eq!(dlist("std::vector is a type"), None);
        assert_eq!(list_marker("** nested"), Some(3));
        assert_eq!(list_marker("iv) roman"), Some(4));
        assert_eq!(list_marker("**bold** text"), None);
        assert_eq!(atx_title("=== Level 2 ==="), Some((2, 4..11)));
        assert_eq!(atx_title("====="), None);
    }

    fn german(text: &str) -> Option<String> {
        Some(
            match text {
                "The Susi Manual" => "Das Susi-Handbuch",
                "Contents" => "Inhalt",
                "The window shows the texts of the project, one row per text. It has a menu bar, a link:toolbar.html[toolbar] and a kbd:[Ctrl+S] shortcut." => {
                    "Das Fenster zeigt die Texte des Projekts, eine Zeile je Text. Es hat eine Menüleiste, eine link:toolbar.html[Symbolleiste mit vielen Knöpfen] und das Tastenkürzel kbd:[Strg+S] für alle Fälle."
                }
                "Getting started" => "Erste Schritte",
                "A block title" => ".NET-Titel",
                "Admonitions are translated without their label." => "Hinweise werden ohne ihre Kennung übersetzt.",
                "Ordered item continued on the next line." => "Nummerierter Punkt, fortgesetzt, mit 1 + 2 = 3 und weiteren Wörtern.",
                "CPU" => "Hauptprozessor:",
                "Permanent storage for data." => "Z. B. dauerhafter Speicher.",
                "Roses are red,\nviolets are blue." => "Rosen sind rot,\nVeilchen sind blau.",
                "First line\nsecond line" => "Erste Zeile\nzweite Zeile",
                "Where the text comes from, a \\| b." => "Woher der Text kommt, a | b \\| c.",
                "Text for others." => "Text für andere.",
                "image::screenshot.png[The main window]" => "image::screenshot-de.png[Das Hauptfenster]",
                "Second section" => "Zweiter Abschnitt",
                "A verse line\nand another one" => "Eine Verszeile\nund noch eine",
                _ => return None,
            }
            .to_string(),
        )
    }

    #[test]
    fn build_replaces_only_the_texts() {
        let out = String::from_utf8(build(DOC.as_bytes(), &german).unwrap()).unwrap();
        let expected = DOC
            .replace("= The Susi Manual", "= Das Susi-Handbuch")
            .replace(":toc-title: Contents", ":toc-title: Inhalt")
            .replace(
                "The window shows the texts of the project, one row per text. It has a menu\nbar, a link:toolbar.html[toolbar] and a kbd:[Ctrl+S] shortcut.",
                "Das Fenster zeigt die Texte des Projekts, eine Zeile je Text. Es hat eine\nMenüleiste, eine link:toolbar.html[Symbolleiste mit vielen Knöpfen] und\ndas Tastenkürzel kbd:[Strg+S] für alle Fälle.",
            )
            .replace("== Getting started", "== Erste Schritte")
            .replace(".A block title", ".{empty}.NET-Titel")
            .replace("NOTE: Admonitions are translated\nwithout their label.", "NOTE: Hinweise werden ohne ihre\nKennung übersetzt.")
            .replace(". Ordered item\ncontinued on the next line.", ". Nummerierter Punkt,\nfortgesetzt, mit 1 + 2 = 3\nund weiteren Wörtern.")
            .replace("CPU:: The", "Hauptprozessor:{empty}:: The")
            .replace("Permanent storage for data.", "{empty}Z. B. dauerhafter Speicher.")
            .replace("Roses are red, +\nviolets are blue.", "Rosen sind rot, +\nVeilchen sind blau.")
            .replace("First line\nsecond line", "Erste Zeile\nzweite Zeile")
            .replace("Where the text comes from, a \\| b.", "Woher der Text kommt, a \\| b \\| c.")
            .replace("Text for others.", "Text für andere.")
            .replace("image::screenshot.png[The main window]", "image::screenshot-de.png[Das Hauptfenster]")
            .replace("Second section\n--------------", "Zweiter Abschnitt\n-----------------")
            .replace("A verse line\nand another one", "Eine Verszeile\nund noch eine");
        assert_eq!(out, expected);
        // Untranslated documents are copied byte for byte, BOM and CRLF included.
        let crlf = format!("\u{feff}{}", DOC.replace('\n', "\r\n"));
        assert_eq!(build(crlf.as_bytes(), &|_| None).unwrap(), crlf.as_bytes());
        let out = String::from_utf8(build(crlf.as_bytes(), &german).unwrap()).unwrap();
        assert_eq!(out, format!("\u{feff}{}", expected.replace('\n', "\r\n")));
    }

    #[test]
    fn code_and_markup_are_written_as_they_are() {
        let doc = "\
:imagesdir: images/en
:url-docs: https://example.com/a \\
  /b

[,ruby]
----
puts 'a'

  indented
----

```js
let a;
```

> ....
> quoted literal
>
> text
> ....

  indented
    literal paragraph

[plantuml]
....
Alice -> Bob
....

[stem]
++++
sqrt(4) = 2
++++

////
A comment block
////

// i18n:comment Localized screenshot
image::screen.png[]

video::intro.mp4[]
toc::[]

|===
l|literal | text
|===

[format=tsv]
|===
a\tb
|===

:===
x:y
:===
";
        let segs = segments(doc);
        let verbatim: Vec<(&str, Option<&str>)> = segs.iter().filter(|s| s.locked()).map(|s| (s.text.as_str(), s.comment.as_deref())).collect();
        assert_eq!(
            verbatim,
            [
                (":imagesdir: images/en", Some("Attribute entry")),
                (":url-docs: https://example.com/a \\\n  /b", Some("Attribute entry")),
                ("puts 'a'\n\n  indented", Some("Code block (ruby)")),
                ("let a;", Some("Code block (js)")),
                ("quoted literal\n\ntext", Some("Literal block")),
                ("indented\n  literal paragraph", Some("Literal paragraph")),
                ("Alice -> Bob", Some("Diagram (plantuml)")),
                ("sqrt(4) = 2", Some("Formula")),
                ("image::screen.png[]", Some("Image\nLocalized screenshot")),
                ("video::intro.mp4[]", Some("Video")),
                ("literal", Some("Literal cell")),
                ("a\tb", Some("TSV table")),
                ("x:y", Some("DSV table")),
            ]
        );
        assert_eq!(segs.iter().filter(|s| !s.locked()).map(|s| s.text.as_str()).collect::<Vec<_>>(), ["text"]);
        // A translation is written as it is, its lines after the first behind the prefix of the
        // original; cell separators are escaped.
        let de = |t: &str| {
            Some(
                match t {
                    ":imagesdir: images/en" => ":imagesdir: images/de",
                    "puts 'a'\n\n  indented" => "puts 'b'\n\n  eingerückt\n",
                    "quoted literal\n\ntext" => "zitiert\n\nText",
                    "indented\n  literal paragraph" => "eingerückt\n  Literal-Absatz",
                    "literal" => "a | b",
                    _ => return None,
                }
                .to_string(),
            )
        };
        let expected = doc
            .replace("images/en", "images/de")
            .replace("puts 'a'\n\n  indented", "puts 'b'\n\n  eingerückt")
            .replace("> quoted literal\n>\n> text", "> zitiert\n>\n> Text")
            .replace("  indented\n    literal paragraph", "  eingerückt\n    Literal-Absatz")
            .replace("l|literal |", "l|a \\| b |");
        assert_eq!(String::from_utf8(build(doc.as_bytes(), &de).unwrap()).unwrap(), expected);
        let crlf = doc.replace('\n', "\r\n");
        assert_eq!(String::from_utf8(build(crlf.as_bytes(), &de).unwrap()).unwrap(), expected.replace('\n', "\r\n"));
    }

    #[test]
    fn one_sentence_per_line_stays_so() {
        let doc = "\
= Title

This is the first sentence.
This is the second one!
Is this the third?

* A list item.
  It has two sentences.
* One more item.

A short paragraph.
";
        let de = |text: &str| {
            Some(
                match text {
                    "This is the first sentence. This is the second one! Is this the third?" => {
                        "Das ist der erste Satz. Das ist der zweite, z.B. ein Beispiel! Ist das der dritte? Ja."
                    }
                    "A list item. It has two sentences." => "Ein Listenpunkt. Er hat zwei Sätze.",
                    "One more item." => "Noch ein Punkt. Wirklich.",
                    "A short paragraph." => "Ein kurzer Absatz. Mit zwei Sätzen.",
                    _ => return None,
                }
                .to_string(),
            )
        };
        let out = String::from_utf8(build(doc.as_bytes(), &de).unwrap()).unwrap();
        assert_eq!(
            out,
            "\
= Title

Das ist der erste Satz.
Das ist der zweite, z.B. ein Beispiel!
Ist das der dritte?
Ja.

* Ein Listenpunkt.
  Er hat zwei Sätze.
* Noch ein Punkt.
  Wirklich.

Ein kurzer Absatz.
Mit zwei Sätzen.
"
        );
        // In a wrapped document, a single line stays a single line.
        let wrapped = "A paragraph that is wrapped by\nwidth, not by sentences. Here.\n\nOne line.\n";
        let out = build(wrapped.as_bytes(), &|t| (t == "One line.").then(|| "Eine Zeile. Noch ein Satz.".to_string())).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), wrapped.replace("One line.", "Eine Zeile. Noch ein Satz."));
    }

    #[test]
    fn lines_break_only_where_asciidoc_allows() {
        // `+j k+` is passthrough text.
        assert_eq!(break_points("a `b c` link:x[d e] <<id,f g>> h + i +j k+ l"), [1, 7, 19, 30, 32, 36, 42]);
        assert_eq!(break_points("it`'s a"), [5]);
        let blocks = ["* x", "- x", "** x", ". x", "1. x", "a. x", "iv) x", "<1> x", "== x", "# x", ".Title", "[source]", "// x", ":attr: x", "+", "> x"];
        let more = ["----", "====", "--", "|===", "```", "'''", "<<<", "NOTE: x", "include::a[]", "image::a.png[]", "term:: x"];
        for s in blocks.iter().chain(&more) {
            assert!(starts_block(s), "{s}");
        }
        for s in ["-x", "*bold*", "1.5 x", "word", "+ x", "#hashtag", "http://x"] {
            assert!(!starts_block(s), "{s}");
        }
        let s = "One two. Three four. five six! Seven";
        assert_eq!(sentence_breaks(s, &break_points(s)), [8, 30]);
        // Abbreviations and numbers end no sentence, `+` starts none.
        let s = "z. B. Text e.g. The 1. Mai. End. + 1";
        assert_eq!(sentence_breaks(s, &break_points(s)), [27]);
        let s = "See link:x[RubyGems.org]. Then Nr. 5.";
        assert_eq!(sentence_breaks(s, &break_points(s)), [25]);
        assert_eq!(escape_separators("a | b \\| c", "|"), "a \\| b \\| c");
    }
}
