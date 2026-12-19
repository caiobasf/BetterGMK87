//! "Extras" page: key test, typing test and minigames (`games_page.rs`).
//!
//! Key test: with the page open, each pressed key shows as sunken in the drawing. With
//! "Testar teclado" (test keyboard), keys already tested turn green in the drawing and, with the
//! project firmware that lights keys one by one (v6 onward), on the keyboard too. Once all are
//! tested, the drawing and the keyboard play a rainbow and the lights return to what they were.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use gmk87_proto::lighting::{Lighting, LEDS, MAX_BRIGHTNESS, MAX_SPEED, PER_KEY};

use crate::app::{green, GmkApp};
use crate::i18n::t;
use crate::worker::Conn;
use crate::{board, keycodes, keyhook, theme, tr};

/// Tabs of the "Extras" page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtrasTab {
    KeyTest,
    Typing,
    Games,
}

/// How long the end-of-test rainbow lasts.
const CELEBRATION: Duration = Duration::from_secs(5);
/// "Onda" (wave) effect, in rainbow, for the end of the test on the keyboard.
const WAVE: u8 = 1;
/// Color of untested and tested keys, on the keyboard.
const UNTESTED: [u8; 3] = [40, 40, 40];
const TESTED: [u8; 3] = [0, 255, 40];

/// A key reached the focused window and the hook saw nothing for this long: the hook died.
const HOOK_SILENCE: Duration = Duration::from_secs(1);

/// Rotary knob codes: press, turn right and turn left.
const KNOB_PRESS: u16 = 0xA8;
const KNOB_UP: u16 = 0xA9;
const KNOB_DOWN: u16 = 0xAA;

#[derive(Default)]
pub struct KeyTest {
    /// Keyboard hook installed (and the error, if it failed to install).
    hooked: bool,
    pub hook_error: Option<String>,
    /// Keys pressed right now (positions).
    pub held: BTreeSet<u8>,
    /// Hook health: the count of keys it had seen and when that count last moved.
    heard: u64,
    heard_at: Option<Instant>,
    /// Knob rotation: where it is heading and where it is in the drawing (radians).
    knob_target: f32,
    pub knob_angle: f32,
    last_frame: Option<Instant>,
    /// Last key pressed while the Keys page waits for the new function (taken by the page).
    pub pressed: Option<u16>,
    /// Last key and how many were pressed on the page.
    last: Option<u16>,
    presses: u32,
    /// Test mode: when it started and what has been tested so far.
    started: Option<Instant>,
    tested: BTreeSet<u8>,
    knob: [bool; 3],
    /// End of the test: when the rainbow started and how long the test took.
    finished: Option<(Instant, Duration)>,
}

impl KeyTest {
    fn testing(&self) -> bool {
        self.started.is_some() && self.finished.is_none()
    }
}

/// Keys the test covers: all the drawn ones except Fn (the computer never receives it) and the
/// rotary knob, whose three motions are handled separately.
fn testable() -> impl Iterator<Item = u8> {
    board::keys()
        .iter()
        .map(|k| k.position)
        .filter(|&p| p != board::FN && p != board::KNOB)
}

/// Rainbow moving from left to right.
fn rainbow(x: f32, t: f32) -> Color32 {
    let h = (x / board::WIDTH_KEYS - t * 0.6).rem_euclid(1.0);
    let c = egui::ecolor::Hsva::new(h, 1.0, 1.0, 1.0);
    Color32::from(c)
}

impl GmkApp {
    /// Installs the keyboard hook only while the test tab is open; on leaving, removes it and
    /// restores the lights.
    pub fn sync_key_hook(&mut self, ctx: &egui::Context) {
        // Every page with the drawn keyboard shows the pressed keys and the knob turning; the
        // minigames read their keys through it too.
        let extras = self.page == crate::app::Page::Extras;
        let games = extras && self.extras_tab == ExtrasTab::Games;
        if games && self.key_test.started.is_some() {
            self.stop_key_test();
        }
        let want = matches!(self.page, crate::app::Page::Lights | crate::app::Page::Keys)
            || (extras && self.extras_tab == ExtrasTab::KeyTest)
            || games;
        if want && !self.key_test.hooked {
            match keyhook::start(ctx) {
                Ok(()) => {
                    self.key_test.hooked = true;
                    self.key_test.heard_at = None;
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
        // Waiting for the key to be pressed: the computer must not act on it (Win, Alt+Tab...).
        // A running minigame too (Esc pauses it, and then the keys are free again).
        let swallow = self.key_test.hooked
            && ((!self.key_test.testing() && self.waiting_for_target())
                || (games && self.arcade.wants_keys()));
        if swallow != self.remap_swallow {
            self.remap_swallow = swallow;
            keyhook::set_swallow(swallow);
        }
        if self.key_test.hooked {
            self.revive_key_hook(ctx);
            if games {
                self.game_keys();
            } else {
                self.read_keys();
                self.turn_knob(ctx);
            }
        }
    }

    /// Windows removes a low-level hook without notice when it answers late. If the focused
    /// window gets a key that the hook did not see, the hook is dead: install it again.
    fn revive_key_hook(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let heard = keyhook::heard();
        let k = &mut self.key_test;
        if heard != k.heard || k.heard_at.is_none() {
            k.heard = heard;
            k.heard_at = Some(now);
        }
        let typed = ctx.input(|i| {
            i.focused
                && i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            pressed: true,
                            repeat: false,
                            ..
                        }
                    )
                })
        });
        // The hook sees each key before the window does: a second with nothing is enough.
        let silent = k
            .heard_at
            .is_some_and(|t| now.duration_since(t) > HOOK_SILENCE);
        if typed && silent {
            tracing::warn!("o gancho de teclas parou de receber; instalando de novo");
            k.heard_at = Some(now);
            if let Err(e) = keyhook::restart(ctx) {
                self.key_test.hook_error = Some(e);
            }
        }
    }

    /// The drawn knob turns smoothly to the real knob's angle.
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

    /// Black or white, for the drawn keyboard.
    pub fn board_color_picker(&mut self, ui: &mut egui::Ui) {
        use crate::board::BoardColor;
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 26.0), layout, |ui| {
            let mut color = self.settings.board_color;
            for (c, name) in [
                (BoardColor::White, t("Branco")),
                (BoardColor::Black, t("Preto")),
            ] {
                ui.selectable_value(&mut color, c, name);
            }
            ui.weak(t("Cor do teclado"));
            if color != self.settings.board_color {
                self.settings.board_color = color;
                self.save_settings();
            }
        });
    }

    /// Pressed keys become drawing positions, by the function each key has now (a remapped
    /// key shows up in the right place).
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
                    // One knob step: 15 degrees.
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
            if e.down && self.waiting_for_target() {
                self.key_test.pressed = Some(e.hid);
            }
            let position = self.position_of(e.hid).or_else(|| {
                // Rotary knob press, even if another key has the function.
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

    /// Can the keyboard light key by key over this connection?
    pub fn per_key_live(&self) -> bool {
        matches!(
            self.conn,
            Conn::Project { lights: true, .. } | Conn::Simulated
        )
    }

    fn start_key_test(&mut self) {
        // The keyboard lights become the app's, so they can be restored at the end.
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

    /// Lights the keyboard should have during the test (`None`: the user's own).
    fn test_lights(&self) -> Option<crate::keyboard_settings::KeyboardSettings> {
        let mut s = self.settings.keyboard.clone();
        s.lights_set = true;
        if let Some((since, _)) = self.key_test.finished {
            if since.elapsed() >= CELEBRATION {
                return None;
            }
            s.forced = Some((
                Lighting {
                    effect: WAVE,
                    rainbow: true,
                    brightness: MAX_BRIGHTNESS,
                    speed: MAX_SPEED,
                    ..Lighting::default()
                },
                [[0; 3]; LEDS],
            ));
            return Some(s);
        }
        if !self.key_test.testing() || !self.per_key_live() {
            return None;
        }
        let mut keys = [UNTESTED; LEDS];
        for key in board::keys() {
            if let Some(led) = key.led {
                let done = self.key_test.tested.contains(&key.position)
                    || (key.position == board::KNOB && self.key_test.knob[0]);
                keys[usize::from(led)] = if done { TESTED } else { UNTESTED };
            }
        }
        let light = Lighting {
            effect: PER_KEY,
            brightness: MAX_BRIGHTNESS,
            ..Lighting::default()
        };
        s.forced = Some((light, keys));
        Some(s)
    }

    pub fn extras_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        match self.extras_tab {
            ExtrasTab::KeyTest => self.key_test_page(ui, ctx),
            ExtrasTab::Typing => self.typing_page(ui, ctx),
            ExtrasTab::Games => self.games_page(ui),
        }
    }

    fn key_test_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Test lights on the keyboard: sent only when they change.
        let want = self.test_lights();
        if want != self.keyboard_override {
            if want.is_none() && self.key_test.finished.is_some() {
                // End of the rainbow: back to normal.
                self.key_test.started = None;
            }
            self.keyboard_override = want;
            self.keyboard_dirty = true;
        }

        if let Some(e) = &self.key_test.hook_error {
            ui.colored_label(
                theme::red(),
                tr!("Não deu para ler as teclas: {erro}", erro = e),
            );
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

        // The drawing: tested keys in green; at the end, a rainbow.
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
            locked: false,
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

        // Progress and the last key.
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
                        ui.label(if *ok {
                            text.color(green())
                        } else {
                            text.color(theme::muted())
                        });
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
            ui.weak(t(
                "O Fn não é testado: o teclado não manda essa tecla para o computador.",
            ));
            if self.key_test.testing() && !self.per_key_live() {
                ui.weak(t(
                    "As teclas acendem em verde no teclado só com o firmware do projeto v6 em \
                     diante; aqui, só no desenho.",
                ));
            }
        });
    }
}
