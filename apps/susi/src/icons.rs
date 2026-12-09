//! The icons of the user interface: [Lucide](https://lucide.dev/icons) icons from their SVGs in
//! `assets/icons`, in the colour of the text beside them or in one of their own.
//!
//! An icon is rendered at the pixel size it is shown at and drawn on whole pixels, so its lines stay
//! sharp at every display scale. All icons share Lucide's square of 24 × 24 units: icons of the same
//! size take the same room and are centred alike.

use std::collections::HashMap;
use std::sync::Arc;

use egui::emath::GuiRounding;
use egui::mutex::Mutex;
use egui::{Atom, Color32, Context, Id, Painter, Pos2, Rect, Response, Sense, TextureHandle, TextureId, TextureOptions, Ui, Vec2, pos2};

/// Size of an icon beside text and on buttons.
pub const SIZE: f32 = 16.0;

/// Size of a small icon: colour swatches, signs in cells.
pub const SMALL: f32 = 14.0;

macro_rules! icons {
    ($($(#[$doc:meta])* $name:ident = $file:literal,)*) => {
        /// An icon, named after its meaning here; the file of its SVG is the name of the Lucide icon.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon {
            $($(#[$doc])* $name,)*
        }

        impl Icon {
            #[cfg(test)]
            pub const ALL: &[Icon] = &[$(Icon::$name,)*];

            fn svg(self) -> &'static [u8] {
                match self {
                    $(Icon::$name => include_bytes!(concat!("../../../assets/icons/", $file, ".svg")),)*
                }
            }
        }
    };
}

icons! {
    Add = "plus",
    Build = "hammer",
    Camera = "camera",
    /// A tree node that can be opened.
    Closed = "chevron-right",
    Database = "database",
    Download = "cloud-download",
    Edit = "pencil",
    File = "file-text",
    First = "chevron-first",
    Folder = "folder",
    /// A coloured dot: Lucide's `circle`, filled.
    Dot = "circle",
    Image = "image-plus",
    ImageMissing = "image-off",
    Last = "chevron-last",
    Link = "link",
    Lock = "lock",
    Machine = "languages",
    NewFile = "file-plus",
    Next = "chevron-right",
    Open = "folder-open",
    /// An open tree node.
    Opened = "chevron-down",
    Previous = "chevron-left",
    Publish = "rocket",
    Remove = "trash",
    Save = "save",
    Scan = "refresh-cw",
    SortDown = "arrow-down",
    SortUp = "arrow-up",
    Star = "star",
    Statistics = "chart-column",
    /// A coloured square: Lucide's `square`, filled.
    Swatch = "square",
    Unused = "x",
    Upload = "cloud-upload",
    Validate = "circle-check",
}

impl Icon {
    /// Filled shapes; the others are outlines.
    fn filled(self) -> bool {
        matches!(self, Self::Dot | Self::Swatch)
    }

    /// The icon as white image of `px` × `px` pixels, to be tinted when drawn.
    fn render(self, px: u32) -> Option<egui::ColorImage> {
        let fill = if self.filled() { "fill:#fff;" } else { "" };
        rasterize(self.svg(), format!("svg{{color:#fff;{fill}}}"), px)
    }
}

/// The square SVG `svg` with the injected CSS `style_sheet` as image of `px` × `px` pixels.
pub fn rasterize(svg: &[u8], style_sheet: String, px: u32) -> Option<egui::ColorImage> {
    use resvg::{tiny_skia, usvg};
    let options = usvg::Options { style_sheet: Some(style_sheet), ..Default::default() };
    let tree = usvg::Tree::from_data(svg, &options).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    let scale = px as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Some(egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], pixmap.data()))
}

/// Textures of the icons by pixel size, rendered on first use.
type Textures = Arc<Mutex<HashMap<(Icon, u32), TextureHandle>>>;

fn texture(ctx: &Context, icon: Icon, px: u32) -> Option<TextureId> {
    let textures = ctx.data_mut(|d| d.get_temp_mut_or_insert_with(Id::unique("susi-icons"), Textures::default).clone());
    let mut textures = textures.lock();
    if let Some(tex) = textures.get(&(icon, px)) {
        return Some(tex.id());
    }
    let tex = ctx.load_texture(format!("icon-{icon:?}-{px}"), icon.render(px)?, TextureOptions::LINEAR);
    let id = tex.id();
    textures.insert((icon, px), tex);
    Some(id)
}

/// Paints `icon` in `color`, as large as fits into the middle of `rect`.
pub fn paint(ui: &Ui, icon: Icon, rect: Rect, color: Color32) {
    paint_on(ui.painter(), icon, rect, color);
}

/// Like [`paint`], with `painter` (and its clip rectangle).
pub fn paint_on(painter: &Painter, icon: Icon, rect: Rect, color: Color32) {
    if !painter.clip_rect().intersects(rect) {
        return;
    }
    let ppp = painter.pixels_per_point();
    let px = (rect.width().min(rect.height()) * ppp).round().max(1.0);
    let side = Vec2::splat(px / ppp);
    let min = (rect.center() - side / 2.0).round_to_pixels(ppp);
    if let Some(tex) = texture(painter.ctx(), icon, px as u32) {
        painter.image(tex, Rect::from_min_size(min, side), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), color);
    }
}

/// `icon` as part of a widget, `size` points large, in the colour of the widget's text:
/// `ui.button((icons::atom(Icon::Add, icons::SIZE), "Add"))`.
pub fn atom<'a>(icon: Icon, size: f32) -> Atom<'a> {
    Atom::paint(Vec2::splat(size), move |ui, args| paint(ui, icon, args.rect, args.fallback_text_color))
}

/// `icon` as part of a widget, `size` points large, in `color`.
pub fn colored_atom<'a>(icon: Icon, size: f32, color: Color32) -> Atom<'a> {
    Atom::paint(Vec2::splat(size), move |ui, args| paint(ui, icon, args.rect, color))
}

/// `icon` on its own, `size` points large, in `color` (for a hover text on the response).
pub fn show(ui: &mut Ui, icon: Icon, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint(ui, icon, rect, color);
    resp
}

/// A label with `icon` before `text`, both in the colour of text.
pub fn label(ui: &mut Ui, icon: Icon, text: impl Into<egui::WidgetText>) -> Response {
    ui.horizontal(|ui| {
        let color = ui.visuals().text_color();
        show(ui, icon, SIZE, color);
        ui.label(text)
    })
    .inner
}

/// Room left and right of the icon on a button without text: less than the padding of a button, so
/// that the button is about as wide as high.
const BUTTON_MARGIN: f32 = 5.0;

/// A button showing `icon` alone, with `hint` as hover text; at least `min_size` large.
pub fn button(ui: &mut Ui, icon: Icon, min_size: Vec2, hint: &str) -> Response {
    colored_button(ui, icon, None, min_size, hint)
}

/// Like [`button`], with the icon in `color` (or else in the colour of the text of a button).
pub fn colored_button(ui: &mut Ui, icon: Icon, color: Option<Color32>, min_size: Vec2, hint: &str) -> Response {
    let own = Vec2::new(SIZE + 2.0 * BUTTON_MARGIN, SIZE + 2.0 * ui.spacing().button_padding.y);
    // The icon is painted over an empty button: the contents of a button larger than they are sit at
    // its left.
    let resp = ui.add(egui::Button::new("").min_size(min_size.max(own)));
    let color = color.unwrap_or_else(|| ui.style().interact(&resp).text_color());
    paint(ui, icon, Rect::from_center_size(resp.rect.center(), Vec2::splat(SIZE)), color);
    resp.on_hover_text(hint)
}

/// Paints the icon of a [`egui::collapsing_header::CollapsingState`]'s toggle button.
pub fn tree_toggle(ui: &mut Ui, openness: f32, response: &Response) {
    let color = ui.style().interact(response).fg_stroke.color;
    let icon = if openness < 0.5 { Icon::Closed } else { Icon::Opened };
    paint(ui, icon, Rect::from_center_size(response.rect.center(), Vec2::splat(SMALL)), color);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every icon renders: white strokes (or a white shape) on transparency.
    #[test]
    fn every_icon_renders() {
        for &icon in Icon::ALL {
            let image = icon.render(24).unwrap_or_else(|| panic!("{icon:?} does not render"));
            let drawn = image.pixels.iter().filter(|p| p.a() > 0).count();
            assert!(drawn > 20, "{icon:?}: {drawn} pixels drawn");
            assert!(image.pixels.iter().all(|p| p.r() == p.a() && p.g() == p.a() && p.b() == p.a()), "{icon:?} is not white");
        }
        // Filled shapes are filled in the middle, outlines are not.
        let middle = |icon: Icon| icon.render(24).unwrap().pixels[12 * 24 + 12].a();
        assert_eq!((middle(Icon::Swatch), middle(Icon::Dot), middle(Icon::Folder)), (255, 255, 0));
    }
}
