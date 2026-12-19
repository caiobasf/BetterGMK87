//! Monkeytype-style typing test: common words in Portuguese or English, by time or by word
//! count, with WPM, accuracy and a chart at the end. Typed text comes from the window's text
//! events, so accents typed with dead keys (ABNT2, US-International) work.

use std::collections::BTreeMap;
use std::time::Instant;

use eframe::egui::{self, pos2, vec2, Color32, FontId, Sense, Stroke};
use serde::{Deserialize, Serialize};

use crate::app::{green, red, GmkApp};
use crate::i18n::t;
use crate::{theme, tr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WordList {
    #[default]
    Portuguese,
    English,
}

impl WordList {
    fn words(self) -> &'static [&'static str] {
        match self {
            Self::Portuguese => PORTUGUESE,
            Self::English => ENGLISH,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    /// Seconds.
    Time(u16),
    /// Words.
    Words(u16),
}

impl Default for Mode {
    fn default() -> Self {
        Self::Time(30)
    }
}

/// What gets saved: the last choice and the best WPM (x10) for each language and mode.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TypingSettings {
    pub list: WordList,
    pub mode: Mode,
    pub best: BTreeMap<String, u32>,
}

fn best_key(list: WordList, mode: Mode) -> String {
    format!("{list:?} {mode:?}")
}

/// WPM and errors for each second, for the chart.
#[derive(Debug, Clone, Copy)]
struct Sample {
    wpm: f32,
    raw: f32,
    errors: u32,
}

#[derive(Debug, Clone)]
pub struct Results {
    pub wpm: f32,
    pub raw: f32,
    pub accuracy: f32,
    pub correct: u32,
    pub incorrect: u32,
    pub extra: u32,
    pub missed: u32,
    pub seconds: f32,
    samples: Vec<Sample>,
    /// Previous best (WPM), if there was one.
    pub previous_best: Option<f32>,
}

impl Results {
    pub fn is_best(&self) -> bool {
        self.previous_best.is_none_or(|b| self.wpm > b)
    }
}

/// Character counts, the way Monkeytype does it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Counts {
    /// Characters of the correct words, with the space after each one (what counts for WPM).
    word_chars: u32,
    /// Everything that was typed, including spaces (the "raw" value).
    typed: u32,
    correct: u32,
    incorrect: u32,
    extra: u32,
    missed: u32,
}

pub struct Test {
    list: WordList,
    mode: Mode,
    words: Vec<&'static str>,
    /// What was typed for each word; the last one is the current word.
    typed: Vec<String>,
    started: Option<Instant>,
    ended: Option<Results>,
    keystrokes: u32,
    errors: u32,
    samples: Vec<Sample>,
    errors_at_last_sample: u32,
    rng: u64,
    /// Last time the cursor moved (it only blinks while idle).
    moved: Instant,
}

impl Test {
    pub fn new(list: WordList, mode: Mode) -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9E37_79B9, |d| d.as_nanos() as u64)
            | 1;
        let mut test = Self {
            list,
            mode,
            words: Vec::new(),
            typed: vec![String::new()],
            started: None,
            ended: None,
            keystrokes: 0,
            errors: 0,
            samples: Vec::new(),
            errors_at_last_sample: 0,
            rng: seed,
            moved: Instant::now(),
        };
        let n = match mode {
            Mode::Words(n) => usize::from(n),
            Mode::Time(_) => 120,
        };
        test.more_words(n);
        test
    }

    fn more_words(&mut self, n: usize) {
        let list = self.list.words();
        for _ in 0..n {
            loop {
                // xorshift64
                self.rng ^= self.rng << 13;
                self.rng ^= self.rng >> 7;
                self.rng ^= self.rng << 17;
                let word = list[(self.rng % list.len() as u64) as usize];
                if self.words.last() != Some(&word) {
                    self.words.push(word);
                    break;
                }
            }
        }
    }

    fn current(&self) -> usize {
        self.typed.len() - 1
    }

    pub fn is_running(&self) -> bool {
        self.started.is_some() && self.ended.is_none()
    }

    fn elapsed(&self, now: Instant) -> f32 {
        self.started
            .map_or(0.0, |s| now.duration_since(s).as_secs_f32())
    }

    /// One typed character (a space moves on to the next word).
    fn type_char(&mut self, c: char, now: Instant) {
        if self.ended.is_some() || c.is_control() {
            return;
        }
        let i = self.current();
        if c == ' ' {
            // A space on an empty word does nothing, as in Monkeytype.
            if self.typed[i].is_empty() {
                return;
            }
            self.keystrokes += 1;
            if self.typed[i] != self.words[i] {
                self.errors += 1;
            }
            self.typed.push(String::new());
            self.moved = now;
            if let Mode::Words(n) = self.mode {
                if self.current() >= usize::from(n) {
                    self.typed.pop();
                    self.finish(now);
                }
            } else if self.current() + 40 > self.words.len() {
                self.more_words(60);
            }
            return;
        }
        if self.started.is_none() {
            self.started = Some(now);
        }
        let target: Vec<char> = self.words[i].chars().collect();
        let at = self.typed[i].chars().count();
        self.keystrokes += 1;
        if target.get(at) != Some(&c) {
            self.errors += 1;
        }
        self.typed[i].push(c);
        self.moved = now;
        // The last word, once correct, ends the test without needing the space.
        if let Mode::Words(n) = self.mode {
            if i + 1 == usize::from(n) && self.typed[i] == self.words[i] {
                self.finish(now);
            }
        }
    }

    /// Deletes one character (or the whole word, with Ctrl). Only goes back to the previous word
    /// if it was wrong.
    fn backspace(&mut self, whole: bool, now: Instant) {
        if self.ended.is_some() {
            return;
        }
        let i = self.current();
        if self.typed[i].is_empty() {
            if i > 0 && self.typed[i - 1] != self.words[i - 1] {
                self.typed.pop();
                if whole {
                    self.typed[i - 1].clear();
                }
                self.moved = now;
            }
            return;
        }
        if whole {
            self.typed[i].clear();
        } else {
            self.typed[i].pop();
        }
        self.moved = now;
    }

    fn counts(&self) -> Counts {
        let mut c = Counts::default();
        let last = self.current();
        for (i, typed) in self.typed.iter().enumerate() {
            let target: Vec<char> = self.words[i].chars().collect();
            let input: Vec<char> = typed.chars().collect();
            let done = i < last || self.ended.is_some();
            c.typed += input.len() as u32 + u32::from(i < last);
            if typed == self.words[i] && (i < last || self.ended.is_some()) {
                c.word_chars += target.len() as u32 + u32::from(i < last);
            }
            for j in 0..target.len().max(input.len()) {
                match (input.get(j), target.get(j)) {
                    (Some(a), Some(b)) if a == b => c.correct += 1,
                    (Some(_), Some(_)) => c.incorrect += 1,
                    (Some(_), None) => c.extra += 1,
                    // Missing letters only count in words already left behind.
                    (None, Some(_)) if done && i < last => c.missed += 1,
                    _ => {}
                }
            }
            if i < last {
                // The space after the word.
                c.correct += 1;
            }
        }
        c
    }

    fn wpm(chars: u32, seconds: f32) -> f32 {
        if seconds <= 0.0 {
            return 0.0;
        }
        chars as f32 / 5.0 / (seconds / 60.0)
    }

    /// Advances the clock: stores one sample per second and ends a timed test.
    fn tick(&mut self, now: Instant) {
        if !self.is_running() {
            return;
        }
        let elapsed = self.elapsed(now);
        while (self.samples.len() as f32) < elapsed.floor() {
            let s = self.samples.len() as f32 + 1.0;
            let c = self.counts();
            self.samples.push(Sample {
                wpm: Self::wpm(c.word_chars, s),
                raw: Self::wpm(c.typed, s),
                errors: self.errors - self.errors_at_last_sample,
            });
            self.errors_at_last_sample = self.errors;
        }
        if let Mode::Time(secs) = self.mode {
            if elapsed >= f32::from(secs) {
                self.finish(now);
            }
        }
    }

    fn finish(&mut self, now: Instant) {
        if self.ended.is_some() {
            return;
        }
        let seconds = match self.mode {
            Mode::Time(secs) => f32::from(secs).min(self.elapsed(now)),
            Mode::Words(_) => self.elapsed(now),
        }
        .max(0.001);
        // When stopping, the current word counts as if the space had been pressed.
        let mut c = self.counts();
        let i = self.current();
        if self.typed[i] == self.words[i] {
            c.word_chars += self.words[i].chars().count() as u32;
        }
        let accuracy = if self.keystrokes == 0 {
            0.0
        } else {
            100.0 * self.keystrokes.saturating_sub(self.errors) as f32 / self.keystrokes as f32
        };
        self.ended = Some(Results {
            wpm: Self::wpm(c.word_chars, seconds),
            raw: Self::wpm(c.typed, seconds),
            accuracy,
            correct: c.correct,
            incorrect: c.incorrect,
            extra: c.extra,
            missed: c.missed,
            seconds,
            samples: self.samples.clone(),
            previous_best: None,
        });
    }

    /// WPM right now, counting only the words already completed.
    fn live_wpm(&self, now: Instant) -> f32 {
        Self::wpm(self.counts().word_chars, self.elapsed(now))
    }
}

/// Color of each letter of the words.
fn char_color(input: Option<char>, target: Option<char>) -> Color32 {
    match (input, target) {
        (None, _) => theme::muted().gamma_multiply(0.75),
        (Some(a), Some(b)) if a == b => theme::text(),
        (Some(_), Some(_)) => red(),
        (Some(_), None) => red().gamma_multiply(0.6),
    }
}

impl GmkApp {
    pub fn typing_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let prefs = self.settings.typing.clone();
        let test = self
            .typing
            .get_or_insert_with(|| Test::new(prefs.list, prefs.mode));
        let now = Instant::now();
        test.tick(now);

        // Choices: language and mode (disabled while the test is running).
        let mut chosen = None;
        let running = test.is_running();
        ui.add_enabled_ui(!running, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (list, name) in [
                    (WordList::Portuguese, t("Português")),
                    (WordList::English, t("Inglês")),
                ] {
                    if ui.selectable_label(prefs.list == list, name).clicked() {
                        chosen = Some((list, prefs.mode));
                    }
                }
                ui.separator();
                ui.label(t("tempo"));
                for secs in [15, 30, 60, 120] {
                    let mode = Mode::Time(secs);
                    if ui
                        .selectable_label(prefs.mode == mode, secs.to_string())
                        .clicked()
                    {
                        chosen = Some((prefs.list, mode));
                    }
                }
                ui.separator();
                ui.label(t("palavras"));
                for n in [10, 25, 50, 100] {
                    let mode = Mode::Words(n);
                    if ui
                        .selectable_label(prefs.mode == mode, n.to_string())
                        .clicked()
                    {
                        chosen = Some((prefs.list, mode));
                    }
                }
            });
        });
        if let Some((list, mode)) = chosen {
            self.settings.typing.list = list;
            self.settings.typing.mode = mode;
            self.save_settings();
            self.typing = Some(Test::new(list, mode));
            return;
        }
        ui.add_space(14.0);

        let test = self.typing.as_mut().expect("criado acima");
        let restart = if test.ended.is_some() {
            results(ui, test)
        } else {
            let restart = words_area(ui, ctx, test, now);
            if test.ended.is_some() {
                // It ended this frame: save the record.
                record(test, &mut self.settings.typing);
                self.save_settings();
            }
            restart
        };
        if restart {
            let prefs = &self.settings.typing;
            self.typing = Some(Test::new(prefs.list, prefs.mode));
        }
        if self.typing.as_ref().is_some_and(Test::is_running) {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
}

/// Saves the best score and records the previous best in the result.
fn record(test: &mut Test, prefs: &mut TypingSettings) {
    let key = best_key(test.list, test.mode);
    let Some(r) = test.ended.as_mut() else {
        return;
    };
    r.previous_best = prefs.best.get(&key).map(|b| *b as f32 / 10.0);
    // A test with nothing correct never becomes a record.
    if r.wpm > 0.0 && r.is_best() {
        prefs.best.insert(key, (r.wpm * 10.0).round() as u32);
    }
}

/// The words, the cursor and the typing. Returns whether the user asked for another test (Tab or
/// Esc).
fn words_area(ui: &mut egui::Ui, ctx: &egui::Context, test: &mut Test, now: Instant) -> bool {
    let font = FontId::monospace(26.0);
    let width = ui.available_width().min(980.0);
    let cw = ui
        .painter()
        .layout_no_wrap("mmmmmmmmmm".into(), font.clone(), Color32::WHITE)
        .size()
        .x
        / 10.0;
    let line_h = 42.0;

    // Top line: countdown and WPM.
    ui.horizontal(|ui| {
        let accent = egui::RichText::new(match test.mode {
            Mode::Time(secs) => {
                let left = (f32::from(secs) - test.elapsed(now)).ceil().max(0.0);
                format!("{left:.0}")
            }
            Mode::Words(n) => format!("{}/{n}", test.current()),
        })
        .font(theme::legend(26.0))
        .color(theme::accent());
        ui.label(accent);
        if test.is_running() {
            ui.add_space(16.0);
            ui.label(
                egui::RichText::new(format!("{:.0} wpm", test.live_wpm(now)))
                    .font(theme::legend(18.0))
                    .color(theme::muted()),
            );
        }
    });
    ui.add_space(6.0);

    // Wraps the words into lines and shows three: the previous, the current and the next.
    let current = test.current();
    let mut lines: Vec<Vec<(usize, f32)>> = vec![Vec::new()];
    let mut x = 0.0;
    let mut current_line = 0;
    for (i, word) in test.words.iter().enumerate() {
        let typed = test.typed.get(i).map_or(0, |s| s.chars().count());
        let len = word.chars().count().max(typed) as f32 * cw;
        if x > 0.0 && x + len > width {
            lines.push(Vec::new());
            x = 0.0;
        }
        lines.last_mut().expect("uma linha").push((i, x));
        if i == current {
            current_line = lines.len() - 1;
        }
        x += len + cw;
        if lines.len() > current_line + 3 && i > current {
            break;
        }
    }
    let first = current_line.saturating_sub(1);

    let (rect, response) = ui.allocate_exact_size(vec2(width, line_h * 3.0), Sense::click());
    let id = response.id;
    let focused = ui.memory(|m| m.has_focus(id));
    if response.clicked()
        || (!focused && test.started.is_none() && !ui.memory(|m| m.focused().is_some()))
    {
        ui.memory_mut(|m| m.request_focus(id));
    }
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }

    let painter = ui.painter_at(rect);
    let dim = if focused { 1.0 } else { 0.35 };
    for (row, line) in lines.iter().skip(first).take(3).enumerate() {
        let y = rect.top() + row as f32 * line_h + line_h / 2.0;
        for &(i, wx) in line {
            let target: Vec<char> = test.words[i].chars().collect();
            let input: Vec<char> = test
                .typed
                .get(i)
                .map_or(Vec::new(), |s| s.chars().collect());
            let n = target.len().max(input.len());
            for j in 0..n {
                let ch = input.get(j).or(target.get(j)).copied().unwrap_or(' ');
                let color = char_color(input.get(j).copied(), target.get(j).copied());
                painter.text(
                    pos2(rect.left() + wx + j as f32 * cw, y),
                    egui::Align2::LEFT_CENTER,
                    ch.to_string(),
                    font.clone(),
                    color.gamma_multiply(dim),
                );
            }
            // A word left behind with an error: underlined.
            if i < current && input != target {
                let base = y + line_h * 0.32;
                painter.line_segment(
                    [
                        pos2(rect.left() + wx, base),
                        pos2(rect.left() + wx + n as f32 * cw, base),
                    ],
                    Stroke::new(2.0, red().gamma_multiply(0.7 * dim)),
                );
            }
            if i == current && focused {
                // Cursor: blinks only while idle.
                let still = now.duration_since(test.moved).as_secs_f32();
                let on = still < 0.5 || ((still * 2.0) as u32).is_multiple_of(2);
                if on {
                    let cx = rect.left() + wx + input.len() as f32 * cw;
                    painter.line_segment(
                        [pos2(cx, y - line_h * 0.32), pos2(cx, y + line_h * 0.32)],
                        Stroke::new(2.5, theme::accent()),
                    );
                }
            }
        }
    }
    if !focused {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            t("Clique aqui para digitar"),
            theme::legend(18.0),
            theme::text(),
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    ui.add_space(16.0);
    let mut restart = false;
    ui.horizontal(|ui| {
        if ui.button(t("Recomeçar")).clicked() {
            restart = true;
        }
        ui.weak(t(
            "Tab ou Esc: novo teste · Ctrl+Backspace: apaga a palavra",
        ));
    });

    if focused {
        let events = ctx.input(|i| i.events.clone());
        for event in events {
            match event {
                egui::Event::Text(text) => {
                    for c in text.chars() {
                        test.type_char(c, Instant::now());
                    }
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => match key {
                    egui::Key::Backspace => test.backspace(modifiers.ctrl, Instant::now()),
                    egui::Key::Tab | egui::Key::Escape => restart = true,
                    _ => {}
                },
                _ => {}
            }
        }
    }
    restart
}

/// Test result. Returns whether the user asked for the next test.
fn results(ui: &mut egui::Ui, test: &Test) -> bool {
    let Some(r) = test.ended.clone() else {
        return false;
    };
    let big = |ui: &mut egui::Ui, label: &str, value: String| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(label)
                    .font(theme::legend(18.0))
                    .color(theme::muted()),
            );
            ui.label(
                egui::RichText::new(value)
                    .font(theme::legend(52.0))
                    .color(theme::accent()),
            );
        });
    };
    ui.horizontal_top(|ui| {
        big(ui, "wpm", format!("{:.0}", r.wpm));
        ui.add_space(30.0);
        big(ui, t("precisão"), format!("{:.0}%", r.accuracy));
        ui.add_space(30.0);
        ui.vertical(|ui| {
            ui.add_space(8.0);
            if r.wpm > 0.0 && r.is_best() {
                ui.colored_label(green(), t("Novo recorde!"));
            } else if let Some(b) = r.previous_best {
                ui.weak(tr!("recorde: {wpm} wpm", wpm = format!("{b:.0}")));
            }
        });
    });
    ui.add_space(10.0);
    chart(ui, &r.samples);
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        let stat = |ui: &mut egui::Ui, label: &str, value: String| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(label).color(theme::muted()));
                ui.label(egui::RichText::new(value).font(theme::legend(24.0)));
            });
            ui.add_space(26.0);
        };
        let mode = match test.mode {
            Mode::Time(s) => tr!("tempo {n}", n = s),
            Mode::Words(n) => tr!("palavras {n}", n = n),
        };
        let list = match test.list {
            WordList::Portuguese => t("português"),
            WordList::English => t("inglês"),
        };
        stat(ui, t("teste"), format!("{mode} · {list}"));
        stat(ui, "raw", format!("{:.0}", r.raw));
        stat(
            ui,
            t("caracteres"),
            format!("{}/{}/{}/{}", r.correct, r.incorrect, r.extra, r.missed),
        );
        stat(ui, t("tempo"), format!("{:.0}s", r.seconds));
    });
    ui.weak(t("caracteres: certos / errados / a mais / faltando"));
    ui.add_space(12.0);
    let next = ui.add(theme::primary(t("Próximo teste"))).clicked();
    let keys = ui.input(|i| i.key_pressed(egui::Key::Tab) || i.key_pressed(egui::Key::Enter));
    next || keys
}

/// WPM (solid line), raw (faint line) and errors (red dots) for each second.
fn chart(ui: &mut egui::Ui, samples: &[Sample]) {
    let width = ui.available_width().min(980.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 150.0), Sense::hover());
    let painter = ui.painter_at(rect.expand(4.0));
    painter.rect_filled(rect, 6.0, theme::panel());
    if samples.len() < 2 {
        return;
    }
    let inner = rect.shrink2(vec2(36.0, 14.0));
    let top = samples
        .iter()
        .map(|s| s.wpm.max(s.raw))
        .fold(10.0f32, f32::max)
        * 1.15;
    let at = |i: usize, v: f32| {
        pos2(
            inner.left() + inner.width() * i as f32 / (samples.len() - 1) as f32,
            inner.bottom() - inner.height() * (v / top).clamp(0.0, 1.0),
        )
    };
    for k in 0..=3 {
        let v = top * k as f32 / 3.0;
        let y = at(0, v).y;
        painter.line_segment(
            [pos2(inner.left(), y), pos2(inner.right(), y)],
            Stroke::new(1.0, theme::line()),
        );
        painter.text(
            pos2(rect.left() + 6.0, y),
            egui::Align2::LEFT_CENTER,
            format!("{v:.0}"),
            FontId::proportional(11.0),
            theme::muted(),
        );
    }
    let raw: Vec<_> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| at(i, s.raw))
        .collect();
    painter.add(egui::Shape::line(raw, Stroke::new(1.5, theme::muted())));
    let wpm: Vec<_> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| at(i, s.wpm))
        .collect();
    painter.add(egui::Shape::line(wpm, Stroke::new(2.5, theme::accent())));
    for (i, s) in samples.iter().enumerate() {
        if s.errors > 0 {
            let p = at(i, s.raw);
            let r = 2.0 + (s.errors.min(4) as f32);
            painter.circle_filled(p, r, red());
        }
    }
}

/// Common Portuguese words.
const PORTUGUESE: &[&str] = &[
    "de",
    "a",
    "o",
    "que",
    "e",
    "do",
    "da",
    "em",
    "um",
    "para",
    "é",
    "com",
    "não",
    "uma",
    "os",
    "no",
    "se",
    "na",
    "por",
    "mais",
    "as",
    "dos",
    "como",
    "mas",
    "foi",
    "ao",
    "ele",
    "das",
    "tem",
    "seu",
    "sua",
    "ou",
    "ser",
    "quando",
    "muito",
    "há",
    "nos",
    "já",
    "está",
    "eu",
    "também",
    "só",
    "pelo",
    "pela",
    "até",
    "isso",
    "ela",
    "entre",
    "era",
    "depois",
    "sem",
    "mesmo",
    "aos",
    "ter",
    "seus",
    "quem",
    "nas",
    "me",
    "esse",
    "eles",
    "estão",
    "você",
    "tinha",
    "foram",
    "essa",
    "nem",
    "suas",
    "meu",
    "minha",
    "numa",
    "elas",
    "havia",
    "seja",
    "qual",
    "será",
    "nós",
    "tenho",
    "lhe",
    "deles",
    "essas",
    "esses",
    "este",
    "fosse",
    "dele",
    "vocês",
    "nosso",
    "nossa",
    "casa",
    "tempo",
    "ano",
    "dia",
    "vez",
    "homem",
    "coisa",
    "vida",
    "mundo",
    "parte",
    "lugar",
    "trabalho",
    "cidade",
    "país",
    "forma",
    "caso",
    "grupo",
    "governo",
    "problema",
    "ponto",
    "mão",
    "água",
    "olho",
    "nome",
    "família",
    "palavra",
    "noite",
    "história",
    "pessoa",
    "momento",
    "lado",
    "terra",
    "porta",
    "cabeça",
    "amigo",
    "livro",
    "rua",
    "escola",
    "carro",
    "fim",
    "mãe",
    "pai",
    "filho",
    "amor",
    "questão",
    "sistema",
    "jogo",
    "programa",
    "empresa",
    "tarde",
    "manhã",
    "semana",
    "mês",
    "hora",
    "bom",
    "grande",
    "novo",
    "primeiro",
    "outro",
    "último",
    "longo",
    "pequeno",
    "próprio",
    "certo",
    "alto",
    "melhor",
    "possível",
    "fazer",
    "dizer",
    "poder",
    "ir",
    "ver",
    "dar",
    "saber",
    "querer",
    "chegar",
    "passar",
    "ficar",
    "deixar",
    "parecer",
    "levar",
    "começar",
    "conhecer",
    "viver",
    "sentir",
    "pensar",
    "falar",
    "olhar",
    "entrar",
    "voltar",
    "trazer",
    "escrever",
    "perder",
    "achar",
    "sair",
    "abrir",
    "ouvir",
    "aqui",
    "agora",
    "ainda",
    "sempre",
    "nunca",
    "hoje",
    "onde",
    "assim",
    "bem",
    "então",
    "lá",
    "porque",
    "antes",
    "logo",
    "tanto",
    "cada",
    "todo",
    "tudo",
    "nada",
    "algo",
    "alguém",
    "ninguém",
    "teclado",
    "tela",
    "luz",
    "música",
    "café",
    "janela",
    "caminho",
    "mesa",
    "papel",
    "verde",
    "azul",
    "rápido",
    "devagar",
    "feliz",
    "fácil",
    "difícil",
];

/// Common English words.
const ENGLISH: &[&str] = &[
    "the", "be", "of", "and", "a", "to", "in", "he", "have", "it", "that", "for", "they", "with",
    "as", "not", "on", "she", "at", "by", "this", "we", "you", "do", "but", "from", "or", "which",
    "one", "would", "all", "will", "there", "say", "who", "make", "when", "can", "more", "if",
    "no", "man", "out", "other", "so", "what", "time", "up", "go", "about", "than", "into",
    "could", "state", "only", "new", "year", "some", "take", "come", "these", "know", "see", "use",
    "get", "like", "then", "first", "any", "work", "now", "may", "such", "give", "over", "think",
    "most", "even", "find", "day", "also", "after", "way", "many", "must", "look", "before",
    "great", "back", "through", "long", "where", "much", "should", "well", "people", "down", "own",
    "just", "because", "good", "each", "those", "feel", "seem", "how", "high", "too", "place",
    "little", "world", "very", "still", "nation", "hand", "old", "life", "tell", "write", "become",
    "here", "show", "house", "both", "between", "need", "mean", "call", "develop", "under", "last",
    "right", "move", "thing", "general", "school", "never", "same", "another", "begin", "while",
    "number", "part", "turn", "real", "leave", "might", "want", "point", "form", "off", "child",
    "few", "small", "since", "against", "ask", "late", "home", "interest", "large", "person",
    "end", "open", "public", "follow", "during", "present", "without", "again", "hold", "govern",
    "around", "possible", "head", "consider", "word", "program", "problem", "however", "lead",
    "system", "set", "order", "eye", "plan", "run", "keep", "face", "fact", "group", "play",
    "stand", "increase", "early", "course", "change", "help", "line", "keyboard", "screen",
    "light", "music", "coffee", "window", "road", "table", "paper", "green", "blue", "quick",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn test_with(words: &[&'static str], mode: Mode) -> Test {
        let mut t = Test::new(WordList::English, mode);
        t.words = words.to_vec();
        t
    }

    fn type_str(t: &mut Test, s: &str) {
        for c in s.chars() {
            t.type_char(c, Instant::now());
        }
    }

    #[test]
    fn perfect_words_test_finishes_on_the_last_letter() {
        let mut t = test_with(&["the", "be", "of"], Mode::Words(3));
        type_str(&mut t, "the be of");
        let r = t.ended.clone().expect("terminou");
        assert_eq!(r.accuracy, 100.0);
        assert_eq!((r.incorrect, r.extra, r.missed), (0, 0, 0));
        // 3 + 1 + 2 + 1 + 2 = 9 correct characters, spaces included.
        assert_eq!(r.correct, 9);
    }

    #[test]
    fn mistakes_extra_and_missed_letters_are_counted() {
        let mut t = test_with(&["the", "be", "of", "and"], Mode::Words(4));
        type_str(&mut t, "tha bee o ");
        let c = t.counts();
        assert_eq!(c.incorrect, 1); // "a" in place of "e"
        assert_eq!(c.extra, 1); // the second "e" of "bee"
        assert_eq!(c.missed, 1); // the "f" of "of"
        assert_eq!(c.word_chars, 0);
        assert!(t.errors >= 3);
    }

    #[test]
    fn backspace_goes_back_only_to_a_wrong_word() {
        let mut t = test_with(&["the", "be", "of"], Mode::Words(3));
        type_str(&mut t, "the ");
        t.backspace(false, Instant::now());
        assert_eq!(t.current(), 1, "palavra certa fica para trás");
        type_str(&mut t, "bx ");
        t.backspace(false, Instant::now());
        assert_eq!(t.current(), 1, "volta para a palavra errada");
        t.backspace(true, Instant::now());
        assert!(t.typed[1].is_empty());
    }

    #[test]
    fn accents_count_as_one_letter() {
        let mut t = test_with(&["você", "é"], Mode::Words(2));
        type_str(&mut t, "você é");
        let r = t.ended.clone().expect("terminou");
        assert_eq!(r.incorrect, 0);
        assert_eq!(r.correct, 6);
    }

    #[test]
    fn word_lists_have_no_blanks() {
        for list in [PORTUGUESE, ENGLISH] {
            assert!(list.len() >= 200);
            assert!(list.iter().all(|w| !w.is_empty() && !w.contains(' ')));
        }
    }
}
