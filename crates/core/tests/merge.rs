//! Merging projects: only what both sides have changed differently is a conflict.

use std::path::{Path, PathBuf};

use susi_core::merge::{Choice, ConflictKind, Decisions, Merge, Reason, Side, check_sources, merge, split_conflicts};
use susi_core::model::{Item, Project, Row};
use susi_core::{RowStatus, TranslationStatus, ops, slp};

/// A project with one JSON source; rows: id, original, German text with its date.
fn project(rows: &[(&str, &str, &str, &str)]) -> Project {
    let rows: String = rows
        .iter()
        .map(|(id, native, de, date)| {
            let de = if de.is_empty() { String::new() } else { format!("<lang id=\"de\" status=\"3\" date=\"{date}\">{de}</lang>") };
            format!("<row id=\"{id}\"><native>{native}</native>{de}</row>")
        })
        .collect();
    parse(&format!(
        "<document version=\"4.0.374\" date=\"20260101000000\" scan=\"1\"><lang id=\"de\"/><lang id=\"fr\"/>\
         <source class=\"TJsonSource\" name=\"en.json\" original=\"en\" date=\"20260101000000\"><node class=\"TJsonNode\" name=\"en.json\">{rows}</node></source></document>"
    ))
}

fn parse(text: &str) -> Project {
    slp::parse(text.as_bytes()).unwrap()
}

const BASE: [(&str, &str, &str, &str); 3] = [("a", "One", "Eins", "20260101000000"), ("b", "Two", "Zwei", "20260101000000"), ("c", "Three", "", "")];

fn row<'a>(p: &'a Project, id: &str) -> &'a Row {
    let r = p.find_row(id).unwrap_or_else(|| panic!("no row {id}"));
    p.row(&r).unwrap()
}

fn edit(p: &mut Project, id: &str, f: impl FnOnce(&mut Row)) {
    let r = p.find_row(id).unwrap();
    f(p.row_mut(&r).unwrap());
}

fn translate(p: &mut Project, id: &str, text: &str, date: &str) {
    edit(p, id, |r| {
        r.set_translation("de", text, TranslationStatus::Translated);
        r.translation_mut("de").unwrap().attrs.set("date", date);
    });
}

/// What a scan does with a changed original.
fn rescan(p: &mut Project, id: &str, native: &str, date: &str) {
    edit(p, id, |r| {
        r.native = Some(native.into());
        r.attrs.set("changed", date);
        r.set_status(RowStatus::Changed);
        for t in &mut r.translations {
            t.attrs.set("invalidated", "1");
            t.set_status(TranslationStatus::ForReview);
        }
    });
}

fn ids(p: &Project) -> Vec<String> {
    p.rows().iter().map(|r| p.row(r).unwrap().id().to_string()).collect()
}

fn plain(b: &Project, o: &Project, t: &Project) -> Merge {
    merge(Some(b), o, t, &Decisions::default())
}

fn choose(m: &Merge, choice: Choice) -> Decisions {
    Decisions { choices: m.conflicts.iter().map(|c| (c.id.clone(), choice.clone())).collect(), ..Default::default() }
}

fn text(p: &Project) -> String {
    String::from_utf8(slp::to_bytes(p)).unwrap()
}

#[test]
fn different_cells_and_dates_are_no_conflict() {
    let b = project(&BASE);
    let (mut o, mut t) = (b.clone(), b.clone());
    translate(&mut o, "a", "Eins!", "20260201000000");
    o.attrs.set("date", "20260201000000");
    o.attrs.set("scan", "9");
    translate(&mut t, "b", "Zwei!", "20260301000000");
    edit(&mut t, "a", |r| r.set_translation("fr", "Un", TranslationStatus::Complete));
    t.attrs.set("date", "20260301000000");
    t.attrs.set("scan", "10");
    let m = plain(&b, &o, &t);
    assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
    assert_eq!(m.taken, 2);
    assert_eq!((row(&m.project, "a").text("de"), row(&m.project, "a").text("fr")), (Some("Eins!"), Some("Un")));
    assert_eq!(row(&m.project, "b").text("de"), Some("Zwei!"));
    assert_eq!((m.project.attrs.get("date"), m.project.attrs.get("scan")), (Some("20260301000000"), Some("10")));
}

#[test]
fn the_newer_translation_is_suggested_and_the_choice_counts() {
    let b = project(&BASE);
    let (mut o, mut t) = (b.clone(), b.clone());
    translate(&mut o, "a", "Alt", "20260201000000");
    translate(&mut t, "a", "Neu", "20260301000000");
    let m = plain(&b, &o, &t);
    let [c] = &m.conflicts[..] else { panic!("{:?}", m.conflicts) };
    assert_eq!((c.kind, c.suggested, c.reason, c.is_open()), (ConflictKind::Translation, Side::Theirs, Reason::Newer, false));
    assert_eq!((c.context.as_str(), c.lang.as_deref(), c.original.as_deref()), ("en.json/a", Some("de"), Some("One")));
    assert_eq!(c.base.as_ref().unwrap().text, "Eins");
    assert_eq!(row(&m.project, "a").text("de"), Some("Neu"));

    let m = merge(Some(&b), &o, &t, &choose(&m, Choice::Side(Side::Ours)));
    assert_eq!(row(&m.project, "a").text("de"), Some("Alt"));
    let m = merge(Some(&b), &o, &t, &choose(&m, Choice::Text("Selbst".into())));
    let de = row(&m.project, "a").translation("de").unwrap();
    assert_eq!((de.text.as_str(), de.status()), ("Selbst", TranslationStatus::Translated));
    assert!(de.attrs.get("date").unwrap() > "20260301000000");

    translate(&mut o, "a", "Alt", "20260301000000");
    let m = plain(&b, &o, &t);
    assert!(m.conflicts[0].is_open(), "the same time is no reason");
    // Work of a person before a machine, whatever is newer.
    edit(&mut t, "a", |r| assert!(r.set_tstatus("de", TranslationStatus::AutoTranslated)));
    translate(&mut o, "a", "Alt", "20260201000000");
    let c = &plain(&b, &o, &t).conflicts[0];
    assert_eq!((c.suggested, c.reason), (Side::Ours, Reason::Status));
}

#[test]
fn a_translation_of_the_old_original_is_kept_for_review() {
    let b = project(&BASE);
    let (mut o, mut t) = (b.clone(), b.clone());
    rescan(&mut o, "a", "One file", "20260201000000");
    translate(&mut t, "a", "Ein", "20260301000000");
    for (o, t) in [(&o, &t), (&t, &o)] {
        let m = plain(&b, o, t);
        assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
        let r = row(&m.project, "a");
        assert_eq!((r.original(), r.text("de"), r.tstatus("de")), ("One file", Some("Ein"), TranslationStatus::ForReview));
        assert_eq!(r.translation("de").unwrap().attrs.get("invalidated"), Some("1"));
        assert_eq!(r.status(), RowStatus::Changed);
    }
    // Translated again after the scan: suggested although it is older.
    translate(&mut o, "a", "Eine Datei", "20260202000000");
    let m = plain(&b, &o, &t);
    assert_eq!((m.conflicts[0].suggested, m.conflicts[0].reason), (Side::Ours, Reason::Original));
    assert_eq!(row(&m.project, "a").tstatus("de"), TranslationStatus::Translated);
    // Only confirmed: that was for the old original.
    let mut t = b.clone();
    edit(&mut t, "a", |r| assert!(r.set_tstatus("de", TranslationStatus::Complete)));
    let mut o = b.clone();
    rescan(&mut o, "a", "One file", "20260201000000");
    let m = plain(&b, &t, &o);
    assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
    assert_eq!(row(&m.project, "a").tstatus("de"), TranslationStatus::ForReview);
}

#[test]
fn status_and_comments() {
    let b = project(&BASE);
    let (mut o, mut t) = (b.clone(), b.clone());
    edit(&mut o, "a", |r| assert!(r.set_tstatus("de", TranslationStatus::ForReview)));
    edit(&mut t, "a", |r| assert!(r.set_tstatus("de", TranslationStatus::Complete)));
    edit(&mut t, "a", |r| r.translation_mut("de").unwrap().set_comment("ok"));
    edit(&mut o, "b", |r| r.set_note("ours"));
    edit(&mut t, "b", |r| r.set_note("theirs"));
    let m = plain(&b, &o, &t);
    let kinds: Vec<_> = m.conflicts.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [ConflictKind::Status, ConflictKind::RowComment]);
    let de = row(&m.project, "a").translation("de").unwrap();
    assert_eq!((de.status(), de.comment()), (TranslationStatus::Complete, "ok"));
    let m = merge(Some(&b), &o, &t, &Decisions { choices: [(m.conflicts[1].id.clone(), Choice::Text("both".into()))].into(), ..Default::default() });
    assert_eq!(row(&m.project, "b").note(), "both");
}

#[test]
fn rows_are_added_in_order_and_removed() {
    let b = project(&BASE);
    let o = project(&[BASE[0], ("x", "X", "", ""), BASE[1], BASE[2]]);
    let t = project(&[BASE[0], ("y", "Y", "", ""), BASE[1], ("z", "Z", "", "")]);
    let m = plain(&b, &o, &t);
    assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
    assert_eq!(ids(&m.project), ["a", "x", "y", "b", "z"]);

    // Removed on one side, translated on the other one.
    let mut o = b.clone();
    translate(&mut o, "c", "Drei", "20260201000000");
    let m = plain(&b, &o, &t);
    let [c] = &m.conflicts[..] else { panic!("{:?}", m.conflicts) };
    assert_eq!((c.kind, c.suggested, c.reason, c.theirs.is_none()), (ConflictKind::Row, Side::Ours, Reason::Kept, true));
    assert_eq!(ids(&m.project), ["a", "y", "b", "c", "z"]);
    let m = merge(Some(&b), &o, &t, &choose(&m, Choice::Side(Side::Theirs)));
    assert_eq!(ids(&m.project), ["a", "y", "b", "z"]);

    // Without the base, nothing is lost.
    let m = merge(None, &o, &t, &Decisions::default());
    assert_eq!(ids(&m.project), ["a", "y", "b", "c", "z"]);
}

#[test]
fn languages() {
    let b = project(&BASE);
    let (mut o, mut t) = (b.clone(), b.clone());
    o.remove_language("de");
    t.add_language("it");
    let m = plain(&b, &o, &t);
    assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
    assert_eq!(m.project.language_ids(), ["fr", "it"]);
    assert_eq!(row(&m.project, "a").text("de"), None);

    translate(&mut t, "b", "Zwo", "20260201000000");
    let m = plain(&b, &o, &t);
    let [c] = &m.conflicts[..] else { panic!("{:?}", m.conflicts) };
    assert_eq!((c.kind, c.suggested), (ConflictKind::Language, Side::Theirs));
    assert_eq!(m.project.language_ids(), ["de", "fr", "it"]);
    assert_eq!((row(&m.project, "a").text("de"), row(&m.project, "b").text("de")), (Some("Eins"), Some("Zwo")));
    let m = merge(Some(&b), &o, &t, &choose(&m, Choice::Side(Side::Ours)));
    assert_eq!(m.project.language_ids(), ["fr", "it"]);
    assert_eq!(row(&m.project, "b").text("de"), None);
}

#[test]
fn properties_and_lists() {
    let doc = |method: &str, date: &str, items: &str| {
        parse(&format!(
            "<document><source class=\"TJsonSource\" name=\"en.json\" original=\"en\" writemethod=\"{method}\" date=\"{date}\"/>\
             <excludedoriginals>{items}</excludedoriginals></document>"
        ))
    };
    let b = doc("nwAll", "20260101000000", "<item>OK</item><item>No</item>");
    let o = doc("nwTranslated", "20260301000000", "<item>OK</item><item>No</item><item>A</item>");
    let t = doc("nwDifferent", "20260201000000", "<item>OK</item><item>B</item>");
    let m = plain(&b, &o, &t);
    let [c] = &m.conflicts[..] else { panic!("{:?}", m.conflicts) };
    assert_eq!((c.kind, c.field.as_deref(), c.is_open()), (ConflictKind::Attribute, Some("writemethod"), true));
    assert_eq!(m.project.sources[0].attrs.get("date"), Some("20260201000000"), "the earlier date, so that the source counts as changed");
    let items: Vec<String> = m.project.post[0].elements().map(|e| e.text()).collect();
    assert_eq!(items, ["OK", "A", "B"]);
}

#[test]
fn a_changed_paragraph_of_a_document_is_the_same_row() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.md");
    let mut b = Project::new();
    b.path = Some(dir.path().join("p.slp"));
    b.add_language("de");
    std::fs::write(&file, "First\n\nSecond text\n\nThird\n").unwrap();
    ops::add_source(&mut b, &file, "en").unwrap();
    let id = |p: &Project, native: &str| p.rows().iter().filter_map(|r| p.row(r)).find(|r| r.original() == native).unwrap().id().to_string();
    let second = id(&b, "Second text");
    translate(&mut b, &second, "Zweiter Text", "20260101000000");

    let mut o = b.clone();
    std::fs::write(&file, "First\n\nSecond changed text\n\nThird\n").unwrap();
    ops::scan_project(&mut o, None).unwrap();
    assert_ne!(id(&o, "Second changed text"), second);
    let mut t = b.clone();
    translate(&mut t, &second, "Der zweite Text", "20260201000000");
    for (o, t) in [(&o, &t), (&t, &o)] {
        let m = plain(&b, o, t);
        assert!(m.conflicts.is_empty(), "{:?}", m.conflicts);
        assert_eq!(m.project.rows().len(), 3);
        let r = row(&m.project, &id(&m.project, "Second changed text")).clone();
        assert_eq!((r.text("de"), r.tstatus("de")), (Some("Der zweite Text"), TranslationStatus::ForReview));
    }

    // Changed on both sides: the file decides, whatever is newer.
    let mut t = b.clone();
    std::fs::write(&file, "First\n\nSecond other text\n\nThird\n").unwrap();
    ops::scan_project(&mut t, None).unwrap();
    let m = plain(&b, &o, &t);
    assert_eq!(m.conflicts.iter().map(|c| c.kind).collect::<Vec<_>>(), [ConflictKind::Original]);
    let (sources, errors) = check_sources(&m);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(sources.values().collect::<Vec<_>>(), [&Side::Theirs]);
    let m = merge(Some(&b), &o, &t, &Decisions { sources, ..Default::default() });
    assert_eq!(m.conflicts[0].reason, Reason::SourceFile);
    assert_eq!(row(&m.project, &id(&m.project, "Second other text")).original(), "Second other text");
}

#[test]
fn source_files_decide_on_originals_and_rows() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("en.json");
    let (mut b, mut o, mut t) = (project(&BASE), project(&BASE), project(&BASE[..2]));
    for p in [&mut b, &mut o, &mut t] {
        p.path = Some(dir.path().join("p.slp"));
    }
    rescan(&mut o, "a", "One A", "20260201000000");
    rescan(&mut t, "a", "One B", "20260301000000");
    translate(&mut o, "c", "Drei", "20260201000000");
    let m = plain(&b, &o, &t);
    assert_eq!(
        m.conflicts.iter().map(|c| (c.kind, c.suggested)).collect::<Vec<_>>(),
        [(ConflictKind::Original, Side::Theirs), (ConflictKind::Row, Side::Ours)]
    );

    std::fs::write(&file, r#"{ "a": "One A", "b": "Two" }"#).unwrap();
    let (sources, errors) = check_sources(&m);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(m.conflicts.iter().map(|c| sources.get(&c.id)).collect::<Vec<_>>(), [Some(&Side::Ours), Some(&Side::Theirs)]);
    let decided = merge(Some(&b), &o, &t, &Decisions { sources, ..Default::default() });
    assert_eq!((ids(&decided.project), row(&decided.project, "a").original()), (vec!["a".to_string(), "b".into()], "One A"));

    std::fs::write(&file, r#"{ "a": "Third version", "b": "Two", "c": "Three" }"#).unwrap();
    let (sources, _) = check_sources(&m);
    assert_eq!(m.conflicts.iter().map(|c| sources.get(&c.id)).collect::<Vec<_>>(), [None, Some(&Side::Ours)]);

    std::fs::write(&file, "{\n<<<<<<< HEAD\n\"a\": \"One A\"\n=======\n\"a\": \"One B\"\n>>>>>>> x\n}").unwrap();
    let (sources, errors) = check_sources(&m);
    assert!(sources.is_empty() && errors.len() == 1 && errors[0].contains("en.json"), "{errors:?}");
    std::fs::remove_file(&file).unwrap();
    let (sources, errors) = check_sources(&m);
    assert!(sources.is_empty() && !errors.is_empty());
}

#[test]
fn conflict_markers() {
    let s = split_conflicts("a\r\n<<<<<<< HEAD\r\nb\r\n=======\r\nc\r\n>>>>>>> feature/x\r\nd\r\n").unwrap();
    assert_eq!((s.ours.as_str(), s.theirs.as_str(), s.base), ("a\r\nb\r\nd\r\n", "a\r\nc\r\nd\r\n", None));
    assert_eq!(s.labels, ["HEAD", "feature/x"]);
    // diff3, with a conflict in the base of two merge bases.
    let s = split_conflicts("<<<<<<< o\nb\n||||||| 123\n<<<<<<<<< x\n1\n=========\n2\n>>>>>>>>> y\n=======\nc\n>>>>>>> t").unwrap();
    assert_eq!((s.ours.as_str(), s.theirs.as_str()), ("b\n", "c\n"));
    assert_eq!(s.base.as_deref(), Some("<<<<<<<<< x\n1\n=========\n2\n>>>>>>>>> y\n"));
    for none in ["", "a\n=======\nb\n", "<<<<<<< HEAD\na\n=======\nb\n", "&lt;<<<<<< x\n"] {
        assert_eq!(split_conflicts(none), None, "{none:?}");
    }
}

fn projects(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            projects(&p, out);
        } else if p.extension().is_some_and(|x| x == "slp") {
            out.push(p);
        }
    }
}

/// Changes something in every third row, and every tenth one is removed.
fn change(items: &mut Vec<Item>, n: &mut usize) {
    items.retain_mut(|item| match item {
        Item::Node(node) => {
            change(&mut node.items, n);
            true
        }
        Item::Row(r) => {
            *n += 1;
            if n.is_multiple_of(3) && !r.is_data_or_raw() {
                r.set_translation("de", &format!("Text {n}"), TranslationStatus::Translated);
                r.set_note(&format!("Note {n}"));
            }
            !n.is_multiple_of(10)
        }
        Item::Other(_) => true,
    });
}

#[test]
fn changes_of_one_side_give_exactly_this_side() {
    let mut files = Vec::new();
    projects(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata"), &mut files);
    assert!(files.len() > 100);
    for f in files {
        let b = slp::parse(&std::fs::read(&f).unwrap()).unwrap();
        let mut changed = b.clone();
        let mut n = 0;
        for s in &mut changed.sources {
            change(&mut s.items, &mut n);
        }
        changed.attrs.set("date", "20990101000000");
        for (o, t, want) in [(&b, &b, &b), (&changed, &b, &changed), (&b, &changed, &changed), (&changed, &changed, &changed)] {
            let m = plain(&b, o, t);
            assert!(m.conflicts.is_empty(), "{}: {:?}", f.display(), m.conflicts);
            assert!(text(&m.project) == text(want), "{}", f.display());
        }
        let m = merge(None, &b, &b, &Decisions::default());
        assert!(m.conflicts.is_empty() && text(&m.project) == text(&b), "{}", f.display());
    }
}
