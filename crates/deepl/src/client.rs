//! HTTP client of the DeepL API.

use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use susi_core::tf;

use crate::langs::{LangInfo, Languages};
use crate::{Error, Result};

/// Server of DeepL API Free (keys ending in `:fx`).
pub const FREE_URL: &str = "https://api-free.deepl.com";
/// Server of DeepL API Pro.
pub const PRO_URL: &str = "https://api.deepl.com";
/// Environment variable with another server (a proxy, or a test server).
pub const ENV_URL: &str = "SUSI_DEEPL_URL";

/// Status codes after which a request is repeated (DeepL busy or temporarily unavailable).
const RETRY_STATUS: [u16; 6] = [429, 500, 502, 503, 504, 529];

/// Whether `key` belongs to DeepL API Free.
pub fn is_free_key(key: &str) -> bool {
    key.trim().ends_with(":fx")
}

/// A configured server in the form the client uses: `None` for empty (the server of the key's
/// plan), without trailing `/` or `/v2`; an error for anything but an `http(s)://` URL.
pub fn normalize_endpoint(s: &str) -> Result<Option<String>> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(None);
    }
    let lower = s.to_ascii_lowercase();
    let host = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://")).unwrap_or("");
    if host.is_empty() || host.starts_with('/') || s.chars().any(char::is_whitespace) {
        return Err(Error::Other(susi_core::i18n::t("The endpoint must be a URL starting with https:// (or http://).").to_string()));
    }
    let s = s.trim_end_matches('/');
    let s = s.strip_suffix("/v2").unwrap_or(s).trim_end_matches('/');
    Ok(Some(s.to_string()))
}

/// The custom server: [`ENV_URL`] before the configured `endpoint`.
pub fn custom_url(endpoint: &str) -> Option<String> {
    let env = std::env::var(ENV_URL).ok().and_then(|u| normalize_endpoint(&u).ok().flatten());
    env.or_else(|| normalize_endpoint(endpoint).ok().flatten())
}

/// A text translation request (`POST /v2/translate`); see the DeepL API reference.
#[derive(Debug, Clone, Default, Serialize)]
pub struct TranslateRequest {
    pub text: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_lang: Option<String>,
    pub target_lang: String,
    /// Text that influences the translation but is not translated (and not billed).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub formality: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glossary_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag_handling: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub non_splitting_tags: Vec<String>,
    pub preserve_formatting: bool,
    pub show_billed_characters: bool,
}

/// Translations in the order of the request's texts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Translated {
    pub texts: Vec<String>,
    pub billed_characters: u64,
}

/// Characters used in the current billing period (`GET /v2/usage`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    #[serde(default)]
    pub character_count: u64,
    #[serde(default)]
    pub character_limit: u64,
    /// Pro: characters of this API key and its own limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_character_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_character_limit: Option<u64>,
}

impl Usage {
    /// `DeepL API Free: 12345 of 500000 characters used in this billing period`.
    pub fn summary(&self, free: bool) -> String {
        tf!(
            "{plan}: {used} of {limit} characters used in this billing period",
            plan = if free { "DeepL API Free" } else { "DeepL API Pro" },
            used = self.character_count,
            limit = self.character_limit
        )
    }
}

pub struct Client {
    agent: ureq::Agent,
    key: String,
    url: String,
    retry_delay: Duration,
    attempts: u32,
    languages: Mutex<Option<Languages>>,
}

/// Without the key.
impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").field("url", &self.url).field("key", &crate::key::mask(&self.key)).finish_non_exhaustive()
    }
}

impl Client {
    /// Client for `key` on the server of its plan, or on the server of [`ENV_URL`].
    pub fn new(key: &str) -> Self {
        Self::with_endpoint(key, "")
    }

    /// Client for `key` on [`custom_url`] (the environment variable, then `endpoint`), otherwise
    /// on the server of the key's plan.
    pub fn with_endpoint(key: &str, endpoint: &str) -> Self {
        let url = custom_url(endpoint).unwrap_or_else(|| if is_free_key(key) { FREE_URL } else { PRO_URL }.to_string());
        Self::with_url(key, &url)
    }

    /// Client for `key` on the server `url` (without `/v2`). An empty key sends no
    /// `Authorization` header (a proxy or a compatible server that needs none).
    pub fn with_url(key: &str, url: &str) -> Self {
        let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .tls_config(tls)
            .user_agent(concat!("susi/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        Self {
            agent,
            key: key.trim().to_string(),
            url: url.trim_end_matches('/').to_string(),
            retry_delay: Duration::from_secs(1),
            attempts: 5,
            languages: Mutex::new(None),
        }
    }

    /// First pause before repeating a request; it doubles with every further attempt.
    pub fn retry_delay(mut self, delay: Duration) -> Self {
        self.retry_delay = delay;
        self
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// Whether the key belongs to DeepL API Free.
    pub fn is_free(&self) -> bool {
        is_free_key(&self.key)
    }

    /// Whether requests are sent without a key.
    pub fn has_key(&self) -> bool {
        !self.key.is_empty()
    }

    /// Sends a request (`body`: POST with JSON, otherwise GET) and returns the JSON answer;
    /// repeats it with growing pauses while DeepL is busy.
    fn request(&self, path: &str, body: Option<&Value>) -> Result<Value> {
        let url = format!("{}{path}", self.url);
        let auth = format!("DeepL-Auth-Key {}", self.key);
        let mut attempt = 1;
        loop {
            let json = "application/json";
            let sent = match (body, self.has_key()) {
                (Some(b), true) => self.agent.post(&url).header("Authorization", &auth).header("Content-Type", json).send(b.to_string()),
                (Some(b), false) => self.agent.post(&url).header("Content-Type", json).send(b.to_string()),
                (None, true) => self.agent.get(&url).header("Authorization", &auth).call(),
                (None, false) => self.agent.get(&url).call(),
            };
            let mut resp = sent.map_err(|e| Error::Connection(e.to_string()))?;
            let status = resp.status().as_u16();
            let retry_after = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok());
            let text = resp.body_mut().read_to_string().map_err(|e| Error::Connection(e.to_string()))?;
            if (200..300).contains(&status) {
                return serde_json::from_str(&text).map_err(|e| Error::Other(tf!("Unexpected answer of DeepL: {error}", error = e)));
            }
            if RETRY_STATUS.contains(&status) && attempt < self.attempts {
                let backoff = self.retry_delay.saturating_mul(1 << (attempt - 1));
                std::thread::sleep(retry_after.map(Duration::from_secs).unwrap_or(backoff).min(Duration::from_secs(60)));
                attempt += 1;
                continue;
            }
            // Without a key, 403 means that the server needs one.
            return Err(if status == 403 && !self.has_key() { Error::NoKey } else { api_error(status, &text) });
        }
    }

    /// Translates the texts of `req`.
    pub fn translate(&self, req: &TranslateRequest) -> Result<Translated> {
        #[derive(Deserialize)]
        struct Answer {
            translations: Vec<Item>,
        }
        #[derive(Deserialize)]
        struct Item {
            text: String,
            #[serde(default)]
            billed_characters: Option<u64>,
        }
        let body = serde_json::to_value(req).map_err(|e| Error::Other(e.to_string()))?;
        let answer: Answer = serde_json::from_value(self.request("/v2/translate", Some(&body))?)
            .map_err(|e| Error::Other(tf!("Unexpected answer of DeepL: {error}", error = e)))?;
        if answer.translations.len() != req.text.len() {
            return Err(Error::Other(tf!(
                "Unexpected answer of DeepL: {error}",
                error = format!("{} translations for {} texts", answer.translations.len(), req.text.len())
            )));
        }
        let billed_characters = answer.translations.iter().filter_map(|t| t.billed_characters).sum();
        Ok(Translated { texts: answer.translations.into_iter().map(|t| t.text).collect(), billed_characters })
    }

    /// Characters used in the current billing period.
    pub fn usage(&self) -> Result<Usage> {
        serde_json::from_value(self.request("/v2/usage", None)?).map_err(|e| Error::Other(tf!("Unexpected answer of DeepL: {error}", error = e)))
    }

    /// Source and target languages of text translation (asked once per client).
    pub fn languages(&self) -> Result<Languages> {
        if let Ok(cache) = self.languages.lock()
            && let Some(l) = cache.as_ref()
        {
            return Ok(l.clone());
        }
        let langs = match self.request("/v3/languages?resource=translate_text", None) {
            Ok(v) => match Languages::from_v3(&v) {
                Some(l) => l,
                None => self.languages_v2()?,
            },
            // Servers without the v3 endpoint (older proxies).
            Err(Error::Api { status: 400 | 404, .. }) => self.languages_v2()?,
            Err(e) => return Err(e),
        };
        if let Ok(mut cache) = self.languages.lock() {
            *cache = Some(langs.clone());
        }
        Ok(langs)
    }

    fn languages_v2(&self) -> Result<Languages> {
        let list = |kind: &str| -> Result<Vec<LangInfo>> {
            let v = self.request(&format!("/v2/languages?type={kind}"), None)?;
            Ok(v.as_array()
                .into_iter()
                .flatten()
                .filter_map(|l| Some(LangInfo { code: l.get("language")?.as_str()?.to_string(), name: l.get("name")?.as_str().unwrap_or("").to_string() }))
                .collect())
        };
        Ok(Languages { source: list("source")?, target: list("target")? })
    }
}

/// The error of an answer with an error status; the message comes from the JSON body if there is one.
fn api_error(status: u16, text: &str) -> Error {
    let json: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let message = json
        .get("message")
        .or_else(|| json.pointer("/error/message"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| text.trim().chars().take(200).collect());
    match status {
        403 => Error::Auth(message),
        456 => Error::Quota,
        _ => Error::Api { status, message },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_and_errors() {
        assert!(is_free_key("279a2e9d-83b3-c416-7e2d-f721593e42a0:fx"));
        assert!(!is_free_key("279a2e9d-83b3-c416-7e2d-f721593e42a0"));
        assert_eq!(Client::with_url("k:fx", "http://localhost:1/").url(), "http://localhost:1");
        assert_eq!(api_error(403, r#"{"message":"Wrong key"}"#), Error::Auth("Wrong key".into()));
        assert_eq!(api_error(456, ""), Error::Quota);
        assert_eq!(api_error(504, r#"{"error":{"message":"Gateway"}}"#), Error::Api { status: 504, message: "Gateway".into() });
        assert_eq!(api_error(400, "plain"), Error::Api { status: 400, message: "plain".into() });
        assert!(Error::Quota.is_fatal() && !Error::Api { status: 400, message: String::new() }.is_fatal());
    }

    #[test]
    fn endpoints() {
        assert_eq!(normalize_endpoint("  ").unwrap(), None);
        assert_eq!(normalize_endpoint("https://api-free.deepl.com/").unwrap().as_deref(), Some("https://api-free.deepl.com"));
        assert_eq!(normalize_endpoint("https://proxy.example.com/deepl/v2/").unwrap().as_deref(), Some("https://proxy.example.com/deepl"));
        assert_eq!(normalize_endpoint("http://localhost:8080").unwrap().as_deref(), Some("http://localhost:8080"));
        for bad in ["api.deepl.com", "ftp://x", "https://", "https://a b"] {
            assert!(normalize_endpoint(bad).is_err(), "{bad}");
        }
        assert!(!Client::with_url("", "http://localhost:1").has_key());
    }

    #[test]
    fn request_json_leaves_out_unset_fields() {
        let req = TranslateRequest { text: vec!["Hi".into()], target_lang: "DE".into(), preserve_formatting: true, ..Default::default() };
        let v = serde_json::to_value(&req).unwrap();
        assert_eq!(v, serde_json::json!({"text": ["Hi"], "target_lang": "DE", "preserve_formatting": true, "show_billed_characters": false}));
    }
}
