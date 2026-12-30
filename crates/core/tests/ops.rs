//! Scan/build against copies of the project fixtures in `testdata/projects`.

use std::path::{Path, PathBuf};

use susi_core::{ops, slp};

fn testdata() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let p = e.path();
        let t = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &t);
        } else {
            std::fs::copy(&p, &t).unwrap();
        }
    }
}

/// Copies all JSON projects: `demo-ui` references a source of `demo-widget`.
fn projects_copy() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    for name in ["demo-ui", "demo-settings", "demo-widget"] {
        copy_dir(&testdata().join("projects").join(name), &tmp.path().join(name));
    }
    tmp
}

#[test]
fn json_project_scan_and_build() {
    let tmp = projects_copy();
    let root = tmp.path().join("demo-ui");
    let mut p = slp::load(&root.join("susi/demo.slp")).unwrap();
    let before = slp::to_bytes(&p);

    let rep = ops::scan_project(&mut p, None).unwrap();
    assert!(rep.errors.is_empty(), "{:?}", rep.errors);
    assert_eq!((rep.files, rep.new, rep.changed, rep.unused), (2, 0, 0, 0));
    assert_eq!(rep.total, 210);

    let i18n = root.join("src/assets/i18n");
    std::fs::remove_file(i18n.join("de_v5.json")).unwrap();
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    assert_eq!(b.written.len() + b.unchanged.len(), 32, "16 languages x 2 sources");
    assert!(b.written.contains(&ops::normalize(&i18n.join("de_v5.json"))));

    let de = std::fs::read(i18n.join("de_v5.json")).unwrap();
    assert!(de.starts_with(b"{\r\n  \""), "style of the original must be kept");
    let v: serde_json::Value = serde_json::from_slice(&de).unwrap();
    let r = p.find_row("sis.json/RAVUBI.ETOJA").unwrap();
    let expected = p.row(&r).unwrap().text("de").unwrap();
    assert_eq!(v["RAVUBI"]["ETOJA"], expected);

    // Scanning an unchanged source must not alter rows (only scan counters and the file date,
    // which differs because of the checkout).
    for (src, orig) in p.sources.iter_mut().zip(slp::parse(&before).unwrap().sources) {
        src.attrs.set("date", orig.attrs.get("date").unwrap().to_string());
    }
    let after = String::from_utf8(slp::to_bytes(&p)).unwrap();
    let strip = |s: &str| s.lines().skip(2).collect::<Vec<_>>().join("\n");
    assert_eq!(strip(&after), strip(&String::from_utf8(before).unwrap()));
}

/// Sisulizer writes the date of a source in UTC and compares it with the file; a local time makes it
/// report an unchanged file as older. Winter and summer, so that a daylight saving offset shows too.
#[test]
fn source_date_is_utc_like_sisulizer() {
    let tmp = tempfile::tempdir().unwrap();
    let json = tmp.path().join("en.json");
    std::fs::write(&json, r#"{"a": "Hello"}"#).unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(tmp.path().join("t.slp"));
    let (si, _) = ops::add_source(&mut p, &json, "en").unwrap();
    let cases = [
        (1_768_478_400_000, "20260115120000"),
        (1_784_116_800_000, "20260715120000"),
        // Rounded up to even seconds.
        (1_784_116_800_300, "20260715120002"),
        (1_784_116_801_000, "20260715120002"),
    ];
    for (millis, expected) in cases {
        let time = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(millis);
        std::fs::File::options().write(true).open(&json).unwrap().set_modified(time).unwrap();
        ops::scan_project(&mut p, None).unwrap();
        assert_eq!(p.sources[si].attrs.get("date"), Some(expected));
    }
}

/// Scanning must find exactly the differences Sisulizer finds: `demo-ui` is in sync with its sources,
/// `demo-settings` lacks two keys added to its source after the last scan, and `demo-widget` is an old
/// project whose source has been rewritten since.
#[test]
fn json_projects_scan_like_sisulizer() {
    let tmp = projects_copy();
    for (name, expected) in [("demo-ui", (2, 0, 0, 0)), ("demo-settings", (1, 2, 0, 0)), ("demo-widget", (1, 22, 0, 4))] {
        let mut p = slp::load(&tmp.path().join(name).join("susi/demo.slp")).unwrap();
        let rep = ops::scan_project(&mut p, None).unwrap();
        assert!(rep.errors.is_empty(), "{name}: {:?}", rep.errors);
        assert_eq!((rep.files, rep.new, rep.changed, rep.unused), expected, "{name}");
        let b = ops::build_project(&p, &[], None);
        assert!(b.errors.is_empty(), "{name}: {:?}", b.errors);
    }
}

#[test]
fn resx_build_matches_sisulizer_output() {
    let dir = testdata().join("projects/wpf-resources");
    let tmp = tempfile::tempdir().unwrap();
    for f in ["Resources.slp", "Resources.resx"] {
        std::fs::copy(dir.join(f), tmp.path().join(f)).unwrap();
    }
    let p = slp::load(&tmp.path().join("Resources.slp")).unwrap();
    let b = ops::build_project(&p, &["de".to_string()], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let ours = std::fs::read(tmp.path().join("Resources.de.resx")).unwrap();
    let theirs = std::fs::read(dir.join("Resources.de.resx")).unwrap();
    let a = susi_core::formats::resx::scan(&ours).unwrap();
    let b = susi_core::formats::resx::scan(&theirs).unwrap();
    assert_eq!(a, b);
    let s = String::from_utf8_lossy(&ours);
    let t = String::from_utf8_lossy(&theirs);
    assert_eq!(s.matches("<data ").count(), t.matches("<data ").count(), "non-string data must be removed");
}

#[test]
fn add_source_creates_node_and_rows() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join("i18n")).unwrap();
    std::fs::write(tmp.path().join("i18n/en.json"), "{\n  \"A\": {\n    \"B\": \"Hello\"\n  }\n}\n").unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(tmp.path().join("prj/test.slp"));
    p.add_language("de");
    let (si, rep) = ops::add_source(&mut p, &tmp.path().join("i18n/en.json"), "en").unwrap();
    assert_eq!(rep.new, 1);
    assert_eq!(p.sources[si].name(), "..\\i18n\\en.json");
    let r = p.find_row("en.json/A.B").unwrap();
    p.row_mut(&r).unwrap().set_translation("de", "Hallo", susi_core::TranslationStatus::Translated);
    p.sources[si].set_output_pattern(".", "<iso>.<ext>");
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let out = std::fs::read_to_string(tmp.path().join("i18n/de.json")).unwrap();
    assert_eq!(out, "{\n  \"A\": {\n    \"B\": \"Hallo\"\n  }\n}\n");
    slp::save(&mut p, &tmp.path().join("prj/test.slp")).unwrap();
    let again = slp::load(&tmp.path().join("prj/test.slp")).unwrap();
    assert_eq!(again.rows().len(), 1);
}

#[test]
fn po_source_scan_build_and_mo() {
    let tmp = tempfile::tempdir().unwrap();
    let pot = "msgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=CHARSET\\n\"\n\n#. Button\nmsgid \"Save\"\nmsgstr \"\"\n\nmsgid \"Quit\"\nmsgstr \"\"\n\nmsgid \"One file\"\nmsgid_plural \"%d files\"\nmsgstr[0] \"\"\nmsgstr[1] \"\"\n";
    std::fs::create_dir_all(tmp.path().join("locale")).unwrap();
    std::fs::write(tmp.path().join("locale/messages.pot"), pot).unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(tmp.path().join("app.slp"));
    p.add_language("de");
    let (si, rep) = ops::add_source(&mut p, &tmp.path().join("locale/messages.pot"), "en").unwrap();
    assert_eq!(p.sources[si].class(), "TPoSource");
    // 2 header fields + 2 messages + 3 plural rows (default).
    assert_eq!(rep.new, 7, "{:?}", rep.errors);
    let save = p.find_row("messages.pot/Save").unwrap();
    assert_eq!(p.row(&save).unwrap().note(), "Button");
    for (id, text) in [("Save", "Speichern"), ("One file[0]", "Eine Datei"), ("One file[1]", "%d Dateien")] {
        let r = p.find_row(&format!("messages.pot/{id}")).unwrap();
        p.row_mut(&r).unwrap().set_translation("de", text, susi_core::TranslationStatus::Translated);
    }
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let de = tmp.path().join("locale/de/messages.po");
    assert_eq!(b.written, [ops::normalize(&de), ops::normalize(&de.with_extension("mo"))]);
    let po = std::fs::read_to_string(&de).unwrap();
    assert!(po.contains("msgid \"Save\"\nmsgstr \"Speichern\""), "{po}");
    assert!(po.contains("msgid \"Quit\"\nmsgstr \"\""), "{po}");
    assert!(po.contains("msgstr[1] \"%d Dateien\""), "{po}");
    assert!(po.contains("\"Language: de\\n\""), "{po}");
    let mo = std::fs::read(de.with_extension("mo")).unwrap();
    assert_eq!(mo[..4], 0x9504_12de_u32.to_le_bytes());
    assert_eq!(u32::from_le_bytes([mo[8], mo[9], mo[10], mo[11]]), 3, "header, Save and the plural message");
    // A second build changes nothing (deterministic revision date).
    let b = ops::build_project(&p, &[], None);
    assert_eq!((b.written.len(), b.unchanged.len()), (0, 2));
}

#[test]
fn tsv_catalog_is_its_own_localized_file() {
    let tmp = tempfile::tempdir().unwrap();
    let i18n = tmp.path().join("i18n");
    std::fs::create_dir_all(&i18n).unwrap();
    let de = "# German catalog\n\n# Menus\n\tOpen\tÖffnen\nmenu\tFile\tDatei\n\tQuit\t\n@plural\t{n} file|{n} files\t{n} Datei|{n} Dateien\n";
    std::fs::write(i18n.join("de-app.tsv"), de).unwrap();
    std::fs::write(i18n.join("fr-app.tsv"), "\tOpen\tOuvrir\n\tUnknown\tInconnu\n").unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(tmp.path().join("app.slp"));
    for l in ["en", "de", "fr"] {
        p.add_language(l);
    }
    let (si, rep) = ops::add_source(&mut p, &i18n.join("de-app.tsv"), "en").unwrap();
    assert_eq!(p.sources[si].class(), "TTsvSource");
    assert_eq!(p.sources[si].output_pattern().1, "<iso>-app.<ext>");
    assert_eq!((rep.new, rep.imported), (4, 4), "3 German + 1 French translation: {:?}", rep.errors);
    let file = p.find_row("de-app.tsv/menu|File").unwrap();
    assert_eq!(p.row(&file).unwrap().note(), "Menus\nContext: menu");
    assert_eq!(p.row(&file).unwrap().text("de"), Some("Datei"));

    // The German catalog is rebuilt in place and unchanged; the French one is completed.
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    assert_eq!((b.written, b.unchanged), (vec![ops::normalize(&i18n.join("fr-app.tsv"))], vec![ops::normalize(&i18n.join("de-app.tsv"))]));
    let fr = std::fs::read_to_string(i18n.join("fr-app.tsv")).unwrap();
    assert_eq!(fr, "# German catalog\n\n# Menus\n\tOpen\tOuvrir\nmenu\tFile\t\n\tQuit\t\n@plural\t{n} file|{n} files\t\n");

    let quit = p.find_row("de-app.tsv/Quit").unwrap();
    p.row_mut(&quit).unwrap().set_translation("de", "Beenden", susi_core::TranslationStatus::Translated);
    let b = ops::build_project(&p, &["de".to_string()], None);
    assert!(b.errors.is_empty() && b.written.len() == 1, "{b:?}");
    assert_eq!(std::fs::read_to_string(i18n.join("de-app.tsv")).unwrap(), de.replace("\tQuit\t\n", "\tQuit\tBeenden\n"));
    // Rescanning finds no changes and imports nothing new.
    let rep = ops::scan_project(&mut p, None).unwrap();
    assert_eq!((rep.new, rep.changed, rep.unused, rep.imported), (0, 0, 0, 0), "{:?}", rep.errors);
}

#[test]
fn java_properties_import_and_build() {
    let tmp = tempfile::tempdir().unwrap();
    let res = tmp.path().join("res");
    std::fs::create_dir_all(&res).unwrap();
    let en = "# Main window\r\nwindow.title=Converter\r\n\r\n# Buttons\r\nbutton.ok = OK\r\nbutton.quit = Quit\r\nmessage=Converted {0} files\\n\\\r\n    successfully.\r\n";
    std::fs::write(res.join("Converter.properties"), en).unwrap();
    std::fs::write(res.join("Converter_de.properties"), "window.title=Konverter\nbutton.quit=Beenden\nobsolete=Alt\n").unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(tmp.path().join("app.slp"));
    p.add_language("de");
    p.add_language("pt-BR");
    let (si, rep) = ops::add_source(&mut p, &res.join("Converter.properties"), "en").unwrap();
    assert_eq!(p.sources[si].class(), "TJavaResourceSource");
    assert_eq!(p.sources[si].output_pattern().1, "<body>_<iso>.<ext>");
    assert_eq!((rep.new, rep.imported), (4, 2), "{:?}", rep.errors);
    // Rows are stored directly in the source, as Sisulizer does.
    assert!(p.sources[si].items.iter().all(|i| !matches!(i, susi_core::Item::Node(_))));
    let msg = p.find_row("message").unwrap();
    assert_eq!(p.row(&msg).unwrap().native.as_deref(), Some("Converted {0} files\nsuccessfully."));
    assert_eq!(p.row(&p.find_row("button.ok").unwrap()).unwrap().note(), "Buttons");
    p.row_mut(&msg).unwrap().set_translation("de", "{0} Dateien\nerfolgreich konvertiert.", susi_core::TranslationStatus::Translated);
    p.row_mut(&msg).unwrap().set_translation("pt-BR", "{0} arquivos convertidos", susi_core::TranslationStatus::Translated);

    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let de = std::fs::read_to_string(res.join("Converter_de.properties")).unwrap();
    assert_eq!(de, "# Main window\r\nwindow.title=Konverter\r\n\r\nbutton.quit = Beenden\r\nmessage={0} Dateien\\nerfolgreich konvertiert.\r\n");
    let pt = std::fs::read_to_string(res.join("Converter_pt_BR.properties")).unwrap();
    assert_eq!(pt, "\r\nmessage={0} arquivos convertidos\r\n");
    // Rescanning does not import again and finds no changes; the localized files are no sources.
    let rep = ops::scan_project(&mut p, None).unwrap();
    assert_eq!((rep.new, rep.changed, rep.unused, rep.imported), (0, 0, 0, 0), "{:?}", rep.errors);
}

#[test]
fn android_values_import_build_and_plurals() {
    let tmp = tempfile::tempdir().unwrap();
    let res = tmp.path().join("app").join("src").join("main").join("res");
    for d in ["values", "values-b+de"] {
        std::fs::create_dir_all(res.join(d)).unwrap();
    }
    let en = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<resources>\r\n    <!-- Title of the main screen -->\r\n    <string name=\"title\">Converter</string>\r\n    <string name=\"app_id\" translatable=\"false\">converter</string>\r\n    <string name=\"quit\">Don\\'t quit</string>\r\n    <dimen name=\"margin\">16dp</dimen>\r\n    <plurals name=\"files\">\r\n        <item quantity=\"one\">%d file</item>\r\n        <item quantity=\"other\">%d files</item>\r\n    </plurals>\r\n</resources>\r\n";
    std::fs::write(res.join("values").join("strings.xml"), en).unwrap();
    std::fs::write(
        res.join("values-b+de").join("strings.xml"),
        "<resources><string name=\"title\">Konverter</string><string name=\"obsolete\">Alt</string></resources>",
    )
    .unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(tmp.path().join("app.slp"));
    p.add_language("de");
    p.add_language("pl");
    let (si, rep) = ops::add_source(&mut p, &res.join("values").join("strings.xml"), "en").unwrap();
    assert_eq!(p.sources[si].class(), "TAndroidValuesSource");
    assert_eq!(p.sources[si].output_pattern().1, "<parent>\\values-b+<android>\\<file>");
    // title, quit and the plural quantities one/few/many/other (Polish needs few and many).
    assert_eq!((rep.new, rep.imported), (6, 1), "{:?}", rep.errors);
    // The rows are kept in the group node `string`, as Sisulizer does.
    assert!(matches!(&p.sources[si].items[1], susi_core::Item::Node(n) if n.name() == "string" && n.class() == "TAndroidValuesGroup"));
    let quit = p.find_row("quit").unwrap();
    assert_eq!(p.row(&quit).unwrap().original(), "Don't quit");
    assert_eq!(p.row(&p.find_row("title").unwrap()).unwrap().note(), "Title of the main screen");
    let set = |p: &mut susi_core::Project, id: &str, lang: &str, text: &str| {
        let r = p.find_row(id).unwrap();
        p.row_mut(&r).unwrap().set_translation(lang, text, susi_core::TranslationStatus::Translated);
    };
    set(&mut p, "quit", "de", "Nicht beenden");
    set(&mut p, "files[one]", "pl", "%d plik");
    set(&mut p, "files[few]", "pl", "%d pliki");
    set(&mut p, "files[many]", "pl", "%d plików");
    set(&mut p, "files[other]", "pl", "%d pliku");

    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let de = std::fs::read_to_string(res.join("values-b+de").join("strings.xml")).unwrap();
    assert_eq!(
        de,
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<resources>\r\n    <!-- Title of the main screen -->\r\n    <string name=\"title\">Konverter</string>\r\n    <string name=\"quit\">Nicht beenden</string>\r\n</resources>\r\n"
    );
    let pl = std::fs::read_to_string(res.join("values-b+pl").join("strings.xml")).unwrap();
    assert!(pl.contains("<plurals name=\"files\">\r\n        <item quantity=\"one\">%d plik</item>\r\n        <item quantity=\"few\">%d pliki</item>\r\n        <item quantity=\"many\">%d plików</item>\r\n        <item quantity=\"other\">%d pliku</item>\r\n    </plurals>"), "{pl}");
    assert!(!pl.contains("title") && !pl.contains("dimen"), "{pl}");
    // Rescanning finds no changes; the localized files are no sources.
    let rep = ops::scan_project(&mut p, None).unwrap();
    assert_eq!((rep.new, rep.changed, rep.unused, rep.imported), (0, 0, 0, 0), "{:?}", rep.errors);
}

#[test]
fn android_keeps_legacy_resource_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let res = tmp.path().join("res");
    for d in ["values", "values-pt-rBR"] {
        std::fs::create_dir_all(res.join(d)).unwrap();
    }
    std::fs::write(res.join("values").join("strings.xml"), "<resources>\n    <string name=\"hello\">Hello</string>\n</resources>\n").unwrap();
    std::fs::write(res.join("values-pt-rBR").join("strings.xml"), "<resources>\n    <string name=\"hello\">Olá</string>\n</resources>\n").unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(tmp.path().join("app.slp"));
    p.add_language("pt-BR");
    p.add_language("zh");
    let (si, rep) = ops::add_source(&mut p, &res.join("values").join("strings.xml"), "en").unwrap();
    assert_eq!(p.sources[si].output_pattern().1, "<parent>\\values-<androidr>\\<file>");
    assert_eq!(rep.imported, 1, "{:?}", rep.errors);
    let hello = p.find_row("hello").unwrap();
    p.row_mut(&hello).unwrap().set_translation("zh", "你好", susi_core::TranslationStatus::Translated);
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    assert!(res.join("values-zh-rCN").join("strings.xml").is_file());
    assert!(!res.join("values-b+pt+BR").exists());
}

#[test]
fn resw_language_directories_import_and_build() {
    let tmp = tempfile::tempdir().unwrap();
    let strings = tmp.path().join("App").join("Strings");
    for d in ["en-US", "de"] {
        std::fs::create_dir_all(strings.join(d)).unwrap();
    }
    let resw = |data: &str| format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<root>\r\n{data}</root>\r\n");
    let en = resw(
        "  <data name=\"Greeting.Text\" xml:space=\"preserve\">\r\n    <value>Hello</value>\r\n    <comment>Main page</comment>\r\n  </data>\r\n  \
         <data name=\"Quit\" xml:space=\"preserve\">\r\n    <value>Quit</value>\r\n  </data>\r\n",
    );
    std::fs::write(strings.join("en-US").join("Resources.resw"), en).unwrap();
    std::fs::write(strings.join("de").join("Resources.resw"), resw("  <data name=\"Greeting.Text\">\r\n    <value>Hallo</value>\r\n  </data>\r\n")).unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(tmp.path().join("app.slp"));
    p.add_language("de");
    p.add_language("pt-BR");
    let (si, rep) = ops::add_source(&mut p, &strings.join("en-US").join("Resources.resw"), "en-US").unwrap();
    assert_eq!((p.sources[si].class(), p.sources[si].kind()), ("TNetResourceSource", susi_core::SourceKind::Resx));
    assert_eq!(p.sources[si].output_pattern().1, r"<parent>\<net>\<file>");
    // Existing translations are taken over; the localized files are no sources.
    assert_eq!((rep.new, rep.imported), (2, 1), "{:?}", rep.errors);
    let quit = p.find_row("Quit").unwrap();
    p.row_mut(&quit).unwrap().set_translation("pt-BR", "Sair", susi_core::TranslationStatus::Translated);
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let de = std::fs::read_to_string(strings.join("de").join("Resources.resw")).unwrap();
    assert!(de.contains("<value>Hallo</value>") && !de.contains("Quit"), "{de}");
    let pt = std::fs::read_to_string(strings.join("pt-BR").join("Resources.resw")).unwrap();
    assert!(pt.contains("<value>Sair</value>") && pt.contains("\r\n"), "{pt}");
    let rep = ops::scan_project(&mut p, None).unwrap();
    assert_eq!((rep.new, rep.changed, rep.unused, rep.imported), (0, 0, 0, 0), "{:?}", rep.errors);
}

#[test]
fn flutter_arb_import_and_build() {
    let tmp = tempfile::tempdir().unwrap();
    let l10n = tmp.path().join("lib").join("l10n");
    std::fs::create_dir_all(&l10n).unwrap();
    let en = "{\n  \"@@locale\": \"en\",\n  \"title\": \"Wombats\",\n  \"@title\": { \"description\": \"App title\" },\n  \
              \"count\": \"{n, plural, one{1 wombat} other{{n} wombats}}\",\n  \"@count\": { \"placeholders\": { \"n\": { \"type\": \"int\" } } }\n}\n";
    std::fs::write(l10n.join("app_en.arb"), en).unwrap();
    std::fs::write(l10n.join("app_de.arb"), "{\n  \"@@locale\": \"de\",\n  \"title\": \"Wombats (de)\"\n}\n").unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(tmp.path().join("app.slp"));
    p.add_language("de");
    p.add_language("pt-BR");
    let (si, rep) = ops::add_source(&mut p, &l10n.join("app_en.arb"), "en").unwrap();
    assert_eq!((p.sources[si].class(), p.sources[si].output_pattern().1.as_str()), ("TArbSource", "app_<iso>.<ext>"));
    assert_eq!((rep.new, rep.imported), (2, 1), "{:?}", rep.errors);
    let title = p.find_row("title").unwrap();
    assert_eq!(p.row(&title).unwrap().note(), "App title");
    let count = p.find_row("count").unwrap();
    p.row_mut(&count).unwrap().set_translation("pt-BR", "{n, plural, one{1 vombate} other{{n} vombates}}", susi_core::TranslationStatus::Translated);
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let pt = std::fs::read_to_string(l10n.join("app_pt_BR.arb")).unwrap();
    assert_eq!(pt, "{\n  \"@@locale\": \"pt_BR\",\n  \"count\": \"{n, plural, one{1 vombate} other{{n} vombates}}\"\n}\n");
    let rep = ops::scan_project(&mut p, None).unwrap();
    assert_eq!((rep.new, rep.changed, rep.unused, rep.imported), (0, 0, 0, 0), "{:?}", rep.errors);
}

#[test]
fn webextension_messages_import_and_build() {
    let tmp = tempfile::tempdir().unwrap();
    let locales = tmp.path().join("extension").join("_locales");
    for d in ["en", "de"] {
        std::fs::create_dir_all(locales.join(d)).unwrap();
    }
    let en = "{\n  \"extName\": { \"message\": \"Tab Saver\", \"description\": \"Name of the extension.\" },\n  \
              \"greeting\": { \"message\": \"Hello, $USER$!\", \"placeholders\": { \"user\": { \"content\": \"$1\" } } }\n}\n";
    std::fs::write(locales.join("en").join("messages.json"), en).unwrap();
    std::fs::write(locales.join("de").join("messages.json"), "{ \"extName\": { \"message\": \"Tab-Sicherer\" } }").unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(tmp.path().join("app.slp"));
    p.add_language("de");
    p.add_language("pt-BR");
    let (si, rep) = ops::add_source(&mut p, &locales.join("en").join("messages.json"), "en").unwrap();
    assert_eq!((p.sources[si].class(), p.sources[si].output_pattern().1.as_str()), ("TWebExtensionSource", r"<parent>\<iso>\<file>"));
    assert_eq!((rep.new, rep.imported), (2, 1), "{:?}", rep.errors);
    let greeting = p.find_row("greeting").unwrap();
    p.row_mut(&greeting).unwrap().set_translation("pt-BR", "Olá, $USER$!", susi_core::TranslationStatus::Translated);
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let pt: serde_json::Value = serde_json::from_slice(&std::fs::read(locales.join("pt_BR").join("messages.json")).unwrap()).unwrap();
    assert_eq!(pt, serde_json::json!({ "greeting": { "message": "Olá, $USER$!", "placeholders": { "user": { "content": "$1" } } } }));
    let rep = ops::scan_project(&mut p, None).unwrap();
    assert_eq!((rep.new, rep.changed, rep.unused, rep.imported), (0, 0, 0, 0), "{:?}", rep.errors);
}

#[test]
fn markdown_documents_scan_build_and_keep_changed_paragraphs() {
    use susi_core::TranslationStatus::{ForReview, Translated};
    use susi_core::formats::markdown::Dialect;
    let tmp = tempfile::tempdir().unwrap();
    let book = tmp.path().join("book");
    let src = book.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(book.join("book.toml"), "[book]\n").unwrap();
    std::fs::write(src.join("SUMMARY.md"), "# Summary\n\n- [Intro](intro.md)\n").unwrap();
    let intro = "# Intro\n\nFirst paragraph.\n\nSecond paragraph,\nwrapped by hand.\n\n```sh\necho code\n```\n";
    std::fs::write(src.join("intro.md"), intro).unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(book.join("book.slp"));
    p.add_language("de");
    let (si, rep) = ops::add_source(&mut p, &src.join("*.md"), "en").unwrap();
    assert_eq!((p.sources[si].class(), p.sources[si].markdown_dialect()), ("TMarkdownSource", Dialect::MdBook));
    assert_eq!((rep.files, rep.new), (2, 6), "{:?}", rep.errors);
    // The code block is a row marked "Do not translate", with a comment that says what it is.
    let code = p.rows().into_iter().find(|r| p.row(r).unwrap().original() == "echo code").unwrap();
    assert_eq!((p.row(&code).unwrap().locked(), p.row(&code).unwrap().note()), (true, "Code block (sh)"));
    let de = [
        ("Summary", "Inhalt"),
        ("[Intro](intro.md)", "[Einführung](intro.md)"),
        ("Intro", "Einführung"),
        ("First paragraph.", "Erster Absatz."),
        ("Second paragraph, wrapped by hand.", "Zweiter Absatz, von Hand umbrochen."),
        ("echo code", "echo Code"),
    ];
    for r in p.rows() {
        let original = p.row(&r).unwrap().original().to_string();
        let tr = de.iter().find(|(en, _)| *en == original).map(|(_, de)| *de).unwrap();
        p.row_mut(&r).unwrap().set_translation("de", tr, Translated);
    }
    // Like the user guide: one directory per language, outside the sources.
    p.sources[si].set_output_pattern(r"..\l10n", r"<iso>\<file>");
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let l10n = book.join("l10n").join("de");
    assert_eq!(std::fs::read_to_string(l10n.join("SUMMARY.md")).unwrap(), "# Inhalt\n\n- [Einführung](intro.md)\n");
    let built = std::fs::read_to_string(l10n.join("intro.md")).unwrap();
    assert_eq!(built, "# Einführung\n\nErster Absatz.\n\nZweiter Absatz,\nvon Hand\numbrochen.\n\n```sh\necho code\n```\n");
    // Translated after all: the translation of the code is written as it is.
    p.row_mut(&code).unwrap().set_locked(false);
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    assert!(std::fs::read_to_string(l10n.join("intro.md")).unwrap().ends_with("umbrochen.\n\n```sh\necho Code\n```\n"));

    // A revised paragraph keeps its row and translation (for review); an inserted one is new.
    std::fs::write(src.join("intro.md"), intro.replace("First paragraph.", "First paragraph, revised.\n\nA new paragraph.")).unwrap();
    let rep = ops::scan_project(&mut p, None).unwrap();
    assert_eq!((rep.new, rep.changed, rep.unused), (1, 1, 0), "{:?}", rep.errors);
    let revised = p.rows().into_iter().find(|r| p.row(r).unwrap().original() == "First paragraph, revised.").unwrap();
    let row = p.row(&revised).unwrap();
    assert_eq!((row.id(), row.text("de"), row.tstatus("de")), ("First paragraph, revised.", Some("Erster Absatz."), ForReview));
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let built = std::fs::read_to_string(l10n.join("intro.md")).unwrap();
    assert!(built.starts_with("# Einführung\n\nErster Absatz.\n\nA new paragraph.\n\nZweiter Absatz,\n"), "{built}");
    let rep = ops::scan_project(&mut p, None).unwrap();
    assert_eq!((rep.new, rep.changed, rep.unused), (0, 0, 0), "{:?}", rep.errors);
}

#[test]
fn asciidoc_documents_scan_build_and_keep_changed_paragraphs() {
    use susi_core::TranslationStatus::{ForReview, Translated};
    let tmp = tempfile::tempdir().unwrap();
    let docs = tmp.path().join("docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("index.adoc"), "= Guide\n:toc-title: Contents\n\ninclude::intro.adoc[]\n").unwrap();
    let intro = "== Intro\n\nFirst paragraph.\n\nSecond paragraph,\nwrapped by hand. +\nThen a hard break.\n\n[source,sh]\n----\necho code\n----\n";
    std::fs::write(docs.join("intro.adoc"), intro).unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(docs.join("guide.slp"));
    p.add_language("de");
    let (si, rep) = ops::add_source(&mut p, &docs.join("*.adoc"), "en").unwrap();
    assert_eq!(p.sources[si].class(), "TAsciiDocSource");
    assert_eq!((rep.files, rep.new), (2, 7), "{:?}", rep.errors);
    // Rows marked "Do not translate" are not built, even with a translation.
    let de = [
        ("Guide", "Leitfaden"),
        ("Contents", "Inhalt"),
        ("include::intro.adoc[]", "include::intro.de.adoc[]"),
        ("Intro", "Einführung"),
        ("First paragraph.", "Erster Absatz."),
        ("Second paragraph, wrapped by hand.\nThen a hard break.", "Zweiter Absatz, von Hand umbrochen.\nDann ein harter Umbruch."),
        ("echo code", "echo Code"),
    ];
    for r in p.rows() {
        let original = p.row(&r).unwrap().original().to_string();
        let tr = de.iter().find(|(en, _)| *en == original).map(|(_, de)| *de).unwrap();
        p.row_mut(&r).unwrap().set_translation("de", tr, Translated);
    }
    // One directory per language: the includes find the translated files.
    p.sources[si].set_output_pattern(r"..\l10n", r"<iso>\<file>");
    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let l10n = tmp.path().join("l10n").join("de");
    assert_eq!(std::fs::read_to_string(l10n.join("index.adoc")).unwrap(), "= Leitfaden\n:toc-title: Inhalt\n\ninclude::intro.adoc[]\n");
    // Wrapped to the width of the original, with the hard line break ` +` kept.
    let built = std::fs::read_to_string(l10n.join("intro.adoc")).unwrap();
    assert_eq!(
        built,
        "== Einführung\n\nErster Absatz.\n\nZweiter Absatz,\nvon Hand\numbrochen. +\nDann ein harter\nUmbruch.\n\n[source,sh]\n----\necho code\n----\n"
    );

    // A revised paragraph keeps its row and translation (for review); an inserted one is new.
    // Changed code keeps its row, still marked "Do not translate".
    let revised = intro.replace("First paragraph.", "First paragraph, revised.\n\nA new paragraph.").replace("echo code", "echo code --verbose");
    std::fs::write(docs.join("intro.adoc"), revised).unwrap();
    let rep = ops::scan_project(&mut p, None).unwrap();
    assert_eq!((rep.new, rep.changed, rep.unused), (1, 2, 0), "{:?}", rep.errors);
    let revised = p.rows().into_iter().find(|r| p.row(r).unwrap().original() == "First paragraph, revised.").unwrap();
    let row = p.row(&revised).unwrap();
    assert_eq!((row.id(), row.text("de"), row.tstatus("de")), ("First paragraph, revised.", Some("Erster Absatz."), ForReview));
    let code = p.rows().into_iter().find(|r| p.row(r).unwrap().original() == "echo code --verbose").unwrap();
    let row = p.row(&code).unwrap();
    assert_eq!((row.locked(), row.note(), row.tstatus("de")), (true, "Code block (sh)", ForReview));
}

#[test]
fn qt_ts_import_build_and_numerus_forms() {
    use susi_core::TranslationStatus::{BestGuess, Translated};
    let tmp = tempfile::tempdir().unwrap();
    let i18n = tmp.path().join("i18n");
    std::fs::create_dir_all(&i18n).unwrap();
    let ts = |lang: &str, body: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE TS>\n<TS version=\"2.1\" language=\"{lang}\">\n<context>\n    <name>Main</name>\n{body}</context>\n</TS>\n"
        )
    };
    let msg = |source: &str, translation: &str| format!("    <message>\n        <source>{source}</source>\n        {translation}\n    </message>\n");
    let numerus = |forms: &[&str]| {
        let forms: String = forms.iter().map(|f| format!("            <numerusform>{f}</numerusform>\n")).collect();
        format!(
            "    <message numerus=\"yes\">\n        <source>%n file(s)</source>\n        <translation type=\"unfinished\">\n{forms}        </translation>\n    </message>\n"
        )
    };
    // lupdate's files: German partly translated (the plural only as a draft), Polish with the greeting.
    let de = msg("Hello", "<translation>Hallo</translation>")
        + &numerus(&["%n Datei", "%n Dateien"])
        + &msg("Old", "<translation type=\"vanished\">Alt</translation>");
    std::fs::write(i18n.join("app_de.ts"), ts("de", &de)).unwrap();
    std::fs::write(i18n.join("app_pl.ts"), ts("pl", &(msg("Hello", "<translation>Cześć</translation>") + &numerus(&["", "", ""])))).unwrap();
    let mut p = susi_core::Project::new();
    p.path = Some(tmp.path().join("app.slp"));
    p.add_language("de");
    p.add_language("pl");
    // The German file is the original and its own localized file.
    let (si, rep) = ops::add_source(&mut p, &i18n.join("app_de.ts"), "en").unwrap();
    assert_eq!((p.sources[si].class(), p.sources[si].output_pattern().1.as_str()), ("TQtTsSource", "app_<iso>.<ext>"));
    // Polish needs three numerus forms; German drafts become best guesses.
    assert_eq!((rep.new, rep.imported), (4, 4), "{:?}", rep.errors);
    let forms: Vec<_> = (0..3).map(|k| p.find_row(&format!("Main|%n file(s)[{k}]")).unwrap()).collect();
    assert_eq!(p.row(&forms[0]).unwrap().tstatus("de"), BestGuess);
    assert_eq!(p.row(&p.find_row("Main|Hello").unwrap()).unwrap().text("pl"), Some("Cześć"));
    for (r, t) in forms.iter().zip(["%n plik", "%n pliki", "%n plików"]) {
        p.row_mut(r).unwrap().set_translation("pl", t, Translated);
    }

    let b = ops::build_project(&p, &[], None);
    assert!(b.errors.is_empty(), "{:?}", b.errors);
    let pl = std::fs::read_to_string(i18n.join("app_pl.ts")).unwrap();
    assert!(
        pl.contains("<translation>\n            <numerusform>%n plik</numerusform>\n            <numerusform>%n pliki</numerusform>\n            <numerusform>%n plików</numerusform>\n        </translation>"),
        "{pl}"
    );
    assert!(pl.contains("language=\"pl\"") && !pl.contains("Alt"), "{pl}");
    let de = std::fs::read_to_string(i18n.join("app_de.ts")).unwrap();
    assert!(de.contains("<translation type=\"vanished\">Alt</translation>") && de.contains("<translation>Hallo</translation>"), "{de}");
    assert!(
        de.contains("<translation type=\"unfinished\">\n            <numerusform>%n Datei</numerusform>\n            <numerusform>%n Dateien</numerusform>"),
        "{de}"
    );
    let rep = ops::scan_project(&mut p, None).unwrap();
    assert_eq!((rep.new, rep.changed, rep.unused, rep.imported), (0, 0, 0, 0), "{:?}", rep.errors);
}
