//! The body of the main window is a dock: project tree, sheet, filter bar and the tabs of the
//! output area are panes the user can rearrange. A tab can be dragged into another pane or onto
//! an edge of a pane to split it, and closed (except the sheet); the view menu opens it again.
//! The layout is saved next to the window geometry (`window.ron`).

use egui::Ui;
use elegance::{Dock, DockLayout, DockNode, DockSide, DockTab, DockViewer};
use susi_core::i18n::t;

use crate::app::{BottomTab, SusiApp};
use crate::help::Area;

/// A pane of the dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Pane {
    Tree,
    Sheet,
    Filter,
    Bottom(BottomTab),
}

/// Shares of the default layout: width of project tree and filter bar, height of the output area.
const TREE: f32 = 0.19;
const FILTER: f32 = 0.16;
const OUTPUT: f32 = 0.33;

/// Key of the layout in `window.ron`.
const KEY: &str = "dock_layout";

/// Project tree left and filter bar right of the sheet, the tabs of the output area below all three.
pub fn default_layout() -> DockLayout<Pane> {
    let top = DockNode::row(
        TREE,
        DockNode::tabs([Pane::Tree]),
        DockNode::row(1.0 - FILTER / (1.0 - TREE), DockNode::tabs([Pane::Sheet]), DockNode::tabs([Pane::Filter])),
    );
    DockLayout::from_node(DockNode::column(1.0 - OUTPUT, top, DockNode::tabs(BottomTab::ALL.map(Pane::Bottom))))
}

/// Shows `pane`: activates it, or opens it again: project tree and filter bar beside the sheet, a
/// tab of the output area next to the other ones (below the sheet if none is open).
pub fn reveal(layout: &mut DockLayout<Pane>, pane: Pane) {
    if layout.activate(&pane) {
        return;
    }
    let (side, share) = match pane {
        Pane::Tree => (DockSide::Left, TREE),
        Pane::Filter => (DockSide::Right, FILTER),
        // Cannot be closed.
        Pane::Sheet => return,
        Pane::Bottom(_) => {
            // Activating another output tab focuses its pane, which is where new tabs are added.
            if let Some(other) = BottomTab::ALL.map(Pane::Bottom).into_iter().find(|p| layout.contains(p)) {
                layout.activate(&other);
                layout.add_tab(pane);
                return;
            }
            (DockSide::Bottom, OUTPUT)
        }
    };
    layout.insert_node_beside(&Pane::Sheet, DockNode::tabs([pane]), side, share);
}

/// The layout of the last session; the default if there is none, it is unreadable or lacks the sheet.
pub fn load(storage: &dyn eframe::Storage) -> DockLayout<Pane> {
    eframe::get_value::<DockLayout<Pane>>(storage, KEY).filter(|l| l.contains(&Pane::Sheet)).unwrap_or_else(default_layout)
}

pub fn save(layout: &DockLayout<Pane>, storage: &mut dyn eframe::Storage) {
    eframe::set_value(storage, KEY, layout);
}

/// Draws the dock into the remaining space of the window.
pub fn show(app: &mut SusiApp, ui: &mut Ui) {
    // The panes draw with the app, so the layout is taken out meanwhile.
    let mut layout = std::mem::take(&mut app.dock);
    let mut viewer = Viewer { app, area: Area::Window };
    let _ = Dock::new("main").body_padding(6.0).min_pane_size(100.0).show(ui, &mut layout, &mut viewer);
    app.help_area = viewer.area;
    app.dock = layout;
    // Tabs requested by the panes (a double click in the sheet opens the editor).
    for pane in std::mem::take(&mut app.dock_requests) {
        reveal(&mut app.dock, pane);
    }
}

struct Viewer<'a> {
    app: &'a mut SusiApp,
    /// The pane under the mouse pointer: the context of `F1`.
    area: Area,
}

impl DockViewer for Viewer<'_> {
    type Tab = Pane;

    fn tab(&mut self, pane: &Pane) -> DockTab {
        match *pane {
            Pane::Tree => DockTab::new(t("Project")),
            Pane::Sheet => DockTab::new(t("Sheet")).closable(false).dirty(self.app.dirty),
            Pane::Filter => DockTab::new(t("Filter")),
            Pane::Bottom(tab) => DockTab::new(crate::bottom::tab_label(self.app, tab)),
        }
    }

    fn ui(&mut self, ui: &mut Ui, pane: &Pane) {
        if ui.rect_contains_pointer(ui.clip_rect()) {
            self.area = match *pane {
                Pane::Tree => Area::Tree,
                Pane::Sheet => Area::Sheet,
                Pane::Filter => Area::Filter,
                Pane::Bottom(tab) => Area::Output(tab),
            };
        }
        match *pane {
            Pane::Tree => crate::panels::tree(self.app, ui),
            Pane::Sheet => crate::grid::show(self.app, ui),
            Pane::Filter => crate::panels::filter_panel(self.app, ui),
            Pane::Bottom(tab) => crate::bottom::show(self.app, ui, tab),
        }
    }
}
