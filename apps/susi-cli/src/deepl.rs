//! `deepl` task: the DeepL API key (status, login, logout) and the languages of DeepL.

use std::io::BufRead;

use susi_core::i18n::t;
use susi_core::settings::Settings;
use susi_core::tf;
use susi_deepl::{Client, key};

use crate::args::TaskArgs;
use crate::tasks::Output;

/// Actions in the order given (`susi-cli deepl login status`); they need no project.
pub const ACTIONS: &[&str] = &["status", "login", "logout", "languages"];

pub fn run(a: &TaskArgs, o: &mut Output<'_>) -> Result<(), String> {
    let actions: Vec<String> = if a.files.is_empty() { vec!["status".into()] } else { a.files.iter().map(|x| x.to_ascii_lowercase()).collect() };
    if let Some(bad) = actions.iter().find(|x| !ACTIONS.contains(&x.as_str())) {
        return Err(tf!("Unknown DeepL action '{action}' (possible: {actions})", action = bad, actions = ACTIONS.join(", ")));
    }
    for action in &actions {
        match action.as_str() {
            "login" => login(o)?,
            "logout" => {
                key::forget().map_err(|e| e.to_string())?;
                o.info(t("The stored DeepL API key was removed."));
                if key::env_key().is_some() {
                    o.note(tf!("The environment variable {env} is still set and is used.", env = key::ENV_KEY));
                }
            }
            "languages" => languages(o)?,
            _ => status(o)?,
        }
    }
    Ok(())
}

/// The DeepL endpoint of the GUI options (empty: the server of the key's plan).
fn endpoint() -> String {
    Settings::load().deepl.endpoint
}

fn login(o: &mut Output<'_>) -> Result<(), String> {
    eprint!("{} ", t("DeepL API key (input is visible; end with Enter):"));
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).map_err(|e| e.to_string())?;
    let k = key::check_format(&line).map_err(|e| e.to_string())?;
    // A key DeepL rejects is not stored.
    let client = Client::with_endpoint(k, &endpoint());
    let usage = client.usage().map_err(|e| e.to_string())?;
    key::store(k).map_err(|e| e.to_string())?;
    o.info(t("DeepL API key stored in the credential manager."));
    o.info(usage.summary(client.is_free()));
    Ok(())
}

fn status(o: &mut Output<'_>) -> Result<(), String> {
    let client = key::client(&endpoint()).map_err(|e| e.to_string())?;
    match key::resolve() {
        Some((k, source)) => o.info(tf!("DeepL API key: {key} ({source})", key = key::mask(&k), source = source.label())),
        None => o.info(t("No DeepL API key: requests are sent to the endpoint without a key.")),
    }
    o.info(tf!("Server: {server}", server = client.url()));
    let usage = client.usage().map_err(|e| e.to_string())?;
    o.info(usage.summary(client.is_free()));
    Ok(())
}

fn languages(o: &mut Output<'_>) -> Result<(), String> {
    let langs = key::client(&endpoint()).and_then(|c| c.languages()).map_err(|e| e.to_string())?;
    for (title, list) in [(t("Source languages:"), &langs.source), (t("Target languages:"), &langs.target)] {
        o.info(title);
        for l in list {
            o.info(format!("  {:<8} {}", l.code, l.name));
        }
    }
    Ok(())
}
