//! Translating a project with a chat assistant by copy and paste (the assistant is simulated).

use susi_core::model::Project;
use susi_core::ops;
use susi_core::status::TranslationStatus;
use susi_deepl::chat::{Bridge, parse_answer};
use susi_deepl::translate::{self, Formality, Options};

fn project(dir: &std::path::Path, json: &str, langs: &[&str]) -> Project {
    std::fs::write(dir.join("en.json"), json).unwrap();
    let mut p = Project::new();
    p.path = Some(dir.join("app.slp"));
    for l in ["en"].iter().chain(langs) {
        p.add_language(l);
    }
    ops::add_source(&mut p, &dir.join("en.json"), "en").unwrap();
    p
}

fn cell(p: &Project, key: &str, lang: &str) -> (String, TranslationStatus) {
    let r = p.find_row(key).unwrap_or_else(|| panic!("row {key}"));
    let row = p.row(&r).unwrap();
    (row.translation(lang).map(|t| t.text.clone()).unwrap_or_default(), row.tstatus(lang))
}

/// The answer of a well-behaved assistant: `prefix` before every text, tags kept, in a code block.
fn answer(prompt: &str, translate: impl Fn(&str) -> String) -> String {
    let items: Vec<String> = parse_answer(prompt).into_iter().map(|(id, text)| serde_json::json!({ "id": id, "text": translate(&text) }).to_string()).collect();
    format!("Here are the translations:\n\n```json\n[\n{}\n]\n```\nLet me know if you need anything else.", items.join(",\n"))
}

#[test]
fn copy_and_paste_round_trip() {
    let tmp = tempfile::tempdir().unwrap();
    let json = r#"{"open":"Open {0}","close":"Close","drop":"Drop {0}","bad":"Bad","greet":"Greetings","open2":"Open {0}"}"#;
    let mut p = project(tmp.path(), json, &["de", "de-CH"]);
    let greet = p.find_row("en.json/greet").unwrap();
    p.row_mut(&greet).unwrap().set_note("Title of the welcome page");
    let opts = Options { formality: Formality::Less, use_comments: true, ..Default::default() };
    let plan = translate::plan(&p, &opts, None);
    assert_eq!((plan.cells(), plan.texts()), (12, 10), "the same original is asked for once per language");
    let mut bridge = Bridge::new(plan, &opts, 500);
    assert_eq!(bridge.texts(), 10);
    assert!(bridge.parts() >= 2, "one part per language at least");

    // The prompt: languages, rules, protected placeholders with single quotes, ids and context.
    let part = bridge.current().unwrap();
    let prompt = bridge.prompt(part);
    assert!(prompt.starts_with("Translate the user interface texts in the JSON list below from English [en] to German [de]"), "{prompt}");
    assert!(prompt.contains("informally") && prompt.contains("```json"), "{prompt}");
    assert!(prompt.contains(r#""text":"Open <x id='0'/>""#), "{prompt}");
    assert!(prompt.contains(r#""context":"Title of the welcome page""#), "{prompt}");

    // The user copies the whole chat, prompt included: the answers come last and count.
    let reply = answer(&prompt, |t| match t {
        "Bad" => "Schlecht <x id='9'/>".into(),
        t if t.starts_with("Drop") => "Verwerfen".into(),
        "Greetings" => "Grüße".into(),
        t => format!("DE {t}"),
    });
    let got = bridge.answer(&format!("{prompt}\n{reply}\n{{\"id\": 999, \"text\": \"x\"}}")).unwrap();
    assert_eq!((got.received, got.unusable, got.unknown), (4, 1, 1));
    let rep = translate::apply(&mut p, bridge.plan(), &got.outcome);
    assert_eq!((rep.translated, rep.best_guess), (4, 1));
    assert_eq!(cell(&p, "en.json/open", "de"), ("DE Open {0}".into(), TranslationStatus::AutoTranslated));
    assert_eq!(cell(&p, "en.json/open2", "de").0, "DE Open {0}");
    assert_eq!(cell(&p, "en.json/drop", "de"), ("Verwerfen".into(), TranslationStatus::BestGuess), "placeholder lost");
    assert_eq!(cell(&p, "en.json/bad", "de").1, TranslationStatus::NotTranslated, "unknown tag: not taken");

    // The unusable text is asked for again; pasting the same answer twice changes nothing.
    assert_eq!(bridge.current(), Some(part));
    assert_eq!(bridge.open_in(part), 1);
    let again = bridge.prompt(part);
    assert!(again.contains(r#""text":"Bad""#) && !again.contains("Close"), "{again}");
    assert_eq!(bridge.answer(&reply).unwrap().received, 0);
    let fixed = bridge.answer(&answer(&again, |_| "Schlecht".into())).unwrap();
    assert_eq!(fixed.received, 1);
    translate::apply(&mut p, bridge.plan(), &fixed.outcome);
    assert_eq!(cell(&p, "en.json/bad", "de").0, "Schlecht");

    // The other parts (German (Switzerland)): Swiss spelling.
    while let Some(part) = bridge.current() {
        let prompt = bridge.prompt(part);
        assert!(prompt.contains("to German (Switzerland) [de-CH]"), "{prompt}");
        let got = bridge.answer(&answer(&prompt, |t| if t == "Greetings" { "Grüße".into() } else { format!("CH {t}") })).unwrap();
        translate::apply(&mut p, bridge.plan(), &got.outcome);
    }
    assert_eq!(bridge.translated(), bridge.texts());
    assert_eq!(cell(&p, "en.json/greet", "de-CH").0, "Grüsse");
    assert_eq!(cell(&p, "en.json/greet", "de").0, "Grüße");
}

#[test]
fn answers_without_translations_are_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), r#"{"a":"Save"}"#, &["de"]);
    let opts = Options::default();
    let mut bridge = Bridge::new(translate::plan(&p, &opts, None), &opts, 6000);
    let err = bridge.answer("I'm sorry, but I can't help with that.").unwrap_err();
    assert!(err.to_string().contains("no translations"), "{err}");
    assert_eq!(bridge.current(), Some(0));
}

/// Microsoft 365 Copilot answers with HTML entities (`&lt;x id='0'/&gt;`): the placeholders are
/// still restored, not written as text.
#[test]
fn answers_with_html_entities() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = project(tmp.path(), r#"{"v":"Version: {0}","t":"Tom & Jerry <3"}"#, &["es"]);
    let opts = Options::default();
    let mut bridge = Bridge::new(translate::plan(&p, &opts, None), &opts, 6000);
    let prompt = bridge.prompt(0);
    assert!(prompt.contains(r#""text":"Tom & Jerry <3""#), "plain text in the prompt: {prompt}");
    assert!(prompt.contains("never as HTML entities"), "{prompt}");
    let reply = "[\n  {\"id\":1,\"text\":\"Versión: &lt;x id='0'/&gt;\"},\n  {\"id\":2,\"text\":\"Tom &amp; Jerry &lt;3\"}\n]";
    let got = bridge.answer(reply).unwrap();
    assert_eq!((got.received, got.unusable), (2, 0));
    translate::apply(&mut p, bridge.plan(), &got.outcome);
    assert_eq!(cell(&p, "en.json/v", "es"), ("Versión: {0}".into(), TranslationStatus::AutoTranslated));
    assert_eq!(cell(&p, "en.json/t", "es").0, "Tom & Jerry <3");
}

/// gettext: header fields are not sent, `msgctxt` and the plural form (with the numbers of the
/// target language) are the context, plural rows the language does not use are left out.
#[test]
fn gettext_context_and_plural_forms() {
    let tmp = tempfile::tempdir().unwrap();
    let pot = tmp.path().join("messages.pot");
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/slp/Gettext/messages.pot"), &pot).unwrap();
    let mut p = Project::new();
    p.path = Some(tmp.path().join("l10n.slp"));
    for l in ["en", "es", "pl"] {
        p.add_language(l);
    }
    ops::add_source(&mut p, &pot, "en").unwrap();
    let opts = Options { langs: vec!["es".into()], use_comments: true, ..Default::default() };
    let plan = translate::plan(&p, &opts, None);
    let bridge = Bridge::new(plan, &opts, 100_000);
    let es = bridge.prompt(0);
    let texts: Vec<String> = parse_answer(&es).into_iter().map(|(_, t)| t).collect();
    assert!(!texts.iter().any(|t| t == "English" || t.contains("Grigore")), "no header fields: {texts:?}");
    assert!(es.contains(r#""text":"About us","context":"gettext context (msgctxt): web-app/navbar; Singular entry with context""#), "{es}");
    assert!(es.contains("gettext context (msgctxt): female"), "{es}");
    // The two "%d result" messages differ by their msgctxt: both are asked for.
    assert_eq!(texts.iter().filter(|t| *t == "<x id='0'/> result").count(), 2, "{texts:?}");
    // Spanish uses two plural forms of the three rows.
    assert!(es.contains("plural form msgstr[0] of a gettext message, used for n = 1; Plural entry"), "{es}");
    assert!(es.contains("plural form msgstr[1] of a gettext message, used for n = 0, 2, 3, 4, 5, 6, …"), "{es}");
    assert!(!es.contains("msgstr[2]"), "{es}");

    // Polish uses all three, with different translations for 2-4 and 5+.
    let opts = Options { langs: vec!["pl".into()], ..Default::default() };
    let pl = Bridge::new(translate::plan(&p, &opts, None), &opts, 100_000).prompt(0);
    assert!(pl.contains("msgstr[1] of a gettext message, used for n = 2, 3, 4, 22, 23, 24, …"), "{pl}");
    assert!(pl.contains("msgstr[2] of a gettext message, used for n = 0, 5, 6, 7, 8, 9, …"), "{pl}");
}
