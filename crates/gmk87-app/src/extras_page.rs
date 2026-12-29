//! "Extras" page: key test, typing test and minigames (`games_page.rs`).

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use gmk87_proto::lighting::{Lighting, LEDS, MAX_BRIGHTNESS, MAX_SPEED, PER_KEY};

use crate::app::{green, GmkApp};
use crate::i18n::t;
use crate::worker::Conn;
use crate::{board, keycodes, keyhook, theme, tr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtrasTab {
    KeyTest,
    Typing,
    Games,
}

const CELEBRATION: Duration = Duration::from_secs(5);
/// Firmware "Wave" effect, used for the end-of-test rainbow.
const WAVE: u8 = 1;
/// Color of untested and tested keys, on the keyboard: only the tested ones light up.
const UNTESTED: [u8; 3] = [0; 3];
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
    /// Keys pressed on the page, oldest first (only in memory), and the page of the list.
    history: Vec<Pressed>,
    history_page: usize,
    /// Test mode: when it started and what has been tested so far.
    started: Option<Instant>,
    tested: BTreeSet<u8>,
    knob: [bool; 3],
    /// End of the test: when the rainbow started and how long the test took.
    finished: Option<(Instant, Duration)>,
}

struct Pressed {
    code: u16,
    at: chrono::DateTime<chrono::Local>,
}

const HISTORY_ROWS: usize = 8;
const HISTORY_COLUMNS: usize = 3;
/// The oldest ones go away beyond this.
const HISTORY_MAX: usize = 2000;

/// Page `page` (0 = newest) of `total` items, as positions counted from the newest one.
fn page_range(total: usize, page: usize, size: usize) -> std::ops::Range<usize> {
    let start = (page * size).min(total);
    start..(start + size).min(total)
}

impl KeyTest {
    fn note(&mut self, code: u16) {
        if self.history.len() >= HISTORY_MAX {
            self.history.remove(0);
        }
        self.history.push(Pressed {
            code,
            at: chrono::Local::now(),
        });
    }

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

fn rainbow(x: f32, t: f32) -> Color32 {
    let h = (x / board::WIDTH_KEYS - t * 0.6).rem_euclid(1.0);
    let c = egui::ecolor::Hsva::new(h, 1.0, 1.0, 1.0);
    Color32::from(c)
}

impl GmkApp {
    pub fn sync_key_hook(&mut self, ctx: &egui::Context) {
        // Pages with the drawn keyboard show pressed keys and the knob; minigames read keys here.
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
        // Swallowed so the computer does not act on them (Win, Alt+Tab...): while remapping waits
        // for a key and while a minigame runs (Esc pauses it and frees the keys).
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
                self.read_keys(extras && ctx.input(|i| i.focused));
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
        let silent = k
            .heard_at
            .is_some_and(|t| now.duration_since(t) > HOOK_SILENCE);
        if typed && silent {
            tracing::warn!("the key hook stopped receiving; installing it again");
            k.heard_at = Some(now);
            if let Err(e) = keyhook::restart(ctx) {
                self.key_test.hook_error = Some(e);
            }
        }
    }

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

    pub fn board_color_picker(&mut self, ui: &mut egui::Ui) {
        use crate::board::BoardColor;
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 26.0), layout, |ui| {
            let mut color = self.settings.board_color;
            for c in BoardColor::ALL.into_iter().rev() {
                ui.selectable_value(&mut color, c, c.label());
            }
            ui.weak(t("Keyboard color"));
            if color != self.settings.board_color {
                self.settings.board_color = color;
                self.save_settings();
            }
        });
    }

    /// Uses each key's current function, so a remapped key shows in the right place.
    fn position_of(&self, hid: u16) -> Option<u8> {
        board::keys()
            .iter()
            .map(|k| k.position)
            .find(|&p| self.key_code(0, p) == hid)
    }

    /// `listed`: the presses go to the list of the key test.
    fn read_keys(&mut self, listed: bool) {
        for e in keyhook::drain() {
            match e.hid {
                KNOB_UP | KNOB_DOWN if e.down => {
                    let i = if e.hid == KNOB_UP { 1 } else { 2 };
                    let step = 15f32.to_radians();
                    self.key_test.knob_target += if e.hid == KNOB_UP { step } else { -step };
                    if self.key_test.testing() {
                        self.key_test.knob[i] = true;
                    }
                    if listed {
                        self.key_test.note(e.hid);
                    }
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
                // Windows repeats a key that is held down.
                if self.key_test.held.insert(position) && listed {
                    self.key_test.note(e.hid);
                }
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

    pub fn per_key_live(&self) -> bool {
        matches!(
            self.conn,
            Conn::Project { lights: true, .. } | Conn::Simulated
        )
    }

    fn start_key_test(&mut self) {
        // The lights become the app's, so they can be restored at the end.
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

    /// Every key pressed on this page, newest first, in pages.
    fn key_history(&mut self, ui: &mut egui::Ui) {
        let size = HISTORY_ROWS * HISTORY_COLUMNS;
        let k = &mut self.key_test;
        let total = k.history.len();
        let pages = total.div_ceil(size).max(1);
        k.history_page = k.history_page.min(pages - 1);
        ui.horizontal(|ui| {
            ui.strong(t("Keys pressed"));
            ui.weak(total.to_string());
            if total == 0 {
                return;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("Clear list")).clicked() {
                    k.history.clear();
                    k.history_page = 0;
                }
                ui.add_space(8.0);
                let older = egui::Button::new(">");
                if ui
                    .add_enabled(k.history_page + 1 < pages, older)
                    .on_hover_text(t("Older keys"))
                    .clicked()
                {
                    k.history_page += 1;
                }
                ui.label(tr!(
                    "Page {page} of {pages}",
                    page = k.history_page + 1,
                    pages = pages
                ));
                let newer = egui::Button::new("<");
                if ui
                    .add_enabled(k.history_page > 0, newer)
                    .on_hover_text(t("Newer keys"))
                    .clicked()
                {
                    k.history_page -= 1;
                }
            });
        });
        ui.add_space(4.0);
        let total = k.history.len();
        if total == 0 {
            ui.weak(t("No key pressed yet."));
            return;
        }
        let shown: Vec<_> = page_range(total, k.history_page, size)
            .map(|i| (total - i, &k.history[total - 1 - i]))
            .collect();
        ui.columns(HISTORY_COLUMNS, |columns| {
            for (ui, part) in columns.iter_mut().zip(shown.chunks(HISTORY_ROWS)) {
                for (n, key) in part {
                    ui.horizontal(|ui| {
                        ui.weak(format!("{n}."));
                        ui.strong(keycodes::long(key.code));
                        ui.weak(key.at.format("%H:%M:%S").to_string());
                    });
                }
            }
        });
    }

    fn key_test_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let want = self.test_lights();
        if want != self.keyboard_override {
            if want.is_none() && self.key_test.finished.is_some() {
                self.key_test.started = None;
            }
            self.keyboard_override = want;
            self.keyboard_dirty = true;
        }

        if let Some(e) = &self.key_test.hook_error {
            ui.colored_label(
                theme::red(),
                tr!("Could not read the keys: {error}", error = e),
            );
        }
        ui.horizontal(|ui| {
            if self.key_test.testing() {
                if ui.add(theme::primary(t("Stop the test"))).clicked() {
                    self.stop_key_test();
                }
                if ui.button(t("Restart")).clicked() {
                    self.start_key_test();
                }
            } else if ui.add(theme::primary(t("Test keyboard"))).clicked() {
                self.start_key_test();
            }
            ui.add_space(8.0);
            let note = if self.key_test.testing() {
                t("Press each key once. While the test runs, Windows does not get the keys (with the app in focus); use the mouse to stop.")
            } else {
                t("Press any key: it sinks in the drawing if the keyboard sent it correctly.")
            };
            ui.weak(note);
        });
        self.board_color_picker(ui);
        ui.add_space(4.0);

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
                        Color32::BLACK
                    }
                } else {
                    Color32::BLACK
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
            white: self.settings.board_color.is_white(),
            still: false,
            knob_turn: self.key_test.knob_angle,
        };
        ui.vertical_centered(|ui| board::show(ui, width, &view));
        if celebrating || !held.is_empty() || self.key_test.testing() {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        ui.add_space(12.0);

        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.key_test.testing() || self.key_test.finished.is_some() {
                ui.horizontal_wrapped(|ui| {
                    if let Some((_, took)) = self.key_test.finished {
                        ui.colored_label(
                            green(),
                            RichText::new(tr!(
                                "Every key worked! Test done in {secs} s.",
                                secs = took.as_secs()
                            ))
                            .strong(),
                        );
                    } else if self.key_test.testing() {
                        let total = testable().count();
                        let done = self.key_test.tested.len();
                        ui.strong(tr!("{done} of {total} keys", done = done, total = total));
                        ui.separator();
                        ui.label(t("Knob:"));
                        for (ok, name) in self.key_test.knob.iter().zip([
                            t("press"),
                            t("turn right"),
                            t("turn left"),
                        ]) {
                            let text = RichText::new(name);
                            ui.label(if *ok {
                                text.color(green())
                            } else {
                                text.color(theme::muted())
                            });
                        }
                    }
                });
                ui.separator();
            }
            self.key_history(ui);
            ui.add_space(6.0);
            ui.weak(t(
                "Fn is not tested: the keyboard never sends that key to the computer.",
            ));
            if self.key_test.testing() && !self.per_key_live() {
                ui.weak(t(
                    "Keys light up green on the keyboard only with the project firmware v6 or later; here, only in the drawing.",
                ));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_list_is_split_in_pages() {
        assert_eq!(page_range(0, 0, 24), 0..0);
        assert_eq!(page_range(50, 0, 24), 0..24);
        assert_eq!(page_range(50, 2, 24), 48..50);
        assert_eq!(page_range(50, 9, 24), 50..50);
    }

    #[test]
    fn the_key_list_drops_the_oldest() {
        let mut k = KeyTest::default();
        for i in 0..=HISTORY_MAX as u16 {
            k.note(i);
        }
        assert_eq!(k.history.len(), HISTORY_MAX);
        assert_eq!(k.history[0].code, 1);
    }
}
