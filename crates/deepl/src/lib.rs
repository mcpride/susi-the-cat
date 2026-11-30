//! Machine translation with the [DeepL API](https://developers.deepl.com/).
//!
//! * [`Client`]: `/v2/translate`, `/v2/usage` and `/v3/languages` of DeepL API Free
//!   (keys ending in `:fx`) or Pro, with retries when DeepL is busy (429, 5xx).
//! * [`key`]: the API key comes from the environment variable `DEEPL_AUTH_KEY` or from git's
//!   credential helper (Windows Credential Manager); it is never written to a file of Susi.
//! * [`markup`]: placeholders, tags, escape sequences and hotkeys are protected as XML tags
//!   (`tag_handling=xml`) and restored afterwards.
//! * [`translate`]: translating project rows in three steps, so that the user interface can run
//!   the network part in a background thread: [`translate::plan`] (collect the cells, on the
//!   project), [`translate::run`] (ask DeepL, without the project) and [`translate::apply`]
//!   (write the results into the project). Translations get the status *Auto translated*, those
//!   whose placeholders or line breaks did not come back exactly *Best guess*.
//! * [`chat`]: the same plan translated by a chat assistant (Microsoft 365 Copilot Chat, …)
//!   through copy and paste of prompts and answers, without an API.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod chat;
pub mod client;
pub mod key;
pub mod langs;
pub mod markup;
pub mod translate;

use std::fmt;

use susi_core::i18n::t;
use susi_core::tf;

pub use client::{Client, Usage};
pub use langs::Languages;
pub use translate::{Formality, Options, Outcome, Plan, Progress, Report};

/// Errors of the DeepL API and of the key storage (messages in the user interface language).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Neither the environment variable nor a stored key.
    NoKey,
    /// The key was rejected (403).
    Auth(String),
    /// The character quota is used up (456).
    Quota,
    /// Another error status of the API.
    Api { status: u16, message: String },
    /// The server could not be reached.
    Connection(String),
    /// An unexpected answer, or the key could not be stored.
    Other(String),
}

impl Error {
    /// Errors after which further requests are pointless (the whole translation stops).
    pub fn is_fatal(&self) -> bool {
        matches!(self, Error::NoKey | Error::Auth(_) | Error::Quota | Error::Connection(_))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Error::NoKey => {
                tf!(
                    "No DeepL API key: store one (Tools > Options… > Translation providers, susi-cli deepl login) or set the environment variable {env}.",
                    env = key::ENV_KEY
                )
            }
            Error::Auth(m) => tf!("DeepL rejected the API key (403): {message}", message = m),
            Error::Quota => t("The DeepL character quota of this billing period is used up (456).").to_string(),
            Error::Api { status, message } => tf!("DeepL error {status}: {message}", status = status, message = message),
            Error::Connection(m) => tf!("Connection to DeepL failed: {error}", error = m),
            Error::Other(m) => m.clone(),
        };
        f.write_str(&s)
    }
}

impl std::error::Error for Error {}

pub type Result<T, E = Error> = std::result::Result<T, E>;
