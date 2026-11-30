//! The DeepL API key is never stored in a file of Susi:
//!
//! 1. environment variable `DEEPL_AUTH_KEY` (build servers, scripts),
//! 2. git's credential helper, entry of the user `susi-deepl` for `https://api.deepl.com` (on
//!    Windows Git Credential Manager keeps it in the Windows Credential Manager), stored with
//!    *Tools › Options… › Translation providers* or `susi-cli deepl login`.
//!
//! With a custom endpoint (setting or `SUSI_DEEPL_URL`) and no key, requests are sent without
//! a key (a proxy that adds it, or a compatible server that needs none).

use susi_core::i18n::t;
use susi_workflow::git::Git;
use susi_workflow::secret;

use crate::{Client, Error, Result};

/// Environment variable with the API key (the name DeepL's own client libraries use).
pub const ENV_KEY: &str = "DEEPL_AUTH_KEY";
/// Server under which the key is stored with git's credential helper (for Free and Pro keys).
const CREDENTIAL_URL: &str = "https://api.deepl.com";
/// User name of the stored key.
const CREDENTIAL_USER: &str = "susi-deepl";

/// Where the key in use comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    Environment,
    CredentialManager,
}

impl KeySource {
    pub fn label(self) -> String {
        match self {
            KeySource::Environment => susi_core::tf!("environment variable {env}", env = ENV_KEY),
            KeySource::CredentialManager => t("credential manager").to_string(),
        }
    }
}

/// `git` for the credential helper; outside of any working copy.
fn git() -> Git {
    Git::new(std::env::temp_dir())
}

/// The key of the environment variable.
pub fn env_key() -> Option<String> {
    std::env::var(ENV_KEY).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// The stored key (runs git).
pub fn stored() -> Option<String> {
    secret::fill(&git(), CREDENTIAL_URL, CREDENTIAL_USER)
}

/// The key in use and where it comes from: the environment variable before the stored key.
pub fn resolve() -> Option<(String, KeySource)> {
    env_key().map(|k| (k, KeySource::Environment)).or_else(|| stored().map(|k| (k, KeySource::CredentialManager)))
}

/// A client with the key in use on the configured `endpoint` (empty: the server of the key's
/// plan). Without a key only for a custom endpoint, which then gets requests without a key.
pub fn client(endpoint: &str) -> Result<Client> {
    match resolve() {
        Some((k, _)) => Ok(Client::with_endpoint(&k, endpoint)),
        None => crate::client::custom_url(endpoint).map(|url| Client::with_url("", &url)).ok_or(Error::NoKey),
    }
}

/// Checks the form of a key (no spaces inside, at least a few characters).
pub fn check_format(key: &str) -> Result<&str> {
    let key = key.trim();
    if key.len() < 8 || key.chars().any(char::is_whitespace) {
        return Err(Error::Other(t("That is not a DeepL API key (Account > API Keys in your DeepL account).").to_string()));
    }
    Ok(key)
}

/// Stores the key with git's credential helper.
pub fn store(key: &str) -> Result<()> {
    let key = check_format(key)?;
    secret::store_as(&git(), CREDENTIAL_URL, CREDENTIAL_USER, key, ENV_KEY).map_err(|e| Error::Other(e.to_string()))
}

/// Removes the stored key.
pub fn forget() -> Result<()> {
    secret::forget_as(&git(), CREDENTIAL_URL, CREDENTIAL_USER).map_err(|e| Error::Other(e.to_string()))
}

/// The key shortened for display: `279a…42a0:fx`.
pub fn mask(key: &str) -> String {
    let key = key.trim();
    let (body, suffix) = key.strip_suffix(":fx").map_or((key, ""), |b| (b, ":fx"));
    let chars: Vec<char> = body.chars().collect();
    if chars.len() <= 8 {
        return format!("…{suffix}");
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("{head}…{tail}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_and_checks_keys() {
        assert_eq!(mask("279a2e9d-83b3-c416-7e2d-f721593e42a0:fx"), "279a…42a0:fx");
        assert_eq!(mask(" 279a2e9d-83b3-c416-7e2d-f721593e42a0 "), "279a…42a0");
        assert_eq!(mask("short"), "…");
        assert_eq!(check_format(" 279a2e9d-83b3:fx\n").unwrap(), "279a2e9d-83b3:fx");
        assert!(check_format("two words here").is_err());
        assert!(check_format("abc").is_err());
    }
}
