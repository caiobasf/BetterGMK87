//! Página "Extras": teste de teclas, typing test e minigames.
//!
//! Teste de teclas: com a página aberta, cada tecla apertada aparece afundada no desenho. Com
//! "Testar teclado", as teclas já testadas ficam verdes no desenho e, com o firmware do projeto
//! que acende tecla por tecla (v6 em diante), também no teclado. Testadas todas, o desenho e o
//! teclado fazem um arco-íris e as luzes voltam a ser as de antes.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use gmk87_proto::lighting::{LEDS, MAX_BRIGHTNESS, MAX_SPEED, PER_KEY};

use crate::app::{green, GmkApp};
use crate::i18n::t;
use crate::worker::Conn;
use crate::{board, keycodes, keyhook, theme, tr};

/// Abas da página "Extras".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtrasTab {
    KeyTest,
    Typing,
    Games,
}

/// Quanto dura o arco-íris do fim do teste.
const CELEBRATION: Duration = Duration::from_secs(5);
/// Efeito "Onda", em arco-íris, para o fim do teste no teclado.
const WAVE: u8 = 1;
/// Cor das teclas ainda não testadas e das testadas, no teclado.
const UNTESTED: [u8; 3] = [40, 40, 40];
const TESTED: [u8; 3] = [0, 255, 40];

/// Códigos do botão giratório: apertar, girar para a direita e para a esquerda.
const KNOB_PRESS: u16 = 0xA8;
const KNOB_UP: u16 = 0xA9;
const KNOB_DOWN: u16 = 0xAA;

#[derive(Default)]
pub struct KeyTest {
    /// Gancho do teclado ligado (e o erro, se não ligou).
    hooked: bool,
    pub hook_error: Option<String>,
    /// Teclas apertadas agora (posições).
    pub held: BTreeSet<u8>,
    /// Giro do botão: para onde vai e onde está no desenho (radianos).
    knob_target: f32,
    pub knob_angle: f32,
    last_frame: Option<Instant>,
    /// Última tecla e quantas foram apertadas na página.
    last: Option<u16>,
    presses: u32,
    /// Modo de teste: quando começou e o que já foi testado.
    started: Option<Instant>,
    tested: BTreeSet<u8>,
    knob: [bool; 3],
    /// Fim do teste: quando começou o arco-íris e quanto tempo o teste levou.
    finished: Option<(Instant, Duration)>,
}

impl KeyTest {
    fn testing(&self) -> bool {
        self.started.is_some() && self.finished.is_none()
    }
}

/// Teclas que o teste cobre: todas as desenhadas menos o Fn (o computador não o recebe) e o
/// botão giratório, que tem os três movimentos à parte.
fn testable() -> impl Iterator<Item = u8> {
    board::keys()
        .iter()
        .map(|k| k.position)
        .filter(|&p| p != board::FN && p != board::KNOB)
}

/// Arco-íris andando da esquerda para a direita.
fn rainbow(x: f32, t: f32) -> Color32 {
    let h = (x / board::WIDTH_KEYS - t * 0.6).rem_euclid(1.0);
    let c = egui::ecolor::Hsva::new(h, 1.0, 1.0, 1.0);
    Color32::from(c)
}

impl GmkApp {
    /// Liga o gancho do teclado só com a aba de teste aberta; ao sair, desliga e devolve as luzes.
    pub fn sync_key_hook(&mut self, ctx: &egui::Context) {
        // Toda página com o teclado desenhado mostra as teclas apertadas e o botão girando.
        let want = matches!(self.page, crate::app::Page::Lights | crate::app::Page::Keys)
            || (self.page == crate::app::Page::Extras && self.extras_tab == ExtrasTab::KeyTest);
        if want && !self.key_test.hooked {
            match keyhook::start(ctx) {
                Ok(()) => {
                    self.key_test.hooked = true;
                    self.key_test.hook_error = None;
                }
                Err(e) => self.key_test.hook_error = Some(e),
            }
        } else if !want && self.key_test.hooked {
            keyhook::stop();
            self.key_test.hooked = false;
            self.key_test.held.clear();
            if self.key_test.started.is_some() {
                self.stop_key_test();
            }
        }
        if self.key_test.hooked {
            self.read_keys();
            self.turn_knob(ctx);
        }
    }

    /// O botão do desenho gira suave até o ângulo do de verdade.
    fn turn_knob(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let dt = self
            .key_test
            .last_frame
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.1));
        self.key_test.last_frame = Some(now);
        let k = &mut self.key_test;
        let gap = k.knob_target - k.knob_angle;
        if gap.abs() > 0.001 {
            k.knob_angle += gap * (1.0 - (-dt * 16.0).exp());
            ctx.request_repaint();
        } else {
            k.knob_angle = k.knob_target;
        }
    }

    /// Preto ou branco, para o teclado desenhado.
    pub fn board_color_picker(&mut self, ui: &mut egui::Ui) {
        use crate::board::BoardColor;
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 26.0), layout, |ui| {
            let mut color = self.settings.board_color;
            for (c, name) in [(BoardColor::White, t("Branco")), (BoardColor::Black, t("Preto"))] {
                ui.selectable_value(&mut color, c, name);
            }
            ui.weak(t("Cor do teclado"));
            if color != self.settings.board_color {
                self.settings.board_color = color;
                self.save_settings();
            }
        });
    }

    /// As teclas apertadas viram posições do desenho, pela função que cada tecla tem agora (uma
    /// tecla trocada aparece no lugar certo).
    fn position_of(&self, hid: u16) -> Option<u8> {
        board::keys()
            .iter()
            .map(|k| k.position)
            .find(|&p| self.key_code(0, p) == hid)
    }

    fn read_keys(&mut self) {
        for e in keyhook::drain() {
            match e.hid {
                KNOB_UP | KNOB_DOWN if e.down => {
                    let i = if e.hid == KNOB_UP { 1 } else { 2 };
                    // Um passo do botão: 15 graus.
                    let step = 15f32.to_radians();
                    self.key_test.knob_target += if e.hid == KNOB_UP { step } else { -step };
                    if self.key_test.testing() {
                        self.key_test.knob[i] = true;
                    }
                    self.key_test.last = Some(e.hid);
                    self.key_test.presses += 1;
                    continue;
                }
                KNOB_UP | KNOB_DOWN => continue,
                _ => {}
            }
            let position = self.position_of(e.hid).or_else(|| {
                // Mudo do botão giratório, mesmo que outra tecla tenha a função.
                (e.hid == KNOB_PRESS).then_some(board::KNOB)
            });
            let Some(position) = position else {
                continue;
            };
            if e.down {
                if self.key_test.held.insert(position) {
                    self.key_test.presses += 1;
                }
                self.key_test.last = Some(e.hid);
                if self.key_test.testing() {
                    if position == board::KNOB {
                        self.key_test.knob[0] = true;
                    } else if self.key_test.tested.insert(position) {
                        self.keyboard_dirty = true;
                    }
                }
            } else {
                self.key_test.held.remove(&position);
            }
        }
        if self.key_test.testing() {
            let all = testable().all(|p| self.key_test.tested.contains(&p));
            if all && self.key_test.knob.iter().all(|&k| k) {
                let took = self
                    .key_test
                    .started
                    .map_or(Duration::ZERO, |s| s.elapsed());
                self.key_test.finished = Some((Instant::now(), took));
                keyhook::set_swallow(false);
                self.keyboard_dirty = true;
            }
        }
    }

    /// O teclado acende tecla por tecla com esta conexão?
    fn per_key_live(&self) -> bool {
        matches!(self.conn, Conn::Project { lights: true, .. } | Conn::Simulated)
    }

    fn start_key_test(&mut self) {
        // As luzes do teclado passam a ser do app, para poder voltar a elas no fim.
        self.settings.keyboard.lights_set = true;
        self.key_test.started = Some(Instant::now());
        self.key_test.finished = None;
        self.key_test.tested.clear();
        self.key_test.knob = [false; 3];
        keyhook::set_swallow(true);
        self.keyboard_dirty = true;
    }

    fn stop_key_test(&mut self) {
        self.key_test.started = None;
        self.key_test.finished = None;
        self.key_test.tested.clear();
        self.key_test.knob = [false; 3];
        keyhook::set_swallow(false);
        self.keyboard_override = None;
        self.keyboard_dirty = true;
    }

    /// Luzes que o teclado deve ter durante o teste (`None`: as do usuário).
    fn test_lights(&self) -> Option<crate::keyboard_settings::KeyboardSettings> {
        let mut s = self.settings.keyboard.clone();
        s.lights_set = true;
        if let Some((since, _)) = self.key_test.finished {
            if since.elapsed() >= CELEBRATION {
                return None;
            }
            s.effect = WAVE;
            s.rainbow = true;
            s.brightness = MAX_BRIGHTNESS;
            s.speed = MAX_SPEED;
            return Some(s);
        }
        if !self.key_test.testing() || !self.per_key_live() {
            return None;
        }
        s.effect = PER_KEY;
        s.brightness = MAX_BRIGHTNESS;
        for key in board::keys() {
            if let Some(led) = key.led {
                let done = self.key_test.tested.contains(&key.position)
                    || (key.position == board::KNOB && self.key_test.knob[0]);
                s.paint(led, if done { TESTED } else { UNTESTED });
            }
        }
        Some(s)
    }

    pub fn extras_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        match self.extras_tab {
            ExtrasTab::KeyTest => self.key_test_page(ui, ctx),
            ExtrasTab::Typing => self.typing_page(ui, ctx),
            ExtrasTab::Games => games_page(ui),
        }
    }

    fn key_test_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Luzes do teste no teclado: manda só quando mudam.
        let want = self.test_lights();
        if want != self.keyboard_override {
            if want.is_none() && self.key_test.finished.is_some() {
                // Fim do arco-íris: volta ao normal.
                self.key_test.started = None;
            }
            self.keyboard_override = want;
            self.keyboard_dirty = true;
        }

        if let Some(e) = &self.key_test.hook_error {
            ui.colored_label(theme::red(), tr!("Não deu para ler as teclas: {erro}", erro = e));
        }
        ui.horizontal(|ui| {
            if self.key_test.testing() {
                if ui.add(theme::primary(t("Parar o teste"))).clicked() {
                    self.stop_key_test();
                }
                if ui.button(t("Recomeçar")).clicked() {
                    self.start_key_test();
                }
            } else if ui.add(theme::primary(t("Testar teclado"))).clicked() {
                self.start_key_test();
            }
            ui.add_space(8.0);
            let note = if self.key_test.testing() {
                t("Aperte cada tecla uma vez. Enquanto o teste corre, o Windows não recebe as teclas \
                   (com o app em foco); use o mouse para parar.")
            } else {
                t("Aperte qualquer tecla: ela afunda no desenho se o teclado a mandou certo.")
            };
            ui.weak(note);
        });
        self.board_color_picker(ui);
        ui.add_space(4.0);

        // O desenho: teclas testadas em verde; no fim, arco-íris.
        let now = ctx.input(|i| i.time) as f32;
        let celebrating = self
            .key_test
            .finished
            .is_some_and(|(since, _)| since.elapsed() < CELEBRATION);
        let lights: [Color32; LEDS] = {
            let mut l = [Color32::BLACK; LEDS];
            for key in board::keys() {
                let Some(led) = key.led else { continue };
                let color = if celebrating {
                    rainbow(key.center().0, now)
                } else if self.key_test.testing() || self.key_test.finished.is_some() {
                    let done = self.key_test.tested.contains(&key.position)
                        || (key.position == board::KNOB && self.key_test.knob[0]);
                    if done {
                        Color32::from_rgb(0, 230, 60)
                    } else {
                        Color32::from_gray(26)
                    }
                } else {
                    Color32::from_gray(18)
                };
                l[usize::from(led)] = color;
            }
            l
        };
        let room = ui.ctx().content_rect().height() * 0.42;
        let width = (ui.available_width() * 0.85)
            .min(980.0)
            .min(room / board::height_for(1.0));
        let held = self.key_test.held.clone();
        let label = |p: u8| keycodes::short(self.key_code(0, p));
        let changed = |_: u8| false;
        let is_held = |p: u8| held.contains(&p);
        let view = board::View {
            lights: &lights,
            labels: &label,
            selected: None,
            changed: &changed,
            held: &is_held,
            screen: None,
            clock: chrono::Local::now().format("%H:%M").to_string(),
            side: celebrating.then(|| rainbow(board::WIDTH_KEYS, now)),
            color: self.settings.board_color,
            knob_turn: self.key_test.knob_angle,
        };
        ui.vertical_centered(|ui| board::show(ui, width, &view));
        if celebrating || !held.is_empty() || self.key_test.testing() {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        ui.add_space(12.0);

        // Andamento e a última tecla.
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if let Some((_, took)) = self.key_test.finished {
                    ui.colored_label(
                        green(),
                        RichText::new(tr!(
                            "Todas as teclas funcionaram! Teste feito em {secs} s.",
                            secs = took.as_secs()
                        ))
                        .strong(),
                    );
                } else if self.key_test.testing() {
                    let total = testable().count();
                    let done = self.key_test.tested.len();
                    ui.strong(tr!("{done} de {total} teclas", done = done, total = total));
                    ui.separator();
                    ui.label(t("Botão giratório:"));
                    for (ok, name) in self.key_test.knob.iter().zip([
                        t("apertar"),
                        t("girar para a direita"),
                        t("girar para a esquerda"),
                    ]) {
                        let text = RichText::new(name);
                        ui.label(if *ok { text.color(green()) } else { text.color(theme::muted()) });
                    }
                }
                if self.key_test.testing() || self.key_test.finished.is_some() {
                    ui.separator();
                }
                match self.key_test.last {
                    Some(code) => ui.label(tr!(
                        "Última tecla: {nome} · {n} apertadas",
                        nome = keycodes::long(code),
                        n = self.key_test.presses
                    )),
                    None => ui.weak(t("Nenhuma tecla apertada ainda.")),
                };
            });
            ui.weak(t("O Fn não é testado: o teclado não manda essa tecla para o computador."));
            if self.key_test.testing() && !self.per_key_live() {
                ui.weak(t(
                    "As teclas acendem em verde no teclado só com o firmware do projeto v6 em \
                     diante; aqui, só no desenho.",
                ));
            }
        });
    }
}

fn games_page(ui: &mut egui::Ui) {
    ui.add_space(30.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(t("Minigames")).font(theme::legend(26.0)));
        ui.add_space(6.0);
        ui.weak(t("Em breve: jogos para jogar no teclado e na tela dele."));
    });
}
