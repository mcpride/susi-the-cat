//! Look of the user interface: an elegance theme, made compact for the dense sheets of a translation tool.
//!
//! The settings choose a theme for the dark and one for the light variant (`dark_theme`, `light_theme`:
//! keywords of elegance's built-in themes). `Theme::install` restyles egui's own widgets (it writes both of
//! egui's styles). Colours with a meaning come from the installed theme so that they suit every theme:
//! errors and warnings from egui's `Visuals` (`error_fg_color`, `warn_fg_color`), the others from [`palette`].

use egui::{Context, ThemePreference, Ui, Vec2};
use elegance::{BuiltInTheme, Palette, Theme};
use susi_core::settings::Settings;

/// The themes of the dark variant.
const DARK: [BuiltInTheme; 2] = [BuiltInTheme::Slate, BuiltInTheme::Charcoal];
/// The themes of the light variant.
const LIGHT: [BuiltInTheme; 2] = [BuiltInTheme::Frost, BuiltInTheme::Paper];

/// Keyword of `theme` in the settings: `slate`, `charcoal`, `frost` or `paper`.
fn keyword(theme: BuiltInTheme) -> String {
    theme.label().to_lowercase()
}

/// The theme of the dark or the light variant chosen in `s`; the default one for a keyword that is unknown
/// or names a theme of the other variant.
pub fn chosen(s: &Settings, dark: bool) -> BuiltInTheme {
    let (themes, keyword, default) =
        if dark { (DARK, &s.dark_theme, Settings::default().dark_theme) } else { (LIGHT, &s.light_theme, Settings::default().light_theme) };
    let find = |k: &str| themes.into_iter().find(|t| t.label().eq_ignore_ascii_case(k.trim()));
    find(keyword).or_else(|| find(&default)).unwrap_or(themes[0])
}

/// The theme `s` shows: the chosen one of the dark or the light variant.
pub fn shown(s: &Settings) -> BuiltInTheme {
    chosen(s, s.dark_mode)
}

/// Selection of the theme of the dark or the light variant.
pub fn combo(ui: &mut Ui, s: &mut Settings, dark: bool) {
    let current = chosen(s, dark);
    let (themes, value) = if dark { (DARK, &mut s.dark_theme) } else { (LIGHT, &mut s.light_theme) };
    egui::ComboBox::from_id_salt(("theme", dark)).selected_text(current.label()).show_ui(ui, |ui| {
        for theme in themes {
            if ui.selectable_label(theme == current, theme.label()).clicked() {
                *value = keyword(theme);
            }
        }
    });
}

/// Installs the theme `s` shows.
pub fn apply(ctx: &Context, s: &Settings) {
    let dark = s.dark_mode;
    let mut theme = shown(s).theme();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_for_each_variant() {
        let mut s = Settings::default();
        assert_eq!((chosen(&s, true), chosen(&s, false)), (BuiltInTheme::Charcoal, BuiltInTheme::Paper));
        s.dark_theme = "Slate".into();
        s.light_theme = "frost".into();
        assert_eq!((chosen(&s, true), chosen(&s, false)), (BuiltInTheme::Slate, BuiltInTheme::Frost));
        // A theme of the other variant or an unknown one: the default.
        s.dark_theme = "paper".into();
        s.light_theme = "neon".into();
        assert_eq!((chosen(&s, true), chosen(&s, false)), (BuiltInTheme::Charcoal, BuiltInTheme::Paper));
        for theme in DARK.into_iter().chain(LIGHT) {
            s.dark_theme = keyword(theme);
            s.light_theme = keyword(theme);
            assert!(chosen(&s, true) == theme || chosen(&s, false) == theme, "{theme:?}");
        }
    }

    #[test]
    fn installs_the_theme_shown() {
        let ctx = Context::default();
        for (dark, keyword, theme) in [(true, "slate", Theme::slate()), (false, "frost", Theme::frost()), (true, "charcoal", Theme::charcoal())] {
            let s = Settings { dark_mode: dark, dark_theme: keyword.into(), light_theme: keyword.into(), ..Settings::default() };
            apply(&ctx, &s);
            assert_eq!(Theme::current(&ctx).palette.bg, theme.palette.bg, "{keyword}");
            assert_eq!(ctx.theme() == egui::Theme::Dark, dark);
        }
    }
}
