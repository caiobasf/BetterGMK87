//! "Minigames" tab of the Extras page: GMblocK, played with the real keyboard and shown on its
//! screen (and mirrored in the window).
//!
//! The game runs here, in the window thread: the keys come from the keyboard hook
//! (`keyhook.rs`), which swallows them while the game runs with the app in focus; each frame
//! goes to the worker, which sends it through the video (`worker::drive_game`). The video only
//! opens when the first game starts, and closes when the tab is left.

use std::time::Instant;

use eframe::egui::{self, RichText, Vec2};
use gmk87_proto::lighting::{Lighting, Rgb, LEDS, MAX_BRIGHTNESS, PER_KEY};
use serde::{Deserialize, Serialize};

use crate::app::{GmkApp, Page};
use crate::extras_page::ExtrasTab;
use crate::gmblock::Gmblock;
use crate::i18n::t;
use crate::minigame::{self, Button, Canvas, Controls, Game, Glow, Phase, Rng};
use crate::worker::{Conn, GameScreen, Request};
use crate::{board, keyhook, theme, tr};

/// What is kept between runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    /// Best GMblocK score.
    pub gmblock_best: u32,
    /// Light the keyboard along with the game.
    pub lights: bool,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            gmblock_best: 0,
            lights: true,
        }
    }
}

/// The game in progress and what was already sent.
pub struct Arcade {
    game: Gmblock,
    controls: Controls,
    canvas: Canvas,
    /// Last frame handed to the worker, and the window's copy.
    sent: Option<Vec<u8>>,
    texture: Option<egui::TextureHandle>,
    /// The video was asked for (a game started on this visit to the tab).
    open: bool,
    /// Where the worker says the game is showing.
    pub screen: Option<GameScreen>,
    /// Lights sent for the game (`None`: the user's own).
    glow: Option<Glow>,
    /// The end of this game was already checked against the record.
    scored: bool,
}

impl Default for Arcade {
    fn default() -> Self {
        Self {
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
    /// The game takes the keys (Windows does not get them, with the app in focus).
    pub fn wants_keys(&self) -> bool {
        self.game.phase() == Phase::Playing
    }
}

impl GmkApp {
    fn on_games_tab(&self) -> bool {
        self.page == Page::Extras && self.extras_tab == ExtrasTab::Games
    }

    /// Keys from the hook, while the tab is open.
    pub fn game_keys(&mut self) {
        let now = Instant::now();
        for e in keyhook::drain() {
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

    /// Runs every frame: advances the game, sends what changed and gives the screen and the
    /// lights back when the tab is left.
    pub fn sync_game(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if !self.on_games_tab() || !self.keyboard_ready() {
            self.arcade.game.pause(now);
            self.arcade.controls.clear();
            self.close_game();
            return;
        }
        if !ctx.input(|i| i.focused) {
            // Without focus the hook lets the keys through: the game waits.
            self.arcade.game.pause(now);
            self.arcade.controls.clear();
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
                self.worker.send(Request::GameFrame(a.canvas.px.clone()));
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

    /// At the end of a game, a better score becomes the record.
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

    /// Lights of the game: the game's keys in one color, the rest in another.
    fn sync_game_lights(&mut self, now: Instant) {
        let want = (self.arcade.open && self.settings.games.lights && self.per_key_live())
            .then(|| self.arcade.game.glow(now));
        if want == self.arcade.glow {
            return;
        }
        self.arcade.glow = want;
        self.keyboard_override = want.map(|glow| {
            let mut keys: [Rgb; LEDS] = [glow.base; LEDS];
            for key in board::keys() {
                if let Some(led) = key.led {
                    if minigame::button(self.key_code(0, key.position)).is_some() {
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
        a.game = Gmblock::new(Rng::from_clock());
        a.controls.clear();
        a.scored = false;
    }

    pub fn games_page(&mut self, ui: &mut egui::Ui) {
        theme::section(
            ui,
            "GMblocK",
            t("blocos que caem na tela do teclado; complete linhas para apagá-las"),
        );
        ui.add_space(6.0);
        let wide = ui.available_width() >= 900.0;
        let screen_w = if wide {
            (ui.available_width() - 340.0).clamp(360.0, 720.0)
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

    /// The keyboard screen, enlarged.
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

    /// Where it shows, the buttons, the record and the controls.
    fn game_panel(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        let phase = self.arcade.game.phase();
        ui.horizontal(|ui| {
            match phase {
                Phase::Ready | Phase::Over => {
                    let label = if phase == Phase::Over {
                        t("Jogar de novo")
                    } else {
                        t("Jogar")
                    };
                    if ui.add(theme::primary(label)).clicked() {
                        self.arcade.game.press(Button::Start, now);
                    }
                }
                Phase::Playing => {
                    if ui.button(t("Pausar")).clicked() {
                        self.arcade.game.pause(now);
                    }
                }
                Phase::Paused => {
                    if ui.add(theme::primary(t("Continuar"))).clicked() {
                        self.arcade.game.press(Button::Start, now);
                    }
                }
            }
            if self.arcade.open && ui.button(t("Encerrar")).clicked() {
                self.end_game_button();
            }
        });
        ui.add_space(6.0);
        self.where_it_shows(ui);
        if phase == Phase::Playing {
            ui.weak(t(
                "Enquanto o jogo corre, o Windows não recebe as teclas (com o app em foco). Esc pausa.",
            ));
        }
        ui.add_space(10.0);

        ui.label(
            RichText::new(tr!(
                "Recorde: {pontos}",
                pontos = self.settings.games.gmblock_best
            ))
            .strong(),
        );
        if phase != Phase::Ready {
            ui.weak(tr!(
                "Agora: {pontos} pontos · nível {nivel} · {linhas} linhas",
                pontos = self.arcade.game.score(),
                nivel = self.arcade.game.level(),
                linhas = self.arcade.game.lines()
            ));
        }
        ui.add_space(10.0);

        theme::card().show(ui, |ui| {
            ui.strong(t("Controles"));
            ui.add_space(4.0);
            egui::Grid::new("controles_minigame")
                .num_columns(2)
                .spacing([14.0, 4.0])
                .show(ui, |ui| {
                    for (keys, what) in [
                        (t("Setas, A ou D"), t("mover")),
                        (
                            t("Seta para cima, W, X ou botão para a direita"),
                            t("girar"),
                        ),
                        (
                            t("Z ou botão para a esquerda"),
                            t("girar para o outro lado"),
                        ),
                        (t("Seta para baixo ou S"), t("descer mais rápido")),
                        (t("Espaço ou apertar o botão"), t("derrubar")),
                        (t("Esc ou P"), t("pausar")),
                        (t("Enter"), t("começar")),
                    ] {
                        ui.label(RichText::new(keys).strong());
                        ui.label(what);
                        ui.end_row();
                    }
                });
        });
        ui.add_space(8.0);
        let mut lights = self.settings.games.lights;
        if ui
            .checkbox(&mut lights, t("Acender o teclado com o jogo"))
            .changed()
        {
            self.settings.games.lights = lights;
            self.save_settings();
        }
        if lights && !self.per_key_live() {
            ui.weak(t(
                "As luzes do jogo precisam do firmware do projeto v6 ou mais novo.",
            ));
        }
    }

    /// Whether the game is on the keyboard's screen, and why not.
    fn where_it_shows(&self, ui: &mut egui::Ui) {
        if let Some(GameScreen::Failed(e)) = &self.arcade.screen {
            ui.colored_label(
                theme::red(),
                tr!("O vídeo falhou: {erro}. Tentando de novo…", erro = e),
            );
            return;
        }
        match self.arcade.screen {
            Some(GameScreen::OnKeyboard) => {
                ui.colored_label(theme::green(), t("Na tela do teclado."));
                return;
            }
            Some(GameScreen::Idle) => {
                ui.weak(t(
                    "Parado há um tempo: a tela do teclado voltou à animação até o jogo continuar.",
                ));
                return;
            }
            _ => {}
        }
        let why = match self.conn {
            Conn::Simulated => t("Simulador: o jogo aparece só aqui."),
            Conn::Project {
                video: true,
                wireless: true,
                ..
            } => t(
                "Pelo 2.4G o jogo fica só nesta janela: ligue o cabo USB para ele aparecer na tela do teclado.",
            ),
            Conn::Project { video: true, .. } => {
                t("Aparece na tela do teclado quando o jogo começar.")
            }
            _ => t(
                "A tela do teclado precisa do firmware do projeto v6 ou mais novo: por enquanto o jogo fica só nesta janela.",
            ),
        };
        ui.weak(why);
    }
}
