//! "Minigames" tab of the Extras page: GMblocK and DOOM on the keyboard screen, mirrored in the
//! window.
//! Keys come from the keyboard hook (`keyhook.rs`); frames go out via `worker::drive_game`.

use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, RichText, Vec2};
use gmk87_proto::lighting::{Lighting, Rgb, LEDS, MAX_BRIGHTNESS, PER_KEY};
use serde::{Deserialize, Serialize};

use crate::app::{GmkApp, Page};
use crate::doom::{self, Doom};
use crate::extras_page::ExtrasTab;
use crate::gmblock::Gmblock;
use crate::i18n::t;
use crate::minigame::{self, Button, Canvas, Controls, Game, Glow, Phase, Rng};
use crate::worker::{Conn, GameScreen, Request};
use crate::{board, keyhook, theme, tr};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    pub gmblock_best: u32,
    pub lights: bool,
    /// Name of the game data in use, in `doom::folder`.
    pub doom_wad: Option<String>,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            gmblock_best: 0,
            lights: true,
            doom_wad: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Title {
    Gmblock,
    Doom,
}

pub struct Arcade {
    title: Title,
    doom: Doom,
    /// The engine and the data it would use, looked up when the title is opened.
    doom_ready: Option<(bool, Option<String>)>,
    palette: Arc<minigame::Palette>,
    game: Gmblock,
    controls: Controls,
    canvas: Canvas,
    /// Last frame handed to the worker, and the window's copy.
    sent: Option<Vec<u8>>,
    texture: Option<egui::TextureHandle>,
    /// The video was asked for (a game started on this visit to the tab).
    open: bool,
    pub screen: Option<GameScreen>,
    /// Lights sent for the game (`None`: the user's own).
    glow: Option<Glow>,
    scored: bool,
}

impl Default for Arcade {
    fn default() -> Self {
        Self {
            title: Title::Gmblock,
            doom: Doom::default(),
            doom_ready: None,
            palette: Arc::new(minigame::palette()),
            game: Gmblock::new(Rng::from_clock()),
            controls: Controls::default(),
            canvas: Canvas::default(),
            sent: None,
            texture: None,
            open: false,
            screen: None,
            glow: None,
            scored: false,
        }
    }
}

impl Arcade {
    /// The game takes the keys: Windows does not get them while the app has focus.
    pub fn wants_keys(&self) -> bool {
        self.phase() == Phase::Playing
    }

    fn phase(&self) -> Phase {
        match self.title {
            Title::Gmblock => self.game.phase(),
            Title::Doom => self.doom.phase(),
        }
    }

    fn pause(&mut self, now: Instant) {
        self.game.pause(now);
        self.controls.clear();
        self.doom.pause();
    }
}

impl GmkApp {
    fn on_games_tab(&self) -> bool {
        self.page == Page::Extras && self.extras_tab == ExtrasTab::Games
    }

    pub fn game_keys(&mut self) {
        let now = Instant::now();
        for e in keyhook::drain() {
            if self.arcade.title == Title::Doom {
                self.arcade.doom.key(e.hid, e.down);
                continue;
            }
            let Some(b) = minigame::button(e.hid) else {
                continue;
            };
            let a = &mut self.arcade;
            let repeat = a.game.repeat(b);
            if let Some(b) = a.controls.key(b, e.down, now, repeat) {
                a.game.press(b, now);
            }
        }
    }

    /// Per frame: advances, sends what changed, gives screen and lights back when the tab is left.
    pub fn sync_game(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if !self.on_games_tab() || !self.keyboard_ready() {
            self.arcade.pause(now);
            self.close_game();
            return;
        }
        if !ctx.input(|i| i.focused) {
            // Without focus the hook lets the keys through: the game waits.
            self.arcade.pause(now);
        }
        if self.arcade.title == Title::Doom {
            self.sync_doom(ctx);
            self.sync_game_lights(now);
            return;
        }
        let a = &mut self.arcade;
        for b in a.controls.due(now, |b| a.game.repeat(b)) {
            a.game.press(b, now);
        }
        a.game.update(now);
        if a.game.phase() != Phase::Ready {
            a.open = true;
        }
        self.check_record();

        let a = &mut self.arcade;
        a.game.draw(&mut a.canvas, self.settings.games.gmblock_best);
        if a.sent.as_ref() != Some(&a.canvas.px) {
            if a.open {
                self.worker
                    .send(Request::GameFrame(a.canvas.px.clone(), a.palette.clone()));
            }
            let image = a.canvas.to_image();
            let pixels = egui::ColorImage::from_rgb(
                [image.width() as usize, image.height() as usize],
                image.as_raw(),
            );
            match &mut a.texture {
                Some(tex) => tex.set(pixels, egui::TextureOptions::NEAREST),
                None => {
                    a.texture =
                        Some(ctx.load_texture("minigame", pixels, egui::TextureOptions::NEAREST))
                }
            }
            a.sent = Some(a.canvas.px.clone());
        }
        self.sync_game_lights(now);

        let a = &self.arcade;
        if let Some(next) = [a.game.next_update(), a.controls.next_due()]
            .into_iter()
            .flatten()
            .min()
        {
            ctx.request_repaint_after(next.saturating_duration_since(now));
        }
    }

    /// The engine draws in its own time; here its newest frame goes to the window and the keyboard.
    fn sync_doom(&mut self, ctx: &egui::Context) {
        let a = &mut self.arcade;
        let Some(frame) = a.doom.take_frame() else {
            if a.doom.phase() == Phase::Ready {
                self.close_game();
            }
            return;
        };
        a.open = true;
        let pixels = egui::ColorImage::from_rgb([doom::SRC_W, doom::SRC_H], &frame.window);
        match &mut a.texture {
            Some(tex) => tex.set(pixels, egui::TextureOptions::LINEAR),
            None => {
                a.texture = Some(ctx.load_texture("minigame", pixels, egui::TextureOptions::LINEAR))
            }
        }
        self.worker
            .send(Request::GameFrame(frame.px, frame.palette));
    }

    fn choose_title(&mut self, title: Title) {
        self.end_game_button();
        let a = &mut self.arcade;
        a.title = title;
        a.doom_ready = None;
        a.texture = None;
        a.sent = None;
    }

    fn check_record(&mut self) {
        let a = &mut self.arcade;
        if a.game.phase() != Phase::Over {
            a.scored = false;
            return;
        }
        if a.scored {
            return;
        }
        a.scored = true;
        let score = a.game.score();
        if score > self.settings.games.gmblock_best {
            self.settings.games.gmblock_best = score;
            self.save_settings();
        }
    }

    fn sync_game_lights(&mut self, now: Instant) {
        let want = (self.arcade.open && self.settings.games.lights && self.per_key_live())
            .then(|| match self.arcade.title {
                Title::Gmblock => self.arcade.game.glow(now),
                Title::Doom => doom::GLOW,
            });
        if want == self.arcade.glow {
            return;
        }
        self.arcade.glow = want;
        self.keyboard_override = want.map(|glow| {
            let mut keys: [Rgb; LEDS] = [glow.base; LEDS];
            for key in board::keys() {
                if let Some(led) = key.led {
                    let code = self.key_code(0, key.position);
                    let used = match self.arcade.title {
                        Title::Gmblock => minigame::button(code).is_some(),
                        Title::Doom => doom::lit(code),
                    };
                    if used {
                        keys[usize::from(led)] = glow.keys;
                    }
                }
            }
            let mut s = self.settings.keyboard.clone();
            s.lights_set = true;
            let light = Lighting {
                effect: PER_KEY,
                brightness: MAX_BRIGHTNESS,
                ..Lighting::default()
            };
            s.forced = Some((light, keys));
            s
        });
        self.keyboard_dirty = true;
    }

    /// Closes the video and gives the lights back; the game goes back to the start.
    fn close_game(&mut self) {
        let a = &mut self.arcade;
        if a.open {
            self.worker.send(Request::GameEnd);
            a.open = false;
            a.screen = None;
        }
        if a.glow.take().is_some() {
            self.keyboard_override = None;
            self.keyboard_dirty = true;
        }
    }

    fn end_game_button(&mut self) {
        self.close_game();
        let a = &mut self.arcade;
        a.doom.stop();
        a.game = Gmblock::new(Rng::from_clock());
        a.controls.clear();
        a.scored = false;
    }

    pub fn games_page(&mut self, ui: &mut egui::Ui) {
        let mut title = self.arcade.title;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut title, Title::Gmblock, "GMblocK");
            ui.selectable_value(&mut title, Title::Doom, "DOOM");
            ui.weak(match title {
                Title::Gmblock => {
                    t("blocks falling on the keyboard screen; complete rows to clear them")
                }
                Title::Doom => t("the 1993 game, on the keyboard screen"),
            });
        });
        if title != self.arcade.title {
            self.choose_title(title);
        }
        ui.add_space(6.0);
        let wide = ui.available_width() >= 900.0;
        let screen_w = if wide {
            (ui.available_width() - 540.0).clamp(360.0, 720.0)
        } else {
            ui.available_width().min(720.0)
        };
        if wide {
            ui.horizontal_top(|ui| {
                self.game_screen(ui, screen_w);
                ui.add_space(16.0);
                ui.vertical(|ui| self.game_panel(ui));
            });
        } else {
            self.game_screen(ui, screen_w);
            ui.add_space(12.0);
            self.game_panel(ui);
        }
    }

    fn game_screen(&mut self, ui: &mut egui::Ui, width: f32) {
        let size = Vec2::new(
            width,
            width * gmk87_proto::DISPLAY_HEIGHT as f32 / gmk87_proto::DISPLAY_WIDTH as f32,
        );
        let frame = egui::Frame::new()
            .fill(egui::Color32::BLACK)
            .corner_radius(10.0)
            .inner_margin(10.0);
        frame.show(ui, |ui| match &self.arcade.texture {
            Some(tex) => {
                ui.add(egui::Image::new((tex.id(), size)));
            }
            None => {
                ui.allocate_space(size);
            }
        });
    }

    /// What DOOM still needs, or its data file.
    fn doom_setup(&mut self, ui: &mut egui::Ui) {
        let chosen = self.settings.games.doom_wad.as_deref();
        let (engine, wad) = self
            .arcade
            .doom_ready
            .get_or_insert_with(|| (doom::engine().is_some(), doom::wad(chosen)))
            .clone();
        if let Some(e) = &self.arcade.doom.error {
            ui.colored_label(theme::red(), tr!("DOOM stopped: {error}", error = e));
        }
        if !engine {
            ui.colored_label(
                theme::orange(),
                t("The DOOM engine (BetterGMK87-doom.exe) is not next to the app."),
            );
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let label = match &wad {
                Some(name) => {
                    ui.weak(tr!("Game data: {name}", name = name));
                    t("Change…")
                }
                None => {
                    ui.weak(t("DOOM needs the game's data, a WAD file: from your copy, from the free shareware version or from Freedoom."));
                    t("Choose the WAD file…")
                }
            };
            if ui.button(label).clicked() {
                self.pick_wad();
            }
        });
    }

    fn pick_wad(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("WAD", &["wad"])
            .pick_file()
        else {
            return;
        };
        self.end_game_button();
        self.arcade.doom_ready = None;
        match doom::import(&path) {
            Ok(name) => {
                self.settings.games.doom_wad = Some(name);
                self.save_settings();
            }
            Err(e) => self.arcade.doom.error = Some(e.to_string()),
        }
    }

    /// The main button: starts, or goes on after a pause.
    fn play(&mut self, ctx: &egui::Context) {
        if self.arcade.title == Title::Gmblock {
            return self.arcade.game.press(Button::Start, Instant::now());
        }
        if self.arcade.doom.phase() == Phase::Paused {
            return self.arcade.doom.resume();
        }
        if let Some((true, Some(wad))) = self.arcade.doom_ready.clone() {
            self.arcade.doom.start(&wad, ctx);
        }
    }

    fn game_panel(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        let is_doom = self.arcade.title == Title::Doom;
        if is_doom {
            self.doom_setup(ui);
            ui.add_space(6.0);
        }
        let can_play = !is_doom || matches!(self.arcade.doom_ready, Some((true, Some(_))));
        let phase = self.arcade.phase();
        ui.horizontal(|ui| {
            match phase {
                Phase::Ready | Phase::Over => {
                    let label = if phase == Phase::Over {
                        t("Play again")
                    } else {
                        t("Play game")
                    };
                    if ui.add_enabled(can_play, theme::primary(label)).clicked() {
                        self.play(ui.ctx());
                    }
                }
                Phase::Playing => {
                    if ui.button(t("Pause")).clicked() {
                        self.arcade.pause(now);
                    }
                }
                Phase::Paused => {
                    if ui.add(theme::primary(t("Resume"))).clicked() {
                        self.play(ui.ctx());
                    }
                }
            }
            if (self.arcade.open || phase != Phase::Ready) && ui.button(t("Quit game")).clicked() {
                self.end_game_button();
            }
        });
        ui.add_space(6.0);
        self.where_it_shows(ui);
        if phase == Phase::Playing {
            ui.weak(if is_doom {
                t("While the game runs, Windows does not get the keys (with the app in focus). P pauses and frees them; Esc is the game's menu.")
            } else {
                t("While the game runs, Windows does not get the keys (with the app in focus). Esc pauses.")
            });
        }
        ui.add_space(10.0);
        if is_doom {
            ui.weak(t("There is no sound. On the keyboard the picture has fewer details and arrives in parts."));
        } else {
            self.gmblock_score(ui, phase);
        }
        ui.add_space(10.0);

        theme::card().show(ui, |ui| {
            ui.strong(t("Controls"));
            ui.add_space(4.0);
            egui::Grid::new(("minigame_controls", is_doom))
                .num_columns(2)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    let list = if is_doom {
                        doom_controls()
                    } else {
                        gmblock_controls()
                    };
                    for (keys, what) in list {
                        ui.label(RichText::new(keys).strong());
                        ui.label(what);
                        ui.end_row();
                    }
                });
        });
        ui.add_space(8.0);
        let mut lights = self.settings.games.lights;
        if ui
            .checkbox(&mut lights, t("Light the keyboard with the game"))
            .changed()
        {
            self.settings.games.lights = lights;
            self.save_settings();
        }
        if lights && !self.per_key_live() {
            ui.weak(t(
                "The game lights need the project firmware v6 or newer.",
            ));
        }
    }

    fn gmblock_score(&self, ui: &mut egui::Ui, phase: Phase) {
        ui.label(
            RichText::new(tr!(
                "Best: {points}",
                points = self.settings.games.gmblock_best
            ))
            .strong(),
        );
        if phase != Phase::Ready {
            ui.weak(tr!(
                "Now: {points} points · level {level} · {rows} rows",
                points = self.arcade.game.score(),
                level = self.arcade.game.level(),
                rows = self.arcade.game.lines()
            ));
        }
    }

    fn where_it_shows(&self, ui: &mut egui::Ui) {
        if let Some(GameScreen::Failed(e)) = &self.arcade.screen {
            ui.colored_label(
                theme::red(),
                tr!("The video failed: {error}. Trying again…", error = e),
            );
            return;
        }
        match self.arcade.screen {
            Some(GameScreen::OnKeyboard) => {
                ui.colored_label(theme::green(), t("On the keyboard screen."));
                return;
            }
            Some(GameScreen::Idle) => {
                ui.weak(t(
                    "Idle for a while: the keyboard screen went back to its animation until the game resumes.",
                ));
                return;
            }
            _ => {}
        }
        let why = match self.conn {
            Conn::Simulated => t("Simulator: the game shows only here."),
            Conn::Project {
                video: true,
                wireless: true,
                ..
            } => t(
                "Over 2.4G the game stays in this window only: plug in the USB cable to show it on the keyboard screen.",
            ),
            Conn::Project { video: true, .. } => {
                t("It shows on the keyboard screen when the game starts.")
            }
            _ => t(
                "The keyboard screen needs the project firmware v6 or newer: for now the game stays in this window.",
            ),
        };
        if matches!(self.conn, Conn::Project { wireless: true, .. }) {
            ui.colored_label(theme::orange(), why);
        } else {
            ui.weak(why);
        }
    }
}

type ControlList = Vec<(&'static str, &'static str)>;

fn gmblock_controls() -> ControlList {
    vec![
        (t("Arrows, A or D"), t("move")),
        (t("Up arrow, W, X or knob to the right"), t("rotate")),
        (t("Z or knob to the left"), t("rotate the other way")),
        (t("Down arrow or S"), t("fall faster")),
        (t("Space or press the knob"), t("drop")),
        (t("Esc or P"), t("pause")),
        (t("Enter"), t("start")),
    ]
}

fn doom_controls() -> ControlList {
    vec![
        (t("Arrows, W or S"), t("walk and turn")),
        (t("A or D"), t("step sideways")),
        (t("Ctrl or press the knob"), t("fire")),
        (t("Space or E"), t("open doors")),
        ("Shift", t("run")),
        ("1 - 7", t("change weapon")),
        ("Tab", t("map")),
        ("Esc", t("game menu")),
        ("P", t("pause")),
    ]
}
