//! Página "Luzes": efeitos, cor, brilho e velocidade, e a pintura tecla a tecla.

use eframe::egui::{self, vec2, Align2, Color32, CornerRadius, Sense, Stroke, StrokeKind};
use gmk87_proto::lighting::{
    Lighting, Rgb, EFFECTS, LEDS, MAX_BRIGHTNESS, MAX_SPEED, PER_KEY, SIDE_BREATHING, SIDE_MODES,
    SIDE_OFF, SIDE_SPECTRUM, SIDE_STEADY, SIDE_WAVE,
};

use crate::app::GmkApp;
use crate::gradient::{Direction, MAX_STOPS, PRESETS};
use crate::i18n::t;
use crate::tr;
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

    /// Cor do LED lateral agora, para o teclado desenhado. O ritmo é aproximado.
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
        // Fixo com uma cor: o firmware usa o brilho das teclas.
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
            self.side_focus = true;
        }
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
                    ui.vertical(|ui| {
                        self.light_controls(ui, support, &mut l);
                        ui.add_space(10.0);
                        self.side_controls(ui, support);
                    });
                });
            });
        } else {
            self.light_controls(ui, support, &mut l);
            ui.add_space(8.0);
            self.side_controls(ui, support);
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
        let now = self.clock.elapsed().as_secs_f64();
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
                    let name = t(name);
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
                        theme::raised()
                    } else {
                        theme::panel()
                    };
                    p.rect_filled(rect, round, fill);
                    if selected || response.has_focus() {
                        let stroke = Stroke::new(2.0, theme::accent());
                        p.rect_stroke(rect, round, stroke, StrokeKind::Inside);
                    }
                    let lights = if enabled {
                        let mini = Lighting {
                            effect,
                            brightness: MAX_BRIGHTNESS,
                            speed: 2,
                            ..*l
                        };
                        effects::colors(&mini, &keys, now)
                    } else {
                        [Color32::BLACK; LEDS]
                    };
                    let board = egui::Rect::from_min_size(rect.min + vec2(8.0, 9.0), mini_size);
                    board::miniature(p, board, &lights);
                    let color = match (enabled, selected) {
                        (false, _) => theme::line(),
                        (_, true) => theme::text(),
                        _ => theme::muted(),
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
                        response.on_hover_text(t("Precisa do firmware do projeto v6"));
                    } else if reacts {
                        response.on_hover_text(t("Reage às teclas que você aperta"));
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
            theme::steps(ui, t("Brilho"), &mut l.brightness, 0..=MAX_BRIGHTNESS);
            if !per_key {
                theme::steps(ui, t("Velocidade"), &mut l.speed, 0..=MAX_SPEED);
            }
            ui.add_space(6.0);
            if per_key {
                self.paint_tools(ui);
                return;
            }
            if effects::own_colors(l.effect) {
                ui.weak(t("Este efeito usa as próprias cores."));
                return;
            }
            if support != Support::Basic {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut l.rainbow, false, t("Uma cor"));
                    ui.selectable_value(&mut l.rainbow, true, t("Arco-íris"));
                });
            }
            if !l.rainbow || support == Support::Basic {
                let mut color = l.color;
                if swatches(ui, &mut color) {
                    l.color = color;
                    l.rainbow = false;
                }
                ui.weak(t(
                    "Nos efeitos, o teclado usa a mais próxima das 256 cores dele.",
                ));
            }
        });
        ui.add_space(8.0);
        self.saved_note(ui);
        match (&self.keyboard_error, support) {
            (Some(e), _) => {
                ui.colored_label(theme::red(), tr!("O teclado não aceitou: {e}", e = e))
            }
            (None, Support::None) => ui.colored_label(
                theme::orange(),
                t("Sem teclado: a escolha vale assim que ele conectar."),
            ),
            (None, Support::Config) => ui.weak(t("Gravado no teclado pelo cabo.")),
            (None, _) if matches!(self.conn, Conn::Project { features2, .. } if features2.save()) => {
                ui.weak(t(
                    "Salvo no teclado alguns segundos depois da última mudança.",
                ))
            }
            (None, _) => ui.weak(t(
                "O teclado esquece isto ao desligar. Com o app aberto, ele volta sozinho.",
            )),
        };
    }

    /// LED lateral, embaixo do Page Down.
    fn side_controls(&mut self, ui: &mut egui::Ui, support: Support) {
        let before = self.settings.keyboard.side;
        let mut s = before;
        let response = theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                theme::icon(ui.painter(), rect, theme::Icon::Side, theme::muted());
                ui.label(egui::RichText::new(t("LED lateral")).font(theme::legend(15.5)));
                ui.label(egui::RichText::new(t("embaixo do Page Down")).small().color(theme::muted()));
            });
            ui.horizontal_wrapped(|ui| {
                for (mode, name) in SIDE_MODES {
                    ui.selectable_value(&mut s.mode, mode, t(name));
                }
            });
            if s.mode != SIDE_OFF {
                if s.mode == SIDE_STEADY && !s.rainbow {
                    ui.weak(t("No modo fixo com uma cor, o brilho é o das teclas."));
                } else {
                    theme::steps(ui, t("Brilho"), &mut s.brightness, 0..=MAX_BRIGHTNESS);
                }
            }
            if s.mode != SIDE_OFF && s.mode != SIDE_SPECTRUM {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut s.rainbow, false, t("Uma cor"));
                    ui.selectable_value(&mut s.rainbow, true, t("Arco-íris"));
                });
                if s.rainbow {
                    ui.weak(match s.mode {
                        SIDE_WAVE => t("O arco-íris passa pelos 3 LEDs."),
                        SIDE_BREATHING => t("A cor muda a cada respiração."),
                        _ => t("Os 3 LEDs ficam com cores diferentes."),
                    });
                } else {
                    let mut color = s.color;
                    if swatches(ui, &mut color) {
                        s.color = color;
                    }
                }
            }
            match (&self.side_error, support) {
                (Some(e), _) => {
                    ui.colored_label(theme::red(), tr!("O teclado não aceitou: {e}", e = e));
                }
                (None, Support::Config) => {
                    ui.weak(t(
                        "Gravado na config pelo cabo; pode só aparecer depois de religar o teclado.",
                    ));
                }
                (None, Support::Full | Support::Basic) if !self.side_live() => {
                    ui.colored_label(
                        theme::orange(),
                        t("Este firmware do projeto não muda o LED lateral (precisa da v7). A \
                         escolha fica guardada; no teclado, use Fn+Page Up e Fn+Page Down."),
                    );
                }
                _ => {}
            }
        });
        if std::mem::take(&mut self.side_focus) {
            response.response.scroll_to_me(Some(egui::Align::Center));
            response.response.highlight();
        }
        if s != before {
            s.set = true;
            self.settings.keyboard.side = s;
            self.keyboard_dirty = true;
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

    /// Degradê ou arco-íris parado, pintado pela posição de cada tecla.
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
        // Faixa com o degradê, para ver antes de aplicar.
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

/// Amostras e o seletor livre. Devolve se mudou.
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
            // Borda fina: o branco não some no cartão claro.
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
