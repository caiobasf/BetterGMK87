//! Colors, fonts and custom controls: a black and a cream theme plus the accent. Colors are read
//! through functions so the theme can change without reopening the app.

use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Pos2, Rect, Sense, Stroke, StrokeKind, TextStyle, Vec2,
};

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
            Self::Dark => crate::i18n::t("Dark"),
            Self::Light => crate::i18n::t("Light"),
            Self::System => crate::i18n::t("Same as Windows"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Accent {
    /// Black on the cream theme, cream on the black one.
    #[default]
    Ink,
    Orange,
    Blue,
    Green,
    Violet,
    Rose,
}

impl Accent {
    pub const ALL: [Self; 6] = [
        Self::Ink,
        Self::Orange,
        Self::Blue,
        Self::Green,
        Self::Violet,
        Self::Rose,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ink => crate::i18n::t("Ink"),
            Self::Orange => crate::i18n::t("Orange"),
            Self::Blue => crate::i18n::t("Blue"),
            Self::Green => crate::i18n::t("Green"),
            Self::Violet => crate::i18n::t("Violet"),
            Self::Rose => crate::i18n::t("Pink"),
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            Self::Ink if is_light() => INK,
            Self::Ink => CREAM,
            Self::Orange => Color32::from_rgb(255, 122, 26),
            Self::Blue => Color32::from_rgb(58, 134, 255),
            Self::Green => Color32::from_rgb(34, 182, 110),
            Self::Violet => Color32::from_rgb(139, 100, 255),
            Self::Rose => Color32::from_rgb(236, 72, 140),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub mode: ThemeMode,
    pub accent: Accent,
    /// False in files from before the glass design, whose default accent was orange.
    #[serde(default)]
    glass: bool,
    /// False in files from before the livery, whose default accent was blue (orange before that).
    #[serde(default)]
    livery: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            mode: ThemeMode::default(),
            accent: Accent::default(),
            glass: true,
            livery: true,
        }
    }
}

impl Appearance {
    /// Old files get the new default accent; an accent the user picked stays. Returns whether the
    /// file was old.
    pub fn migrate(&mut self) -> bool {
        let glass = std::mem::replace(&mut self.glass, true);
        let old = !std::mem::replace(&mut self.livery, true);
        let default = if glass { Accent::Blue } else { Accent::Orange };
        if old && self.accent == default {
            self.accent = Accent::default();
        }
        old
    }
}

pub const CREAM: Color32 = Color32::from_rgb(255, 255, 240);
const INK: Color32 = Color32::from_rgb(27, 27, 29);

/// The six stripes, top to bottom.
pub const STRIPES: [Color32; 6] = [
    Color32::from_rgb(98, 187, 71),
    Color32::from_rgb(253, 184, 39),
    Color32::from_rgb(246, 130, 31),
    Color32::from_rgb(224, 58, 62),
    Color32::from_rgb(150, 61, 151),
    Color32::from_rgb(0, 157, 220),
];

struct Palette {
    /// Behind everything.
    back: Color32,
    /// Floating panels over the stripes.
    glass: Color32,
    /// Boxes inside a floating panel.
    panel: Color32,
    /// Recessed areas inside a panel.
    inset: Color32,
    /// Opaque: dialogs, menus and whatever slides over other content.
    popup: Color32,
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
    /// Opaque parts of controls (slider handle, checkbox).
    solid: Color32,
    /// Text field background.
    field: Color32,
    green: Color32,
    orange: Color32,
    red: Color32,
    blue: Color32,
}

const fn tint(c: u8, alpha: u8) -> Color32 {
    let v = (c as u16 * alpha as u16 / 255) as u8;
    Color32::from_rgba_premultiplied(v, v, v, alpha)
}

const DARK: Palette = Palette {
    back: Color32::from_rgb(15, 15, 17),
    glass: Color32::from_rgb(26, 26, 29),
    panel: tint(255, 9),
    inset: tint(0, 70),
    popup: Color32::from_rgb(34, 34, 38),
    raised: tint(255, 26),
    line: tint(255, 24),
    text: Color32::from_rgb(250, 249, 238),
    muted: Color32::from_rgb(164, 163, 158),
    hover: tint(255, 14),
    nav_text: Color32::from_rgb(218, 217, 208),
    disabled: Color32::from_rgb(100, 100, 100),
    widget_hover: tint(255, 40),
    widget_active: tint(255, 54),
    solid: Color32::from_rgb(72, 72, 78),
    field: tint(0, 100),
    green: Color32::from_rgb(120, 206, 96),
    orange: Color32::from_rgb(253, 184, 39),
    red: Color32::from_rgb(242, 104, 104),
    blue: Color32::from_rgb(84, 186, 236),
};

const LIGHT: Palette = Palette {
    back: CREAM,
    glass: Color32::from_rgb(255, 255, 248),
    panel: tint(0, 7),
    inset: tint(0, 12),
    popup: Color32::from_rgb(255, 255, 248),
    raised: tint(0, 20),
    line: tint(0, 26),
    text: INK,
    muted: Color32::from_rgb(98, 96, 88),
    hover: tint(0, 11),
    nav_text: Color32::from_rgb(54, 53, 49),
    disabled: Color32::from_rgb(158, 156, 146),
    widget_hover: tint(0, 32),
    widget_active: tint(0, 46),
    solid: Color32::from_rgb(210, 208, 196),
    field: tint(255, 220),
    green: Color32::from_rgb(38, 122, 30),
    orange: Color32::from_rgb(158, 88, 4),
    red: Color32::from_rgb(190, 44, 44),
    blue: Color32::from_rgb(0, 102, 160),
};

static IS_LIGHT: AtomicBool = AtomicBool::new(false);
static ACCENT_INDEX: AtomicU8 = AtomicU8::new(0);
/// Packed (light, accent) already applied to egui; 255 = none yet.
static APPLIED: AtomicU8 = AtomicU8::new(u8::MAX);

fn palette() -> &'static Palette {
    if is_light() {
        &LIGHT
    } else {
        &DARK
    }
}

/// Eases a value kept between frames toward `target`; higher `speed` arrives sooner.
pub fn glide(ctx: &egui::Context, id: egui::Id, target: f32, speed: f32) -> f32 {
    let from = ctx.data(|d| d.get_temp::<f32>(id)).unwrap_or(target);
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    let mut value = from + (target - from) * (1.0 - (-speed * dt).exp());
    // Close enough: positions are pixels, the rest goes from 0 to 1.
    let near = if target.abs() > 2.0 || from.abs() > 2.0 { 0.2 } else { 0.004 };
    if (target - value).abs() < near {
        value = target;
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, value));
    value
}

/// Where the stripes run: level from the left edge, then a bend down to the right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Livery {
    pub top: f32,
    /// Height of one stripe.
    pub stripe: f32,
    pub bend: f32,
    /// How far they turn, in radians.
    pub angle: f32,
}

impl Livery {
    pub fn glide(self, ctx: &egui::Context, id: egui::Id) -> Self {
        let to = |name: &str, v: f32, scale: f32| glide(ctx, id.with(name), v * scale, 7.0) / scale;
        Self {
            top: to("top", self.top, 1.0),
            stripe: to("stripe", self.stripe, 10.0),
            bend: to("bend", self.bend, 1.0),
            angle: to("angle", self.angle, 100.0),
        }
    }
}

/// `drawn` goes from 0 to 1 as the stripes run in from the left, the top one ahead.
pub fn stripes(painter: &egui::Painter, rect: Rect, l: Livery, drawn: f32) {
    let band = l.stripe * STRIPES.len() as f32;
    let inner = l.stripe * 3.0;
    let center = pos2(l.bend, l.top + band + inner);
    for (i, color) in STRIPES.into_iter().enumerate() {
        let lead = (drawn * 1.5 - i as f32 * 0.1).clamp(0.0, 1.0);
        if lead <= 0.0 {
            continue;
        }
        let d = (i as f32 + 0.5) * l.stripe;
        let r = band + inner - d;
        let mut path = vec![pos2(rect.left() - 4.0, l.top + d)];
        for k in 0..=24 {
            let a = l.angle * k as f32 / 24.0;
            path.push(center + vec2(a.sin(), -a.cos()) * r);
        }
        let (sin, cos) = l.angle.sin_cos();
        let far = (rect.right() - l.bend).max(0.0) / cos.max(0.2) + band * 2.0;
        path.push(center + vec2(sin, -cos) * r + vec2(cos, sin) * far);
        let shown = rect.with_max_x(rect.left() + rect.width() * lead);
        painter
            .with_clip_rect(shown.intersect(painter.clip_rect()))
            // A bit thicker, so no line shows between two stripes.
            .add(egui::Shape::line(path, Stroke::new(l.stripe + 0.8, color)));
    }
}

pub fn back() -> Color32 {
    palette().back
}

/// Picker-card colors of a theme: background, floating panel and the marks on it.
pub fn sample(light: bool) -> [Color32; 3] {
    let p = if light { &LIGHT } else { &DARK };
    [p.back, p.glass, p.text]
}

pub fn is_light() -> bool {
    IS_LIGHT.load(Ordering::Relaxed)
}

pub fn glass() -> Color32 {
    palette().glass
}
pub fn inset() -> Color32 {
    palette().inset
}
pub fn popup() -> Color32 {
    palette().popup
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
pub fn on_accent() -> Color32 {
    match (ACCENT_INDEX.load(Ordering::Relaxed), is_light()) {
        (0, true) => CREAM,
        (0, false) => INK,
        _ => Color32::WHITE,
    }
}

/// Follows the system in "Windows" mode. Rebuilds the style only on change: call every frame.
/// Between black and cream it first takes a picture of the window, for [`sweep`].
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
    let first = APPLIED.load(Ordering::Relaxed) == u8::MAX;
    let light = if first || light == is_light() || pictured(ctx) {
        light
    } else {
        is_light()
    };
    let key = u8::from(light) << 4 | accent;
    if APPLIED.swap(key, Ordering::Relaxed) == key {
        return;
    }
    IS_LIGHT.store(light, Ordering::Relaxed);
    ACCENT_INDEX.store(accent, Ordering::Relaxed);
    style(ctx);
}

/// The window as it was before the theme changed, and when it did.
#[derive(Clone)]
struct Before {
    picture: egui::TextureHandle,
    since: f64,
}

fn before_id() -> egui::Id {
    egui::Id::unique("theme_before")
}

/// Asks for the picture; true once it came, or did not come in time (hidden window).
fn pictured(ctx: &egui::Context) -> bool {
    const WAIT: f64 = 0.4;
    let asked = egui::Id::unique("theme_asked");
    let now = ctx.input(|i| i.time);
    let taken = egui::Id::unique("theme_picture");
    let picture = ctx.data_mut(|d| d.remove_temp::<Arc<egui::ColorImage>>(taken));
    let since = ctx.data(|d| d.get_temp::<f64>(asked));
    ctx.request_repaint();
    match (since, picture) {
        (Some(_), Some(image)) => {
            let picture = ctx.load_texture("theme_before", image, egui::TextureOptions::LINEAR);
            let before = Before {
                picture,
                since: now,
            };
            ctx.data_mut(|d| {
                d.insert_temp(before_id(), before);
                d.remove::<f64>(asked);
            });
            true
        }
        (Some(at), None) => {
            let late = now - at > WAIT;
            if late {
                ctx.data_mut(|d| d.remove::<f64>(asked));
            }
            late
        }
        (None, _) => {
            ctx.data_mut(|d| d.insert_temp(asked, now));
            let keep = ctx.clone();
            ctx.request_screenshot(move |image| {
                keep.data_mut(|d| d.insert_temp(taken, image));
                keep.request_repaint();
            });
            false
        }
    }
}

/// The six stripes cross the window, wiping the old theme off. Call last in the frame.
pub fn sweep(ctx: &egui::Context) {
    const TIME: f64 = 0.75;
    let Some(before) = ctx.data(|d| d.get_temp::<Before>(before_id())) else {
        return;
    };
    let x = ((ctx.input(|i| i.time) - before.since) / TIME) as f32;
    if x >= 1.0 {
        ctx.data_mut(|d| d.remove::<Before>(before_id()));
        return;
    }
    ctx.request_repaint();
    let x = x * x * (3.0 - 2.0 * x);
    let window = ctx.content_rect();
    let layer = egui::LayerId::new(egui::Order::Debug, before_id());
    let p = ctx.layer_painter(layer);
    // Slanted edge: the top runs ahead of the bottom.
    let slant = window.height() * 0.45;
    let stripe = window.width() * 0.028;
    let band = stripe * STRIPES.len() as f32;
    let front = window.left() + (window.width() + slant + band) * x;
    let quad = |from: f32, to: f32| {
        [
            pos2(from, window.top()),
            pos2(to, window.top()),
            pos2(to - slant, window.bottom()),
            pos2(from - slant, window.bottom()),
        ]
    };
    let mut old = egui::Mesh::with_texture(before.picture.id());
    for at in quad(front, front + slant + window.width() * 2.0) {
        let uv = ((at - window.min) / window.size()).to_pos2();
        old.vertices.push(egui::epaint::Vertex {
            pos: at,
            uv,
            color: Color32::WHITE,
        });
    }
    old.add_triangle(0, 1, 2);
    old.add_triangle(0, 2, 3);
    p.add(old);
    for (i, color) in STRIPES.into_iter().enumerate() {
        let to = front - stripe * i as f32;
        let corners = quad(to - stripe - 0.8, to).to_vec();
        p.add(egui::Shape::convex_polygon(corners, color, Stroke::NONE));
    }
}

/// The time on the drawn keyboard's screen (Bahnschrift).
pub fn digits(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("digits".into()))
}

/// Captions and titles (Montserrat SemiBold).
pub fn legend(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("legend".into()))
}

/// Keycap letters, digits and symbols (Montserrat Medium).
pub fn keycap(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("keycap".into()))
}

/// Keycap modifier and function key names (Montserrat SemiBold).
pub fn keycap_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("keycap-bold".into()))
}

/// Embedded (SIL OFL 1.1, license in `assets/fonts/`): keycaps look the same on any PC.
pub const MONTSERRAT_MEDIUM: &[u8] = include_bytes!("../../../assets/fonts/Montserrat-Medium.ttf");
pub const MONTSERRAT_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Montserrat-SemiBold.ttf");

/// Montserrat, with the Windows fonts for what it lacks.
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
    let mut text = family("text", "segoeui.ttf");
    let mut legend = family("bahn", "bahnschrift.ttf");
    // Chinese: Microsoft YaHei as the last fallback, loaded only if the language needs it.
    if cjk {
        if let Ok(bytes) = std::fs::read(dir.join("msyh.ttc")) {
            fonts
                .font_data
                .insert("yahei".into(), Arc::new(FontData::from_owned(bytes)));
            text.insert(1, "yahei".into());
            legend.insert(1, "yahei".into());
        }
    }
    fonts
        .families
        .insert(FontFamily::Name("digits".into()), legend.clone());
    // Montserrat is wide: a bit smaller than the size asked for.
    for (name, bytes, list) in [
        ("ui", MONTSERRAT_MEDIUM, &mut text),
        ("ui-bold", MONTSERRAT_SEMIBOLD, &mut legend),
    ] {
        let mut data = FontData::from_static(bytes);
        data.tweak.scale = 0.92;
        fonts.font_data.insert(name.into(), Arc::new(data));
        list.insert(0, name.into());
    }
    fonts.families.insert(FontFamily::Proportional, text);
    fonts
        .families
        .insert(FontFamily::Name("legend".into()), legend);
    // Keycaps: Montserrat first; the rest (and Chinese, if loaded) only for glyphs it lacks.
    for (family, name, bytes) in [
        ("keycap", "montserrat-medium", MONTSERRAT_MEDIUM),
        ("keycap-bold", "montserrat-semibold", MONTSERRAT_SEMIBOLD),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let mut list = default.clone();
        list.insert(0, name.into());
        if fonts.font_data.contains_key("yahei") {
            list.insert(1, "yahei".into());
        }
        fonts.families.insert(FontFamily::Name(family.into()), list);
    }
    fonts
}

pub fn apply(ctx: &egui::Context, look: Appearance) {
    ctx.set_fonts(fonts(false));
    ctx.set_theme(egui::Theme::Dark);
    sync(ctx, look);
}

/// Once; the fonts stay loaded afterwards.
pub fn load_cjk(ctx: &egui::Context) {
    static LOADED: AtomicBool = AtomicBool::new(false);
    if !LOADED.swap(true, Ordering::Relaxed) {
        ctx.set_fonts(fonts(true));
    }
}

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
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = popup();
        v.window_stroke = Stroke::new(1.0, line());
        v.window_corner_radius = CornerRadius::same(12);
        v.extreme_bg_color = field();
        v.faint_bg_color = panel();
        v.weak_text_color = Some(muted());
        v.hyperlink_color = accent();
        v.warn_fg_color = orange();
        v.error_fg_color = red();
        v.selection.bg_fill = accent();
        v.selection.stroke = Stroke::new(1.0, on_accent());
        v.slider_trailing_fill = true;
        let w = &mut v.widgets;
        let none = Color32::TRANSPARENT;
        for (w, fill, line) in [
            (&mut w.noninteractive, panel(), line()),
            (&mut w.inactive, raised(), none),
            (&mut w.hovered, widget_hover(), none),
            (&mut w.active, widget_active(), accent()),
            (&mut w.open, raised(), accent()),
        ] {
            w.bg_fill = palette().solid;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.0, text());
            w.corner_radius = CornerRadius::same(8);
            w.expansion = 0.0;
        }
    });
}

/// A box inside a floating panel.
pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(panel())
        .stroke(Stroke::new(1.0, line()))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(16.0)
}

pub fn row() -> egui::Frame {
    egui::Frame::new()
        .fill(panel())
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(14, 10))
}

/// A dialog over the whole window.
pub fn modal(id: &'static str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id)).frame(
        egui::Frame::new()
            .fill(popup())
            .stroke(Stroke::new(1.0, line()))
            .corner_radius(CornerRadius::same(16))
            .shadow(egui::Shadow {
                offset: [0, 6],
                blur: 24,
                spread: 0,
                color: Color32::from_black_alpha(90),
            })
            .inner_margin(20.0),
    )
}

/// A floating panel over the stripes.
pub fn floating(painter: &egui::Painter, rect: Rect) {
    let round = CornerRadius::same(16);
    let shadow = egui::Shadow {
        offset: [0, 5],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(if is_light() { 40 } else { 110 }),
    };
    painter.add(shadow.as_shape(rect, round));
    painter.rect_filled(rect, round, glass());
    painter.rect_stroke(rect, round, Stroke::new(1.0, line()), StrokeKind::Inside);
}

pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text).color(on_accent()).strong()).fill(accent())
}

/// For what cannot be undone.
pub fn danger(text: &str) -> egui::Button<'static> {
    let fill = Color32::from_rgb(196, 34, 40);
    egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).strong()).fill(fill)
}

pub fn section(ui: &mut egui::Ui, title: &str, note: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(title).font(legend(15.5)).color(text()));
        if !note.is_empty() {
            ui.label(egui::RichText::new(note).small().color(muted()));
        }
    });
}

/// Drawn by hand: the interface font has no such symbols.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Light,
    Keys,
    Screen,
    Chevron,
    Plug,
    Menu,
    Help,
    Gear,
    Macro,
    Profiles,
    Hook,
    Eye,
    EyeOff,
    Usb,
    Radio,
    Bluetooth,
    Extras,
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
        Icon::Help => {
            painter.circle_stroke(c, r * 0.88, s);
            painter.text(c, Align2::CENTER_CENTER, "?", legend(r * 1.35), color);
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
        Icon::Macro => {
            for (y, w) in [(-0.6, 1.5), (-0.15, 1.1), (0.3, 0.7)] {
                painter.line_segment([p(-0.85, y), p(-0.85 + w, y)], s);
            }
            let tri = vec![p(0.3, 0.25), p(0.3, 0.9), p(0.88, 0.575)];
            painter.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Profiles => {
            for k in 0..3 {
                let d = k as f32 * 0.28;
                let card = Rect::from_min_max(p(-0.85 + d, -0.75 + d), p(0.3 + d, 0.2 + d));
                painter.rect_stroke(card, r * 0.15, s, StrokeKind::Middle);
            }
        }
        Icon::Eye | Icon::EyeOff => {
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
        Icon::Usb => {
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

/// `fold` goes from 0 (expanded) to 1 (collapsed: only the icon; the name shows on hover). `pill`
/// is where the mark of the selected item is now: the text changes color as it passes.
pub fn nav_item(
    ui: &mut egui::Ui,
    selected: bool,
    icon_kind: Icon,
    text: &str,
    indent: f32,
    fold: f32,
    pill: Option<Rect>,
) -> egui::Response {
    let size = vec2(ui.available_width(), 34.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, text));
    let indent = indent * (1.0 - fold);
    let body = Rect::from_min_max(pos2(rect.left() + indent, rect.top()), rect.max);
    // The filled pill behind the selected item slides, so the sidebar draws it.
    let ctx = ui.ctx();
    let on = pill.map_or(f32::from(u8::from(selected)), |r| {
        1.0 - ((r.top() - rect.top()).abs() / rect.height()).min(1.0)
    });
    let over = ctx.animate_bool_with_time(response.id.with("over"), response.hovered(), 0.12);
    let p = ui.painter();
    if !selected {
        p.rect_filled(body, 10.0, hover().gamma_multiply(over));
    }
    let color = nav_text().lerp_to_gamma(on_accent(), on);
    let body = body.translate(vec2(2.0 * over * (1.0 - on) * (1.0 - fold), 0.0));
    let at = pos2(body.left() + 20.0, body.center().y);
    icon(p, Rect::from_center_size(at, Vec2::splat(16.0)), icon_kind, color);
    nav_label(p, body, text, color, fold);
    if response.has_focus() {
        p.rect_stroke(body, 10.0, Stroke::new(1.0, muted()), StrokeKind::Inside);
    }
    let response = if fold > 0.5 {
        response.on_hover_text(text)
    } else {
        response
    };
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The name fades out in the first half of the fold, before the panel narrows over it.
pub fn nav_label(p: &egui::Painter, row: Rect, text: &str, color: Color32, fold: f32) {
    let ink = (1.0 - fold * 2.0).clamp(0.0, 1.0);
    if ink > 0.0 {
        p.text(
            pos2(row.left() + 38.0, row.center().y),
            Align2::LEFT_CENTER,
            text,
            FontId::proportional(14.0),
            color.gamma_multiply(ink),
        );
    }
}

/// The rounded bar at the top of the window; `add` puts the buttons in it.
pub fn toolbar(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(popup())
        .stroke(Stroke::new(1.0, line()))
        .corner_radius(CornerRadius::same(16))
        .shadow(egui::Shadow {
            offset: [0, 2],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(if is_light() { 50 } else { 120 }),
        })
        .inner_margin(egui::Margin::symmetric(3, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                add(ui);
            });
        });
}

pub fn toolbar_button(ui: &mut egui::Ui, role: egui::Role, selected: bool, text: &str) -> bool {
    toolbar_item(ui, role, selected, text, None).clicked()
}

fn toolbar_item(
    ui: &mut egui::Ui,
    role: egui::Role,
    selected: bool,
    text: &str,
    pill: Option<egui::Rangef>,
) -> egui::Response {
    let font = FontId::proportional(13.5);
    let width = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), self::text())
        .size()
        .x;
    let (rect, response) = ui.allocate_exact_size(vec2(width + 24.0, 26.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(role, true, selected, text));
    let ctx = ui.ctx();
    let on = pill.map_or(f32::from(u8::from(selected)), |r| {
        let shared = r.max.min(rect.right()) - r.min.max(rect.left());
        (shared / rect.width()).clamp(0.0, 1.0)
    });
    let over = ctx.animate_bool_with_time(response.id.with("over"), response.hovered(), 0.12);
    let p = ui.painter();
    if !selected {
        p.rect_filled(rect, 13.0, hover().gamma_multiply(over));
    }
    let color = muted()
        .lerp_to_gamma(self::text(), over)
        .lerp_to_gamma(on_accent(), on);
    p.text(rect.center(), Align2::CENTER_CENTER, text, font, color);
    if response.has_focus() {
        p.rect_stroke(rect, 13.0, Stroke::new(1.0, muted()), StrokeKind::Inside);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Goes inside a [`toolbar`]. The pill slides to the chosen tab.
pub fn tabs<T: PartialEq + Copy>(ui: &mut egui::Ui, current: &mut T, items: &[(T, &str)]) {
    tabs_with_news(ui, current, items, &[]);
}

/// `news` puts a dot on one tab, with the text shown on hover.
pub fn tabs_with_news<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    current: &mut T,
    items: &[(T, &str)],
    news: &[Option<(T, &str)>],
) {
    let pill = ui.painter().add(egui::Shape::Noop);
    let left = ui.min_rect().left();
    let id = egui::Id::unique("tab_pill").with(items[0].1);
    let (x_id, width_id) = (id.with("x"), id.with("width"));
    // Where it was in the last frame.
    let was = ui.ctx().data(|d| {
        let x = left + d.get_temp::<f32>(x_id)?;
        Some(egui::Rangef::new(x, x + d.get_temp::<f32>(width_id)?))
    });
    let mut at = None;
    for &(value, text) in items {
        let mut item = toolbar_item(ui, egui::Role::Tab, *current == value, text, was);
        if let Some((_, hint)) = news.iter().flatten().find(|n| n.0 == value) {
            news_dot(ui.painter(), item.rect.right_top() + vec2(-9.0, 7.0));
            item = item.on_hover_text(*hint);
        }
        if item.clicked() {
            *current = value;
        }
        if *current == value {
            at = Some(item.rect);
        }
    }
    if let Some(r) = at {
        let x = left + glide(ui.ctx(), x_id, r.left() - left, 16.0);
        let width = glide(ui.ctx(), width_id, r.width(), 16.0);
        let rect = Rect::from_min_size(pos2(x, r.top()), vec2(width, r.height()));
        ui.painter()
            .set(pill, egui::Shape::rect_filled(rect, 13.0, accent()));
    }
}

/// Something new is waiting here.
pub fn news_dot(painter: &egui::Painter, at: Pos2) {
    painter.circle_filled(at, 5.5, glass());
    painter.circle_filled(at, 4.0, STRIPES[3]);
}

pub fn dot(painter: &egui::Painter, at: Pos2, color: Color32) {
    painter.circle_filled(at, 4.0, color);
}

/// Name and value over a thin track that fills with the accent color.
pub fn slider(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut u8,
    range: RangeInclusive<u8>,
    show: impl Fn(u8) -> String,
) -> egui::Response {
    let (first, last) = (*range.start(), *range.end());
    let span = f32::from(last - first).max(1.0);
    let width = ui.available_width().min(320.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 42.0), Sense::click_and_drag());
    let track = Rect::from_min_max(
        pos2(rect.left() + 7.0, rect.bottom() - 13.0),
        pos2(rect.right() - 7.0, rect.bottom() - 9.0),
    );
    if let Some(p) = response.interact_pointer_pos() {
        let f = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
        *value = first + (f * span).round() as u8;
    }
    if response.has_focus() {
        let (more, less) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::ArrowLeft),
            )
        });
        if more {
            *value = value.saturating_add(1).min(last);
        }
        if less {
            *value = value.saturating_sub(1).max(first);
        }
    }
    response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*value), label));
    let p = ui.painter();
    let y = rect.top() + 9.0;
    let name = label.to_uppercase();
    p.text(pos2(rect.left(), y), Align2::LEFT_CENTER, name, legend(12.0), text());
    p.text(
        pos2(rect.right(), y),
        Align2::RIGHT_CENTER,
        show(*value),
        legend(13.0),
        muted(),
    );
    let at = pos2(
        track.left() + track.width() * f32::from(value.saturating_sub(first)) / span,
        track.center().y,
    );
    p.rect_filled(track, 2.0, raised());
    p.rect_filled(Rect::from_min_max(track.min, pos2(at.x, track.bottom())), 2.0, accent());
    p.circle_filled(at, 7.0, Color32::WHITE);
    p.circle_stroke(at, 7.0, Stroke::new(1.0, line()));
    p.circle_filled(at, 4.5, accent());
    if response.has_focus() {
        p.circle_stroke(at, 10.0, Stroke::new(1.0, muted()));
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn eyebrow(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .font(legend(11.0))
            .extra_letter_spacing(1.1)
            .color(muted()),
    );
}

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

pub fn spec(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        eyebrow(ui, label);
        ui.label(egui::RichText::new(value).size(15.0).color(self::text()));
    });
}
