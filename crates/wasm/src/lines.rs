//! Changes of the project as replaced lines of the text document.

use serde::Serialize;

/// Lines `start..end` of the document are replaced by `text` (complete lines, `\n`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LineEdit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// The lines of a document without their line ends. VS Code decides on `\n` or `\r\n` itself.
pub fn split(text: &str) -> Vec<String> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect()
}

/// The one block of lines in which `new` differs from `old`; `None` if they are equal.
pub fn diff(old: &[String], new: &[String]) -> Option<LineEdit> {
    if old == new {
        return None;
    }
    // The last line has no line end, so it is never replaced: a project ends with a line break.
    let limit = old.len().min(new.len()).saturating_sub(1);
    let start = old.iter().zip(new).take(limit).take_while(|(a, b)| a == b).count();
    let same_end = old.iter().rev().zip(new.iter().rev()).take(limit + 1 - start).take_while(|(a, b)| a == b).count();
    let (end, new_end) = (old.len() - same_end, new.len() - same_end);
    let mut text = new.get(start..new_end).unwrap_or_default().join("\n");
    if new_end < new.len() && new_end > start {
        text.push('\n');
    }
    Some(LineEdit { start, end, text })
}

/// `old` after `edit`, as VS Code applies it. A range past the last line ends at its end.
pub fn apply(old: &[String], edit: &LineEdit) -> String {
    let mut out = String::new();
    for l in old.iter().take(edit.start) {
        out.push_str(l);
        out.push('\n');
    }
    out.push_str(&edit.text);
    out.push_str(&old.get(edit.end..).unwrap_or_default().join("\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(old: &str, new: &str) -> Option<(usize, usize)> {
        let (o, n) = (split(old), split(new));
        let edit = diff(&o, &n);
        assert_eq!(edit.as_ref().map_or_else(|| old.to_string(), |e| apply(&o, e)), new, "{old:?} -> {new:?}");
        edit.map(|e| (e.start, e.end))
    }

    #[test]
    fn replaces_only_the_changed_lines() {
        assert_eq!(check("a\nb\nc\n", "a\nb\nc\n"), None);
        assert_eq!(check("a\nb\nc\n", "a\nx\nc\n"), Some((1, 2)));
        assert_eq!(check("a\nb\nc\n", "a\nc\n"), Some((1, 2)));
        assert_eq!(check("a\nc\n", "a\nb\nc\n"), Some((1, 1)));
        assert_eq!(check("a\na\n", "a\na\na\n"), Some((2, 2)));
        assert_eq!(check("a\n", "b\n"), Some((0, 1)));
    }

    #[test]
    fn handles_documents_without_a_final_line_break() {
        check("a\nb", "a\nb\n");
        check("a\nb", "a\nc\n");
        check("a", "a\nb\n");
        check("", "a\nb\n");
        check("a\nb\n", "a\nb");
        check("a\nb\n", "");
    }

    #[test]
    fn ignores_the_kind_of_line_ends() {
        assert_eq!(diff(&split("a\r\nb\r\n"), &split("a\nb\n")), None);
    }
}
