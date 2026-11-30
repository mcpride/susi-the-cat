//! Translating projects against a local stand-in for the DeepL API.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use susi_core::model::Project;
use susi_core::ops;
use susi_core::status::TranslationStatus;
use susi_deepl::translate::{self, Formality, Options, Progress};
use susi_deepl::{Client, Error};

/// A received request: first line (`POST /v2/translate HTTP/1.1`), headers, JSON body.
#[derive(Debug, Clone)]
struct Request {
    line: String,
    head: String,
    body: Value,
}

struct Server {
    url: String,
    seen: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    fn requests(&self, path: &str) -> Vec<Request> {
        self.seen.lock().unwrap().iter().filter(|r| r.line.contains(path)).cloned().collect()
    }

    fn client(&self) -> Client {
        Client::with_url("test-key:fx", &self.url).retry_delay(Duration::from_millis(1))
    }
}

/// Answers every request with `answer(first line, JSON body) -> (status, body)`.
fn serve(answer: impl Fn(&str, &Value) -> (u16, String) + Send + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            let len = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            let line = head.lines().next().unwrap_or_default().to_string();
            let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let (status, text) = answer(&line, &body);
            log.lock().unwrap().push(Request { line, head, body });
            let _ =
                write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len());
        }
    });
    Server { url, seen }
}

const LANGUAGES: &str = r#"[
    {"lang": "de", "name": "German", "usable_as_source": true, "usable_as_target": true},
    {"lang": "en", "name": "English", "usable_as_source": true, "usable_as_target": false},
    {"lang": "en-US", "name": "English (American)", "usable_as_source": false, "usable_as_target": true},
    {"lang": "fr", "name": "French", "usable_as_source": true, "usable_as_target": true}
]"#;

/// "Translates" by prefixing the target language; texts containing "Drop" lose their
/// placeholders, "Broken" gets a tag that was not sent.
fn fake(text: &str, target: &str) -> String {
    if text.contains("Broken") {
        return r#"<x id="9"/>"#.into();
    }
    if text.contains("Drop") {
        return format!("{target}: {}", text.replace(r#"<x id="0"/>"#, ""));
    }
    format!("{target}: {text}")
}

fn translations(body: &Value) -> String {
    let target = body["target_lang"].as_str().unwrap();
    let items: Vec<Value> =
        body["text"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).map(|t| json!({"text": fake(t, target), "billed_characters": t.len()})).collect();
    json!({ "translations": items }).to_string()
}

fn deepl(line: &str, body: &Value) -> (u16, String) {
    if line.contains("/v3/languages") {
        (200, LANGUAGES.into())
    } else if line.contains("/v2/translate") {
        (200, translations(body))
    } else {
        (404, r#"{"message":"Not found"}"#.into())
    }
}

/// A project with a JSON source (original English) and the given target languages.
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

const JSON: &str = r#"{"open":"Open {0}","open2":"Open {0}","close":"Close","num":"{0}: 42","drop":"Drop {0}","broken":"Broken",
"plural":"{n, plural, one {# file} other {# files}}","kept":"Kept"}"#;

#[test]
fn translates_a_project() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = project(tmp.path(), JSON, &["de", "fr", "ga"]);
    susi_core::pseudo::set_pseudo_language(&mut p, "qps", susi_core::pseudo::PseudoKind::Emulation);
    let kept = p.find_row("en.json/kept").unwrap();
    p.row_mut(&kept).unwrap().set_translation("de", "Behalten", TranslationStatus::Translated);
    let server = serve(deepl);

    let rep = translate::translate_project(&mut p, &server.client(), &Options::default(), None).unwrap();
    assert_eq!(cell(&p, "en.json/open", "de"), ("de: Open {0}".into(), TranslationStatus::AutoTranslated));
    assert_eq!(cell(&p, "en.json/open2", "fr"), ("fr: Open {0}".into(), TranslationStatus::AutoTranslated));
    assert_eq!(cell(&p, "en.json/drop", "de"), ("de: Drop".into(), TranslationStatus::BestGuess), "placeholder lost");
    assert_eq!(cell(&p, "en.json/broken", "de").1, TranslationStatus::NotTranslated, "answer with unknown tag");
    assert_eq!(cell(&p, "en.json/plural", "de").1, TranslationStatus::NotTranslated);
    assert_eq!(cell(&p, "en.json/num", "de").1, TranslationStatus::NotTranslated);
    assert_eq!(cell(&p, "en.json/kept", "de"), ("Behalten".into(), TranslationStatus::Translated), "existing translations stay");
    assert_eq!(cell(&p, "en.json/kept", "fr").0, "fr: Kept");
    assert_eq!(cell(&p, "en.json/open", "qps").1, TranslationStatus::NotTranslated, "pseudo languages are not translated");
    assert_eq!((rep.translated, rep.best_guess, rep.failed), (7, 2, 2));
    assert_eq!((rep.skipped_icu, rep.skipped_no_text, rep.unsupported.clone()), (3, 3, vec!["ga".to_string()]));
    assert!(rep.errors.is_empty(), "{:?}", rep.errors);
    assert!(rep.billed_characters > 0);
    assert!(rep.summary().contains("7 translated"), "{}", rep.summary());

    // One request per language; the same original is sent once.
    let reqs = server.requests("/v2/translate");
    assert_eq!(reqs.len(), 2);
    let de = &reqs[0].body;
    assert_eq!(de["target_lang"], "de");
    assert_eq!(de["source_lang"], "en");
    assert_eq!(de["tag_handling"], "xml");
    assert_eq!(de["preserve_formatting"], true);
    assert_eq!(de["text"], json!([r#"Open <x id="0"/>"#, "Close", r#"Drop <x id="0"/>"#, "Broken"]));
    assert!(de.get("formality").is_none() && de.get("context").is_none());
    assert!(reqs[0].head.to_lowercase().contains("authorization: deepl-auth-key test-key:fx"), "{}", reqs[0].head);
    assert_eq!(server.requests("/v3/languages").len(), 1, "languages are asked once");
}

#[test]
fn options_reach_deepl() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = project(tmp.path(), r#"{"a":"Save","b":"Close","c":"Open"}"#, &["de"]);
    let b = p.find_row("en.json/b").unwrap();
    p.row_mut(&b).unwrap().set_note("Button that closes the dialog");
    let a = p.find_row("en.json/a").unwrap();
    p.row_mut(&a).unwrap().set_translation("de", "Sichern", TranslationStatus::Translated);
    let server = serve(deepl);
    let opts = Options { overwrite: true, formality: Formality::More, glossary: Some("g-1".into()), use_comments: true, ..Default::default() };
    let rep = translate::translate_project(&mut p, &server.client(), &opts, None).unwrap();
    assert_eq!(rep.translated, 3);
    assert_eq!(cell(&p, "en.json/a", "de").0, "de: Save", "overwritten");
    let reqs = server.requests("/v2/translate");
    assert_eq!(reqs.len(), 2, "the commented row has its own request");
    assert_eq!(reqs[0].body["text"], json!(["Save", "Open"]));
    assert_eq!(reqs[1].body["text"], json!(["Close"]));
    assert_eq!(reqs[1].body["context"], "Button that closes the dialog");
    for r in &reqs {
        assert_eq!(r.body["formality"], "prefer_more");
        assert_eq!(r.body["glossary_id"], "g-1");
    }
}

#[test]
fn retries_while_busy_and_stops_on_bad_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = project(tmp.path(), r#"{"a":"Save"}"#, &["de"]);
    let busy = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&busy);
    let server = serve(move |line, body| {
        if line.contains("/v2/translate") && count.fetch_add(1, Ordering::SeqCst) < 2 {
            return (429, r#"{"message":"Too many requests"}"#.into());
        }
        deepl(line, body)
    });
    let rep = translate::translate_project(&mut p, &server.client(), &Options::default(), None).unwrap();
    assert_eq!(rep.translated, 1);
    assert_eq!(server.requests("/v2/translate").len(), 3);

    let server = serve(|line, body| if line.contains("/v2/translate") { (403, r#"{"message":"Wrong key"}"#.into()) } else { deepl(line, body) });
    let mut p = project(tmp.path(), r#"{"a":"Save"}"#, &["de"]);
    let err = translate::translate_project(&mut p, &server.client(), &Options::default(), None).unwrap_err();
    assert_eq!(err, Error::Auth("Wrong key".into()));
    assert!(err.to_string().contains("403"));
    assert_eq!(cell(&p, "en.json/a", "de").1, TranslationStatus::NotTranslated);

    let server = serve(|line, _| if line.contains("/v2/usage") { (456, "{}".into()) } else { (200, LANGUAGES.into()) });
    assert_eq!(server.client().usage(), Err(Error::Quota));
}

#[test]
fn errors_of_one_language_do_not_stop_the_others() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = project(tmp.path(), r#"{"a":"Save","b":"Open"}"#, &["de", "fr"]);
    let server = serve(|line, body| {
        if line.contains("/v2/translate") && body["target_lang"] == "de" {
            return (400, r#"{"message":"No dictionary for this language pair"}"#.into());
        }
        deepl(line, body)
    });
    let rep = translate::translate_project(&mut p, &server.client(), &Options::default(), None).unwrap();
    assert_eq!((rep.translated, rep.failed), (2, 2));
    assert_eq!(rep.errors, vec!["[de] DeepL error 400: No dictionary for this language pair".to_string()]);
    assert_eq!(cell(&p, "en.json/a", "fr").0, "fr: Save");
}

#[test]
fn cells_changed_meanwhile_and_cancelling() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = project(tmp.path(), r#"{"a":"Save","b":"Open"}"#, &["de"]);
    let server = serve(deepl);
    let client = server.client();
    let opts = Options::default();
    let plan = translate::plan(&p, &opts, None);
    assert_eq!((plan.cells(), plan.texts(), plan.characters()), (2, 2, 8));
    let a = p.find_row("en.json/a").unwrap();
    p.row_mut(&a).unwrap().set_translation("de", "Speichern", TranslationStatus::Translated);
    let progress = Progress::default();
    let outcome = translate::run(&client, &plan, &opts, &progress).unwrap();
    assert_eq!(progress.done.load(Ordering::Relaxed), 2);
    let rep = translate::apply(&mut p, &plan, &outcome);
    assert_eq!((rep.translated, rep.changed), (1, 1));
    assert_eq!(cell(&p, "en.json/a", "de").0, "Speichern", "the translator's text stays");

    let plan = translate::plan(&p, &Options { overwrite: true, ..Default::default() }, None);
    let progress = Progress::default();
    progress.cancel.store(true, Ordering::Relaxed);
    let outcome = translate::run(&client, &plan, &opts, &progress).unwrap();
    let rep = translate::apply(&mut p, &plan, &outcome);
    assert!(rep.cancelled && rep.translated == 0, "{rep:?}");
}

#[test]
fn falls_back_to_v2_languages() {
    let server = serve(|line, body| {
        if line.contains("/v3/languages") {
            (404, r#"{"message":"Not found"}"#.into())
        } else if line.contains("/v2/languages?type=source") {
            (200, r#"[{"language":"EN","name":"English"}]"#.into())
        } else if line.contains("/v2/languages?type=target") {
            (200, r#"[{"language":"DE","name":"German","supports_formality":true},{"language":"EN-US","name":"English (American)"}]"#.into())
        } else {
            deepl(line, body)
        }
    });
    let client = server.client();
    let langs = client.languages().unwrap();
    assert_eq!(langs.target_code("de").as_deref(), Some("DE"));
    assert_eq!(langs.target_code("en").as_deref(), Some("EN-US"));
    let r = translate::suggest(&client, "&Save {0}", "en", "de", true, &Options::default(), Some("menu")).unwrap();
    assert_eq!(r.text, "DE: &Save {0}");
    let req = &server.requests("/v2/translate")[0].body;
    assert_eq!((req["text"][0].as_str(), req["context"].as_str()), (Some(r#"Save <x id="0"/>"#), Some("menu")));
}

#[test]
fn usage() {
    let server = serve(|_, _| (200, r#"{"character_count": 1200, "character_limit": 500000}"#.into()));
    let u = server.client().usage().unwrap();
    assert_eq!((u.character_count, u.character_limit), (1200, 500000));
    assert!(u.summary(true).starts_with("DeepL API Free: 1200 of 500000"), "{}", u.summary(true));
}

/// A custom endpoint without key: no `Authorization` header; a 403 then means a key is needed.
#[test]
fn without_key() {
    let server = serve(|_, _| (200, r#"{"character_count": 1, "character_limit": 2}"#.into()));
    let client = Client::with_url("", &server.url);
    assert!(!client.has_key());
    client.usage().unwrap();
    assert!(!server.requests("/v2/usage")[0].head.to_lowercase().contains("authorization"));

    let server = serve(|_, _| (403, r#"{"message":"Forbidden"}"#.into()));
    assert_eq!(Client::with_url("", &server.url).usage(), Err(Error::NoKey));
    assert_eq!(Client::with_url("k", &server.url).usage(), Err(Error::Auth("Forbidden".into())));
}
