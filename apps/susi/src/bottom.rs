//! Output area: output log, validation results, search, statistics, comments and text editor, each a tab of the dock.

use egui::{Color32, RichText, Ui};
use elegance::Checkbox;
use susi_core::filter::RowFilter;
use susi_core::i18n::{t, trn};
use susi_core::model::RowRef;
use susi_core::sds::Scope as ValidationScope;
use susi_core::status::TranslationStatus;
use susi_core::tm::TmMatch;
use susi_core::validate::Severity;

use crate::actions::Action;
use crate::app::{BottomTab, LogKind, SusiApp};
use crate::icons::{self, Icon};
use crate::list::{self, col};
use crate::panels::{SEARCH_IN, search_in_label, status_color};

/// Title of a tab of the output area, with the number of validation and search results.
pub fn tab_label(app: &SusiApp, tab: BottomTab) -> String {
    match tab {
        BottomTab::Validation if !app.issues.is_empty() => format!("{} ({})", tab.label(), app.issues.len()),
        BottomTab::Search if !app.search.results.is_empty() => format!("{} ({})", tab.label(), app.search.results.len()),
        _ => tab.label().to_string(),
    }
}

/// Content of a tab of the output area (a pane of the dock).
pub fn show(app: &mut SusiApp, ui: &mut Ui, tab: BottomTab) {
    match tab {
        BottomTab::Output => output(app, ui),
        BottomTab::Validation => validation(app, ui),
        BottomTab::Search => search(app, ui),
        BottomTab::Statistics => statistics(app, ui),
        BottomTab::Comments => comments(app, ui),
        // The text fields and the right column of the editor fit the visible height and scroll on
        // their own. The tab scrolls as a whole only where that is not enough: picture previews,
        // and a tab lower than a line per text field. Inside the scroll area the height is
        // unbounded, so the visible height is passed.
        BottomTab::Editor => {
            let height = ui.available_height();
            egui::ScrollArea::vertical().id_salt("editor").auto_shrink(false).show(ui, |ui| editor(app, ui, height));
        }
        BottomTab::Screenshots => crate::shots::tab(app, ui),
    }
}

fn log_color(ui: &Ui, k: LogKind) -> Option<Color32> {
    match k {
        LogKind::Info => None,
        LogKind::Warning => Some(ui.visuals().warn_fg_color),
        LogKind::Error => Some(ui.visuals().error_fg_color),
    }
}

fn small_label(ui: &mut Ui, text: impl Into<egui::WidgetText>) {
    ui.add(egui::Label::new(text).selectable(false).truncate());
}

/// Menu item *Copy* of a list entry: puts its `columns`, as the list shows them, on the clipboard
/// as one line of text, separated by tabs.
fn copy_item(ui: &mut Ui, columns: &[&str]) {
    if ui.button(t("Copy")).clicked() {
        ui.ctx().copy_text(columns.join("\t"));
        ui.close();
    }
}

fn output(app: &mut SusiApp, ui: &mut Ui) {
    if ui.small_button(t("Clear")).clicked() {
        app.log.clear();
    }
    let cols = [col(t("Time"), 70.0), col(t("Type"), 90.0), col(t("Message"), 400.0)];
    app.list_offset = list::show(ui, "log", &cols, app.log.len(), true, |row| {
        let e = &app.log[row.index()];
        row.col(|ui| small_label(ui, e.time.as_str()));
        row.col(|ui| {
            let t = RichText::new(e.kind.label());
            small_label(ui, if let Some(c) = log_color(ui, e.kind) { t.color(c) } else { t });
        });
        row.col(|ui| small_label(ui, e.message.as_str()));
        row.response().context_menu(|ui| copy_item(ui, &[e.time.as_str(), e.kind.label(), e.message.as_str()]));
    });
}

fn validation(app: &mut SusiApp, ui: &mut Ui) {
    if app.issues.is_empty() {
        ui.label(t("No validation results. Validation › Validate starts a validation."));
        return;
    }
    let mut clicked: Option<(RowRef, String)> = None;
    let mut action = None;
    let cols = [col(t("Type"), 70.0), col(t("Check"), 220.0), col(t("Language"), 70.0), col(t("Context"), 260.0), col(t("Message"), 300.0)];
    app.list_offset = list::show(ui, "issues", &cols, app.issues.len(), false, |row| {
        let index = row.index();
        let is = &app.issues[index];
        row.set_selected(app.selected.as_ref() == Some(&is.row) && app.lang.as_deref() == Some(is.lang.as_str()));
        let severity = match is.severity {
            Severity::Error => t("Error"),
            Severity::Warning => t("Warning"),
        };
        let context = format!("{}: {}", is.source, is.context);
        row.col(|ui| {
            let color = match is.severity {
                Severity::Error => ui.visuals().error_fg_color,
                Severity::Warning => ui.visuals().warn_fg_color,
            };
            small_label(ui, RichText::new(severity).color(color));
        });
        row.col(|ui| small_label(ui, is.kind.label()));
        row.col(|ui| small_label(ui, is.lang.as_str()));
        row.col(|ui| small_label(ui, context.as_str()));
        row.col(|ui| small_label(ui, is.message.as_str()));
        let resp = row.response();
        if resp.clicked() {
            clicked = Some((is.row.clone(), is.lang.clone()));
        }
        resp.context_menu(|ui| {
            copy_item(ui, &[severity, is.kind.label(), is.lang.as_str(), context.as_str(), is.message.as_str()]);
            ui.separator();
            let mut item = |ui: &mut Ui, text: &str, a: Action| {
                if ui.button(text).clicked() {
                    action = Some(a);
                    ui.close();
                }
            };
            item(ui, t("Exclude"), Action::ExcludeIssue(index));
            ui.separator();
            item(ui, t("Excluded original validations…"), Action::ExcludedValidations(ValidationScope::Original));
            item(ui, t("Excluded translation validations…"), Action::ExcludedValidations(ValidationScope::Translation));
        });
    });
    if let Some(a) = action {
        app.actions.push(a);
    }
    if let Some((r, l)) = clicked {
        // Issues of the original carry the original language, which may be no project language.
        let is_lang = app.project.as_ref().is_some_and(|p| p.has_language(&l));
        app.select(r);
        if is_lang {
            app.lang = Some(l);
        }
    }
}

/// Clickable list of rows (search results, comments).
fn row_list(app: &mut SusiApp, ui: &mut Ui, id: &str, rows: &[RowRef], third: &str, third_text: impl Fn(&susi_core::Row) -> String) -> Option<RowRef> {
    let p = app.project.as_ref()?;
    let mut clicked = None;
    let cols = [col(t("Context"), 260.0), col(t("Original"), 320.0), col(third, 300.0)];
    app.list_offset = list::show(ui, id, &cols, rows.len(), false, |row| {
        let r = &rows[row.index()];
        let Some(data) = p.row(r) else {
            return;
        };
        row.set_selected(app.selected.as_ref() == Some(r));
        row.col(|ui| small_label(ui, p.context(r)));
        row.col(|ui| small_label(ui, data.original().replace('\n', " ¶ ")));
        row.col(|ui| small_label(ui, third_text(data).replace('\n', " ¶ ")));
        if row.response().clicked() {
            clicked = Some(r.clone());
        }
    });
    clicked
}

fn search(app: &mut SusiApp, ui: &mut Ui) {
    let mut run = false;
    ui.horizontal(|ui| {
        ui.label(t("Find what:"));
        let resp = ui.add(egui::TextEdit::singleline(&mut app.search.text).desired_width(260.0));
        if app.search.focus {
            resp.request_focus();
            app.search.focus = false;
        }
        run |= resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        egui::ComboBox::from_id_salt("search-in").selected_text(search_in_label(app.search.search_in)).show_ui(ui, |ui| {
            for s in SEARCH_IN {
                ui.selectable_value(&mut app.search.search_in, s, search_in_label(s));
            }
        });
        ui.add(Checkbox::new(&mut app.search.case_sensitive, t("Match case")));
        run |= ui.button(t("Search")).clicked();
        if ui.button(t("Use as filter")).on_hover_text(t("Copy the search text to the filter bar")).clicked() {
            app.filter.text = app.search.text.clone();
            app.filter.search_in = app.search.search_in;
            app.filter.case_sensitive = app.search.case_sensitive;
            app.rows_stale = true;
        }
    });
    if run && let Some(p) = &app.project {
        let f = RowFilter {
            text: app.search.text.clone(),
            search_in: app.search.search_in,
            case_sensitive: app.search.case_sensitive,
            include_excluded: true,
            ..Default::default()
        };
        app.search.results = if app.search.text.is_empty() { Vec::new() } else { f.apply(p) };
        let msg = susi_core::tf!("Search \"{text}\": {hits}", text = app.search.text, hits = trn(app.search.results.len(), "{n} hit", "{n} hits"));
        app.info(msg);
    }
    let lang = app.lang.clone().unwrap_or_default();
    let rows = app.search.results.clone();
    if let Some(r) = row_list(app, ui, "search-results", &rows, t("Translation"), |row| row.text(&lang).unwrap_or("").to_string()) {
        app.select(r);
    }
}

fn statistics(app: &mut SusiApp, ui: &mut Ui) {
    if app.stats.is_none()
        && let Some(p) = &app.project
    {
        app.stats = Some(susi_core::stats::statistics(p, None));
    }
    let Some(s) = &app.stats else {
        ui.label(t("No project open"));
        return;
    };
    ui.label(susi_core::tf!(
        "{rows} rows, {words} words, {chars} characters, {locked} \"Do not translate\"",
        rows = s.rows,
        words = s.words,
        chars = s.characters,
        locked = s.locked
    ));
    ui.horizontal_wrapped(|ui| {
        for (k, v) in &s.row_status {
            ui.label(format!("{k}: {v}"));
            ui.separator();
        }
    });
    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        egui::Grid::new("stats").striped(true).num_columns(9).show(ui, |ui| {
            ui.strong(t("Language"));
            ui.strong(t("Progress"));
            for st in TranslationStatus::ALL {
                ui.label(RichText::new(st.label()).color(status_color(st)).strong());
            }
            ui.strong(t("Open words"));
            ui.end_row();
            for l in &s.languages {
                ui.label(SusiApp::lang_label(&l.lang));
                ui.add(egui::ProgressBar::new((l.percent() / 100.0) as f32).desired_width(140.0).text(format!("{:.1} %", l.percent())));
                for n in l.status {
                    ui.label(n.to_string());
                }
                ui.label(l.words[0].to_string());
                ui.end_row();
            }
        });
    });
}

fn comments(app: &mut SusiApp, ui: &mut Ui) {
    let lang = app.lang.clone().unwrap_or_default();
    let rows: Vec<RowRef> = match &app.project {
        Some(p) => app
            .rows
            .iter()
            .filter(|r| p.row(r).is_some_and(|row| !row.note().is_empty() || row.translation(&lang).is_some_and(|t| !t.comment().is_empty())))
            .cloned()
            .collect(),
        None => Vec::new(),
    };
    if rows.is_empty() {
        ui.label(t("No comments in the current view."));
        return;
    }
    let text = |row: &susi_core::Row| {
        let tc = row.translation(&lang).map(|t| t.comment()).unwrap_or("");
        match (row.note().is_empty(), tc.is_empty()) {
            (false, false) => format!("{} | {lang}: {tc}", row.note()),
            (false, true) => row.note().to_string(),
            _ => format!("{lang}: {tc}"),
        }
    };
    if let Some(r) = row_list(app, ui, "comments", &rows, t("Comment"), text) {
        app.select(r);
    }
}

/// Editor buffers, reloaded from the project every frame and written back on change.
struct EditorBuf {
    row: RowRef,
    lang: String,
    original: String,
    text: String,
    note: String,
    comment: String,
    has_translation: bool,
    locked: bool,
    max_chars: usize,
}

fn editor_buf(app: &SusiApp) -> Option<EditorBuf> {
    let row = app.selected.clone()?;
    let lang = app.lang.clone()?;
    let r = app.project.as_ref()?.row(&row)?;
    let t = r.translation(&lang);
    Some(EditorBuf {
        original: r.original().to_string(),
        text: t.map(|t| t.text.clone()).unwrap_or_default(),
        note: r.note().to_string(),
        comment: t.map(|t| t.comment().to_string()).unwrap_or_default(),
        has_translation: t.is_some(),
        locked: r.locked(),
        max_chars: r.max_chars(),
        row,
        lang,
    })
}

/// Room left below the editor for rounding, so that the tab does not scroll.
const ROUNDING: f32 = 2.0;

/// Height of each of the two text fields of an editor column, so that a column fills `height`
/// (the visible height of the tab) together with its two headings (`line` high, `gap` apart) and,
/// with `counter`, the character counter below. The two fields share the height equally; each
/// keeps at least one line of text.
fn field_height(height: f32, line: f32, gap: f32, counter: bool) -> f32 {
    let (lines, gaps) = if counter { (3.0, 4.0) } else { (2.0, 3.0) };
    let free = height - lines * line - gaps * gap - ROUNDING;
    (free / 2.0).floor().max(line + 8.0)
}

/// A vertical scroll area `name` of the editor in `ui`, `height` high; `top` (another cell) starts
/// it at the top, without the scrolling still under way for the cell before (wheel, animation).
fn editor_scroll(ui: &Ui, name: &str, height: f32, top: bool) -> egui::ScrollArea {
    if top {
        // The id the scroll area derives from its salt `name`.
        let id = ui.make_persistent_id(egui::IdSalt::new(name));
        ui.data_mut(|d| d.remove::<egui::scroll_area::State>(id));
    }
    egui::ScrollArea::vertical().id_salt(name).max_height(height).min_scrolled_height(height).auto_shrink(false)
}

/// A multi-line text field `name` of the editor, `height` high: a longer text scrolls inside it.
/// The field keeps its id from cell to cell, and so the keyboard focus when the next row is
/// selected.
fn editor_field(ui: &mut Ui, name: &str, height: f32, top: bool, enabled: bool, edit: egui::TextEdit<'_>) -> egui::Response {
    let edit = edit.id(egui::Id::unique(("editor", name))).desired_rows(1).desired_width(f32::INFINITY).min_size(egui::vec2(0.0, height));
    editor_scroll(ui, name, height, top).show(ui, |ui| ui.add_enabled(enabled, edit)).inner
}

/// Whether the editor shows another cell than in the last frame.
fn other_cell(ui: &Ui, cell: &(RowRef, String)) -> bool {
    let id = egui::Id::unique("editor_cell");
    ui.data_mut(|d| {
        let other = d.get_temp::<(RowRef, String)>(id).as_ref() != Some(cell);
        if other {
            d.insert_temp(id, cell.clone());
        }
        other
    })
}

/// The editor of the current cell, `height` high (the visible height of the tab): original and
/// translation, row and translation comment, each pair sharing the height; right the status,
/// properties and suggestions, which scroll on their own.
pub(crate) fn editor(app: &mut SusiApp, ui: &mut Ui, height: f32) {
    let Some(mut b) = editor_buf(app) else {
        ui.label(t("No row or language selected."));
        return;
    };
    if app.project.as_ref().and_then(|p| p.row(&b.row)).is_some_and(susi_core::Row::is_data) {
        crate::data_ui::editor(app, ui, &b.row, &b.lang);
        return;
    }
    let mut changed_text = false;
    let mut changed_note = false;
    let mut changed_comment = false;
    let mut take: Option<String> = None;
    let suggestions = suggestions(app, &b);
    let field = field_height(height, ui.text_style_height(&egui::TextStyle::Body), ui.spacing().item_spacing.y, b.max_chars > 0);
    let top = other_cell(ui, &(b.row.clone(), b.lang.clone()));
    ui.columns(3, |cols| {
        cols[0].label(
            RichText::new(susi_core::tf!("Original [{lang}]", lang = app.project.as_ref().map(|p| p.original_lang(&b.row).to_string()).unwrap_or_default()))
                .strong(),
        );
        let mut orig = b.original.clone();
        editor_field(&mut cols[0], "original", field, top, true, egui::TextEdit::multiline(&mut orig).interactive(false));
        cols[0].label(RichText::new(susi_core::tf!("Translation – {lang}", lang = SusiApp::lang_label(&b.lang))).strong());
        changed_text = editor_field(&mut cols[0], "translation", field, top, !b.locked, egui::TextEdit::multiline(&mut b.text)).changed();
        if b.max_chars > 0 {
            let n = b.text.chars().count();
            let color = if n > b.max_chars { cols[0].visuals().error_fg_color } else { cols[0].visuals().weak_text_color() };
            cols[0].label(RichText::new(susi_core::tf!("{n} / {max} characters", n = n, max = b.max_chars)).color(color));
        }
        cols[1].label(RichText::new(t("Row comment")).strong());
        changed_note = editor_field(&mut cols[1], "note", field, top, true, egui::TextEdit::multiline(&mut b.note)).changed();
        cols[1].label(RichText::new(t("Translation comment")).strong());
        changed_comment = editor_field(&mut cols[1], "comment", field, top, b.has_translation, egui::TextEdit::multiline(&mut b.comment)).changed();
        editor_scroll(&cols[2], "side", height - ROUNDING, top).show(&mut cols[2], |ui| editor_side(app, ui, &b, &suggestions, &mut take));
    });
    if changed_text {
        app.cell_edit = None;
        app.write_translation(&b.row, &b.lang, &b.text);
    }
    if let Some(t) = take {
        app.cell_edit = None;
        app.write_translation(&b.row, &b.lang, &t);
    }
    if changed_note && let Some(r) = app.project.as_mut().and_then(|p| p.row_mut(&b.row)) {
        r.set_note(&b.note);
        app.touched();
    }
    if changed_comment && let Some(t) = app.project.as_mut().and_then(|p| p.row_mut(&b.row)).and_then(|r| r.translation_mut(&b.lang)) {
        t.set_comment(&b.comment);
        app.touched();
    }
}

fn editor_side(app: &mut SusiApp, ui: &mut Ui, b: &EditorBuf, suggestions: &[TmMatch], take: &mut Option<String>) {
    ui.horizontal(|ui| {
        for (icon, hint, n) in crate::grid::nav_buttons() {
            if icons::button(ui, icon, egui::Vec2::ZERO, hint).clicked() {
                app.actions.push(Action::Nav(n));
            }
        }
    });
    let current = app.project.as_ref().and_then(|p| p.row(&b.row)).map(|r| r.tstatus(&b.lang));
    ui.horizontal_wrapped(|ui| {
        for s in TranslationStatus::ALL {
            let on = current == Some(s);
            let swatch = icons::colored_atom(Icon::Swatch, icons::SMALL, status_color(s));
            if ui.selectable_label(on, (swatch, RichText::new(s.label()).color(status_color(s)))).clicked() {
                app.actions.push(Action::SetCellStatus(s));
            }
        }
    });
    if let Some(p) = &app.project
        && let Some(r) = p.row(&b.row)
    {
        egui::Grid::new("props").num_columns(2).show(ui, |ui| {
            ui.label(t("Row status:"));
            ui.label(r.status().label());
            ui.end_row();
            ui.label(t("Context:"));
            ui.label(p.context(&b.row));
            ui.end_row();
            ui.label(t("Source:"));
            ui.label(p.sources.get(b.row.source).map(|s| s.name()).unwrap_or(""));
            ui.end_row();
            ui.label(t("State:"));
            ui.label(if r.locked() {
                t("Do not translate")
            } else if r.excluded() {
                t("Excluded")
            } else {
                t("Translatable")
            });
            ui.end_row();
        });
    }
    if !suggestions.is_empty() {
        ui.separator();
        ui.label(RichText::new(t("Translation memory")).strong());
        for m in suggestions {
            ui.horizontal(|ui| {
                if ui.small_button(t("Apply")).clicked() {
                    *take = Some(m.text.clone());
                }
                ui.label(format!("{} % – {}", m.score, m.text.replace('\n', " ¶ ")));
            });
        }
    }
    if !b.locked {
        crate::deepl_ui::suggestion(app, ui, &b.row, &b.lang, &b.original, take);
    }
}

/// TM suggestions for the edited cell (cached per row, language and original text).
fn suggestions(app: &mut SusiApp, b: &EditorBuf) -> Vec<TmMatch> {
    let key = (b.row.clone(), b.lang.clone(), b.original.clone());
    if let Some((k, v)) = &app.suggestions
        && *k == key
    {
        return v.clone();
    }
    let src_lang = app.project.as_ref().map(|p| p.original_lang(&b.row).to_string()).unwrap_or_default();
    let min = app.settings.fuzzy_threshold;
    let v = match app.ensure_tm() {
        Some(tm) => tm.fuzzy(&src_lang, &b.original, &b.lang, min, 5),
        None => Vec::new(),
    };
    app.suggestions = Some((key, v.clone()));
    v
}

#[cfg(test)]
mod tests {
    use super::field_height;

    #[test]
    fn text_fields_share_the_height_of_the_tab() {
        let (line, gap) = (16.0, 4.0);
        // Two fields, two headings and three gaps fill the height (with 2 px to spare).
        let h = field_height(300.0, line, gap, false);
        assert!(2.0 * h + 2.0 * line + 3.0 * gap <= 300.0 - 2.0 && 2.0 * h + 2.0 * line + 3.0 * gap > 300.0 - 4.0, "{h}");
        assert!(field_height(600.0, line, gap, false) > h + 140.0, "proportional to the panel");
        assert!(field_height(300.0, line, gap, true) < h, "room for the character counter");
        assert_eq!(field_height(50.0, line, gap, false), line + 8.0, "at least one line");
    }
}
