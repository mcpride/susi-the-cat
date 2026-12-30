//! Sort order of the translation sheet, shared by the GUI and the VS Code extension.

use serde::{Deserialize, Serialize};

use crate::model::{Project, RowRef};

/// Column the sheet can be sorted by (click on the column header).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortColumn {
    Context,
    Date,
}

/// Sort order of the sheet; no sort = document order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetSort {
    pub column: SortColumn,
    pub descending: bool,
}

impl SheetSort {
    /// Next state after a click on `column`: unsorted, first direction, reverse, unsorted.
    /// The first direction is A–Z for the context and newest first for the date.
    pub fn next(cur: Option<SheetSort>, column: SortColumn) -> Option<SheetSort> {
        let first = column == SortColumn::Date;
        match cur {
            Some(s) if s.column == column && s.descending == first => Some(SheetSort { column, descending: !first }),
            Some(s) if s.column == column => None,
            _ => Some(SheetSort { column, descending: first }),
        }
    }

    /// Sorts `rows` (stable). Rows without a translation date of `lang` stay at the end.
    pub fn apply(self, p: &Project, rows: &mut Vec<RowRef>, lang: Option<&str>) {
        let key = |r: &RowRef| -> Option<(String, String)> {
            match self.column {
                SortColumn::Context => {
                    let ctx = p.context(r);
                    Some((ctx.to_lowercase(), ctx))
                }
                SortColumn::Date => p.row(r).and_then(|row| row.translation_date(lang?)).map(|d| (d.to_string(), String::new())),
            }
        };
        let mut keyed: Vec<_> = rows.drain(..).map(|r| (key(&r), r)).collect();
        keyed.sort_by(|(a, _), (b, _)| match (a, b) {
            (Some(a), Some(b)) if self.descending => b.cmp(a),
            (Some(a), Some(b)) => a.cmp(b),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
        rows.extend(keyed.into_iter().map(|(_, r)| r));
    }
}
