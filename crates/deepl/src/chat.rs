//! Translating with a chat assistant (Microsoft 365 Copilot Chat, ChatGPT, …) by copy and paste,
//! without an API: Susi writes a prompt with the texts, the user pastes it into the chat and pastes
//! the answer back into Susi.
//!
//! * The texts come from a [`Plan`] like for DeepL and are protected the same way
//!   ([`crate::markup`]); in the prompt the tags use single quotes (`<x id='0'/>`), so they need no
//!   escaping inside JSON strings, and the text around them is plain (no `&amp;`).
//! * Chat assistants like to answer in HTML: Microsoft 365 Copilot writes `&lt;x id='0'/&gt;`.
//!   Answers are therefore decoded first; then only the tags of the prompt (in any quotes) are
//!   tags, every other `<`, `>` and `&` is text ([`answer_xml`]).
//! * Large translations are split into parts per language pair ([`Bridge::prompt`]).
//! * Every text has an id that is unique in the whole [`Bridge`]: answers can be pasted in any
//!   order and more than once. If an id occurs several times in a pasted text (the prompt was
//!   copied along), the last one counts. The JSON objects are read one by one, so a list cut off
//!   by the chat or surrounded by explanations still yields its complete entries.
//! * [`Bridge::answer`] returns an [`Outcome`] with the new translations for
//!   [`crate::translate::apply`]; texts without usable answer stay open for the next prompt.

use serde_json::Value;
use susi_core::i18n::t;
use susi_core::lang;

use crate::markup::Restored;
use crate::translate::{Formality, Options, Outcome, Plan, UnitResult};
use crate::{Error, Result, langs};

/// Default size of a part (characters of the texts in the prompt); chat assistants limit the
/// length of a message.
pub const DEFAULT_PART_CHARS: usize = 6000;
/// Texts per part at most.
const PART_TEXTS: usize = 60;

/// The texts of a [`Plan`] and how far their translation is.
#[derive(Debug, Clone)]
pub struct Bridge {
    plan: Plan,
    /// Unit indices per part (one language pair each).
    parts: Vec<Vec<usize>>,
    done: Vec<bool>,
    formality: Formality,
}

/// What [`Bridge::answer`] read from a pasted answer.
#[derive(Debug, Clone, Default)]
pub struct Received {
    /// The new translations, for [`crate::translate::apply`].
    pub outcome: Outcome,
    /// Texts with a usable translation.
    pub received: usize,
    /// Texts whose translation lost, doubled or invented a tag; they stay open.
    pub unusable: usize,
    /// Ids that belong to no text of this translation (another translation, typos).
    pub unknown: usize,
}

/// The protected text as the prompt shows it: tags with single quotes (`<x id="0"/>` →
/// `<x id='0'/>`) and plain text (`&amp;` → `&`). In the XML, text never contains a raw `<` or `>`,
/// so the patterns only match tags; entities of the original are protected tags themselves, so
/// `&amp;`, `&lt;` and `&gt;` only stand for `&`, `<` and `>`.
fn chat_form(xml: &str) -> String {
    xml.replace("<x id=\"", "<x id='")
        .replace("<g id=\"", "<g id='")
        .replace("\"/>", "'/>")
        .replace("\">", "'>")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The tag of the prompt at the start of `s` (`<x id='0'/>`, `<g id="1">`, `</g>`; quotes `'`, `"`,
/// typographic or none) as XML, and its length; `None` for any other `<`.
fn prompt_tag(s: &str) -> Option<(String, usize)> {
    let end = s.find('>')?;
    let inner = s[1..end].trim();
    if inner == "/g" || inner == "/x" {
        return Some((format!("<{inner}>"), end + 1));
    }
    let single = inner.ends_with('/');
    let (name, attrs) = inner.trim_end_matches('/').trim().split_once(char::is_whitespace)?;
    if name != "x" && name != "g" {
        return None;
    }
    let value = attrs.trim().strip_prefix("id")?.trim_start().strip_prefix('=')?.trim();
    let id: usize = value.trim_matches(['"', '\'', '‘', '’', '“', '”', '„']).parse().ok()?;
    let tag = if single { format!("<{name} id=\"{id}\"/>") } else { format!("<{name} id=\"{id}\">") };
    Some((tag, end + 1))
}

/// The XML of an answer text for [`crate::markup::Prepared::restore`]: HTML entities written by the
/// chat assistant are decoded, the tags of the prompt become XML tags, any other `<`, `>` and `&`
/// is text.
pub fn answer_xml(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        decoded.push_str(&rest[..i]);
        let (s, n) = crate::markup::decode_entity(&rest[i..]);
        decoded.push_str(&s);
        rest = &rest[i + n..];
    }
    decoded.push_str(rest);
    let mut xml = String::with_capacity(decoded.len());
    let mut rest = decoded.as_str();
    while let Some(c) = rest.chars().next() {
        if c == '<'
            && let Some((tag, n)) = prompt_tag(rest)
        {
            xml.push_str(&tag);
            rest = &rest[n..];
            continue;
        }
        match c {
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '&' => xml.push_str("&amp;"),
            c => xml.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
    xml
}

/// `German (Switzerland) [de-CH]`.
fn lang_name(id: &str) -> String {
    format!("{} [{id}]", lang::name_en(id))
}

/// A text as JSON object of the prompt.
fn item(id: usize, text: &str, context: Option<&str>) -> String {
    let mut o = serde_json::Map::new();
    o.insert("id".into(), Value::from(id));
    o.insert("text".into(), Value::from(text));
    if let Some(c) = context {
        o.insert("context".into(), Value::from(c));
    }
    Value::Object(o).to_string()
}

/// The id of an answer object: a number or a string of digits.
fn id_of(v: Option<&Value>) -> Option<usize> {
    match v? {
        Value::Number(n) => n.as_u64().and_then(|n| usize::try_from(n).ok()),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// The objects with `id` and `text` in a pasted answer, in their order. Every `{` that starts a
/// JSON object is read; text around and between the objects (explanations, code fences, a cut off
/// list) is ignored.
pub fn parse_answer(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(off) = text[i..].find('{') {
        let start = i + off;
        let mut stream = serde_json::Deserializer::from_str(&text[start..]).into_iter::<Value>();
        match stream.next() {
            Some(Ok(Value::Object(o))) => {
                if let (Some(id), Some(t)) = (id_of(o.get("id")), o.get("text").and_then(Value::as_str)) {
                    out.push((id, t.to_string()));
                }
                i = start + stream.byte_offset();
            }
            _ => i = start + 1,
        }
    }
    out
}

impl Bridge {
    /// Splits the texts of `plan` into parts of at most `part_chars` characters per language pair.
    pub fn new(plan: Plan, opts: &Options, part_chars: usize) -> Self {
        let mut pairs: Vec<((String, String), Vec<usize>)> = Vec::new();
        for (i, u) in plan.units.iter().enumerate() {
            match pairs.iter_mut().find(|((s, t), _)| *s == u.source && *t == u.target) {
                Some((_, v)) => v.push(i),
                None => pairs.push(((u.source.clone(), u.target.clone()), vec![i])),
            }
        }
        let limit = part_chars.max(500);
        let mut parts = Vec::new();
        for (_, units) in pairs {
            let mut part: Vec<usize> = Vec::new();
            let mut size = 0;
            for u in units {
                let unit = &plan.units[u];
                let len = item(u + 1, &chat_form(&unit.prepared.xml), unit.context.as_deref()).chars().count();
                if !part.is_empty() && (size + len > limit || part.len() >= PART_TEXTS) {
                    parts.push(std::mem::take(&mut part));
                    size = 0;
                }
                part.push(u);
                size += len;
            }
            if !part.is_empty() {
                parts.push(part);
            }
        }
        let done = vec![false; plan.units.len()];
        Self { plan, parts, done, formality: opts.formality }
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// Texts to translate (cells with the same original are asked for once).
    pub fn texts(&self) -> usize {
        self.done.len()
    }

    /// Texts with a usable translation.
    pub fn translated(&self) -> usize {
        self.done.iter().filter(|d| **d).count()
    }

    pub fn parts(&self) -> usize {
        self.parts.len()
    }

    /// The first part with texts still open; `None` when all texts are translated.
    pub fn current(&self) -> Option<usize> {
        self.parts.iter().position(|p| p.iter().any(|&u| !self.done[u]))
    }

    /// Texts of `part` still open.
    pub fn open_in(&self, part: usize) -> usize {
        self.parts.get(part).map_or(0, |p| p.iter().filter(|&&u| !self.done[u]).count())
    }

    /// The prompt for the open texts of `part` (all its texts if none is open).
    pub fn prompt(&self, part: usize) -> String {
        let Some(units) = self.parts.get(part) else {
            return String::new();
        };
        let open: Vec<usize> = units.iter().copied().filter(|&u| !self.done[u]).collect();
        let units = if open.is_empty() { units.clone() } else { open };
        let Some(first) = units.first().map(|&u| &self.plan.units[u]) else {
            return String::new();
        };
        let mut s = format!(
            "Translate the user interface texts in the JSON list below from {} to {} (part {} of {}).\n\nRules:\n",
            lang_name(&first.source),
            lang_name(&first.target),
            part + 1,
            self.parts.len()
        );
        let mut rules = vec![
            "Translate only the value of \"text\". \"context\" tells where the text is used: do not translate it and leave it out of the answer.",
            "Keep the tags <x id='…'/>, <g id='…'> and </g> exactly as they are, each one once and with the same id, and place them where they belong in the translation. Write them as plain tags, never as HTML entities like &lt;x id='0'/&gt;.",
            "Keep line breaks (\\n) and the punctuation at the end of a text like in the original. Add nothing else: no quotes, no notes.",
            "The texts belong to the user interface of a software (menus, buttons, messages): translate them concisely and consistently.",
        ];
        match self.formality {
            Formality::More => rules.push("Address the user formally (for example \"Sie\" in German, \"vous\" in French)."),
            Formality::Less => rules.push("Address the user informally (for example \"du\" in German, \"tu\" in French)."),
            Formality::Default => {}
        }
        rules.push(
            "Answer with a single JSON code block that contains only the list of objects with \"id\" and \"text\", in the same order, without any explanation.",
        );
        for (i, r) in rules.iter().enumerate() {
            s += &format!("{}. {r}\n", i + 1);
        }
        let items: Vec<String> = units
            .iter()
            .map(|&u| {
                let unit = &self.plan.units[u];
                item(u + 1, &chat_form(&unit.prepared.xml), unit.context.as_deref())
            })
            .collect();
        s += "\n```json\n[\n";
        s += &items.join(",\n");
        s += "\n]\n```\n";
        s
    }

    /// Reads a pasted answer. Texts already translated are not taken again; an answer without any
    /// object with `id` and `text` is an error.
    pub fn answer(&mut self, text: &str) -> Result<Received> {
        let items = parse_answer(text);
        if items.is_empty() {
            return Err(Error::Other(
                t("The answer contains no translations (objects with \"id\" and \"text\"). Copy the whole answer of the chat assistant, best with the copy button of its code block.")
                    .to_string(),
            ));
        }
        let n = self.plan.units.len();
        // The last answer for an id counts.
        let mut latest: Vec<Option<String>> = vec![None; n];
        let mut rep = Received::default();
        for (id, t) in items {
            match id.checked_sub(1).filter(|&u| u < n) {
                Some(u) => latest[u] = Some(t),
                None => rep.unknown += 1,
            }
        }
        let mut results = vec![UnitResult::Pending; n];
        for (u, answer) in latest.into_iter().enumerate() {
            let Some(answer) = answer.filter(|_| !self.done[u]) else {
                continue;
            };
            let unit = &self.plan.units[u];
            match unit.prepared.restore(&answer_xml(&answer)) {
                Some(r) if !r.text.trim().is_empty() => {
                    results[u] = UnitResult::Done(Restored { text: langs::adapt(&unit.target, r.text), exact: r.exact });
                    self.done[u] = true;
                    rep.received += 1;
                }
                _ => rep.unusable += 1,
            }
        }
        rep.outcome = Outcome { results, ..Default::default() };
        Ok(rep)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_get_single_quotes() {
        assert_eq!(chat_form(r#"Open <x id="0"/> or <g id="1">this</g>, say "hi" id="2""#), r#"Open <x id='0'/> or <g id='1'>this</g>, say "hi" id="2""#);
        assert_eq!(chat_form(r#"Tom &amp; Jerry &lt;3 <x id="0"/>"#), "Tom & Jerry <3 <x id='0'/>");
    }

    #[test]
    fn answers_in_html_and_other_quotes() {
        // Microsoft 365 Copilot answers with HTML entities.
        assert_eq!(answer_xml("Versión: &lt;x id='0'/&gt;"), r#"Versión: <x id="0"/>"#);
        assert_eq!(answer_xml("&lt;g id='1'&gt;aquí&lt;/g&gt; &amp; más"), r#"<g id="1">aquí</g> &amp; más"#);
        // Other quotes and spacing; text around stays text.
        assert_eq!(answer_xml("a <x id=’0’ /> b <x id=\"1\"></x> c < d > e & f"), r#"a <x id="0"/> b <x id="1"></x> c &lt; d &gt; e &amp; f"#);
        // Tags that were not in the prompt are text, and thus no placeholder.
        assert_eq!(answer_xml("<b>bold</b> <x>"), "&lt;b&gt;bold&lt;/b&gt; &lt;x&gt;");
    }

    #[test]
    fn objects_are_read_one_by_one() {
        let answer =
            "Here you go:\n```json\n[\n{\"id\": 1, \"text\": \"Öffnen {x}\"},\n{\"id\": \"2\", \"text\": \"Schließen\", \"extra\": true},\n{\"id\": 3, \"tex";
        assert_eq!(parse_answer(answer), vec![(1, "Öffnen {x}".to_string()), (2, "Schließen".to_string())]);
        assert_eq!(parse_answer("{\"id\": 4} {\"text\": \"x\"} {broken {\"id\": 5, \"text\": \"y\"}"), vec![(5, "y".to_string())]);
        assert!(parse_answer("Sorry, I cannot help with that.").is_empty());
    }
}
