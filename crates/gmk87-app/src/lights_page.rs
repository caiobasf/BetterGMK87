//! Página "Luzes": efeitos, cor, brilho e velocidade, e a pintura tecla a tecla.

use eframe::egui::{self, vec2, Align2, Color32, CornerRadius, Sense, Stroke, StrokeKind};
use gmk87_proto::lighting::{Lighting, Rgb, EFFECTS, LEDS, MAX_BRIGHTNESS, MAX_SPEED, PER_KEY};

use crate::app::GmkApp;
use crate::worker::Conn;
use crate::{board, effects, theme};

/// Cores prontas: puras, porque é assim que os LEDs as mostram melhor.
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

/// Grupos para pintar de uma vez, por LED.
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

/// O que dá para mudar nas luzes com a conexão atual.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Support {
    Full,
    /// Firmware do projeto antes da v6: só os comandos do fabricante.
    Basic,
    /// Firmware original, pelo cabo.
    Config,
    None,
}

impl GmkApp {
    fn light_support(&self) -> Support {
        match self.conn {
            Conn::Project { lights: true, .. } | Conn::Simulated => Support::Full,
            Conn::Project { .. } => Support::Basic,
            Conn::Connected => Support::Config,
            _ => Support::None,
        }
    }

    /// As luzes como estão escolhidas, para o teclado grande.
    pub fn light_colors(&self) -> [Color32; LEDS] {
        let k = &self.settings.keyboard;
        effects::colors(
            &k.lighting(),
            &k.key_colors(),
            self.clock.elapsed().as_secs_f64(),
        )
    }

    pub fn lights_touch(&mut self, touch: &board::Touch) {
        let k = &mut self.settings.keyboard;
        let led = touch
            .pressed
            .and_then(|p| board::keys().iter().find(|key| key.position == p)?.led);
        if let Some(led) = led.filter(|_| k.effect == PER_KEY) {
            if k.paint(led, self.paint) {
                self.lights_changed();
            }
        }
    }

    pub fn lights_changed(&mut self) {
        self.settings.keyboard.lights_set = true;
        self.keyboard_dirty = true;
    }

    pub fn lights_page(&mut self, ui: &mut egui::Ui) {
        let support = self.light_support();
        let before = self.settings.keyboard.lighting();
        let mut l = before;
        let side = 340.0;
        if ui.available_width() > 860.0 {
            ui.horizontal_top(|ui| {
                let left = ui.available_width() - side - 14.0;
                ui.allocate_ui(vec2(left, 0.0), |ui| {
                    ui.vertical(|ui| self.effect_grid(ui, support, &mut l));
                });
                ui.add_space(6.0);
                ui.allocate_ui(vec2(side, 0.0), |ui| {
                    ui.vertical(|ui| self.light_controls(ui, support, &mut l));
                });
            });
        } else {
            self.light_controls(ui, support, &mut l);
            ui.add_space(8.0);
            self.effect_grid(ui, support, &mut l);
        }
        if l != before {
            self.settings.keyboard.set_lighting(&l);
            self.lights_changed();
        }
    }

    fn effect_grid(&mut self, ui: &mut egui::Ui, support: Support, l: &mut Lighting) {
        let keys = self.settings.keyboard.key_colors();
        let t = self.clock.elapsed().as_secs_f64();
        let gap = 10.0;
        let columns = (ui.available_width() / 138.0).floor().max(2.0);
        let w = (ui.available_width() - gap * (columns - 1.0)) / columns;
        let mini_size = vec2(w - 16.0, board::miniature_height(w - 16.0));
        let list: Vec<u8> = std::iter::once(PER_KEY)
            .chain(1..EFFECTS)
            .chain([0])
            .collect();
        for row in list.chunks(columns as usize) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &effect in row {
                    let (name, reacts) = match effect {
                        PER_KEY => ("Cor por tecla", false),
                        e => effects::NAMES[usize::from(e)],
                    };
                    let enabled =
                        effect != PER_KEY || !matches!(support, Support::Basic | Support::Config);
                    let sense = if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    };
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(w, mini_size.y + 40.0), sense);
                    let selected = l.effect == effect;
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, selected, name)
                    });
                    let p = ui.painter();
                    let round = CornerRadius::same(6);
                    let fill = if selected || (enabled && response.hovered()) {
                        theme::RAISED
                    } else {
                        theme::PANEL
                    };
                    p.rect_filled(rect, round, fill);
                    if selected || response.has_focus() {
                        let stroke = Stroke::new(2.0, theme::ACCENT);
                        p.rect_stroke(rect, round, stroke, StrokeKind::Inside);
                    }
                    let lights = if enabled {
                        let mini = Lighting {
                            effect,
                            brightness: MAX_BRIGHTNESS,
                            speed: 2,
                            ..*l
                        };
                        effects::colors(&mini, &keys, t)
                    } else {
                        [Color32::BLACK; LEDS]
                    };
                    let board = egui::Rect::from_min_size(rect.min + vec2(8.0, 9.0), mini_size);
                    board::miniature(p, board, &lights);
                    let color = match (enabled, selected) {
                        (false, _) => theme::LINE,
                        (_, true) => theme::TEXT,
                        _ => theme::MUTED,
                    };
                    p.text(
                        egui::pos2(rect.left() + 9.0, rect.bottom() - 13.0),
                        Align2::LEFT_CENTER,
                        name,
                        theme::legend(14.0),
                        color,
                    );
                    if response.clicked() {
                        l.effect = effect;
                    }
                    if !enabled {
                        response.on_hover_text("Precisa do firmware do projeto v6");
                    } else if reacts {
                        response.on_hover_text("Reage às teclas que você aperta");
                    } else {
                        response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                }
            });
        }
    }

    fn light_controls(&mut self, ui: &mut egui::Ui, support: Support, l: &mut Lighting) {
        let per_key = l.effect == PER_KEY;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::steps(ui, "Brilho", &mut l.brightness, 0..=MAX_BRIGHTNESS);
            if !per_key {
                theme::steps(ui, "Velocidade", &mut l.speed, 0..=MAX_SPEED);
            }
            ui.add_space(6.0);
            if per_key {
                self.paint_tools(ui);
                return;
            }
            if effects::own_colors(l.effect) {
                ui.weak("Este efeito usa as próprias cores.");
                return;
            }
            if support != Support::Basic {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut l.rainbow, false, "Uma cor");
                    ui.selectable_value(&mut l.rainbow, true, "Arco-íris");
                });
            }
            if !l.rainbow || support == Support::Basic {
                let mut color = l.color;
                if swatches(ui, &mut color) {
                    l.color = color;
                    l.rainbow = false;
                }
                ui.weak("Nos efeitos, o teclado usa a mais próxima das 256 cores dele.");
            }
        });
        ui.add_space(8.0);
        match (&self.keyboard_error, support) {
            (Some(e), _) => ui.colored_label(theme::RED, format!("O teclado não aceitou: {e}")),
            (None, Support::None) => ui.colored_label(
                theme::ORANGE,
                "Sem teclado: a escolha vale assim que ele conectar.",
            ),
            (None, Support::Config) => ui.weak("Gravado no teclado pelo cabo."),
            (None, _) => {
                ui.weak("O teclado esquece isto ao desligar. Com o app aberto, ele volta sozinho.")
            }
        };
    }

    fn paint_tools(&mut self, ui: &mut egui::Ui) {
        ui.label("Escolha a cor e arraste sobre as teclas.");
        swatches(ui, &mut self.paint);
        ui.add_space(4.0);
        let all: Vec<u8> = (0..LEDS as u8).collect();
        let mut fill = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Todas").clicked() {
                fill = Some((all.clone(), self.paint));
            }
            for (name, leds) in GROUPS {
                if ui.button(name).clicked() {
                    fill = Some((leds.to_vec(), self.paint));
                }
            }
            if ui.button("Apagar todas").clicked() {
                fill = Some((all, [0; 3]));
            }
        });
        if let Some((leds, color)) = fill {
            for led in leds {
                self.settings.keyboard.paint(led, color);
            }
            self.lights_changed();
        }
    }
}

/// Amostras e o seletor livre. Devolve se mudou.
fn swatches(ui: &mut egui::Ui, color: &mut Rgb) -> bool {
    let before = *color;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for (c, name) in SWATCHES {
            let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
            let selected = *color == c;
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name)
            });
            let p = ui.painter();
            p.rect_filled(rect, 5.0, Color32::from_rgb(c[0], c[1], c[2]));
            if selected || response.has_focus() {
                let stroke = Stroke::new(2.0, theme::TEXT);
                p.rect_stroke(rect.expand(1.5), 6.0, stroke, StrokeKind::Outside);
            }
            if response.on_hover_text(name).clicked() {
                *color = c;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Outra cor");
        ui.spacing_mut().interact_size = vec2(54.0, 28.0);
        ui.color_edit_button_srgb(color);
    });
    *color != before
}
