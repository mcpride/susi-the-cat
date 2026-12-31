//! Merge conflicts as the extension gets them: from the index of git or from conflict markers.

use susi_core::merge::{Choice, Side};
use susi_wasm::lines;
use susi_wasm::merge::{MergeSession, Stages};

/// A project; `native` is the original of the only row, `de` its translation.
fn slp(native: &str, de: &str, date: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<document version=\"4.0.374\" date=\"20260101000000\" scan=\"1\">\n  <lang id=\"de\"/>\n  \
         <source class=\"TJsonSource\" name=\"en.json\" original=\"en\" date=\"20260101000000\">\n    <node class=\"TJsonNode\" name=\"en.json\">\n      \
         <row id=\"a\">\n        <native>{native}</native>\n        <lang id=\"de\" status=\"3\" date=\"{date}\">{de}</lang>\n      </row>\n    </node>\n  </source>\n</document>\n"
    )
}

/// The texts with markers around the lines from the first to the last difference.
fn markers(ours: &str, theirs: &str, base: Option<&str>) -> String {
    let (o, t): (Vec<&str>, Vec<&str>) = (ours.lines().collect(), theirs.lines().collect());
    let b: Option<Vec<&str>> = base.map(|b| b.lines().collect());
    let same = |i: usize| o[i] == t[i] && b.as_ref().is_none_or(|b| b[i] == o[i]);
    let first = (0..o.len()).find(|&i| !same(i)).unwrap();
    let last = (0..o.len()).rfind(|&i| !same(i)).unwrap();
    let part = |v: &[&str]| v[first..=last].iter().map(|l| format!("{l}\n")).collect::<String>();
    let base = b.map(|b| format!("||||||| 1234567\n{}", part(&b))).unwrap_or_default();
    let (head, tail) = (o[..first].join("\n"), o[last + 1..].join("\n"));
    format!("{head}\n<<<<<<< HEAD\n{}{base}=======\n{}>>>>>>> feature\n{tail}\n", part(&o), part(&t))
}

const OLD: &str = "20260101000000";
const NEW: &str = "20260201000000";
const NEWER: &str = "20260301000000";

fn merged(s: &MergeSession, document: &str) -> String {
    s.result(document).map_or_else(|| document.to_string(), |e| lines::apply(&lines::split(document), &e))
}

#[test]
fn versions_from_git() {
    let (base, ours, theirs) = (slp("One", "Eins", OLD), slp("One", "Uno", NEW), slp("One", "Ein", NEWER));
    let document = markers(&ours, &theirs, None);
    let stages = || Stages { base: Some(base.clone()), ours: ours.clone(), theirs: theirs.clone() };
    let mut s = MergeSession::open("/ws/a.slp", &document, Some(stages())).unwrap();
    let v = s.view();
    assert_eq!(v.labels, ["HEAD", "feature"]);
    assert!(v.notes.is_empty(), "{:?}", v.notes);
    assert_eq!((v.open, v.conflicts.len()), (0, 1));
    let c = &v.conflicts[0];
    assert_eq!((c.suggested, c.reason.as_str(), c.editable), (Side::Theirs, "newer", true));
    assert_eq!(c.base.as_ref().unwrap().text, "Eins");
    assert!(merged(&s, &document).contains(">Ein</lang>"));

    s.choose(&c.id, Some(Choice::Text("Eins & <zwei>".into())));
    let text = merged(&s, &document);
    assert!(text.contains(">Eins &amp; &lt;zwei"), "{text}");
    assert!(!text.contains("<<<<<<<") && !text.contains(">>>>>>>"));
    s.choose_all(Some(Side::Ours));
    assert!(merged(&s, &document).contains(">Uno</lang>"));
    s.choose_all(None);
    assert!(s.view().conflicts[0].choice.is_none());
    assert!(merged(&s, &document).contains(">Ein</lang>"));
}

#[test]
fn versions_from_markers() {
    let (base, ours, theirs) = (slp("One", "Eins", OLD), slp("One", "Uno", NEW), slp("One", "Ein", NEWER));
    let with_base = MergeSession::open("/ws/a.slp", &markers(&ours, &theirs, Some(&base)), None).unwrap().view();
    assert!(with_base.notes.is_empty() && with_base.conflicts[0].base.is_some());
    let document = markers(&ours, &theirs, None);
    let without = MergeSession::open("/ws/a.slp", &document, None).unwrap().view();
    assert_eq!((without.notes.len(), without.conflicts.len()), (1, 1));

    // Merged crosswise before: the common version of git has conflicts itself.
    let stages = Stages { base: Some(document.clone()), ours, theirs };
    let v = MergeSession::open("/ws/a.slp", &document, Some(stages)).unwrap().view();
    assert_eq!((v.notes.len(), v.conflicts.len()), (1, 1));
}

#[test]
fn incomplete_conflicts_are_errors() {
    let ours = slp("One", "Eins", OLD);
    assert!(MergeSession::open("/ws/a.slp", &ours, None).is_err());
    assert!(MergeSession::open("/ws/a.slp", &format!("<<<<<<< HEAD\n{ours}"), None).is_err());
    let document = markers(&ours, &slp("One", "Ein</b>", NEW), None);
    assert!(MergeSession::open("/ws/a.slp", &document, None).is_err());
}

#[test]
fn source_files_decide_on_the_original() {
    let (base, ours, theirs) = (slp("One", "Eins", OLD), slp("Two", "Eins", OLD), slp("Three", "Eins", OLD));
    let document = markers(&ours, &theirs, Some(&base));
    let mut s = MergeSession::open("/ws/a.slp", &document, None).unwrap();
    assert_eq!(s.view().open, 1);
    let mut run = |file: Option<&str>| {
        s.clear_files();
        for _ in 0..20 {
            let check = s.check_sources();
            if check.missing.is_empty() {
                return (check.errors.len(), s.view());
            }
            for m in check.missing {
                let bytes = file.filter(|_| m.path.ends_with("/en.json")).map(|f| f.as_bytes().to_vec());
                if m.folder { s.add_folder(&m.path, None) } else { s.add_file(&m.path, bytes, 0.0) }
            }
        }
        panic!("no end of missing files");
    };
    let (errors, v) = run(Some("{ \"a\": \"Three\" }"));
    assert_eq!((errors, v.open, v.conflicts[0].suggested), (0, 0, Side::Theirs));
    // The answer of an earlier comparison does not stay.
    let (errors, v) = run(None);
    assert_eq!((errors, v.open), (1, 1));
}
