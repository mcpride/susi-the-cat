//! User settings stored in `%APPDATA%\susi\settings.json`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result, read_file, write_file};

/// Configuration directory (`%APPDATA%\susi`, `$XDG_CONFIG_HOME/susi` or `~/.config/susi`).
pub fn config_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("SUSI_CONFIG_DIR") {
        return PathBuf::from(d);
    }
    if let Some(d) = std::env::var_os("APPDATA") {
        return PathBuf::from(d).join("susi");
    }
    if let Some(d) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(d).join("susi");
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join("susi")).unwrap_or_else(|| PathBuf::from(".susi"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Recently opened projects (most recent first).
    pub recent: Vec<PathBuf>,
    /// Translation memory file (TMX). Empty = default location.
    pub tm_path: Option<PathBuf>,
    /// Minimum score for fuzzy TM matches.
    pub fuzzy_threshold: u8,
    /// Automatically add translations marked Translated/Complete to the TM on save.
    pub auto_save_to_tm: bool,
    /// Ask before overwriting existing translations on import.
    pub confirm_overwrite: bool,
    /// Show the row id column in the grid.
    pub show_id_column: bool,
    /// Show the comment column in the grid.
    pub show_comment_column: bool,
    /// Show the translation date column in the grid.
    pub show_date_column: bool,
    /// Languages always shown in the single-language view in addition to the selected one.
    pub extra_langs: Vec<String>,
    /// Pseudo translation options.
    pub pseudo: crate::pseudo::PseudoOptions,
    /// Dark UI theme.
    pub dark_mode: bool,
    /// Theme of the dark variant: `slate` or `charcoal` (the dark themes of egui-elegance).
    pub dark_theme: String,
    /// Theme of the light variant: `frost` or `paper` (the light themes of egui-elegance).
    pub light_theme: String,
    /// The cat top right in the main window blinks, winks, flicks its ears or twitches its whiskers
    /// from time to time (it meows only when clicked).
    pub animate_mascot: bool,
    /// User interface language: `auto` (system language) or a code such as `en`, `de`.
    pub ui_language: String,
    /// UI language of column headers and status values of exported tables (last choice in the
    /// export dialog): empty = the user interface language, otherwise a code such as `en`, `de`.
    pub export_label_language: String,
    /// Screenshots in exports (last choice in the export dialog): keyword of
    /// [`crate::exchange::ScreenshotExport`] (`auto`, `none`, `link`, `embed`).
    pub export_screenshots: String,
    /// Machine translation with DeepL (last choices; the API key is never stored here).
    pub deepl: DeeplSettings,
    /// Translation with a chat assistant by copy and paste (last choices).
    pub chat: ChatSettings,
}

/// Choices of the last translation with a chat assistant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatSettings {
    /// Characters of the texts per prompt (chat assistants limit the length of a message).
    pub part_chars: usize,
    /// `default`, `more` (formal) or `less` (informal).
    pub formality: String,
    /// Send the row comment as context.
    pub use_comments: bool,
    /// Take exact matches of the translation memory first.
    pub tm_first: bool,
}

impl Default for ChatSettings {
    fn default() -> Self {
        Self { part_chars: 6000, formality: "default".into(), use_comments: true, tm_first: true }
    }
}

/// Choices of the last translation with DeepL, also the defaults of `susi-cli translate -engine:deepl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeeplSettings {
    /// `default`, `more` (formal) or `less` (informal).
    pub formality: String,
    /// Id of a DeepL glossary; empty = none.
    pub glossary: String,
    /// Send the row comment as context (not translated, not billed).
    pub use_comments: bool,
    /// Take exact matches of the translation memory first; DeepL translates the rest.
    pub tm_first: bool,
    /// Server of the DeepL API (a regional endpoint, a proxy); empty = `api.deepl.com`, or
    /// `api-free.deepl.com` for Free keys. The environment variable `SUSI_DEEPL_URL` takes precedence.
    pub endpoint: String,
}

impl Default for DeeplSettings {
    fn default() -> Self {
        Self { formality: "default".into(), glossary: String::new(), use_comments: true, tm_first: true, endpoint: String::new() }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recent: Vec::new(),
            tm_path: None,
            fuzzy_threshold: 75,
            auto_save_to_tm: false,
            confirm_overwrite: true,
            show_id_column: true,
            show_comment_column: true,
            show_date_column: true,
            extra_langs: Vec::new(),
            pseudo: crate::pseudo::PseudoOptions::default(),
            dark_mode: false,
            dark_theme: "charcoal".into(),
            light_theme: "paper".into(),
            animate_mascot: true,
            ui_language: "auto".into(),
            export_label_language: String::new(),
            export_screenshots: "auto".into(),
            deepl: DeeplSettings::default(),
            chat: ChatSettings::default(),
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        config_dir().join("settings.json")
    }

    /// Loads the settings; missing or unreadable files yield the defaults.
    pub fn load() -> Self {
        let path = Self::path();
        read_file(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let data = serde_json::to_vec_pretty(self).map_err(|e| Error::Json(e.to_string()))?;
        write_file(&Self::path(), &data)
    }

    pub fn tm_path(&self) -> PathBuf {
        self.tm_path.clone().unwrap_or_else(crate::tm::TranslationMemory::default_path)
    }

    /// Moves `path` to the front of the recent file list (max. 10 entries).
    pub fn add_recent(&mut self, path: PathBuf) {
        self.recent.retain(|p| p != &path);
        self.recent.insert(0, path);
        self.recent.truncate(10);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_of_older_versions_get_the_default_themes() {
        let s: Settings = serde_json::from_str(r#"{"dark_mode": true, "fuzzy_threshold": 80}"#).unwrap();
        assert!(s.dark_mode);
        assert_eq!((s.dark_theme.as_str(), s.light_theme.as_str(), s.fuzzy_threshold), ("charcoal", "paper", 80));
    }
}
