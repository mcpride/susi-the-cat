//! `susi-core` as WebAssembly for the VS Code extension in `apps/vscode`.
//!
//! The logic is in [`session`] and is tested natively; this file only exposes it to JavaScript.
//! Structured values cross the border as JSON (the types are in `apps/vscode/src/susi.ts`), errors
//! as exceptions with the message.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod lines;
pub mod merge;
pub mod session;
pub mod texts;

use serde::Serialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;

use merge::{MergeSession, Stages};
use session::Session;

type JsResult<T> = Result<T, JsError>;

fn error(message: impl std::fmt::Display) -> JsError {
    JsError::new(&message.to_string())
}

fn json<T: Serialize>(value: &T) -> JsResult<String> {
    serde_json::to_string(value).map_err(error)
}

fn parse<T: DeserializeOwned>(text: &str) -> JsResult<T> {
    serde_json::from_str(text).map_err(error)
}

/// Sets the language of labels and messages (`de`, `en-US`, …; unknown languages: English).
#[wasm_bindgen(js_name = setLanguage)]
pub fn set_language(tag: &str) {
    susi_core::i18n::set_current(susi_core::i18n::Lang::from_code(tag).unwrap_or(susi_core::i18n::Lang::EN));
}

/// Labels of the user interface in the current language, by key.
#[wasm_bindgen(js_name = uiTexts)]
pub fn ui_texts() -> JsResult<String> {
    json(&texts::ui_texts())
}

/// Ids and names of the known languages: JSON array of `[id, name]`.
#[wasm_bindgen(js_name = knownLanguages)]
pub fn known_languages() -> JsResult<String> {
    json(&susi_core::lang::known_languages().collect::<Vec<_>>())
}

/// A project with merge conflicts.
#[wasm_bindgen]
pub struct SusiMerge {
    session: MergeSession,
}

#[wasm_bindgen]
impl SusiMerge {
    /// `text`: the document with conflict markers; `ours`, `theirs` and `base`: the versions in the
    /// index of git, if it can be asked.
    #[wasm_bindgen(constructor)]
    pub fn new(path: &str, text: &str, ours: Option<String>, theirs: Option<String>, base: Option<String>) -> JsResult<SusiMerge> {
        let stages = ours.zip(theirs).map(|(ours, theirs)| Stages { base, ours, theirs });
        Ok(Self { session: MergeSession::open(path, text, stages).map_err(error)? })
    }

    pub fn view(&self) -> JsResult<String> {
        json(&self.session.view())
    }

    /// `choice`: `{ side }`, `{ text }` or `null` for the suggestion.
    pub fn choose(&mut self, id: &str, choice: &str) -> JsResult<()> {
        self.session.choose(id, parse(choice)?);
        Ok(())
    }

    /// `side`: `"ours"`, `"theirs"` or `null` for the suggestions.
    #[wasm_bindgen(js_name = chooseAll)]
    pub fn choose_all(&mut self, side: &str) -> JsResult<()> {
        self.session.choose_all(parse(side)?);
        Ok(())
    }

    #[wasm_bindgen(js_name = clearFiles)]
    pub fn clear_files(&mut self) {
        self.session.clear_files();
    }

    /// See [`SusiProject::add_file`].
    #[wasm_bindgen(js_name = addFile)]
    pub fn add_file(&mut self, path: &str, bytes: Option<Vec<u8>>, modified: f64) {
        self.session.add_file(path, bytes, modified);
    }

    /// See [`SusiProject::add_folder`].
    #[wasm_bindgen(js_name = addFolder)]
    pub fn add_folder(&mut self, path: &str, entries: Option<String>) -> JsResult<()> {
        let entries = entries.as_deref().map(parse).transpose()?;
        self.session.add_folder(path, entries);
        Ok(())
    }

    /// Compares the original texts in conflict with the source files.
    #[wasm_bindgen(js_name = checkSources)]
    pub fn check_sources(&mut self) -> JsResult<String> {
        json(&self.session.check_sources())
    }

    /// The lines to replace in the document.
    pub fn result(&self, document: &str) -> JsResult<String> {
        json(&self.session.result(document))
    }
}

/// An open project.
#[wasm_bindgen]
pub struct SusiProject {
    session: Session,
}

#[wasm_bindgen]
impl SusiProject {
    /// `path`: path of the `.slp` with `/` as separator, as in a VS Code URI.
    #[wasm_bindgen(constructor)]
    pub fn new(path: &str, text: &str) -> JsResult<SusiProject> {
        Ok(Self { session: Session::open(path, text).map_err(error)? })
    }

    /// Takes over the text of the document if it differs from the project. Returns whether it did.
    pub fn sync(&mut self, text: &str) -> JsResult<bool> {
        self.session.sync(text).map_err(error)
    }

    pub fn info(&self) -> JsResult<String> {
        json(&self.session.info())
    }

    pub fn tree(&self) -> JsResult<String> {
        json(&self.session.tree())
    }

    #[wasm_bindgen(js_name = setView)]
    pub fn set_view(&mut self, view: &str) -> JsResult<String> {
        let view = parse(view)?;
        json(&self.session.set_view(view))
    }

    #[wasm_bindgen(js_name = viewInfo)]
    pub fn view_info(&self) -> JsResult<String> {
        json(&self.session.view_info())
    }

    pub fn rows(&self, offset: usize, count: usize) -> JsResult<String> {
        json(&self.session.rows(offset, count))
    }

    /// Position of a row in the view.
    #[wasm_bindgen(js_name = indexOf)]
    pub fn index_of(&self, row: &str) -> Option<usize> {
        self.session.index_of(row)
    }

    /// Ids of the rows from one position of the view to another (both included).
    #[wasm_bindgen(js_name = rowRange)]
    pub fn row_range(&self, from: usize, to: usize) -> JsResult<String> {
        json(&self.session.row_range(from, to))
    }

    /// Lasting key of a row, to find it again after the document was read anew.
    #[wasm_bindgen(js_name = keyOf)]
    pub fn key_of(&self, row: &str) -> Option<String> {
        self.session.key_of(row)
    }

    #[wasm_bindgen(js_name = findKey)]
    pub fn find_key(&self, key: &str) -> Option<String> {
        self.session.find_key(key)
    }

    pub fn detail(&self, row: &str, lang: &str) -> JsResult<String> {
        json(&self.session.detail(row, lang).map_err(error)?)
    }

    /// Changes the project; returns the message and the lines to replace in the document.
    pub fn edit(&mut self, revision: u32, edit: &str) -> JsResult<String> {
        let edit = parse(edit)?;
        json(&self.session.edit(revision, edit).map_err(error)?)
    }

    /// Lines to replace when the document is saved (`date` of the project).
    pub fn touch(&mut self) -> JsResult<String> {
        json(&self.session.touch())
    }

    pub fn statistics(&self) -> JsResult<String> {
        json(&self.session.statistics())
    }

    pub fn comments(&self, lang: &str) -> JsResult<String> {
        json(&self.session.comments(lang))
    }

    /// Forgets all loaded files, before a new scan, build or validation.
    #[wasm_bindgen(js_name = clearFiles)]
    pub fn clear_files(&mut self) {
        self.session.clear_files();
    }

    /// Adds a loaded file; without `bytes` it does not exist. `modified`: ms since 1970, 0 = unknown.
    #[wasm_bindgen(js_name = addFile)]
    pub fn add_file(&mut self, path: &str, bytes: Option<Vec<u8>>, modified: f64) {
        self.session.add_file(path, bytes, modified);
    }

    /// Adds a loaded folder: JSON array of `[name, isFolder]`; without `entries` it does not exist.
    #[wasm_bindgen(js_name = addFolder)]
    pub fn add_folder(&mut self, path: &str, entries: Option<String>) -> JsResult<()> {
        let entries = entries.as_deref().map(parse).transpose()?;
        self.session.add_folder(path, entries);
        Ok(())
    }

    /// `sources`: JSON array of source indices or `null` for all.
    pub fn scan(&mut self, sources: &str) -> JsResult<String> {
        let sources: Option<Vec<usize>> = parse(sources)?;
        json(&self.session.scan(sources.as_deref()))
    }

    pub fn build(&mut self, sources: &str) -> JsResult<String> {
        let sources: Option<Vec<usize>> = parse(sources)?;
        json(&self.session.build(sources.as_deref()))
    }

    /// Content of a file listed in the result of [`Self::build`].
    #[wasm_bindgen(js_name = builtFile)]
    pub fn built_file(&self, path: &str) -> Option<Vec<u8>> {
        self.session.built_file(path).map(<[u8]>::to_vec)
    }

    /// Report of a build after its files were written. `failed`: JSON array of `[path, message]`.
    #[wasm_bindgen(js_name = finishBuild)]
    pub fn finish_build(&mut self, failed: &str) -> JsResult<String> {
        let failed: Vec<(String, String)> = parse(failed)?;
        json(&self.session.finish_build(&failed))
    }

    /// Form with the properties of a source; the values go back with the edit `sourceProps`.
    #[wasm_bindgen(js_name = sourceForm)]
    pub fn source_form(&self, source: usize) -> JsResult<String> {
        json(&self.session.source_form(source).map_err(error)?)
    }

    /// `paths`: JSON array of the files to add as sources, `original`: their language.
    #[wasm_bindgen(js_name = addSources)]
    pub fn add_sources(&mut self, paths: &str, original: &str) -> JsResult<String> {
        let paths: Vec<String> = parse(paths)?;
        json(&self.session.add_sources(&paths, original))
    }

    pub fn exclusions(&mut self) -> JsResult<String> {
        json(&self.session.exclusions().map_err(error)?)
    }

    /// `add`, `remove`: JSON arrays of exclusions. The files to write are in the result.
    #[wasm_bindgen(js_name = changeExclusions)]
    pub fn change_exclusions(&mut self, add: &str, remove: &str) -> JsResult<String> {
        let (add, remove): (Vec<_>, Vec<_>) = (parse(add)?, parse(remove)?);
        json(&self.session.change_exclusions(&add, &remove).map_err(error)?)
    }

    pub fn validate(&mut self, missing: bool) -> JsResult<String> {
        json(&self.session.validate(missing))
    }
}
