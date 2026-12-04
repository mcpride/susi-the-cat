//! Look of the user interface: the elegance theme, made compact for the dense sheets of a translation tool.
//!
//! `Theme::install` restyles egui's own widgets (it writes both of egui's styles). Colours with a meaning
//! come from the installed theme so that they suit the dark and the light variant: errors and warnings
//! from egui's `Visuals` (`error_fg_color`, `warn_fg_color`), the others from [`palette`].

use egui::{Context, ThemePreference, Ui, Vec2};
use elegance::{Palette, Theme};

/// Installs the dark (slate) or the light (frost) variant of the theme.
pub fn apply(ctx: &Context, dark: bool) {
    let mut theme = if dark { Theme::slate() } else { Theme::frost() };
    // elegance's defaults suit airy web-like pages; Susi shows as many rows and controls as possible.
    let ty = &mut theme.typography;
    ty.body = 13.0;
    ty.button = 13.0;
    ty.label = 12.5;
    ty.small = 11.0;
    ty.monospace = 12.5;
    theme.install(ctx);
    ctx.all_styles_mut(|style| {
        let s = &mut style.spacing;
        // egui's buttons in toolbars, menus and lists stay compact; elegance's own widgets (the buttons
        // of the dialogs, tabs) keep the padding of the theme.
        s.button_padding = Vec2::new(8.0, 3.0);
        // Rows of the sheet are 20 points high, including the inline editor.
        s.interact_size = Vec2::new(24.0, 20.0);
        s.item_spacing = Vec2::new(6.0, 4.0);
        // Fields without an explicit width keep the width the dialogs were laid out with.
        s.text_edit_width = egui::style::Spacing::default().text_edit_width;
        let v = &mut style.visuals;
        // elegance fills inactive widgets with the input background, white in the light variant: the rail of a
        // slider vanished on the white dialogs. The panel colour, as in the dark variant, keeps it visible.
        v.widgets.inactive.bg_fill = v.panel_fill;
        v.slider_trailing_fill = true;
    });
    // Both of egui's styles carry the palette now; this keeps `Context::theme` in step with it.
    ctx.set_theme(if dark { ThemePreference::Dark } else { ThemePreference::Light });
}

/// Palette of the installed theme.
pub fn palette(ui: &Ui) -> Palette {
    Theme::current(ui.ctx()).palette
}
