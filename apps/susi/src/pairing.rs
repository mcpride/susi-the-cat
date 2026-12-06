//! One-to-one pairing of the items of two lists, drawn as curves between the ports of their nodes
//! (column assignment of the import).
//!
//! A copy of the `Pairing` widget of egui-elegance 0.21.1 (`src/pairing.rs`, © 2026 Stephen Berry,
//! MIT OR Apache-2.0, <https://github.com/matrix-research-inc/egui-elegance>), changed where Susi
//! needs it:
//! - any number of items per side: elegance's widget panics beyond 64, and a project with 21
//!   languages already has more fields to import into;
//! - Escape cancels a pending pairing without closing the modal dialog around it;
//! - names and details are cut to the width of their node (the full text shows on hover);
//! - the aligned column keeps its rows while a pairing is pending, so the node just unpaired does
//!   not jump away under the pointer;
//! - nodes as compact as Susi's theme, no icons.
//!
//! The interaction is elegance's: click a port (or node) to start a pairing, click a node of the
//! other column to complete it (a pair it had is broken first); click a paired node to break its
//! pair and start a new one from it; click a line to remove its pair; Escape or a click on the
//! background cancels a pending pairing.
//!
//! Back to `elegance::Pairing` once it has the first three changes (offered upstream).

use std::sync::Arc;

use egui::epaint::CubicBezierShape;
use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, CornerRadius, FontId, Galley, Key, Modifiers, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use elegance::{PairItem, Palette, Theme};

const NODE_HEIGHT: f32 = 44.0;
const NODE_GAP: f32 = 6.0;
const LABEL_HEIGHT: f32 = 22.0;
const PORT_RADIUS: f32 = 5.0;
const MIN_COL_GAP: f32 = 80.0;
const LINE_HIT_THRESHOLD: f32 = 6.0;
/// Horizontal padding of the text in a node.
const PAD_X: f32 = 14.0;

/// Which column a node lives in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Side {
    Left,
    Right,
}

impl Side {
    fn opposite(self) -> Self {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// State between frames.
#[derive(Clone, Debug, Default)]
struct State {
    /// The node a pending pairing starts from.
    selection: Option<(Side, String)>,
    /// Rows of the right column when it is aligned; kept while a pairing is pending.
    rows: Vec<usize>,
}

/// Pairs the items of two lists one to one. The pairs are the caller's `(left id, right id)`.
#[must_use = "Call `.show(ui)` to render the pairing widget."]
pub struct Pairing<'a> {
    id_salt: egui::IdSalt,
    left: &'a [PairItem],
    right: &'a [PairItem],
    pairs: &'a mut Vec<(String, String)>,
    left_label: Option<String>,
    right_label: Option<String>,
    align_right: bool,
}

impl<'a> Pairing<'a> {
    /// `id_salt` must differ between the pairing widgets of a `Ui`.
    pub fn new(id_salt: impl egui::AsIdSalt, left: &'a [PairItem], right: &'a [PairItem], pairs: &'a mut Vec<(String, String)>) -> Self {
        let id_salt = egui::IdSalt::new(("susi_pairing", id_salt));
        Self { id_salt, left, right, pairs, left_label: None, right_label: None, align_right: false }
    }

    /// Label above the left column.
    pub fn left_label(mut self, label: impl Into<String>) -> Self {
        self.left_label = Some(label.into());
        self
    }

    /// Label above the right column.
    pub fn right_label(mut self, label: impl Into<String>) -> Self {
        self.right_label = Some(label.into());
        self
    }

    /// Arranges the right column so that every pair is a straight line; the left column keeps its
    /// order, unpaired items of the right column fill the free rows in their order.
    pub fn align_right(mut self) -> Self {
        self.align_right = true;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let Pairing { id_salt, left, right, pairs, left_label, right_label, align_right } = self;
        let theme = Theme::current(ui.ctx());
        let base_id = ui.scope_id().with_salt(id_salt);

        let rows = left.len().max(right.len());
        let label_h = if left_label.is_some() || right_label.is_some() { LABEL_HEIGHT } else { 0.0 };
        let nodes_h = if rows > 0 { rows as f32 * (NODE_HEIGHT + NODE_GAP) - NODE_GAP } else { 0.0 };
        let size = Vec2::new(ui.available_width(), label_h + nodes_h + theme.card_padding * 2.0);
        let (outer, response) = ui.allocate_exact_size(size, Sense::click());
        let inner = outer.shrink(theme.card_padding);
        let col_gap = MIN_COL_GAP.max(inner.width() * 0.12);
        let col_w = ((inner.width() - col_gap) * 0.5).max(120.0);
        let geo = Geometry { left_x: inner.left(), right_x: inner.right() - col_w, col_w, label_top: inner.top(), nodes_top: inner.top() + label_h };

        let mut state: State = ui.ctx().data(|d| d.get_temp(base_id)).unwrap_or_default();
        if let Some((side, sel)) = &state.selection {
            let items = if *side == Side::Left { left } else { right };
            if !items.iter().any(|i| &i.id == sel) {
                state.selection = None;
            }
        }
        // While a pairing is pending, the aligned column keeps its rows.
        let keep = state.selection.is_some() && state.rows.len() == right.len() && state.rows.iter().all(|r| *r < rows);
        if !align_right {
            state.rows.clear();
        } else if !keep {
            state.rows = aligned_rows(left, right, pairs);
        }
        let right_rows = align_right.then(|| state.rows.clone());

        let hits = node_hits(ui, base_id, &geo, [left, right], right_rows.as_deref());
        let snap =
            state.selection.as_ref().and_then(|(s, _)| hits.iter().find(|h| h.side == s.opposite() && h.resp.hovered()).map(|h| (h.side, h.item.id.clone())));
        handle_clicks(&mut state, &hits, pairs, &response);
        if state.selection.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            state.selection = None;
        }

        if ui.is_rect_visible(outer) {
            let view = View { painter: ui.painter(), theme: &theme, hits: &hits, pairs, selection: state.selection.as_ref(), snap: snap.as_ref() };
            view.paint_background(outer, &geo, [left_label.as_deref(), right_label.as_deref()]);
            view.paint_lines(ui.input(|i| i.pointer.hover_pos()).filter(|p| outer.contains(*p)));
            view.paint_nodes();
            if view.selection.is_some() {
                // The ghost line follows the pointer.
                ui.ctx().request_repaint();
            }
        }
        ui.ctx().data_mut(|d| d.insert_temp(base_id, state));
        response
    }
}

/// Where the columns are.
struct Geometry {
    left_x: f32,
    right_x: f32,
    col_w: f32,
    label_top: f32,
    nodes_top: f32,
}

impl Geometry {
    /// Rectangle and port of the node of `side` on visual row `row`.
    fn node(&self, side: Side, row: usize) -> (Rect, Pos2) {
        let x = if side == Side::Left { self.left_x } else { self.right_x };
        let r = Rect::from_min_size(Pos2::new(x, self.nodes_top + row as f32 * (NODE_HEIGHT + NODE_GAP)), Vec2::new(self.col_w, NODE_HEIGHT));
        let port = if side == Side::Left { r.right_center() } else { r.left_center() };
        (r, port)
    }
}

struct NodeHit<'a> {
    side: Side,
    item: &'a PairItem,
    rect: Rect,
    port: Pos2,
    resp: Response,
}

fn node_hits<'a>(ui: &Ui, base_id: egui::Id, geo: &Geometry, [left, right]: [&'a [PairItem]; 2], right_rows: Option<&[usize]>) -> Vec<NodeHit<'a>> {
    let left_nodes = left.iter().enumerate().map(|(i, item)| (Side::Left, i, item));
    let right_nodes = right.iter().enumerate().map(|(i, item)| (Side::Right, right_rows.map_or(i, |r| r[i]), item));
    left_nodes
        .chain(right_nodes)
        .map(|(side, row, item)| {
            let (rect, port) = geo.node(side, row);
            let resp = ui.interact(rect, base_id.with((side, &item.id)), Sense::click());
            NodeHit { side, item, rect, port, resp }
        })
        .collect()
}

fn port_of(hits: &[NodeHit<'_>], side: Side, id: &str) -> Option<Pos2> {
    hits.iter().find(|h| h.side == side && h.item.id == id).map(|h| h.port)
}

/// Rows of the right items: a paired item on the row of its partner, the others in the free rows
/// in their order.
fn aligned_rows(left: &[PairItem], right: &[PairItem], pairs: &[(String, String)]) -> Vec<usize> {
    let mut rows = vec![usize::MAX; right.len()];
    let mut taken = vec![false; left.len().max(right.len())];
    for (row, l) in left.iter().enumerate() {
        if let Some(partner) = pairs.iter().find_map(|(a, b)| (*a == l.id).then_some(b))
            && let Some(i) = right.iter().position(|r| &r.id == partner)
            && rows[i] == usize::MAX
        {
            rows[i] = row;
            taken[row] = true;
        }
    }
    let mut free = (0..taken.len()).filter(|r| !taken[*r]);
    for r in rows.iter_mut().filter(|r| **r == usize::MAX) {
        *r = free.next().unwrap_or(0);
    }
    rows
}

fn is_paired(pairs: &[(String, String)], side: Side, id: &str) -> bool {
    pairs.iter().any(|(l, r)| if side == Side::Left { l == id } else { r == id })
}

fn unpair(pairs: &mut Vec<(String, String)>, side: Side, id: &str) {
    pairs.retain(|(l, r)| if side == Side::Left { l != id } else { r != id });
}

fn handle_clicks(state: &mut State, hits: &[NodeHit<'_>], pairs: &mut Vec<(String, String)>, response: &Response) {
    if let Some(h) = hits.iter().find(|h| h.resp.clicked()) {
        click_node(state, h.side, &h.item.id, pairs);
        return;
    }
    if !response.clicked() {
        return;
    }
    // A click on a line removes its pair, any click on the background cancels a pending pairing.
    let line = response.interact_pointer_pos().and_then(|m| {
        pairs
            .iter()
            .position(|(l, r)| port_of(hits, Side::Left, l).zip(port_of(hits, Side::Right, r)).is_some_and(|(a, b)| bezier_hit(m, a, b, LINE_HIT_THRESHOLD)))
    });
    if let Some(i) = line {
        pairs.remove(i);
    }
    state.selection = None;
}

fn click_node(state: &mut State, side: Side, id: &str, pairs: &mut Vec<(String, String)>) {
    let paired = is_paired(pairs, side, id);
    match &state.selection {
        // Clicking the selected node again cancels.
        Some((s, sel)) if *s == side && sel == id => state.selection = None,
        // A node of the other column completes the pairing (breaking a pair it had).
        Some((s, sel)) if *s != side => {
            if paired {
                unpair(pairs, side, id);
            }
            pairs.push(if side == Side::Left { (id.to_string(), sel.clone()) } else { (sel.clone(), id.to_string()) });
            state.selection = None;
        }
        // Otherwise one click breaks the node's pair and starts a new one from it.
        _ => {
            if paired {
                unpair(pairs, side, id);
            }
            state.selection = Some((side, id.to_string()));
        }
    }
}

/// What the painting needs of one frame.
struct View<'a> {
    painter: &'a Painter,
    theme: &'a Theme,
    hits: &'a [NodeHit<'a>],
    pairs: &'a [(String, String)],
    selection: Option<&'a (Side, String)>,
    snap: Option<&'a (Side, String)>,
}

impl View<'_> {
    fn paint_background(&self, outer: Rect, geo: &Geometry, labels: [Option<&str>; 2]) {
        let palette = &self.theme.palette;
        self.painter.rect(outer, CornerRadius::same(self.theme.card_radius as u8), palette.card, Stroke::new(1.0, palette.border), StrokeKind::Inside);
        paint_grid(self.painter, outer, palette);
        for (label, x) in labels.into_iter().zip([geo.left_x, geo.right_x]) {
            if let Some(label) = label {
                let font = FontId::proportional(self.theme.typography.label);
                self.painter.text(Pos2::new(x + 2.0, geo.label_top), Align2::LEFT_TOP, label, font, palette.text_muted);
            }
        }
    }

    /// The lines of the pairs and the ghost line of a pending pairing (to the snapped node or the
    /// pointer).
    fn paint_lines(&self, pointer: Option<Pos2>) {
        let palette = &self.theme.palette;
        let line = Stroke::new(2.0, palette.focus);
        for (l, r) in self.pairs {
            if let (Some(a), Some(b)) = (port_of(self.hits, Side::Left, l), port_of(self.hits, Side::Right, r)) {
                paint_bezier(self.painter, a, b, line, false);
            }
        }
        let Some(start) = self.selection.and_then(|(side, id)| port_of(self.hits, *side, id)) else {
            return;
        };
        let snapped = self.snap.and_then(|(s, id)| port_of(self.hits, *s, id));
        if let Some(end) = snapped.or(pointer) {
            paint_bezier(self.painter, start, end, Stroke::new(1.75, with_alpha(palette.focus, 140)), true);
            if snapped.is_none() {
                self.painter.circle_filled(end, 3.5, with_alpha(palette.text_muted, 165));
            }
        }
    }

    fn paint_nodes(&self) {
        for h in self.hits {
            let is = |x: Option<&(Side, String)>| x.is_some_and(|(s, id)| *s == h.side && *id == h.item.id);
            let look = Look { selected: is(self.selection), snap: is(self.snap), paired: is_paired(self.pairs, h.side, &h.item.id), hovered: h.resp.hovered() };
            if self.paint_node(h, &look) {
                let full = h.item.detail.as_ref().map_or_else(|| h.item.name.clone(), |d| format!("{}\n{d}", h.item.name));
                h.resp.clone().on_hover_text(full);
            }
        }
    }

    /// Paints a node; returns whether its name or detail had to be cut.
    fn paint_node(&self, h: &NodeHit<'_>, look: &Look) -> bool {
        let (palette, typo) = (&self.theme.palette, &self.theme.typography);
        let border = if look.selected || look.snap {
            palette.focus
        } else if look.hovered {
            palette.text_muted
        } else {
            palette.border
        };
        self.painter.rect(h.rect, CornerRadius::same(self.theme.control_radius as u8), palette.input_bg, Stroke::new(1.0, border), StrokeKind::Inside);

        let x = h.rect.left() + PAD_X;
        let width = (h.rect.width() - 2.0 * PAD_X).max(0.0);
        let name = one_line(self.painter, &h.item.name, FontId::proportional(typo.body), palette.text, width);
        let detail = h.item.detail.as_ref().map(|d| one_line(self.painter, d, FontId::proportional(typo.small), palette.text_faint, width));
        const LINE_GAP: f32 = 2.0;
        let text_h = name.size().y + detail.as_ref().map_or(0.0, |d| LINE_GAP + d.size().y);
        let top = h.rect.center().y - text_h * 0.5;
        let cut = name.elided || detail.as_ref().is_some_and(|d| d.elided);
        let name_h = name.size().y;
        self.painter.galley(Pos2::new(x, top), name, palette.text);
        if let Some(d) = detail {
            self.painter.galley(Pos2::new(x, top + name_h + LINE_GAP), d, palette.text_faint);
        }

        let active = look.selected || look.snap || look.paired;
        let fill = if active { palette.focus } else { palette.input_bg };
        let stroke = if active || look.hovered { palette.focus } else { palette.border };
        self.painter.circle_filled(h.port, PORT_RADIUS, fill);
        self.painter.circle_stroke(h.port, PORT_RADIUS, Stroke::new(1.5, stroke));
        if active {
            self.painter.circle_stroke(h.port, PORT_RADIUS + 3.0, Stroke::new(3.0, with_alpha(palette.focus, 46)));
        }
        cut
    }
}

/// How a node is painted.
struct Look {
    selected: bool,
    snap: bool,
    paired: bool,
    hovered: bool,
}

/// `text` in one line of at most `width`, cut with an ellipsis.
fn one_line(painter: &Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    painter.layout_job(job)
}

fn paint_grid(painter: &Painter, rect: Rect, palette: &Palette) {
    let step = 22.0;
    let dot = with_alpha(palette.text, 12);
    let mut y = rect.top() + step;
    while y < rect.bottom() {
        let mut x = rect.left() + step;
        while x < rect.right() {
            painter.circle_filled(Pos2::new(x, y), 0.75, dot);
            x += step;
        }
        y += step;
    }
}

fn paint_bezier(painter: &Painter, start: Pos2, end: Pos2, stroke: Stroke, dashed: bool) {
    let mid_x = (start.x + end.x) * 0.5;
    let (c1, c2) = (Pos2::new(mid_x, start.y), Pos2::new(mid_x, end.y));
    if !dashed {
        painter.add(Shape::CubicBezier(CubicBezierShape::from_points_stroke([start, c1, c2, end], false, Color32::TRANSPARENT, stroke)));
        return;
    }
    // Dashed: sample the curve and draw short, alternating groups of segments.
    const SAMPLES: usize = 40;
    const DASH_N: usize = 2;
    let pts: Vec<Pos2> = (0..=SAMPLES).map(|i| cubic_bezier(i as f32 / SAMPLES as f32, start, [c1, c2], end)).collect();
    let mut i = 0;
    while i + DASH_N < pts.len() {
        for j in 0..DASH_N {
            painter.line_segment([pts[i + j], pts[i + j + 1]], stroke);
        }
        i += DASH_N * 2;
    }
}

fn bezier_hit(point: Pos2, start: Pos2, end: Pos2, threshold: f32) -> bool {
    let mid_x = (start.x + end.x) * 0.5;
    let c = [Pos2::new(mid_x, start.y), Pos2::new(mid_x, end.y)];
    const SAMPLES: usize = 30;
    let mut prev = start;
    for i in 1..=SAMPLES {
        let p = cubic_bezier(i as f32 / SAMPLES as f32, start, c, end);
        if dist_to_segment(point, prev, p) < threshold {
            return true;
        }
        prev = p;
    }
    false
}

fn cubic_bezier(t: f32, p0: Pos2, [p1, p2]: [Pos2; 2], p3: Pos2) -> Pos2 {
    let mt = 1.0 - t;
    let (mt2, t2) = (mt * mt, t * t);
    Pos2::new(
        mt2 * mt * p0.x + 3.0 * mt2 * t * p1.x + 3.0 * mt * t2 * p2.x + t2 * t * p3.x,
        mt2 * mt * p0.y + 3.0 * mt2 * t * p1.y + 3.0 * mt * t2 * p2.y + t2 * t * p3.y,
    )
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq < 1e-6 {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

fn with_alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(ids: &[&str]) -> Vec<PairItem> {
        ids.iter().map(|id| PairItem::new(*id, *id)).collect()
    }

    fn pair(l: &str, r: &str) -> (String, String) {
        (l.to_string(), r.to_string())
    }

    #[test]
    fn right_column_aligned_beyond_64_items() {
        let left = items(&["a", "b", "c"]);
        let ids: Vec<String> = (0..100).map(|i| format!("r{i}")).collect();
        let right: Vec<PairItem> = ids.iter().map(|id| PairItem::new(id, id)).collect();
        let rows = aligned_rows(&left, &right, &[pair("a", "r99"), pair("c", "r0")]);
        assert_eq!((rows[99], rows[0]), (0, 2));
        // The unpaired items fill the free rows in their order.
        assert_eq!(rows[1..4], [1, 3, 4]);
        let mut sorted = rows.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..100).collect::<Vec<_>>());
    }

    #[test]
    fn clicks_pair_swap_and_unpair() {
        let mut state = State::default();
        let mut pairs = vec![pair("a", "x")];
        // A paired node: its pair is broken and a new pairing starts from it.
        click_node(&mut state, Side::Left, "a", &mut pairs);
        assert!(pairs.is_empty());
        assert_eq!(state.selection, Some((Side::Left, "a".to_string())));
        click_node(&mut state, Side::Right, "y", &mut pairs);
        assert_eq!((pairs.clone(), state.selection.clone()), (vec![pair("a", "y")], None));
        // Pairing b with the paired y takes y from a.
        click_node(&mut state, Side::Left, "b", &mut pairs);
        click_node(&mut state, Side::Right, "y", &mut pairs);
        assert_eq!(pairs, [pair("b", "y")]);
        // Clicking the selected node again cancels.
        click_node(&mut state, Side::Right, "x", &mut pairs);
        click_node(&mut state, Side::Right, "x", &mut pairs);
        assert_eq!((pairs.len(), state.selection.clone()), (1, None));
    }
}
