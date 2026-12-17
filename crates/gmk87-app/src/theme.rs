//! Cores, letras e controles próprios. Visual de app de periféricos: barra lateral quase preta,
//! conteúdo grafite em cartões arredondados, botão principal branco e destaque laranja.

use std::ops::RangeInclusive;
use std::sync::Arc;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Pos2, Rect, Sense, Stroke, StrokeKind, TextStyle, Vec2,
};

/// Fundo do conteúdo.
pub const BG: Color32 = Color32::from_rgb(25, 25, 27);
/// Barra lateral.
pub const SIDEBAR: Color32 = Color32::from_rgb(17, 17, 19);
/// Cartões e linhas de lista.
pub const PANEL: Color32 = Color32::from_rgb(38, 38, 41);
/// Botões, item escolhido, cartão sob o cursor.
pub const RAISED: Color32 = Color32::from_rgb(50, 50, 54);
pub const LINE: Color32 = Color32::from_rgb(62, 62, 67);
pub const TEXT: Color32 = Color32::from_rgb(237, 237, 239);
pub const MUTED: Color32 = Color32::from_rgb(145, 145, 151);
pub const ACCENT: Color32 = Color32::from_rgb(255, 122, 26);
pub const ON_ACCENT: Color32 = Color32::from_rgb(30, 16, 4);
/// Botão principal: branco com letra escura.
pub const PRIMARY: Color32 = Color32::from_rgb(244, 244, 245);
pub const ON_PRIMARY: Color32 = Color32::from_rgb(20, 20, 22);
pub const GREEN: Color32 = Color32::from_rgb(110, 205, 135);
pub const ORANGE: Color32 = Color32::from_rgb(240, 186, 84);
pub const RED: Color32 = Color32::from_rgb(235, 104, 92);
pub const BLUE: Color32 = Color32::from_rgb(120, 172, 236);

/// Letra das legendas e títulos (Bahnschrift, parecida com a gravação das teclas).
pub fn legend(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("legenda".into()))
}

/// Usa as letras do Windows se existirem; sem elas, fica a padrão do egui.
fn fonts() -> FontDefinitions {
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
    let text = family("texto", "segoeui.ttf");
    let legend = family("bahn", "bahnschrift.ttf");
    fonts.families.insert(FontFamily::Proportional, text);
    fonts
        .families
        .insert(FontFamily::Name("legenda".into()), legend);
    fonts
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(egui::Theme::Dark);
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
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(10);
        v.extreme_bg_color = Color32::from_rgb(19, 19, 21);
        v.faint_bg_color = PANEL;
        v.weak_text_color = Some(MUTED);
        v.hyperlink_color = ACCENT;
        v.warn_fg_color = ORANGE;
        v.error_fg_color = RED;
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = Stroke::new(1.0, ON_ACCENT);
        let w = &mut v.widgets;
        let none = Color32::TRANSPARENT;
        for (w, fill, line) in [
            (&mut w.noninteractive, PANEL, LINE),
            (&mut w.inactive, RAISED, none),
            (&mut w.hovered, Color32::from_rgb(62, 62, 67), none),
            (&mut w.active, Color32::from_rgb(74, 74, 80), ACCENT),
            (&mut w.open, RAISED, ACCENT),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.0, TEXT);
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
        }
    });
}

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(16.0)
}

/// Linha de lista, como as do cartão de configurações: fundo um pouco mais claro, cantos redondos.
pub fn row() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(14, 10))
}

/// Botão principal: branco, letra escura.
pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text).color(ON_PRIMARY).strong()).fill(PRIMARY)
}

/// Título de seção com a explicação curta ao lado, em cinza.
pub fn section(ui: &mut egui::Ui, title: &str, note: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(title).font(legend(15.5)).color(TEXT));
        if !note.is_empty() {
            ui.label(egui::RichText::new(note).small().color(MUTED));
        }
    });
}

/// Ícones da interface, desenhados (a letra não tem esses sinais).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Light,
    Keys,
    Screen,
    Clock,
    Bolt,
    Spark,
    Chevron,
    Plug,
    Side,
    Chip,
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
        Icon::Screen => {
            let body = Rect::from_min_max(p(-0.9, -0.7), p(0.9, 0.45));
            painter.rect_stroke(body, r * 0.15, s, StrokeKind::Middle);
            painter.line_segment([p(0.0, 0.45), p(0.0, 0.8)], s);
            painter.line_segment([p(-0.4, 0.85), p(0.4, 0.85)], s);
        }
        Icon::Clock => {
            painter.circle_stroke(c, r * 0.82, s);
            painter.line_segment([c, p(0.0, -0.5)], s);
            painter.line_segment([c, p(0.38, 0.15)], s);
        }
        Icon::Bolt => {
            let pts = vec![
                p(0.2, -0.95),
                p(-0.5, 0.12),
                p(0.0, 0.12),
                p(-0.2, 0.95),
                p(0.5, -0.15),
                p(0.0, -0.15),
                p(0.2, -0.95),
            ];
            painter.add(egui::Shape::line(pts, s));
        }
        Icon::Spark => {
            for k in 0..4 {
                let a = std::f32::consts::FRAC_PI_4 * k as f32;
                let d = vec2(a.cos(), a.sin()) * r * 0.85;
                painter.line_segment([c - d, c + d], s);
            }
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
        Icon::Chip => {
            let body = Rect::from_center_size(c, vec2(r * 1.15, r * 1.15));
            painter.rect_stroke(body, r * 0.15, s, StrokeKind::Middle);
            for k in [-0.3, 0.3] {
                painter.line_segment([p(k, -0.58), p(k, -0.92)], s);
                painter.line_segment([p(k, 0.58), p(k, 0.92)], s);
                painter.line_segment([p(-0.58, k), p(-0.92, k)], s);
                painter.line_segment([p(0.58, k), p(0.92, k)], s);
            }
        }
        Icon::Side => {
            let body = Rect::from_min_max(p(-0.9, -0.55), p(0.9, 0.55));
            painter.rect_stroke(body, r * 0.15, s, StrokeKind::Middle);
            let bar = Rect::from_min_max(p(0.25, 0.05), p(0.7, 0.3));
            painter.rect_filled(bar, r * 0.08, color);
        }
    }
}

/// Item da barra lateral: ícone e nome; o escolhido ganha fundo.
pub fn nav_item(ui: &mut egui::Ui, selected: bool, enabled: bool, icon_kind: Icon, text: &str) -> egui::Response {
    let size = vec2(ui.available_width(), 36.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, enabled, selected, text));
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 7.0, RAISED);
    } else if enabled && response.hovered() {
        p.rect_filled(rect, 7.0, Color32::from_rgb(30, 30, 33));
    }
    let color = match (enabled, selected) {
        (false, _) => Color32::from_rgb(78, 78, 84),
        (true, true) => TEXT,
        _ => Color32::from_rgb(196, 196, 202),
    };
    let ic = Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0));
    icon(p, ic, icon_kind, color);
    p.text(
        pos2(rect.left() + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(14.0),
        color,
    );
    if response.has_focus() {
        p.rect_stroke(rect, 7.0, Stroke::new(1.0, MUTED), StrokeKind::Inside);
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Ponto de estado (conexão).
pub fn dot(painter: &egui::Painter, at: Pos2, color: Color32) {
    painter.circle_filled(at, 4.0, color);
}

/// Escala de degraus (brilho, velocidade): clique, arraste ou use as setas.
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
            let stroke = Stroke::new(1.0, MUTED);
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
                .rect_filled(bar, 2.0, if on { ACCENT } else { RAISED });
        }
        response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*value), label));
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().text(
            pos2(rect.right() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            value.to_string(),
            legend(15.0),
            MUTED,
        );
    });
}
