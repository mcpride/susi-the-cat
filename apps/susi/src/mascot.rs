//! Susi, the cat of the app icon, top right in the main window next to menu bar and toolbar.
//!
//! Every 15 to 30 seconds the cat blinks, winks, flicks its ears or twitches its whiskers, always
//! within its square. Only a click on it makes it meow, with a comic speech bubble next to it: that
//! would distract during work as an occasional animation. The option "Animate the cat in the top
//! right corner" switches the occasional animations off.
//!
//! All poses come from one SVG (`assets/mascot/susi-mascot.svg`): as drawn, it is the idle pose
//! (the app icon); the style sheet of a pose swaps parts for hidden alternatives. The poses are
//! rendered at the exact pixel size of the square, so the cat stays sharp at every display scale.

use std::collections::HashMap;
use std::time::Duration;

use egui::emath::GuiRounding;
use egui::{Color32, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use susi_core::i18n::t;

use crate::app::SusiApp;

const SVG: &[u8] = include_bytes!("../../../assets/mascot/susi-mascot.svg");

/// Colors of the logo: the dark blue of the face, the orange of the translation bubble.
const INK: Color32 = Color32::from_rgb(0x22, 0x42, 0x8F);
const ORANGE: Color32 = Color32::from_rgb(0xFF, 0xB5, 0x47);

/// Pause between two animations in seconds (random within this range).
const PAUSE: (f64, f64) = (15.0, 30.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pose {
    Idle,
    Blink,
    Wink,
    EarLeft,
    EarRight,
    WhiskersUp,
    WhiskersDown,
    Meow,
}

impl Pose {
    #[cfg(test)]
    pub const ALL: [Pose; 8] = [Pose::Idle, Pose::Blink, Pose::Wink, Pose::EarLeft, Pose::EarRight, Pose::WhiskersUp, Pose::WhiskersDown, Pose::Meow];

    /// Parts of the SVG replaced by their alternative: (class hidden, class shown).
    fn swaps(self) -> &'static [(&'static str, &'static str)] {
        const EYE_L: (&str, &str) = ("eye-l", "eye-l-closed");
        const EYE_R: (&str, &str) = ("eye-r", "eye-r-closed");
        match self {
            Pose::Idle => &[],
            Pose::Blink => &[EYE_L, EYE_R],
            Pose::Wink => &[EYE_R],
            Pose::EarLeft => &[("ear-l", "ear-l-flick")],
            Pose::EarRight => &[("ear-r", "ear-r-flick")],
            Pose::WhiskersUp => &[("whiskers", "whiskers-up")],
            Pose::WhiskersDown => &[("whiskers", "whiskers-down")],
            Pose::Meow => &[EYE_L, EYE_R, ("mouth", "mouth-open")],
        }
    }

    /// CSS that turns the SVG into this pose (CSS overrides the `display="none"` attributes).
    fn style_sheet(self) -> String {
        self.swaps().iter().map(|(hide, show)| format!(".{hide}{{display:none}}.{show}{{display:inline}}")).collect()
    }
}

/// The pose as image of `px` × `px` pixels.
pub fn render(pose: Pose, px: u32) -> Option<egui::ColorImage> {
    rasterize(SVG, pose.style_sheet(), px)
}

/// The square SVG `svg` with the injected CSS `style_sheet` as image of `px` × `px` pixels.
fn rasterize(svg: &[u8], style_sheet: String, px: u32) -> Option<egui::ColorImage> {
    use resvg::{tiny_skia, usvg};
    let options = usvg::Options { style_sheet: Some(style_sheet), ..Default::default() };
    let tree = usvg::Tree::from_data(svg, &options).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(px, px)?;
    let scale = px as f32 / tree.size().width();
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Some(egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], pixmap.data()))
}

/// A short animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Blink,
    Wink,
    Ears,
    Whiskers,
    Meow,
}

impl Act {
    /// The occasional animations: all within the square of the cat. The meow (speech bubble
    /// outside the square) only answers a click.
    const OCCASIONAL: [Act; 4] = [Act::Blink, Act::Wink, Act::Ears, Act::Whiskers];

    /// The poses with their duration in milliseconds; the idle pose follows.
    fn frames(self) -> &'static [(Pose, u32)] {
        match self {
            Act::Blink => &[(Pose::Blink, 140), (Pose::Idle, 160), (Pose::Blink, 140)],
            Act::Wink => &[(Pose::Wink, 700)],
            Act::Ears => &[(Pose::EarLeft, 160), (Pose::Idle, 100), (Pose::EarRight, 160), (Pose::Idle, 100), (Pose::EarLeft, 160)],
            Act::Whiskers => &[(Pose::WhiskersUp, 130), (Pose::WhiskersDown, 130), (Pose::WhiskersUp, 130), (Pose::WhiskersDown, 130)],
            Act::Meow => &[(Pose::Meow, 1600)],
        }
    }

    /// The pose `elapsed` seconds after the start and the seconds it still lasts; `None` when the act is over.
    fn pose_at(self, elapsed: f64) -> Option<(Pose, f64)> {
        let mut end = 0.0;
        for &(pose, ms) in self.frames() {
            end += f64::from(ms) / 1000.0;
            if elapsed < end {
                return Some((pose, end - elapsed));
            }
        }
        None
    }
}

/// State of the cat: running animation, start of the next one, rendered poses.
#[derive(Default)]
pub struct Mascot {
    /// Side length of the square in points (the height of the menu bar and the first row of the
    /// toolbar in the last frame; 0 before).
    side: f32,
    /// Running act and its start (egui time in seconds).
    act: Option<(Act, f64)>,
    /// Start of the next act (egui time); `None`: chosen in the next frame.
    next: Option<f64>,
    /// The last act; the next one is a different one.
    last: Option<Act>,
    /// State of the random generator (0: not seeded yet).
    rng: u64,
    /// Rendered poses, `px` × `px` pixels.
    textures: HashMap<Pose, egui::TextureHandle>,
    px: u32,
}

impl Mascot {
    /// Width the header keeps free for the cat: its side length in the last frame, an estimate before.
    pub fn side(&self, ui: &egui::Ui) -> f32 {
        if self.side > 0.0 { self.side } else { 2.0 * ui.spacing().interact_size.y + 5.0 }
    }

    /// Starts `act` at `now`.
    pub fn play(&mut self, act: Act, now: f64) {
        self.act = Some((act, now));
        self.last = Some(act);
        self.next = None;
    }

    /// The pose at `now` and the seconds until it changes by itself (`None`: never). Starts the
    /// next act when it is due, if `animate`.
    pub fn update(&mut self, now: f64, animate: bool) -> (Pose, Option<f64>) {
        if let Some((act, start)) = self.act {
            if let Some((pose, left)) = act.pose_at(now - start) {
                return (pose, Some(left));
            }
            // The pause starts at the end of the act.
            self.act = None;
        }
        if !animate {
            self.next = None;
            return (Pose::Idle, None);
        }
        let next = match self.next {
            Some(next) => next,
            None => {
                let next = now + self.pause();
                self.next = Some(next);
                next
            }
        };
        if now < next {
            return (Pose::Idle, Some(next - now));
        }
        let act = self.pick();
        self.play(act, now);
        match act.pose_at(0.0) {
            Some((pose, left)) => (pose, Some(left)),
            None => (Pose::Idle, None),
        }
    }

    /// Next random number (xorshift64, seeded from the process' random hash keys).
    fn random(&mut self) -> u64 {
        if self.rng == 0 {
            use std::hash::BuildHasher;
            self.rng = std::collections::hash_map::RandomState::new().hash_one(0u8) | 1;
        }
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }

    fn pause(&mut self) -> f64 {
        PAUSE.0 + (PAUSE.1 - PAUSE.0) * (self.random() % 1001) as f64 / 1000.0
    }

    /// A random occasional act other than the last one.
    fn pick(&mut self) -> Act {
        let last = self.last;
        let choices: Vec<Act> = Act::OCCASIONAL.into_iter().filter(|a| Some(*a) != last).collect();
        let i = (self.random() % choices.len() as u64) as usize;
        choices.get(i).copied().unwrap_or(Act::Blink)
    }

    /// The texture of `pose` at `px` × `px` pixels, rendered on first use.
    fn texture(&mut self, ctx: &egui::Context, pose: Pose, px: u32) -> Option<egui::TextureHandle> {
        if px != self.px {
            self.textures.clear();
            self.px = px;
        }
        if let Some(tex) = self.textures.get(&pose) {
            return Some(tex.clone());
        }
        let tex = ctx.load_texture(format!("susi-mascot-{pose:?}"), render(pose, px)?, egui::TextureOptions::LINEAR);
        self.textures.insert(pose, tex.clone());
        Some(tex)
    }
}

/// Paints the cat into the square `rect` (right of menu bar and toolbar) and keeps it moving.
pub fn show(app: &mut SusiApp, ui: &mut egui::Ui, rect: Rect) {
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let rect = rect.round_to_pixels(ppp);
    let m = &mut app.mascot;
    if (rect.height() - m.side).abs() > 0.5 {
        // The header kept the width of the last frame free: lay it out again.
        m.side = rect.height();
        ctx.request_repaint();
    }
    let now = ui.input(|i| i.time);
    let response = ui
        .interact(rect, egui::Id::unique("susi-mascot"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("Susi the CAT\n{}", t("Click to pet Susi")));
    if response.clicked() {
        m.play(Act::Meow, now);
    }
    let (pose, change) = m.update(now, app.settings.animate_mascot);
    let px = (rect.width() * ppp).round() as u32;
    if px > 0
        && let Some(tex) = m.texture(&ctx, pose, px)
    {
        ui.painter().image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    }
    if pose == Pose::Meow {
        speech_bubble(ui, rect, t("Meow!"));
    }
    if let Some(seconds) = change {
        ctx.request_repaint_after(Duration::from_secs_f64(seconds));
    }
}

/// Comic speech bubble with `text` left of the cat in `cat`, its tail pointing at the cat's mouth.
fn speech_bubble(ui: &egui::Ui, cat: Rect, text: &str) {
    let painter = ui.painter();
    let font = egui::FontId::proportional(ui.text_style_height(&egui::TextStyle::Body) * 1.15);
    let galley = painter.layout_no_wrap(text.to_owned(), font, INK);
    let pad = vec2(8.0, 3.0);
    let size = galley.size() + 2.0 * pad;
    let bubble = Rect::from_min_size(pos2(cat.left() - 12.0 - size.x, cat.top() + 1.0), size);
    let stroke = Stroke::new(1.5, INK);
    painter.rect(bubble, 7.0, ORANGE, stroke, StrokeKind::Inside);
    // Tail from the bottom edge to the cat: its base lies `inset` inside the bubble, so its fill
    // covers the bubble's outline there; its own outline starts on the middle of that outline.
    let tip = pos2(cat.left() + 1.0, (cat.top() + 0.6 * cat.height()).max(bubble.bottom() + 6.0));
    let inset = 2.0;
    let base = [pos2(bubble.right() - 24.0, bubble.bottom() - inset), pos2(bubble.right() - 9.0, bubble.bottom() - inset)];
    painter.add(egui::Shape::convex_polygon(vec![base[0], base[1], tip], ORANGE, Stroke::NONE));
    let on_outline = |b: Pos2| b.lerp(tip, (inset - stroke.width / 2.0) / (tip.y - b.y));
    painter.add(egui::Shape::line(vec![on_outline(base[0]), tip, on_outline(base[1])], stroke));
    // Drawn twice, one pixel apart: bold, comic-like letters.
    let pos = bubble.min + pad;
    painter.galley(pos, galley.clone(), INK);
    painter.galley(pos + vec2(1.0 / ui.ctx().pixels_per_point(), 0.0), galley, INK);
}

#[cfg(test)]
mod tests {
    use egui::Color32;

    use super::{Act, INK, Mascot, PAUSE, Pose, rasterize, render};

    fn pixels(pose: Pose, px: u32) -> Vec<Color32> {
        render(pose, px).unwrap().pixels
    }

    #[test]
    fn idle_pose_is_the_app_icon() {
        let icon = rasterize(include_bytes!("../../../assets/app-icon/susi.svg"), String::new(), 128).unwrap();
        assert!(pixels(Pose::Idle, 128) == icon.pixels, "assets/mascot/susi-mascot.svg differs from the app icon");
    }

    #[test]
    fn every_pose_changes_the_cat() {
        let idle = pixels(Pose::Idle, 64);
        for pose in Pose::ALL.into_iter().skip(1) {
            assert!(pixels(pose, 64) != idle, "{pose:?} looks idle");
        }
        // The style sheet shows hidden alternatives: the open mouth of the meow.
        let mouth = 176 * 256 + 100;
        assert_eq!(pixels(Pose::Meow, 256)[mouth], INK);
        assert_eq!(pixels(Pose::Idle, 256)[mouth], Color32::WHITE);
    }

    #[test]
    fn acts_follow_each_other_after_a_pause() {
        let mut m = Mascot::default();
        let (pose, wait) = m.update(0.0, true);
        let wait = wait.unwrap();
        assert_eq!(pose, Pose::Idle);
        assert!((PAUSE.0..=PAUSE.1).contains(&wait), "{wait}");
        let (pose, _) = m.update(wait, true);
        let (act, start) = m.act.unwrap();
        assert_eq!(pose, act.frames()[0].0);
        let length: f64 = act.frames().iter().map(|(_, ms)| f64::from(*ms) / 1000.0).sum();
        let (pose, wait) = m.update(start + length + 0.01, true);
        assert_eq!(pose, Pose::Idle);
        assert!((PAUSE.0..=PAUSE.1).contains(&wait.unwrap()));
        m.update(m.next.unwrap(), true);
        assert!(m.act.unwrap().0 != act, "the same act twice");
    }

    #[test]
    fn only_a_click_meows() {
        let mut m = Mascot::default();
        for _ in 0..200 {
            assert!(m.pick() != Act::Meow);
        }
    }

    #[test]
    fn a_click_plays_even_without_animations() {
        let mut m = Mascot::default();
        assert_eq!(m.update(0.0, false), (Pose::Idle, None));
        m.play(Act::Meow, 1.0);
        assert_eq!(m.update(1.5, false).0, Pose::Meow);
        assert_eq!(m.update(3.0, false), (Pose::Idle, None));
    }
}
