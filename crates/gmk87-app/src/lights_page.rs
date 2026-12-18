//! "Lights" page: effects, color, brightness and speed, and per-key painting.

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
        let k = &self.settings.keyboard;
        effects::colors(
            &k.lighting(),
            &k.key_colors(),
            self.clock.elapsed().as_secs_f64(),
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
        if let Some(led) =
            led.filter(|_| k.effect == PER_KEY && self.lights_tab == LightsTab::Animations)
        {
            if k.paint(led, self.paint) {
                self.lights_changed();
            }
        }
    }

    /// The lighting changed: it goes to the keyboard and is stored in the active animation.
    pub fn lights_changed(&mut self) {
        self.settings.keyboard.lights_set = true;
        self.settings.keyboard.sync_active();
        self.keyboard_dirty = true;
    }

    pub fn lights_page(&mut self, ui: &mut egui::Ui) {
        let support = self.light_support();
        match self.lights_tab {
            LightsTab::Animations => self.animations_tab(ui, support),
            LightsTab::Side => {
                ui.allocate_ui(vec2(ui.available_width().min(520.0), 0.0), |ui| {
                    ui.vertical(|ui| self.side_controls(ui, support));
                });
            }
        }
        self.add_animation_dialog(ui.ctx(), support);
    }

    /// Two columns: the color on the left; on the right, the saved animations, the preset colors,
    /// the global brightness, the effects and the settings of the animation in use.
    fn animations_tab(&mut self, ui: &mut egui::Ui, support: Support) {
        self.settings.keyboard.ensure_animations();
        let before = self.settings.keyboard.lighting();
        let mut l = before;
        let picker_w = 280.0;
        let mut chosen = None;
        if ui.available_width() > picker_w + 480.0 {
            ui.horizontal_top(|ui| {
                ui.allocate_ui(vec2(picker_w, 0.0), |ui| {
                    ui.vertical(|ui| self.color_panel(ui, &mut l));
                });
                ui.add_space(14.0);
                ui.vertical(|ui| chosen = self.effects_panel(ui, support, &mut l));
            });
        } else {
            self.color_panel(ui, &mut l);
            ui.add_space(10.0);
            chosen = self.effects_panel(ui, support, &mut l);
        }
        if l != before {
            self.settings.keyboard.set_lighting(&l);
            self.lights_changed();
        }
        if let Some(effect) = chosen {
            if self.settings.keyboard.active.is_some() {
                let mut l = self.settings.keyboard.lighting();
                l.effect = effect;
                self.settings.keyboard.set_lighting(&l);
                self.lights_changed();
            } else {
                // Keyboard dark: the chosen effect becomes a new animation.
                self.settings.keyboard.add_animation(effect);
                self.keyboard_dirty = true;
            }
        }
    }

    /// Left column: the color picker (square, hue bar, sample and RGB).
    fn color_panel(&mut self, ui: &mut egui::Ui, l: &mut Lighting) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section(ui, t("Cor"), "");
            ui.add_space(4.0);
            let stored = self.light_hsv.filter(|(c, _)| *c == l.color);
            let mut hsv = stored.map_or_else(|| rgb_to_hsv(l.color), |(_, h)| h);
            let mut color = l.color;
            if color_picker(ui, &mut color, &mut hsv) {
                l.color = color;
                l.rainbow = false;
            }
            self.light_hsv = Some((l.color, hsv));
        });
    }

    /// Right column: saved animations, preset colors and brightness, the effects split into
    /// base layer and reaction, and the settings of the animation in use. Returns the effect
    /// clicked.
    fn effects_panel(
        &mut self,
        ui: &mut egui::Ui,
        support: Support,
        l: &mut Lighting,
    ) -> Option<u8> {
        theme::section(
            ui,
            t("Suas animações"),
            t("só uma fica no teclado por vez; clique para usar e configurar"),
        );
        ui.add_space(4.0);
        self.animation_list(ui);
        ui.add_space(6.0);
        let mut chosen = None;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            self.presets_and_brightness(ui, support, l);
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(4.0);
            let current = self.settings.keyboard.active.map(|_| l.effect);
            theme::section(ui, t("Camada base"), t("efeitos que rodam sozinhos"));
            if let Some(e) = effect_chips(ui, &effects::base(), current, support) {
                chosen = Some(e);
            }
            ui.add_space(8.0);
            theme::section(ui, t("Reação"), t("acendem as teclas que você aperta"));
            if let Some(e) = effect_chips(ui, &effects::reactions(), current, support) {
                chosen = Some(e);
            }
            ui.add_space(2.0);
            ui.weak(t("Só um efeito fica ativo por vez."));
        });
        if self.settings.keyboard.active.is_some() {
            ui.add_space(10.0);
            ui.label(egui::RichText::new(effect_name(l.effect)).font(theme::legend(16.0)));
            ui.add_space(4.0);
            self.light_controls(ui, support, l);
        }
        chosen
    }

    /// Bar of preset colors (rainbow first) and, beside it, the global brightness.
    fn presets_and_brightness(&mut self, ui: &mut egui::Ui, support: Support, l: &mut Lighting) {
        let bright_w = 210.0;
        let presets = |ui: &mut egui::Ui, l: &mut Lighting| {
            theme::section(ui, t("Cores prontas"), "");
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let rainbow_ok = support != Support::Basic;
                let (rect, response) = ui.allocate_exact_size(
                    vec2(26.0, 26.0),
                    if rainbow_ok {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                rainbow_swatch(ui.painter(), rect, l.rainbow);
                let response = response.on_hover_text(if rainbow_ok {
                    t("Arco-íris")
                } else {
                    t("Precisa do firmware do projeto v6")
                });
                if rainbow_ok && response.clicked() {
                    l.rainbow = true;
                }
                for (c, name) in SWATCHES {
                    let (rect, response) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                    let selected = !l.rainbow && l.color == c;
                    color_swatch(ui.painter(), rect, c, selected);
                    if response.on_hover_text(t(name)).clicked() {
                        l.color = c;
                        l.rainbow = false;
                    }
                }
            });
        };
        let brightness = |ui: &mut egui::Ui, l: &mut Lighting| {
            theme::section(ui, t("Brilho global"), "");
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = bright_w - 56.0;
                ui.add(egui::Slider::new(&mut l.brightness, 0..=MAX_BRIGHTNESS).show_value(false));
                let percent = u32::from(l.brightness) * 100 / u32::from(MAX_BRIGHTNESS);
                ui.label(egui::RichText::new(format!("{percent}%")).font(theme::legend(15.0)));
            });
        };
        if ui.available_width() > bright_w + 260.0 {
            ui.horizontal_top(|ui| {
                ui.allocate_ui(vec2(ui.available_width() - bright_w - 16.0, 0.0), |ui| {
                    ui.vertical(|ui| presets(ui, l));
                });
                ui.add_space(16.0);
                ui.vertical(|ui| brightness(ui, l));
            });
        } else {
            presets(ui, l);
            ui.add_space(6.0);
            brightness(ui, l);
        }
        let active = self.settings.keyboard.active.is_some();
        if active && effects::own_colors(l.effect) {
            ui.weak(t("Este efeito usa as próprias cores."));
        } else if !(active && (effects::drawn_by_app(l.effect) || l.effect == PER_KEY)) {
            ui.weak(t(
                "Nos efeitos, o teclado usa a mais próxima das 256 cores dele.",
            ));
        }
    }

    /// Cards for the saved animations, with the animated preview, plus the add card.
    fn animation_list(&mut self, ui: &mut egui::Ui) {
        let now = self.clock.elapsed().as_secs_f64();
        let gap = 10.0;
        let columns = (ui.available_width() / 150.0).floor().max(2.0);
        let w = (ui.available_width() - gap * (columns - 1.0)) / columns;
        let mini_size = vec2(w - 16.0, board::miniature_height(w - 16.0));
        let n = self.settings.keyboard.animations.len();
        let mut choose = None;
        let mut remove = None;
        let cards: Vec<Option<usize>> = (0..n).map(Some).chain([None]).collect();
        for row in cards.chunks(columns as usize) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &card in row {
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(w, mini_size.y + 40.0), Sense::click());
                    let p = ui.painter();
                    let round = CornerRadius::same(8);
                    let Some(i) = card else {
                        // Add: outlined (hollow) card with the "+".
                        let fill = if response.hovered() {
                            theme::raised()
                        } else {
                            theme::panel()
                        };
                        p.rect_filled(rect, round, fill);
                        p.rect_stroke(
                            rect.shrink(1.0),
                            round,
                            Stroke::new(1.0, theme::line()),
                            StrokeKind::Inside,
                        );
                        p.text(
                            rect.center() - vec2(0.0, 10.0),
                            Align2::CENTER_CENTER,
                            "+",
                            theme::legend(30.0),
                            theme::accent(),
                        );
                        p.text(
                            egui::pos2(rect.center().x, rect.bottom() - 14.0),
                            Align2::CENTER_CENTER,
                            t("Adicionar animação"),
                            theme::legend(13.0),
                            theme::muted(),
                        );
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.adding_animation = true;
                        }
                        continue;
                    };
                    let a = &self.settings.keyboard.animations[i];
                    let selected = self.settings.keyboard.active == Some(i);
                    let fill = if selected || response.hovered() {
                        theme::raised()
                    } else {
                        theme::panel()
                    };
                    p.rect_filled(rect, round, fill);
                    if selected {
                        p.rect_stroke(
                            rect,
                            round,
                            Stroke::new(2.0, theme::accent()),
                            StrokeKind::Inside,
                        );
                    }
                    let mut keys = [[0u8; 3]; LEDS];
                    for (k, c) in keys.iter_mut().zip(&a.key_colors) {
                        *k = *c;
                    }
                    let mini = Lighting {
                        brightness: a.brightness.max(3),
                        ..a.lighting()
                    };
                    let lights = effects::colors(&mini, &keys, now);
                    let board = egui::Rect::from_min_size(rect.min + vec2(8.0, 9.0), mini_size);
                    board::miniature(p, board, &lights);
                    p.text(
                        egui::pos2(rect.left() + 9.0, rect.bottom() - 13.0),
                        Align2::LEFT_CENTER,
                        effect_name(a.effect),
                        theme::legend(14.0),
                        if selected {
                            theme::text()
                        } else {
                            theme::muted()
                        },
                    );
                    if selected {
                        p.text(
                            egui::pos2(rect.right() - 9.0, rect.bottom() - 13.0),
                            Align2::RIGHT_CENTER,
                            t("em uso"),
                            egui::FontId::proportional(11.0),
                            theme::accent(),
                        );
                    }
                    // Remove: an "x" in the corner, on mouse hover.
                    let x = egui::Rect::from_center_size(
                        egui::pos2(rect.right() - 13.0, rect.top() + 13.0),
                        vec2(20.0, 20.0),
                    );
                    let x_response = ui.interact(x, response.id.with("tirar"), Sense::click());
                    if response.hovered() || x_response.hovered() {
                        let p = ui.painter();
                        p.circle_filled(x.center(), 10.0, theme::bg());
                        let k = 4.0;
                        let color = if x_response.hovered() {
                            theme::red()
                        } else {
                            theme::muted()
                        };
                        let s = Stroke::new(1.6, color);
                        p.line_segment([x.center() - vec2(k, k), x.center() + vec2(k, k)], s);
                        p.line_segment([x.center() + vec2(-k, k), x.center() + vec2(k, -k)], s);
                    }
                    if x_response.on_hover_text(t("Tirar esta animação")).clicked() {
                        remove = Some(i);
                    } else if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        choose = Some(i);
                    }
                }
            });
            ui.add_space(gap);
        }
        if let Some(i) = remove {
            self.settings.keyboard.remove_animation(i);
            self.keyboard_dirty = true;
        } else if let Some(i) = choose {
            self.settings.keyboard.select(i);
            self.keyboard_dirty = true;
        }
        if n > 0 {
            ui.weak(t("Tire todas as animações para deixar o teclado apagado."));
        }
    }

    /// Window to pick the type of the new animation.
    fn add_animation_dialog(&mut self, ctx: &egui::Context, support: Support) {
        if !self.adding_animation {
            return;
        }
        let mut chosen = None;
        let modal = egui::Modal::new(egui::Id::unique("nova_animacao")).show(ctx, |ui| {
            ui.set_width(760.0);
            ui.heading(t("Adicionar animação"));
            ui.weak(t(
                "Escolha o tipo. Depois, ajuste as cores, o brilho e a velocidade.",
            ));
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .max_height(ctx.content_rect().height() * 0.65)
                .show(ui, |ui| {
                    chosen = self.effect_grid(ui, support);
                });
            ui.add_space(8.0);
            ui.button(t("Cancelar")).clicked()
        });
        if let Some(effect) = chosen {
            self.settings.keyboard.add_animation(effect);
            self.keyboard_dirty = true;
            self.adding_animation = false;
        } else if modal.inner || modal.should_close() {
            self.adding_animation = false;
        }
    }

    /// The animation types, each with a preview. Returns the one clicked.
    fn effect_grid(&mut self, ui: &mut egui::Ui, support: Support) -> Option<u8> {
        let l = self.settings.keyboard.lighting();
        let keys = self.settings.keyboard.key_colors();
        let now = self.clock.elapsed().as_secs_f64();
        let gap = 10.0;
        let columns = (ui.available_width() / 138.0).floor().max(2.0);
        let w = (ui.available_width() - gap * (columns - 1.0)) / columns;
        let mini_size = vec2(w - 16.0, board::miniature_height(w - 16.0));
        // "Off" is not an animation: with none, the keyboard is already dark.
        let list: Vec<u8> = std::iter::once(PER_KEY)
            .chain(1..EFFECTS)
            .chain([effects::SOUND])
            .collect();
        let mut chosen = None;
        for row in list.chunks(columns as usize) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &effect in row {
                    let reacts = effects::reactions().contains(&effect);
                    let name = effect_name(effect);
                    let enabled = !needs_full(effect) || support_allows(support);
                    let sense = if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    };
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(w, mini_size.y + 40.0), sense);
                    let p = ui.painter();
                    let round = CornerRadius::same(6);
                    let fill = if enabled && response.hovered() {
                        theme::raised()
                    } else {
                        theme::panel()
                    };
                    p.rect_filled(rect, round, fill);
                    let lights = if enabled {
                        let mini = Lighting {
                            effect,
                            brightness: MAX_BRIGHTNESS,
                            speed: 2,
                            ..l
                        };
                        effects::colors(&mini, &keys, now)
                    } else {
                        [Color32::BLACK; LEDS]
                    };
                    let board = egui::Rect::from_min_size(rect.min + vec2(8.0, 9.0), mini_size);
                    board::miniature(p, board, &lights);
                    p.text(
                        egui::pos2(rect.left() + 9.0, rect.bottom() - 13.0),
                        Align2::LEFT_CENTER,
                        name,
                        theme::legend(14.0),
                        if enabled {
                            theme::text()
                        } else {
                            theme::line()
                        },
                    );
                    if response.clicked() {
                        chosen = Some(effect);
                    }
                    if !enabled {
                        response.on_hover_text(t("Precisa do firmware do projeto v6"));
                    } else if reacts {
                        response.on_hover_text(t("Reage às teclas que você aperta"));
                    } else if effects::drawn_by_app(effect) {
                        response.on_hover_text(t("Reage ao som do computador"));
                    } else {
                        response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                }
            });
        }
        chosen
    }

    fn light_controls(&mut self, ui: &mut egui::Ui, support: Support, l: &mut Lighting) {
        let per_key = l.effect == PER_KEY;
        let drawn = effects::drawn_by_app(l.effect);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if per_key {
                self.paint_tools(ui);
                return;
            }
            if drawn {
                ui.label(t(
                    "As teclas seguem o som que sai do computador, como barras de volume.",
                ));
                if support == Support::Full {
                    ui.weak(t("Desenhado pelo app: só funciona com ele aberto."));
                } else {
                    ui.colored_label(theme::orange(), t("Precisa do firmware do projeto v6"));
                }
                return;
            }
            theme::steps(ui, t("Velocidade"), &mut l.speed, 0..=MAX_SPEED);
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

    /// Side LED, below Page Down.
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

/// Tabs of the "Lights" page.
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
        e => t(effects::NAMES[usize::from(e.min(EFFECTS - 1))].0),
    }
}

/// Effects that only exist with project firmware v6 (per-key mode).
fn needs_full(effect: u8) -> bool {
    effect == PER_KEY || effects::drawn_by_app(effect)
}

/// Whether the connection runs per-key mode (or will, once a keyboard connects).
fn support_allows(support: Support) -> bool {
    !matches!(support, Support::Basic | Support::Config)
}

/// Row of effect buttons; the current one stays marked. Returns the one clicked.
fn effect_chips(
    ui: &mut egui::Ui,
    list: &[u8],
    current: Option<u8>,
    support: Support,
) -> Option<u8> {
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        ui.spacing_mut().button_padding = vec2(10.0, 5.0);
        for &effect in list {
            let enabled = !needs_full(effect) || support_allows(support);
            let response = ui.add_enabled(
                enabled,
                egui::Button::new(effect_name(effect))
                    .selected(current == Some(effect))
                    .min_size(vec2(0.0, 28.0)),
            );
            let response = if !enabled {
                response.on_disabled_hover_text(t("Precisa do firmware do projeto v6"))
            } else if effects::drawn_by_app(effect) {
                response.on_hover_text(t("Reage ao som do computador"))
            } else {
                response
            };
            if response.clicked() {
                chosen = Some(effect);
            }
        }
    });
    chosen
}

/// Saturation and brightness square, hue bar and the R, G, B fields. `hsv` keeps the hue when
/// the color is gray. Returns whether the color changed.
fn color_picker(ui: &mut egui::Ui, color: &mut Rgb, hsv: &mut [f32; 3]) -> bool {
    let before = *color;
    let width = ui.available_width();
    let to32 = |c: Rgb| Color32::from_rgb(c[0], c[1], c[2]);

    // Square: saturation to the right, brightness upward.
    let (rect, response) = ui.allocate_exact_size(vec2(width, 150.0), Sense::click_and_drag());
    let n = 16;
    let mut mesh = egui::Mesh::default();
    for iy in 0..=n {
        for ix in 0..=n {
            let (s, v) = (ix as f32 / n as f32, 1.0 - iy as f32 / n as f32);
            let pos = rect.lerp_inside(vec2(ix as f32 / n as f32, iy as f32 / n as f32));
            mesh.colored_vertex(pos, to32(hsv_to_rgb([hsv[0], s, v])));
        }
    }
    for iy in 0..n {
        for ix in 0..n {
            let i = (iy * (n + 1) + ix) as u32;
            let below = i + n as u32 + 1;
            mesh.add_triangle(i, i + 1, below);
            mesh.add_triangle(i + 1, below + 1, below);
        }
    }
    let p = ui.painter();
    p.add(mesh);
    p.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0, theme::line()),
        StrokeKind::Outside,
    );
    if let Some(at) = response.interact_pointer_pos() {
        hsv[1] = ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
        hsv[2] = (1.0 - (at.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
        *color = hsv_to_rgb(*hsv);
    }
    let marker = rect.lerp_inside(vec2(hsv[1], 1.0 - hsv[2]));
    let p = ui.painter();
    p.circle_stroke(marker, 6.0, Stroke::new(2.5, Color32::BLACK));
    p.circle_stroke(marker, 6.0, Stroke::new(1.5, Color32::WHITE));
    response.on_hover_cursor(egui::CursorIcon::Crosshair);

    // Hue bar.
    ui.add_space(8.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 18.0), Sense::click_and_drag());
    let segments = 36;
    let mut mesh = egui::Mesh::default();
    for k in 0..=segments {
        let f = k as f32 / segments as f32;
        let c = to32(crate::gradient::hue(f * 360.0));
        let x = rect.left() + rect.width() * f;
        mesh.colored_vertex(egui::pos2(x, rect.top()), c);
        mesh.colored_vertex(egui::pos2(x, rect.bottom()), c);
    }
    for k in 0..segments as u32 {
        let i = 2 * k;
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    let p = ui.painter();
    p.add(mesh);
    p.rect_stroke(
        rect,
        2.0,
        Stroke::new(1.0, theme::line()),
        StrokeKind::Outside,
    );
    if let Some(at) = response.interact_pointer_pos() {
        hsv[0] = ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0) * 360.0;
        // A gray turns into the picked hue right away.
        if hsv[1] < 0.05 {
            hsv[1] = 1.0;
        }
        if hsv[2] < 0.05 {
            hsv[2] = 1.0;
        }
        *color = hsv_to_rgb(*hsv);
    }
    let x = rect.left() + rect.width() * hsv[0] / 360.0;
    let handle = egui::Rect::from_center_size(egui::pos2(x, rect.center().y), vec2(6.0, 24.0));
    let p = ui.painter();
    p.rect_filled(handle, 2.0, Color32::WHITE);
    p.rect_stroke(
        handle,
        2.0,
        Stroke::new(1.0, Color32::BLACK),
        StrokeKind::Outside,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand);

    // Chosen color and the R, G, B fields.
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(30.0, 24.0), Sense::hover());
        color_swatch(ui.painter(), rect, *color, false);
        ui.add_space(4.0);
        let mut typed = *color;
        for (i, name) in ["R", "G", "B"].into_iter().enumerate() {
            ui.label(egui::RichText::new(name).color(theme::muted()));
            ui.add(
                egui::DragValue::new(&mut typed[i])
                    .range(0..=255)
                    .speed(1.0),
            );
        }
        if typed != *color {
            *color = typed;
            *hsv = rgb_to_hsv(typed);
        }
    });
    *color != before
}

fn color_swatch(p: &egui::Painter, rect: egui::Rect, c: Rgb, selected: bool) {
    p.rect_filled(rect, 5.0, Color32::from_rgb(c[0], c[1], c[2]));
    // Thin border: white does not vanish on the light card.
    p.rect_stroke(
        rect,
        5.0,
        Stroke::new(1.0, theme::line()),
        StrokeKind::Inside,
    );
    if selected {
        let stroke = Stroke::new(2.0, theme::text());
        p.rect_stroke(rect.expand(1.5), 6.0, stroke, StrokeKind::Outside);
    }
}

/// Preset that turns on the effect's own rainbow.
fn rainbow_swatch(p: &egui::Painter, rect: egui::Rect, selected: bool) {
    let bands = 6;
    for k in 0..bands {
        let c = crate::gradient::hue(k as f32 * 300.0 / (bands - 1) as f32);
        let x0 = rect.left() + rect.width() * k as f32 / bands as f32;
        let x1 = rect.left() + rect.width() * (k + 1) as f32 / bands as f32;
        let band = egui::Rect::from_x_y_ranges(x0..=x1, rect.y_range());
        p.rect_filled(band, 0.0, Color32::from_rgb(c[0], c[1], c[2]));
    }
    p.rect_stroke(
        rect,
        3.0,
        Stroke::new(1.0, theme::line()),
        StrokeKind::Inside,
    );
    if selected {
        let stroke = Stroke::new(2.0, theme::text());
        p.rect_stroke(rect.expand(1.5), 6.0, stroke, StrokeKind::Outside);
    }
}

/// Hue (0–360), saturation and value (0–1).
fn rgb_to_hsv(c: Rgb) -> [f32; 3] {
    let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    [h, s, max]
}

fn hsv_to_rgb([h, s, v]: [f32; 3]) -> Rgb {
    let pure = crate::gradient::hue(h).map(|c| f32::from(c) / 255.0);
    pure.map(|c| ((1.0 - s + s * c) * v * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trips_the_preset_colors() {
        for (c, _) in SWATCHES {
            assert_eq!(hsv_to_rgb(rgb_to_hsv(c)), c);
        }
        assert_eq!(hsv_to_rgb([200.0, 0.0, 1.0]), [255, 255, 255]);
        assert_eq!(hsv_to_rgb([200.0, 1.0, 0.0]), [0, 0, 0]);
    }

    #[test]
    fn every_effect_is_in_one_group_only() {
        let (base, reactions) = (effects::base(), effects::reactions());
        assert!(base.contains(&effects::SOUND));
        assert_eq!(reactions, [7, 8, 9, 10]);
        for e in 1..EFFECTS {
            assert!(base.contains(&e) != reactions.contains(&e), "efeito {e}");
        }
    }
}
