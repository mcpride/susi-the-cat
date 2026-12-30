//! Labels of the extension. Wherever the GUI has the same label, it is used, so that both user
//! interfaces speak alike and share the catalogs in `crates/core/src/i18n`.

use std::collections::BTreeMap;

use susi_core::i18n::t;

pub fn ui_texts() -> BTreeMap<&'static str, String> {
    let texts = [
        ("all", t("All")),
        ("translationStatus", t("Translation status")),
        ("rowStatus", t("Row status")),
        ("context", t("Context")),
        ("status", t("Status")),
        ("original", t("Original")),
        ("translation", t("Translation")),
        ("comment", t("Comment")),
        ("rowComment", t("Row comment")),
        ("translationComment", t("Translation comment")),
        ("language", t("Language")),
        ("progress", t("Progress")),
        ("openWords", t("Open words")),
        ("more", t("More")),
        ("onlyMarked", t("Only marked rows")),
        ("onlyLocked", t("Only \"Do not translate\"")),
        ("showExcluded", t("Show excluded")),
        ("filter", t("Filter")),
        ("filterText", t("Filter text")),
        ("filterActive", t("Filter active")),
        ("resetFilter", t("Reset filter")),
        ("matchCase", t("Match case")),
        ("textEditor", t("Text editor")),
        ("comments", t("Comments")),
        ("validation", t("Validation results")),
        ("statistics", t("Statistics")),
        ("validate", t("Validate")),
        ("validateMissing", t("Validate (including missing translations)")),
        ("noComments", t("No comments in the current view.")),
        ("noSelection", t("No row or language selected.")),
        ("copyOriginal", t("Copy original")),
        ("clearTranslation", t("Clear translation")),
        ("toggleLocked", t("Toggle do not translate")),
        ("locked", t("Do not translate")),
        ("sortContext", t("Click to sort: A–Z, Z–A, unsorted")),
        ("sortDate", t("Click to sort: newest first, oldest first, unsorted")),
        ("translatedOn", t("Translated on {lang}")),
        ("characters", t("{n} / {max} characters")),
        ("previousRow", t("Previous row")),
        ("nextRow", t("Next row")),
        ("noIssues", t("No validation results.")),
        ("noRows", t("No rows match the filter.")),
        ("openAsText", t("Open as text")),
        ("unreadable", t("The project cannot be read.")),
    ];
    texts.into_iter().map(|(k, v)| (k, v.to_string())).collect()
}
