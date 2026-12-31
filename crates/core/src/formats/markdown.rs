//! Markdown documents (`.md`, Susi extension `TMarkdownSource`), translated paragraph by paragraph
//! as mdbook-xgettext extracts them for gettext, but scanned and built by Susi itself.
//!
//! - Segments ([`segments`]): headings, paragraphs, list items, table cells, footnotes, definition
//!   lists. A segment is the inline Markdown of the original (`**bold**`, `` `code` ``,
//!   `[link](page.md)`, `<span …>`) with its lines joined; hard line breaks are line breaks of the
//!   text. Row ids are the texts (see [`super::doc`]).
//! - Not translated as a rule, but rows marked "Do not translate" whose text is written as it is
//!   (see [`super::doc`]): code blocks, HTML blocks, front matter, link reference definitions and,
//!   in mdBook, lines such as `{{#include …}}`. The comment of the row says what the text is.
//! - Left out: texts without letters (only icons, numbers or punctuation) and HTML blocks without
//!   text, link or picture (`</div>`, comments). Inline code is part of the text (key names such
//!   as `Ctrl+S` are localized).
//! - Directives of mdbook-i18n-helpers: `<!-- i18n:skip -->` skips the next text,
//!   `<!-- i18n:comment … -->` is a comment for the translator of the next text.
//! - Building copies the original and puts the translations in place of the segments; everything
//!   else (markup, code, blank lines, BOM, CRLF) stays as it is. Running text is wrapped to the
//!   width of the original paragraph (a single line stays a single line) with the prefix of its
//!   continuation lines; `|` is escaped in table cells; a translation that would start another
//!   block (`1.`, `-`, `#`) is escaped. Untranslated texts are written in the original language.
//! - The [`Dialect`] selects the syntax extensions of the parser.

use std::ops::Range;
use std::path::Path;

use pulldown_cmark::{CodeBlockKind, Event, MetadataBlockKind, Options, Parser, Tag, TagEnd};

use super::ScannedString;
use super::doc::{self, Directive, Flow, Layout, Segment};
use crate::error::{Error, Result};
use crate::xml::Attrs;

/// Markdown variant of a source, stored in the source attribute `dialect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dialect {
    /// CommonMark without extensions.
    CommonMark,
    /// GitHub Flavored Markdown: tables, task lists, strikethrough, footnotes and alerts; front
    /// matter (`---` YAML, `+++` TOML) is not translated.
    #[default]
    Gfm,
    /// mdBook: tables, task lists, strikethrough, footnotes, admonitions, definition lists and
    /// heading attributes (`{#id}`); `{{#include …}}` and the like are not translated.
    MdBook,
}

impl Dialect {
    pub const ALL: [Self; 3] = [Self::CommonMark, Self::Gfm, Self::MdBook];

    pub fn from_attrs(a: &Attrs) -> Self {
        a.get("dialect").and_then(Self::parse).unwrap_or_default()
    }

    /// The dialect named `s` (its [`key`](Self::key), case and surrounding spaces ignored, or
    /// `github`), as in the attribute `dialect` and `susi-cli add -dialect:`.
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "commonmark" => Some(Self::CommonMark),
            "gfm" | "github" => Some(Self::Gfm),
            "mdbook" => Some(Self::MdBook),
            _ => None,
        }
    }

    pub fn store(self, a: &mut Attrs) {
        a.set("dialect", self.key());
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::CommonMark => "commonmark",
            Self::Gfm => "gfm",
            Self::MdBook => "mdbook",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CommonMark => "CommonMark",
            Self::Gfm => "GitHub Flavored Markdown",
            Self::MdBook => "mdBook",
        }
    }

    /// The dialect of a file: mdBook in a book (`book.toml` in one of the four directories above
    /// the file), otherwise GFM.
    pub fn detect(file: &Path) -> Self {
        if file.ancestors().skip(1).take(4).any(|d| crate::files::exists(&d.join("book.toml"))) { Self::MdBook } else { Self::Gfm }
    }

    fn options(self) -> Options {
        let common = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES | Options::ENABLE_GFM;
        match self {
            Self::CommonMark => Options::empty(),
            Self::Gfm => common | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS,
            // As mdBook 0.5 parses its chapters (`mdbook-markdown`).
            Self::MdBook => common | Options::ENABLE_HEADING_ATTRIBUTES | Options::ENABLE_DEFINITION_LIST,
        }
    }
}

const BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

fn decode(bytes: &[u8]) -> Result<&str> {
    std::str::from_utf8(bytes.strip_prefix(BOM).unwrap_or(bytes)).map_err(|e| Error::Format(format!("Markdown file is not UTF-8: {e}")))
}

pub fn scan(bytes: &[u8], dialect: Dialect) -> Result<Vec<ScannedString>> {
    Ok(doc::scanned(&segments(decode(bytes)?, dialect)))
}

/// Builds a localized document. `translate(text)` returns the translation of a text or `None`
/// to keep the original.
pub fn build(original: &[u8], dialect: Dialect, translate: &dyn Fn(&str) -> Option<String>) -> Result<Vec<u8>> {
    let text = decode(original)?;
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let replacements: Vec<(Range<usize>, String)> = segments(text, dialect)
        .into_iter()
        .filter_map(|seg| {
            let tr = translate(&seg.text)?.replace("\r\n", "\n");
            // The indentation of code is part of it.
            let tr = if seg.locked() { tr.trim_end() } else { tr.trim() };
            (!tr.is_empty() && tr != seg.text).then(|| (seg.range.clone(), render(&seg, tr, newline)))
        })
        .collect();
    let mut out = Vec::with_capacity(original.len() + original.len() / 4);
    if original.starts_with(BOM) {
        out.extend_from_slice(BOM);
    }
    out.extend_from_slice(doc::splice(text, &replacements).as_bytes());
    Ok(out)
}

/// The translatable segments of a document, in document order.
pub fn segments(text: &str, dialect: Dialect) -> Vec<Segment> {
    let mut w = Walker { src: text, dialect, out: Vec::new(), run: Vec::new(), blocks: Vec::new(), verbatim: None, skip_next: false, comments: Vec::new() };
    let mut events = Parser::new_ext(text, dialect.options()).into_offset_iter();
    for (event, range) in events.by_ref() {
        w.event(event, range);
    }
    w.flush();
    // Link reference definitions are no events: they join the segments in their places.
    let definitions: Vec<Segment> = events.reference_definitions().iter().filter_map(|(_, d)| definition(text, d.span.clone())).collect();
    let mut out = w.out;
    if !definitions.is_empty() {
        out.extend(definitions);
        out.sort_by_key(|s| s.range.start);
    }
    out
}

/// Kind of the block a segment is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Block {
    Heading,
    Cell,
    Other,
}

struct Walker<'a> {
    src: &'a str,
    dialect: Dialect,
    out: Vec<Segment>,
    /// Inline events of the segment being collected.
    run: Vec<(Event<'a>, Range<usize>)>,
    /// The enclosing blocks.
    blocks: Vec<Block>,
    /// The block being read whose content is a verbatim segment (code, HTML, front matter).
    verbatim: Option<Verbatim>,
    /// `<!-- i18n:skip -->`: the next run is not translated.
    skip_next: bool,
    /// `<!-- i18n:comment … -->` for the next segment.
    comments: Vec<String>,
}

/// A block whose content is a verbatim segment.
struct Verbatim {
    /// What the content is, for the comment of the row.
    what: String,
    /// The content in the source: the lines without their prefixes.
    pieces: Vec<Range<usize>>,
    html: bool,
}

impl<'a> Walker<'a> {
    fn event(&mut self, event: Event<'a>, range: Range<usize>) {
        if self.verbatim.is_none() && is_inline(&event) {
            if let Event::InlineHtml(html) = &event
                && let Some(d) = directive(html)
            {
                self.flush();
                self.apply(d);
            } else {
                self.run.push((event, range));
            }
            return;
        }
        self.flush();
        match event {
            Event::Start(tag) => {
                if let Some(what) = verbatim_block(&tag) {
                    self.verbatim = Some(Verbatim { what, pieces: Vec::new(), html: matches!(tag, Tag::HtmlBlock) });
                }
                self.blocks.push(match tag {
                    Tag::Heading { .. } => Block::Heading,
                    Tag::TableCell => Block::Cell,
                    _ => Block::Other,
                });
            }
            Event::End(end) => {
                if matches!(end, TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::MetadataBlock(_)) {
                    self.end_verbatim();
                }
                self.blocks.pop();
            }
            Event::Html(html) => {
                if let Some(d) = directive(&html) {
                    self.apply(d);
                } else if let Some(v) = &mut self.verbatim {
                    v.pieces.push(range);
                }
            }
            Event::Text(_) => {
                if let Some(v) = &mut self.verbatim {
                    v.pieces.push(range);
                }
            }
            _ => {}
        }
    }

    /// Adds the content of the verbatim block that ends; an HTML block only if it has something
    /// to localize (and is not a comment with a directive).
    fn end_verbatim(&mut self) {
        let Some(v) = self.verbatim.take() else { return };
        let Some(seg) = verbatim_segment(self.src, &v.pieces, v.what) else { return };
        if (v.html && !html_content(&seg.text)) || std::mem::take(&mut self.skip_next) {
            return;
        }
        self.push(seg);
    }

    fn apply(&mut self, d: Directive) {
        match d {
            Directive::Skip => self.skip_next = true,
            Directive::Comment(c) => self.comments.push(c),
        }
    }

    fn flush(&mut self) {
        if self.run.is_empty() {
            return;
        }
        let run = std::mem::take(&mut self.run);
        if std::mem::take(&mut self.skip_next) {
            return;
        }
        let block = self.blocks.last().copied().unwrap_or(Block::Other);
        if let Some(seg) = segment(self.src, &run, block, self.dialect) {
            self.push(seg);
        }
    }

    fn push(&mut self, mut seg: Segment) {
        seg.add_comments(&std::mem::take(&mut self.comments));
        self.out.push(seg);
    }
}

/// What the content of a block is, if it is a verbatim segment.
fn verbatim_block(tag: &Tag<'_>) -> Option<String> {
    Some(match tag {
        Tag::CodeBlock(CodeBlockKind::Fenced(info)) => {
            // `rust,ignore`, `sh title="…"`, `{.python}`
            match info.split([',', ' ', '\t', '{']).next().unwrap_or_default() {
                "" => "Code block".to_string(),
                lang => format!("Code block ({lang})"),
            }
        }
        Tag::CodeBlock(CodeBlockKind::Indented) => "Code block".to_string(),
        Tag::HtmlBlock => "HTML block".to_string(),
        Tag::MetadataBlock(MetadataBlockKind::YamlStyle) => "Front matter (YAML)".to_string(),
        Tag::MetadataBlock(MetadataBlockKind::PlusesStyle) => "Front matter (TOML)".to_string(),
        _ => return None,
    })
}

/// A verbatim segment of `pieces`, the content of a block in the source without the prefixes of
/// its lines; `None` if it has no letters.
fn verbatim_segment(src: &str, pieces: &[Range<usize>], what: String) -> Option<Segment> {
    let piece = |r: &Range<usize>| src.get(r.clone()).unwrap_or_default();
    let last = pieces.iter().rposition(|r| !piece(r).trim().is_empty())?;
    let first = pieces.first()?;
    let end = pieces.get(last).map(|r| r.start + piece(r).trim_end().len())?;
    let text = pieces.get(..=last)?.iter().map(piece).collect::<String>().replace("\r\n", "\n");
    let text = text.trim_end();
    if !text.chars().any(char::is_alphabetic) {
        return None;
    }
    // The prefix of the lines after the first: what stands between two pieces (a `\r` there
    // belongs to the line end), or the indentation and quote markers before the first.
    let between = pieces.windows(2).find_map(|w| match w {
        [a, b] => src.get(a.end..b.start).and_then(|g| g.rsplit('\n').next()).map(|p| p.trim_start_matches('\r')).filter(|p| !p.is_empty()),
        _ => None,
    });
    let prefix = match between {
        Some(p) => p.to_string(),
        None => lead_prefix(src.get(line_start(src, first.start)..first.start).unwrap_or_default()),
    };
    Some(Segment { range: first.start..end, text: text.to_string(), comment: Some(what), layout: Layout::Verbatim(prefix) })
}

/// A link reference definition (`[label]: https://… "Title"`) as a verbatim segment.
fn definition(src: &str, span: Range<usize>) -> Option<Segment> {
    let prefix = lead_prefix(src.get(line_start(src, span.start)..span.start)?);
    let mut pieces = Vec::new();
    let mut at = span.start;
    for line in src.get(span)?.split_inclusive('\n') {
        let content = if pieces.is_empty() {
            line
        } else {
            line.strip_prefix(prefix.as_str()).or_else(|| line.strip_prefix(prefix.trim_end())).unwrap_or_else(|| line.trim_start_matches([' ', '\t']))
        };
        pieces.push(at + line.len() - content.len()..at + line.len());
        at += line.len();
    }
    verbatim_segment(src, &pieces, "Link reference definition".to_string())
}

/// The prefix of the next lines from the start of the first one: list markers become spaces,
/// indentation and quote markers stay.
fn lead_prefix(lead: &str) -> String {
    lead.chars().map(|c| if c == '>' || c.is_whitespace() { c } else { ' ' }).collect()
}

/// Whether HTML has something to localize: text outside tags and comments, or a text or link
/// attribute (`alt`, `title`, `src`, `href`).
fn html_content(html: &str) -> bool {
    let letters = |s: &str| s.chars().any(char::is_alphabetic);
    let mut rest = html;
    while let Some(lt) = rest.find('<') {
        if rest.get(..lt).is_some_and(letters) {
            return true;
        }
        let tag = rest.get(lt..).unwrap_or_default();
        let close = if tag.starts_with("<!--") { "-->" } else { ">" };
        let Some(end) = tag.find(close) else { return letters(tag) };
        let attribute = |a: &str| ["alt=", "title=", "src=", "href="].iter().any(|n| a.get(..n.len()).is_some_and(|p| p.eq_ignore_ascii_case(n)));
        if close == ">" && tag.get(..end).unwrap_or_default().split_whitespace().any(attribute) {
            return true;
        }
        rest = tag.get(end + close.len()..).unwrap_or_default();
    }
    letters(rest)
}

fn is_inline(e: &Event<'_>) -> bool {
    match e {
        Event::Text(_) | Event::Code(_) | Event::InlineHtml(_) | Event::InlineMath(_) | Event::FootnoteReference(_) | Event::SoftBreak | Event::HardBreak => {
            true
        }
        Event::Start(t) => {
            matches!(t, Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Superscript | Tag::Subscript | Tag::Link { .. } | Tag::Image { .. })
        }
        Event::End(t) => {
            matches!(t, TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Superscript | TagEnd::Subscript | TagEnd::Link | TagEnd::Image)
        }
        _ => false,
    }
}

/// A directive of mdbook-i18n-helpers in an HTML comment: `<!-- i18n:skip -->`,
/// `<!-- i18n:comment Text -->` (also `mdbook-xgettext:` instead of `i18n:`).
fn directive(html: &str) -> Option<Directive> {
    doc::directive(html.trim().strip_prefix("<!--")?.trim_start_matches('-').strip_suffix("-->")?.trim_end_matches('-'))
}

/// A line break inside a segment.
struct LineBreak<'a> {
    /// Start of the break in the source (trailing spaces or `\` of a hard break, line end).
    at: usize,
    /// Start of the text on the next line, after its prefix.
    next: usize,
    hard: bool,
    /// Marker of a hard break (`\`, two spaces).
    marker: &'a str,
}

fn segment(src: &str, run: &[(Event<'_>, Range<usize>)], block: Block, dialect: Dialect) -> Option<Segment> {
    // Icons, numbers, punctuation: nothing to translate. Code counts: key names such as `Ctrl+S`
    // are localized.
    if !run.iter().any(|(e, _)| matches!(e, Event::Text(t) | Event::Code(t) if t.chars().any(char::is_alphabetic))) {
        return None;
    }
    let start = run.iter().map(|(_, r)| r.start).min()?;
    let end = run.iter().map(|(_, r)| r.end).max()?;
    let breaks = line_breaks(src, run, end);
    let mut text = String::with_capacity(end.saturating_sub(start));
    let mut pos = start;
    for b in &breaks {
        text.push_str(src.get(pos..b.at).unwrap_or_default());
        text.truncate(text.trim_end_matches([' ', '\t', '\r']).len());
        text.push(if b.hard { '\n' } else { ' ' });
        pos = b.next;
    }
    text.push_str(src.get(pos..end).unwrap_or_default());
    // Leading and trailing white space stays in the document.
    let start = start + (text.len() - text.trim_start().len());
    let end = end - (text.len() - text.trim_end().len());
    let text = text.trim().to_string();
    if dialect == Dialect::MdBook && text.starts_with("{{#") && text.ends_with("}}") {
        let layout = Layout::Verbatim(flow(src, start, end, &breaks).prefix);
        return Some(Segment { range: start..end, text, comment: Some("mdBook directive".to_string()), layout });
    }
    let layout = match block {
        Block::Heading => Layout::Line,
        Block::Cell => Layout::Cell,
        Block::Other => Layout::Flow(flow(src, start, end, &breaks)),
    };
    Some(Segment { range: start..end, text, comment: None, layout })
}

fn line_breaks<'a>(src: &'a str, run: &[(Event<'_>, Range<usize>)], end: usize) -> Vec<LineBreak<'a>> {
    let mut out = Vec::new();
    for (i, (e, r)) in run.iter().enumerate() {
        let hard = match e {
            Event::SoftBreak => false,
            Event::HardBreak => true,
            _ => continue,
        };
        // The next inline content; an `End` event spans its whole element.
        let next = run.iter().skip(i + 1).find(|(e, _)| !matches!(e, Event::End(_))).map_or(end, |(_, r)| r.start);
        let marker = src.get(r.clone()).unwrap_or_default().trim_end_matches(['\r', '\n']);
        out.push(LineBreak { at: r.start, next, hard, marker });
    }
    out
}

fn line_start(src: &str, at: usize) -> usize {
    src.get(..at).and_then(|s| s.rfind('\n')).map_or(0, |p| p + 1)
}

/// Layout of running text from `start` to `end` in the source.
fn flow(src: &str, start: usize, end: usize, breaks: &[LineBreak<'_>]) -> Flow {
    let first = line_start(src, start);
    let lead = src.get(first..start).unwrap_or_default();
    let prefix = match breaks.first() {
        Some(b) => src.get(line_start(src, b.next)..b.next).unwrap_or_default().to_string(),
        None => lead_prefix(lead),
    };
    let last = src.get(end..).and_then(|s| s.find('\n')).map_or(src.len(), |p| end + p);
    let width = breaks.iter().any(|b| !b.hard).then(|| src.get(first..last).unwrap_or_default().lines().map(|l| l.trim_end().chars().count()).max()).flatten();
    let hard_break = breaks.iter().find(|b| b.hard).map_or("\\", |b| b.marker).to_string();
    Flow { column: lead.chars().count(), prefix, width, hard_break }
}

fn render(seg: &Segment, tr: &str, newline: &str) -> String {
    match &seg.layout {
        Layout::Line => tr.replace('\n', " "),
        Layout::Cell => escape_pipes(&tr.replace('\n', " ")),
        Layout::Flow(flow) => {
            let tr = if starts_block(tr) && !starts_block(&seg.text) { escape_start(tr) } else { tr.to_string() };
            doc::wrap(&tr, flow, newline, &break_points(&tr), &starts_block)
        }
        Layout::Verbatim(prefix) => doc::verbatim(tr, prefix, newline),
    }
}

/// `|` that does not end a table cell: `\|`.
fn escape_pipes(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    let mut backslashes = 0;
    for c in s.chars() {
        if c == '|' && backslashes % 2 == 0 {
            out.push('\\');
        }
        backslashes = if c == '\\' { backslashes + 1 } else { 0 };
        out.push(c);
    }
    out
}

/// Spaces at which running text may be broken into lines: single spaces outside code spans,
/// HTML tags and link destinations.
fn break_points(s: &str) -> Vec<usize> {
    let b = s.as_bytes();
    let at = |i: usize| b.get(i).copied().unwrap_or(b'\n');
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match at(i) {
            b'\\' => i += 1,
            b'`' => {
                let n = b.iter().skip(i).take_while(|&&c| c == b'`').count();
                let fence = "`".repeat(n);
                // The span ends at the next run of exactly `n` backticks.
                let close = s
                    .get(i + n..)
                    .and_then(|rest| rest.match_indices(&fence).map(|(p, _)| i + n + p).find(|&p| at(p + n) != b'`' && (p == 0 || at(p - 1) != b'`')));
                i = close.map_or(i + n, |p| p + n) - 1;
            }
            b'<' if at(i + 1).is_ascii_alphabetic() || matches!(at(i + 1), b'/' | b'!' | b'?') => {
                i += s.get(i..).and_then(|r| r.find('>')).unwrap_or(0);
            }
            b']' if at(i + 1) == b'(' => {
                i += s.get(i..).and_then(|r| r.find(')')).unwrap_or(0);
            }
            b' ' if i > 0 && !matches!(at(i - 1), b' ' | b'\n') && !matches!(at(i + 1), b' ' | b'\n') => out.push(i),
            _ => {}
        }
        i += 1;
    }
    out
}

/// Block-level HTML tags that start an HTML block even within a paragraph (CommonMark, type 6).
const HTML_BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
    "pre",
    "script",
    "style",
    "textarea",
];

/// Whether a line starting with `rest` begins a new block (heading, list item, quote, fence,
/// thematic break, setext underline, HTML block) instead of continuing a paragraph.
fn starts_block(rest: &str) -> bool {
    let line = rest.split('\n').next().unwrap_or_default();
    let word = line.split([' ', '\t']).next().unwrap_or_default();
    let Some(first) = word.chars().next() else { return false };
    let only = |c: char| word.chars().all(|x| x == c);
    match first {
        '>' => true,
        '#' => word.len() <= 6 && only('#'),
        '-' | '+' | '*' if word.len() == 1 => true,
        '-' | '=' => only(first),
        '*' | '_' => line.chars().all(|c| c == first || c == ' ' || c == '\t') && line.matches(first).count() >= 3,
        '`' | '~' => word.starts_with("```") || word.starts_with("~~~"),
        '<' => html_block_start(word),
        c if c.is_ascii_digit() => {
            let digits = word.chars().take_while(char::is_ascii_digit).count();
            digits <= 9 && matches!(word.get(digits..), Some(".") | Some(")"))
        }
        _ => false,
    }
}

fn html_block_start(word: &str) -> bool {
    let rest = word.get(1..).unwrap_or_default();
    if rest.starts_with("!--")
        || rest.starts_with('?')
        || rest.starts_with("![CDATA[")
        || rest.strip_prefix('!').is_some_and(|r| r.starts_with(|c: char| c.is_ascii_alphabetic()))
    {
        return true;
    }
    let tag = rest.strip_prefix('/').unwrap_or(rest);
    let name_len = tag.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(tag.len());
    let name = tag.get(..name_len).unwrap_or_default().to_ascii_lowercase();
    matches!(tag.get(name_len..), Some("" | ">" | "/>")) && HTML_BLOCK_TAGS.contains(&name.as_str())
}

/// Escapes the start of a text that would begin a new block: `1.` → `1\.`, `-` → `\-`.
fn escape_start(s: &str) -> String {
    let digits = s.chars().take_while(char::is_ascii_digit).count();
    match (s.get(..digits), s.get(digits..)) {
        (Some(d), Some(r)) if digits > 0 => format!("{d}\\{r}"),
        _ => format!("\\{s}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = "\
# The *main* window {#main}

The window shows the texts of the project, one row per text. It has a menu
bar, a [toolbar](toolbar.md) and a <span class=\"icon lock\"></span> lock.

- **Select** a row with a click or with the arrow keys. `Home` and `End` go to the first
  and last row.
- Second item\\
  after a hard break

> Quoted text
> on two lines.

| Column | Content |
|---|---|
| Context | Where the text comes from, a \\| b. |
| `Ctrl+S` | <span class=\"icon star\"></span> |

```rust
let s = \"code is not translated\";
```

<!-- i18n:comment Name of the product -->
Susi the CAT

<!-- i18n:skip -->
Do not translate this.

<div class=\"note\">
HTML blocks stay as they are.
</div>

[toolbar]: toolbar.md \"Reference definitions stay\"
";

    fn texts(doc: &str, dialect: Dialect) -> Vec<String> {
        segments(doc, dialect).into_iter().map(|s| s.text).collect()
    }

    #[test]
    fn segments_are_the_translatable_blocks() {
        let segs = segments(DOC, Dialect::MdBook);
        let t: Vec<&str> = segs.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            t,
            [
                "The *main* window",
                "The window shows the texts of the project, one row per text. It has a menu bar, a [toolbar](toolbar.md) and a <span class=\"icon lock\"></span> lock.",
                "**Select** a row with a click or with the arrow keys. `Home` and `End` go to the first and last row.",
                "Second item\nafter a hard break",
                "Quoted text on two lines.",
                "Column",
                "Content",
                "Context",
                "Where the text comes from, a \\| b.",
                "`Ctrl+S`",
                "let s = \"code is not translated\";",
                "Susi the CAT",
                "<div class=\"note\">\nHTML blocks stay as they are.\n</div>",
                "[toolbar]: toolbar.md \"Reference definitions stay\"",
            ]
        );
        assert_eq!(segs[11].comment.as_deref(), Some("Name of the product"));
        // Code and markup are not translated as a rule; the comment says what they are.
        let verbatim: Vec<Option<&str>> = segs.iter().filter(|s| s.locked()).map(|s| s.comment.as_deref()).collect();
        assert_eq!(verbatim, [Some("Code block (rust)"), Some("HTML block"), Some("Link reference definition")]);
        // The texts are the source between the ranges, apart from the joined lines.
        assert_eq!(&DOC[segs[0].range.clone()], "The *main* window");
        assert_eq!(&DOC[segs[8].range.clone()], "Where the text comes from, a \\| b.");
        assert!(matches!(&segs[2].layout, Layout::Flow(f) if f.prefix == "  " && f.column == 2 && f.width == Some(88)));
        assert!(matches!(&segs[3].layout, Layout::Flow(f) if f.hard_break == "\\" && f.width.is_none()));
        assert!(matches!(&segs[4].layout, Layout::Flow(f) if f.prefix == "> "));
        assert_eq!((segs[0].layout.clone(), segs[5].layout.clone()), (Layout::Line, Layout::Cell));
    }

    #[test]
    fn dialects() {
        // GFM knows front matter, mdBook heading attributes and its directives: both are not
        // translated as a rule.
        let gfm = texts(DOC, Dialect::Gfm);
        assert_eq!(gfm.first().map(String::as_str), Some("The *main* window {#main}"));
        let locked = |doc: &str, d: Dialect| segments(doc, d).into_iter().map(|s| (s.locked(), s.text)).collect::<Vec<_>>();
        let front = "---\ntitle: Front matter\n---\n# Head\n";
        assert_eq!(locked(front, Dialect::Gfm), [(true, "title: Front matter".into()), (false, "Head".into())]);
        assert_eq!(locked(front, Dialect::MdBook), [(false, "title: Front matter".into()), (false, "Head".into())]);
        assert_eq!(segments(front, Dialect::Gfm)[0].comment.as_deref(), Some("Front matter (YAML)"));
        let book = "{{#include intro.md}}\n\nText.\n";
        assert_eq!(locked(book, Dialect::MdBook), [(true, "{{#include intro.md}}".into()), (false, "Text.".into())]);
        assert_eq!(locked(book, Dialect::Gfm), [(false, "{{#include intro.md}}".into()), (false, "Text.".into())]);
        // CommonMark knows no tables.
        assert_eq!(texts("| a | b |\n|---|---|\n| c | d |\n", Dialect::CommonMark), ["| a | b | |---|---| | c | d |"]);
        let mut a = Attrs::new();
        assert_eq!(Dialect::from_attrs(&a), Dialect::Gfm);
        Dialect::MdBook.store(&mut a);
        assert_eq!(Dialect::from_attrs(&a), Dialect::MdBook);
        for d in Dialect::ALL {
            assert_eq!(Dialect::parse(d.key()), Some(d));
        }
        assert_eq!(Dialect::parse(" GitHub "), Some(Dialect::Gfm));
        assert_eq!(Dialect::parse("asciidoc"), None);
    }

    #[test]
    fn directives() {
        assert_eq!(directive("<!-- i18n:skip -->"), Some(Directive::Skip));
        assert_eq!(directive("<!--- i18n: skip ---->\n"), Some(Directive::Skip));
        assert_eq!(directive("<!-- mdbook-xgettext:comment A hint -->"), Some(Directive::Comment("A hint".into())));
        assert_eq!(directive("<!-- i18n:foo -->"), None);
        assert_eq!(directive("<!-- just a comment -->"), None);
    }

    fn german(text: &str) -> Option<String> {
        Some(
            match text {
                "The *main* window" => "Das *Haupt*fenster",
                "The window shows the texts of the project, one row per text. It has a menu bar, a [toolbar](toolbar.md) and a <span class=\"icon lock\"></span> lock." => {
                    "Das Fenster zeigt die Texte des Projekts, eine Zeile je Text. Es hat eine Menüleiste, eine [Symbolleiste](toolbar.md) und ein <span class=\"icon lock\"></span> Schloss - für alle Fälle und noch mehr Text, damit umbrochen wird."
                }
                "Second item\nafter a hard break" => "Zweiter Punkt\nnach einem harten Umbruch",
                "Quoted text on two lines." => "Zitierter Text, der auf zwei Zeilen steht und jetzt etwas länger ist.",
                "Where the text comes from, a \\| b." => "Woher der Text kommt, a | b \\| c.",
                "Susi the CAT" => "1. Susi",
                _ => return None,
            }
            .to_string(),
        )
    }

    #[test]
    fn build_replaces_only_the_texts() {
        // Running text is wrapped to the width of the original paragraph (74, 15) without breaking
        // tags; the untranslated list item stays as it is.
        let expected = "\
# Das *Haupt*fenster {#main}

Das Fenster zeigt die Texte des Projekts, eine Zeile je Text. Es hat eine
Menüleiste, eine [Symbolleiste](toolbar.md) und ein
<span class=\"icon lock\"></span> Schloss - für alle Fälle und noch mehr
Text, damit umbrochen wird.

- **Select** a row with a click or with the arrow keys. `Home` and `End` go to the first
  and last row.
- Zweiter Punkt\\
  nach einem harten Umbruch

> Zitierter
> Text, der auf
> zwei Zeilen
> steht und
> jetzt etwas
> länger ist.

| Column | Content |
|---|---|
| Context | Woher der Text kommt, a \\| b \\| c. |
| `Ctrl+S` | <span class=\"icon star\"></span> |
";
        let out = String::from_utf8(build(DOC.as_bytes(), Dialect::MdBook, &german).unwrap()).unwrap();
        let rest = DOC.split_once("| `Ctrl+S`").map(|(_, r)| r.split_once('\n').map_or("", |(_, r)| r)).unwrap().replace("\nSusi the CAT\n", "\n1\\. Susi\n");
        let expected = format!("{expected}{rest}");
        assert_eq!(out, expected);
        // Untranslated documents are copied byte for byte, BOM and CRLF included.
        let crlf = format!("\u{feff}{}", DOC.replace('\n', "\r\n"));
        assert_eq!(build(crlf.as_bytes(), Dialect::MdBook, &|_| None).unwrap(), crlf.as_bytes());
        let out = String::from_utf8(build(crlf.as_bytes(), Dialect::MdBook, &german).unwrap()).unwrap();
        assert_eq!(out, format!("\u{feff}{}", expected.replace('\n', "\r\n")));
    }

    #[test]
    fn code_and_markup_are_written_as_they_are() {
        let doc = "\
- Item

  ```sh title=\"x\"
  echo \"a\"

    indented
  ```

> ```
> quoted code
> ```

    indented code
\tsecond line

<!-- i18n:comment Keep the URL -->
<div align=\"center\">
  <img src=\"logo.png\">
</div>

</details>

<!-- i18n:skip -->
```
skipped code
```

> [link]:
> https://example.com/en
";
        let segs = segments(doc, Dialect::Gfm);
        let verbatim: Vec<(&str, Option<&str>)> = segs.iter().filter(|s| s.locked()).map(|s| (s.text.as_str(), s.comment.as_deref())).collect();
        assert_eq!(
            verbatim,
            [
                ("echo \"a\"\n\n  indented", Some("Code block (sh)")),
                ("quoted code", Some("Code block")),
                ("indented code\nsecond line", Some("Code block")),
                ("<div align=\"center\">\n  <img src=\"logo.png\">\n</div>", Some("HTML block\nKeep the URL")),
                ("[link]:\nhttps://example.com/en", Some("Link reference definition")),
            ]
        );
        // A translation is written as it is, its lines after the first behind the prefix of the
        // original.
        let de = |t: &str| {
            Some(
                match t {
                    "echo \"a\"\n\n  indented" => "echo \"b\"\n\n  eingerückt\n",
                    "quoted code" => "zitierter\nCode",
                    "indented code\nsecond line" => "Code\n\nmit Leerzeile",
                    "[link]:\nhttps://example.com/en" => "[link]:\nhttps://example.com/de",
                    _ => return None,
                }
                .to_string(),
            )
        };
        let expected = doc
            .replace("  echo \"a\"\n\n    indented", "  echo \"b\"\n\n    eingerückt")
            .replace("> quoted code", "> zitierter\n> Code")
            .replace("    indented code\n\tsecond line", "    Code\n\n\tmit Leerzeile")
            .replace("example.com/en", "example.com/de");
        assert_eq!(String::from_utf8(build(doc.as_bytes(), Dialect::Gfm, &de).unwrap()).unwrap(), expected);
        let crlf = doc.replace('\n', "\r\n");
        assert_eq!(String::from_utf8(build(crlf.as_bytes(), Dialect::Gfm, &de).unwrap()).unwrap(), expected.replace('\n', "\r\n"));
        assert!(html_content("<p>Text</p>") && html_content("<a\nhref=\"x\">") && !html_content("<div class=\"a\">\n<!-- Note -->\n</div>"));
    }

    #[test]
    fn lines_break_only_where_markdown_allows() {
        assert_eq!(break_points("a `b c` <span class=\"x\">d</span> [e f](g \"h i\") j"), [1, 7, 32, 35, 47]);
        assert_eq!(break_points("a  b \\ c"), [4]);
        for s in
            ["- x", "+ x", "* x", "# x", "###### x", "> x", "1. x", "12) x", "```rust", "~~~", "---", "===", "* * *", "<div class=\"x\">", "<!-- x", "</p>"]
        {
            assert!(starts_block(s), "{s}");
        }
        for s in ["-x", "#hashtag", "####### x", "**bold**", "1.5 x", "<span class=\"icon\">", "_emph_ x", "word"] {
            assert!(!starts_block(s), "{s}");
        }
        assert_eq!(escape_start("1. Susi"), "1\\. Susi");
        assert_eq!(escape_start("- x"), "\\- x");
        assert_eq!(escape_pipes("a | b \\| c \\\\| d"), "a \\| b \\| c \\\\\\| d");
    }
}
