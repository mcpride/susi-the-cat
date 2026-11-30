//! Protection of everything DeepL must not translate. A text becomes XML for DeepL's tag handling
//! (`tag_handling=xml`):
//!
//! * placeholders (`{0}`, `{name}`, `{{x}}`, `%s`, `%1$d`, `%(name)s`, Qt `%1`/`%L1`/`%n`,
//!   WebExtension `$NAME$`, `${x}`), escape sequences (`\n`, `ä`), entities (`&nbsp;`) and
//!   tags without counterpart become `<x id="N"/>`,
//! * pairs of tags (`<b>…</b>`) become `<g id="N">…</g>`, so DeepL translates their content
//!   and may move them,
//! * leading and trailing white space is removed and re-applied from the original (like the TM),
//! * a hotkey `&F` (Windows, Qt) is removed and set again before the same letter of the
//!   translation; `&&` (a literal ampersand there) is protected.
//!
//! [`Prepared::restore`] turns DeepL's answer back into text and tells whether every protected
//! part came back exactly once and the line breaks were kept ([`Restored::exact`]); translations
//! for which that is not the case are written as *Best guess*.

/// A protected part of the original, addressed by its index (`id`).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    /// Placeholder, escape sequence, entity or tag without counterpart: `<x id="N"/>`.
    Single(String),
    /// A tag pair: `<g id="N">…</g>`.
    Pair { open: String, close: String },
}

/// Part of the text being prepared.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Text(String),
    /// Protected text; `tag` for markup (`<b>`, `</b>`), paired in a second step.
    Protected {
        raw: String,
        tag: bool,
    },
}

/// Elements written without closing tag in HTML.
const VOID_TAGS: [&str; 14] = ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];

/// A text prepared for DeepL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// XML sent to DeepL.
    pub xml: String,
    pieces: Vec<Piece>,
    lead: String,
    trail: String,
    /// Lower-case letter of the removed hotkey.
    hotkey: Option<char>,
    newlines: usize,
    has_text: bool,
}

/// DeepL's answer turned back into text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restored {
    pub text: String,
    /// Every protected part came back exactly once and the number of line breaks is unchanged.
    pub exact: bool,
}

fn split_ws(s: &str) -> (&str, &str, &str) {
    let core = s.trim();
    let start = s.len() - s.trim_start().len();
    (&s[..start], core, &s[start + core.len()..])
}

fn newlines(s: &str) -> usize {
    s.replace("\r\n", "\n").matches(['\n', '\r']).count()
}

/// End (byte index) of an entity `&name;`, `&#123;`, `&#x1F;` starting at `rest[0] == '&'`.
fn entity_len(rest: &str) -> Option<usize> {
    let body = &rest[1..];
    let e = body.find(';')?;
    let name = &body[..e];
    let ok = match name.strip_prefix('#') {
        Some(n) => match n.strip_prefix(['x', 'X']) {
            Some(h) => !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit()),
            None => !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()),
        },
        None => !name.is_empty() && name.len() <= 8 && name.chars().all(|c| c.is_ascii_alphanumeric()),
    };
    ok.then_some(e + 2)
}

/// Length of a printf (`%s`, `%1$d`, `%-5.2f`, `%lld`, `%@`), Python (`%(name)s`), Ruby (`%{name}`)
/// or Qt (`%1`, `%L1`, `%n`) placeholder or of `%%`, starting at `rest[0] == '%'`.
fn percent_len(rest: &str) -> Option<usize> {
    let b = rest.as_bytes();
    match b.get(1)? {
        b'%' => return Some(2),
        b'(' => {
            let close = rest.find(')')?;
            let conv = rest[close + 1..].chars().next()?;
            return conv.is_ascii_alphabetic().then_some(close + 2);
        }
        b'{' => return rest.find('}').map(|e| e + 1),
        _ => {}
    }
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    // printf: [argnum$] [flags] [width] [.precision] [length] conversion
    let mut j = 1;
    let n = digits(j);
    if n > 0 && b.get(j + n) == Some(&b'$') {
        j += n + 1;
    }
    while b.get(j).is_some_and(|c| b"-+#0'".contains(c)) {
        j += 1;
    }
    if b.get(j) == Some(&b'*') {
        j += 1;
    } else {
        j += digits(j);
    }
    if b.get(j) == Some(&b'.') {
        j += 1;
        if b.get(j) == Some(&b'*') {
            j += 1;
        } else {
            j += digits(j);
        }
    }
    for len in ["hh", "ll", "I64", "I32", "h", "l", "L", "q", "j", "z", "t", "I"] {
        if rest[j..].starts_with(len) {
            j += len.len();
            break;
        }
    }
    if b.get(j).is_some_and(|c| b"diouxXeEfFgGaAcCsSpn@".contains(c)) {
        return Some(j + 1);
    }
    // Qt: %1 .. %99, %L1, %n, %Ln
    let q = if b.get(1) == Some(&b'L') { 2 } else { 1 };
    let n = digits(q).min(2);
    if n > 0 && b.get(q) != Some(&b'0') {
        return Some(q + n);
    }
    (b.get(q) == Some(&b'n')).then_some(q + 1)
}

/// Length of a protected part starting at `rest[0]`; `tag` for markup. `amp`: `&&` is a literal
/// ampersand (texts with hotkeys).
fn protected_len(rest: &str, amp: bool) -> Option<(usize, bool)> {
    let b = rest.as_bytes();
    match b.first()? {
        b'{' => {
            if rest.starts_with("{{") {
                return rest.find("}}").map(|e| (e + 2, false));
            }
            let mut depth = 0usize;
            for (k, c) in rest.char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some((k + 1, false));
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        b'$' => {
            if rest.starts_with("${") {
                return rest.find('}').map(|e| (e + 1, false));
            }
            let body = &rest[1..];
            let n = body.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '@')).unwrap_or(body.len());
            if n > 0 && body[n..].starts_with('$') {
                return Some((n + 2, false));
            }
            let d = body.find(|c: char| !c.is_ascii_digit()).unwrap_or(body.len());
            (1..=2).contains(&d).then_some((d + 1, false))
        }
        b'%' => percent_len(rest).map(|n| (n, false)),
        b'<' => {
            let body = &rest[1..];
            let first = body.chars().next()?;
            if !(first.is_ascii_alphabetic() || matches!(first, '/' | '!' | '?')) {
                return None;
            }
            let e = body.find('>')?;
            (!body[..e].contains('<')).then_some((e + 2, true))
        }
        b'&' => {
            if let Some(n) = entity_len(rest) {
                return Some((n, false));
            }
            (amp && rest.starts_with("&&")).then_some((2, false))
        }
        b'\\' => {
            let c = rest[1..].chars().next()?;
            if c == 'u' && rest.get(2..6).is_some_and(|h| h.chars().all(|x| x.is_ascii_hexdigit())) {
                return Some((6, false));
            }
            Some((1 + c.len_utf8(), false))
        }
        _ => None,
    }
}

/// Removes the hotkey `&` of `s` (exactly one `&` before a letter or digit, not `&&` and not an
/// entity). Returns the text without it and the lower-case hotkey letter.
fn strip_hotkey(s: &str) -> (String, Option<char>) {
    let mut out = String::with_capacity(s.len());
    let mut hotkey = None;
    let mut i = 0;
    while let Some(c) = s[i..].chars().next() {
        if c == '&' {
            let rest = &s[i..];
            if let Some(n) = entity_len(rest).or_else(|| rest.starts_with("&&").then_some(2)) {
                out.push_str(&rest[..n]);
                i += n;
                continue;
            }
            if let Some(next) = rest[1..].chars().next().filter(|n| n.is_alphanumeric()) {
                if hotkey.is_some() {
                    // Several: no hotkeys, but text with ampersands.
                    return (s.to_string(), None);
                }
                hotkey = next.to_lowercase().next();
                i += 1;
                continue;
            }
        }
        out.push(c);
        i += c.len_utf8();
    }
    (out, hotkey)
}

/// Name of a tag (`<b class="x">` → `b`), whether it closes and whether it stands alone.
fn tag_info(raw: &str) -> (String, bool, bool) {
    let inner = &raw[1..raw.len() - 1];
    let closing = inner.starts_with('/');
    let name: String = inner.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_')).collect();
    let name = name.to_ascii_lowercase();
    let single = inner.ends_with('/') || inner.starts_with(['!', '?']) || name.is_empty() || VOID_TAGS.contains(&name.as_str());
    (name, closing, single)
}

fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

impl Prepared {
    /// Prepares `original`; `hotkeys` for sources whose texts mark hotkeys with `&` (RESX, Qt).
    pub fn new(original: &str, hotkeys: bool) -> Self {
        let (lead, core, trail) = split_ws(original);
        let (core, hotkey) = if hotkeys { strip_hotkey(core) } else { (core.to_string(), None) };
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut i = 0;
        while let Some(c) = core[i..].chars().next() {
            if let Some((n, tag)) = protected_len(&core[i..], hotkeys) {
                if !text.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut text)));
                }
                parts.push(Part::Protected { raw: core[i..i + n].to_string(), tag });
                i += n;
            } else {
                text.push(c);
                i += c.len_utf8();
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        let has_text = parts.iter().any(|p| matches!(p, Part::Text(t) if t.chars().any(char::is_alphabetic)));
        let (xml, pieces) = encode(&parts);
        Self { xml, pieces, lead: lead.to_string(), trail: trail.to_string(), hotkey, newlines: newlines(&core), has_text }
    }

    /// Whether there is anything to translate (not only placeholders, digits and punctuation).
    pub fn has_text(&self) -> bool {
        self.has_text
    }

    /// Turns DeepL's answer back into text; `None` if it is no well-formed answer to this text
    /// (unknown or unclosed tags).
    pub fn restore(&self, xml: &str) -> Option<Restored> {
        let mut segs: Vec<(bool, String)> = Vec::new();
        let mut seen = vec![0usize; self.pieces.len()];
        let mut open: Vec<usize> = Vec::new();
        let mut rest = xml;
        while let Some(c) = rest.chars().next() {
            match c {
                '<' => {
                    let end = rest.find('>')?;
                    let tag = rest[1..end].trim();
                    rest = &rest[end + 1..];
                    if tag == "/x" {
                        continue;
                    }
                    if tag == "/g" {
                        let id = open.pop()?;
                        if let Some(Piece::Pair { close, .. }) = self.pieces.get(id) {
                            segs.push((false, close.clone()));
                        }
                        continue;
                    }
                    let (name, id, single) = parse_tag(tag)?;
                    match (self.pieces.get(id)?, name) {
                        (Piece::Single(raw), "x") => segs.push((false, raw.clone())),
                        (Piece::Pair { open: o, close }, "g") => {
                            segs.push((false, o.clone()));
                            if single {
                                segs.push((false, close.clone()));
                            } else {
                                open.push(id);
                            }
                        }
                        _ => return None,
                    }
                    *seen.get_mut(id)? += 1;
                }
                '&' => {
                    let (s, n) = decode_entity(rest);
                    push_text(&mut segs, &s);
                    rest = &rest[n..];
                }
                _ => {
                    let n = rest.find(['<', '&']).unwrap_or(rest.len());
                    push_text(&mut segs, &rest[..n]);
                    rest = &rest[n..];
                }
            }
        }
        if !open.is_empty() {
            return None;
        }
        if let Some(h) = self.hotkey {
            insert_hotkey(&mut segs, h);
        }
        let text: String = segs.into_iter().map(|(_, s)| s).collect();
        let core = text.trim();
        let exact = seen.iter().all(|&n| n == 1) && newlines(core) == self.newlines;
        Some(Restored { text: format!("{}{core}{}", self.lead, self.trail), exact })
    }
}

/// XML and protected pieces of the parts; tags are paired where they nest properly.
fn encode(parts: &[Part]) -> (String, Vec<Piece>) {
    // Index of the matching closing part for every opening tag that has one.
    let mut partner: Vec<Option<usize>> = vec![None; parts.len()];
    let mut stack: Vec<(usize, String)> = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let Part::Protected { raw, tag: true } = p else {
            continue;
        };
        let (name, closing, single) = tag_info(raw);
        if single {
            continue;
        }
        if !closing {
            stack.push((i, name));
        } else if let Some(pos) = stack.iter().rposition(|(_, n)| *n == name) {
            // Tags opened inside and not closed stay single.
            stack.truncate(pos + 1);
            if let Some((o, _)) = stack.pop() {
                partner[o] = Some(i);
            }
        }
    }
    let closes: Vec<bool> = (0..parts.len()).map(|i| partner.contains(&Some(i))).collect();
    let mut xml = String::new();
    let mut pieces = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        match p {
            Part::Text(t) => escape(t, &mut xml),
            Part::Protected { .. } if closes[i] => xml.push_str("</g>"),
            Part::Protected { raw, .. } => {
                let id = pieces.len();
                match partner[i].and_then(|c| parts.get(c)) {
                    Some(Part::Protected { raw: close, .. }) => {
                        pieces.push(Piece::Pair { open: raw.clone(), close: close.clone() });
                        xml.push_str(&format!("<g id=\"{id}\">"));
                    }
                    _ => {
                        pieces.push(Piece::Single(raw.clone()));
                        xml.push_str(&format!("<x id=\"{id}\"/>"));
                    }
                }
            }
        }
    }
    (xml, pieces)
}

/// `x id="3"/` → (`x`, 3, self-closing).
fn parse_tag(tag: &str) -> Option<(&str, usize, bool)> {
    let single = tag.ends_with('/');
    let tag = tag.trim_end_matches('/').trim();
    let (name, attrs) = tag.split_once(char::is_whitespace)?;
    if name != "x" && name != "g" {
        return None;
    }
    let value = attrs.trim().strip_prefix("id")?.trim_start().strip_prefix('=')?.trim();
    let id = value.trim_matches(['"', '\'']).parse().ok()?;
    Some((name, id, single))
}

/// Decodes the entity at `rest[0] == '&'`; an ampersand without entity stays as it is.
pub(crate) fn decode_entity(rest: &str) -> (String, usize) {
    let Some(n) = entity_len(rest) else {
        return ("&".into(), 1);
    };
    let name = &rest[1..n - 1];
    let c = match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => name
            .strip_prefix('#')
            .and_then(|num| match num.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok(),
                None => num.parse().ok(),
            })
            .and_then(char::from_u32),
    };
    match c {
        Some(c) => (c.to_string(), n),
        None => (rest[..n].to_string(), n),
    }
}

fn push_text(segs: &mut Vec<(bool, String)>, s: &str) {
    match segs.last_mut() {
        Some((true, t)) => t.push_str(s),
        _ => segs.push((true, s.to_string())),
    }
}

/// Sets `&` before the hotkey letter in the text segments: preferably at the start of a word,
/// otherwise anywhere, otherwise before the first letter (the translator may choose another one).
fn insert_hotkey(segs: &mut [(bool, String)], letter: char) {
    let matches = |c: char| c.to_lowercase().next() == Some(letter);
    let mut word_start = None;
    let mut anywhere = None;
    let mut first = None;
    let mut prev_alnum = false;
    for (si, (text, s)) in segs.iter().enumerate() {
        if !*text {
            prev_alnum = false;
            continue;
        }
        for (ci, c) in s.char_indices() {
            if c.is_alphanumeric() {
                first.get_or_insert((si, ci));
                if matches(c) {
                    if !prev_alnum && word_start.is_none() {
                        word_start = Some((si, ci));
                    }
                    anywhere.get_or_insert((si, ci));
                }
            }
            prev_alnum = c.is_alphanumeric();
        }
    }
    if let Some((si, ci)) = word_start.or(anywhere).or(first)
        && let Some((_, s)) = segs.get_mut(si)
    {
        s.insert(ci, '&');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xml(s: &str) -> String {
        Prepared::new(s, false).xml
    }

    #[test]
    fn placeholders_become_tags() {
        assert_eq!(xml("Open {0} of {count}"), r#"Open <x id="0"/> of <x id="1"/>"#);
        assert_eq!(xml("Hello {{name}}, {}!"), r#"Hello <x id="0"/>, <x id="1"/>!"#);
        assert_eq!(xml("%s has %1$d files (%-5.2f%%)"), r#"<x id="0"/> has <x id="1"/> files (<x id="2"/><x id="3"/>)"#);
        assert_eq!(xml("%(user)s and %{count} and %lld and %@"), r#"<x id="0"/> and <x id="1"/> and <x id="2"/> and <x id="3"/>"#);
        assert_eq!(xml("Page %1 of %L2, %n items"), r#"Page <x id="0"/> of <x id="1"/>, <x id="2"/> items"#);
        assert_eq!(xml("Hi $USER$, ${x} $1"), r#"Hi <x id="0"/>, <x id="1"/> <x id="2"/>"#);
        assert_eq!(xml("Line\\nbreak \\u00e4 &nbsp;&#160;"), r#"Line<x id="0"/>break <x id="1"/> <x id="2"/><x id="3"/>"#);
        assert_eq!(xml("{count, number} and {d, date, short}"), r#"<x id="0"/> and <x id="1"/>"#);
    }

    #[test]
    fn plain_characters_stay_text() {
        assert_eq!(xml("50% off & more < 3 > 1"), "50% off &amp; more &lt; 3 &gt; 1");
        assert_eq!(xml("100%. {unclosed"), "100%. {unclosed");
        assert_eq!(xml("Cost: $ 5"), "Cost: $ 5");
    }

    #[test]
    fn tags_are_paired() {
        assert_eq!(xml("Click <b>here</b> now"), r#"Click <g id="0">here</g> now"#);
        assert_eq!(xml("<a href=\"x\">A <i>b</i></a><br/>"), r#"<g id="0">A <g id="1">b</g></g><x id="2"/>"#);
        // Unpaired and void tags as well as placeholders in angle brackets stay single.
        assert_eq!(xml("Line<br>break <project>.files"), r#"Line<x id="0"/>break <x id="1"/>.files"#);
        assert_eq!(xml("<b>bold <i>open</b>"), r#"<g id="0">bold <x id="1"/>open</g>"#);
    }

    #[test]
    fn white_space_and_restoring() {
        let p = Prepared::new("  Save {0}?\n", false);
        assert_eq!(p.xml, r#"Save <x id="0"/>?"#);
        let r = p.restore(r#"<x id="0"/> speichern?"#).unwrap();
        assert_eq!(r, Restored { text: "  {0} speichern?\n".into(), exact: true });
        // A missing or doubled placeholder is not exact.
        assert!(!p.restore("Speichern?").unwrap().exact);
        assert!(!p.restore(r#"<x id="0"/> <x id="0"/>?"#).unwrap().exact);
        // Unknown tags or ids are no answer to this text.
        assert_eq!(p.restore(r#"<x id="7"/>"#), None);
        assert_eq!(p.restore(r#"<y id="0"/>"#), None);
        assert_eq!(p.restore(r#"<g id="0">"#), None);
    }

    #[test]
    fn restores_pairs_and_entities() {
        let p = Prepared::new("Click <b class=\"k\">here</b> & go", false);
        assert_eq!(p.xml, r#"Click <g id="0">here</g> &amp; go"#);
        let r = p.restore(r#"Klicken Sie <g id="0">hier</g> &amp; los &#x2192; &lt;3"#).unwrap();
        assert_eq!(r, Restored { text: "Klicken Sie <b class=\"k\">hier</b> & los → <3".into(), exact: true });
        let r = p.restore(r#"<g id="0"/> und los"#).unwrap();
        assert_eq!(r.text, "<b class=\"k\"></b> und los");
        // A pair answered as a single placeholder (and the other way round) is no answer.
        assert_eq!(p.restore(r#"Text <x id="0"></x>"#), None);
        assert_eq!(Prepared::new("{0}", false).restore(r#"<g id="0">x</g>"#), None);
        let r = Prepared::new("{0} files", false).restore(r#"<x id="0"></x> Dateien"#).unwrap();
        assert_eq!(r, Restored { text: "{0} Dateien".into(), exact: true });
    }

    #[test]
    fn line_breaks_are_checked() {
        let p = Prepared::new("First line\nsecond line", false);
        assert_eq!(p.xml, "First line\nsecond line");
        assert!(p.restore("Erste Zeile\nzweite Zeile").unwrap().exact);
        assert!(!p.restore("Erste Zeile zweite Zeile").unwrap().exact);
    }

    #[test]
    fn hotkeys() {
        let p = Prepared::new("&Save", true);
        assert_eq!(p.xml, "Save");
        assert_eq!(p.restore("Speichern").unwrap(), Restored { text: "&Speichern".into(), exact: true });
        // The letter at the start of a word is preferred, otherwise anywhere, otherwise the first letter.
        let p = Prepared::new("E&xit", true);
        assert_eq!(p.restore("Beenden mit x").unwrap().text, "Beenden mit &x");
        assert_eq!(p.restore("Text").unwrap().text, "Te&xt");
        assert_eq!(p.restore("Beenden").unwrap(), Restored { text: "&Beenden".into(), exact: true });
        // `&&` is a literal ampersand, entities are no hotkeys, several `&` are no hotkeys either.
        let p = Prepared::new("Tom && &Jerry", true);
        assert_eq!(p.xml, r#"Tom <x id="0"/> Jerry"#);
        assert_eq!(p.restore(r#"Tom <x id="0"/> Jerry"#).unwrap().text, "Tom && &Jerry");
        assert_eq!(Prepared::new("R&D &amp; Q&A", true).xml, r#"R&amp;D <x id="0"/> Q&amp;A"#);
        // Without hotkeys `&` is text.
        assert_eq!(Prepared::new("&Open", false).xml, "&amp;Open");
    }

    #[test]
    fn only_placeholders_is_nothing_to_translate() {
        assert!(!Prepared::new("{0}: %s (42)", false).has_text());
        assert!(Prepared::new("{0} files", false).has_text());
    }
}
