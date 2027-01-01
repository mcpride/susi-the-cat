//! Headless rendering tests: run frames of the full UI against a real project.

use std::path::Path;

use susi_core::i18n::Lang;
use susi_core::settings::Settings;
use susi_core::slp;

use susi_core::ops::CopyTargets;

use crate::actions::{Action, Scope};
use crate::app::{BottomTab, SusiApp};
use crate::deepl_ui::{DeeplDialog, KeyState};
use crate::dialogs::{ClearColumnDialog, CopyDialog, Dialog, PseudoDialog, TmDialog};
use crate::dialogs::{SettingsDialog, SettingsTab};
use crate::export_ui::{ExportDialog, ExportTab};
use crate::import_ui::{Comments, ImportDialog, ImportTab};
use crate::workflow_ui::{FetchDialog, PublishDialog, SaveDialog, TokenDialog};
use susi_core::settings::DeeplSettings;
use susi_deepl::key::KeySource;

fn run(ctx: &egui::Context, app: &mut SusiApp, frames: usize) {
    for _ in 0..frames {
        frame_with(ctx, app, Vec::new());
    }
}

/// Renders a frame of a window of the given size with the input `events`.
fn frame_sized(ctx: &egui::Context, app: &mut SusiApp, size: egui::Vec2, events: Vec<egui::Event>) {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| app.frame(ui));
    out.textures_delta.clear();
}

fn app_with_fixture(ctx: &egui::Context, tmp: &Path, ui_language: &str) -> SusiApp {
    let slp_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/projects/demo-ui/susi/demo.slp");
    let settings = Settings { tm_path: Some(tmp.join("tm.tmx")), ui_language: ui_language.into(), ..Settings::default() };
    let mut app = SusiApp::with_settings(ctx, settings, None);
    let mut project = slp::load(&slp_path).unwrap();
    // Without a path the project is never saved and the settings (recent files) are not written.
    project.path = None;
    app.set_project(project);
    app
}

#[test]
fn sheet_sorting_cycles_and_orders() {
    use susi_core::sort::{SheetSort, SortColumn};
    use susi_core::status::TranslationStatus;
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");
    app.refresh_rows();
    let unsorted = app.rows.clone();
    let p = app.project.as_ref().unwrap();
    let mut contexts: Vec<String> = unsorted.iter().map(|r| p.context(r).to_lowercase()).collect();
    contexts.sort();

    let mut states = Vec::new();
    for _ in 0..3 {
        app.sort = SheetSort::next(app.sort, SortColumn::Context);
        app.refresh_rows();
        states.push(app.sort.map(|s| s.descending));
        let p = app.project.as_ref().unwrap();
        let got: Vec<String> = app.rows.iter().map(|r| p.context(r).to_lowercase()).collect();
        match app.sort {
            Some(s) if s.descending => assert_eq!(got, contexts.iter().rev().cloned().collect::<Vec<_>>()),
            Some(_) => assert_eq!(got, contexts),
            None => assert_eq!(app.rows, unsorted),
        }
    }
    assert_eq!(states, [Some(false), Some(true), None]);

    // Date: newest first, then oldest first; undated rows stay at the end. Switching columns restarts the cycle.
    app.all_langs = false;
    let lang = app.lang.clone().unwrap();
    let p = app.project.as_mut().unwrap();
    for (r, stamp) in unsorted.iter().zip(["20260101000000", "20260301000000", "20260201000000"]) {
        if p.original_lang(r) == lang {
            continue;
        }
        let row = p.row_mut(r).unwrap();
        row.set_translation(&lang, "x", TranslationStatus::Translated);
        row.translation_mut(&lang).unwrap().attrs.set("date", stamp);
    }
    for r in unsorted.iter().skip(3) {
        p.row_mut(r).unwrap().set_translation(&lang, "", TranslationStatus::NotTranslated);
    }
    app.sort = SheetSort::next(app.sort, SortColumn::Context);
    assert_eq!(SheetSort::next(app.sort, SortColumn::Date), Some(SheetSort { column: SortColumn::Date, descending: true }));
    for (descending, expected) in [(true, [1, 2, 0]), (false, [0, 2, 1])] {
        app.sort = Some(SheetSort { column: SortColumn::Date, descending });
        app.refresh_rows();
        let p = app.project.as_ref().unwrap();
        let dated: Vec<&susi_core::model::RowRef> = app.rows.iter().filter(|r| p.row(r).unwrap().translation_date(&lang).is_some()).collect();
        let want: Vec<&susi_core::model::RowRef> = expected.iter().map(|&i| &unsorted[i]).collect();
        assert_eq!(dated, want);
        assert!(app.rows[..3].iter().all(|r| p.row(r).unwrap().translation_date(&lang).is_some()));
    }
    assert_eq!(SheetSort::next(app.sort, SortColumn::Date), None);
}

/// The single-language view shows the selected language plus the additional languages, in project order.
#[test]
fn single_language_view_adds_extra_languages() {
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");
    let ids = app.project.as_ref().unwrap().language_ids();
    assert!(ids.len() >= 3, "fixture needs at least three languages: {ids:?}");
    assert_eq!(app.visible_langs(), ids);

    app.all_langs = false;
    app.settings.extra_langs = vec![ids[1].clone(), ids[0].clone(), "xx".into()];
    app.lang = Some(ids[2].clone());
    assert_eq!(app.visible_langs(), ids[..3]);
    app.lang = Some(ids[0].clone());
    assert_eq!(app.visible_langs(), ids[..2]);
    run(&ctx, &mut app, 2);

    app.all_langs = true;
    assert_eq!(app.visible_langs(), ids);
}

/// Column commands act on the visible rows of one language column, here not the current language.
#[test]
fn column_commands() {
    use susi_core::status::TranslationStatus;
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");
    run(&ctx, &mut app, 2);
    let current = app.lang.clone().unwrap();
    let lang = app.project.as_ref().unwrap().language_ids().into_iter().find(|l| *l != current).unwrap();
    let rows = app.rows.clone();
    let cells = |app: &SusiApp, l: &str| -> Vec<Option<String>> {
        let p = app.project.as_ref().unwrap();
        rows.iter().map(|r| p.row(r).unwrap().text(l).map(str::to_string)).collect()
    };
    let others = cells(&app, &current);
    assert!(cells(&app, &lang).iter().any(Option::is_some), "fixture needs translations in {lang}");

    // Clearing asks first.
    app.actions.push(Action::ClearColumn(Some(lang.clone())));
    run(&ctx, &mut app, 1);
    let Some(Dialog::ClearColumn(d)) = app.dialog.take() else { panic!("no confirmation") };
    assert!(!app.dirty);
    app.clear_column(&d);
    assert!(cells(&app, &lang).iter().all(Option::is_none));
    assert_eq!(cells(&app, &current), others);
    assert!(app.dirty);

    // Copying the original fills the empty cells; then nothing is left to copy.
    app.actions.push(Action::CopyInColumn { from: None, lang: Some(lang.clone()) });
    run(&ctx, &mut app, 1);
    let Some(Dialog::Copy(d)) = app.dialog.take() else { panic!("no copy dialog") };
    assert_eq!(d.targets.translated, 0);
    app.copy_in_column(&d);
    let p = app.project.as_ref().unwrap();
    for r in &rows {
        let row = p.row(r).unwrap();
        let copied = !row.locked() && !row.excluded() && !row.raw && !row.original().is_empty();
        assert_eq!(row.text(&lang), copied.then(|| row.original()), "{}", row.id());
    }
    app.actions.push(Action::CopyInColumn { from: None, lang: Some(lang.clone()) });
    run(&ctx, &mut app, 1);
    assert!(app.dialog.is_none());

    // Copying a language into the selected cell and, overwriting, into the current column.
    let editable = |row: &susi_core::model::Row| !row.locked() && !row.excluded() && !row.raw && row.text(&current).is_some();
    let p = app.project.as_ref().unwrap();
    let r0 = rows.iter().find(|r| p.row(r).is_some_and(|row| editable(row) && row.text(&current) != row.text(&lang))).unwrap().clone();
    app.select(r0.clone());
    app.lang = Some(lang.clone());
    app.actions.push(Action::CopyIntoCell(Some(current.clone())));
    run(&ctx, &mut app, 1);
    let row = app.project.as_ref().unwrap().row(&r0).unwrap();
    assert_eq!(row.text(&lang), row.text(&current));
    app.actions.push(Action::CopyInColumn { from: Some(current.clone()), lang: None });
    run(&ctx, &mut app, 1);
    let Some(Dialog::Copy(mut d)) = app.dialog.take() else { panic!("no copy dialog") };
    assert_eq!((d.from.as_deref(), d.lang.as_str()), (Some(current.as_str()), lang.as_str()));
    assert!(d.targets.translated > 0);
    d.overwrite = true;
    app.copy_in_column(&d);
    let p = app.project.as_ref().unwrap();
    assert!(rows.iter().map(|r| p.row(r).unwrap()).filter(|row| editable(row)).all(|row| row.text(&lang) == row.text(&current)));
    app.lang = Some(current.clone());

    app.actions.push(Action::SetStatusIn(Scope::View, Some(lang.clone()), TranslationStatus::Complete));
    run(&ctx, &mut app, 1);
    let p = app.project.as_ref().unwrap();
    assert!(rows.iter().map(|r| p.row(r).unwrap()).filter(|row| row.text(&lang).is_some()).all(|row| row.tstatus(&lang) == TranslationStatus::Complete));
    assert_eq!(cells(&app, &current), others);
}

/// Ctrl and Shift clicks select several rows. Row commands then apply to all of them, toggles take
/// the value of the current row, and clearing asks first.
#[test]
fn several_selected_rows() {
    use crate::selection::Click;
    use susi_core::status::TranslationStatus;
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");
    run(&ctx, &mut app, 2);
    let lang = app.lang.clone().unwrap();
    let p = app.project.as_ref().unwrap();
    let editable = |r: &&susi_core::model::RowRef| {
        p.original_lang(r) != lang && p.row(r).is_some_and(|row| !row.locked() && !row.excluded() && !row.raw && row.text(&lang).is_some())
    };
    let rows: Vec<_> = app.rows.iter().filter(editable).take(3).cloned().collect();
    let other = app.rows.iter().filter(editable).nth(3).cloned().unwrap();
    assert_eq!(rows.len(), 3, "fixture needs translated rows in {lang}");
    let text = |app: &SusiApp, r| app.project.as_ref().unwrap().row(r).unwrap().text(&lang).map(str::to_string);
    let other_text = text(&app, &other);

    app.click_row(rows[0].clone(), Click::Single);
    app.click_row(rows[1].clone(), Click::Toggle);
    app.click_row(rows[2].clone(), Click::Toggle);
    assert!(app.multi_selection());
    assert_eq!((app.selected.as_ref(), app.selected_rows()), (Some(&rows[2]), rows.clone()));
    run(&ctx, &mut app, 2);

    app.actions.push(Action::SetStatus(TranslationStatus::Complete));
    run(&ctx, &mut app, 1);
    let p = app.project.as_ref().unwrap();
    assert!(rows.iter().all(|r| p.row(r).unwrap().tstatus(&lang) == TranslationStatus::Complete));
    // The editors show and change only the current cell.
    app.actions.push(Action::SetCellStatus(TranslationStatus::ForReview));
    run(&ctx, &mut app, 1);
    let p = app.project.as_ref().unwrap();
    let statuses: Vec<_> = rows.iter().map(|r| p.row(r).unwrap().tstatus(&lang)).collect();
    assert_eq!(statuses, [TranslationStatus::Complete, TranslationStatus::Complete, TranslationStatus::ForReview]);

    // The current row decides: it is not marked, so all become marked.
    let p = app.project.as_mut().unwrap();
    p.row_mut(&rows[0]).unwrap().set_marked(true);
    p.row_mut(&rows[2]).unwrap().set_marked(false);
    app.actions.push(Action::ToggleMarked);
    run(&ctx, &mut app, 1);
    let p = app.project.as_ref().unwrap();
    assert!(rows.iter().all(|r| p.row(r).unwrap().marked()));
    assert!(!p.row(&other).unwrap().marked());

    // Clearing several cells asks first.
    app.actions.push(Action::ClearTranslation);
    run(&ctx, &mut app, 1);
    let Some(Dialog::ClearColumn(d)) = app.dialog.take() else { panic!("no confirmation") };
    assert!(d.selection && d.rows == rows, "{:?}", d.rows);
    app.clear_column(&d);
    assert!(rows.iter().all(|r| text(&app, r).is_none()));
    assert_eq!(text(&app, &other), other_text);

    // Copying fills all selected cells.
    app.actions.push(Action::CopyIntoCell(None));
    run(&ctx, &mut app, 1);
    let p = app.project.as_ref().unwrap();
    assert!(rows.iter().all(|r| text(&app, r).as_deref() == Some(p.row(r).unwrap().original())));
    assert_eq!(text(&app, &other), other_text);

    // Shift selects a range, Ctrl+A all rows, a plain click or the arrow keys one row again.
    app.click_row(app.rows[1].clone(), Click::Single);
    app.click_row(app.rows[4].clone(), Click::Range);
    assert_eq!((app.selected.as_ref(), app.selected_rows()), (Some(&app.rows[1]), app.rows[1..=4].to_vec()));
    app.actions.push(Action::SelectAll);
    run(&ctx, &mut app, 1);
    assert_eq!(app.selected_rows(), app.rows);
    app.actions.push(Action::Nav(crate::app::Nav::Next));
    run(&ctx, &mut app, 1);
    assert!(!app.multi_selection());
    assert_eq!(app.selected_rows(), [app.rows[2].clone()]);
}

/// The export languages fill the dialog in as many equal columns as fit.
#[test]
fn language_grid_columns() {
    use crate::export_ui::grid_columns;
    assert_eq!(grid_columns(460.0, 150.0, 8.0, 12), 2);
    assert_eq!(grid_columns(460.0, 100.0, 8.0, 12), 4);
    // Exactly fitting: 4 × 109 + 3 × 8 = 460.
    assert_eq!(grid_columns(460.0, 109.0, 8.0, 12), 4);
    // Not more columns than languages, at least one even for labels wider than the dialog.
    assert_eq!(grid_columns(460.0, 100.0, 8.0, 2), 2);
    assert_eq!(grid_columns(460.0, 600.0, 8.0, 12), 1);
    assert_eq!(grid_columns(460.0, 100.0, 8.0, 0), 1);
    assert_eq!(grid_columns(-10.0, 0.0, 0.0, 5), 1);
}

/// However many languages the project has, the language grid does not widen the export dialog.
#[test]
fn export_languages_fit_the_dialog() {
    for ui_language in ["en", "de"] {
        let tmp = std::env::temp_dir();
        let ctx = egui::Context::default();
        let mut app = app_with_fixture(&ctx, &tmp, ui_language);
        let ids = app.project.as_ref().unwrap().language_ids();
        assert!(ids.len() >= 8, "fixture needs many languages: {ids:?}");
        let mut width = |langs: &[String]| {
            app.dialog = Some(Dialog::Export(ExportDialog {
                path: tmp.join("export.tmx"),
                langs: langs.iter().map(|l| (l.clone(), true)).collect(),
                only_view: false,
                original_column: true,
                status_columns: false,
                comment_columns: false,
                row_status_column: false,
                row_comment_column: false,
                max_chars_column: false,
                include_locked: false,
                label_lang: None,
                screenshots: susi_core::exchange::ScreenshotExport::None,
                column_order: Vec::new(),
                tab: ExportTab::Options,
            }));
            run(&ctx, &mut app, 4);
            ctx.memory(|m| m.area_rect(egui::Id::unique("susi-dialog"))).unwrap().width()
        };
        let one = width(&ids[..1]);
        let all = width(&ids);
        assert_eq!(all, one, "{ui_language}: the language grid widens the dialog");
        // Not stretched to egui's default area size by the first (sizing) pass.
        assert!(one < ctx.global_style().spacing.default_area_size.x, "{ui_language}: dialog width {one}");
    }
}

/// The export dialog switches the "Original" column, the translation comment columns and the row
/// comment column separately.
#[test]
fn export_optional_columns() {
    let tmp = std::env::temp_dir().join(format!("susi-gui-export-columns-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, "en");
    let lang = app.project.as_ref().unwrap().language_ids().remove(0);
    let path = tmp.join("export.txt");
    for bits in 0..8u8 {
        let (original_column, comment_columns, row_comment_column) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
        let d = ExportDialog {
            path: path.clone(),
            langs: vec![(lang.clone(), true)],
            only_view: false,
            original_column,
            status_columns: false,
            comment_columns,
            row_status_column: false,
            row_comment_column,
            max_chars_column: false,
            include_locked: false,
            // As remembered in the settings: the export does not save them.
            label_lang: app.settings.export_label_lang(),
            screenshots: susi_core::exchange::ScreenshotExport::from_keyword(&app.settings.export_screenshots).unwrap_or_default(),
            column_order: app.settings.export_column_order(),
            tab: ExportTab::Options,
        };
        app.export(&d);
        let headers = susi_core::exchange::read_delimited(&std::fs::read(&path).unwrap(), Some('\t')).unwrap().headers;
        let count = |f: &dyn Fn(&str) -> bool| headers.iter().filter(|h| f(h)).count();
        let original = count(&|h| h.starts_with("Original"));
        let translation = count(&|h| h.ends_with(" Comment"));
        let row = count(&|h| h == "Row comment");
        let expected = (usize::from(original_column), usize::from(comment_columns), usize::from(row_comment_column));
        assert_eq!((original, translation, row), expected, "{headers:?}");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The export dialog starts with English column headers and status values, whatever the language
/// of the user interface; another choice is remembered for the next export.
#[test]
fn export_labels_default_to_english() {
    let tmp = std::env::temp_dir().join(format!("susi-gui-export-labels-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, "de");
    let path = tmp.join("export.txt");
    let export = |app: &mut SusiApp, choose: Option<Option<Lang>>| {
        app.open_export_dialog(path.clone());
        let Some(Dialog::Export(mut d)) = app.dialog.take() else { panic!("no export dialog") };
        let offered = d.label_lang;
        d.label_lang = choose.unwrap_or(offered);
        app.export(&d);
        (offered, susi_core::exchange::read_delimited(&std::fs::read(&path).unwrap(), Some('\t')).unwrap().headers)
    };
    let (offered, headers) = export(&mut app, None);
    assert_eq!(offered, Some(Lang::EN));
    assert_eq!(headers[..2], ["Source", "Context"]);
    // "As the user interface": German here.
    let (_, headers) = export(&mut app, Some(None));
    assert_eq!(headers[..2], ["Quelle", "Kontext"]);
    let (offered, headers) = export(&mut app, None);
    assert_eq!(offered, None);
    assert_eq!(headers[..2], ["Quelle", "Kontext"]);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Renders a frame with the input `events`.
fn frame_with(ctx: &egui::Context, app: &mut SusiApp, events: Vec<egui::Event>) {
    frame_sized(ctx, app, egui::vec2(1400.0, 860.0), events);
}

/// The tab "Columns" of the export dialog lists the columns of the table; a row dragged by its
/// handle to another place moves its column in the file. The order is remembered for the next
/// export, until the default order is restored.
#[test]
fn export_columns_are_dragged_into_order() {
    use susi_core::exchange::Column;
    let tmp = std::env::temp_dir().join(format!("susi-gui-export-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, "en");
    let path = tmp.join("export.txt");
    let headers = || susi_core::exchange::read_delimited(&std::fs::read(&path).unwrap(), Some('\t')).unwrap().headers;
    let shown = |app: &SusiApp, d: &ExportDialog| d.columns(app.project.as_ref().unwrap()).into_iter().map(|(c, _)| c).collect::<Vec<_>>();

    app.open_export_dialog(path.clone());
    let Some(Dialog::Export(d)) = app.dialog.as_mut() else { panic!("no export dialog") };
    assert!(d.column_order.is_empty() && d.tab == ExportTab::Options);
    d.tab = ExportTab::Columns;
    // The dialog takes some frames to grow to the height of the list, and stays centered meanwhile.
    run(&ctx, &mut app, 8);
    let list: egui::Rect = ctx.data(|d| d.get_temp(egui::Id::unique(crate::export_ui::COLUMN_LIST_RECT))).expect("the list of the columns");
    // From the handle of the first row to the lower half of the third one: rows of 50 points, 6 apart.
    let from = list.min + egui::vec2(21.0, 25.0);
    let to = from + egui::vec2(0.0, 2.0 * 56.0 + 5.0);
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    frame_with(&ctx, &mut app, vec![egui::Event::PointerMoved(from)]);
    frame_with(&ctx, &mut app, vec![button(from, true)]);
    for step in 1..=4u8 {
        frame_with(&ctx, &mut app, vec![egui::Event::PointerMoved(from + (to - from) * (f32::from(step) / 4.0))]);
    }
    frame_with(&ctx, &mut app, vec![button(to, false)]);
    run(&ctx, &mut app, 2);

    let Some(Dialog::Export(d)) = app.dialog.as_ref() else { panic!("no export dialog") };
    assert_eq!(shown(&app, d)[..3], [Column::Context, Column::Original, Column::Source], "the source is the third column now");

    // Escape cancels a move that was started: the order stays, and so does the dialog.
    let escape = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
    frame_with(&ctx, &mut app, vec![egui::Event::PointerMoved(from)]);
    frame_with(&ctx, &mut app, vec![button(from, true)]);
    frame_with(&ctx, &mut app, vec![egui::Event::PointerMoved(to)]);
    frame_with(&ctx, &mut app, vec![escape]);
    frame_with(&ctx, &mut app, vec![button(to, false)]);
    run(&ctx, &mut app, 2);
    let Some(Dialog::Export(d)) = app.dialog.take() else { panic!("Escape closed the export dialog") };
    assert_eq!(shown(&app, &d)[..3], [Column::Context, Column::Original, Column::Source], "the cancelled move changed the order");
    app.export(&d);
    let exported = headers();
    assert_eq!((exported[0].as_str(), exported[2].as_str()), ("Context", "Source"), "{exported:?}");
    assert!(exported[1].starts_with("Original"), "{exported:?}");

    // The next export starts with this order.
    app.open_export_dialog(path.clone());
    let Some(Dialog::Export(mut d)) = app.dialog.take() else { panic!("no export dialog") };
    assert_eq!(shown(&app, &d)[..3], [Column::Context, Column::Original, Column::Source]);
    // "Restore default order".
    d.column_order.clear();
    app.export(&d);
    assert_eq!(headers()[..2], ["Source", "Context"]);
    assert!(app.settings.export_columns.is_empty());
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The list of the columns is longer than the dialog shows: a row held at its lower edge scrolls
/// the list, so that a column can be dragged further down than the rows in view.
#[test]
fn export_column_list_scrolls_while_dragging() {
    use susi_core::exchange::Column;
    let tmp = std::env::temp_dir();
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, "en");
    app.open_export_dialog(tmp.join("export.csv"));
    let Some(Dialog::Export(d)) = app.dialog.as_mut() else { panic!("no export dialog") };
    d.tab = ExportTab::Columns;
    run(&ctx, &mut app, 8);
    let list =
        |ctx: &egui::Context| ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(crate::export_ui::COLUMN_LIST_RECT))).expect("the list of the columns");
    let dialog = ctx.memory(|m| m.area_rect(egui::Id::unique("susi-dialog"))).unwrap();
    let before = list(&ctx);
    assert!(before.bottom() > dialog.bottom() + 500.0, "the fixture needs more columns than the dialog shows: {before:?} in {dialog:?}");
    // The view of the list is 0.55 of the height of the window (860): hold the first row just above its lower edge.
    let from = before.min + egui::vec2(21.0, 25.0);
    let hold = egui::pos2(from.x, before.top() + 0.55 * 860.0 - 6.0);
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    frame_with(&ctx, &mut app, vec![egui::Event::PointerMoved(from)]);
    frame_with(&ctx, &mut app, vec![button(from, true)]);
    frame_with(&ctx, &mut app, vec![egui::Event::PointerMoved(from + egui::vec2(0.0, 40.0))]);
    frame_with(&ctx, &mut app, vec![egui::Event::PointerMoved(hold)]);
    run(&ctx, &mut app, 60);
    let scrolled = before.top() - list(&ctx).top();
    assert!(scrolled > 300.0, "the list scrolled by {scrolled}");
    frame_with(&ctx, &mut app, vec![button(hold, false)]);
    run(&ctx, &mut app, 2);
    let Some(Dialog::Export(d)) = app.dialog.take() else { panic!("no export dialog") };
    let place = d.columns(app.project.as_ref().unwrap()).iter().position(|(c, _)| *c == Column::Source).unwrap();
    // Without scrolling, the lower edge is the place of the ninth row.
    assert!(place > 12, "the source is column {} now", place + 1);
}

/// The tab "Columns" of the export dialog is as wide as the options: switching between them does
/// not resize the dialog, and the rows of the list do not widen it.
#[test]
fn export_columns_tab_keeps_the_dialog_width() {
    let tmp = std::env::temp_dir();
    let width = |ctx: &egui::Context| ctx.memory(|m| m.area_rect(egui::Id::unique("susi-dialog"))).unwrap().width();
    for ui_language in ["en", "de"] {
        let ctx = egui::Context::default();
        let mut app = app_with_fixture(&ctx, &tmp, ui_language);
        app.open_export_dialog(tmp.join("export.csv"));
        run(&ctx, &mut app, 4);
        let options = width(&ctx);
        let Some(Dialog::Export(d)) = app.dialog.as_mut() else { panic!("no export dialog") };
        d.tab = ExportTab::Columns;
        run(&ctx, &mut app, 4);
        assert_eq!(width(&ctx), options, "{ui_language}: the columns resize the dialog");

        // Opened on the columns, the dialog is not stretched to egui's default area size.
        let ctx = egui::Context::default();
        let mut app = app_with_fixture(&ctx, &tmp, ui_language);
        app.open_export_dialog(tmp.join("export.csv"));
        let Some(Dialog::Export(d)) = app.dialog.as_mut() else { panic!("no export dialog") };
        d.tab = ExportTab::Columns;
        run(&ctx, &mut app, 4);
        assert!(width(&ctx) <= options, "{ui_language}: {} > {options}", width(&ctx));
    }
}

/// In the import dialog, a line of the column assignment means that its column is imported: the
/// row comment column is not connected as long as row comments are not imported, and connecting
/// it by hand switches their import on.
#[test]
fn import_columns_follow_the_comment_options() {
    use susi_core::exchange::Column;
    let tmp = std::env::temp_dir().join(format!("susi-gui-import-columns-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let csv = tmp.join("import.csv");
    std::fs::write(&csv, "Context;German [de];German [de] Comment;Row comment\nhello;Hallo;Frage;Notiz\n").unwrap();
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, "en");
    let open = |app: &SusiApp| ImportDialog::new(csv.clone(), app.project.as_ref().unwrap()).unwrap();
    // What the dialog imports after some frames on `tab`: the comments and the fields of the two
    // comment columns.
    let shown = |app: &mut SusiApp, mut d: ImportDialog, tab: ImportTab| {
        d.tab = tab;
        app.dialog = Some(Dialog::Import(d));
        run(&ctx, app, 3);
        let Some(Dialog::Import(d)) = app.dialog.take() else { panic!("no import dialog") };
        let columns = d.columns.as_ref().unwrap().columns();
        (d.comments, [columns[2].clone(), columns[3].clone()], d)
    };
    let translation = Some(Column::Comment("de".into()));
    assert_eq!(open(&app).tab, ImportTab::Options);
    for tab in [ImportTab::Options, ImportTab::Columns] {
        let d = open(&app);
        let (comments, columns, _) = shown(&mut app, d, tab);
        assert_eq!((comments, columns), (Comments { translation: true, row: false }, [translation.clone(), None]), "{tab:?}");
    }
    let mut d = open(&app);
    d.columns.as_mut().unwrap().connect(3, &Column::RowComment);
    let (comments, columns, mut d) = shown(&mut app, d, ImportTab::Columns);
    assert_eq!((comments, columns), (Comments { translation: true, row: true }, [translation, Some(Column::RowComment)]));
    // Switched off in the options, the lines to the comments are gone.
    d.set_comments(Comments { translation: false, row: false });
    let (comments, columns, _) = shown(&mut app, d, ImportTab::Columns);
    assert_eq!((comments, columns), (Comments { translation: false, row: false }, [None, None]));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn app_icon_decodes() {
    let icon = crate::app_icon::window_icon();
    assert_eq!((icon.width, icon.height, icon.rgba.len()), (256, 256, 256 * 256 * 4));
}

/// DirectX 12 compiles the shaders with FXC (part of Windows), not with a `dxcompiler.dll` that
/// happens to be on the PATH (see `wgpu_options`).
#[test]
fn dx12_shaders_compile_with_fxc() {
    use eframe::egui_wgpu::{WgpuSetup, wgpu::Dx12Compiler};
    if std::env::var_os("WGPU_DX12_COMPILER").is_some() {
        return;
    }
    let options = crate::wgpu_options();
    let WgpuSetup::CreateNew(setup) = &options.wgpu_setup else { panic!("eframe creates no wgpu instance") };
    assert!(matches!(setup.instance_descriptor.backend_options.dx12.shader_compiler, Dx12Compiler::Fxc));
}

/// The cat right of menu bar and toolbar: as high as both, the toolbar ends before it.
#[test]
fn cat_beside_menu_bar_and_toolbar() {
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");
    run(&ctx, &mut app, 2);
    let cat = ctx.read_response(egui::Id::unique("susi-mascot")).expect("cat shown").rect;
    assert_eq!(cat.width(), cat.height());
    assert!(cat.height() > 2.0 * ctx.global_style().spacing.interact_size.y, "{cat:?}");
    assert!((cat.right() - 1400.0).abs() <= 8.0, "{cat:?}");
    // A click meows: the speech bubble is painted as well.
    app.mascot.play(crate::mascot::Act::Meow, ctx.input(|i| i.time));
    run(&ctx, &mut app, 1);
}

/// The rows of the toolbar in a window `width` points wide, once they have settled.
fn toolbar_rows(ctx: &egui::Context, app: &mut SusiApp, width: f32) -> Vec<egui::Rect> {
    let id = egui::Id::unique(crate::panels::TOOLBAR_ROWS);
    let size = egui::vec2(width, 860.0);
    let mut frame = || {
        ctx.data_mut(|d| d.remove_temp::<Vec<egui::Rect>>(id));
        frame_sized(ctx, app, size, Vec::new());
        ctx.data(|d| d.get_temp::<Vec<egui::Rect>>(id)).expect("toolbar shown")
    };
    // The groups break by the widths they had in the frame before.
    for _ in 0..3 {
        frame();
    }
    let rows = frame();
    assert_eq!(frame(), rows, "{width}: the rows change from frame to frame");
    rows
}

/// A window too narrow for the toolbar breaks it into rows, group by group. The first row ends
/// before the cat, which stays as high as the menu bar and one row; the other rows follow below
/// the cat. Their buttons work like those of the first row.
#[test]
fn toolbar_breaks_into_rows_in_a_narrow_window() {
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");
    let cat = |ctx: &egui::Context| ctx.read_response(egui::Id::unique("susi-mascot")).expect("cat shown").rect;
    let wide = toolbar_rows(&ctx, &mut app, 1400.0);
    assert_eq!(wide.len(), 1, "{wide:?}");
    let side = cat(&ctx).height();

    let mut count = 1;
    for width in [900.0, 600.0, 300.0] {
        let rows = toolbar_rows(&ctx, &mut app, width);
        let cat = cat(&ctx);
        assert!(rows.len() > count, "{width}: {rows:?}");
        count = rows.len();
        assert!((cat.height() - side).abs() < 0.5, "{width}: the cat is {} high instead of {side}", cat.height());
        assert!(rows[0].right() <= cat.left(), "{width}: {rows:?} beside {cat:?}");
        assert!(rows[1].top() >= cat.bottom() - 0.5, "{width}: {rows:?} below {cat:?}");
        assert!(rows.windows(2).all(|r| r[1].top() > r[0].bottom() && r[1].height() == r[0].height()), "{width}: {rows:?}");
        // Only the narrowest window is narrower than a group.
        assert!(width < 600.0 || rows.iter().all(|r| r.right() <= width), "{width}: {rows:?}");
    }
    assert_eq!(count, 4, "every group in its own row");

    // The last button of the second row: the statistics.
    let size = egui::vec2(900.0, 860.0);
    let rows = toolbar_rows(&ctx, &mut app, size.x);
    let pos = egui::pos2(rows[1].right() - 6.0, rows[1].center().y);
    let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    assert!(app.stats.is_none());
    frame_sized(&ctx, &mut app, size, vec![egui::Event::PointerMoved(pos)]);
    frame_sized(&ctx, &mut app, size, vec![button(true)]);
    frame_sized(&ctx, &mut app, size, vec![button(false)]);
    frame_sized(&ctx, &mut app, size, Vec::new());
    assert!(app.stats.is_some(), "the click on the statistics button in {:?} did nothing", rows[1]);

    // Wide enough again: one row.
    assert_eq!(toolbar_rows(&ctx, &mut app, 1400.0).len(), 1);
}

#[test]
fn renders_all_views_and_dialogs() {
    render_all_views_and_dialogs("en");
}

#[test]
fn renders_all_views_and_dialogs_in_german() {
    render_all_views_and_dialogs("de");
}

fn render_all_views_and_dialogs(ui_language: &str) {
    let tmp = std::env::temp_dir().join(format!("susi-gui-test-{ui_language}-{}", std::process::id()));
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, ui_language);
    run(&ctx, &mut app, 2);
    assert!(!app.rows.is_empty());
    eprintln!("rendered {} rows", app.rows.len());
    let first = app.rows[0].clone();
    app.select(first.clone());

    for all_langs in [true, false] {
        app.all_langs = all_langs;
        for tab in BottomTab::ALL {
            app.show_tab(tab);
            run(&ctx, &mut app, 2);
            app.help_area = crate::help::Area::Output(tab);
            assert!(crate::help::TOPICS.contains(&crate::help::topic(&app)), "{tab:?}: help page not in TOPICS");
        }
    }

    app.actions.push(Action::Validate { missing: true });
    app.actions.push(Action::Statistics);
    app.actions.push(Action::RowProperties);
    run(&ctx, &mut app, 2);
    assert!(app.dialog.is_some(), "row properties dialog should be open");

    let lang = app.project.as_ref().and_then(|p| p.language_ids().first().cloned()).unwrap_or_default();
    app.start_cell_edit(first, lang);
    run(&ctx, &mut app, 2);
    app.commit_cell_edit();

    // A table with an unrecognized column opens on the column assignment.
    std::fs::create_dir_all(&tmp).unwrap();
    let csv = tmp.join("import.csv");
    std::fs::write(&csv, "Key;German [de];Übersetzung FR;Screenshot\nhello;Hallo;Bonjour;\n").unwrap();
    let p = app.project.as_ref().unwrap();
    let import_columns = ImportDialog::new(csv.clone(), p).unwrap();
    assert_eq!(import_columns.tab, ImportTab::Columns);
    let import_options = ImportDialog { tab: ImportTab::Options, ..ImportDialog::new(csv, p).unwrap() };
    let import_xliff = ImportDialog::new(tmp.join("import.xlf"), p).unwrap();
    assert!(import_xliff.columns.is_none());

    let dialogs = [
        Dialog::About,
        Dialog::Languages { add: String::new(), remove: None },
        Dialog::AddSource { files: vec![tmp.join("x.json")], original: "en".into() },
        Dialog::RemoveSource(0),
        Dialog::Confirm { then: Action::Exit },
        Dialog::TmTranslate(TmDialog { overwrite: false, fuzzy: true, only_view: false, only_lang: false }),
        Dialog::Deepl(DeeplDialog::new(&app)),
        Dialog::Chat(Box::new(crate::chat_ui::ChatDialog::new(&app))),
        Dialog::Settings(Box::new(SettingsDialog {
            deepl: KeyState::known(Some(("0123…cdef:fx".into(), KeySource::Environment))),
            ..SettingsDialog::new(&app.settings, SettingsTab::TranslationProviders)
        })),
        Dialog::Settings(Box::new(SettingsDialog {
            deepl: KeyState::known(None),
            ..SettingsDialog::new(
                &Settings { deepl: DeeplSettings { endpoint: "no url".into(), ..Default::default() }, ..Settings::default() },
                SettingsTab::TranslationProviders,
            )
        })),
        Dialog::Pseudo(PseudoDialog { lang: "qps".into(), options: app.settings.pseudo.clone(), overwrite: false }),
        Dialog::Copy(CopyDialog { from: None, lang: "de".into(), rows: app.rows.clone(), targets: CopyTargets { empty: 2, translated: 5 }, overwrite: true }),
        Dialog::Copy(CopyDialog {
            from: Some("en".into()),
            lang: "de".into(),
            rows: app.rows.clone(),
            targets: CopyTargets { empty: 0, translated: 0 },
            overwrite: false,
        }),
        Dialog::ClearColumn(ClearColumnDialog { lang: "de".into(), rows: app.rows.clone(), selection: false }),
        Dialog::ClearColumn(ClearColumnDialog { lang: "de".into(), rows: app.rows[..2].to_vec(), selection: true }),
        Dialog::Settings(Box::new(SettingsDialog::new(&app.settings, SettingsTab::General))),
        Dialog::Export(ExportDialog {
            path: tmp.join("export.xlsx"),
            langs: vec![("de".into(), true)],
            only_view: false,
            original_column: true,
            status_columns: true,
            comment_columns: true,
            row_status_column: true,
            row_comment_column: true,
            max_chars_column: true,
            include_locked: true,
            label_lang: Some(Lang::EN),
            screenshots: susi_core::exchange::ScreenshotExport::Embed,
            column_order: Vec::new(),
            tab: ExportTab::Options,
        }),
        // The columns of a table in another order than the default one, more than the list shows at once.
        Dialog::Export(ExportDialog {
            row_status_column: true,
            max_chars_column: true,
            label_lang: Some(Lang::DE),
            column_order: vec![susi_core::exchange::Column::RowComment, susi_core::exchange::Column::Context],
            tab: ExportTab::Columns,
            ..ExportDialog::new(tmp.join("export.xlsx"), app.project.as_ref().unwrap().language_ids(), &app.settings)
        }),
        // All project languages, partly selected: the language grid scrolls, "All languages" is indeterminate.
        Dialog::Export(ExportDialog {
            path: tmp.join("export.csv"),
            langs: app.project.as_ref().unwrap().language_ids().into_iter().enumerate().map(|(i, l)| (l, i % 2 == 0)).collect(),
            only_view: true,
            // A table without the original shows a hint.
            original_column: false,
            status_columns: false,
            comment_columns: false,
            row_status_column: false,
            row_comment_column: false,
            max_chars_column: false,
            include_locked: false,
            label_lang: None,
            screenshots: susi_core::exchange::ScreenshotExport::None,
            column_order: Vec::new(),
            tab: ExportTab::Options,
        }),
        Dialog::Import(import_columns),
        Dialog::Import(import_options),
        Dialog::Import(import_xliff),
        Dialog::WorkflowFetch(FetchDialog {
            save_first: true,
            pending: true,
            advanced: true,
            branch: "main".into(),
            commit: String::new(),
            branches: vec!["main".into(), "release".into()],
            workflows: workflows(),
            workflow: 0,
        }),
        Dialog::WorkflowSave(SaveDialog {
            message: "Translations".into(),
            prefix: "fix".into(),
            ci_skip: true,
            build: true,
            branch: String::new(),
            new_branch: true,
            files: vec!["l10n/app.slp".into()],
            advanced: true,
        }),
        Dialog::WorkflowPublish(PublishDialog {
            title: "Translations".into(),
            description: "Please review".into(),
            reviewers: "anna; ben".into(),
            target: "main".into(),
            squash: true,
            remove_source_branch: true,
            advanced: true,
            save: None,
            build: true,
            branches: vec!["main".into()],
            github: false,
        }),
        Dialog::WorkflowPublish(PublishDialog {
            title: "Translations".into(),
            description: String::new(),
            reviewers: "octo/translators".into(),
            target: "main".into(),
            squash: false,
            remove_source_branch: false,
            advanced: true,
            save: None,
            build: false,
            branches: vec!["main".into()],
            github: true,
        }),
        Dialog::WorkflowToken(TokenDialog { server: "https://gitlab.example.com (group/app)".into(), token: String::new(), has_token: true, github: false }),
        Dialog::WorkflowToken(TokenDialog { server: "https://github.com (octo/app)".into(), token: String::new(), has_token: false, github: true }),
        Dialog::Screenshots,
    ];
    for d in dialogs {
        app.dialog = Some(d);
        assert!(crate::help::TOPICS.contains(&crate::help::topic(&app)), "help page of a dialog not in TOPICS");
        run(&ctx, &mut app, 2);
        assert!(app.dialog.is_some(), "dialog closed without user interaction");
    }
    app.actions.push(Action::SourceProperties(0));
    run(&ctx, &mut app, 2);

    assert!(!app.dirty, "rendering alone must not modify the project");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn screenshots_of_rows() {
    use crate::shots::ShotCmd;
    use susi_core::screenshots::{Area, Link, ScreenshotStore, solid_png};
    let tmp = std::env::temp_dir().join(format!("susi-gui-shots-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, "en");
    app.refresh_rows();
    let (first, second) = (app.rows[0].clone(), app.rows[1].clone());
    // A project without a file has no screenshots.
    app.paste_image(&egui::ColorImage::new([2, 2], vec![egui::Color32::RED; 4]));
    assert!(app.shots.is_none() && !app.dirty);

    // Give the project a file (it is never saved here) with a screenshot linked to the first row.
    let slp = tmp.join("demo.slp");
    let mut store = ScreenshotStore::new(&slp);
    store.add_bytes(&solid_png(320, 200, [200, 210, 220]), Some("main"), Some("Main window")).unwrap();
    let p = app.project.as_mut().unwrap();
    p.path = Some(slp.clone());
    store.link("main", [Link::to_row(p, &first, Area::parse("20,30,100,20"))]).unwrap();
    store.save().unwrap();
    app.load_screenshots();
    assert!(app.shot_index.has(&first) && !app.shot_index.has(&second));

    app.select(first.clone());
    app.show_tab(BottomTab::Screenshots);
    run(&ctx, &mut app, 3);
    assert_eq!(app.shot_ui.texture_count(), 1, "image shown");

    app.filter.screenshot = Some(true);
    app.refresh_rows();
    assert_eq!(app.rows, std::slice::from_ref(&first));
    app.filter.screenshot = Some(false);
    app.refresh_rows();
    assert!(!app.rows.contains(&first) && app.rows.contains(&second));
    app.filter = crate::app::FilterState::default();
    app.refresh_rows();

    // A marked area replaces the stored one.
    app.actions.push(Action::Screenshot(ShotCmd::SetArea("main".into(), Area::parse("1,2,30,10"))));
    run(&ctx, &mut app, 1);
    assert!(app.dirty);
    let shots = app.shots.as_ref().unwrap();
    assert_eq!(shots.links_of(&app.shot_index, &first)[0].1.area, Area::parse("1,2,30,10"));

    // Pasted images and added files are linked to the selected row.
    app.select(second.clone());
    app.paste_image(&egui::ColorImage::new([4, 3], vec![egui::Color32::BLUE; 12]));
    let file = tmp.join("dialog.png");
    std::fs::write(&file, solid_png(10, 10, [0, 0, 0])).unwrap();
    app.add_screenshot_files(&[file], std::slice::from_ref(&first));
    let shots = app.shots.as_ref().unwrap();
    assert_eq!(shots.len(), 3);
    assert_eq!((shots.links_of(&app.shot_index, &second).len(), shots.links_of(&app.shot_index, &first).len()), (1, 2));
    assert!(app.tab_shown(BottomTab::Screenshots));

    app.dialog = Some(Dialog::Screenshots);
    run(&ctx, &mut app, 2);
    assert!(app.dialog.is_some());
    // Removing the screenshot also removes its marker.
    app.actions.push(Action::Screenshot(ShotCmd::Remove("main".into())));
    run(&ctx, &mut app, 1);
    assert_eq!(app.shots.as_ref().unwrap().links_of(&app.shot_index, &first).len(), 1);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The standard workflow and one for a release.
fn workflows() -> Vec<susi_workflow::WorkflowItem> {
    let item = |id: Option<&str>, label: &str, description: &str, base: &str| susi_workflow::WorkflowItem {
        id: id.map(Into::into),
        label: label.into(),
        description: description.into(),
        base_branch: base.into(),
        selected: id.is_none(),
    };
    vec![item(None, "Standard", "", "main"), item(Some("rc"), "Release 2.4", "Only corrections for the release", "rc/2.4")]
}

/// The branch follows the workflow chosen in the dialog, unless the user picked one.
#[test]
fn workflow_in_the_fetch_dialog() {
    use crate::workflow_ui::Command;
    let dialog = || FetchDialog {
        save_first: false,
        pending: false,
        advanced: false,
        branch: "main".into(),
        commit: String::new(),
        branches: vec!["main".into(), "rc/2.4".into(), "topic".into()],
        workflows: workflows(),
        workflow: 0,
    };
    let command = |d: &FetchDialog| {
        let Command::Fetch { opts, workflow } = d.command() else { panic!("not a fetch") };
        (workflow, opts.branch)
    };
    let mut d = dialog();
    assert_eq!(command(&d), (None, None), "an unchanged workflow is not stored");
    d.choose(1);
    assert_eq!((d.branch.as_str(), command(&d)), ("rc/2.4", (Some("rc".into()), None)));
    d.choose(0);
    assert_eq!((d.branch.as_str(), command(&d)), ("main", (None, None)));
    d.branch = "topic".into();
    d.choose(1);
    assert_eq!(command(&d), (Some("rc".into()), Some("topic".into())), "the picked branch wins");

    // Back to the standard workflow, chosen on purpose.
    let mut d = dialog();
    for w in &mut d.workflows {
        w.selected = !w.selected;
    }
    assert_eq!(command(&d).0.as_deref(), Some("standard"));
}

/// The sources of the user interface.
const UI_SOURCES: [&str; 9] = [
    include_str!("panels.rs"),
    include_str!("grid.rs"),
    include_str!("bottom.rs"),
    include_str!("dialogs.rs"),
    include_str!("app.rs"),
    include_str!("actions.rs"),
    include_str!("workflow_ui.rs"),
    include_str!("shots.rs"),
    include_str!("data_ui.rs"),
];

/// Every symbol used in the UI sources must exist in egui's built-in fonts, otherwise it renders as an empty box.
#[test]
fn all_ui_glyphs_exist_in_default_fonts() {
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
    out.textures_delta.clear();
    let sources = UI_SOURCES;
    // Translations are shown in the same fonts.
    let i18n = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/core/src/i18n");
    let mut catalogs = Vec::new();
    for e in std::fs::read_dir(&i18n).unwrap().flatten() {
        if e.path().extension().is_some_and(|x| x == "tsv") {
            catalogs.push(std::fs::read_to_string(e.path()).unwrap());
        }
    }
    assert!(!catalogs.is_empty(), "no catalogs in {}", i18n.display());
    let font = egui::FontId::proportional(14.0);
    let mut missing: Vec<char> = sources
        .iter()
        .copied()
        .chain(catalogs.iter().map(String::as_str))
        .flat_map(str::chars)
        .filter(|c| !c.is_ascii() && !c.is_whitespace())
        .filter(|&c| !ctx.fonts_mut(|f| f.has_glyph(&font, c)))
        .collect();
    missing.sort_unstable();
    missing.dedup();
    let list: Vec<String> = missing.iter().map(|c| format!("{c} U+{:04X}", u32::from(*c))).collect();
    assert!(missing.is_empty(), "glyphs missing in default fonts: {}", list.join(", "));
}

/// The icons are Lucide icons (`icons`): the UI sources use no symbols of the fonts (arrows, shapes,
/// pictographs, emoji) as icons.
#[test]
fn ui_uses_no_font_symbols_as_icons() {
    let symbol = |c: char| matches!(u32::from(c), 0x2190..=0x2BFF | 0x1F000..=0x1FFFF | 0xE000..=0xF8FF);
    let mut found: Vec<char> = UI_SOURCES.iter().flat_map(|s| s.chars()).filter(|&c| symbol(c)).collect();
    found.sort_unstable();
    found.dedup();
    assert!(found.is_empty(), "symbols in the UI sources: {found:?}");
}

/// Changing the interface language takes effect immediately (texts are translated at render time).
#[test]
fn switches_ui_language() {
    let ctx = egui::Context::default();
    let settings = Settings { ui_language: "en".into(), ..Settings::default() };
    let mut app = SusiApp::with_settings(&ctx, settings, None);
    run(&ctx, &mut app, 1);
    assert_eq!(app.ui_lang, Lang::EN);
    assert_eq!(BottomTab::Output.label(), "Output");

    app.settings.ui_language = "de".into();
    app.apply_ui_language();
    run(&ctx, &mut app, 1);
    assert_eq!(app.ui_lang, Lang::DE);
    assert_eq!(BottomTab::Output.label(), "Ausgabe");
    assert_eq!(BottomTab::Statistics.label(), "Statistik");

    app.settings.ui_language = "en".into();
    app.apply_ui_language();
    run(&ctx, &mut app, 1);
    assert_eq!(BottomTab::Output.label(), "Output");
}
/// Turns the mouse wheel horizontally over `pos` for a few frames.
fn wheel_left(ctx: &egui::Context, app: &mut SusiApp, pos: egui::Pos2) {
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(-300.0, 0.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    };
    for _ in 0..10 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 860.0))),
            events: vec![egui::Event::PointerMoved(pos), wheel.clone()],
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.frame(ui));
        out.textures_delta.clear();
    }
    run(ctx, app, 5);
}

/// The sheet with all languages is wider than the window and must scroll horizontally.
#[test]
fn sheet_scrolls_horizontally() {
    let tmp = std::env::temp_dir().join(format!("susi-gui-hscroll-{}", std::process::id()));
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, "en");
    app.all_langs = true;
    run(&ctx, &mut app, 2);
    wheel_left(&ctx, &mut app, egui::pos2(700.0, 400.0));
    assert!(app.grid_offset.x > 100.0, "sheet did not scroll horizontally: {:?}", app.grid_offset);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Bottom panel lists fill the view by default and scroll horizontally once a column is widened.
#[test]
fn bottom_list_scrolls_horizontally() {
    let tmp = std::env::temp_dir().join(format!("susi-gui-list-hscroll-{}", std::process::id()));
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, "en");
    app.show_tab(BottomTab::Output);
    let pos = egui::pos2(700.0, 760.0);
    run(&ctx, &mut app, 2);
    wheel_left(&ctx, &mut app, pos);
    assert_eq!(app.list_offset.x, 0.0, "list wider than the view by default");
    ctx.data_mut(|d| d.insert_temp(crate::list::widths_id("log"), vec![None, None, Some(3000.0_f32)]));
    run(&ctx, &mut app, 2);
    wheel_left(&ctx, &mut app, pos);
    assert!(app.list_offset.x > 100.0, "list did not scroll horizontally: {:?}", app.list_offset);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Renders a frame with the input `events` and returns what it hands to the platform: the
/// accessibility tree (if enabled) and commands such as a text for the clipboard.
fn frame_output(ctx: &egui::Context, app: &mut SusiApp, events: Vec<egui::Event>) -> egui::PlatformOutput {
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 860.0))), events, ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| app.frame(ui));
    out.textures_delta.clear();
    out.platform_output
}

/// Center of the widget with the text `text` in the accessibility tree of a frame: the label of a
/// button, the value of a label.
fn widget_center(out: &egui::PlatformOutput, text: &str) -> Option<egui::Pos2> {
    let nodes = &out.accesskit_update.as_ref()?.nodes;
    let b = nodes.iter().find(|(_, n)| n.label() == Some(text) || n.value() == Some(text))?.1.bounds()?;
    Some(egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32))
}

/// Right-clicks the list entry with the cell `cell` and chooses *Copy* in its context menu.
/// Returns the text put on the clipboard.
fn copy_list_entry(ctx: &egui::Context, app: &mut SusiApp, cell: &str) -> Option<String> {
    let click = |app: &mut SusiApp, pos: egui::Pos2, button: egui::PointerButton| {
        let press = |pressed| egui::Event::PointerButton { pos, button, pressed, modifiers: Default::default() };
        let mut commands = Vec::new();
        for event in [egui::Event::PointerMoved(pos), press(true), press(false)] {
            commands.extend(frame_output(ctx, app, vec![event]).commands);
        }
        commands
    };
    let entry = widget_center(&frame_output(ctx, app, Vec::new()), cell)?;
    click(app, entry, egui::PointerButton::Secondary);
    let item = widget_center(&frame_output(ctx, app, Vec::new()), "Copy")?;
    click(app, item, egui::PointerButton::Primary).into_iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(text) => Some(text),
        _ => None,
    })
}

/// An entry of the output log or of the validation results is copied with its context menu: the
/// clipboard gets the columns of the entry as the list shows them, separated by tabs.
#[test]
fn list_entries_are_copied_to_the_clipboard() {
    use susi_core::validate::Severity;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");

    app.log.clear();
    app.info("Something happened");
    app.warn("A file could not be read");
    app.show_tab(BottomTab::Output);
    run(&ctx, &mut app, 2);
    let want = format!("{}\tWarning\tA file could not be read", app.log[1].time);
    assert_eq!(copy_list_entry(&ctx, &mut app, "A file could not be read"), Some(want));
    let want = format!("{}\tInformation\tSomething happened", app.log[0].time);
    assert_eq!(copy_list_entry(&ctx, &mut app, "Something happened"), Some(want));

    app.actions.push(Action::Validate { missing: true });
    run(&ctx, &mut app, 2);
    assert!(app.tab_shown(BottomTab::Validation) && !app.issues.is_empty());
    // A single finding, so that its context stands in one entry only.
    app.issues.truncate(1);
    let is = app.issues[0].clone();
    let severity = match is.severity {
        Severity::Error => "Error",
        Severity::Warning => "Warning",
    };
    let context = format!("{}: {}", is.source, is.context);
    let want = [severity, is.kind.label(), is.lang.as_str(), context.as_str(), is.message.as_str()].join("\t");
    assert_eq!(copy_list_entry(&ctx, &mut app, &context), Some(want));
    assert_eq!(app.issues.len(), 1, "copying leaves the finding where it is");
}

/// Panes of the dock: closed panes open again where they belong, a tab requested while the dock
/// draws opens after it, and the layout is saved next to the window geometry.
#[test]
fn dock_panes_open_again_and_are_restored() {
    use crate::dock::{self, Pane};
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");
    run(&ctx, &mut app, 2);
    for tab in BottomTab::ALL {
        app.show_tab(tab);
        run(&ctx, &mut app, 2);
        assert!(app.tab_shown(tab), "{tab:?}");
    }

    app.dock.remove_tab(&Pane::Tree);
    app.dock.remove_tab(&Pane::Bottom(BottomTab::Output));
    run(&ctx, &mut app, 1);
    let closed = app.dock.clone();
    app.show_tab(BottomTab::Output);
    assert!(app.tab_shown(BottomTab::Output));
    assert_eq!(app.dock.group_tabs(&Pane::Bottom(BottomTab::Output)).len(), BottomTab::ALL.len(), "beside the other output tabs");
    dock::reveal(&mut app.dock, Pane::Tree);
    assert_eq!(app.dock.group_tabs(&Pane::Tree), [Pane::Tree], "own pane");
    app.dock.remove_tab(&Pane::Filter);
    dock::reveal(&mut app.dock, Pane::Filter);
    assert_eq!(app.dock.group_tabs(&Pane::Filter), [Pane::Filter], "own pane");
    // Without any output tab, the requested one opens in a pane of its own.
    let all = app.dock.clone();
    app.dock.retain(|p| !matches!(p, Pane::Bottom(_)));
    app.show_tab(BottomTab::Search);
    assert_eq!(app.dock.group_tabs(&Pane::Bottom(BottomTab::Search)), [Pane::Bottom(BottomTab::Search)]);
    assert!(app.tab_shown(BottomTab::Search));
    app.dock = all;

    // A request from a pane (the dock is taken out of the app meanwhile) waits for the dock.
    let layout = std::mem::take(&mut app.dock);
    app.show_tab(BottomTab::Statistics);
    app.dock = layout;
    run(&ctx, &mut app, 1);
    assert!(app.tab_shown(BottomTab::Statistics) && app.dock_requests.is_empty());

    // Saved next to the window geometry and read back on the next start.
    #[derive(Default)]
    struct Mem(std::collections::HashMap<String, String>);
    impl eframe::Storage for Mem {
        fn get_string(&self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn set_string(&mut self, key: &str, value: String) {
            self.0.insert(key.into(), value);
        }
        fn remove_string(&mut self, key: &str) {
            self.0.remove(key);
        }
        fn flush(&mut self) {}
    }
    let mut storage = Mem::default();
    let default = dock::default_layout().to_node();
    assert_eq!(dock::load(&storage).to_node(), default);
    app.dock = closed.clone();
    eframe::App::save(&mut app, &mut storage);
    assert_eq!(dock::load(&storage).to_node(), closed.to_node());
    // An unreadable layout, or one without the sheet, is replaced by the default.
    app.dock.remove_tab(&Pane::Sheet);
    eframe::App::save(&mut app, &mut storage);
    assert_eq!(dock::load(&storage).to_node(), default);
    eframe::Storage::set_string(&mut storage, "dock_layout", "broken".into());
    assert_eq!(dock::load(&storage).to_node(), default);
}

/// Renders a frame with the mouse pointer at `pos` (it stays there in the following frames).
fn pointer_at(ctx: &egui::Context, app: &mut SusiApp, pos: egui::Pos2) {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 860.0))),
        events: vec![egui::Event::PointerMoved(pos)],
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.frame(ui));
    out.textures_delta.clear();
    run(ctx, app, 1);
}

/// `F1` refers to the pane under the mouse pointer; in the output area to the tab shown there, as
/// several output tabs can be visible at once. Their titles count the findings.
#[test]
fn help_refers_to_the_pane_under_the_pointer() {
    use crate::help::Area;
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");
    run(&ctx, &mut app, 2);
    // The default layout in a 1400 × 860 window: tree, sheet and filter bar side by side, below
    // them the output tabs; menu, toolbar and status bar are the window.
    let cases = [
        (egui::pos2(100.0, 300.0), Area::Tree),
        (egui::pos2(700.0, 300.0), Area::Sheet),
        (egui::pos2(1300.0, 300.0), Area::Filter),
        (egui::pos2(700.0, 750.0), Area::Output(BottomTab::Output)),
        (egui::pos2(700.0, 10.0), Area::Window),
        (egui::pos2(700.0, 850.0), Area::Window),
    ];
    for (pos, area) in cases {
        pointer_at(&ctx, &mut app, pos);
        assert_eq!(app.help_area, area, "{pos:?}");
    }

    app.actions.push(Action::Validate { missing: true });
    run(&ctx, &mut app, 2);
    assert!(app.tab_shown(BottomTab::Validation) && !app.issues.is_empty());
    assert_eq!(crate::bottom::tab_label(&app, BottomTab::Validation), format!("Validation results ({})", app.issues.len()));
    assert_eq!(crate::bottom::tab_label(&app, BottomTab::Search), "Search results");
    pointer_at(&ctx, &mut app, egui::pos2(700.0, 750.0));
    assert_eq!(app.help_area, Area::Output(BottomTab::Validation));
    assert_eq!(crate::help::topic(&app), "validation");
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

/// Pictures and binary data: cell texts, the editor tab with previews, loading, linking and
/// unlinking files, linked files read again on scan, the source option.
#[test]
fn custom_data_rows() {
    use crate::data_ui::{self, DataCmd};
    let tmp = std::env::temp_dir().join(format!("susi-gui-custom-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/projects/custom-data"), &tmp);
    let slp_path = tmp.join("app.slp");
    std::fs::copy(tmp.join("sisulizer").join("translated.slp"), &slp_path).unwrap();
    let ctx = egui::Context::default();
    let settings = Settings { tm_path: Some(tmp.join("tm.tmx")), ui_language: "en".into(), ..Settings::default() };
    let mut app = SusiApp::with_settings(&ctx, settings, None);
    let mut project = slp::load(&slp_path).unwrap();
    project.path = None;
    app.set_project(project);
    // Linked files are relative to the project (set after set_project, which records recent files).
    app.project.as_mut().unwrap().path = Some(slp_path.clone());
    run(&ctx, &mut app, 2);
    let find = |app: &SusiApp, id: &str| {
        let p = app.project.as_ref().unwrap();
        p.rows().into_iter().find(|r| p.row(r).unwrap().id() == id).unwrap()
    };
    let (logo, icon, bytes) = (find(&app, "Logo"), find(&app, "AppIcon"), find(&app, "FileBytes"));
    let row = |app: &SusiApp, r: &susi_core::model::RowRef| app.project.as_ref().unwrap().row(r).unwrap().clone();
    assert_eq!(data_ui::cell_text(&row(&app, &logo), None), "PNG 16 × 8");
    assert_eq!(data_ui::cell_text(&row(&app, &logo), Some("de")), "PNG 16 × 8");
    assert!(data_ui::linked(&row(&app, &logo), "de") && !data_ui::linked(&row(&app, &icon), "de"));
    assert_eq!(data_ui::cell_text(&row(&app, &bytes), None), "Binary data");

    // Editing a data cell opens the editor tab with both pictures; binary data as hex dump.
    app.select(logo.clone());
    app.lang = Some("de".into());
    app.actions.push(Action::EditCell);
    run(&ctx, &mut app, 2);
    assert!(app.cell_edit.is_none());
    assert!(app.tab_shown(BottomTab::Editor));
    assert_eq!(app.data_ui.texture_count(), 2);
    app.select(bytes);
    run(&ctx, &mut app, 2);

    // Loading a linked file, removing the link; a changed linked file is read again on scan.
    app.select(icon.clone());
    data_ui::load_file(&mut app, &icon, "de", &tmp.join("de").join("logo.png"), true);
    assert!(app.dirty);
    assert_eq!(row(&app, &icon).translation("de").unwrap().linked_file(), Some("de\\logo.png"));
    app.actions.push(Action::Data(DataCmd::Unlink));
    run(&ctx, &mut app, 1);
    assert_eq!(row(&app, &icon).translation("de").unwrap().linked_file(), None);
    let new_logo = std::fs::read(tmp.join("de").join("file.png")).unwrap();
    std::fs::write(tmp.join("de").join("logo.png"), &new_logo).unwrap();
    app.actions.push(Action::Scan);
    run(&ctx, &mut app, 2);
    assert_eq!(row(&app, &logo).translation_bytes("de"), Some(new_logo));
    assert!(app.log.iter().any(|l| l.message.contains("Translation read from its changed linked file: Logo/Logo (de)")));

    // The source properties of a .resx offer the excluded data types.
    app.actions.push(Action::SourceProperties(0));
    run(&ctx, &mut app, 2);
    assert!(matches!(&app.dialog, Some(Dialog::SourceProps(d)) if d.excluded.is_some()));
    app.dialog = None;
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The project file changed by another program (susi-cli, MCP, Sisulizer): the user is asked once
/// per version and warned about unsaved changes; reloading keeps tree node and selected row. Own
/// saves, a file rewritten with the same content and a vanished file do not ask.
#[test]
fn project_file_changed_by_another_program() {
    use std::time::{Duration, Instant, SystemTime};
    use susi_core::model::NodeRef;
    use susi_core::status::TranslationStatus;

    use crate::watch;
    let tmp = std::env::temp_dir().join(format!("susi-gui-watch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let slp_path = tmp.join("demo.slp");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/projects/demo-ui/susi/demo.slp"), &slp_path).unwrap();
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, "en");
    // Set after set_project, which records recent files in the user's settings.
    app.project.as_mut().unwrap().path = Some(slp_path.clone());
    run(&ctx, &mut app, 2);
    assert!(app.dialog.is_none(), "unchanged file reported");

    let row = app.rows[0].clone();
    let p = app.project.as_ref().unwrap();
    let lang = p.language_ids().into_iter().find(|l| l != p.original_lang(&row)).unwrap();
    let source = NodeRef { source: row.source, path: Vec::new() };
    app.select(row.clone());
    app.tree = Some(source.clone());
    let text = |app: &SusiApp| app.project.as_ref().unwrap().row(&row).unwrap().text(&lang).map(str::to_string);
    let external = |s: &str| {
        let mut p = slp::load(&slp_path).unwrap();
        p.row_mut(&row).unwrap().set_translation(&lang, s, TranslationStatus::Translated);
        slp::save(&mut p, &slp_path).unwrap();
    };

    // The background thread notices the change and wakes the UI.
    external("Extern 1");
    let start = Instant::now();
    while app.dialog.is_none() && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
        run(&ctx, &mut app, 1);
    }
    assert!(matches!(app.dialog, Some(Dialog::Reload)), "change not detected");
    assert!(!app.has_unsaved_changes());
    run(&ctx, &mut app, 1);
    app.dialog = None;
    app.reload();
    assert_eq!(text(&app).as_deref(), Some("Extern 1"));
    assert!(!app.dirty);
    assert_eq!(app.selected.as_ref(), Some(&row));
    assert_eq!(app.tree.as_ref(), Some(&source));
    assert!(app.log.iter().any(|l| l.message.starts_with("Project reloaded:")));

    // An open cell edit with a changed text counts as unsaved.
    app.start_cell_edit(row.clone(), lang.clone());
    assert!(!app.has_unsaved_changes());
    app.cell_edit.as_mut().unwrap().text.push('!');
    assert!(app.has_unsaved_changes());
    app.cell_edit = None;

    // Unsaved changes: the dialog warns. "Don't reload" keeps them and is not asked again for this version.
    app.write_translation(&row, &lang, "Mine");
    external("Extern change 2");
    watch::check(&mut app);
    assert!(matches!(app.dialog, Some(Dialog::Reload)));
    assert!(app.has_unsaved_changes());
    run(&ctx, &mut app, 1);
    app.dialog = None;
    watch::check(&mut app);
    assert!(app.dialog.is_none(), "asked twice for the same version");
    assert_eq!(text(&app).as_deref(), Some("Mine"));
    assert!(app.dirty);

    // Own save, then the same content with another modification time: nothing to ask.
    assert!(app.save());
    watch::check(&mut app);
    assert!(app.dialog.is_none(), "own save reported");
    let file = std::fs::File::options().write(true).open(&slp_path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)).unwrap();
    drop(file);
    watch::check(&mut app);
    assert!(app.dialog.is_none(), "touched file reported");

    // A vanished file is reported once in the output; back with the same content, nothing to ask.
    let saved = std::fs::read(&slp_path).unwrap();
    std::fs::remove_file(&slp_path).unwrap();
    watch::check(&mut app);
    watch::check(&mut app);
    assert_eq!(app.log.iter().filter(|l| l.message.starts_with("The project file no longer exists")).count(), 1);
    std::fs::write(&slp_path, &saved).unwrap();
    watch::check(&mut app);
    assert!(app.dialog.is_none(), "restored file reported");
    drop(app);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Translating with DeepL runs in the background; its errors reach the output, nothing is written.
#[test]
fn deepl_translation_in_the_background() {
    let tmp = std::env::temp_dir().join(format!("susi-gui-deepl-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, "en");
    // No server listens there: the connection fails.
    app.deepl.client = Some(std::sync::Arc::new(susi_deepl::Client::with_url("0123456789abcdef:fx", "http://127.0.0.1:1")));
    let langs = app.project.as_ref().unwrap().target_languages();
    let (lang, other) = (langs[1].clone(), langs[2].clone());
    app.lang = Some(lang.clone());
    app.refresh_rows();

    let wait = |app: &mut SusiApp| {
        assert!(app.deepl.job.is_some(), "the request runs in the background");
        for _ in 0..1000 {
            run(&ctx, app, 1);
            if app.deepl.job.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(app.deepl.job.is_none(), "the request should have ended");
        let failed = app.log.iter().filter(|e| e.message.contains("Connection to DeepL failed")).count();
        app.log.clear();
        failed
    };

    // Translation menu: only the current language by default.
    app.actions.push(Action::DeeplTranslate);
    run(&ctx, &mut app, 2);
    assert_eq!(crate::help::topic(&app), "machine-translation");
    let Some(Dialog::Deepl(mut d)) = app.dialog.take() else { panic!("the DeepL dialog should be open") };
    assert!(d.sel.only_lang && !d.sel.only_view && d.sel.lang == lang);
    d.sel.overwrite = true;
    d.sel.tm_first = false;
    crate::deepl_ui::start(&mut app, &d);
    assert_eq!(wait(&mut app), 1);

    // Column menu: the visible rows of that column.
    app.actions.push(Action::DeeplColumn(Some(other.clone())));
    run(&ctx, &mut app, 2);
    let Some(Dialog::Deepl(d)) = app.dialog.take() else { panic!("the DeepL dialog should be open") };
    assert!(d.sel.only_lang && d.sel.only_view && d.sel.lang == other);

    // Row menu, context menu: the selected cells at once, also those with a translation.
    let row = app.rows[0].clone();
    app.select(row);
    app.actions.push(Action::DeeplCells);
    run(&ctx, &mut app, 1);
    assert_eq!(wait(&mut app), 1);
    assert!(!app.dirty, "nothing was translated");

    // Key and endpoint are on the options tab "Translation providers".
    app.actions.push(Action::ProviderSettings);
    run(&ctx, &mut app, 2);
    assert_eq!(crate::help::topic(&app), "machine-translation");
    assert!(matches!(&app.dialog, Some(Dialog::Settings(s)) if s.tab == SettingsTab::TranslationProviders));
    let _ = std::fs::remove_dir_all(&tmp);
}

/// The text fields of the editor share the visible height of the tab: the editor fills it
/// without scrolling, in a low and in a high bottom panel. Long texts scroll inside their fields
/// and the right column on its own, so they do not make the editor taller than the tab.
#[test]
fn editor_fills_the_height_of_the_tab() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");
    app.refresh_rows();
    app.lang = app.project.as_ref().and_then(|p| p.target_languages().get(1).cloned());
    let (row, lang) = (app.rows[0].clone(), app.lang.clone().unwrap());
    app.select(row.clone());
    let long: String = (1..=200).map(|i| format!("Line {i} of a long text\n")).collect();
    for text in [None, Some(long.as_str())] {
        if let Some(text) = text {
            app.write_translation(&row, &lang, text);
            app.project.as_mut().and_then(|p| p.row_mut(&row)).unwrap().set_note(text);
        }
        for height in [160.0, 320.0, 640.0] {
            let mut used = 0.0;
            let mut out = Default::default();
            for _ in 0..2 {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 860.0))), ..Default::default() };
                let mut o = ctx.run_ui(input, |ui| used = ui.scope(|ui| crate::bottom::editor(&mut app, ui, height)).response.rect.height());
                o.textures_delta.clear();
                out = o.platform_output;
            }
            assert!(used <= height && used > height - 8.0, "panel {height}, long text {}: editor {used}", text.is_some());
            // The original (short) and the translation field are equally high: the content of the
            // translation field is taller only if its text is long.
            let fields: Vec<f32> = out
                .accesskit_update
                .expect("accessibility tree")
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == egui::accesskit::Role::MultilineTextInput)
                .filter_map(|(_, n)| n.bounds())
                .map(|b| b.height() as f32)
                .collect();
            assert_eq!(fields.len(), 4, "{fields:?}");
            if text.is_none() {
                assert!(fields.iter().all(|h| (h - fields[0]).abs() < 0.5), "panel {height}: {fields:?}");
            } else {
                assert!(fields.iter().filter(|h| **h > height).count() == 2, "panel {height}: {fields:?}");
            }
        }
    }
}

/// A long text scrolls inside its field with the mouse wheel; the field of the next cell starts at
/// the top again.
#[test]
fn editor_fields_scroll_from_the_top_for_every_cell() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");
    app.refresh_rows();
    app.lang = app.project.as_ref().and_then(|p| p.target_languages().get(1).cloned());
    let lang = app.lang.clone().unwrap();
    let long: String = (1..=200).map(|i| format!("Line {i} of a long text\n")).collect();
    for row in &app.rows[..2].to_vec() {
        app.write_translation(row, &lang, &long);
    }
    app.select(app.rows[0].clone());
    // Top of the translation (its text field, taller than the field's scroll area) after a frame
    // with `events`.
    let frame = |app: &mut SusiApp, events: Vec<egui::Event>| {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 860.0))), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| crate::bottom::editor(app, ui, 320.0));
        out.textures_delta.clear();
        let nodes = out.platform_output.accesskit_update.expect("accessibility tree").nodes;
        let b = nodes.iter().find(|(_, n)| n.value().is_some_and(|v| v.starts_with("Line 1 of"))).and_then(|(_, n)| n.bounds()).expect("translation");
        egui::pos2(b.x0 as f32 + 40.0, b.y0 as f32)
    };
    frame(&mut app, Vec::new());
    let top = frame(&mut app, Vec::new());
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -300.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    };
    let over = top + egui::vec2(0.0, 20.0);
    let mut scrolled = top;
    for _ in 0..10 {
        scrolled = frame(&mut app, vec![egui::Event::PointerMoved(over), wheel.clone()]);
    }
    // egui spreads a turn of the wheel over several frames: let it come to rest.
    frame(&mut app, vec![egui::Event::PointerGone]);
    for _ in 0..30 {
        scrolled = frame(&mut app, Vec::new());
    }
    assert!(scrolled.y < top.y - 100.0, "the translation did not scroll: {top:?} → {scrolled:?}");
    app.select(app.rows[1].clone());
    frame(&mut app, Vec::new());
    assert_eq!(frame(&mut app, Vec::new()), top, "the next cell starts at the top");
}

/// The DeepL button of the editor is as wide as its text, like *Apply* of the TM suggestions
/// (the editor's columns would stretch a button to their width).
#[test]
fn editor_buttons_are_as_wide_as_their_text() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut app = app_with_fixture(&ctx, &std::env::temp_dir(), "en");
    app.refresh_rows();
    app.lang = app.project.as_ref().and_then(|p| p.target_languages().get(1).cloned());
    app.select(app.rows[0].clone());
    let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 860.0))), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| crate::bottom::editor(&mut app, ui, 400.0));
    out.textures_delta.clear();
    let update = out.platform_output.accesskit_update.expect("accessibility tree");
    let width = update.nodes.iter().find(|(_, n)| n.label() == Some("Suggest a translation")).and_then(|(_, n)| n.bounds()).map(|b| b.width());
    // A third of the 1400 px wide editor would be about 460 px.
    assert!(width.is_some_and(|w| w < 250.0), "button width {width:?}");
}

/// Translating with a chat assistant: options, prompt, pasted answer; the dialog stays open while
/// prompts are exchanged, even after a click beside it.
#[test]
fn chat_assistant_by_copy_and_paste() {
    use crate::chat_ui;
    use susi_core::status::TranslationStatus;
    let tmp = std::env::temp_dir().join(format!("susi-gui-chat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let ctx = egui::Context::default();
    let mut app = app_with_fixture(&ctx, &tmp, "en");
    let lang = app.project.as_ref().unwrap().target_languages()[1].clone();
    app.lang = Some(lang.clone());
    app.refresh_rows();

    app.actions.push(Action::ChatTranslate);
    run(&ctx, &mut app, 2);
    assert_eq!(crate::help::topic(&app), "chat-assistant");
    let Some(Dialog::Chat(mut d)) = app.dialog.take() else { panic!("the chat dialog should be open") };
    assert!(d.sel.only_lang && d.sel.lang == lang && !d.started());
    d.sel.overwrite = true;
    d.sel.tm_first = false;
    chat_ui::start(&mut app, &mut d);
    assert!(d.started());

    // The assistant "translates" every text of the first prompt.
    let prompt = d.prompt().expect("a prompt");
    let items: Vec<String> = susi_deepl::chat::parse_answer(&prompt)
        .into_iter()
        .map(|(id, text)| serde_json::json!({ "id": id, "text": format!("CHAT {text}") }).to_string())
        .collect();
    assert!(!items.is_empty());
    d.paste(&format!("```json\n[{}]\n```", items.join(",")));
    chat_ui::take(&mut app, &mut d);
    assert!(app.dirty);
    let p = app.project.as_ref().unwrap();
    let translated = p.rows().iter().filter(|r| p.row(r).unwrap().text(&lang).is_some_and(|t| t.starts_with("CHAT "))).count();
    assert!(translated > 0);
    assert!(p.rows().iter().any(|r| p.row(r).unwrap().tstatus(&lang) == TranslationStatus::AutoTranslated));
    assert!(app.log.iter().any(|e| e.message.starts_with("Answer taken over:")), "{:?}", app.log.iter().map(|e| &e.message).collect::<Vec<_>>());

    // A click beside the started dialog does not close it (the same click closes other dialogs).
    let click_beside = |app: &mut SusiApp| {
        run(&ctx, app, 2);
        let click =
            |pressed| egui::Event::PointerButton { pos: egui::pos2(5.0, 850.0), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        for events in [vec![egui::Event::PointerMoved(egui::pos2(5.0, 850.0)), click(true)], vec![click(false)], vec![]] {
            let input =
                egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 860.0))), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.frame(ui));
            out.textures_delta.clear();
        }
    };
    app.dialog = Some(Dialog::Chat(d));
    click_beside(&mut app);
    assert!(matches!(&app.dialog, Some(Dialog::Chat(c)) if c.started()), "the exchange goes on");
    app.dialog = Some(Dialog::About);
    click_beside(&mut app);
    assert!(app.dialog.is_none(), "a click beside closes other dialogs");
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Git workflow of an open project with real git: background jobs, status bar, saving.
#[test]
fn git_workflow_of_the_open_project() {
    use crate::workflow_ui::{Command, detect, run as run_command};
    use susi_workflow::State;
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").arg("-C").arg(tmp.path()).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    git(&["init", "-q", "--bare", "-b", "main", "server.git"]);
    git(&["init", "-q", "-b", "main", "work"]);
    for (key, value) in [("user.name", "Anna"), ("user.email", "anna@example.com"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
        git(&["-C", "work", "config", key, value]);
    }
    std::fs::create_dir(work.join(".config")).unwrap();
    std::fs::write(
        work.join(".config/rudi.toml"),
        "[forge]\nprovider = \"none\"\n\n[git]\nbranch_pattern = \"l10n/{user}\"\nuser = \"Anna\"\n\n[save]\nbuild = true\n",
    )
    .unwrap();
    std::fs::write(work.join("app.json"), "{\n  \"hello\": \"Hello\"\n}\n").unwrap();
    let slp_path = work.join("app.slp");
    let mut p = susi_core::Project::new();
    p.path = Some(slp_path.clone());
    p.add_language("de");
    susi_core::ops::add_source(&mut p, &work.join("app.json"), "en").unwrap();
    slp::save(&mut p, &slp_path).unwrap();
    git(&["-C", "work", "add", "-A"]);
    git(&["-C", "work", "commit", "-q", "-m", "init"]);
    git(&["-C", "work", "remote", "add", "origin", "../server.git"]);
    git(&["-C", "work", "push", "-q", "-u", "origin", "main"]);

    let ctx = egui::Context::default();
    let settings = Settings { tm_path: Some(tmp.path().join("tm.tmx")), ui_language: "en".into(), ..Settings::default() };
    let mut app = SusiApp::with_settings(&ctx, settings, None);
    // Not `open`: it would write the settings (recent files).
    app.set_project(p);
    let finish = |app: &mut SusiApp| {
        for _ in 0..600 {
            run(&ctx, app, 1);
            if app.wf_job.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the git job does not end");
    };
    let state = |app: &SusiApp| app.workflow.as_ref().unwrap().status.as_ref().map(|s| (s.state, s.changed.len()));
    app.workflow = None;
    detect(&mut app);
    finish(&mut app);
    assert_eq!(state(&app), Some((State::UpToDate, 0)));

    std::fs::write(work.join("notes.txt"), "private\n").unwrap();
    std::fs::write(work.join("app.json"), "{\n  \"hello\": \"Hello!\"\n}\n").unwrap();
    run_command(&mut app, Command::Refresh, &ctx);
    finish(&mut app);
    assert_eq!(state(&app), Some((State::Modified, 1)));

    run_command(&mut app, Command::SaveDialog, &ctx);
    let Some(Dialog::WorkflowSave(d)) = &app.dialog else { panic!("no dialog") };
    assert!(d.new_branch && d.build);
    assert_eq!(d.files, ["app.json"]);
    // The defaults can come from the settings of the user who runs the tests.
    let opts = susi_workflow::SaveOptions { message: "New text".into(), prefix: "feat".into(), ..Default::default() };
    run(&ctx, &mut app, 2);
    app.dialog = None;
    run_command(&mut app, Command::Save { opts, build: false }, &ctx);
    finish(&mut app);
    assert_eq!(state(&app), Some((State::Saved, 0)));
    assert_eq!(git(&["-C", "server.git", "show", "--name-only", "--format=%s", "l10n/anna"]), "feat: New text\n\napp.json");

    // A developer adds a workflow for translations: the dialog offers both and has it selected.
    run_command(&mut app, Command::FetchDialog, &ctx);
    assert!(matches!(&app.dialog, Some(Dialog::WorkflowFetch(d)) if d.workflows.len() == 1), "no choice without named workflows");
    let config = std::fs::read_to_string(work.join(".config/rudi.toml")).unwrap();
    std::fs::write(work.join(".config/rudi.toml"), config + "\n[workflows.translations]\nlabel = \"Translations\"\ngit.default_branch = \"gone\"\n").unwrap();
    run_command(&mut app, Command::Refresh, &ctx);
    finish(&mut app);
    let active = |app: &SusiApp| {
        let w = app.workflow.as_ref().unwrap();
        let s = w.status.as_ref().unwrap();
        (w.named, s.workflow.label.clone(), s.next_workflow.as_ref().map(|n| n.label.clone()))
    };
    assert_eq!(active(&app), (true, "Standard".into(), Some("Translations".into())));
    run(&ctx, &mut app, 2);
    run_command(&mut app, Command::FetchDialog, &ctx);
    let Some(Dialog::WorkflowFetch(d)) = &mut app.dialog else { panic!("no dialog") };
    assert_eq!((d.workflows.len(), d.workflow, d.branch.as_str()), (2, 1, "gone"));
    assert_eq!(d.branches[..2], ["gone", "main"]);
    // Cancelling changes nothing, and neither does an action that fails.
    d.choose(0);
    app.dialog = None;
    let failing = susi_workflow::FetchOptions { commit: Some("no-such-version".into()), ..Default::default() };
    run_command(&mut app, Command::Fetch { opts: failing, workflow: Some("standard".into()) }, &ctx);
    finish(&mut app);
    assert!(!work.join(".git/susi/workflow.local.toml").exists(), "nothing chosen");
    assert!(app.workflow.as_ref().unwrap().wf.workflows()[1].selected);
}
