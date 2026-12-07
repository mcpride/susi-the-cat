//! The import dialog: its options and, for tables (Excel, CSV, text), the assignment of the file's
//! columns to the fields of the project, prefilled with the detected one.

use std::path::PathBuf;

use elegance::{Callout, CalloutTone, Checkbox, PairItem, TabBar};
use susi_core::exchange::{self, Column, ImportOptions, ImportReport, Table};
use susi_core::i18n::t;
use susi_core::lang;
use susi_core::model::Project;
use susi_core::status::TranslationStatus;

use crate::app::SusiApp;
use crate::dialogs::{ok_cancel, secondary, status_combo};
use crate::pairing::Pairing;

/// Width of the dialog with the columns of a table: two columns of nodes and the lines between.
const WIDTH_WITH_COLUMNS: f32 = 680.0;

/// Tabs of the import dialog (tables only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImportTab {
    #[default]
    Options,
    Columns,
}

pub struct ImportDialog {
    pub path: PathBuf,
    pub overwrite: bool,
    pub check_original: bool,
    pub translation_comments: bool,
    /// Tables only: XLIFF and TMX have no row comments to import.
    pub row_comments: bool,
    pub status: TranslationStatus,
    /// Columns of a table file; `None` for XLIFF and TMX.
    pub columns: Option<ColumnAssignment>,
    pub tab: ImportTab,
}

impl ImportDialog {
    /// The dialog for `path`; the table of a table file is read to show its columns. Opens on the
    /// columns when the detected assignment needs a look.
    pub fn new(path: PathBuf, p: &Project) -> susi_core::Result<Self> {
        let d = ImportOptions::default();
        let columns = exchange::read_table(&path)?.map(|table| ColumnAssignment::new(table, p));
        let tab = if columns.as_ref().is_some_and(ColumnAssignment::needs_review) { ImportTab::Columns } else { ImportTab::Options };
        Ok(Self {
            path,
            overwrite: d.overwrite,
            check_original: d.check_original,
            translation_comments: d.translation_comments,
            row_comments: d.row_comments,
            status: d.status,
            columns,
            tab,
        })
    }

    /// Imports into `p`: a table with the assigned columns, other files as they are.
    pub fn import(&self, p: &mut Project) -> susi_core::Result<ImportReport> {
        let opts = ImportOptions {
            overwrite: self.overwrite,
            check_original: self.check_original,
            translation_comments: self.translation_comments,
            row_comments: self.row_comments,
            status: self.status,
            ..Default::default()
        };
        match &self.columns {
            Some(c) => exchange::import_columns(p, &c.table, &c.columns(), &opts),
            None => exchange::import_file(p, &self.path, &opts),
        }
    }
}

/// The columns of a table file and the fields of the project they are imported into.
pub struct ColumnAssignment {
    /// The table as read when the dialog opened: the import uses it, not the file again.
    table: Table,
    /// The fields a column can be imported into.
    fields: Vec<Column>,
    /// Nodes of the columns (id: column index) and of the fields (id: index into `fields`).
    column_items: Vec<PairItem>,
    field_items: Vec<PairItem>,
    /// `(column id, field id)`.
    pairs: Vec<(String, String)>,
    /// The pairs as detected from the headers.
    detected: Vec<(String, String)>,
    /// Columns with a header or values that are neither recognized nor written for information.
    unrecognized: usize,
}

impl ColumnAssignment {
    pub fn new(table: Table, p: &Project) -> Self {
        let ui = susi_core::i18n::current();
        let mut fields = vec![Column::Source, Column::Context, Column::Original, Column::RowComment];
        for l in p.language_ids() {
            fields.extend([Column::Text(l.clone()), Column::Status(l.clone()), Column::Comment(l)]);
        }
        let field_items = fields.iter().enumerate().map(|(i, f)| PairItem::new(i.to_string(), f.header(ui))).collect();
        let detected_columns = exchange::detect_columns(&table.headers);
        let detected: Vec<(String, String)> = detected_columns
            .iter()
            .enumerate()
            .filter_map(|(c, col)| Some((c.to_string(), fields.iter().position(|f| Some(f) == col.as_ref())?.to_string())))
            .collect();
        let column_items = (0..table.headers.len()).map(|i| column_item(&table, i, detected_columns[i].as_ref(), p)).collect();
        let unrecognized = (0..table.headers.len())
            .filter(|&i| detected_columns[i].is_none() && !exchange::is_info_column(&table.headers[i]))
            .filter(|&i| !table.headers[i].trim().is_empty() || table.rows.iter().any(|r| r.get(i).is_some_and(|v| !v.trim().is_empty())))
            .count();
        Self { table, fields, column_items, field_items, pairs: detected.clone(), detected, unrecognized }
    }

    /// What each column is imported as.
    pub fn columns(&self) -> Vec<Option<Column>> {
        let mut out = vec![None; self.table.headers.len()];
        for (c, f) in &self.pairs {
            if let (Ok(c), Ok(f)) = (c.parse::<usize>(), f.parse::<usize>())
                && let (Some(slot), Some(field)) = (out.get_mut(c), self.fields.get(f))
            {
                *slot = Some(field.clone());
            }
        }
        out
    }

    /// Whether a column finds the rows of the project (context or original).
    pub fn has_key(&self) -> bool {
        self.columns().iter().flatten().any(|c| matches!(c, Column::Context | Column::Original))
    }

    /// Whether the detected assignment needs a look: no column finds the rows, or a column was not
    /// recognized.
    fn needs_review(&self) -> bool {
        !self.has_key() || self.unrecognized > 0
    }

    fn is_detected(&self) -> bool {
        let sorted = |v: &[(String, String)]| {
            let mut v = v.to_vec();
            v.sort();
            v
        };
        sorted(&self.pairs) == sorted(&self.detected)
    }
}

/// Node of column `i`: its header, and its first values or why a detected column is not imported.
fn column_item(table: &Table, i: usize, detected: Option<&Column>, p: &Project) -> PairItem {
    let header = table.headers[i].trim();
    let name = if header.is_empty() { susi_core::tf!("Column {n}", n = i + 1) } else { header.to_string() };
    let foreign = match detected {
        Some(Column::Text(l) | Column::Status(l) | Column::Comment(l)) if !p.has_language(l) => Some(l),
        _ => None,
    };
    let detail = match foreign {
        Some(l) => susi_core::tf!("Language not in the project: {lang}", lang = lang::label(l)),
        None => samples(table, i).unwrap_or_else(|| t("(empty)").to_string()),
    };
    PairItem::new(i.to_string(), name).detail(detail)
}

/// The first values of column `i` in one line, each shortened.
fn samples(table: &Table, i: usize) -> Option<String> {
    const MAX_CHARS: usize = 24;
    let values: Vec<String> = table
        .rows
        .iter()
        .filter_map(|r| r.get(i))
        .map(|v| v.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|v| !v.is_empty())
        .take(3)
        .map(|v| if v.chars().count() > MAX_CHARS { format!("{}…", v.chars().take(MAX_CHARS - 1).collect::<String>()) } else { v })
        .collect();
    (!values.is_empty()).then(|| values.join(" · "))
}

pub fn dialog(app: &mut SusiApp, ui: &mut egui::Ui, d: &mut ImportDialog) -> bool {
    if d.columns.is_some() {
        ui.set_width(WIDTH_WITH_COLUMNS);
    }
    ui.heading(t("Import"));
    ui.label(susi_core::tf!("File: {path}", path = d.path.display()));
    if d.columns.is_some() {
        const TABS: [ImportTab; 2] = [ImportTab::Options, ImportTab::Columns];
        let mut index = TABS.iter().position(|tab| *tab == d.tab).unwrap_or_default();
        // The tab bar draws the line below the tabs itself.
        if ui.add(TabBar::new(&mut index, [t("Options"), t("Columns")])).changed() {
            d.tab = TABS[index];
        }
        ui.add_space(4.0);
    } else {
        ui.separator();
    }
    if d.tab == ImportTab::Columns
        && let Some(c) = &mut d.columns
    {
        columns_tab(ui, c, &d.path);
    } else {
        options_tab(ui, d);
    }
    let has_key = d.columns.as_ref().is_none_or(ColumnAssignment::has_key);
    if !has_key {
        let msg = t("Connect a column to \"Context\" or \"Original\": they find the rows of the project.");
        Callout::new(CalloutTone::Warning).title(msg).multiline().show(ui, |_| {});
    }
    match ok_cancel(ui, t("Import"), has_key) {
        Some(true) => {
            app.import(d);
            true
        }
        Some(false) => true,
        None => false,
    }
}

fn options_tab(ui: &mut egui::Ui, d: &mut ImportDialog) {
    ui.add(Checkbox::new(&mut d.overwrite, t("Overwrite existing translations")));
    ui.add(Checkbox::new(&mut d.check_original, t("Skip rows whose original has changed")));
    ui.add(Checkbox::new(&mut d.translation_comments, t("Import translation comments")));
    // XLIFF and TMX have no row comments to import.
    if d.columns.is_some() {
        ui.add(Checkbox::new(&mut d.row_comments, t("Import row comments")));
    }
    ui.horizontal(|ui| {
        ui.label(t("Status for imported texts without a status:"));
        status_combo(ui, "imp-status", &mut d.status);
    });
}

fn columns_tab(ui: &mut egui::Ui, c: &mut ColumnAssignment, path: &std::path::Path) {
    ui.label(t(
        "Connect each column of the file to the field it is imported into: click the one, then the other. Columns without a connection are not imported.",
    ));
    ui.add_space(4.0);
    let max_height = (ui.ctx().content_rect().height() * 0.55).max(200.0);
    egui::ScrollArea::vertical().id_salt("imp-columns").max_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
        Pairing::new(("import-columns", path), &c.column_items, &c.field_items, &mut c.pairs)
            .left_label(t("Columns of the file"))
            .right_label(t("Fields of the project"))
            .align_right()
            .show(ui);
    });
    ui.add_space(4.0);
    if ui.add(secondary(t("Restore detected assignment")).enabled(!c.is_detected())).clicked() {
        c.pairs = c.detected.clone();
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

    fn table(headers: &[&str]) -> Table {
        Table { headers: headers.iter().map(|h| h.to_string()).collect(), rows: vec![vec!["hello".into(), "Hallo".into(), "Bonjour".into(), "x".into()]] }
    }

    #[test]
    fn detected_assignment_prefilled_and_corrected() {
        let p = project();
        let mut c = ColumnAssignment::new(table(&["Key", "German [de]", "Französisch?", "Polish [pl]"]), &p);
        assert_eq!(c.columns(), [Some(Column::Context), Some(Column::Text("de".into())), None, None]);
        assert!(c.has_key());
        // The third column is not recognized; the fourth is, but its language is not in the project.
        assert_eq!(c.unrecognized, 1);
        assert!(c.needs_review() && c.is_detected());
        assert!(c.column_items[3].detail.as_deref().is_some_and(|d| d.contains("[pl]")), "{:?}", c.column_items[3].detail);
        assert_eq!(c.column_items[2].detail.as_deref(), Some("Bonjour"));

        let fr = c.fields.iter().position(|f| *f == Column::Text("fr".into())).unwrap();
        c.pairs.push(("2".into(), fr.to_string()));
        assert_eq!(c.columns()[2], Some(Column::Text("fr".into())));
        assert!(!c.is_detected());
        c.pairs.retain(|(col, _)| col != "0");
        assert!(!c.has_key());
    }

    /// The dialog imports translation comments and row comments separately: the translation
    /// comments unless switched off, the row comments only when switched on.
    #[test]
    fn comments_are_imported_separately() {
        let dir = std::env::temp_dir().join(format!("susi-gui-import-comments-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("import.csv");
        let t = Table {
            headers: ["Context", "German [de]", "German [de] Comment", "Row comment"].map(String::from).to_vec(),
            rows: vec![["hello", "Hallo", "Frage", "Notiz"].map(String::from).to_vec()],
        };
        std::fs::write(&path, exchange::write_delimited(&t, ';')).unwrap();
        let imported = |set: &dyn Fn(&mut ImportDialog)| {
            let mut p = project();
            let mut d = ImportDialog::new(path.clone(), &p).unwrap();
            set(&mut d);
            d.import(&mut p).unwrap();
            let row = p.row(&p.find_row("hello").unwrap()).unwrap();
            (row.translation("de").map(|t| t.comment().to_string()).unwrap_or_default(), row.note().to_string())
        };
        assert_eq!(imported(&|_| {}), ("Frage".into(), String::new()));
        assert_eq!(imported(&|d| d.row_comments = true), ("Frage".into(), "Notiz".into()));
        assert_eq!(imported(&|d| (d.translation_comments, d.row_comments) = (false, true)), (String::new(), "Notiz".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn susi_export_needs_no_review() {
        let p = project();
        let c = ColumnAssignment::new(table(&["Source", "Context", "Original [en]", "German [de]", "German [de] Status", "Row status", "Screenshot"]), &p);
        assert!(!c.needs_review(), "{:?}", c.columns());
        // Every project field is offered, also beyond the 64 nodes of elegance's widget.
        assert_eq!(c.field_items.len(), 4 + 3 * 2);
    }
}
