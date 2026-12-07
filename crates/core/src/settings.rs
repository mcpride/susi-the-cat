//! User settings stored in `%APPDATA%\susi\settings.json`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result, read_file, write_file};
use crate::exchange::Column;
use crate::i18n::Lang;

/// Value of [`Settings::export_label_language`] for the user interface language.
const LABELS_AS_UI: &str = "ui";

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
    /// export dialog): a code such as `en`, `de`, or `ui` for the user interface language. See
    /// [`Self::export_label_lang`].
    pub export_label_language: String,
    /// Screenshots in exports (last choice in the export dialog): keyword of
    /// [`crate::exchange::ScreenshotExport`] (`auto`, `none`, `link`, `embed`).
    pub export_screenshots: String,
    /// Order of the columns of exported tables (last order in the export dialog): keys of
    /// [`crate::exchange::Column`] such as `context`, `text:de`, `row-comment`; empty = the
    /// default order. It may name columns of languages another project has. See
    /// [`Self::export_column_order`].
    pub export_columns: Vec<String>,
    /// Machine translation with DeepL (last choices; the API key is never stored here).
    pub deepl: DeeplSettings,
    /// Translation with a chat assistant by copy and paste (last choices).
    pub chat: ChatSettings,
    /// The file the settings were loaded from and are saved to. Settings made in code, as in
    /// the tests, have none: saving them writes nothing, so they never replace the user's
    /// settings.
    #[serde(skip)]
    pub file: Option<PathBuf>,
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
            export_label_language: Lang::EN.code().into(),
            export_screenshots: "auto".into(),
            export_columns: Vec::new(),
            deepl: DeeplSettings::default(),
            chat: ChatSettings::default(),
            file: None,
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        config_dir().join("settings.json")
    }

    /// Loads the user's settings ([`Self::path`]); a missing or unreadable file yields the defaults.
    pub fn load() -> Self {
        Self::load_from(Self::path())
    }

    /// Loads the settings from `path`, where [`Self::save`] writes them back; a missing or
    /// unreadable file yields the defaults.
    pub fn load_from(path: PathBuf) -> Self {
        let settings: Self = read_file(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { file: Some(path), ..settings }
    }

    /// Writes the settings to the file they were loaded from; settings without one (made in
    /// code) are not written.
    pub fn save(&self) -> Result<()> {
        let Some(path) = &self.file else { return Ok(()) };
        let data = serde_json::to_vec_pretty(self).map_err(|e| Error::Json(e.to_string()))?;
        write_file(path, &data)
    }

    pub fn tm_path(&self) -> PathBuf {
        self.tm_path.clone().unwrap_or_else(crate::tm::TranslationMemory::default_path)
    }

    /// Language of the labels of exported tables ([`Self::export_label_language`]): `None` = the
    /// user interface language. English unless another one is chosen: also for the empty value,
    /// which stood for the user interface language while that was the default.
    pub fn export_label_lang(&self) -> Option<Lang> {
        let v = self.export_label_language.trim();
        if v.eq_ignore_ascii_case(LABELS_AS_UI) { None } else { Some(Lang::from_code(v).unwrap_or(Lang::EN)) }
    }

    pub fn set_export_label_lang(&mut self, lang: Option<Lang>) {
        self.export_label_language = lang.map_or(LABELS_AS_UI, Lang::code).into();
    }

    /// Order of the columns of exported tables ([`Self::export_columns`]), as
    /// [`crate::exchange::ExportOptions::column_order`] takes it; entries that name no column are
    /// left out.
    pub fn export_column_order(&self) -> Vec<Column> {
        self.export_columns.iter().filter_map(|k| Column::from_key(k)).collect()
    }

    pub fn set_export_column_order(&mut self, order: &[Column]) {
        self.export_columns = order.iter().map(Column::key).collect();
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

    /// Exported tables are labelled in English unless another language is chosen: also with
    /// settings saved while the user interface language was the default (stored as empty).
    #[test]
    fn export_labels_are_english_by_default() {
        let lang = |json: &str| serde_json::from_str::<Settings>(json).unwrap().export_label_lang();
        assert_eq!(Settings::default().export_label_lang(), Some(Lang::EN));
        assert_eq!(lang("{}"), Some(Lang::EN));
        assert_eq!(lang(r#"{"export_label_language": ""}"#), Some(Lang::EN));
        assert_eq!(lang(r#"{"export_label_language": "xx"}"#), Some(Lang::EN));
        assert_eq!(lang(r#"{"export_label_language": "de"}"#), Some(Lang::DE));
        assert_eq!(lang(r#"{"export_label_language": "ui"}"#), None);

        // The choices of the export dialog are read back as they were set.
        let mut s = Settings::default();
        for choice in [None, Some(Lang::DE), Some(Lang::EN)] {
            s.set_export_label_lang(choice);
            assert_eq!(s.export_label_lang(), choice, "{:?}", s.export_label_language);
        }
    }

    /// The column order of exported tables is stored as keys: the default order unless one was
    /// chosen, and an entry this version does not know costs neither the order nor the settings.
    #[test]
    fn export_column_order_is_remembered() {
        assert!(Settings::default().export_column_order().is_empty());
        let mut s = Settings::default();
        let order = [Column::Context, Column::Text("de".into()), Column::RowComment, Column::Source];
        s.set_export_column_order(&order);
        assert_eq!(s.export_columns, ["context", "text:de", "row-comment", "source"]);
        let read: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(read.export_column_order(), order);

        let s: Settings = serde_json::from_str(r#"{"export_columns": ["context", "picture:de", "status:fr"], "fuzzy_threshold": 80}"#).unwrap();
        assert_eq!((s.export_column_order(), s.fuzzy_threshold), (vec![Column::Context, Column::Status("fr".into())], 80));
    }

    /// Settings made in code (as in the tests of the GUI) never replace the user's settings;
    /// loaded settings are written back to their file, without the file name in it.
    #[test]
    fn only_loaded_settings_are_saved() {
        let user = || std::fs::read(Settings::path()).ok();
        let before = user();
        Settings { fuzzy_threshold: 90, ..Settings::default() }.save().unwrap();
        assert_eq!(user(), before, "the user's settings are untouched");

        let dir = std::env::temp_dir().join(format!("susi-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        let mut s = Settings::load_from(path.clone());
        assert_eq!((s.fuzzy_threshold, s.file.as_deref()), (75, Some(path.as_path())));
        s.fuzzy_threshold = 90;
        s.save().unwrap();
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert!(json.get("file").is_none());
        assert_eq!(Settings::load_from(path.clone()).fuzzy_threshold, 90);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
