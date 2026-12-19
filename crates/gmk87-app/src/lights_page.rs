//! "Lighting" page: the effect layers (what shows, in which order), the settings of the selected
//! layer, per-key painting and the side LED.

use eframe::egui::{self, vec2, Align2, Color32, CornerRadius, Sense, Stroke, StrokeKind};
use gmk87_proto::lighting::{
    Rgb, EFFECTS, LEDS, MAX_BRIGHTNESS, MAX_SPEED, PER_KEY, SIDE_BREATHING, SIDE_MODES, SIDE_OFF,
    SIDE_SPECTRUM, SIDE_STEADY, SIDE_WAVE,
};

use crate::app::GmkApp;
use crate::gradient::{Direction, MAX_STOPS, PRESETS, WAVE_PRESETS};
use crate::i18n::t;
use crate::keyboard_settings::{SavedLight, SideSettings};
use crate::light_widgets::{self, rgb_to_hsv, Dot, DOT, DOT_GAP};
use crate::tr;
use crate::worker::Conn;
use crate::{board, effects, layers, theme};

/// Preset colors: pure, because that is how the LEDs display them best.
const SWATCHES: [(Rgb, &str); 12] = [
    ([255, 255, 255], "Branco"),
    ([255, 0, 0], "Vermelho"),
    ([255, 96, 0], "Laranja"),
    ([255, 170, 0], "Âmbar"),
    ([255, 255, 0], "Amarelo"),
    ([0, 255, 0], "Verde"),
    ([0, 255, 128], "Menta"),
    ([0, 255, 255], "Ciano"),
    ([0, 96, 255], "Azul-claro"),
    ([0, 0, 255], "Azul"),
    ([128, 0, 255], "Violeta"),
    ([255, 0, 128], "Rosa"),
];

/// Groups to paint at once, by LED.
const GROUPS: [(&str, &[u8]); 5] = [
    ("WASD", &[33, 49, 50, 51]),
    ("Setas", &[73, 82, 83, 84]),
    ("Fileira F", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    ("Números", &[15, 16, 17, 18, 19, 20, 21, 22, 23, 24]),
    (
        "Letras",
        &[
            32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 49, 50, 51, 52, 53, 54, 55, 56, 57, 62, 63, 64,
            65, 66, 67, 68,
        ],
    ),
];

/// What can be changed in the lighting with the current connection.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Support {
    Full,
    /// Project firmware before v6: only the manufacturer's commands.
    Basic,
    /// Stock firmware, over the cable.
    Config,
    None,
}

impl Support {
    /// The app can blend layers and send each frame (project firmware v6 and later).
    fn frames(self) -> bool {
        matches!(self, Self::Full)
    }
}

/// Smallest width of each column of the editor; the space left over is shared among them in the
/// same proportion.
const COL_LAYERS: f32 = 230.0;
const COL_LEVELS: f32 = 200.0;
const COL_COLOR: f32 = 280.0;
const COL_DIRECTION: f32 = 150.0;
/// Limits of the layer column, which is as wide as its longest effect name.
const COL_LAYERS_MIN: f32 = 180.0;
const COL_LAYERS_MAX: f32 = 320.0;
/// Where the name starts in a layer row (after the eye and the icon).
const ROW_TEXT: f32 = 64.0;
/// Smallest width of a column of the effect list.
const COL_EFFECTS: f32 = 190.0;
/// Space on each side of the line between two columns.
const COL_GAP: f32 = 20.0;
/// The card's inner margin (`theme::card`).
const CARD_MARGIN: f32 = 16.0;
/// Space under the card, added to the page's own: the same as the side margins.
const PAGE_BOTTOM: f32 = 14.0;
/// Shortest the card gets; below it the window cuts it.
const MIN_CARD: f32 = 260.0;
/// Height of a row of the layer list.
const ROW: f32 = 40.0;

/// Color of a short message: plain, warning or error.
#[derive(Clone, Copy)]
enum Tone {
    Weak,
    Warn,
    Error,
}

type Note = (Tone, String);

impl GmkApp {
    fn light_support(&self) -> Support {
        match self.conn {
            Conn::Project { lights: true, .. } | Conn::Simulated => Support::Full,
            Conn::Project { .. } => Support::Basic,
            Conn::Connected => Support::Config,
            _ => Support::None,
        }
    }

    /// The lighting as currently chosen, for the large keyboard.
    pub fn light_colors(&self) -> [Color32; LEDS] {
        let frames = self.light_support().frames();
        layers::preview(
            &self.settings.keyboard,
            self.clock.elapsed().as_secs_f64(),
            frames,
        )
    }

    /// Side LED color right now, for the drawn keyboard. The rhythm is approximate.
    pub fn side_color(&self) -> Color32 {
        let s = &self.settings.keyboard.side;
        let t = self.clock.elapsed().as_secs_f32();
        let base = match s.mode {
            SIDE_OFF => return Color32::BLACK,
            SIDE_SPECTRUM => crate::gradient::hue(t * 60.0),
            SIDE_BREATHING if s.rainbow => {
                crate::gradient::hue((t / std::f32::consts::PI).floor() * 50.0)
            }
            SIDE_WAVE if s.rainbow => crate::gradient::hue(t * 90.0),
            _ if s.rainbow => [255, 60, 200],
            _ => s.color,
        };
        // Solid single color: the firmware uses the keys' brightness.
        let brightness = if s.mode == SIDE_STEADY && !s.rainbow {
            self.settings.keyboard.brightness
        } else {
            s.brightness
        };
        let mut level = (f32::from(brightness) / f32::from(MAX_BRIGHTNESS)).powf(0.6);
        match s.mode {
            SIDE_BREATHING => level *= 0.5 - 0.5 * (t * 2.0).cos(),
            SIDE_WAVE => level *= 0.55 + 0.45 * (t * 3.0).sin(),
            _ => {}
        }
        let [r, g, b] = base.map(|v| (f32::from(v) * level) as u8);
        Color32::from_rgb(r, g, b)
    }

    pub fn lights_touch(&mut self, touch: &board::Touch) {
        if touch.side {
            self.lights_tab = LightsTab::Side;
        }
        let k = &mut self.settings.keyboard;
        let led = touch
            .pressed
            .and_then(|p| board::keys().iter().find(|key| key.position == p)?.led);
        if let Some(led) = led.filter(|_| {
            k.selected().is_some_and(|a| a.effect == PER_KEY)
                && self.lights_tab == LightsTab::Animations
        }) {
            if k.paint(led, self.paint) {
                self.lights_changed();
            }
        }
    }

    /// The lighting changed: it goes to the keyboard and is kept in the selected layer.
    pub fn lights_changed(&mut self) {
        self.settings.keyboard.lights_set = true;
        self.settings.keyboard.mirror();
        self.keyboard_dirty = true;
    }

    pub fn lights_page(&mut self, ui: &mut egui::Ui) {
        let support = self.light_support();
        match self.lights_tab {
            LightsTab::Animations => self.layers_tab(ui, support),
            LightsTab::Side => {
                self.adding_animation = false;
                self.side_tab(ui, support);
            }
        }
    }

    /// Layers on the left; to their right, the settings of the one selected (levels, colors and,
    /// for the wave, direction). The card fills the page down to the footer; each column scrolls
    /// on its own. "Add effect" slides the effect list up over the card.
    fn layers_tab(&mut self, ui: &mut egui::Ui, support: Support) {
        let stackable = support.frames() || support == Support::None;
        {
            let k = &mut self.settings.keyboard;
            let had = k.lights_set;
            k.ensure_animations();
            if k.lights_set != had {
                self.keyboard_dirty = true;
            }
            if k.active.is_none() && !k.animations.is_empty() {
                k.select(0);
            }
        }
        let selected = self.settings.keyboard.active;
        let layer =
            selected.and_then(|i| Some((i, self.settings.keyboard.animations.get(i)?.clone())));
        // Without a layer the columns stay, their controls grayed out (on a stand-in layer).
        let live = layer.is_some();
        let (index, a) = layer.unwrap_or((
            0,
            SavedLight {
                effect: effects::SOLID,
                ..SavedLight::default()
            },
        ));
        let wave = a.effect == effects::WAVE;
        let mut rest = vec![COL_LEVELS, COL_COLOR];
        if wave {
            rest.push(COL_DIRECTION);
        }
        let list_width = self.layer_list_width(ui);
        // The effect list covers the card while it is open: the editor is not drawn under it.
        let sheet = ui.ctx().animate_bool_with_time(
            egui::Id::unique("lista_efeitos"),
            self.adding_animation,
            0.25,
        );
        let mut b = a.clone();
        let card = full_card(ui, |ui| {
            if sheet >= 1.0 {
                return;
            }
            let h = ui.available_height();
            let dim = |ui: &mut egui::Ui| {
                if !live {
                    ui.disable();
                    ui.multiply_opacity(0.45);
                }
            };
            match spread_after(ui.available_width(), list_width, &rest) {
                Some(w) => {
                    ui.horizontal_top(|ui| {
                        column(ui, w[0], h, None, |ui| {
                            self.layer_list(ui, stackable, support, Some(h));
                        });
                        vertical_line(ui, h);
                        column(ui, w[1], h, Some("niveis"), |ui| {
                            dim(ui);
                            self.layer_levels(ui, &mut b);
                        });
                        vertical_line(ui, h);
                        column(ui, w[2], h, Some("cor"), |ui| {
                            dim(ui);
                            self.layer_color(ui, support, &mut b);
                        });
                        if wave {
                            vertical_line(ui, h);
                            column(ui, w[3], h, Some("direcao"), |ui| direction(ui, &mut b));
                        }
                    });
                }
                None => {
                    egui::ScrollArea::vertical()
                        .id_salt("camadas_empilhadas")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.layer_list(ui, stackable, support, None);
                            ui.scope(|ui| {
                                dim(ui);
                                ui.add_space(COL_GAP);
                                hline(ui);
                                ui.add_space(COL_GAP);
                                self.layer_levels(ui, &mut b);
                                ui.add_space(COL_GAP);
                                hline(ui);
                                ui.add_space(COL_GAP);
                                self.layer_color(ui, support, &mut b);
                                if wave {
                                    ui.add_space(COL_GAP);
                                    hline(ui);
                                    ui.add_space(COL_GAP);
                                    direction(ui, &mut b);
                                }
                            });
                        });
                }
            }
        });
        if live && b != a {
            if let Some(slot) = self.settings.keyboard.animations.get_mut(index) {
                *slot = b;
            }
            self.lights_changed();
        }
        if sheet > 0.0 {
            self.effect_sheet(ui, card, sheet, support);
        }
    }

    /// Width of the effect column: as wide as its longest name, within limits.
    fn layer_list_width(&self, ui: &egui::Ui) -> f32 {
        let font = theme::legend(14.0);
        let measure = |text: &str| {
            ui.painter()
                .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE)
                .size()
                .x
        };
        let rows = self
            .settings
            .keyboard
            .animations
            .iter()
            .map(|a| measure(effect_name(a.effect)) + ROW_TEXT + 34.0);
        let fixed = [
            measure(t("Adicionar efeito")) + 54.0,
            measure(t("Nenhum efeito configurado")) + 24.0,
        ];
        rows.chain(fixed)
            .fold(0.0, f32::max)
            .clamp(COL_LAYERS_MIN, COL_LAYERS_MAX)
    }

    /// Short messages under the layer list: what the keyboard does with this choice, and errors.
    fn lights_notes(&self, support: Support, stackable: bool) -> Vec<Note> {
        let k = &self.settings.keyboard;
        let mut notes = Vec::new();
        let mut add = |tone, text: &str| notes.push((tone, text.to_string()));
        if let Some(e) = &self.keyboard_error {
            add(Tone::Error, &tr!("O teclado não aceitou: {e}", e = e));
        }
        if let Some(a) = k.selected() {
            if a.effect == effects::SOUND && !support.frames() {
                add(Tone::Warn, t("Precisa do firmware do projeto v6"));
            }
            if a.effect == effects::WAVE && !support.frames() {
                add(
                    Tone::Warn,
                    t("Sem o firmware do projeto v6, o teclado mostra a Onda dele, sem o seu degradê."),
                );
            }
        }
        if !k.animations.is_empty() && !stackable {
            add(
                Tone::Weak,
                t("Este teclado mostra um efeito por vez (empilhar precisa do firmware do projeto v6)."),
            );
        }
        match support {
            Support::None => add(
                Tone::Warn,
                t("Sem teclado: a escolha vale assim que ele conectar."),
            ),
            Support::Config => add(Tone::Weak, t("Gravado no teclado pelo cabo.")),
            _ => {}
        }
        notes
    }

    /// "Effects" column: the add button, a line and the layers, top first, each with its eye;
    /// the messages at the bottom. With `height`, the column has that height and the layers
    /// scroll between the line and the messages.
    fn layer_list(
        &mut self,
        ui: &mut egui::Ui,
        stackable: bool,
        support: Support,
        height: Option<f32>,
    ) {
        theme::eyebrow(ui, t("Efeitos"));
        ui.add_space(4.0);
        if add_button(ui, t("Adicionar efeito")).clicked() {
            self.adding_animation = true;
        }
        ui.add_space(10.0);
        hline(ui);
        ui.add_space(10.0);
        let notes = self.lights_notes(support, stackable);
        let empty = self.settings.keyboard.animations.is_empty();
        let placeholder_text = t("Nenhum efeito configurado");
        if height.is_none() {
            if empty {
                placeholder(ui, 90.0, placeholder_text);
            } else {
                self.layer_rows(ui, stackable);
            }
            ui.add_space(6.0);
            for n in &notes {
                note(ui, n);
            }
            return;
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            for n in notes.iter().rev() {
                note(ui, n);
            }
            if !notes.is_empty() {
                ui.add_space(6.0);
            }
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                if empty {
                    placeholder(ui, ui.available_height(), placeholder_text);
                } else {
                    egui::ScrollArea::vertical()
                        .id_salt("lista_camadas")
                        .auto_shrink([false, false])
                        .show(ui, |ui| self.layer_rows(ui, stackable));
                }
            });
        });
    }

    /// The layers, each with its eye, icon and name. Hold a row and drag it to reorder: it lifts
    /// and follows the mouse while the others slide out of its way.
    fn layer_rows(&mut self, ui: &mut egui::Ui, stackable: bool) {
        const GAP: f32 = 4.0;
        let n = self.settings.keyboard.animations.len();
        if n == 0 {
            return;
        }
        let step = ROW + GAP;
        let size = vec2(ui.available_width(), n as f32 * step - GAP);
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let dt = ui.input(|i| i.stable_dt).min(0.1);
        let drag = self.layer_drag.filter(|&d| d < n);
        // Top of the dragged row (it follows the mouse) and the slot it would land in.
        let held_y = drag
            .and(pointer)
            .map(|p| (p.y - self.layer_grab - area.top()).clamp(0.0, (n - 1) as f32 * step));
        let to = held_y.map(|y| ((y / step).round() as usize).min(n - 1));
        let slot = |i: usize| match (drag, to) {
            (Some(from), Some(to)) if from < to && from < i && i <= to => i - 1,
            (Some(from), Some(to)) if to < from && to <= i && i < from => i + 1,
            _ => i,
        };
        // Each row eases toward its slot.
        if self.layer_y.len() != n {
            self.layer_y = (0..n).map(|i| i as f32 * step).collect();
        }
        let ease = 1.0 - (-dt * 18.0).exp();
        let mut moving = false;
        for i in 0..n {
            let y = &mut self.layer_y[i];
            match held_y.filter(|_| drag == Some(i)) {
                Some(held) => *y = held,
                None => {
                    let target = slot(i) as f32 * step;
                    *y += (target - *y) * ease;
                    if (target - *y).abs() < 0.5 {
                        *y = target;
                    } else {
                        moving = true;
                    }
                }
            }
        }
        let lift = ui.ctx().animate_bool_with_time(
            egui::Id::unique("camada_erguida"),
            drag.is_some(),
            0.12,
        );

        let mut select = None;
        let mut remove = None;
        let mut toggle = None;
        let mut start = None;
        let mut released = false;
        // The dragged row is drawn last, over the others.
        let order: Vec<usize> = (0..n).filter(|&i| drag != Some(i)).chain(drag).collect();
        for i in order {
            let rect = egui::Rect::from_min_size(
                egui::pos2(area.left(), area.top() + self.layer_y[i]),
                vec2(area.width(), ROW),
            );
            let a = &self.settings.keyboard.animations[i];
            let selected = self.settings.keyboard.active == Some(i);
            let dragged = drag == Some(i);
            let id = egui::Id::unique(("camada", i));
            let response = ui.interact(rect, id, Sense::click_and_drag());
            let hovered = response.hovered() && drag.is_none();
            let p = ui.painter();
            if dragged {
                let r = rect.expand(2.0 * lift);
                p.rect_filled(
                    r.translate(vec2(0.0, 5.0 * lift)),
                    9.0,
                    Color32::from_black_alpha((80.0 * lift) as u8),
                );
                p.rect_filled(r, 8.0, theme::raised());
                p.rect_stroke(
                    r,
                    8.0,
                    Stroke::new(1.0, theme::accent().gamma_multiply(lift)),
                    StrokeKind::Inside,
                );
            } else {
                row_background(p, rect, selected, hovered);
            }
            let ink = if a.visible {
                theme::text()
            } else {
                theme::muted().gamma_multiply(0.7)
            };
            let eye = egui::Rect::from_center_size(
                rect.left_center() + vec2(20.0, 0.0),
                vec2(26.0, 26.0),
            );
            theme::icon(
                p,
                egui::Rect::from_center_size(eye.center(), vec2(18.0, 18.0)),
                if a.visible {
                    theme::Icon::Eye
                } else {
                    theme::Icon::EyeOff
                },
                if a.visible {
                    theme::accent()
                } else {
                    theme::muted()
                },
            );
            let icon = egui::Rect::from_center_size(
                rect.left_center() + vec2(ROW_TEXT - 18.0, 0.0),
                vec2(18.0, 18.0),
            );
            light_widgets::effect_icon(p, icon, a.effect, ink);
            p.text(
                rect.left_center() + vec2(ROW_TEXT, 0.0),
                Align2::LEFT_CENTER,
                effect_name(a.effect),
                theme::legend(14.0),
                ink,
            );
            // Remove: an "x" at the right, on mouse hover.
            let x = egui::Rect::from_center_size(
                rect.right_center() - vec2(16.0, 0.0),
                vec2(22.0, 22.0),
            );
            let x_response = ui.interact(x, id.with("tirar"), Sense::click());
            if (hovered || x_response.hovered()) && drag.is_none() {
                let color = if x_response.hovered() {
                    theme::red()
                } else {
                    theme::muted()
                };
                cross(ui.painter(), x.center(), 4.0, color);
            }
            let eye_response = ui.interact(eye, id.with("olho"), Sense::click());
            if response.drag_started() {
                let origin = ui.input(|i| i.pointer.press_origin()).or(pointer);
                start = origin.map(|o| (i, o.y - rect.top()));
            }
            if response.drag_stopped() {
                released = true;
            }
            if x_response.on_hover_text(t("Tirar este efeito")).clicked() {
                remove = Some(i);
            } else if eye_response
                .on_hover_text(if a.visible {
                    t("Esconder este efeito")
                } else {
                    t("Mostrar este efeito")
                })
                .clicked()
            {
                toggle = Some(i);
            } else {
                let cursor = if dragged {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::PointingHand
                };
                if response.on_hover_cursor(cursor).clicked() {
                    select = Some(i);
                }
            }
        }
        if let Some((i, grab)) = start {
            self.layer_drag = Some(i);
            self.layer_grab = grab;
        }
        let let_go = released || !ui.input(|i| i.pointer.any_down());
        if let Some(from) = drag.filter(|_| let_go) {
            self.layer_drag = None;
            if let Some(to) = to.filter(|&to| to != from) {
                // The rows keep their place on screen; they only change index.
                let y = self.layer_y.remove(from);
                self.layer_y.insert(to, y);
                self.settings.keyboard.move_animation(from, to);
                self.lights_changed();
            }
        }
        if drag.is_some() || moving || (lift > 0.0 && lift < 1.0) {
            ui.ctx().request_repaint();
        }
        if let Some(i) = remove {
            self.settings.keyboard.remove_animation(i);
            self.layer_y.clear();
            self.lights_changed();
        } else if let Some(i) = toggle {
            let on = !self.settings.keyboard.animations[i].visible;
            self.settings.keyboard.set_visible(i, on, stackable);
            self.lights_changed();
        } else if let Some(i) = select {
            self.settings.keyboard.select(i);
            self.lights_changed();
        }
    }

    /// Opacity and speed of the selected layer. The opacity also dims a layer the keyboard runs
    /// by itself, so it is the only level on the page (see [`SavedLight::lighting`]).
    fn layer_levels(&self, ui: &mut egui::Ui, a: &mut SavedLight) {
        theme::eyebrow(ui, t("Opacidade"));
        ui.add_space(2.0);
        let before = a.opacity;
        percent_slider(ui, &mut a.opacity, 100);
        if a.opacity != before {
            // From now on the opacity alone decides how bright the layer is.
            a.brightness = MAX_BRIGHTNESS;
        }
        if !matches!(a.effect, PER_KEY | effects::SOUND | effects::SOLID) {
            ui.add_space(10.0);
            theme::steps(ui, t("Velocidade"), &mut a.speed, 0..=MAX_SPEED);
        }
    }

    /// Color column: the color picker, the wave's gradient or the painting tools, by effect.
    fn layer_color(&mut self, ui: &mut egui::Ui, support: Support, a: &mut SavedLight) {
        match a.effect {
            PER_KEY => self.paint_tools(ui),
            effects::WAVE => self.gradient_editor(ui, a),
            e if effects::own_colors(e) => {
                theme::eyebrow(ui, t("Cor"));
                ui.add_space(4.0);
                ui.weak(t("Este efeito usa as próprias cores."));
            }
            _ => {
                let mut color = a.color;
                let mut rainbow = a.rainbow;
                self.color_picker(
                    ui,
                    support != Support::Basic,
                    &mut color,
                    // A single color has no rainbow.
                    (a.effect != effects::SOLID).then_some(&mut rainbow),
                );
                (a.color, a.rainbow) = (color, rainbow);
            }
        }
    }

    /// Hue wheel, color dots (presets, rainbow and the user's own), lightness bar and the R, G,
    /// B fields. Without `rainbow`, the rainbow dot is left out.
    fn color_picker(
        &mut self,
        ui: &mut egui::Ui,
        rainbow_ok: bool,
        color: &mut Rgb,
        mut rainbow: Option<&mut bool>,
    ) {
        // The title alone in its row, like the other columns; "Clear" sits at its right end.
        let title = ui.scope(|ui| theme::eyebrow(ui, t("Cor"))).response.rect;
        if !self.settings.keyboard.custom_colors.is_empty() {
            let at = egui::Rect::from_min_max(
                egui::pos2(ui.max_rect().right() - 60.0, title.top() - 3.0),
                egui::pos2(ui.max_rect().right(), title.bottom() + 3.0),
            );
            let clear = ui.put(
                at,
                egui::Button::new(egui::RichText::new(t("Limpar")).small()).frame(false),
            );
            if clear
                .on_hover_text(t("Tira as cores que você guardou"))
                .clicked()
            {
                self.settings.keyboard.custom_colors.clear();
                self.keyboard_dirty = true;
            }
        }
        ui.add_space(6.0);
        let stored = self.light_hsv.filter(|(c, _)| c == color);
        let mut hsv = stored.map_or_else(|| rgb_to_hsv(*color), |(_, h)| h);
        let mut now = *color;
        let mut picked = false;
        let mut dot_pick = None;
        let dots_w = 4.0 * DOT + 3.0 * DOT_GAP;
        let gap = 14.0;
        let wheel = (ui.available_width() - gap - dots_w).clamp(100.0, 170.0);
        let current_rainbow = rainbow.as_deref().copied();
        ui.horizontal_top(|ui| {
            picked |= light_widgets::hue_wheel(ui, wheel, &mut now, &mut hsv);
            ui.add_space(gap);
            ui.vertical(|ui| {
                dot_pick = self.color_dots(ui, rainbow_ok, current_rainbow, now);
            });
        });
        ui.add_space(12.0);
        let w = ui.available_width();
        picked |= light_widgets::lightness_bar(ui, w, &mut now, &mut hsv);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let mut typed = now;
            for (i, name) in ["R", "G", "B"].into_iter().enumerate() {
                ui.label(egui::RichText::new(name).color(theme::muted()));
                ui.add(
                    egui::DragValue::new(&mut typed[i])
                        .range(0..=255)
                        .speed(1.0),
                );
            }
            if typed != now {
                now = typed;
                hsv = rgb_to_hsv(typed);
                picked = true;
            }
        });
        if picked {
            *color = now;
            if let Some(r) = rainbow.as_deref_mut() {
                *r = false;
            }
        }
        match dot_pick {
            Some(Dot::Rainbow) => {
                if let Some(r) = rainbow.as_deref_mut() {
                    *r = true;
                }
            }
            Some(Dot::Color(c)) => {
                *color = c;
                if let Some(r) = rainbow {
                    *r = false;
                }
                hsv = rgb_to_hsv(c);
            }
            _ => {}
        }
        self.light_hsv = Some((*color, hsv));
    }

    /// Grid of round dots: rainbow (if `rainbow` is given), the preset colors, the user's colors
    /// and "+", which keeps the current color. Returns the dot clicked.
    fn color_dots(
        &mut self,
        ui: &mut egui::Ui,
        rainbow_ok: bool,
        rainbow: Option<bool>,
        color: Rgb,
    ) -> Option<Dot> {
        #[derive(Clone, Copy)]
        enum Item {
            Rainbow,
            Swatch(usize),
            Custom(usize),
            Add,
        }
        let custom = self.settings.keyboard.custom_colors.clone();
        let mut items: Vec<Item> = Vec::new();
        if rainbow.is_some() {
            items.push(Item::Rainbow);
        }
        items.extend((0..SWATCHES.len()).map(Item::Swatch));
        items.extend((0..custom.len()).map(Item::Custom));
        if custom.len() < MAX_CUSTOM_COLORS {
            items.push(Item::Add);
        }
        let mut picked = None;
        let mut remove = None;
        let mut add = false;
        for row in items.chunks(4) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = DOT_GAP;
                for &item in row {
                    let dot = match item {
                        Item::Rainbow => Dot::Rainbow,
                        Item::Swatch(i) => Dot::Color(SWATCHES[i].0),
                        Item::Custom(i) => Dot::Color(custom[i]),
                        Item::Add => Dot::Add,
                    };
                    let enabled = !matches!(item, Item::Rainbow) || rainbow_ok;
                    let sense = if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    };
                    let (rect, response) = ui.allocate_exact_size(vec2(DOT, DOT), sense);
                    let selected = match item {
                        Item::Rainbow => rainbow == Some(true),
                        Item::Swatch(_) | Item::Custom(_) => {
                            rainbow != Some(true) && matches!(dot, Dot::Color(c) if c == color)
                        }
                        Item::Add => false,
                    };
                    light_widgets::dot(ui.painter(), rect, dot, selected, response.hovered());
                    let tip = match item {
                        Item::Rainbow if !rainbow_ok => t("Precisa do firmware do projeto v6"),
                        Item::Rainbow => t("Arco-íris"),
                        Item::Add => t("Guardar a cor atual"),
                        Item::Custom(_) => t("Sua cor; botão direito tira"),
                        Item::Swatch(i) => t(SWATCHES[i].1),
                    };
                    let response = response.on_hover_text(tip);
                    if let (Item::Custom(i), true) = (item, response.secondary_clicked()) {
                        remove = Some(i);
                    } else if enabled && response.clicked() {
                        match item {
                            Item::Add => add = true,
                            _ => picked = Some(dot),
                        }
                    }
                }
            });
            ui.add_space(DOT_GAP - ui.spacing().item_spacing.y);
        }
        let colors = &mut self.settings.keyboard.custom_colors;
        if let Some(i) = remove {
            colors.remove(i);
            self.keyboard_dirty = true;
        }
        if add && !colors.contains(&color) && !SWATCHES.iter().any(|(c, _)| *c == color) {
            colors.push(color);
            self.keyboard_dirty = true;
        }
        picked
    }

    /// The wave's gradient: presets, a bar with its colors (click one to edit it), add and
    /// remove, and the picker for the selected color.
    fn gradient_editor(&mut self, ui: &mut egui::Ui, a: &mut SavedLight) {
        theme::eyebrow(ui, t("Degradê"));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (name, stops) in WAVE_PRESETS {
                let on = a.gradient.stops == stops;
                if ui.selectable_label(on, t(name)).clicked() {
                    a.gradient.stops = stops.to_vec();
                    self.gradient_stop = 0;
                }
            }
        });
        ui.add_space(8.0);
        let n = a.gradient.stops.len();
        self.gradient_stop = self.gradient_stop.min(n.saturating_sub(1));
        // The bar: one turn of the gradient, with a handle on each color.
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
        let bar = egui::Rect::from_min_max(
            rect.min + vec2(10.0, 4.0),
            egui::pos2(rect.right() - 10.0, rect.top() + 20.0),
        );
        let steps = 64;
        for k in 0..steps {
            let (f0, f1) = (k as f32 / steps as f32, (k + 1) as f32 / steps as f32);
            let c = a.gradient.at_loop((f0 + f1) / 2.0);
            let part = egui::Rect::from_min_max(
                egui::pos2(bar.left() + bar.width() * f0, bar.top()),
                egui::pos2(bar.left() + bar.width() * f1 + 0.5, bar.bottom()),
            );
            ui.painter()
                .rect_filled(part, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
        }
        ui.painter().rect_stroke(
            bar,
            3.0,
            Stroke::new(1.0, theme::line()),
            StrokeKind::Outside,
        );
        let mut pick = None;
        for (i, c) in a.gradient.stops.iter().enumerate() {
            let x = bar.left() + bar.width() * i as f32 / n as f32;
            let at = egui::pos2(x, bar.bottom() + 8.0);
            let hit = egui::Rect::from_center_size(at, vec2(20.0, 20.0));
            let response = ui.interact(hit, egui::Id::unique(("parada", i)), Sense::click());
            let p = ui.painter();
            let selected = i == self.gradient_stop;
            p.circle_filled(at, 7.0, Color32::from_rgb(c[0], c[1], c[2]));
            p.circle_stroke(at, 7.0, Stroke::new(2.5, Color32::BLACK));
            p.circle_stroke(
                at,
                7.0,
                Stroke::new(
                    1.5,
                    if selected {
                        theme::accent()
                    } else {
                        Color32::WHITE
                    },
                ),
            );
            if response
                .on_hover_text(t("Clique para mudar esta cor"))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                pick = Some(i);
            }
        }
        if let Some(i) = pick {
            self.gradient_stop = i;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(n < MAX_STOPS, egui::Button::new(t("+ Cor")))
                .on_hover_text(t("Põe mais uma cor depois da escolhida"))
                .clicked()
            {
                let i = self.gradient_stop;
                let (x, y) = (a.gradient.stops[i], a.gradient.stops[(i + 1) % n]);
                let mid = std::array::from_fn(|k| ((u16::from(x[k]) + u16::from(y[k])) / 2) as u8);
                a.gradient.stops.insert(i + 1, mid);
                self.gradient_stop = i + 1;
            }
            if ui
                .add_enabled(n > 2, egui::Button::new(t("Tirar cor")))
                .clicked()
            {
                a.gradient.stops.remove(self.gradient_stop);
                self.gradient_stop = self.gradient_stop.saturating_sub(1);
            }
        });
        ui.add_space(8.0);
        let i = self.gradient_stop.min(a.gradient.stops.len() - 1);
        let mut c = a.gradient.stops[i];
        self.color_picker(ui, true, &mut c, None);
        a.gradient.stops[i] = c;
    }

    /// The effect list, sliding up over the card (`open` from 0 to 1): the three kinds side by
    /// side (one under the other in a narrow window), each effect with an animated preview.
    fn effect_sheet(&mut self, ui: &mut egui::Ui, card: egui::Rect, open: f32, support: Support) {
        let ease = 1.0 - (1.0 - open).powi(3);
        let rect = card.translate(vec2(0.0, (1.0 - ease) * card.height()));
        let shown = self.adding_animation;
        let mut close = shown && ui.input(|i| i.key_pressed(egui::Key::Escape));
        // Takes the clicks over the card, so nothing under the list reacts.
        let mut sheet = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("lista_efeitos")
                .max_rect(rect)
                .sense(Sense::click()),
        );
        sheet.set_clip_rect(card.intersect(ui.clip_rect()));
        sheet.painter().rect_filled(rect, 8.0, theme::panel());
        let mut content = sheet.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink(CARD_MARGIN))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let ui = &mut content;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(t("Adicionar efeito")).font(theme::legend(18.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (r, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                let hovered = response.hovered();
                if hovered {
                    ui.painter().rect_filled(r, 6.0, theme::hover());
                }
                let color = if hovered {
                    theme::text()
                } else {
                    theme::muted()
                };
                cross(ui.painter(), r.center(), 5.0, color);
                if response
                    .on_hover_text(t("Fechar"))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    close = true;
                }
            });
        });
        ui.add_space(10.0);
        hline(ui);
        ui.add_space(10.0);
        let chosen = self.effect_groups(ui, support).filter(|_| shown);
        if let Some(effect) = chosen {
            let stackable = support.frames() || support == Support::None;
            self.settings.keyboard.add_animation(effect);
            self.settings.keyboard.set_visible(0, true, stackable);
            self.lights_changed();
            self.adding_animation = false;
        } else if close {
            self.adding_animation = false;
        }
        if open < 1.0 {
            ui.ctx().request_repaint();
        }
    }

    /// The effects in three kinds: animations, without reaction and reactive. Returns the one
    /// clicked.
    fn effect_groups(&mut self, ui: &mut egui::Ui, support: Support) -> Option<u8> {
        let groups = effect_kinds();
        let mut chosen = None;
        let h = ui.available_height();
        match spread(ui.available_width(), &[COL_EFFECTS; 3]) {
            Some(w) => {
                ui.horizontal_top(|ui| {
                    for (k, (title, list)) in groups.iter().enumerate() {
                        if k > 0 {
                            vertical_line(ui, h);
                        }
                        column(ui, w[k], h, None, |ui| {
                            group_title(ui, t(title));
                            egui::ScrollArea::vertical()
                                .id_salt(("grupo_efeitos", k))
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    chosen = chosen.or(self.effect_tiles(ui, list, support));
                                });
                        });
                    }
                });
            }
            None => {
                egui::ScrollArea::vertical()
                    .id_salt("grupos_efeitos")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (k, (title, list)) in groups.iter().enumerate() {
                            if k > 0 {
                                ui.add_space(6.0);
                                hline(ui);
                                ui.add_space(12.0);
                            }
                            group_title(ui, t(title));
                            chosen = chosen.or(self.effect_tiles(ui, list, support));
                        }
                    });
            }
        }
        chosen
    }

    /// Grid of effects, each with an animated preview and its name. Returns the one clicked.
    fn effect_tiles(&self, ui: &mut egui::Ui, list: &[u8], support: Support) -> Option<u8> {
        let base = self
            .settings
            .keyboard
            .selected()
            .cloned()
            .unwrap_or_default();
        let keys = self.settings.keyboard.key_colors();
        let now = self.clock.elapsed().as_secs_f64();
        let gap = 10.0;
        let width = ui.available_width();
        let per_row = ((width + gap) / (120.0 + gap)).floor().max(1.0);
        let w = (width - gap * (per_row - 1.0)) / per_row;
        let mini = vec2(w - 16.0, board::miniature_height(w - 16.0));
        let mut chosen = None;
        for row in list.chunks(per_row as usize) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &effect in row {
                    let enabled = !needs_full(effect) || support_allows(support);
                    let sense = if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    };
                    let (rect, response) = ui.allocate_exact_size(vec2(w, mini.y + 40.0), sense);
                    let p = ui.painter();
                    let fill = if enabled && response.hovered() {
                        theme::raised()
                    } else {
                        theme::bg()
                    };
                    p.rect_filled(rect, CornerRadius::same(8), fill);
                    let lights = if enabled {
                        let sample = SavedLight {
                            effect,
                            brightness: MAX_BRIGHTNESS,
                            speed: 2,
                            key_colors: if effect == PER_KEY {
                                keys.to_vec()
                            } else {
                                Vec::new()
                            },
                            gradient: crate::gradient::Gradient::wave_default(),
                            ..base.clone()
                        };
                        layers::eye(layers::layer_frame(&sample, now))
                    } else {
                        [Color32::BLACK; LEDS]
                    };
                    let board = egui::Rect::from_min_size(rect.min + vec2(8.0, 9.0), mini);
                    board::miniature(p, board, &lights);
                    p.text(
                        egui::pos2(rect.left() + 9.0, rect.bottom() - 13.0),
                        Align2::LEFT_CENTER,
                        if effect == PER_KEY {
                            t("Personalizar")
                        } else {
                            effect_name(effect)
                        },
                        theme::legend(14.0),
                        if enabled {
                            theme::text()
                        } else {
                            theme::line()
                        },
                    );
                    if enabled && response.clicked() {
                        chosen = Some(effect);
                    }
                    if !enabled {
                        response.on_hover_text(t("Precisa do firmware do projeto v6"));
                    } else if effects::reacts(effect) {
                        response.on_hover_text(t("Reage às teclas que você aperta"));
                    } else if effect == effects::SOUND {
                        response.on_hover_text(t("Reage ao som do computador"));
                    } else {
                        response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                }
            });
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }
        chosen
    }

    /// "LED" tab, laid out like the effects one: the mode on the left, then the brightness and
    /// the color.
    fn side_tab(&mut self, ui: &mut egui::Ui, support: Support) {
        // The card is always in view now: nothing to scroll to.
        self.side_focus = false;
        let before = self.settings.keyboard.side;
        let mut s = before;
        let lit = s.mode != SIDE_OFF;
        let colored = lit && s.mode != SIDE_SPECTRUM;
        let mut mins = vec![COL_LAYERS];
        if lit {
            mins.push(COL_LEVELS);
        }
        if colored {
            mins.push(COL_COLOR);
        }
        let notes = self.side_notes(support);
        full_card(ui, |ui| {
            let h = ui.available_height();
            match spread(ui.available_width(), &mins) {
                Some(w) => {
                    ui.horizontal_top(|ui| {
                        column(ui, w[0], h, None, |ui| side_modes(ui, &mut s, &notes, true));
                        if lit {
                            vertical_line(ui, h);
                            column(ui, w[1], h, Some("led_brilho"), |ui| {
                                side_brightness(ui, &mut s);
                            });
                        }
                        if colored {
                            vertical_line(ui, h);
                            column(ui, w[w.len() - 1], h, Some("led_cor"), |ui| {
                                self.side_color_column(ui, &mut s);
                            });
                        }
                    });
                }
                None => {
                    egui::ScrollArea::vertical()
                        .id_salt("led_empilhado")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            side_modes(ui, &mut s, &notes, false);
                            if lit {
                                ui.add_space(COL_GAP);
                                hline(ui);
                                ui.add_space(COL_GAP);
                                side_brightness(ui, &mut s);
                            }
                            if colored {
                                ui.add_space(COL_GAP);
                                hline(ui);
                                ui.add_space(COL_GAP);
                                self.side_color_column(ui, &mut s);
                            }
                        });
                }
            }
        });
        if s != before {
            s.set = true;
            self.settings.keyboard.side = s;
            self.keyboard_dirty = true;
        }
    }

    /// Side LED color: the same picker as the effects, with the rainbow dot.
    fn side_color_column(&mut self, ui: &mut egui::Ui, s: &mut SideSettings) {
        let mut color = s.color;
        let mut rainbow = s.rainbow;
        self.color_picker(ui, true, &mut color, Some(&mut rainbow));
        (s.color, s.rainbow) = (color, rainbow);
        if s.rainbow {
            ui.add_space(6.0);
            ui.weak(match s.mode {
                SIDE_WAVE => t("O arco-íris passa pelos 3 LEDs."),
                SIDE_BREATHING => t("A cor muda a cada respiração."),
                _ => t("Os 3 LEDs ficam com cores diferentes."),
            });
        }
    }

    /// Messages of the side LED: errors and what this connection does with the choice.
    fn side_notes(&self, support: Support) -> Vec<Note> {
        match (&self.side_error, support) {
            (Some(e), _) => vec![(Tone::Error, tr!("O teclado não aceitou: {e}", e = e))],
            (None, Support::Config) => vec![(
                Tone::Weak,
                t("Gravado na config pelo cabo; pode só aparecer depois de religar o teclado.")
                    .to_string(),
            )],
            (None, Support::Full | Support::Basic) if !self.side_live() => vec![(
                Tone::Warn,
                t(
                    "Este firmware do projeto não muda o LED lateral (precisa da v7). A \
                 escolha fica guardada; no teclado, use Fn+Page Up e Fn+Page Down.",
                )
                .to_string(),
            )],
            _ => Vec::new(),
        }
    }

    fn paint_tools(&mut self, ui: &mut egui::Ui) {
        ui.label(t("Escolha a cor e arraste sobre as teclas."));
        swatches(ui, &mut self.paint);
        ui.add_space(4.0);
        let all: Vec<u8> = (0..LEDS as u8).collect();
        let mut fill = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button(t("Todas")).clicked() {
                fill = Some((all.clone(), self.paint));
            }
            for (name, leds) in GROUPS {
                if ui.button(t(name)).clicked() {
                    fill = Some((leds.to_vec(), self.paint));
                }
            }
            if ui.button(t("Apagar todas")).clicked() {
                fill = Some((all, [0; 3]));
            }
        });
        if let Some((leds, color)) = fill {
            for led in leds {
                self.settings.keyboard.paint(led, color);
            }
            self.lights_changed();
        }
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(4.0);
        self.gradient_tools(ui);
    }

    /// Static gradient or rainbow, painted by each key's position.
    fn gradient_tools(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, t("Degradê"), t("cores paradas, pela posição da tecla"));
        let mut g = self.settings.keyboard.gradient.clone();
        ui.horizontal_wrapped(|ui| {
            for (name, stops) in PRESETS {
                let selected = if stops.is_empty() {
                    g.rainbow
                } else {
                    !g.rainbow && g.stops == stops
                };
                if ui.selectable_label(selected, t(name)).clicked() {
                    g.rainbow = stops.is_empty();
                    if !stops.is_empty() {
                        g.stops = stops.to_vec();
                    }
                }
            }
        });
        if !g.rainbow {
            ui.horizontal(|ui| {
                ui.label(t("Cores"));
                ui.spacing_mut().interact_size = vec2(34.0, 28.0);
                let mut remove = None;
                let n = g.stops.len();
                for (i, stop) in g.stops.iter_mut().enumerate() {
                    let r = ui.color_edit_button_srgb(stop);
                    if n > 2 && r.secondary_clicked() {
                        remove = Some(i);
                    }
                    r.on_hover_text(t("Clique para mudar; botão direito tira a cor"));
                }
                if let Some(i) = remove {
                    g.stops.remove(i);
                }
                if g.stops.len() < MAX_STOPS
                    && ui.button("+").on_hover_text(t("Mais uma cor")).clicked()
                {
                    let last = *g.stops.last().unwrap_or(&[255, 255, 255]);
                    g.stops.push(last);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(t("Direção"));
            for d in Direction::ALL {
                ui.selectable_value(&mut g.direction, d, t(d.label()));
            }
            ui.checkbox(&mut g.reverse, t("Inverter"));
        });
        // Strip showing the gradient, to preview before applying.
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
        let steps = 48;
        for k in 0..steps {
            let t0 = k as f32 / steps as f32;
            let c = g.at(t0 + 0.5 / steps as f32);
            let x0 = rect.left() + rect.width() * t0;
            let x1 = rect.left() + rect.width() * (k + 1) as f32 / steps as f32 + 0.5;
            let part =
                egui::Rect::from_min_max(egui::pos2(x0, rect.top()), egui::pos2(x1, rect.bottom()));
            ui.painter()
                .rect_filled(part, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
        }
        ui.painter().rect_stroke(
            rect,
            3.0,
            Stroke::new(1.0, theme::line()),
            StrokeKind::Outside,
        );
        let mut apply = None;
        ui.horizontal_wrapped(|ui| {
            if ui.add(theme::primary(t("Aplicar em todas"))).clicked() {
                apply = Some((0..LEDS as u8).collect::<Vec<u8>>());
            }
            for (name, leds) in GROUPS {
                if ui.button(t(name)).clicked() {
                    apply = Some(leds.to_vec());
                }
            }
        });
        if let Some(leds) = apply {
            for (led, color) in g.paint(&leds) {
                self.settings.keyboard.paint(led, color);
            }
            self.lights_changed();
        }
        if g != self.settings.keyboard.gradient {
            self.settings.keyboard.gradient = g;
            self.keyboard_dirty = true;
        }
    }
}

/// Swatches and the free color picker. Returns whether it changed.
fn swatches(ui: &mut egui::Ui, color: &mut Rgb) -> bool {
    let before = *color;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (c, name) in SWATCHES {
            let name = t(name);
            let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
            let selected = *color == c;
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name)
            });
            let p = ui.painter();
            p.rect_filled(rect, 5.0, Color32::from_rgb(c[0], c[1], c[2]));
            // Thin border: white does not vanish on the light card.
            p.rect_stroke(
                rect,
                5.0,
                Stroke::new(1.0, theme::line()),
                StrokeKind::Inside,
            );
            if selected || response.has_focus() {
                let stroke = Stroke::new(2.0, theme::text());
                p.rect_stroke(rect.expand(1.5), 6.0, stroke, StrokeKind::Outside);
            }
            if response.on_hover_text(name).clicked() {
                *color = c;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(t("Outra cor"));
        ui.spacing_mut().interact_size = vec2(54.0, 28.0);
        ui.color_edit_button_srgb(color);
    });
    *color != before
}

/// Tabs of the "Lighting" page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightsTab {
    Animations,
    Side,
}

/// Name of the animation type, in the interface language.
pub fn effect_name(effect: u8) -> &'static str {
    match effect {
        PER_KEY => t("Cor por tecla"),
        effects::SOUND => t("Som"),
        effects::WAVE => t("Onda com degradê"),
        effects::SOLID => t("Cor única"),
        e => t(effects::NAMES[usize::from(e.min(EFFECTS - 1))].0),
    }
}

/// Effects that only exist with project firmware v6 (per-key mode). The gradient wave is not
/// here: without v6 the keyboard shows its own wave in its place.
fn needs_full(effect: u8) -> bool {
    matches!(effect, PER_KEY | effects::SOUND | effects::SOLID)
}

/// Whether the connection runs per-key mode (or will, once a keyboard connects).
fn support_allows(support: Support) -> bool {
    !matches!(support, Support::Basic | Support::Config)
}

/// Direction column of the wave: where the colors travel.
fn direction(ui: &mut egui::Ui, a: &mut SavedLight) {
    const ALL: [(Direction, bool, &str); 8] = [
        (Direction::Horizontal, false, "Para a direita"),
        (Direction::Horizontal, true, "Para a esquerda"),
        (Direction::Vertical, false, "Para baixo"),
        (Direction::Vertical, true, "Para cima"),
        (Direction::Diagonal, false, "Diagonal"),
        (Direction::Diagonal, true, "Diagonal inversa"),
        (Direction::Center, false, "Para fora"),
        (Direction::Center, true, "Para dentro"),
    ];
    theme::eyebrow(ui, t("Direção"));
    ui.add_space(4.0);
    for (direction, reverse, name) in ALL {
        let on = a.gradient.direction == direction && a.gradient.reverse == reverse;
        if ui
            .add_sized(
                vec2(ui.available_width(), 28.0),
                egui::Button::selectable(on, t(name)),
            )
            .clicked()
        {
            a.gradient.direction = direction;
            a.gradient.reverse = reverse;
        }
    }
}

/// How many colors the "+" of the color panel keeps.
const MAX_CUSTOM_COLORS: usize = 8;

/// Card that fills the page down to the footer, leaving below it the same space as at the
/// sides. Returns its rect.
pub fn full_card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) -> egui::Rect {
    let height = (ui.available_height() - PAGE_BOTTOM).max(MIN_CARD);
    theme::card()
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(height - 2.0 * CARD_MARGIN);
            add(ui);
        })
        .response
        .rect
}

/// Widths of columns side by side in `total`, with a line between each two: the space is shared
/// in proportion to the smallest widths. `None` when even those do not fit.
fn spread(total: f32, mins: &[f32]) -> Option<Vec<f32>> {
    let lines = mins.len().saturating_sub(1) as f32 * (2.0 * COL_GAP + 1.0);
    let free = total - lines;
    let sum: f32 = mins.iter().sum();
    (free >= sum).then(|| mins.iter().map(|m| m * free / sum).collect())
}

/// Like [`spread`], with a first column of fixed width.
fn spread_after(total: f32, first: f32, rest: &[f32]) -> Option<Vec<f32>> {
    let mut widths = spread(total - first - (2.0 * COL_GAP + 1.0), rest)?;
    widths.insert(0, first);
    Some(widths)
}

/// Column of a given size inside a horizontal layout; with `scroll`, its content scrolls on its
/// own (the id tells the scroll positions apart).
fn column(
    ui: &mut egui::Ui,
    width: f32,
    height: f32,
    scroll: Option<&str>,
    add: impl FnOnce(&mut egui::Ui),
) {
    let layout = egui::Layout::top_down(egui::Align::Min);
    ui.allocate_ui_with_layout(vec2(width, height), layout, |ui| {
        ui.set_width(width);
        ui.set_height(height);
        match scroll {
            Some(id) => {
                egui::ScrollArea::vertical()
                    .id_salt(id)
                    .auto_shrink([false, false])
                    .show(ui, add);
            }
            None => add(ui),
        }
    });
}

/// Line between two columns, the whole height of the card, with `COL_GAP` on each side.
fn vertical_line(ui: &mut egui::Ui, height: f32) {
    let gap = COL_GAP - 2.0 * ui.spacing().item_spacing.x;
    ui.add_space(gap);
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, height), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::line());
    ui.add_space(gap);
}

/// Thin line across the width.
fn hline(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::line());
}

/// Gray text in the middle of an empty space `height` tall.
fn placeholder(ui: &mut egui::Ui, height: f32, text: &str) {
    let size = vec2(ui.available_width(), height.max(40.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        theme::legend(14.0),
        theme::muted(),
    );
}

fn note(ui: &mut egui::Ui, (tone, text): &Note) {
    let color = match tone {
        Tone::Weak => theme::muted(),
        Tone::Warn => theme::orange(),
        Tone::Error => theme::red(),
    };
    ui.add(egui::Label::new(egui::RichText::new(text).color(color)).wrap());
}

/// Title of a group of the effect list.
fn group_title(ui: &mut egui::Ui, title: &str) {
    ui.label(egui::RichText::new(title).font(theme::legend(15.5)));
    ui.add_space(8.0);
}

/// Sparks: reacts to the keys, but sits with the animations in the list.
const SPARKS: u8 = 10;

/// The kinds of the effect list and their effects: single colors (painting key by key first),
/// animations and reactive ones.
fn effect_kinds() -> [(&'static str, Vec<u8>); 3] {
    let reactive = |e: u8| effects::reacts(e) && e != SPARKS;
    [
        ("Sólido", vec![PER_KEY, effects::SOLID]),
        (
            "Animações",
            std::iter::once(effects::WAVE)
                .chain((1..EFFECTS).filter(|&e| !reactive(e)))
                .collect(),
        ),
        (
            "Reativos",
            (1..EFFECTS)
                .filter(|&e| reactive(e))
                .chain([effects::SOUND])
                .collect(),
        ),
    ]
}

/// "+ text" button, the width of the column.
fn add_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let p = ui.painter();
    let fill = if response.hovered() {
        theme::raised()
    } else {
        theme::bg()
    };
    p.rect_filled(rect, 8.0, fill);
    p.rect_stroke(
        rect,
        8.0,
        Stroke::new(1.0, theme::line()),
        StrokeKind::Inside,
    );
    let plus = rect.left_center() + vec2(20.0, 0.0);
    let s = Stroke::new(1.6, theme::accent());
    p.line_segment([plus - vec2(6.0, 0.0), plus + vec2(6.0, 0.0)], s);
    p.line_segment([plus - vec2(0.0, 6.0), plus + vec2(0.0, 6.0)], s);
    p.text(
        rect.left_center() + vec2(38.0, 0.0),
        Align2::LEFT_CENTER,
        text,
        theme::legend(14.0),
        theme::text(),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Background of a list row: selected (with the accent bar on the left) or under the mouse.
fn row_background(p: &egui::Painter, rect: egui::Rect, selected: bool, hovered: bool) {
    let round = CornerRadius::same(7);
    if selected {
        p.rect_filled(rect, round, theme::raised());
        p.rect_filled(
            egui::Rect::from_min_size(rect.min, vec2(3.0, rect.height())),
            round,
            theme::accent(),
        );
    } else if hovered {
        p.rect_filled(rect, round, theme::hover());
    }
}

/// An "x" of half-size `k` centered on `c`.
fn cross(p: &egui::Painter, c: egui::Pos2, k: f32, color: Color32) {
    let s = Stroke::new(1.6, color);
    p.line_segment([c - vec2(k, k), c + vec2(k, k)], s);
    p.line_segment([c + vec2(-k, k), c + vec2(k, -k)], s);
}

/// Brightness slider with the percentage beside it.
fn brightness_slider(ui: &mut egui::Ui, value: &mut u8) {
    percent_slider(ui, value, MAX_BRIGHTNESS);
}

/// Slider from 0 to `max` with the percentage beside it.
fn percent_slider(ui: &mut egui::Ui, value: &mut u8, max: u8) {
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = (ui.available_width() - 54.0).max(60.0);
        ui.add(egui::Slider::new(value, 0..=max).show_value(false));
        let percent = u32::from(*value) * 100 / u32::from(max);
        ui.label(egui::RichText::new(format!("{percent} %")).font(theme::legend(14.5)));
    });
}

/// Mode column of the LED tab: one row per mode, like the effect list; the messages at the
/// bottom (with `fill`, at the bottom of the column).
fn side_modes(ui: &mut egui::Ui, s: &mut SideSettings, notes: &[Note], fill: bool) {
    theme::eyebrow(ui, t("Modo"));
    ui.add_space(4.0);
    ui.spacing_mut().item_spacing.y = 3.0;
    for (mode, name) in SIDE_MODES {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
        let selected = s.mode == mode;
        let p = ui.painter();
        row_background(p, rect, selected, response.hovered());
        let ink = if selected {
            theme::text()
        } else {
            theme::nav_text()
        };
        let icon =
            egui::Rect::from_center_size(rect.left_center() + vec2(22.0, 0.0), vec2(18.0, 18.0));
        side_icon(p, icon, mode, ink);
        p.text(
            rect.left_center() + vec2(42.0, 0.0),
            Align2::LEFT_CENTER,
            t(name),
            theme::legend(14.0),
            ink,
        );
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            s.mode = mode;
        }
    }
    ui.spacing_mut().item_spacing.y = ui.style().spacing.item_spacing.y;
    if fill {
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            for n in notes.iter().rev() {
                note(ui, n);
            }
        });
    } else {
        ui.add_space(6.0);
        for n in notes {
            note(ui, n);
        }
    }
}

/// Brightness column of the LED tab.
fn side_brightness(ui: &mut egui::Ui, s: &mut SideSettings) {
    theme::eyebrow(ui, t("Brilho"));
    ui.add_space(2.0);
    if s.mode == SIDE_STEADY && !s.rainbow {
        ui.weak(t("No modo fixo com uma cor, o brilho é o das teclas."));
    } else {
        brightness_slider(ui, &mut s.brightness);
    }
}

/// Icon of a side LED mode, drawn like the effects that look the same.
fn side_icon(p: &egui::Painter, rect: egui::Rect, mode: u8, color: Color32) {
    match mode {
        SIDE_STEADY => theme::icon(p, rect, theme::Icon::Light, color),
        SIDE_BREATHING => light_widgets::effect_icon(p, rect, 5, color),
        SIDE_WAVE => light_widgets::effect_icon(p, rect, 1, color),
        SIDE_SPECTRUM => light_widgets::effect_icon(p, rect, 4, color),
        _ => light_widgets::effect_icon(p, rect, 0, color),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::light_widgets::hsv_to_rgb;

    #[test]
    fn hsv_round_trips_the_preset_colors() {
        for (c, _) in SWATCHES {
            assert_eq!(hsv_to_rgb(rgb_to_hsv(c)), c);
        }
        assert_eq!(hsv_to_rgb([200.0, 0.0, 1.0]), [255, 255, 255]);
        assert_eq!(hsv_to_rgb([200.0, 1.0, 0.0]), [0, 0, 0]);
    }

    #[test]
    fn every_effect_is_in_one_kind_only() {
        let all: Vec<u8> = effect_kinds().into_iter().flat_map(|(_, l)| l).collect();
        let mut expected: Vec<u8> = (1..EFFECTS)
            .chain([PER_KEY, effects::SOLID, effects::WAVE, effects::SOUND])
            .collect();
        let mut sorted = all.clone();
        sorted.sort_unstable();
        expected.sort_unstable();
        assert_eq!(sorted, expected);
        let [_, animations, reactive] = effect_kinds();
        assert!(animations.1.contains(&SPARKS) && animations.1.contains(&effects::WAVE));
        assert_eq!(reactive.1, [7, 8, 9, effects::SOUND]);
    }

    #[test]
    fn every_direction_label_is_unique() {
        let names = [
            "Para a direita",
            "Para a esquerda",
            "Para baixo",
            "Para cima",
            "Diagonal",
            "Diagonal inversa",
            "Para fora",
            "Para dentro",
        ];
        let mut sorted = names.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len());
    }
}
