//! The session of the extension against the projects in `testdata/`: edits must give exactly the
//! text Susi writes, scan and build on files in memory the same results as on the disk.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use susi_core::{ops, slp};
use susi_wasm::lines;
use susi_wasm::session::{Edit, Needed, Outcome, Session, SourceValues, View};

fn testdata() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata")
}

fn projects(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            projects(&p, out);
        } else if p.extension().is_some_and(|x| x == "slp") {
            out.push(p);
        }
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

fn text(path: &Path) -> String {
    String::from_utf8(std::fs::read(path).unwrap()).unwrap().trim_start_matches('\u{feff}').to_string()
}

/// `text` after `edit`, as VS Code shows it.
fn apply(text: &str, edit: Option<&lines::LineEdit>) -> String {
    edit.map_or_else(|| text.replace("\r\n", "\n"), |e| lines::apply(&lines::split(text), e))
}

/// Path below `/ws/`; Windows puts the current drive in front of some of them.
fn in_workspace(path: &str) -> &str {
    path.split_once("/ws/").unwrap_or_else(|| panic!("outside of the workspace: {path}")).1
}

/// Plays the part of the extension: folders and files below `/ws` come from `root`.
struct Host {
    root: PathBuf,
    rounds: usize,
}

impl Host {
    fn load(&mut self, s: &mut Session, missing: &[Needed]) {
        self.rounds += 1;
        assert!(self.rounds < 40, "no end of missing files: {missing:?}");
        for m in missing {
            // Looked for in the folders above, too: `book.toml`.
            let path = m.path.split_once("/ws/").map_or_else(|| self.root.join("outside/of/it"), |(_, p)| self.root.join(p));
            if m.folder {
                let entries = std::fs::read_dir(&path).ok();
                s.add_folder(&m.path, entries.map(|e| e.flatten().map(|e| (e.file_name().to_string_lossy().to_string(), e.path().is_dir())).collect()));
            } else {
                s.add_file(&m.path, std::fs::read(&path).ok(), 1_700_000_000_000.0);
            }
        }
    }

    fn run(&mut self, s: &mut Session, f: impl Fn(&mut Session) -> Outcome) -> Outcome {
        self.rounds = 0;
        s.clear_files();
        loop {
            let out = f(s);
            if out.missing.is_empty() {
                return out;
            }
            assert!(out.edit.is_none() && out.files.is_empty(), "result in spite of missing files");
            self.load(s, &out.missing);
        }
    }
}

/// Session of `file` (relative to `root`) and its text.
fn open(root: &Path, file: &str) -> (Session, String) {
    let text = text(&root.join(file));
    (Session::open(&format!("/ws/{file}"), &text).unwrap(), text)
}

#[test]
fn edits_give_the_text_susi_writes() {
    let mut files = Vec::new();
    projects(&testdata(), &mut files);
    assert!(files.len() > 100, "testdata incomplete");
    let mut edited = 0;
    for f in &files {
        let name = f.display();
        let before = text(f);
        let mut s = Session::open("/ws/a.slp", &before).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!s.sync(&before).unwrap(), "{name}: read again without a change");
        let info = s.info();
        let Some(lang) = info.languages.last().map(|l| l.id.clone()) else { continue };
        s.set_view(View { lang: lang.clone(), ..Default::default() });
        let rows = s.rows(0, usize::MAX);
        let Some(row) = rows.iter().find(|r| !r.locked && !r.data) else { continue };
        let change = s.edit(info.revision, Edit::Text { row: row.id.clone(), lang: lang.clone(), text: "Neu & \"alt\"\n#1".into() }).unwrap();
        let after = apply(&before, change.edit.as_ref());
        let written = String::from_utf8(slp::to_bytes(&slp::parse(after.as_bytes()).unwrap())).unwrap();
        assert_eq!(after, written.trim_start_matches('\u{feff}').replace("\r\n", "\n"), "{name}");
        assert!(!s.sync(&after).unwrap(), "{name}: the session does not know its own change");
        assert_eq!(s.detail(&row.id, &lang).unwrap().text, "Neu & \"alt\"\n#1", "{name}");

        // Undo: the text of before comes back.
        assert!(s.sync(&before).unwrap());
        assert_eq!(s.detail(&row.id, &lang).unwrap().text, row_text(&before, &row.id, &lang), "{name}");
        edited += 1;
    }
    assert!(edited > 100, "only {edited} projects edited");
}

fn row_text(slp: &str, row: &str, lang: &str) -> String {
    Session::open("/ws/a.slp", slp).unwrap().detail(row, lang).unwrap().text
}

#[test]
fn scan_and_build_like_on_the_disk() {
    let mut built = 0;
    let mut files = Vec::new();
    projects(&testdata().join("projects"), &mut files);
    for f in files {
        let rel = f.strip_prefix(testdata().join("projects")).unwrap().to_string_lossy().replace('\\', "/");
        let tmp = tempfile::tempdir().unwrap();
        copy_dir(&testdata().join("projects"), tmp.path());
        let (mut s, before) = open(tmp.path(), &rel);
        let mut host = Host { root: tmp.path().to_path_buf(), rounds: 0 };

        let mut p = slp::load(&tmp.path().join(&rel)).unwrap();
        let missing_links = susi_core::custom_data::refresh_linked(&mut p).missing.len();
        let scan = ops::scan_project(&mut p, None).unwrap();
        let out = host.run(&mut s, |s| s.scan(None));
        assert!(out.summary.ends_with(&scan.summary()), "{rel}: {} / {}", out.summary, scan.summary());
        assert_eq!(out.errors.len(), missing_links + scan.errors.len(), "{rel}: {:?} / {:?}", out.errors, scan.errors);
        let scanned = slp::parse(apply(&before, out.edit.as_ref()).as_bytes()).unwrap();
        let rows = |p: &susi_core::Project| p.rows().iter().map(|r| (p.context(r), p.row(r).unwrap().original().to_string())).collect::<Vec<_>>();
        assert_eq!(rows(&scanned), rows(&p), "{rel}");

        let out = host.run(&mut s, |s| s.build(None));
        let from_memory: BTreeMap<String, Vec<u8>> = out.files.iter().map(|f| (f.clone(), s.built_file(f).unwrap().to_vec())).collect();
        let report = s.finish_build(&[]);
        let rep = ops::build_project(&p, &p.language_ids(), None);
        assert!(report.summary.ends_with(&rep.summary()), "{rel}: {} / {}", report.summary, rep.summary());
        assert_eq!(report.log.len(), rep.written.len());
        assert_eq!(from_memory.len(), rep.written.len(), "{rel}");
        for (path, bytes) in from_memory {
            assert_eq!(std::fs::read(tmp.path().join(in_workspace(&path))).unwrap(), bytes, "{rel}: {path}");
            built += 1;
        }
    }
    assert!(built > 3, "only {built} files built");
}

const WILDCARD: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<document version="4.0.374" date="20240101000000">
  <lang id="de"/>
  <source class="TJsonSource" name="src\*.json" original="en" subdirs="1">
  </source>
</document>
"#;

#[test]
fn wildcards_load_folders_and_report_missing_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let mut host = Host { root: tmp.path().to_path_buf(), rounds: 0 };
    let mut s = Session::open("/ws/a.slp", WILDCARD).unwrap();
    let out = host.run(&mut s, |s| s.scan(None));
    assert_eq!(out.errors.len(), 1, "a missing folder must not look like a success: {}", out.summary);

    std::fs::create_dir_all(tmp.path().join("src/sub")).unwrap();
    std::fs::write(tmp.path().join("src/a.json"), r#"{"a":"A"}"#).unwrap();
    std::fs::write(tmp.path().join("src/sub/b.json"), r#"{"b":"B"}"#).unwrap();
    let before = s.info().revision;
    let out = host.run(&mut s, |s| s.scan(None));
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(s.info().rows, 2);
    assert!(s.info().revision > before);
    // Ids of before the scan are refused.
    assert!(s.edit(before, Edit::Note { row: "0:0.0".into(), text: "x".into() }).is_err());
}

#[test]
fn failed_writes_are_errors_of_the_build() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join("src")).unwrap();
    std::fs::write(tmp.path().join("src/a.json"), r#"{"a":"A"}"#).unwrap();
    let mut host = Host { root: tmp.path().to_path_buf(), rounds: 0 };
    let mut s = Session::open("/ws/a.slp", WILDCARD).unwrap();
    host.run(&mut s, |s| s.scan(None));
    let out = host.run(&mut s, |s| s.build(None));
    assert_eq!(out.files.len(), 1);
    let report = s.finish_build(&[(out.files[0].clone(), "read-only".into())]);
    assert_eq!((report.log.len(), report.errors.len()), (0, 1));
}

#[test]
fn the_date_changes_only_when_saving() {
    let (mut s, before) = open(&testdata().join("projects"), "demo-ui/susi/demo.slp");
    let edit = s.touch().edit.unwrap();
    assert_eq!((edit.start, edit.end), (1, 2), "only the line of <document>");
    assert_ne!(apply(&before, Some(&edit)), before.replace("\r\n", "\n"));
}

#[test]
fn exclusions_of_the_desktop_file_hide_issues() {
    let root = testdata().join("slp/Gettext");
    let (mut s, _) = open(&root, "l10n.slp");
    let row = s.find_key("[0,\"messages.pot/%d file[0]\"]").unwrap();
    s.edit(s.info().revision, Edit::Text { row, lang: "ja".into(), text: "ファイル".into() }).unwrap();
    let mut host = Host { root: root.clone(), rounds: 0 };
    let mut all = 0;
    for with_file in [false, true] {
        s.clear_files();
        let result = loop {
            let v = s.validate(false);
            if v.missing.is_empty() {
                break v;
            }
            if with_file {
                host.load(&mut s, &v.missing);
            } else {
                for m in &v.missing {
                    s.add_file(&m.path, None, 0.0);
                }
            }
        };
        if with_file {
            assert!(result.issues.len() < all, "{} of {all}", result.issues.len());
        } else {
            all = result.issues.len();
        }
    }
}

#[test]
fn rows_are_found_again_by_their_key() {
    let (s, _) = open(&testdata().join("projects"), "demo-ui/susi/demo.slp");
    let row = s.row_range(3, 3).remove(0);
    assert_eq!(s.index_of(&row), Some(3));
    let key = s.key_of(&row).unwrap();
    assert_eq!(s.find_key(&key), Some(row));
    assert_eq!(s.find_key("[0,\"nope\"]"), None);
}

/// The session and VS Code have the same text after `edit`.
fn in_step(s: &mut Session, before: &str, edit: Option<&lines::LineEdit>) -> String {
    let after = apply(before, edit);
    assert!(!s.sync(&after).unwrap(), "the session does not know its own change");
    after
}

#[test]
fn languages_are_added_and_removed() {
    let (mut s, before) = open(&testdata().join("projects"), "demo-ui/susi/demo.slp");
    let langs = |s: &Session| s.info().languages.into_iter().map(|l| l.id).collect::<Vec<_>>();
    let old = langs(&s);
    let edit = s.edit(s.info().revision, Edit::AddLanguage { lang: "tr".into() }).unwrap().edit;
    let added = in_step(&mut s, &before, edit.as_ref());
    assert_eq!(langs(&s).len(), old.len() + 1);
    assert!(s.edit(s.info().revision, Edit::AddLanguage { lang: "tr".into() }).is_err());

    let edit = s.edit(s.info().revision, Edit::RemoveLanguage { lang: "tr".into() }).unwrap().edit;
    assert_eq!(in_step(&mut s, &added, edit.as_ref()), before.replace("\r\n", "\n"));
    let edit = s.edit(s.info().revision, Edit::RemoveLanguage { lang: "de".into() }).unwrap().edit;
    let without = in_step(&mut s, &before, edit.as_ref());
    assert!(!langs(&s).contains(&"de".to_string()) && !without.contains("<lang id=\"de\""));
}

#[test]
fn sources_are_added_changed_and_removed() {
    let tmp = tempfile::tempdir().unwrap();
    copy_dir(&testdata().join("projects/demo-ui"), tmp.path());
    std::fs::create_dir_all(tmp.path().join("res/values")).unwrap();
    std::fs::create_dir_all(tmp.path().join("res/values-de")).unwrap();
    let xml = "<resources><string name=\"a\">Hello</string></resources>";
    for f in ["res/values/strings.xml", "res/values-de/strings.xml"] {
        std::fs::write(tmp.path().join(f), xml).unwrap();
    }
    std::fs::write(tmp.path().join("book.toml"), "").unwrap();
    std::fs::write(tmp.path().join("intro.md"), "# Intro\n").unwrap();
    std::fs::write(tmp.path().join("app.properties"), "a=Hello\n").unwrap();
    let (mut s, before) = open(tmp.path(), "susi/demo.slp");
    let (rows, sources) = (s.info().rows, s.tree().len());
    let mut host = Host { root: tmp.path().to_path_buf(), rounds: 0 };
    let paths: Vec<String> = ["res/values/strings.xml", "intro.md", "app.properties", "nope.xyz", "missing.json"].iter().map(|f| format!("/ws/{f}")).collect();
    let out = host.run(&mut s, |s| s.add_sources(&paths, "en"));
    assert_eq!((s.info().rows, s.tree().len()), (rows + 3, sources + 3), "{:?}", out.errors);
    assert_eq!(out.errors.len(), 2, "{:?}", out.errors);
    let added = in_step(&mut s, &before, out.edit.as_ref());
    // Found out from the files around the source.
    assert!(added.contains("values-&lt;androidr&gt;") && added.contains("dialect=\"mdbook\""), "{added}");
    let again = host.run(&mut s, |s| s.add_sources(&paths[1..2], "en"));
    assert!(again.edit.is_none() && again.errors.len() == 1);

    let form = s.source_form(sources).unwrap();
    let value = |id: &str| form.fields.iter().find(|f| f.id == Some(id)).map(|f| f.value.clone());
    assert_eq!(value("original"), Some("en".into()));
    for (i, id) in [(1, "dialect"), (2, "encoding")] {
        assert!(s.source_form(sources + i).unwrap().fields.iter().any(|f| f.id == Some(id)), "{id}");
    }
    // OK without a change does not touch the document.
    let same = SourceValues { original: Some("en".into()), dir: value("dir").and_then(|v| v.as_str().map(Into::into)), ..Default::default() };
    assert!(s.edit(s.info().revision, Edit::SourceProps { source: sources, values: same }).unwrap().edit.is_none());
    let empty = SourceValues { original: Some(" ".into()), ..Default::default() };
    assert!(s.edit(s.info().revision, Edit::SourceProps { source: sources, values: empty }).is_err());
    let values = SourceValues { original: Some("en-GB".into()), method: Some(2), pattern: Some("x-<iso>.<ext>".into()), ..Default::default() };
    let edit = s.edit(s.info().revision, Edit::SourceProps { source: sources, values }).unwrap().edit;
    let changed = in_step(&mut s, &added, edit.as_ref());
    assert!(changed.contains("x-&lt;iso&gt;.&lt;ext&gt;") && changed.contains("original=\"en-GB\""));

    for _ in 0..3 {
        s.edit(s.info().revision, Edit::RemoveSource { source: sources }).unwrap();
    }
    assert_eq!((s.info().rows, s.tree().len()), (rows, sources));
    assert!(s.edit(s.info().revision, Edit::RemoveSource { source: sources }).is_err());
}

#[test]
fn every_kind_of_source_has_a_form() {
    let mut files = Vec::new();
    projects(&testdata(), &mut files);
    let mut ids = std::collections::BTreeSet::new();
    for f in &files {
        let mut s = Session::open("/ws/a.slp", &text(f)).unwrap();
        for i in 0..s.tree().len() {
            let form = s.source_form(i).unwrap();
            // All values of the form are accepted and are the ones the source has.
            let values: serde_json::Map<String, serde_json::Value> =
                form.fields.iter().filter_map(|f| f.id.map(|id| (id.to_string(), f.value.clone()))).collect();
            ids.extend(values.keys().cloned());
            let edit = serde_json::json!({ "kind": "sourceProps", "source": i, "values": values });
            s.edit(s.info().revision, serde_json::from_value(edit).unwrap()).unwrap();
            assert_eq!(serde_json::to_value(s.source_form(i).unwrap().fields).unwrap(), serde_json::to_value(form.fields).unwrap(), "{}", f.display());
        }
    }
    for id in ["pluralRows", "images"] {
        assert!(ids.contains(id), "no project with {id}");
    }
}

#[test]
fn validations_are_excluded_and_run_again() {
    let tmp = tempfile::tempdir().unwrap();
    copy_dir(&testdata().join("slp/Gettext"), tmp.path());
    std::fs::remove_file(tmp.path().join("l10n.sds")).unwrap();
    let (mut s, _) = open(tmp.path(), "l10n.slp");
    let row = s.find_key("[0,\"messages.pot/%d file[0]\"]").unwrap();
    s.edit(s.info().revision, Edit::Text { row, lang: "ja".into(), text: "ファイル".into() }).unwrap();
    let mut host = Host { root: tmp.path().to_path_buf(), rounds: 0 };
    let validate = |s: &mut Session, host: &mut Host| {
        s.clear_files();
        loop {
            let v = s.validate(false);
            if v.missing.is_empty() {
                break v.issues;
            }
            host.load(s, &v.missing);
        }
    };
    let all = validate(&mut s, &mut host);
    let excluded = all[0].exclusion.clone().unwrap();
    let write = |s: &mut Session, out: Outcome| {
        assert_eq!(out.files.len(), 1);
        std::fs::write(tmp.path().join(in_workspace(&out.files[0])), s.built_file(&out.files[0]).unwrap()).unwrap();
    };
    let out = host.run(&mut s, |s| s.change_exclusions(std::slice::from_ref(&excluded), &[]).unwrap());
    write(&mut s, out);
    let left = validate(&mut s, &mut host);
    assert!(left.len() < all.len() && left.iter().all(|i| i.exclusion.as_ref() != Some(&excluded)));
    // As the GUI reads it.
    assert_eq!(slp::load(&tmp.path().join("l10n.slp")).unwrap().desktop.exclusions(), std::slice::from_ref(&excluded));

    s.clear_files();
    let missing = s.exclusions().unwrap().missing;
    host.load(&mut s, &missing);
    let list = s.exclusions().unwrap().list;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].exclusion, excluded);
    let out = host.run(&mut s, |s| s.change_exclusions(&[], std::slice::from_ref(&excluded)).unwrap());
    write(&mut s, out);
    assert_eq!(validate(&mut s, &mut host).len(), all.len());

    // An unreadable file is not overwritten.
    std::fs::write(tmp.path().join("l10n.sds"), "<desktop").unwrap();
    s.clear_files();
    host.load(&mut s, &missing);
    assert!(s.change_exclusions(&[excluded], &[]).is_err());
}
