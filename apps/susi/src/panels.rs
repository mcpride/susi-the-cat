//! Window layout: menu bar and toolbar (with the cat, see `mascot`), the dock (see `dock`) with project tree and filter bar, and status bar.

use std::ops::Range;

use egui::{Color32, RichText};
use elegance::{Accent, Badge, BadgeTone, Button, Callout, CalloutTone, Checkbox};
use susi_core::filter::SearchIn;
use susi_core::i18n::{Lang, t};
use susi_core::model::{Item, Node, NodeRef, Project};
use susi_core::sds::Scope as ValidationScope;
use susi_core::status::{RowStatus, TranslationStatus};

use crate::actions::{Action, Scope};
use crate::app::{BottomTab, Nav, SusiApp};
use crate::data_ui::DataCmd;
use crate::dock::Pane;
use crate::icons::{self, Icon};
use crate::shots::ShotCmd;

pub fn status_color(s: TranslationStatus) -> Color32 {
    let [r, g, b] = s.color();
    Color32::from_rgb(r, g, b)
}

pub fn search_in_label(s: SearchIn) -> &'static str {
    match s {
        SearchIn::All => t("All columns"),
        SearchIn::Original => t("Original"),
        SearchIn::Translation => t("Translation"),
        SearchIn::Id => t("Context"),
        SearchIn::Comment => t("Comment"),
    }
}

pub const SEARCH_IN: [SearchIn; 5] = [SearchIn::All, SearchIn::Original, SearchIn::Translation, SearchIn::Id, SearchIn::Comment];

pub fn show(app: &mut SusiApp, ui: &mut egui::Ui) {
    egui::Panel::top("header").show(ui, |ui| header(app, ui));
    egui::Panel::bottom("statusbar").show(ui, |ui| status_bar(app, ui));
    // Project tree, sheet, filter bar and output area are panes of the dock.
    let frame = egui::Frame::central_panel(ui.style()).inner_margin(egui::Margin::same(4));
    egui::CentralPanel::default().frame(frame).show(ui, |ui| crate::dock::show(app, ui));
}

/// Menu bar and toolbar, separated by a line, and right of them the cat: square, as high as the
/// menu bar and the first row of the toolbar. Groups of the toolbar that do not fit beside the cat
/// go to further rows below, which have the width of the window.
fn header(app: &mut SusiApp, ui: &mut egui::Ui) {
    let full = ui.available_rect_before_wrap();
    // The side length of the cat is the height of the bars beside it: known from the last frame.
    let bars_rect = full.with_max_x(full.right() - app.mascot.side(ui) - ui.spacing().item_spacing.x);
    let mut bars = ui.new_child(egui::UiBuilder::new().max_rect(bars_rect).layout(egui::Layout::top_down(egui::Align::Min)));
    // A group wider than the first row is cut off instead of running under the cat. Only at the
    // side: the panel's margin below the toolbar takes the outline of a hovered or pressed control.
    bars.shrink_clip_rect(egui::Rect::from_x_y_ranges(bars_rect.x_range(), ui.clip_rect().y_range()));
    // As before as two panels: 2 points margin above and below the line.
    bars.spacing_mut().item_spacing.y = 0.0;
    menu_bar(app, &mut bars);
    bars.add(egui::Separator::default().spacing(5.0));

    let groups = tool_groups(app);
    let spacing = ui.spacing().item_spacing;
    let rows = app.toolbar.rows(&groups, spacing.x, bars_rect.width(), full.width());
    // Every row is as high as the highest one of the last frame: the cat beside the first row
    // keeps its size, whatever groups that row has.
    let row_height = std::mem::take(&mut app.toolbar.row_height);
    let mut acts = Vec::new();
    toolbar_row(app, &mut bars, &mut acts, &groups[rows[0].clone()], row_height);
    let side = bars.min_rect().height();
    let mut bottom = full.top() + side;
    if rows.len() > 1 {
        let below = full.with_min_y(bottom + spacing.y);
        let mut more = ui.new_child(egui::UiBuilder::new().id_salt("toolbar-rows").max_rect(below).layout(egui::Layout::top_down(egui::Align::Min)));
        for row in &rows[1..] {
            toolbar_row(app, &mut more, &mut acts, &groups[row.clone()], row_height);
        }
        bottom = more.min_rect().bottom();
    }
    if app.toolbar.rows(&groups, spacing.x, bars_rect.width(), full.width()) != rows || app.toolbar.row_height != row_height {
        // The rows follow what the last frame measured (nothing in the first one): the groups
        // have changed since, for example with the language of the user interface.
        ui.ctx().request_repaint();
    }
    app.actions.extend(acts);

    ui.advance_cursor_after_rect(full.with_max_y(bottom));
    let cat = egui::Rect::from_min_size(egui::pos2(full.right() - side, full.top()), egui::Vec2::splat(side));
    crate::mascot::show(app, ui, cat);
}

/// Menu entry that queues `a` and closes the menu.
fn cmd(ui: &mut egui::Ui, acts: &mut Vec<Action>, text: &str, a: Action) {
    if ui.button(text).clicked() {
        acts.push(a);
        ui.close();
    }
}

fn cmd_key(ui: &mut egui::Ui, acts: &mut Vec<Action>, text: &str, key: &str, a: Action) {
    if ui.add(egui::Button::new(text).shortcut_text(key)).clicked() {
        acts.push(a);
        ui.close();
    }
}

fn menu_bar(app: &mut SusiApp, ui: &mut egui::Ui) {
    let mut acts = Vec::new();
    egui::MenuBar::new().ui(ui, |ui| {
        file_menu(app, ui, &mut acts);
        ui.menu_button(t("Edit"), |ui| {
            let langs = app.project.as_ref().map(Project::language_ids).unwrap_or_default();
            copy_from_menu(ui, &mut acts, &langs, app.lang.as_deref(), Action::CopyIntoCell);
            let clear = if app.multi_selection() { t("Clear translations…") } else { t("Clear translation") };
            cmd(ui, &mut acts, clear, Action::ClearTranslation);
            cmd_key(ui, &mut acts, t("Edit cell"), "F2", Action::EditCell);
            ui.separator();
            cmd(ui, &mut acts, t("Row properties / comment…"), Action::RowProperties);
        });
        ui.menu_button(t("Search"), |ui| {
            cmd_key(ui, &mut acts, t("Find…"), "Ctrl+F", Action::Find);
            cmd(ui, &mut acts, t("Reset filter"), Action::ResetFilter);
        });
        view_menu(app, ui);
        project_menu(ui, &mut acts);
        ui.menu_button(t("Validation"), |ui| {
            cmd(ui, &mut acts, t("Validate"), Action::Validate { missing: false });
            cmd(ui, &mut acts, t("Validate (including missing translations)"), Action::Validate { missing: true });
            cmd(ui, &mut acts, t("Clear validation results"), Action::ClearIssues);
            ui.separator();
            cmd(ui, &mut acts, t("Excluded original validations…"), Action::ExcludedValidations(ValidationScope::Original));
            cmd(ui, &mut acts, t("Excluded translation validations…"), Action::ExcludedValidations(ValidationScope::Translation));
        });
        column_menu(app, ui, &mut acts);
        row_menu(app, ui, &mut acts);
        ui.menu_button(t("Translation"), |ui| {
            cmd(ui, &mut acts, t("Translate with translation memory…"), Action::TmTranslate);
            cmd(ui, &mut acts, t("Translate with DeepL…"), Action::DeeplTranslate);
            cmd(ui, &mut acts, t("Translate with chat assistant…"), Action::ChatTranslate);
            cmd(ui, &mut acts, t("Save to translation memory"), Action::SaveToTm);
            cmd(ui, &mut acts, t("Translate duplicate strings"), Action::TranslateDuplicates);
            ui.separator();
            cmd(ui, &mut acts, t("Create pseudo translation…"), Action::FillPseudo);
            cmd(ui, &mut acts, t("Remove pseudo translations"), Action::RemovePseudo);
        });
        crate::workflow_ui::menu(app, ui, &mut acts);
        ui.menu_button(t("Tools"), |ui| {
            cmd(ui, &mut acts, t("Options…"), Action::Settings);
            ui.menu_button(t("User interface language"), |ui| ui_language_items(app, ui));
        });
        ui.menu_button(t("Help"), |ui| {
            if ui.button(t("User guide")).on_hover_text(t("F1 opens the help for the part of the window under the mouse pointer")).clicked() {
                acts.push(Action::UserGuide);
                ui.close();
            }
            ui.separator();
            cmd(ui, &mut acts, t("About Susi…"), Action::About);
        });
    });
    app.actions.extend(acts);
}

/// Radio entries for the user interface language ("auto" and every supported language by its native name).
pub fn ui_language_items(app: &mut SusiApp, ui: &mut egui::Ui) {
    if ui.radio(app.settings.ui_language == "auto", t("Automatic (system language)")).clicked() {
        app.set_ui_language("auto");
        ui.close();
    }
    for l in Lang::all() {
        if ui.radio(app.settings.ui_language == l.code(), l.name()).clicked() {
            app.set_ui_language(l.code());
            ui.close();
        }
    }
}

fn file_menu(app: &SusiApp, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
    ui.menu_button(t("File"), |ui| {
        cmd_key(ui, acts, t("New project…"), "Ctrl+N", Action::New);
        cmd_key(ui, acts, t("Open…"), "Ctrl+O", Action::Open);
        ui.menu_button(t("Recent projects"), |ui| {
            if app.settings.recent.is_empty() {
                ui.label(t("(none)"));
            }
            for p in &app.settings.recent {
                cmd(ui, acts, &p.display().to_string(), Action::OpenRecent(p.clone()));
            }
        });
        ui.separator();
        cmd_key(ui, acts, t("Save"), "Ctrl+S", Action::Save);
        cmd(ui, acts, t("Save as…"), Action::SaveAs);
        ui.separator();
        cmd(ui, acts, t("Export (Excel, CSV, XLIFF, TMX)…"), Action::Export);
        cmd(ui, acts, t("Import…"), Action::Import);
        ui.separator();
        cmd(ui, acts, t("Exit"), Action::Exit);
    });
}

/// Menu entry that shows or closes a pane of the dock.
fn pane_item(app: &mut SusiApp, ui: &mut egui::Ui, pane: Pane, label: &str) {
    let mut open = app.dock.contains(&pane);
    if ui.add(Checkbox::new(&mut open, label)).changed() {
        if open {
            crate::dock::reveal(&mut app.dock, pane);
        } else {
            app.dock.remove_tab(&pane);
        }
    }
}

fn view_menu(app: &mut SusiApp, ui: &mut egui::Ui) {
    ui.menu_button(t("View"), |ui| {
        if ui.radio(app.all_langs, t("All languages")).clicked() {
            app.all_langs = true;
            app.rows_stale = true;
        }
        if ui.radio(!app.all_langs, t("Single language")).clicked() {
            app.all_langs = false;
            app.rows_stale = true;
        }
        ui.menu_button(t("Additional languages"), |ui| extra_language_items(app, ui));
        ui.separator();
        pane_item(app, ui, Pane::Tree, t("Project tree"));
        pane_item(app, ui, Pane::Filter, t("Filter bar"));
        ui.menu_button(t("Output area"), |ui| {
            for tab in BottomTab::ALL {
                pane_item(app, ui, Pane::Bottom(tab), tab.label());
            }
        });
        if ui.button(t("Reset panel layout")).clicked() {
            app.dock = crate::dock::default_layout();
            ui.close();
        }
        ui.separator();
        let mut changed = ui.add(Checkbox::new(&mut app.settings.show_id_column, t("\"Context\" column"))).changed();
        changed |= ui.add(Checkbox::new(&mut app.settings.show_comment_column, t("\"Row comment\" column"))).changed();
        changed |= ui.add(Checkbox::new(&mut app.settings.show_date_column, t("\"Translated on\" column"))).changed();
        if ui.add(Checkbox::new(&mut app.settings.dark_mode, t("Dark theme"))).changed() {
            app.apply_theme(ui.ctx());
            changed = true;
        }
        if changed {
            let _ = app.settings.save();
        }
        current_language_items(app, ui);
    });
}

/// Radio entries selecting the current language, after a separator (end of the menu "View").
fn current_language_items(app: &mut SusiApp, ui: &mut egui::Ui) {
    let ids = app.project.as_ref().map(Project::language_ids).unwrap_or_default();
    if ids.is_empty() {
        return;
    }
    ui.separator();
    for id in ids {
        if ui.radio(app.lang.as_deref() == Some(id.as_str()), SusiApp::lang_label(&id)).clicked() {
            app.lang = Some(id);
            app.rows_stale = true;
            ui.close();
        }
    }
}

/// Checkboxes for the languages shown in the single-language view in addition to the selected one.
fn extra_language_items(app: &mut SusiApp, ui: &mut egui::Ui) {
    let ids = app.project.as_ref().map(Project::language_ids).unwrap_or_default();
    if ids.is_empty() {
        ui.label(t("(none)"));
    }
    for id in ids {
        let mut on = app.settings.extra_langs.contains(&id);
        if ui.add(Checkbox::new(&mut on, SusiApp::lang_label(&id))).on_hover_text(t("Also shown in the single-language view")).changed() {
            app.toggle_extra_lang(&id);
        }
    }
}

fn project_menu(ui: &mut egui::Ui, acts: &mut Vec<Action>) {
    ui.menu_button(t("Project"), |ui| {
        cmd(ui, acts, t("Add source…"), Action::AddSource);
        cmd_key(ui, acts, t("Scan for changes"), "F5", Action::Scan);
        cmd_key(ui, acts, t("Build"), "F9", Action::Build);
        ui.separator();
        cmd(ui, acts, t("Languages…"), Action::Languages);
        cmd(ui, acts, t("Remove unused rows"), Action::RemoveUnused);
        cmd(ui, acts, t("Clear new status (all rows)"), Action::ClearNewIn(Scope::All));
        ui.separator();
        cmd(ui, acts, t("Screenshots…"), Action::Screenshot(ShotCmd::Manager));
        cmd(ui, acts, t("Import screenshot manifest…"), Action::Screenshot(ShotCmd::ImportManifest));
        ui.separator();
        cmd(ui, acts, t("Statistics"), Action::Statistics);
        cmd(ui, acts, t("Save report…"), Action::Report);
    });
}

fn column_menu(app: &SusiApp, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
    ui.menu_button(t("Column"), |ui| {
        let langs = app.project.as_ref().map(Project::language_ids).unwrap_or_default();
        column_items(ui, acts, &langs, app.lang.as_deref());
    });
}

/// Commands for the visible rows of the language column `lang` (`None`: the current language), named
/// and ordered like the row commands; menu "Column" and the context menu of a column header.
/// `langs` are the project languages.
pub fn column_items(ui: &mut egui::Ui, acts: &mut Vec<Action>, langs: &[String], lang: Option<&str>) {
    let target = lang.map(str::to_string);
    ui.menu_button(t("Status"), |ui| status_buttons(ui, acts, |s| Action::SetStatusIn(Scope::View, target.clone(), s)));
    copy_from_menu(ui, acts, langs, lang, |from| Action::CopyInColumn { from, lang: target.clone() });
    cmd(ui, acts, t("Translate with DeepL…"), Action::DeeplColumn(target.clone()));
    cmd(ui, acts, t("Translate with chat assistant…"), Action::ChatColumn(target.clone()));
    cmd(ui, acts, t("Clear translation"), Action::ClearColumn(target.clone()));
}

/// Submenu "Copy from": the original (`None`) and, after a separator, the project languages other
/// than `target`.
fn copy_from_menu(ui: &mut egui::Ui, acts: &mut Vec<Action>, langs: &[String], target: Option<&str>, action: impl Fn(Option<String>) -> Action) {
    ui.menu_button(t("Copy from"), |ui| {
        cmd(ui, acts, t("Original"), action(None));
        let sources: Vec<&String> = langs.iter().filter(|l| Some(l.as_str()) != target).collect();
        if !sources.is_empty() {
            ui.separator();
        }
        for l in sources {
            cmd(ui, acts, &SusiApp::lang_label(l), action(Some(l.clone())));
        }
    });
}

/// One entry per translation status, with its color.
fn status_buttons(ui: &mut egui::Ui, acts: &mut Vec<Action>, action: impl Fn(TranslationStatus) -> Action) {
    for s in TranslationStatus::ALL {
        let swatch = icons::colored_atom(Icon::Swatch, icons::SMALL, status_color(s));
        if ui.button((swatch, RichText::new(s.label()).color(status_color(s)))).clicked() {
            acts.push(action(s));
            ui.close();
        }
    }
}

pub fn row_menu(app: &SusiApp, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
    ui.menu_button(t("Row"), |ui| {
        let langs = app.project.as_ref().map(Project::language_ids).unwrap_or_default();
        let data_row = app.selected.as_ref().and_then(|r| app.project.as_ref()?.row(r)).is_some_and(susi_core::Row::is_data);
        row_menu_items(ui, acts, &langs, app.lang.as_deref(), RowMenu { data_row, several: app.multi_selection() });
    });
}

/// What the row commands apply to.
#[derive(Clone, Copy)]
pub struct RowMenu {
    /// The current row holds a picture or binary data.
    pub data_row: bool,
    /// Several rows are selected: commands for one row only are left out.
    pub several: bool,
}

/// Row commands (menu "Row" and the grid's context menu) for the cells of `lang` (the current
/// language) in the selected rows; `langs` are the project languages.
pub fn row_menu_items(ui: &mut egui::Ui, acts: &mut Vec<Action>, langs: &[String], lang: Option<&str>, m: RowMenu) {
    ui.menu_button(t("Status"), |ui| status_buttons(ui, acts, Action::SetStatus));
    copy_from_menu(ui, acts, langs, lang, Action::CopyIntoCell);
    if !(m.data_row && !m.several) {
        cmd(ui, acts, t("Translate with DeepL"), Action::DeeplCells);
    }
    cmd(ui, acts, if m.several { t("Clear translations…") } else { t("Clear translation") }, Action::ClearTranslation);
    if m.data_row && !m.several {
        ui.menu_button(t("Picture or binary data"), |ui| {
            cmd(ui, acts, t("Load translation from file…"), Action::Data(DataCmd::Load { link: false }));
            cmd(ui, acts, t("Link translation to file…"), Action::Data(DataCmd::Load { link: true }));
            cmd(ui, acts, t("Remove file link"), Action::Data(DataCmd::Unlink));
            ui.separator();
            cmd(ui, acts, t("Save original as…"), Action::Data(DataCmd::SaveAs { translation: false }));
            cmd(ui, acts, t("Save translation as…"), Action::Data(DataCmd::SaveAs { translation: true }));
        });
    }
    ui.separator();
    cmd(ui, acts, t("Toggle do not translate"), Action::ToggleLocked);
    cmd(ui, acts, t("Toggle mark"), Action::ToggleMarked);
    cmd(ui, acts, t("Toggle excluded"), Action::ToggleExcluded);
    ui.separator();
    ui.menu_button(t("Screenshot"), |ui| {
        cmd(ui, acts, if m.several { t("Add for the selected rows…") } else { t("Add for this row…") }, Action::Screenshot(ShotCmd::Add(None)));
        cmd(ui, acts, t("Add for all rows of the view…"), Action::Screenshot(ShotCmd::Add(Some(Scope::View))));
        cmd(ui, acts, t("Paste from the clipboard"), Action::Screenshot(ShotCmd::Paste));
    });
    ui.separator();
    cmd(ui, acts, t("First row"), Action::Nav(Nav::First));
    cmd(ui, acts, t("Previous row"), Action::Nav(Nav::Prev));
    cmd(ui, acts, t("Next row"), Action::Nav(Nav::Next));
    cmd(ui, acts, t("Last row"), Action::Nav(Nav::Last));
    cmd_key(ui, acts, t("Select all rows"), "Ctrl+A", Action::SelectAll);
    if !m.several {
        ui.separator();
        cmd(ui, acts, t("Properties…"), Action::RowProperties);
    }
}

/// A button of the toolbar: `icon`, with `text` after it if there is one.
fn tool(ui: &mut egui::Ui, acts: &mut Vec<Action>, icon: Icon, text: Option<&str>, hint: &str, a: Action) {
    let clicked = match text {
        Some(text) => ui.add(egui::Button::new((icons::atom(icon, icons::SIZE), text))).on_hover_text(hint).clicked(),
        None => icons::button(ui, icon, egui::Vec2::ZERO, hint).clicked(),
    };
    if clicked {
        acts.push(a);
    }
}

/// A group of the toolbar: its controls stay together in one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolGroup {
    Project,
    Sources,
    Language,
    Tools,
    /// The git workflow, only for configured working copies.
    Workflow,
}

impl ToolGroup {
    const COUNT: usize = 5;
}

/// The groups of the toolbar from left to right.
fn tool_groups(app: &SusiApp) -> Vec<ToolGroup> {
    let mut groups = vec![ToolGroup::Project, ToolGroup::Sources, ToolGroup::Language, ToolGroup::Tools];
    if app.workflow.is_some() {
        groups.push(ToolGroup::Workflow);
    }
    groups
}

/// What the toolbar measured when it was drawn last. In the next frame its groups break into rows
/// by these widths: they are only known once the groups are drawn.
#[derive(Default)]
pub struct ToolbarLayout {
    /// Width of each group in points (0: not drawn yet).
    widths: [f32; ToolGroup::COUNT],
    /// Width of the line between two groups (0: none drawn yet).
    separator: f32,
    /// Height of the highest row, before the rows are made equally high.
    row_height: f32,
}

impl ToolbarLayout {
    /// The rows of `groups`: the first one is `first` points wide, the rows below `other`.
    /// `spacing` lies between two controls.
    fn rows(&self, groups: &[ToolGroup], spacing: f32, first: f32, other: f32) -> Vec<Range<usize>> {
        let widths: Vec<f32> = groups.iter().map(|g| self.widths[*g as usize]).collect();
        break_rows(&widths, self.separator + 2.0 * spacing, first, other)
    }
}

/// Breaks groups of the given widths into rows: a group that does not fit behind the groups of
/// its row starts the next one. `gap` lies between two groups of a row; the first row is `first`
/// wide, the rows below `other`. A group wider than its row has it to itself.
fn break_rows(widths: &[f32], gap: f32, first: f32, other: f32) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    let mut used = 0.0;
    for (i, &width) in widths.iter().enumerate() {
        if i == start {
            used = width;
            continue;
        }
        let available = if rows.is_empty() { first } else { other };
        if used + gap + width > available {
            rows.push(start..i);
            start = i;
            used = width;
        } else {
            used += gap + width;
        }
    }
    rows.push(start..widths.len());
    rows
}

/// Where the tests find the rectangles of the toolbar's rows: of all frames, one after the other.
pub(crate) const TOOLBAR_ROWS: &str = "toolbar-rows";

/// One row of the toolbar: `groups` with a line between them, at least `height` points high.
/// Remembers how wide the groups are and how high the row is by itself.
fn toolbar_row(app: &mut SusiApp, ui: &mut egui::Ui, acts: &mut Vec<Action>, groups: &[ToolGroup], height: f32) {
    let row = ui.horizontal(|ui| {
        for (i, &group) in groups.iter().enumerate() {
            if i > 0 {
                app.toolbar.separator = ui.separator().rect.width();
            }
            let left = ui.cursor().left();
            tool_group(app, ui, acts, group);
            app.toolbar.widths[group as usize] = ui.min_rect().right() - left;
        }
        app.toolbar.row_height = app.toolbar.row_height.max(ui.min_rect().height());
        ui.set_min_height(height);
    });
    if cfg!(test) {
        ui.ctx().data_mut(|data| data.get_temp_mut_or_default::<Vec<egui::Rect>>(egui::Id::unique(TOOLBAR_ROWS)).push(row.response.rect));
    }
}

fn tool_group(app: &mut SusiApp, ui: &mut egui::Ui, acts: &mut Vec<Action>, group: ToolGroup) {
    match group {
        ToolGroup::Project => {
            tool(ui, acts, Icon::NewFile, None, &format!("{} (Ctrl+N)", t("New project")), Action::New);
            tool(ui, acts, Icon::Open, None, &format!("{} (Ctrl+O)", t("Open project")), Action::Open);
            tool(ui, acts, Icon::Save, None, &format!("{} (Ctrl+S)", t("Save")), Action::Save);
        }
        ToolGroup::Sources => {
            tool(ui, acts, Icon::Add, Some(t("Source")), t("Add source"), Action::AddSource);
            tool(ui, acts, Icon::Scan, Some(t("Scan")), &format!("{} (F5)", t("Scan sources")), Action::Scan);
            tool(ui, acts, Icon::Build, Some(t("Build")), &format!("{} (F9)", t("Build localized files")), Action::Build);
        }
        ToolGroup::Language => {
            ui.label(t("Language:"));
            language_combo(app, ui);
            let hint = t("Show all languages side by side or only the selected language");
            if ui.selectable_label(app.all_langs, t("All languages")).on_hover_text(hint).clicked() {
                app.all_langs = !app.all_langs;
                app.rows_stale = true;
            }
        }
        ToolGroup::Tools => {
            tool(ui, acts, Icon::Validate, Some(t("Validate")), t("Validate translations"), Action::Validate { missing: false });
            tool(ui, acts, Icon::Database, Some("TM"), t("Translate with translation memory"), Action::TmTranslate);
            tool(ui, acts, Icon::Machine, Some("DeepL"), t("Translate with DeepL"), Action::DeeplTranslate);
            tool(ui, acts, Icon::Statistics, None, t("Statistics"), Action::Statistics);
        }
        ToolGroup::Workflow => crate::workflow_ui::toolbar(app, ui, acts),
    }
}

fn language_combo(app: &mut SusiApp, ui: &mut egui::Ui) {
    let ids = app.project.as_ref().map(Project::language_ids).unwrap_or_default();
    let text = app.lang.as_deref().map(SusiApp::lang_label).unwrap_or_else(|| "–".into());
    egui::ComboBox::from_id_salt("toolbar-lang").width(190.0).selected_text(text).show_ui(ui, |ui| {
        for id in ids {
            if ui.selectable_label(app.lang.as_deref() == Some(id.as_str()), SusiApp::lang_label(&id)).clicked() {
                app.lang = Some(id);
                app.rows_stale = true;
            }
        }
    });
}

fn status_bar(app: &mut SusiApp, ui: &mut egui::Ui) {
    let mut acts = Vec::new();
    ui.horizontal(|ui| {
        crate::deepl_ui::status_bar(app, ui);
        crate::workflow_ui::status_bar(app, ui, &mut acts);
        let pos = app.selected_index().map(|i| i + 1).unwrap_or(0);
        ui.label(format!("{pos} / {}", app.rows.len()));
        ui.separator();
        if app.filter.is_active() || app.tree.is_some() {
            ui.add(Badge::new(t("Filter active"), BadgeTone::Warning).preserve_case());
            ui.separator();
        }
        if app.dirty {
            ui.label(t("Modified"));
            ui.separator();
        }
        let source = app.selected.as_ref().and_then(|r| app.project.as_ref()?.sources.get(r.source)).map(|s| s.name().to_string());
        if let Some(s) = source {
            ui.label(s);
        } else if let Some(p) = app.path() {
            ui.label(p.display().to_string());
        }
    });
    app.actions.extend(acts);
}

#[derive(Default)]
struct TreeOut {
    clicked: Option<Option<NodeRef>>,
    actions: Vec<Action>,
}

/// The project tree (a pane of the dock).
pub fn tree(app: &mut SusiApp, ui: &mut egui::Ui) {
    let mut out = TreeOut::default();
    egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
        let Some(p) = app.project.as_ref() else {
            ui.label(t("No project open"));
            return;
        };
        let total: usize = p.sources.iter().map(|s| s.row_count()).sum();
        let root = tree_label(ui, app.tree.is_none(), Some(Icon::Folder), format!("{} ({total})", t("All")));
        if root.clicked() {
            out.clicked = Some(None);
        }
        root.context_menu(|ui| {
            cmd(ui, &mut out.actions, t("Add source…"), Action::AddSource);
            cmd(ui, &mut out.actions, t("Scan for changes"), Action::Scan);
            cmd(ui, &mut out.actions, t("Build"), Action::Build);
            ui.separator();
            scope_items(ui, &mut out.actions, &Scope::All);
        });
        for (si, s) in p.sources.iter().enumerate() {
            let node = NodeRef { source: si, path: Vec::new() };
            let label = format!("{} ({})", s.name(), s.row_count());
            tree_node(ui, &node, (Some(Icon::File), label), &s.items, app.tree.as_ref(), &mut out);
        }
    });
    if let Some(sel) = out.clicked {
        app.tree = sel;
        app.rows_stale = true;
    }
    app.actions.extend(out.actions);
}

fn child_nodes(items: &[Item]) -> Vec<(usize, &Node)> {
    items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| match it {
            Item::Node(n) => Some((i, n)),
            _ => None,
        })
        .collect()
}

/// A node of the project tree and the nodes below it; `label`: icon and text.
fn tree_node(ui: &mut egui::Ui, node: &NodeRef, label: (Option<Icon>, String), items: &[Item], selected: Option<&NodeRef>, out: &mut TreeOut) {
    let children = child_nodes(items);
    let is_sel = selected == Some(node);
    let (icon, text) = label;
    if children.is_empty() {
        let r = ui.horizontal(|ui| {
            ui.add_space(ui.spacing().indent);
            tree_label(ui, is_sel, icon, text)
        });
        tree_label_events(&r.inner, node, out);
        return;
    }
    let id = ui.make_persistent_id(("tree", node.source, &node.path));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, node.path.is_empty());
    // As `CollapsingState::show_header`, with the toggle button showing an icon.
    let header = ui.horizontal(|ui| {
        let spacing = ui.spacing().item_spacing;
        ui.spacing_mut().item_spacing.x = 0.0;
        state.show_toggle_button(ui, icons::tree_toggle);
        ui.spacing_mut().item_spacing = spacing;
        let r = tree_label(ui, is_sel, icon, text);
        tree_label_events(&r, node, out);
    });
    state.show_body_indented(&header.response, ui, |ui| {
        for (i, n) in children {
            let mut path = node.path.clone();
            path.push(i);
            let child = NodeRef { source: node.source, path };
            tree_node(ui, &child, (None, n.name().to_string()), &n.items, selected, out);
        }
    });
}

/// The label of a node of the project tree, with `icon` before `text` if there is one.
fn tree_label(ui: &mut egui::Ui, selected: bool, icon: Option<Icon>, text: String) -> egui::Response {
    match icon {
        Some(icon) => ui.selectable_label(selected, (icons::atom(icon, icons::SIZE), text)),
        None => ui.selectable_label(selected, text),
    }
}

fn tree_label_events(r: &egui::Response, node: &NodeRef, out: &mut TreeOut) {
    if r.clicked() {
        out.clicked = Some(Some(node.clone()));
    }
    r.context_menu(|ui| {
        if node.path.is_empty() {
            cmd(ui, &mut out.actions, t("Properties…"), Action::SourceProperties(node.source));
            cmd(ui, &mut out.actions, t("Scan for changes"), Action::ScanSource(node.source));
            cmd(ui, &mut out.actions, t("Build"), Action::BuildSource(node.source));
            ui.separator();
        }
        scope_items(ui, &mut out.actions, &Scope::Node(node.clone()));
        if node.path.is_empty() {
            ui.separator();
            cmd(ui, &mut out.actions, t("Remove source…"), Action::RemoveSource(node.source));
        }
    });
}

/// Context menu entries applying to all rows of a tree node.
fn scope_items(ui: &mut egui::Ui, acts: &mut Vec<Action>, scope: &Scope) {
    ui.menu_button(t("Status (current language)"), |ui| status_buttons(ui, acts, |s| Action::SetStatusIn(scope.clone(), None, s)));
    cmd(ui, acts, t("Do not translate"), Action::SetLockedIn(scope.clone(), true));
    cmd(ui, acts, t("Allow translation"), Action::SetLockedIn(scope.clone(), false));
    cmd(ui, acts, t("Clear new status"), Action::ClearNewIn(scope.clone()));
    cmd(ui, acts, t("Add screenshot to all rows…"), Action::Screenshot(ShotCmd::Add(Some(scope.clone()))));
    ui.separator();
    cmd(ui, acts, t("Statistics"), Action::Statistics);
    cmd(ui, acts, t("Validate"), Action::Validate { missing: false });
}

/// "Date" section of the filter panel; returns whether the filter changed.
fn date_filter(ui: &mut egui::Ui, f: &mut crate::app::FilterState) -> bool {
    use crate::app::DatePeriod;
    use susi_core::filter::DateField;
    let mut changed = false;
    ui.strong(t("Date"));
    egui::ComboBox::from_id_salt("filter-period").selected_text(f.date_period.label()).show_ui(ui, |ui| {
        for p in DatePeriod::ALL {
            changed |= ui.selectable_value(&mut f.date_period, p, p.label()).changed();
        }
    });
    if f.date_period == DatePeriod::Any {
        return changed;
    }
    egui::ComboBox::from_id_salt("filter-datefield").selected_text(f.date_field.label()).show_ui(ui, |ui| {
        for d in DateField::ALL {
            changed |= ui.selectable_value(&mut f.date_field, d, d.label()).changed();
        }
    });
    if f.date_period == DatePeriod::Range {
        let hint = t("Date (YYYY-MM-DD) or 7d");
        for (label, text, end) in [(t("From"), &mut f.date_from, false), (t("To"), &mut f.date_to, true)] {
            ui.horizontal(|ui| {
                ui.label(label);
                let valid = text.trim().is_empty() || susi_core::filter::parse_date(text, end).is_some();
                let mut edit = egui::TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY);
                if !valid {
                    edit = edit.text_color(ui.visuals().error_fg_color);
                }
                changed |= ui.add(edit).on_hover_text(t("e.g. 2026-11-01, 01.11.2026 14:30, today, yesterday, 7d, 12h")).changed();
            });
        }
    }
    changed
}

/// The filter bar (a pane of the dock).
pub fn filter_panel(app: &mut SusiApp, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        let f = &mut app.filter;
        let mut changed = false;
        ui.strong(t("Translation status"));
        for (i, s) in TranslationStatus::ALL.into_iter().enumerate() {
            ui.horizontal(|ui| {
                changed |= ui.add(Checkbox::new(&mut f.statuses[i], "")).changed();
                icons::show(ui, Icon::Swatch, icons::SMALL, status_color(s));
                ui.label(s.label());
            });
        }
        ui.separator();
        ui.strong(t("Row status"));
        for (i, s) in RowStatus::ALL.into_iter().enumerate() {
            changed |= ui.add(Checkbox::new(&mut f.row_statuses[i], s.label())).changed();
        }
        ui.separator();
        changed |= date_filter(ui, f);
        ui.separator();
        ui.strong(t("More"));
        changed |= ui.add(Checkbox::new(&mut f.only_marked, t("Only marked rows"))).changed();
        changed |= ui.add(Checkbox::new(&mut f.only_locked, t("Only \"Do not translate\""))).changed();
        changed |= ui.add(Checkbox::new(&mut f.show_excluded, t("Show excluded"))).changed();
        let shot_label = |v: Option<bool>| match v {
            None => t("Any"),
            Some(true) => t("With screenshot"),
            Some(false) => t("Without screenshot"),
        };
        ui.horizontal(|ui| {
            ui.label(t("Screenshot:"));
            egui::ComboBox::from_id_salt("filter-shot").selected_text(shot_label(f.screenshot)).show_ui(ui, |ui| {
                for v in [None, Some(true), Some(false)] {
                    changed |= ui.selectable_value(&mut f.screenshot, v, shot_label(v)).changed();
                }
            });
        });
        ui.separator();
        ui.strong(t("Text"));
        changed |= ui.add(egui::TextEdit::singleline(&mut f.text).hint_text(t("Filter text")).desired_width(f32::INFINITY)).changed();
        egui::ComboBox::from_id_salt("filter-in").selected_text(search_in_label(f.search_in)).show_ui(ui, |ui| {
            for s in SEARCH_IN {
                changed |= ui.selectable_value(&mut f.search_in, s, search_in_label(s)).changed();
            }
        });
        changed |= ui.add(Checkbox::new(&mut f.case_sensitive, t("Match case"))).changed();
        ui.separator();
        if f.is_active() {
            // The button below the callout: beside it, the narrow panel leaves the title no room.
            Callout::new(CalloutTone::Warning).title(t("Special filters on!")).multiline().show(ui, |_| {});
            if ui.add(Button::new(t("Reset filter")).outline().accent(Accent::Amber)).clicked() {
                *f = crate::app::FilterState::default();
                changed = true;
            }
        }
        if changed {
            app.rows_stale = true;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::break_rows;

    /// Five groups, 20 points apart: 1200 points in one row.
    const WIDTHS: [f32; 5] = [90.0, 220.0, 360.0, 250.0, 200.0];

    /// The number of groups in each row, for groups 20 points apart. Every group is in one row, in its order.
    fn rows(widths: &[f32], first: f32, other: f32) -> Vec<usize> {
        let rows = break_rows(widths, 20.0, first, other);
        assert_eq!((rows[0].start, rows[rows.len() - 1].end), (0, widths.len()), "{rows:?}");
        assert!(rows.windows(2).all(|r| r[0].end == r[1].start), "{rows:?}");
        rows.iter().map(|r| r.len()).collect()
    }

    #[test]
    fn groups_that_do_not_fit_start_the_next_row() {
        assert_eq!(rows(&WIDTHS, 1200.0, 1200.0), [5]);
        assert_eq!(rows(&WIDTHS, 1199.0, 1199.0), [4, 1]);
        assert_eq!(rows(&WIDTHS, 600.0, 600.0), [2, 1, 2]);
    }

    #[test]
    fn rows_below_the_first_have_their_own_width() {
        assert_eq!(rows(&WIDTHS, 600.0, 1000.0), [2, 3]);
        assert_eq!(rows(&WIDTHS, 700.0, 760.0), [2, 2, 1]);
    }

    #[test]
    fn a_group_wider_than_its_row_has_it_to_itself() {
        assert_eq!(rows(&WIDTHS, 50.0, 100.0), [1, 1, 1, 1, 1]);
        assert_eq!(rows(&[400.0, 50.0, 50.0], 100.0, 200.0), [1, 2]);
    }

    /// Before the first frame no group is measured: they are drawn in one row.
    #[test]
    fn groups_without_a_width_stay_in_one_row() {
        assert_eq!(rows(&[0.0; 4], 300.0, 300.0), [4]);
        assert_eq!(rows(&[], 300.0, 300.0), [0]);
    }
}
