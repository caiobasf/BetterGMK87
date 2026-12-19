//! Colors, fonts and custom controls. Two themes (dark, graphite; light, warm paper) and the
//! chosen accent color; colors are read on the fly through functions so the theme can change
//! without reopening the app.

use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Pos2, Rect, Sense, Stroke, StrokeKind, TextStyle, Vec2,
};

/// Light, dark, or whatever Windows uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemeMode {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::System];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => crate::i18n::t("Escuro"),
            Self::Light => crate::i18n::t("Claro"),
            Self::System => crate::i18n::t("Do Windows"),
        }
    }
}

/// Accent color (selection, scales, current step).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Accent {
    #[default]
    Orange,
    Blue,
    Green,
    Violet,
    Rose,
}

impl Accent {
    pub const ALL: [Self; 5] = [
        Self::Orange,
        Self::Blue,
        Self::Green,
        Self::Violet,
        Self::Rose,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Orange => crate::i18n::t("Laranja"),
            Self::Blue => crate::i18n::t("Azul"),
            Self::Green => crate::i18n::t("Verde"),
            Self::Violet => crate::i18n::t("Violeta"),
            Self::Rose => crate::i18n::t("Rosa"),
        }
    }

    pub const fn color(self) -> Color32 {
        match self {
            Self::Orange => Color32::from_rgb(255, 122, 26),
            Self::Blue => Color32::from_rgb(58, 134, 255),
            Self::Green => Color32::from_rgb(34, 182, 110),
            Self::Violet => Color32::from_rgb(139, 100, 255),
            Self::Rose => Color32::from_rgb(236, 72, 140),
        }
    }
}

/// Appearance stored in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub mode: ThemeMode,
    pub accent: Accent,
}

/// The colors of a theme.
struct Palette {
    /// Content background.
    bg: Color32,
    /// Sidebar and window title bar.
    sidebar: Color32,
    /// Cards and list rows.
    panel: Color32,
    /// Buttons, selected item, card under the cursor.
    raised: Color32,
    line: Color32,
    text: Color32,
    muted: Color32,
    /// Sidebar item under the cursor.
    hover: Color32,
    /// Sidebar text and disabled item.
    nav_text: Color32,
    disabled: Color32,
    /// Control under the cursor and pressed.
    widget_hover: Color32,
    widget_active: Color32,
    /// Text field background.
    field: Color32,
    /// Primary button and its text.
    primary: Color32,
    on_primary: Color32,
    green: Color32,
    orange: Color32,
    red: Color32,
    blue: Color32,
}

const DARK: Palette = Palette {
    bg: Color32::from_rgb(25, 25, 27),
    sidebar: Color32::from_rgb(17, 17, 19),
    panel: Color32::from_rgb(38, 38, 41),
    raised: Color32::from_rgb(50, 50, 54),
    line: Color32::from_rgb(62, 62, 67),
    text: Color32::from_rgb(237, 237, 239),
    muted: Color32::from_rgb(145, 145, 151),
    hover: Color32::from_rgb(30, 30, 33),
    nav_text: Color32::from_rgb(196, 196, 202),
    disabled: Color32::from_rgb(78, 78, 84),
    widget_hover: Color32::from_rgb(62, 62, 67),
    widget_active: Color32::from_rgb(74, 74, 80),
    field: Color32::from_rgb(19, 19, 21),
    primary: Color32::from_rgb(244, 244, 245),
    on_primary: Color32::from_rgb(20, 20, 22),
    green: Color32::from_rgb(110, 205, 135),
    orange: Color32::from_rgb(240, 186, 84),
    red: Color32::from_rgb(235, 104, 92),
    blue: Color32::from_rgb(120, 172, 236),
};

/// Light, on slightly warm paper, so it is less tiring than pure white.
const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(246, 244, 240),
    sidebar: Color32::from_rgb(236, 233, 227),
    panel: Color32::from_rgb(255, 255, 255),
    raised: Color32::from_rgb(229, 226, 220),
    line: Color32::from_rgb(216, 212, 205),
    text: Color32::from_rgb(28, 27, 25),
    muted: Color32::from_rgb(112, 108, 102),
    hover: Color32::from_rgb(228, 224, 217),
    nav_text: Color32::from_rgb(70, 67, 63),
    disabled: Color32::from_rgb(170, 166, 160),
    widget_hover: Color32::from_rgb(218, 214, 207),
    widget_active: Color32::from_rgb(205, 200, 192),
    field: Color32::from_rgb(250, 249, 246),
    primary: Color32::from_rgb(28, 27, 25),
    on_primary: Color32::from_rgb(250, 249, 246),
    green: Color32::from_rgb(30, 135, 70),
    orange: Color32::from_rgb(176, 100, 8),
    red: Color32::from_rgb(196, 50, 40),
    blue: Color32::from_rgb(36, 96, 196),
};

static IS_LIGHT: AtomicBool = AtomicBool::new(false);
static ACCENT_INDEX: AtomicU8 = AtomicU8::new(0);
/// Theme already applied to egui: (light, accent); 255 = none yet.
static APPLIED: AtomicU8 = AtomicU8::new(u8::MAX);

fn palette() -> &'static Palette {
    if IS_LIGHT.load(Ordering::Relaxed) {
        &LIGHT
    } else {
        &DARK
    }
}

/// Sample colors of a theme, for the picker cards: background, bar, card and a dot.
pub fn sample(light: bool) -> [Color32; 4] {
    let p = if light { &LIGHT } else { &DARK };
    [p.bg, p.sidebar, p.panel, p.muted]
}

pub fn is_light() -> bool {
    IS_LIGHT.load(Ordering::Relaxed)
}

pub fn bg() -> Color32 {
    palette().bg
}
pub fn sidebar() -> Color32 {
    palette().sidebar
}
pub fn panel() -> Color32 {
    palette().panel
}
pub fn raised() -> Color32 {
    palette().raised
}
pub fn line() -> Color32 {
    palette().line
}
pub fn text() -> Color32 {
    palette().text
}
pub fn muted() -> Color32 {
    palette().muted
}
pub fn hover() -> Color32 {
    palette().hover
}
pub fn nav_text() -> Color32 {
    palette().nav_text
}
pub fn disabled() -> Color32 {
    palette().disabled
}
fn widget_hover() -> Color32 {
    palette().widget_hover
}
fn widget_active() -> Color32 {
    palette().widget_active
}
fn field() -> Color32 {
    palette().field
}
pub fn primary_fill() -> Color32 {
    palette().primary
}
pub fn on_primary() -> Color32 {
    palette().on_primary
}
pub fn green() -> Color32 {
    palette().green
}
pub fn orange() -> Color32 {
    palette().orange
}
pub fn red() -> Color32 {
    palette().red
}
pub fn blue() -> Color32 {
    palette().blue
}
pub fn accent() -> Color32 {
    let i = usize::from(ACCENT_INDEX.load(Ordering::Relaxed));
    Accent::ALL[i.min(Accent::ALL.len() - 1)].color()
}
/// Text color on top of the accent.
pub fn on_accent() -> Color32 {
    Color32::from_rgb(255, 255, 255)
}

/// Applies the chosen appearance (and, in "Do Windows" mode, follows the system). Cheap: only
/// rebuilds the style when something changes. Call it every frame.
pub fn sync(ctx: &egui::Context, look: Appearance) {
    let light = match look.mode {
        ThemeMode::Dark => false,
        ThemeMode::Light => true,
        ThemeMode::System => ctx.system_theme() == Some(egui::Theme::Light),
    };
    let accent = Accent::ALL
        .iter()
        .position(|a| *a == look.accent)
        .unwrap_or(0) as u8;
    let key = u8::from(light) << 4 | accent;
    if APPLIED.swap(key, Ordering::Relaxed) == key {
        return;
    }
    IS_LIGHT.store(light, Ordering::Relaxed);
    ACCENT_INDEX.store(accent, Ordering::Relaxed);
    style(ctx);
}

/// Font for captions and titles (Bahnschrift, similar to the key legends).
pub fn legend(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("legenda".into()))
}

/// Uses the Windows fonts if they exist; without them, egui's default stays.
fn fonts(cjk: bool) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR")
        .map_or_else(|| "C:/Windows".into(), std::path::PathBuf::from)
        .join("Fonts");
    let default = fonts.families[&FontFamily::Proportional].clone();
    let mut family = |name: &str, file: &str| {
        let mut list = default.clone();
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            let data = Arc::new(FontData::from_owned(bytes));
            fonts.font_data.insert(name.into(), data);
            list.insert(0, name.into());
        }
        list
    };
    let mut text = family("texto", "segoeui.ttf");
    let mut legend = family("bahn", "bahnschrift.ttf");
    // Chinese: Microsoft YaHei, as a fallback behind the others (only loaded if the language needs it).
    if cjk {
        if let Ok(bytes) = std::fs::read(dir.join("msyh.ttc")) {
            fonts
                .font_data
                .insert("yahei".into(), Arc::new(FontData::from_owned(bytes)));
            text.insert(1, "yahei".into());
            legend.insert(1, "yahei".into());
        }
    }
    fonts.families.insert(FontFamily::Proportional, text);
    fonts
        .families
        .insert(FontFamily::Name("legenda".into()), legend);
    fonts
}

/// Fonts (once, on startup) and the chosen theme.
pub fn apply(ctx: &egui::Context, look: Appearance) {
    ctx.set_fonts(fonts(false));
    ctx.set_theme(egui::Theme::Dark);
    sync(ctx, look);
}

/// Enables the Chinese fonts (once; they stay loaded afterwards).
pub fn load_cjk(ctx: &egui::Context) {
    static LOADED: AtomicBool = AtomicBool::new(false);
    if !LOADED.swap(true, Ordering::Relaxed) {
        ctx.set_fonts(fonts(true));
    }
}

/// egui style built from the current theme's colors.
fn style(ctx: &egui::Context) {
    let light = is_light();
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, legend(21.0)),
            (TextStyle::Body, FontId::proportional(14.5)),
            (TextStyle::Button, FontId::proportional(14.5)),
            (TextStyle::Small, FontId::proportional(12.5)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(14.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.slider_width = 160.0;
        let v = &mut s.visuals;
        v.dark_mode = !light;
        v.panel_fill = bg();
        v.window_fill = panel();
        v.window_stroke = Stroke::new(1.0, line());
        v.window_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = field();
        v.faint_bg_color = panel();
        v.weak_text_color = Some(muted());
        v.hyperlink_color = accent();
        v.warn_fg_color = orange();
        v.error_fg_color = red();
        v.selection.bg_fill = accent();
        v.selection.stroke = Stroke::new(1.0, on_accent());
        let w = &mut v.widgets;
        let none = Color32::TRANSPARENT;
        for (w, fill, line) in [
            (&mut w.noninteractive, panel(), line()),
            (&mut w.inactive, raised(), none),
            (&mut w.hovered, widget_hover(), none),
            (&mut w.active, widget_active(), accent()),
            (&mut w.open, raised(), accent()),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.0, text());
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
        }
    });
}

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(panel())
        .corner_radius(CornerRadius::same(8))
        .inner_margin(16.0)
}

/// List row, like those in the settings card: slightly lighter background, rounded corners.
pub fn row() -> egui::Frame {
    egui::Frame::new()
        .fill(panel())
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(14, 10))
}

/// Primary button: white, dark text.
pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text).color(on_primary()).strong()).fill(primary_fill())
}

/// Section title with a short gray explanation next to it.
pub fn section(ui: &mut egui::Ui, title: &str, note: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(title).font(legend(15.5)).color(text()));
        if !note.is_empty() {
            ui.label(egui::RichText::new(note).small().color(muted()));
        }
    });
}

/// UI icons, drawn by hand (the font has no such symbols).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Light,
    Keys,
    Screen,
    Chevron,
    Plug,
    /// Hamburger menu: collapses and expands the sidebar.
    Menu,
    Bug,
    Gear,
    Update,
    Macro,
    Profiles,
    /// Hooks: a fish hook.
    Hook,
    /// Layer visibility: open and crossed-out eye.
    Eye,
    EyeOff,
    Globe,
    Moon,
    Usb,
    Radio,
    Bluetooth,
    /// Extras: a game controller.
    Extras,
    /// Window title bar buttons.
    Minimize,
    Maximize,
    Restore,
    Close,
}

pub fn icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) / 2.0;
    let s = Stroke::new((r * 0.16).max(1.3), color);
    let p = |x: f32, y: f32| c + vec2(x, y) * r;
    match icon {
        Icon::Light => {
            painter.circle_stroke(c, r * 0.38, s);
            for k in 0..8 {
                let a = std::f32::consts::TAU * k as f32 / 8.0;
                let d = vec2(a.cos(), a.sin());
                painter.line_segment([c + d * r * 0.62, c + d * r * 0.92], s);
            }
        }
        Icon::Keys => {
            let body = Rect::from_center_size(c, vec2(r * 1.9, r * 1.3));
            painter.rect_stroke(body, r * 0.2, s, StrokeKind::Middle);
            for (x, y) in [(-0.5, -0.25), (0.0, -0.25), (0.5, -0.25)] {
                painter.circle_filled(p(x, y), r * 0.09, color);
            }
            painter.line_segment([p(-0.45, 0.3), p(0.45, 0.3)], s);
        }
        Icon::Extras => {
            let body = Rect::from_min_max(p(-0.95, -0.45), p(0.95, 0.5));
            painter.rect_stroke(body, r * 0.45, s, StrokeKind::Middle);
            painter.line_segment([p(-0.62, 0.02), p(-0.22, 0.02)], s);
            painter.line_segment([p(-0.42, -0.18), p(-0.42, 0.22)], s);
            painter.circle_filled(p(0.35, -0.08), r * 0.1, color);
            painter.circle_filled(p(0.6, 0.14), r * 0.1, color);
        }
        Icon::Screen => {
            let body = Rect::from_min_max(p(-0.9, -0.7), p(0.9, 0.45));
            painter.rect_stroke(body, r * 0.15, s, StrokeKind::Middle);
            painter.line_segment([p(0.0, 0.45), p(0.0, 0.8)], s);
            painter.line_segment([p(-0.4, 0.85), p(0.4, 0.85)], s);
        }
        Icon::Chevron => {
            painter.add(egui::Shape::line(
                vec![p(-0.45, -0.2), p(0.0, 0.25), p(0.45, -0.2)],
                s,
            ));
        }
        Icon::Plug => {
            painter.line_segment([p(-0.3, -0.9), p(-0.3, -0.45)], s);
            painter.line_segment([p(0.3, -0.9), p(0.3, -0.45)], s);
            let body = Rect::from_min_max(p(-0.6, -0.45), p(0.6, 0.25));
            painter.rect_stroke(body, r * 0.2, s, StrokeKind::Middle);
            painter.line_segment([p(0.0, 0.25), p(0.0, 0.9)], s);
        }
        Icon::Bug => {
            painter.circle_stroke(p(0.0, 0.2), r * 0.5, s);
            painter.circle_filled(p(0.0, -0.5), r * 0.24, color);
            painter.line_segment([p(0.0, -0.1), p(0.0, 0.65)], s);
            for y in [-0.05, 0.25, 0.55] {
                painter.line_segment([p(-0.5, y), p(-0.9, y - 0.15)], s);
                painter.line_segment([p(0.5, y), p(0.9, y - 0.15)], s);
            }
        }
        Icon::Gear => {
            let tooth = Stroke::new(s.width * 2.2, color);
            for k in 0..6 {
                let a = std::f32::consts::TAU * k as f32 / 6.0;
                let d = vec2(a.cos(), a.sin());
                painter.line_segment([c + d * r * 0.55, c + d * r * 0.88], tooth);
            }
            painter.circle_stroke(c, r * 0.56, s);
            painter.circle_stroke(c, r * 0.2, s);
        }
        Icon::Update => {
            // Two rotating arrows: one arc with its tip and the other, opposite.
            for half in [0.0, std::f32::consts::PI] {
                let pts: Vec<Pos2> = (0..=10)
                    .map(|k| {
                        let a = half + 0.35 + 2.3 * k as f32 / 10.0;
                        c + vec2(a.cos(), a.sin()) * r * 0.72
                    })
                    .collect();
                let tip = pts[pts.len() - 1];
                let a = half + 0.35 + 2.3;
                let back = vec2(a.cos(), a.sin());
                let along = vec2(-a.sin(), a.cos());
                painter.add(egui::Shape::line(pts, s));
                painter.line_segment([tip, tip - along * r * 0.32 + back * r * 0.18], s);
                painter.line_segment([tip, tip - along * r * 0.32 - back * r * 0.18], s);
            }
        }
        Icon::Macro => {
            // Lines of text and a "play" symbol: a sequence that the key types.
            for (y, w) in [(-0.6, 1.5), (-0.15, 1.1), (0.3, 0.7)] {
                painter.line_segment([p(-0.85, y), p(-0.85 + w, y)], s);
            }
            let tri = vec![p(0.3, 0.25), p(0.3, 0.9), p(0.88, 0.575)];
            painter.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Profiles => {
            // Three stacked cards: saved sets of settings.
            for k in 0..3 {
                let d = k as f32 * 0.28;
                let card = Rect::from_min_max(p(-0.85 + d, -0.75 + d), p(0.3 + d, 0.2 + d));
                painter.rect_stroke(card, r * 0.15, s, StrokeKind::Middle);
            }
        }
        Icon::Eye | Icon::EyeOff => {
            // Almond-shaped outline with the pupil.
            let top: Vec<Pos2> = (0..=12)
                .map(|k| {
                    let x = -0.95 + 1.9 * k as f32 / 12.0;
                    p(x, -0.55 * (1.0 - x * x).max(0.0).sqrt())
                })
                .collect();
            let bottom: Vec<Pos2> = top
                .iter()
                .map(|q| Pos2::new(q.x, 2.0 * c.y - q.y))
                .collect();
            painter.add(egui::Shape::line(top, s));
            painter.add(egui::Shape::line(bottom, s));
            painter.circle_filled(c, r * 0.24, color);
            if icon == Icon::EyeOff {
                painter.line_segment(
                    [p(-0.8, 0.75), p(0.8, -0.75)],
                    Stroke::new(s.width * 1.4, color),
                );
            }
        }
        Icon::Hook => {
            painter.line_segment([p(0.2, -0.9), p(0.2, 0.3)], s);
            let arc: Vec<Pos2> = (0..=10)
                .map(|k| {
                    let a = std::f32::consts::PI * k as f32 / 10.0;
                    p(-0.15 + 0.35 * a.cos(), 0.3 + 0.4 * a.sin())
                })
                .collect();
            painter.add(egui::Shape::line(arc, s));
            painter.line_segment([p(-0.5, 0.3), p(-0.5, -0.05)], s);
            painter.circle_stroke(p(0.2, -0.9), r * 0.12, s);
        }
        Icon::Globe => {
            painter.circle_stroke(c, r * 0.85, s);
            painter.line_segment([p(-0.85, 0.0), p(0.85, 0.0)], s);
            let meridian: Vec<Pos2> = (0..=16)
                .map(|k| {
                    let a = std::f32::consts::PI * (k as f32 / 16.0 - 0.5);
                    c + vec2(a.cos() * 0.38, a.sin() * 0.85) * r
                })
                .collect();
            let mirror: Vec<Pos2> = meridian
                .iter()
                .map(|q| pos2(2.0 * c.x - q.x, q.y))
                .collect();
            painter.add(egui::Shape::line(meridian, s));
            painter.add(egui::Shape::line(mirror, s));
        }
        Icon::Moon => {
            // Crescent moon, outlined: an outer arc and an inner, offset arc.
            let outer = r * 0.82;
            let inner_c = c + vec2(0.42, -0.3) * r;
            let mut pts: Vec<Pos2> = (0..=24)
                .map(|k| {
                    let a = 0.35 + (std::f32::consts::TAU - 1.6) * k as f32 / 24.0;
                    c + vec2(a.cos(), a.sin()) * outer
                })
                .collect();
            let (first, last) = (pts[0], pts[pts.len() - 1]);
            let start = (last - inner_c).angle();
            let mut end = (first - inner_c).angle();
            if end > start {
                end -= std::f32::consts::TAU;
            }
            let ri = (last - inner_c).length();
            pts.extend((1..24).map(|k| {
                let a = start + (end - start) * k as f32 / 24.0;
                inner_c + vec2(a.cos(), a.sin()) * ri
            }));
            painter.add(egui::Shape::closed_line(pts, s));
        }
        Icon::Usb => {
            // USB trident: a stem with an arrowhead, one branch with a circle and one with a square.
            painter.line_segment([p(0.0, 0.85), p(0.0, -0.6)], s);
            let tip = vec![p(0.0, -0.95), p(-0.24, -0.58), p(0.24, -0.58)];
            painter.add(egui::Shape::convex_polygon(tip, color, Stroke::NONE));
            painter.add(egui::Shape::line(
                vec![p(0.0, 0.35), p(-0.5, 0.0), p(-0.5, -0.25)],
                s,
            ));
            painter.circle_filled(p(-0.5, -0.3), r * 0.15, color);
            painter.add(egui::Shape::line(
                vec![p(0.0, 0.15), p(0.5, -0.15), p(0.5, -0.35)],
                s,
            ));
            let sq = Rect::from_center_size(p(0.5, -0.42), Vec2::splat(r * 0.26));
            painter.rect_filled(sq, 0.0, color);
            painter.circle_filled(p(0.0, 0.85), r * 0.17, color);
        }
        Icon::Radio => {
            // Radio waves coming out of a point: the 2.4 GHz receiver.
            let base = p(0.0, 0.55);
            painter.circle_filled(base, r * 0.15, color);
            for k in 1..=3 {
                let radius = r * 0.36 * k as f32;
                let pts: Vec<Pos2> = (0..=12)
                    .map(|i| {
                        let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / 12.0 - 0.5) * 1.6;
                        base + vec2(a.cos(), a.sin()) * radius
                    })
                    .collect();
                painter.add(egui::Shape::line(pts, s));
            }
        }
        Icon::Bluetooth => {
            painter.add(egui::Shape::line(
                vec![
                    p(-0.42, -0.42),
                    p(0.4, 0.42),
                    p(0.0, 0.85),
                    p(0.0, -0.85),
                    p(0.4, -0.42),
                    p(-0.42, 0.42),
                ],
                s,
            ));
        }
        Icon::Minimize => {
            painter.line_segment([p(-0.8, 0.0), p(0.8, 0.0)], Stroke::new(1.0, color));
        }
        Icon::Maximize => {
            let body = Rect::from_min_max(p(-0.8, -0.8), p(0.8, 0.8));
            painter.rect_stroke(body, 1.0, Stroke::new(1.0, color), StrokeKind::Inside);
        }
        Icon::Restore => {
            let thin = Stroke::new(1.0, color);
            let front = Rect::from_min_max(p(-0.8, -0.45), p(0.45, 0.8));
            painter.rect_stroke(front, 1.0, thin, StrokeKind::Inside);
            painter.line_segment([p(-0.45, -0.45), p(-0.45, -0.8)], thin);
            painter.line_segment([p(-0.45, -0.8), p(0.8, -0.8)], thin);
            painter.line_segment([p(0.8, -0.8), p(0.8, 0.45)], thin);
            painter.line_segment([p(0.8, 0.45), p(0.45, 0.45)], thin);
        }
        Icon::Close => {
            let thin = Stroke::new(1.1, color);
            painter.line_segment([p(-0.8, -0.8), p(0.8, 0.8)], thin);
            painter.line_segment([p(-0.8, 0.8), p(0.8, -0.8)], thin);
        }
        Icon::Menu => {
            let thin = Stroke::new(1.3, color);
            for y in [-0.6, 0.0, 0.6] {
                painter.line_segment([p(-0.85, y), p(0.85, y)], thin);
            }
        }
    }
}

/// Sidebar item: icon and name; the selected one gets a background. `fold` goes from 0
/// (expanded) to 1 (collapsed: only the icon, the name shows on mouse hover).
pub fn nav_item(
    ui: &mut egui::Ui,
    selected: bool,
    enabled: bool,
    icon_kind: Icon,
    text: &str,
    fold: f32,
) -> egui::Response {
    let size = vec2(ui.available_width(), 36.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, enabled, selected, text));
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 7.0, raised());
    } else if enabled && response.hovered() {
        p.rect_filled(rect, 7.0, hover());
    }
    let color = match (enabled, selected) {
        (false, _) => disabled(),
        (true, true) => self::text(),
        _ => nav_text(),
    };
    let ic = Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0));
    icon(p, ic, icon_kind, color);
    // The name fades out in the first half of the fold, before the panel narrows over it.
    let ink = (1.0 - fold * 2.0).clamp(0.0, 1.0);
    if ink > 0.0 {
        p.text(
            pos2(rect.left() + 38.0, rect.center().y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(14.0),
            color.gamma_multiply(ink),
        );
    }
    if response.has_focus() {
        p.rect_stroke(rect, 7.0, Stroke::new(1.0, muted()), StrokeKind::Inside);
    }
    let response = if fold > 0.5 {
        response.on_hover_text(text)
    } else {
        response
    };
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Page tabs: buttons side by side in a strip, the selected one highlighted.
pub fn tabs<T: PartialEq + Copy>(ui: &mut egui::Ui, current: &mut T, items: &[(T, &str)]) {
    egui::Frame::new()
        .fill(sidebar())
        .corner_radius(CornerRadius::same(9))
        .inner_margin(3.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(value, text) in items {
                    let selected = *current == value;
                    let font = FontId::proportional(14.0);
                    let width = ui
                        .painter()
                        .layout_no_wrap(text.to_string(), font.clone(), self::text())
                        .size()
                        .x;
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(width + 30.0, 30.0), Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Tab, true, selected, text)
                    });
                    let p = ui.painter();
                    if selected {
                        p.rect_filled(rect, 7.0, raised());
                    } else if response.hovered() {
                        p.rect_filled(rect, 7.0, hover());
                    }
                    let color = if selected { self::text() } else { muted() };
                    p.text(rect.center(), Align2::CENTER_CENTER, text, font, color);
                    if response.has_focus() {
                        p.rect_stroke(rect, 7.0, Stroke::new(1.0, muted()), StrokeKind::Inside);
                    }
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        *current = value;
                    }
                }
            });
        });
}

/// [`tabs`] centered in the available width.
pub fn tabs_centered<T: PartialEq + Copy>(ui: &mut egui::Ui, current: &mut T, items: &[(T, &str)]) {
    let font = FontId::proportional(14.0);
    let widths: f32 = items
        .iter()
        .map(|(_, text)| {
            ui.painter()
                .layout_no_wrap(text.to_string(), font.clone(), self::text())
                .size()
                .x
                + 30.0
        })
        .sum();
    // Strip padding (2 x 3) and the gap between tabs.
    let total = widths + 6.0 + 2.0 * items.len().saturating_sub(1) as f32;
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
        tabs(ui, current, items);
    });
}

/// Status dot (connection).
pub fn dot(painter: &egui::Painter, at: Pos2, color: Color32) {
    painter.circle_filled(at, 4.0, color);
}

/// Stepped scale (brightness, speed): click, drag or use the arrow keys.
pub fn steps(ui: &mut egui::Ui, label: &str, value: &mut u8, range: RangeInclusive<u8>) {
    let (first, last) = (*range.start(), *range.end());
    let n = f32::from(last - first + 1);
    ui.horizontal(|ui| {
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(Vec2::new(80.0, 30.0), layout, |ui| {
            ui.set_min_width(80.0);
            ui.label(label);
        });
        let width = (ui.available_width() - 30.0).clamp(110.0, 250.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click_and_drag());
        if let Some(p) = response.interact_pointer_pos() {
            let i = ((p.x - rect.left()) / width * n)
                .floor()
                .clamp(0.0, n - 1.0);
            *value = first + i as u8;
        }
        if response.has_focus() {
            let (more, less) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::ArrowRight),
                    i.key_pressed(egui::Key::ArrowLeft),
                )
            });
            if more {
                *value = (*value + 1).min(last);
            }
            if less {
                *value = value.saturating_sub(1).max(first);
            }
            let stroke = Stroke::new(1.0, muted());
            ui.painter()
                .rect_stroke(rect.expand(3.0), 4.0, stroke, StrokeKind::Outside);
        }
        let cell = width / n;
        for k in 0..=last - first {
            let x = rect.left() + cell * f32::from(k);
            let h = 8.0 + 16.0 * (f32::from(k) + 1.0) / n;
            let bar = Rect::from_min_max(
                pos2(x + 1.5, rect.bottom() - 3.0 - h),
                pos2(x + cell - 1.5, rect.bottom() - 3.0),
            );
            let on = first + k <= *value;
            ui.painter()
                .rect_filled(bar, 2.0, if on { accent() } else { raised() });
        }
        response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*value), label));
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().text(
            pos2(rect.right() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            value.to_string(),
            legend(15.0),
            muted(),
        );
    });
}

/// Small uppercase, letter-spaced label above a value or a block.
pub fn eyebrow(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .font(legend(11.0))
            .extra_letter_spacing(1.1)
            .color(muted()),
    );
}

/// Rounded tag with a colored dot, for states ("up to date", "in testing").
pub fn chip(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let font = FontId::proportional(12.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let size = vec2(galley.size().x + 30.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 12.0, color.gamma_multiply(0.14));
    p.circle_filled(pos2(rect.left() + 12.0, rect.center().y), 3.0, color);
    p.galley(
        pos2(rect.left() + 20.0, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    response
}

/// Label and value pair, like on a spec sheet.
pub fn spec(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        eyebrow(ui, label);
        ui.label(egui::RichText::new(value).size(15.0).color(self::text()));
    });
}
