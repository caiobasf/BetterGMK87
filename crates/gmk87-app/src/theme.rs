//! Cores, letras e controles próprios. A paleta parte do teclado: grafite, marfim das legendas e o
//! verde-água do relógio original.

use std::ops::RangeInclusive;
use std::sync::Arc;

use eframe::egui::{
    self, pos2, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Rect,
    Sense, Stroke, StrokeKind, TextStyle, Vec2,
};

pub const BG: Color32 = Color32::from_rgb(20, 24, 26);
pub const PANEL: Color32 = Color32::from_rgb(28, 34, 36);
pub const RAISED: Color32 = Color32::from_rgb(39, 47, 50);
pub const LINE: Color32 = Color32::from_rgb(60, 71, 74);
pub const TEXT: Color32 = Color32::from_rgb(234, 229, 217);
pub const MUTED: Color32 = Color32::from_rgb(150, 162, 160);
pub const ACCENT: Color32 = Color32::from_rgb(112, 214, 196);
pub const ON_ACCENT: Color32 = Color32::from_rgb(13, 30, 28);
pub const GREEN: Color32 = Color32::from_rgb(126, 200, 145);
pub const ORANGE: Color32 = Color32::from_rgb(229, 178, 88);
pub const RED: Color32 = Color32::from_rgb(230, 112, 98);
pub const BLUE: Color32 = Color32::from_rgb(128, 176, 222);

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
        s.spacing.item_spacing = Vec2::new(8.0, 7.0);
        s.spacing.button_padding = Vec2::new(12.0, 5.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.slider_width = 160.0;
        let v = &mut s.visuals;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = Color32::from_rgb(15, 18, 20);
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
            (&mut w.hovered, Color32::from_rgb(52, 62, 66), MUTED),
            (&mut w.active, Color32::from_rgb(62, 74, 78), ACCENT),
            (&mut w.open, RAISED, ACCENT),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, line);
            w.fg_stroke = Stroke::new(1.0, TEXT);
            w.corner_radius = CornerRadius::same(5);
            w.expansion = 0.0;
        }
    });
}

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(14.0)
}

pub fn primary(text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text).color(ON_ACCENT).strong()).fill(ACCENT)
}

/// Aba do menu de cima: o traço marca a página aberta.
pub fn tab(ui: &mut egui::Ui, selected: bool, text: &str) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), legend(16.0), Color32::PLACEHOLDER);
    let size = Vec2::new(galley.size().x + 22.0, 42.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, text));
    let lit = selected || response.hovered() || response.has_focus();
    let pos = rect.center() - galley.size() / 2.0;
    ui.painter()
        .galley(pos, galley, if lit { TEXT } else { MUTED });
    if selected || response.has_focus() {
        let line = Rect::from_min_max(
            pos2(rect.left() + 11.0, rect.bottom() - 3.0),
            pos2(rect.right() - 11.0, rect.bottom()),
        );
        ui.painter().rect_filled(line, 1.0, ACCENT);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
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
