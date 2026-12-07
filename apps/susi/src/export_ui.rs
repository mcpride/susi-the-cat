//! The export dialog: its options and, for tables (Excel, CSV, text), the order of the columns.

use std::path::PathBuf;

use elegance::{Checkbox, SortableItem, SortableList, TabBar, Theme};
use susi_core::exchange::{self, Column, ExchangeFormat, ExportOptions, ScreenshotExport};
use susi_core::i18n::{Lang, t};
use susi_core::model::Project;
use susi_core::settings::Settings;

use crate::app::SusiApp;
use crate::dialogs::{DIALOG_WIDTH, ok_cancel, secondary};

/// Tabs of the export dialog (tables only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportTab {
    #[default]
    Options,
    Columns,
}

pub struct ExportDialog {
    pub path: PathBuf,
    pub langs: Vec<(String, bool)>,
    pub only_view: bool,
    pub original_column: bool,
    pub status_columns: bool,
    /// A translation comment column for every language.
    pub comment_columns: bool,
    pub row_status_column: bool,
    pub row_comment_column: bool,
    pub max_chars_column: bool,
    pub include_locked: bool,
    /// UI language of headers and status values (tables only): `None` = user interface language.
    pub label_lang: Option<Lang>,
    /// Screenshots of the exported rows.
    pub screenshots: ScreenshotExport,
    /// Order of the columns of a table, as [`ExportOptions::column_order`] takes it: empty = the
    /// default order. Changed with [`Self::set_column_order`]. It may list columns that are not
    /// exported with the current options: they keep their place for when they are.
    pub column_order: Vec<Column>,
    pub tab: ExportTab,
}

impl ExportDialog {
    /// The dialog for `path` and the languages `langs`: the default options, and the label
    /// language, screenshot mode and column order as remembered in the settings (English labels
    /// and the default order unless chosen otherwise).
    pub fn new(path: PathBuf, langs: Vec<String>, settings: &Settings) -> Self {
        let d = ExportOptions::default();
        Self {
            path,
            langs: langs.into_iter().map(|l| (l, true)).collect(),
            only_view: false,
            original_column: d.original_column,
            status_columns: d.status_columns,
            comment_columns: d.comment_columns,
            row_status_column: d.row_status_column,
            row_comment_column: d.row_comment_column,
            max_chars_column: d.max_chars_column,
            include_locked: d.include_locked,
            label_lang: settings.export_label_lang(),
            screenshots: ScreenshotExport::from_keyword(&settings.export_screenshots).unwrap_or_default(),
            column_order: settings.export_column_order(),
            tab: ExportTab::Options,
        }
    }

    /// Whether the export writes a table (Excel, CSV, text): only a table has column headers to
    /// label and columns to arrange. XLIFF and TMX have neither.
    fn is_table(&self) -> bool {
        matches!(ExchangeFormat::from_path(&self.path), Some(ExchangeFormat::Excel | ExchangeFormat::Csv | ExchangeFormat::Text))
    }

    fn has_language(&self) -> bool {
        self.langs.iter().any(|(_, on)| *on)
    }

    /// The options of the export, for all rows of the project.
    pub fn options(&self) -> ExportOptions {
        ExportOptions {
            langs: self.langs.iter().filter(|(_, on)| *on).map(|(l, _)| l.clone()).collect(),
            original_column: self.original_column,
            status_columns: self.status_columns,
            comment_columns: self.comment_columns,
            row_status_column: self.row_status_column,
            row_comment_column: self.row_comment_column,
            max_chars_column: self.max_chars_column,
            column_order: self.column_order.clone(),
            include_locked: self.include_locked,
            label_lang: self.label_lang,
            screenshots: self.screenshots,
            ..Default::default()
        }
    }

    /// The columns the export writes into a table with the current options, each with its header,
    /// in the order of the file. The screenshot columns, which always come last, are not among
    /// them.
    pub fn columns(&self, p: &Project) -> Vec<(Column, String)> {
        let mut columns = exchange::export_columns(p, &self.options());
        // Without a language nothing is exported; to the options, no language means all of them.
        if !self.has_language() {
            columns.retain(|(c, _)| !matches!(c, Column::Text(_) | Column::Status(_) | Column::Comment(_)));
        }
        columns
    }

    /// Takes over `shown`, the exported columns in a new order (as dragged in the list). A column
    /// that is not exported with the current options stays behind the exported column it follows:
    /// a language moved to another place takes its comment column along, also while the comment
    /// columns are switched off.
    pub fn set_column_order(&mut self, shown: &[Column]) {
        self.column_order = reordered(&self.column_order, shown);
    }

    /// Whether the exported columns are in their default order.
    fn in_default_order(&self, p: &Project) -> bool {
        let opts = self.options();
        exchange::export_columns(p, &opts) == exchange::export_columns(p, &ExportOptions { column_order: Vec::new(), ..opts.clone() })
    }
}

/// `order` with the columns of `shown` in their new order. Each of them takes along the columns
/// that follow it in `order` and are not in `shown`; such columns in front of the first shown one
/// stay in front.
fn reordered(order: &[Column], shown: &[Column]) -> Vec<Column> {
    let mut out = Vec::with_capacity(order.len().max(shown.len()));
    // Per shown column of `order`: the columns behind it that are not shown.
    let mut followers: Vec<(&Column, Vec<&Column>)> = Vec::new();
    for c in order {
        if shown.contains(c) {
            followers.push((c, Vec::new()));
        } else if let Some((_, behind)) = followers.last_mut() {
            behind.push(c);
        } else {
            out.push(c.clone());
        }
    }
    for c in shown {
        out.push(c.clone());
        if let Some((_, behind)) = followers.iter().find(|(head, _)| *head == c) {
            out.extend(behind.iter().map(|&b| b.clone()));
        }
    }
    out
}

pub fn dialog(app: &mut SusiApp, ui: &mut egui::Ui, d: &mut ExportDialog) -> bool {
    ui.heading(t("Export"));
    ui.label(susi_core::tf!("File: {path}", path = d.path.display()));
    ui.label(t("The format is determined by the file extension (xlsx, csv, txt, xlf, tmx)."));
    let table = d.is_table();
    if table {
        const TABS: [ExportTab; 2] = [ExportTab::Options, ExportTab::Columns];
        let mut index = TABS.iter().position(|tab| *tab == d.tab).unwrap_or_default();
        // The tab bar draws the line below the tabs itself.
        if ui.add(TabBar::new(&mut index, [t("Options"), t("Columns")])).changed() {
            d.tab = TABS[index];
        }
        ui.add_space(4.0);
    } else {
        ui.separator();
    }
    if table && d.tab == ExportTab::Columns {
        columns_tab(app, ui, d);
    } else {
        options_tab(app, ui, d, table);
    }
    match ok_cancel(ui, t("Export"), d.has_language()) {
        Some(true) => {
            app.export(d);
            true
        }
        Some(false) => true,
        None => false,
    }
}

fn options_tab(app: &SusiApp, ui: &mut egui::Ui, d: &mut ExportDialog, table: bool) {
    export_languages(ui, &mut d.langs);
    ui.separator();
    ui.add(Checkbox::new(&mut d.only_view, susi_core::tf!("Only rows of the current view ({count})", count = app.rows.len())));
    ui.add(Checkbox::new(&mut d.original_column, t("\"Original\" column")));
    // XLIFF always contains the original.
    if table && !d.original_column {
        ui.weak(t("Without the original, an import cannot recognize changed originals."));
    }
    ui.add(Checkbox::new(&mut d.status_columns, t("Status columns")));
    ui.add(Checkbox::new(&mut d.comment_columns, t("Translation comment columns")));
    ui.add(Checkbox::new(&mut d.row_status_column, t("Row status column")));
    ui.add(Checkbox::new(&mut d.row_comment_column, t("Row comment column")));
    ui.add(Checkbox::new(&mut d.max_chars_column, t("\"Max. characters\" column")));
    ui.add(Checkbox::new(&mut d.include_locked, t("Include \"Do not translate\" rows")));
    // XLIFF and TMX have no labels of their own.
    if table {
        ui.horizontal(|ui| {
            ui.label(t("Language of column headers and status values:"));
            label_language_combo(ui, &mut d.label_lang);
        });
    }
    if exports_screenshots(app, d) {
        ui.horizontal(|ui| {
            ui.label(t("Screenshots:"));
            egui::ComboBox::from_id_salt("exp-shots").selected_text(screenshot_export_label(d.screenshots)).show_ui(ui, |ui| {
                for m in ScreenshotExport::ALL {
                    ui.selectable_value(&mut d.screenshots, m, screenshot_export_label(m));
                }
            });
        });
    }
}

/// Whether the export can include screenshots: the project has some, and the format takes them.
fn exports_screenshots(app: &SusiApp, d: &ExportDialog) -> bool {
    app.shots.as_ref().is_some_and(|s| !s.is_empty()) && ExchangeFormat::from_path(&d.path) != Some(ExchangeFormat::Tmx)
}

/// Languages to export: a checkbox above the list selects or clears all of them (partly selected:
/// indeterminate, a click selects all). The list is a scrollable grid with as many columns as fit
/// into the dialog.
fn export_languages(ui: &mut egui::Ui, langs: &mut [(String, bool)]) {
    let selected = langs.iter().filter(|(_, on)| *on).count();
    let mut all = !langs.is_empty() && selected == langs.len();
    let partly = selected > 0 && !all;
    ui.horizontal(|ui| {
        let toggle = Checkbox::new(&mut all, egui::RichText::new(t("All languages")).strong()).indeterminate(partly);
        if ui.add_enabled(!langs.is_empty(), toggle).changed() {
            for (_, on) in langs.iter_mut() {
                *on = all;
            }
        }
        ui.weak(susi_core::tf!("{selected} of {count} selected", selected = selected, count = langs.len()));
    });
    let labels: Vec<String> = langs.iter().map(|(l, _)| SusiApp::lang_label(l)).collect();
    let frame = egui::Frame::group(ui.style());
    // The list fills the dialog without widening it. In the first (sizing) pass egui offers its
    // default area size, so the dialog would never become narrower than that.
    let outer = if ui.is_sizing_pass() { DIALOG_WIDTH } else { ui.available_width() };
    let spacing = ui.spacing();
    let width = outer - frame.total_margin().sum().x - spacing.scroll.allocated_width();
    let gap = spacing.item_spacing.x;
    let item = spacing.icon_width
        + spacing.icon_spacing
        + labels
            .iter()
            .map(|l| egui::WidgetText::from(l).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body).size().x)
            .fold(0.0, f32::max);
    let columns = grid_columns(width, item, gap, labels.len());
    frame.show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("exp-langs").max_height(180.0).show(ui, |ui| {
            ui.set_min_width(width);
            egui::Grid::new("exp-langs").num_columns(columns).min_col_width(item).show(ui, |ui| {
                for (i, ((_, on), label)) in langs.iter_mut().zip(labels).enumerate() {
                    ui.add(Checkbox::new(on, label));
                    if i % columns == columns - 1 {
                        ui.end_row();
                    }
                }
            });
        });
    });
}

/// Columns of `item` width (`gap` between them) that fit into `width`: at least 1, at most `count`.
pub(crate) fn grid_columns(width: f32, item: f32, gap: f32, count: usize) -> usize {
    let fit = ((width + gap) / (item + gap).max(1.0)).floor();
    // `as` saturates; a negative width gives 0.
    (fit as usize).clamp(1, count.max(1))
}

fn screenshot_export_label(m: ScreenshotExport) -> &'static str {
    match m {
        ScreenshotExport::Auto => t("Automatic (embedded in Excel, otherwise as links)"),
        ScreenshotExport::None => t("None"),
        ScreenshotExport::Link => t("As links (images copied next to the export)"),
        ScreenshotExport::Embed => t("Embedded (Excel, second worksheet)"),
    }
}

/// Language of exported labels: a UI language or `None` (as the user interface).
fn label_language_combo(ui: &mut egui::Ui, value: &mut Option<Lang>) {
    let as_ui = susi_core::tf!("As the user interface ({lang})", lang = susi_core::i18n::current().name());
    let text = value.map_or_else(|| as_ui.clone(), |l| l.name().to_string());
    egui::ComboBox::from_id_salt("exp-label-lang").selected_text(text).show_ui(ui, |ui| {
        ui.selectable_value(value, None, as_ui);
        for l in Lang::all() {
            ui.selectable_value(value, Some(l), l.name());
        }
    });
}

/// What a row of elegance's sortable list keeps free beside its texts: the handle and the padding
/// (12 + 18 + 12 to the left, 12 to the right).
const ROW_TEXT_INSET: f32 = 54.0;

/// Key of the screen rectangle of the column list in the temporary data of egui, for the tests
/// that drag its rows.
#[cfg(test)]
pub(crate) const COLUMN_LIST_RECT: &str = "export-columns-rect";

/// The columns the export writes, in the order of the file: dragging a row by its handle moves
/// its column. A row shows the column as the user interface names it and below its header in the
/// file.
fn columns_tab(app: &SusiApp, ui: &mut egui::Ui, d: &mut ExportDialog) {
    let Some(p) = app.project.as_ref() else {
        return;
    };
    // Not wider than the dialog: in the first (sizing) pass egui offers its default area size.
    let width = if ui.is_sizing_pass() { DIALOG_WIDTH } else { ui.available_width() };
    ui.scope(|ui| {
        ui.set_max_width(width);
        ui.label(t("The columns of the file in their order. To move a column, drag it by the handle on its left."));
        ui.add_space(4.0);
        let columns = d.columns(p);
        let ui_lang = susi_core::i18n::current();
        let typography = Theme::current(ui.ctx()).typography;
        let max_height = (ui.ctx().content_rect().height() * 0.55).max(200.0);
        egui::ScrollArea::vertical().id_salt("exp-columns").max_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
            let text_width = ui.available_width() - ROW_TEXT_INSET;
            let mut items: Vec<SortableItem> = columns
                .iter()
                .map(|(c, header)| {
                    let title = elided(ui, &c.header(ui_lang), typography.body, text_width);
                    let header = susi_core::tf!("Column header: {header}", header = header);
                    SortableItem::new(c.key(), title).subtitle(elided(ui, &header, typography.small, text_width))
                })
                .collect();
            let list = SortableList::new("export-columns", &mut items).show(ui).rect;
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(egui::Id::unique(COLUMN_LIST_RECT), list));
            // A row dropped at another place.
            if items.iter().zip(&columns).any(|(item, (c, _))| item.id != c.key()) {
                let shown: Vec<Column> = items.iter().filter_map(|item| Column::from_key(&item.id)).collect();
                d.set_column_order(&shown);
            }
            if let Some(pointer) = dragging_from(ui, list.intersect(ui.clip_rect())) {
                // Escape cancels the move (the list has seen the key by now), not the dialog around it.
                ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                scroll_near_edge(ui, pointer);
            }
        });
        ui.add_space(4.0);
        if exports_screenshots(app, d) && d.screenshots != ScreenshotExport::None {
            ui.weak(t("The screenshot columns always follow at the end."));
        }
        if ui.add(secondary(t("Restore default order")).enabled(!d.in_default_order(p))).clicked() {
            d.column_order.clear();
        }
    });
}

/// `text` cut to `width` in the proportional font of `size`, with an ellipsis: a row of the
/// sortable list paints its texts beyond its border.
fn elided(ui: &egui::Ui, text: &str, size: f32, width: f32) -> String {
    let font = egui::FontId::proportional(size);
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), egui::Color32::PLACEHOLDER).size().x <= width;
    if fits(text) {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let cut = |n: usize| format!("{}…", chars[..n].iter().collect::<String>().trim_end());
    // The longest beginning that fits together with the ellipsis.
    let (mut fit, mut over) = (0, chars.len());
    while over - fit > 1 {
        let mid = fit + (over - fit) / 2;
        if fits(&cut(mid)) {
            fit = mid;
        } else {
            over = mid;
        }
    }
    cut(fit)
}

/// Where the pointer is while it drags what it took in `area` (a row of the list, which keeps its
/// state to itself); `None` if it drags nothing from there.
fn dragging_from(ui: &egui::Ui, area: egui::Rect) -> Option<egui::Pos2> {
    ui.input(|i| {
        let taken_here = i.pointer.press_origin().is_some_and(|origin| area.contains(origin));
        i.pointer.interact_pos().filter(|_| taken_here && i.pointer.is_decidedly_dragging())
    })
}

/// Scrolls the scroll area of `ui` while a row is dragged with the pointer at `pointer`, near the
/// upper or lower edge of the view or beyond: with many languages the list is longer than its
/// view, and the widget does not scroll by itself.
fn scroll_near_edge(ui: &mut egui::Ui, pointer: egui::Pos2) {
    /// Height of the zones at the edges: less than half a row, so that taking the handle of the
    /// first or last row in view does not scroll yet. And the fastest step per frame, made at the
    /// very edge and beyond.
    const EDGE: f32 = 24.0;
    const MAX_STEP: f32 = 16.0;
    let view = ui.clip_rect();
    let into = |depth: f32| (depth / EDGE).clamp(0.0, 1.0) * MAX_STEP;
    // Positive: the content moves down, earlier rows come into view.
    let step = into(view.top() + EDGE - pointer.y) - into(pointer.y - (view.bottom() - EDGE));
    if step != 0.0 {
        ui.scroll_with_delta(egui::vec2(0.0, step));
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use susi_core::model::{Item, Row, Source, SourceKind};

    fn project() -> Project {
        let mut p = Project::new();
        p.add_language("de");
        p.add_language("fr");
        let mut s = Source::new(SourceKind::Json, "a.json", "en");
        s.items.push(Item::Row(Row::new("hello", "Hello")));
        p.sources.push(s);
        p
    }

    fn dialog_for(p: &Project) -> ExportDialog {
        ExportDialog::new(PathBuf::from("export.csv"), p.language_ids(), &Settings::default())
    }

    fn columns(keys: &[&str]) -> Vec<Column> {
        keys.iter().map(|k| Column::from_key(k).unwrap_or_else(|| panic!("no column: {k}"))).collect()
    }

    fn keys(d: &ExportDialog, p: &Project) -> Vec<String> {
        d.columns(p).into_iter().map(|(c, _)| c.key()).collect()
    }

    /// The list shows the columns that are exported with the options, with the headers of the
    /// file: no column of a language that is not chosen, none of a kind that is switched off.
    #[test]
    fn only_exported_columns_are_listed() {
        let p = project();
        let mut d = dialog_for(&p);
        assert!(d.is_table() && d.in_default_order(&p));
        let default = ["source", "context", "original", "text:de", "status:de", "comment:de", "text:fr", "status:fr", "comment:fr", "row-comment"];
        assert_eq!(keys(&d, &p), default);
        let headers: Vec<String> = d.columns(&p).into_iter().map(|(_, h)| h).collect();
        assert_eq!(headers[2..5], ["Original [en]", "German [de]", "German [de] Status"]);
        d.label_lang = Some(Lang::DE);
        assert_eq!(d.columns(&p)[4].1, "Deutsch [de] Status");

        d.langs[0].1 = false;
        d.status_columns = false;
        d.row_comment_column = false;
        d.row_status_column = true;
        d.max_chars_column = true;
        assert_eq!(keys(&d, &p), ["source", "context", "original", "text:fr", "comment:fr", "row-status", "max-chars"]);
        // No language: nothing to export, and no language column listed.
        d.langs[1].1 = false;
        assert_eq!(keys(&d, &p), ["source", "context", "original", "row-status", "max-chars"]);
        assert!(!ExportDialog { path: "export.xlf".into(), ..dialog_for(&p) }.is_table());
    }

    /// A column dragged to another place stays there: also while it is switched off, and whatever
    /// else is switched on or off in the meantime.
    #[test]
    fn dragged_columns_keep_their_place() {
        let p = project();
        let mut d = dialog_for(&p);
        d.comment_columns = false;
        // The row comment next to the original, the source last.
        let shown = ["context", "original", "row-comment", "text:de", "status:de", "text:fr", "status:fr", "source"];
        d.set_column_order(&columns(&shown));
        assert_eq!(keys(&d, &p), shown);
        assert!(!d.in_default_order(&p));

        // Switched off and on again, the row comment is back at its place.
        d.row_comment_column = false;
        assert_eq!(keys(&d, &p), ["context", "original", "text:de", "status:de", "text:fr", "status:fr", "source"]);
        // Moved meanwhile: French in front of German.
        d.set_column_order(&columns(&["context", "original", "text:fr", "status:fr", "text:de", "status:de", "source"]));
        d.row_comment_column = true;
        assert_eq!(keys(&d, &p), ["context", "original", "row-comment", "text:fr", "status:fr", "text:de", "status:de", "source"]);
        // Columns that never had a place join the columns they belong to: the comments their
        // language, the row status the row comment.
        d.comment_columns = true;
        d.row_status_column = true;
        let all = ["context", "original", "row-status", "row-comment", "text:fr", "status:fr", "comment:fr", "text:de", "status:de", "comment:de", "source"];
        assert_eq!(keys(&d, &p), all);

        // "Restore default order".
        d.column_order.clear();
        assert!(d.in_default_order(&p));
        assert_eq!(keys(&d, &p)[..4], ["source", "context", "original", "text:de"]);
    }

    /// Columns that are not exported follow the exported column they stand behind: a language
    /// dragged in front of another takes its comment column along, though that is switched off.
    #[test]
    fn hidden_columns_move_with_the_column_they_follow() {
        let p = project();
        let mut d = dialog_for(&p);
        let all = ["source", "context", "original", "text:de", "status:de", "comment:de", "text:fr", "status:fr", "comment:fr", "row-comment"];
        d.set_column_order(&columns(&all));
        d.comment_columns = false;
        d.set_column_order(&columns(&["source", "context", "original", "text:fr", "status:fr", "text:de", "status:de", "row-comment"]));
        d.comment_columns = true;
        let swapped = ["source", "context", "original", "text:fr", "status:fr", "comment:fr", "text:de", "status:de", "comment:de", "row-comment"];
        assert_eq!(keys(&d, &p), swapped);

        let order = columns(&["row-status", "source", "max-chars", "context", "text:de", "comment:de"]);
        // Shown: source, context, text:de and the original, which the order does not list.
        let shown = columns(&["text:de", "original", "source", "context"]);
        assert_eq!(reordered(&order, &shown), columns(&["row-status", "text:de", "comment:de", "original", "source", "max-chars", "context"]));
        assert_eq!(reordered(&[], &shown), shown);
        assert_eq!(reordered(&order, &[]), order);
    }
}
