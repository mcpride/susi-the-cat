//! Central translation sheet.

use egui::{Align, Color32, Key, Layout, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};
use egui_extras::{Column, TableBuilder};
use susi_core::i18n::{t, trn};
use susi_core::model::{Project, Row, RowRef, display_stamp};
use susi_core::sort::{SheetSort, SortColumn};
use susi_core::status::{RowStatus, TranslationStatus};

use crate::actions::Action;
use crate::app::{Nav, SusiApp};
use crate::icons::{self, Icon};
use crate::panels::{RowMenu, column_items, row_menu_items, status_color};
use crate::selection::Click;

const ROW_HEIGHT: f32 = 20.0;

/// A click on a cell of the sheet.
struct CellClick {
    row: RowRef,
    /// Language of the column (the current language for columns without one).
    lang: Option<String>,
    click: Click,
    /// Right click: keeps a selection that contains the row (for its context menu).
    secondary: bool,
}

#[derive(Default)]
struct Events {
    click: Option<CellClick>,
    double: Option<(RowRef, String)>,
    commit: bool,
    next: bool,
    cancel: bool,
    actions: Vec<Action>,
}

struct Palette {
    /// Background of the columns that are not edited here (context, original).
    shaded: Color32,
    problem: Color32,
    comment: Color32,
}

impl Palette {
    /// Tints of the panel background in the accent and error colours of the theme.
    fn new(v: &egui::Visuals) -> Self {
        Self {
            shaded: v.panel_fill.lerp_to_gamma(v.selection.stroke.color, 0.1),
            problem: v.panel_fill.lerp_to_gamma(v.error_fg_color, 0.25),
            comment: v.error_fg_color,
        }
    }
}

/// Height of the toolbar of the sheet: as high as its buttons, so it takes little room from the rows.
const TOOLBAR_HEIGHT: f32 = 24.0;

/// Size of the buttons of the toolbar.
const TOOL_BUTTON: egui::Vec2 = vec2(32.0, TOOLBAR_HEIGHT);

/// Size of the signs of a row; each takes a square of this size.
const MARKER_SIZE: f32 = icons::SMALL;

/// Room between two signs of a row (the icons have a margin of their own).
const MARKER_GAP: f32 = 1.0;

/// Width of the column of the signs: room for the three a row can have (status, lock, mark).
const MARKER_WIDTH: f32 = 3.0 * MARKER_SIZE + 2.0 * MARKER_GAP;

/// Size of the dot of the status column.
const STATUS_DOT: f32 = 12.0;

pub fn show(app: &mut SusiApp, ui: &mut Ui) {
    let size = vec2(ui.available_width(), TOOLBAR_HEIGHT);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(TOOLBAR_HEIGHT);
        sheet_toolbar(app, ui);
    });
    ui.add(egui::Separator::default().spacing(4.0));
    if app.project.is_none() {
        ui.centered_and_justified(|ui| {
            ui.label(t("No project open – File › Open… or File › New project…"));
        });
        return;
    }
    let langs = app.visible_langs();
    let ev = table(app, ui, &langs);
    apply(app, ev);
}

/// Contents of the toolbar of the sheet.
fn sheet_toolbar(app: &mut SusiApp, ui: &mut Ui) {
    ui.label(t("Status:"));
    for s in TranslationStatus::ALL {
        if icons::colored_button(ui, Icon::Swatch, Some(status_color(s)), TOOL_BUTTON, s.label()).clicked() {
            app.actions.push(Action::SetStatus(s));
        }
    }
    ui.separator();
    for (icon, hint, n) in nav_buttons() {
        if icons::button(ui, icon, TOOL_BUTTON, hint).clicked() {
            app.actions.push(Action::Nav(n));
        }
    }
    ui.separator();
    if icons::button(ui, Icon::Lock, TOOL_BUTTON, t("Toggle do not translate")).clicked() {
        app.actions.push(Action::ToggleLocked);
    }
    if icons::button(ui, Icon::Star, TOOL_BUTTON, t("Toggle mark")).clicked() {
        app.actions.push(Action::ToggleMarked);
    }
    if icons::button(ui, Icon::Edit, TOOL_BUTTON, t("Edit in text editor")).clicked() {
        app.show_tab(crate::app::BottomTab::Editor);
    }
    ui.separator();
    let mut count = trn(app.rows.len(), "{n} row", "{n} rows");
    if app.multi_selection() {
        count += ", ";
        count += &susi_core::tf!("{count} selected", count = app.selection.len());
    }
    ui.label(count);
}

/// The buttons that move to another row: icon, hover text, move.
pub fn nav_buttons() -> [(Icon, &'static str, Nav); 4] {
    [
        (Icon::First, t("First row"), Nav::First),
        (Icon::Previous, t("Previous row"), Nav::Prev),
        (Icon::Next, t("Next row"), Nav::Next),
        (Icon::Last, t("Last row"), Nav::Last),
    ]
}

fn one_line(s: &str) -> String {
    if s.contains(['\n', '\r']) { s.replace("\r\n", " ¶ ").replace(['\n', '\r'], " ¶ ") } else { s.to_string() }
}

fn has_newline(s: &str) -> bool {
    s.contains(['\n', '\r'])
}

fn fill_cell(ui: &Ui, color: Color32) {
    ui.painter().rect_filled(ui.max_rect(), 0.0, color);
}

/// Small triangle in the upper right corner marking a comment.
fn comment_marker(ui: &Ui, color: Color32) {
    let r = ui.max_rect();
    let p = r.right_top();
    ui.painter().add(egui::Shape::convex_polygon(vec![p, p + vec2(-7.0, 0.0), p + vec2(0.0, 7.0)], color, Stroke::NONE));
}

fn cell_label(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(one_line(text)).selectable(false).truncate());
}

fn marker_cell(ui: &mut Ui, row: &Row) {
    let (status, color) = match row.status() {
        RowStatus::New => (Some(Icon::Add), crate::theme::palette(ui).success),
        RowStatus::Changed => (Some(Icon::Edit), ui.visuals().warn_fg_color),
        RowStatus::Unused => (Some(Icon::Unused), ui.visuals().weak_text_color()),
        RowStatus::InUse => (None, ui.visuals().weak_text_color()),
    };
    let signs = [status, row.locked().then_some(Icon::Lock), row.marked().then_some(Icon::Star)];
    let cell = ui.max_rect();
    let mut left = cell.left();
    for icon in signs.into_iter().flatten() {
        let square = Rect::from_min_size(pos2(left, cell.center().y - MARKER_SIZE / 2.0), Vec2::splat(MARKER_SIZE));
        icons::paint(ui, icon, square, color);
        left += MARKER_SIZE + MARKER_GAP;
    }
}

fn marker_hint(row: &Row) -> String {
    let mut parts = vec![row.status().label().to_string()];
    if row.locked() {
        parts.push(t("Do not translate").to_string());
    }
    if row.marked() {
        parts.push(t("Marked").to_string());
    }
    if row.excluded() {
        parts.push(t("Excluded").to_string());
    }
    parts.join(", ")
}

/// Hover text of the date column: all timestamps of the row.
fn date_hint(row: &Row, lang: Option<&str>) -> String {
    let stamps = [
        (t("Row created"), row.attrs.get("created")),
        (t("Original changed"), row.attrs.get("changed")),
        (t("Translated"), lang.and_then(|l| row.translation_date(l))),
    ];
    stamps.iter().map(|(label, s)| format!("{label}: {}", s.map(display_stamp).unwrap_or_else(|| "–".into()))).collect::<Vec<_>>().join("\n")
}

fn status_cell(ui: &mut Ui, row: &Row, lang: Option<&str>) {
    let Some(l) = lang else {
        return;
    };
    let s = row.tstatus(l);
    icons::show(ui, Icon::Dot, STATUS_DOT, status_color(s));
    ui.add(egui::Label::new(RichText::new(s.label()).color(status_color(s))).selectable(false).truncate());
}

struct LangCell<'a> {
    row: &'a Row,
    lang: &'a str,
    original_lang: &'a str,
    problem: bool,
}

fn lang_cell(ui: &mut Ui, c: &LangCell<'_>, pal: &Palette) {
    if c.problem {
        fill_cell(ui, pal.problem);
    }
    let rect = ui.max_rect();
    let data = c.row.is_data();
    if c.lang == c.original_lang {
        fill_cell(ui, pal.shaded);
        cell_label(ui, &if data { crate::data_ui::cell_text(c.row, None) } else { c.row.original().to_string() });
        return;
    }
    let st = c.row.tstatus(c.lang);
    ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, status_color(st));
    ui.add_space(4.0);
    if data {
        if crate::data_ui::linked(c.row, c.lang) {
            icons::show(ui, Icon::Link, icons::SMALL, ui.visuals().text_color());
        }
        cell_label(ui, &crate::data_ui::cell_text(c.row, Some(c.lang)));
        return;
    }
    let t = c.row.translation(c.lang);
    if let Some(t) = t {
        cell_label(ui, &t.text);
        if !t.comment().is_empty() {
            comment_marker(ui, pal.comment);
        }
    }
}

const HEADER_HEIGHT: f32 = 22.0;

/// A column of the sheet. Widths are stored per [`Col::key`] so they survive language switches.
#[derive(Clone, PartialEq)]
enum Col {
    Marker,
    Context,
    Status,
    Original,
    Lang(String),
    Note,
    TComment,
    Date,
}

impl Col {
    fn key(&self) -> String {
        match self {
            Self::Marker => "marker".into(),
            Self::Context => "context".into(),
            Self::Status => "status".into(),
            Self::Original => "original".into(),
            Self::Lang(l) => format!("lang:{l}"),
            Self::Note => "note".into(),
            Self::TComment => "tcomment".into(),
            Self::Date => "date".into(),
        }
    }

    fn default_width(&self) -> f32 {
        match self {
            Self::Marker => MARKER_WIDTH,
            Self::Context => 220.0,
            Self::Status => 130.0,
            Self::Original | Self::Lang(_) => 280.0,
            Self::Note | Self::TComment => 170.0,
            Self::Date => 140.0,
        }
    }

    fn min_width(&self) -> f32 {
        match self {
            Self::Marker => MARKER_WIDTH,
            Self::Original | Self::Lang(_) | Self::Context => 60.0,
            Self::Status | Self::Note | Self::TComment | Self::Date => 40.0,
        }
    }

    fn sort_column(&self) -> Option<SortColumn> {
        match self {
            Self::Context => Some(SortColumn::Context),
            Self::Date => Some(SortColumn::Date),
            _ => None,
        }
    }

    /// Language of the column commands in the context menu of the title.
    fn menu_lang<'a>(&'a self, cur_lang: Option<&'a str>) -> Option<&'a str> {
        match self {
            Self::Lang(l) => Some(l),
            Self::Status => cur_lang,
            _ => None,
        }
    }

    fn sort_hint(&self) -> &'static str {
        match self {
            Self::Date => t("Click to sort: newest first, oldest first, unsorted"),
            _ => t("Click to sort: A–Z, Z–A, unsorted"),
        }
    }

    /// Title, and an arrow if the sheet is sorted by this column.
    fn title(&self, cur_lang: Option<&str>, sort: Option<SheetSort>) -> (String, Option<Icon>) {
        let arrow = sort.filter(|s| Some(s.column) == self.sort_column()).map(|s| if s.descending { Icon::SortDown } else { Icon::SortUp });
        (self.plain_title(cur_lang), arrow)
    }

    fn plain_title(&self, cur_lang: Option<&str>) -> String {
        match self {
            Self::Marker => String::new(),
            Self::Context => t("Context").to_string(),
            Self::Status => susi_core::tf!("Status {lang}", lang = cur_lang.unwrap_or("")),
            Self::Original => t("Original").to_string(),
            Self::Lang(l) => SusiApp::lang_label(l),
            Self::Note => t("Row comment").to_string(),
            Self::TComment => t("Comment").to_string(),
            Self::Date => susi_core::tf!("Translated on {lang}", lang = cur_lang.unwrap_or("")),
        }
    }
}

fn columns(app: &SusiApp, langs: &[String]) -> Vec<Col> {
    let mut cols = vec![Col::Marker];
    if app.settings.show_id_column {
        cols.push(Col::Context);
    }
    cols.extend([Col::Status, Col::Original]);
    cols.extend(langs.iter().cloned().map(Col::Lang));
    if app.settings.show_comment_column {
        cols.push(Col::Note);
    }
    if !app.all_langs {
        cols.push(Col::TComment);
    }
    if app.settings.show_date_column {
        cols.push(Col::Date);
    }
    cols
}

/// The sheet: a fixed header row above a body that scrolls in both directions.
///
/// `egui_extras` tables only scroll vertically, so the body table runs without its own scroll
/// area inside a `ScrollArea::both`, and the header is drawn separately with the body's
/// horizontal offset. Column widths are kept in [`SusiApp::col_widths`].
fn table(app: &mut SusiApp, ui: &mut Ui, langs: &[String]) -> Events {
    let mut ev = Events::default();
    let cols = columns(app, langs);
    let widths: Vec<f32> = cols.iter().map(|c| app.col_widths.get(&c.key()).copied().unwrap_or_else(|| c.default_width())).collect();
    let (header_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER_HEIGHT), Sense::hover());
    let scroll_to = if std::mem::take(&mut app.scroll_to_selected) { app.selected_index() } else { None };
    let Some(p) = app.project.as_ref() else {
        return ev;
    };
    let project_langs = p.language_ids();
    let ctx = BodyCtx {
        p,
        langs: &project_langs,
        rows: &app.rows,
        sel_idx: app.selected.as_ref().and_then(|s| app.rows.iter().position(|r| r == s)),
        selection: app.multi_selection().then_some(&app.selection),
        cur_lang: app.lang.as_deref(),
        cols: &cols,
        widths: &widths,
        pal: Palette::new(ui.visuals()),
        issue_cells: &app.issue_cells,
        shots: &app.shot_index,
    };
    let cell_edit = &mut app.cell_edit;
    let out = egui::ScrollArea::both().id_salt("grid-body").auto_shrink(false).show(ui, |ui| body(ui, &ctx, scroll_to, cell_edit, &mut ev));
    app.grid_offset = out.state.clamped_offset();
    let h = Header {
        rect: header_rect,
        offset_x: app.grid_offset.x,
        cols: &cols,
        widths: &widths,
        langs: &project_langs,
        cur_lang: app.lang.as_deref(),
        sort: app.sort,
    };
    let (resized, sort_clicked) = header(ui, &h, &mut ev.actions);
    if let Some((i, w)) = resized {
        app.col_widths.insert(cols[i].key(), w);
    }
    if let Some(c) = sort_clicked {
        app.sort = SheetSort::next(app.sort, c);
        app.rows_stale = true;
    }
    ev
}

struct Header<'a> {
    rect: Rect,
    offset_x: f32,
    cols: &'a [Col],
    widths: &'a [f32],
    /// Project languages.
    langs: &'a [String],
    cur_lang: Option<&'a str>,
    sort: Option<SheetSort>,
}

/// Draws the header row. Returns a column width changed by dragging (or reset by double click) a
/// separator, and the sortable column whose title was clicked. The context menu of a language or
/// status column title adds the column commands to `acts`.
fn header(ui: &mut Ui, h: &Header<'_>, acts: &mut Vec<Action>) -> (Option<(usize, f32)>, Option<SortColumn>) {
    let Header { rect, offset_x, cols, widths, langs, cur_lang, sort } = *h;
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals().clone();
    let stroke = visuals.widgets.noninteractive.bg_stroke;
    let font = egui::TextStyle::Body.resolve(ui.style());
    let spacing = ui.spacing().item_spacing.x;
    painter.rect_filled(rect, 0.0, visuals.faint_bg_color);
    let mut resized = None;
    let mut sort_clicked = None;
    let mut x = rect.left() - offset_x;
    for (i, (col, &w)) in cols.iter().zip(widths).enumerate() {
        let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
        let title_rect = cell.shrink2(vec2(4.0, 0.0)).intersect(rect);
        if let Some(c) = col.sort_column()
            && title_rect.width() > 0.0
        {
            let resp = ui.interact(title_rect, ui.scope_id().with(("grid-sort", col.key())), Sense::click());
            if resp.on_hover_text(col.sort_hint()).clicked() {
                sort_clicked = Some(c);
            }
        }
        if let Some(lang) = col.menu_lang(cur_lang)
            && title_rect.width() > 0.0
        {
            let resp = ui.interact(title_rect, ui.scope_id().with(("grid-col-menu", col.key())), Sense::click());
            resp.context_menu(|ui| {
                ui.label(RichText::new(SusiApp::lang_label(lang)).strong());
                ui.separator();
                column_items(ui, acts, langs, Some(lang));
            });
        }
        let (title, arrow) = col.title(cur_lang, sort);
        let galley = painter.layout_no_wrap(title, font.clone(), visuals.strong_text_color());
        let title_painter = painter.with_clip_rect(cell.intersect(rect));
        let title_end = cell.left() + 2.0 + galley.size().x;
        title_painter.galley(pos2(cell.left() + 2.0, cell.center().y - galley.size().y / 2.0), galley, visuals.strong_text_color());
        if let Some(icon) = arrow {
            let square = Rect::from_min_size(pos2(title_end + 4.0, cell.center().y - icons::SMALL / 2.0), Vec2::splat(icons::SMALL));
            icons::paint_on(&title_painter, icon, square, visuals.strong_text_color());
        }
        let sep = cell.right() + spacing / 2.0;
        painter.vline(sep, rect.y_range(), stroke);
        let handle = Rect::from_center_size(pos2(sep, rect.center().y), vec2(8.0, rect.height())).intersect(rect);
        if *col != Col::Marker && handle.width() > 0.0 {
            let resp = ui.interact(handle, ui.scope_id().with(("grid-col-resize", col.key())), Sense::click_and_drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.double_clicked() {
                resized = Some((i, col.default_width()));
            } else if resp.dragged() {
                resized = Some((i, (w + resp.drag_delta().x).max(col.min_width())));
            }
        }
        x = sep + spacing / 2.0;
    }
    painter.hline(rect.x_range(), rect.bottom() - 0.5, stroke);
    (resized, sort_clicked)
}

struct BodyCtx<'a> {
    p: &'a Project,
    /// Project languages.
    langs: &'a [String],
    rows: &'a [RowRef],
    /// Index of the current row.
    sel_idx: Option<usize>,
    /// Several selected rows (including the current one, which gets a frame).
    selection: Option<&'a std::collections::HashSet<RowRef>>,
    cur_lang: Option<&'a str>,
    cols: &'a [Col],
    widths: &'a [f32],
    pal: Palette,
    issue_cells: &'a std::collections::HashSet<(RowRef, String)>,
    /// Rows with screenshots (camera in the context cell).
    shots: &'a susi_core::screenshots::ScreenshotIndex,
}

fn body(ui: &mut Ui, c: &BodyCtx<'_>, scroll_to: Option<usize>, cell_edit: &mut Option<crate::app::CellEdit>, ev: &mut Events) {
    let origin = ui.cursor().min;
    let mut tb = TableBuilder::new(ui)
        .id_salt("grid")
        .striped(true)
        .resizable(false)
        .vscroll(false)
        .sense(Sense::click())
        .cell_layout(Layout::left_to_right(Align::Center));
    for &w in c.widths {
        tb = tb.column(Column::exact(w).clip(true));
    }
    // Fills the rest of the view when all columns fit.
    tb = tb.column(Column::remainder());
    let mut current_rect = None;
    tb.body(|body| {
        body.rows(ROW_HEIGHT, c.rows.len(), |mut row| {
            let i = row.index();
            let r = &c.rows[i];
            let Some(data) = c.p.row(r) else {
                return;
            };
            row.set_selected(c.sel_idx == Some(i) || c.selection.is_some_and(|s| s.contains(r)));
            let rect = row_cells(&mut row, c, r, data, cell_edit, ev);
            if c.sel_idx == Some(i) {
                current_rect = Some(rect);
            }
        });
    });
    // Among several selected rows, the current one (whose values toggles take) has a frame.
    if let Some(rect) = current_rect.filter(|_| c.selection.is_some()) {
        ui.painter().rect_stroke(rect, 0.0, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
    }
    if let Some(i) = scroll_to {
        let spacing = ui.spacing().item_spacing;
        let y = origin.y + i as f32 * (ROW_HEIGHT + spacing.y);
        // Bring the current language's column into view as well (e.g. after a click in the validation list).
        let x = c.cols.iter().position(|col| matches!(col, Col::Lang(l) if Some(l.as_str()) == c.cur_lang)).map_or_else(
            || ui.clip_rect().x_range(),
            |idx| {
                let left = origin.x + c.widths[..idx].iter().map(|w| w + spacing.x).sum::<f32>();
                egui::Rangef::new(left, left + c.widths[idx])
            },
        );
        ui.scroll_to_rect(Rect::from_x_y_ranges(x, y..=y + ROW_HEIGHT), None);
    }
}

/// Selection, editing and the row context menu of a cell in the column of `lang` (the current
/// language for columns without a language).
fn click_events(resp: &egui::Response, c: &BodyCtx<'_>, r: &RowRef, lang: Option<&str>, data_row: bool, ev: &mut Events) {
    if resp.clicked() || resp.secondary_clicked() {
        let click = Click::of(resp.ctx.input(|i| i.modifiers));
        ev.click = Some(CellClick { row: r.clone(), lang: lang.map(str::to_string), click, secondary: resp.secondary_clicked() });
    }
    if resp.double_clicked()
        && let Some(l) = lang
    {
        ev.double = Some((r.clone(), l.to_string()));
    }
    let m = RowMenu { data_row, several: c.selection.is_some_and(|s| s.contains(r)) };
    resp.context_menu(|ui| row_menu_items(ui, &mut ev.actions, c.langs, lang, m));
}

/// The cells of a row; returns the rectangle they cover.
fn row_cells(
    row: &mut egui_extras::TableRow<'_, '_>,
    c: &BodyCtx<'_>,
    r: &RowRef,
    data: &Row,
    cell_edit: &mut Option<crate::app::CellEdit>,
    ev: &mut Events,
) -> Rect {
    let original_lang = c.p.original_lang(r);
    let mut covered = Rect::NOTHING;
    for col in c.cols {
        if let Col::Lang(l) = col {
            let editing = cell_edit.as_ref().is_some_and(|e| e.row == *r && e.lang == *l);
            let (rect, resp) = row.col(|ui| {
                if editing {
                    edit_cell(ui, cell_edit, ev);
                } else {
                    let problem = c.issue_cells.contains(&(r.clone(), l.clone()));
                    lang_cell(ui, &LangCell { row: data, lang: l, original_lang, problem }, &c.pal);
                }
            });
            covered = covered.union(rect);
            if !editing {
                click_events(&resp, c, r, Some(l), data.is_data(), ev);
            }
            continue;
        }
        let (rect, resp) = row.col(|ui| plain_cell(ui, col, c, r, data));
        covered = covered.union(rect);
        let resp = match col {
            Col::Marker => resp.on_hover_text(marker_hint(data)),
            Col::Original if has_newline(data.original()) => resp.on_hover_text(data.original()),
            Col::Date => resp.on_hover_text(date_hint(data, c.cur_lang)),
            _ => resp,
        };
        click_events(&resp, c, r, c.cur_lang, data.is_data(), ev);
    }
    let (rect, resp) = row.col(|_| {});
    click_events(&resp, c, r, c.cur_lang, data.is_data(), ev);
    covered.union(rect)
}

/// Cells of all columns except the language columns.
fn plain_cell(ui: &mut Ui, col: &Col, c: &BodyCtx<'_>, r: &RowRef, data: &Row) {
    match col {
        Col::Marker => marker_cell(ui, data),
        Col::Context => {
            fill_cell(ui, c.pal.shaded);
            cell_label(ui, &c.p.context(r));
            if c.shots.has(r) {
                crate::shots::camera_marker(ui);
            }
        }
        Col::Status => status_cell(ui, data, c.cur_lang),
        Col::Original => {
            let problem = c.issue_cells.contains(&(r.clone(), c.p.original_lang(r).to_string()));
            fill_cell(ui, if problem { c.pal.problem } else { c.pal.shaded });
            cell_label(ui, &if data.is_data() { crate::data_ui::cell_text(data, None) } else { data.original().to_string() });
        }
        Col::Note => {
            cell_label(ui, data.note());
            if !data.note().is_empty() {
                comment_marker(ui, c.pal.comment);
            }
        }
        Col::TComment => {
            if let Some(t) = c.cur_lang.and_then(|l| data.translation(l)) {
                cell_label(ui, t.comment());
            }
        }
        Col::Date => {
            if let Some(d) = c.cur_lang.and_then(|l| data.translation_date(l)) {
                cell_label(ui, &display_stamp(d));
            }
        }
        Col::Lang(_) => {}
    }
}

fn edit_cell(ui: &mut Ui, cell_edit: &mut Option<crate::app::CellEdit>, ev: &mut Events) {
    let Some(e) = cell_edit.as_mut() else {
        return;
    };
    let resp = ui.add(egui::TextEdit::singleline(&mut e.text).desired_width(f32::INFINITY));
    if e.focus {
        resp.request_focus();
        e.focus = false;
    }
    if resp.lost_focus() {
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            ev.cancel = true;
        } else {
            ev.commit = true;
            ev.next = ui.input(|i| i.key_pressed(Key::Enter));
        }
    }
}

fn apply(app: &mut SusiApp, ev: Events) {
    if ev.cancel {
        app.cell_edit = None;
    }
    if ev.commit {
        app.commit_cell_edit();
        if ev.next {
            app.actions.push(Action::Nav(Nav::Next));
        }
    }
    if let Some(CellClick { row, lang: l, click, secondary }) = ev.click {
        if secondary {
            // The context menu of a selected row applies to the whole selection.
            if !(app.multi_selection() && app.selection.contains(&row)) {
                app.select(row);
            }
        } else {
            app.click_row(row, click);
        }
        app.scroll_to_selected = false;
        if l.is_some() && l != app.lang {
            // The date order depends on the current language.
            app.rows_stale |= app.sort.is_some_and(|s| s.column == SortColumn::Date);
            app.lang = l;
        }
    }
    if let Some((r, l)) = ev.double {
        let multiline = app.project.as_ref().and_then(|p| p.row(&r)).is_some_and(|row| has_newline(row.original()) || row.text(&l).is_some_and(has_newline));
        if multiline {
            app.select(r);
            app.lang = Some(l);
            app.show_tab(crate::app::BottomTab::Editor);
        } else {
            app.start_cell_edit(r, l);
        }
    }
    app.actions.extend(ev.actions);
}
