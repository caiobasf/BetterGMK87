//! "Hooks" page: a store of automatic actions, in rows by kind. Only one is in use at a time:
//! adding another replaces it.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Vec2};
use serde::{Deserialize, Serialize};

use crate::app::{green, orange, red, texture, GmkApp, Message};
use crate::claude::{
    ClaudeState, ScreenChoice, MAX_MIN_INTERVAL_S, MAX_STATUS_MINUTES, MIN_STATUS_MINUTES,
};
use crate::i18n::t;
use crate::mascot::{Scene, DELAY_MS, FRAMES};
use crate::tr;
use crate::worker::Request;
use crate::{hooks, statusline};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HookKind {
    /// Switches the screen as Claude Code works, via its hooks in `~/.claude/settings.json`.
    Claude,
    /// Claude Code's usage drawn on the keyboard screen (its status line).
    Status,
    /// The song playing in Spotify, as live video ([`crate::nowplaying`]).
    Spotify,
    /// Not available: needs Discord's local API.
    Discord,
}

impl HookKind {
    fn name(self) -> &'static str {
        match self {
            Self::Claude => t("Claude Code"),
            Self::Status => t("Status screen"),
            Self::Spotify => "Spotify",
            Self::Discord => "Discord",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Claude => t("Switches the screen as Claude Code's state changes."),
            Self::Status => t("Claude Code session usage drawn on the keyboard screen."),
            Self::Spotify => t("The song playing on Spotify, with the cover and the playback line."),
            Self::Discord => t("The call you are in and who is in it."),
        }
    }

    /// The ones that exist. The first wins when an old version left several installed.
    const AVAILABLE: [Self; 3] = [Self::Claude, Self::Status, Self::Spotify];

    fn coming(self) -> bool {
        self == Self::Discord
    }
}

/// The hook in use: the chosen one while it is installed, else any installed one.
fn in_use(chosen: Option<HookKind>, installed: impl Fn(HookKind) -> bool) -> Option<HookKind> {
    chosen
        .filter(|&k| installed(k))
        .or_else(|| HookKind::AVAILABLE.into_iter().find(|&k| installed(k)))
}

const STORE: [(&str, &[HookKind]); 5] = [
    ("Code", &[HookKind::Claude, HookKind::Status]),
    ("System", &[]),
    ("Media", &[HookKind::Spotify]),
    ("Social", &[HookKind::Discord]),
    ("Others", &[]),
];

const CARD: Vec2 = Vec2::new(272.0, 246.0);
const DEMO: Vec2 = Vec2::new(240.0, 135.0);
/// A character in the picker: the screen at half size.
const CLAWD: Vec2 = Vec2::new(120.0, 67.5);

/// Card demo screens, made once; animated ones swap their texture.
pub struct HookDemos {
    /// The frame each scene of Clawd shows now, in the order of `Scene::ALL`.
    claude: Vec<(usize, egui::TextureHandle)>,
    status: egui::TextureHandle,
    spotify: egui::TextureHandle,
    spotify_second: u64,
    discord: egui::TextureHandle,
}

impl HookDemos {
    fn new(ctx: &egui::Context) -> Self {
        let claude = Scene::ALL
            .into_iter()
            .map(|s| (0, texture(ctx, s.file_name(), &s.frame(0))))
            .collect();
        let now = chrono::Local::now();
        let hours = |h: i64| Some(now.timestamp() + h * 3600);
        let usage = crate::status::Usage {
            context_pct: Some(42.0),
            five_hour_pct: Some(63.0),
            five_hour_resets: hours(2),
            seven_day_pct: Some(28.0),
            seven_day_resets: hours(70),
            model: Some("Opus".into()),
        };
        Self {
            claude,
            status: texture(ctx, "demo_status", &crate::status::render(&usage, now)),
            spotify: texture(
                ctx,
                "demo_spotify",
                &crate::nowplaying::render(&crate::nowplaying::sample(0.0)),
            ),
            spotify_second: 0,
            discord: texture(ctx, "demo_discord", &discord_demo()),
        }
    }

    fn clawd(&mut self, scene: Scene, t: f64) -> &egui::TextureHandle {
        let i = (t * 1000.0 / f64::from(DELAY_MS)) as usize % FRAMES;
        let (shown, tex) = &mut self.claude[scene as usize];
        if *shown != i {
            *shown = i;
            let img = scene.frame(i);
            let size = [img.width() as usize, img.height() as usize];
            tex.set(
                egui::ColorImage::from_rgb(size, img.as_raw()),
                egui::TextureOptions::NEAREST,
            );
        }
        tex
    }

    fn frame(&mut self, kind: HookKind, t: f64) -> &egui::TextureHandle {
        match kind {
            // One character after the other, two loops of each.
            HookKind::Claude => {
                let turn = (t * 1000.0 / f64::from(DELAY_MS)) as usize / (2 * FRAMES);
                self.clawd(Scene::ALL[turn % Scene::ALL.len()], t)
            }
            HookKind::Status => &self.status,
            HookKind::Spotify => {
                let second = t as u64;
                if second != self.spotify_second {
                    self.spotify_second = second;
                    let img = crate::nowplaying::render(&crate::nowplaying::sample(t));
                    let size = [img.width() as usize, img.height() as usize];
                    self.spotify.set(
                        egui::ColorImage::from_rgb(size, img.as_raw()),
                        egui::TextureOptions::NEAREST,
                    );
                }
                &self.spotify
            }
            HookKind::Discord => &self.discord,
        }
    }
}

impl GmkApp {
    /// The hook in use first; a card's settings slide up over the page.
    pub fn hooks_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let page = ui.available_rect_before_wrap();
        let open = ctx.animate_bool_with_time(
            egui::Id::unique("hook_settings"),
            self.hook_open.is_some(),
            0.25,
        );
        if self.hook_demos.is_none() {
            self.hook_demos = Some(HookDemos::new(ctx));
        }
        if open < 1.0 {
            egui::ScrollArea::vertical()
                .id_salt("hooks_store")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let used: Vec<HookKind> = self.settings.hook.into_iter().collect();
                    self.hook_row(ui, t("Hook in use"), &used, t("No hook in use"));
                    for (title, kinds) in STORE {
                        self.hook_row(ui, t(title), kinds, t("Coming soon"));
                    }
                });
            ctx.request_repaint_after(std::time::Duration::from_millis(u64::from(DELAY_MS) / 2));
        }
        if open > 0.0 {
            self.hook_settings(ui, page, open, ctx);
        }
    }

    fn hook_installed(&self, kind: HookKind) -> bool {
        match kind {
            HookKind::Claude => matches!(
                self.hooks_status,
                Ok(hooks::Status::Installed | hooks::Status::Outdated)
            ),
            HookKind::Status => matches!(
                self.statusline_status,
                Ok(statusline::Status::Installed | statusline::Status::Outdated)
            ),
            HookKind::Spotify => self.settings.spotify,
            HookKind::Discord => false,
        }
    }

    /// Cards scroll sideways when they do not fit; without cards, `empty` shows in a dashed card.
    fn hook_row(&mut self, ui: &mut egui::Ui, title: &str, kinds: &[HookKind], empty: &str) {
        ui.label(egui::RichText::new(title).font(crate::theme::legend(17.0)));
        ui.add_space(8.0);
        egui::ScrollArea::horizontal()
            .id_salt(("hooks_row", title))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    if kinds.is_empty() {
                        empty_card(ui, empty);
                    }
                    for &kind in kinds {
                        self.hook_card(ui, kind);
                    }
                });
            });
        ui.add_space(22.0);
    }

    /// The button installs the hook and opens its settings; the card in use opens them on click.
    fn hook_card(&mut self, ui: &mut egui::Ui, kind: HookKind) {
        let used = self.settings.hook == Some(kind);
        let coming = kind.coming();
        let sense = if used {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(CARD, sense);
        let hovered = response.hovered() && used;
        let time = self.clock.elapsed().as_secs_f64();
        let demo_tex = self.hook_demos.as_mut().map(|d| d.frame(kind, time).id());
        let p = ui.painter();
        p.rect_filled(
            rect,
            10.0,
            if hovered {
                crate::theme::raised()
            } else {
                crate::theme::panel()
            },
        );
        let inner = rect.shrink(16.0);
        p.text(
            inner.left_top(),
            egui::Align2::LEFT_TOP,
            kind.name(),
            crate::theme::legend(16.0),
            crate::theme::text(),
        );
        let demo = egui::Rect::from_min_size(
            egui::pos2(rect.center().x - DEMO.x / 2.0, inner.top() + 30.0),
            DEMO,
        );
        p.rect_filled(demo.expand(1.0), 4.0, Color32::BLACK);
        if let Some(id) = demo_tex {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            let tint = if coming {
                Color32::from_gray(120)
            } else {
                Color32::WHITE
            };
            p.image(id, demo, uv, tint);
        }
        let button = egui::Rect::from_min_size(
            egui::pos2(inner.left(), inner.bottom() - 28.0),
            Vec2::new(110.0, 28.0),
        );
        let response = response.on_hover_text(kind.description());
        if coming {
            p.text(
                button.left_center(),
                egui::Align2::LEFT_CENTER,
                t("Coming soon"),
                egui::FontId::proportional(13.5),
                crate::theme::muted(),
            );
        } else if used {
            let at = button.left_center();
            p.circle_filled(at + Vec2::new(5.0, 0.0), 3.5, green());
            p.text(
                at + Vec2::new(14.0, 0.0),
                egui::Align2::LEFT_CENTER,
                t("In use"),
                egui::FontId::proportional(13.5),
                crate::theme::text(),
            );
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.open_hook(kind);
            }
        } else {
            let other = self.settings.hook;
            let text = if other.is_some() {
                t("Use this one")
            } else {
                t("Add")
            };
            // `place` leaves the row's cursor alone; `put` would draw the next card over this one.
            let mut add = ui.place(button, crate::theme::primary(text));
            if let Some(other) = other {
                add = add.on_hover_text(tr!(
                    "Replaces {name}: only one hook runs at a time.",
                    name = other.name()
                ));
            }
            if add.clicked() && self.use_hook(kind) {
                self.open_hook(kind);
            }
        }
    }

    /// Installs or removes one hook. Returns whether it worked (`message` tells why not).
    fn change_hook(&mut self, kind: HookKind, install: bool) -> bool {
        match kind {
            HookKind::Claude => self.change_hooks(install),
            HookKind::Status => self.change_statusline(install),
            HookKind::Spotify => {
                self.set_spotify(install);
                true
            }
            HookKind::Discord => false,
        }
    }

    /// Installs `kind` and takes out the others. If it does not install, nothing else changes.
    fn use_hook(&mut self, kind: HookKind) -> bool {
        self.message = None;
        if !self.change_hook(kind, true) {
            return false;
        }
        let installed = self.message.take();
        self.settings.hook = Some(kind);
        let mut removed = true;
        for other in HookKind::AVAILABLE {
            if other != kind && self.hook_installed(other) {
                removed &= self.change_hook(other, false);
            }
        }
        if removed {
            self.message = installed;
        }
        self.save_settings();
        true
    }

    /// Takes out the hook in use, from its settings.
    fn drop_hook(&mut self, kind: HookKind) {
        if self.change_hook(kind, false) {
            self.hook_open = None;
        }
    }

    /// Keeps `settings.hook` in step with what is installed, and tells the worker.
    fn settle_hook(&mut self) {
        let used = in_use(self.settings.hook, |k| self.hook_installed(k));
        if self.settings.spotify && used.is_some_and(|k| k != HookKind::Spotify) {
            // Left on by a version that allowed several.
            self.settings.spotify = false;
            self.spotify
                .enabled
                .store(false, std::sync::atomic::Ordering::Relaxed);
        }
        if used != self.settings.hook {
            self.settings.hook = used;
            self.save_settings();
        }
    }

    /// Lives only in the app's settings, not in Claude Code's.
    fn set_spotify(&mut self, on: bool) {
        self.settings.spotify = on;
        if on {
            self.settings.hook = Some(HookKind::Spotify);
        }
        self.spotify
            .enabled
            .store(on, std::sync::atomic::Ordering::Relaxed);
        self.save_settings();
        self.settle_hook();
    }

    fn spotify_panel(&mut self, ui: &mut egui::Ui) {
        let now = self.spotify.now.lock().ok().and_then(|n| n.clone());
        match &now {
            Some(n) => {
                let state = if n.playing {
                    t("Playing")
                } else {
                    t("Paused")
                };
                ui.label(format!("{state}: {} - {}", n.title, n.artist));
            }
            None if self.settings.spotify => {
                ui.weak(t("Spotify closed or not playing."));
            }
            None => {}
        }
        if !matches!(
            self.conn,
            crate::worker::Conn::Project {
                video: true,
                wireless: false,
                ..
            } | crate::worker::Conn::Simulated
        ) {
            ui.colored_label(
                orange(),
                t("Shows on the screen with project firmware v6, over the cable."),
            );
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(t("Remove")).clicked() {
                self.drop_hook(HookKind::Spotify);
            }
        });
    }

    fn open_hook(&mut self, kind: HookKind) {
        self.hook_open = Some(kind);
        self.hook_shown = kind;
    }

    /// `open` goes from 0 to 1 as the panel slides up.
    fn hook_settings(
        &mut self,
        ui: &mut egui::Ui,
        page: egui::Rect,
        open: f32,
        ctx: &egui::Context,
    ) {
        let ease = 1.0 - (1.0 - open).powi(3);
        let rect = page.translate(Vec2::new(0.0, (1.0 - ease) * page.height()));
        let kind = self.hook_shown;
        let mut close = self.hook_open.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape));
        let mut sheet = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("hook_settings")
                .max_rect(rect)
                .sense(egui::Sense::click()),
        );
        sheet.set_clip_rect(page.intersect(ui.clip_rect()));
        sheet
            .painter()
            .rect_filled(rect, 8.0, crate::theme::popup());
        let mut content = sheet.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink(18.0))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let ui = &mut content;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(kind.name()).font(crate::theme::legend(18.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new("X").frame(false))
                    .on_hover_text(t("Close"))
                    .clicked()
                {
                    close = true;
                }
            });
        });
        ui.add_space(10.0);
        egui::ScrollArea::vertical()
            .id_salt(("hook_settings", kind as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| match kind {
                HookKind::Claude => {
                    self.claude_panel(ui);
                    ui.add_space(18.0);
                    self.clawd_picker(ui, ctx);
                }
                HookKind::Status => self.usage_panel(ui),
                HookKind::Spotify => self.spotify_panel(ui),
                HookKind::Discord => {}
            });
        if close {
            self.hook_open = None;
        }
        if open < 1.0 {
            ctx.request_repaint();
        }
    }

    fn claude_panel(&mut self, ui: &mut egui::Ui) {
        let mut s = self.settings.claude.clone();
        let options: Vec<ScreenChoice> = (0..self.layout.screens.len() as u8)
            .map(ScreenChoice::Screen)
            .chain([ScreenChoice::Clock, ScreenChoice::Keep])
            .collect();
        ui.checkbox(
            &mut s.enabled,
            t("Switch the screen according to Claude Code's state"),
        );
        ui.add_enabled_ui(s.enabled, |ui| {
            ui.label(t("When Claude Code is... show on the screen:"));
            egui::Grid::new("claude_map")
                .num_columns(2)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    for state in ClaudeState::ALL {
                        ui.label(state.label());
                        let choice = s.choice_mut(state);
                        egui::ComboBox::from_id_salt(("claude", state.as_str()))
                            .selected_text(choice.label(&self.layout))
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for c in &options {
                                    ui.selectable_value(choice, *c, c.label(&self.layout));
                                }
                            });
                        ui.end_row();
                    }
                });
            ui.horizontal(|ui| {
                ui.label(t("Minimum interval:"));
                ui.add(
                    egui::Slider::new(&mut s.min_interval_s, 2..=MAX_MIN_INTERVAL_S).suffix(" s"),
                )
                .on_hover_text(t(
                    "Minimum time between two automatic switches. Each switch writes the keyboard's settings; states that arrive in the meantime are merged and only the last one counts.",
                ));
            });
        });
        if s != self.settings.claude {
            self.settings.claude = s;
            self.save_settings();
        }
        match &self.claude_status {
            Some(text) => ui.label(tr!("Last: {text}", text = text)),
            None => ui.weak(t("No events received yet.")),
        };
        if !self.owns_pipe {
            ui.colored_label(orange(), t("Another copy of the app is receiving the hooks."));
        }

        ui.add_space(4.0);
        let (color, text) = match &self.hooks_status {
            Ok(hooks::Status::Installed) => (green(), t("Hooks installed").to_string()),
            Ok(hooks::Status::Outdated) => (
                orange(),
                t("Hooks from another version or another path").to_string(),
            ),
            Ok(hooks::Status::Missing) => (Color32::GRAY, t("Hooks not installed").to_string()),
            Err(e) => (red(), tr!("Hooks: {error}", error = e)),
        };
        ui.colored_label(color, text);
        let installed = matches!(self.hooks_status, Ok(hooks::Status::Installed));
        let present = matches!(
            self.hooks_status,
            Ok(hooks::Status::Installed | hooks::Status::Outdated)
        );
        ui.horizontal(|ui| {
            let label = if present {
                t("Reinstall")
            } else {
                t("Install hooks")
            };
            if ui
                .add_enabled(!installed, egui::Button::new(label))
                .on_hover_text(t(
                    "Adds the hooks to ~/.claude/settings.json, pointing to this executable. The rest of the file doesn't change and a copy is saved first.",
                ))
                .clicked()
            {
                self.change_hooks(true);
            }
            if ui
                .add_enabled(present, egui::Button::new(t("Remove")))
                .clicked()
            {
                self.drop_hook(HookKind::Claude);
            }
            if ui
                .button(t("Check"))
                .on_hover_text(t("Read settings.json again"))
                .clicked()
            {
                self.refresh_hooks_status();
            }
        });
        if let Ok(exe) = std::env::current_exe() {
            if hooks::path_has_spaces(&exe) {
                ui.colored_label(
                    orange(),
                    t(
                        "The app's path has spaces; the hooks work in Git Bash, but prefer a folder without spaces.",
                    ),
                );
            }
        }
    }

    fn usage_panel(&mut self, ui: &mut egui::Ui) {
        let (color, text) = match &self.statusline_status {
            Ok(statusline::Status::Installed) => (green(), t("Status line installed")),
            Ok(statusline::Status::Outdated) => (orange(), t("Status line from another path")),
            Ok(statusline::Status::Other) => (
                Color32::GRAY,
                t("There is another status line (it keeps showing if you install)"),
            ),
            Ok(statusline::Status::Missing) => (Color32::GRAY, t("Status line not installed")),
            Err(e) if e.is_empty() => (Color32::GRAY, ""),
            Err(_) => (red(), t("Status line: error reading settings.json")),
        };
        ui.colored_label(color, text);
        let installed = matches!(self.statusline_status, Ok(statusline::Status::Installed));
        let ours = matches!(
            self.statusline_status,
            Ok(statusline::Status::Installed | statusline::Status::Outdated)
        );
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !installed,
                    egui::Button::new(if ours {
                        t("Reinstall")
                    } else {
                        t("Install status line")
                    }),
                )
                .on_hover_text(t(
                    "Sets this app as Claude Code's status line in ~/.claude/settings.json. It shows context and usage in the terminal and sends the numbers here. An existing status line is kept and keeps showing.",
                ))
                .clicked()
            {
                self.change_statusline(true);
            }
            if ui
                .add_enabled(ours, egui::Button::new(t("Remove")))
                .clicked()
            {
                self.drop_hook(HookKind::Status);
            }
        });

        let mut s = self.settings.claude.clone();
        ui.checkbox(
            &mut s.status_enabled,
            t("Keep a status screen on the keyboard"),
        )
        .on_hover_text(t(
            "When the numbers change, the app generates the status image and sends everything again: the other screens as in the last send, plus the status one (1 frame). It only sends once the interval has passed.",
        ));
        ui.add_enabled_ui(s.status_enabled, |ui| {
            ui.horizontal(|ui| {
                ui.label(t("At most every"));
                ui.add(
                    egui::Slider::new(
                        &mut s.status_min_minutes,
                        MIN_STATUS_MINUTES..=MAX_STATUS_MINUTES,
                    )
                    .suffix(" min"),
                )
                .on_hover_text(t(
                    "Each update rewrites all the screens (takes ~2.7 s per frame written).",
                ));
            });
        });
        if s != self.settings.claude {
            self.settings.claude = s;
            self.save_settings();
        }

        match &self.usage {
            Some(u) => {
                ui.label(u.summary());
            }
            None => {
                ui.weak(t("No numbers received from the status line yet."));
            }
        }
        if let Some(tex) = &self.usage_texture {
            ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(240.0, 135.0)));
        }
        if !self.recorded {
            ui.colored_label(
                orange(),
                t("Send the screens from this app once first: it keeps a copy to resend along with the status."),
            );
        }
        let can = self.can_upload() && self.usage.is_some() && self.recorded;
        if ui
            .add_enabled(can, egui::Button::new(t("Send status now")))
            .on_hover_text(t(
                "Rewrites everything: the other screens as in the last send, plus the status one.",
            ))
            .clicked()
        {
            self.worker.send(Request::StatusNow);
        }
        if let Some(text) = &self.status_message {
            ui.label(text);
        }
    }

    fn change_statusline(&mut self, install: bool) -> bool {
        if self.refuse_in_demo() {
            return false;
        }
        let result = (|| -> std::io::Result<()> {
            if install {
                statusline::install_file(&std::env::current_exe()?)
            } else {
                statusline::remove_file()
            }
        })();
        let ok = result.is_ok();
        self.message = Some(match result {
            Ok(()) => {
                tracing::info!(install, "Claude Code status line");
                Message {
                    ok: true,
                    text: if install {
                        t("Status line installed (copy of the previous one in settings.json.gmk87-backup). It applies to upcoming Claude Code sessions.")
                        .to_string()
                    } else {
                        t("Status line removed (copy of the previous one in settings.json.gmk87-backup). It applies to upcoming Claude Code sessions.")
                        .to_string()
                    },
                }
            }
            Err(e) => Message {
                ok: false,
                text: tr!("Couldn't change the status line: {error}", error = e),
            },
        });
        self.refresh_hooks_status();
        ok
    }

    pub fn refresh_hooks_status(&mut self) {
        self.statusline_status = std::env::current_exe()
            .and_then(|exe| statusline::file_status(&exe))
            .map_err(|e| e.to_string());
        self.hooks_status = (|| {
            let path = hooks::settings_path().ok_or(t("unknown user folder"))?;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let settings = hooks::read(&path).map_err(|e| e.to_string())?;
            Ok(hooks::status(&settings, &exe))
        })();
        self.settle_hook();
    }

    fn change_hooks(&mut self, install: bool) -> bool {
        if self.refuse_in_demo() {
            return false;
        }
        let result = (|| -> Result<PathBuf, String> {
            let path = hooks::settings_path().ok_or(t("unknown user folder"))?;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let mut settings = hooks::read(&path).map_err(|e| e.to_string())?;
            if install {
                hooks::install(&mut settings, &exe).map_err(|e| e.to_string())?;
            } else {
                hooks::remove(&mut settings);
            }
            hooks::write(&path, &settings).map_err(|e| e.to_string())?;
            Ok(path)
        })();
        let ok = result.is_ok();
        self.message = Some(match result {
            Ok(path) => {
                tracing::info!(install, path = %path.display(), "Claude Code hooks");
                Message {
                    ok: true,
                    text: if install {
                        tr!(
                            "Hooks installed in {path} (copy of the previous one in settings.json.gmk87-backup). They apply to upcoming Claude Code sessions.",
                            path = path.display()
                        )
                    } else {
                        tr!(
                            "Hooks removed from {path} (copy of the previous one in settings.json.gmk87-backup). They apply to upcoming Claude Code sessions.",
                            path = path.display()
                        )
                    },
                }
            }
            Err(e) => Message {
                ok: false,
                text: tr!("Couldn't change the hooks: {error}", error = e),
            },
        });
        self.refresh_hooks_status();
        ok
    }

    /// One row of characters per state; the one picked is outlined.
    fn clawd_picker(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(egui::RichText::new(t("Clawd on the screen")).font(crate::theme::legend(16.0)));
        ui.label(
            egui::RichText::new(t("Pick a character for each state."))
                .color(crate::theme::muted()),
        );
        let time = self.clock.elapsed().as_secs_f64();
        let mut picked = self.settings.claude.clawd;
        for (state, chosen) in ClaudeState::ALL.into_iter().zip(&mut picked) {
            ui.add_space(8.0);
            ui.label(format!("{}: {}", state.label(), chosen.label()));
            egui::ScrollArea::horizontal()
                .id_salt(("clawd", state.as_str()))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        for scene in Scene::ALL {
                            let Some(demos) = &mut self.hook_demos else {
                                continue;
                            };
                            let image = egui::Image::new(demos.clawd(scene, time))
                                .fit_to_exact_size(CLAWD)
                                .corner_radius(6)
                                .sense(egui::Sense::click());
                            let response = ui
                                .add(image)
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let on = *chosen == scene;
                            response.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::RadioButton,
                                    true,
                                    on,
                                    format!("{}: {}", state.label(), scene.label()),
                                )
                            });
                            if on || response.hovered() {
                                let color = if on {
                                    crate::theme::text()
                                } else {
                                    crate::theme::muted()
                                };
                                ui.painter().rect_stroke(
                                    response.rect,
                                    6.0,
                                    egui::Stroke::new(if on { 3.0 } else { 1.5 }, color),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            if response.on_hover_text(scene.label()).clicked() {
                                *chosen = scene;
                            }
                        }
                    });
                });
        }
        if picked != self.settings.claude.clawd {
            self.settings.claude.clawd = picked;
            self.save_settings();
        }
        ui.add_space(10.0);
        if ui
            .add(crate::theme::primary(t("Add Clawd to the screens")))
            .on_hover_text(t(
                "Adds the characters you picked to the list of screens and links each one to its state. Nothing is sent to the keyboard until you save the changes there.",
            ))
            .clicked()
        {
            self.add_clawd(ctx);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(u64::from(DELAY_MS) / 2));
    }

    /// The picked scenes become the last screens of the list, and the states point to them.
    fn add_clawd(&mut self, ctx: &egui::Context) {
        let dir = self.library.dir().to_path_buf();
        let mut rules = self.settings.claude.clone();
        let mut added: Vec<(Scene, u8)> = Vec::new();
        let result = std::fs::create_dir_all(&dir).map_err(|e| e.to_string());
        let result = result.and_then(|()| {
            for (state, scene) in ClaudeState::ALL.into_iter().zip(rules.clawd) {
                let index = match added.iter().find(|(s, _)| *s == scene) {
                    Some(&(_, index)) => index,
                    None => {
                        let path = dir.join(scene.file_name());
                        scene.write_gif(&path).map_err(|e| e.to_string())?;
                        let index = self.drafts.len();
                        self.add_file(path, ctx);
                        // The list is full, and `add_file` said so.
                        if self.drafts.len() == index {
                            break;
                        }
                        added.push((scene, index as u8));
                        index as u8
                    }
                };
                *rules.choice_mut(state) = ScreenChoice::Screen(index);
            }
            Ok(())
        });
        self.library.refresh();
        self.settings.claude = rules;
        self.save_settings();
        match result {
            Ok(()) => self.go_screens(),
            Err(e) => {
                self.message = Some(Message {
                    ok: false,
                    text: tr!("Couldn't write the animations: {error}", error = e),
                });
            }
        }
    }
}

fn empty_card(ui: &mut egui::Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(CARD, egui::Sense::hover());
    let p = ui.painter();
    let stroke = egui::Stroke::new(1.0, crate::theme::line());
    let r = rect.shrink(0.5);
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    for k in 0..4 {
        let (a, b) = (corners[k], corners[(k + 1) % 4]);
        p.extend(egui::Shape::dashed_line(&[a, b], stroke, 6.0, 4.0));
    }
    p.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        crate::theme::legend(14.0),
        crate::theme::muted(),
    );
}

/// Call name and the first three people, you first, with "+N" for the rest.
fn discord_demo() -> image::RgbImage {
    use image::Rgb;
    let mut img = image::RgbImage::from_pixel(240, 135, Rgb([30, 31, 34]));
    crate::font::draw_text(&mut img, 10, 10, "# CALL", 2, Rgb([235, 235, 235]));
    let people = [
        ("YOU", [88, 101, 242], true),
        ("ANA", [235, 69, 158], false),
        ("LEO", [87, 242, 135], false),
    ];
    for (i, (name, color, talking)) in people.into_iter().enumerate() {
        let (cx, cy, r) = (32 + i as i32 * 58, 66, 20);
        for y in -r - 3..=r + 3 {
            for x in -r - 3..=r + 3 {
                let d = x * x + y * y;
                let c = if d <= r * r {
                    Rgb(color)
                } else if talking && d <= (r + 3) * (r + 3) {
                    Rgb([67, 181, 129])
                } else {
                    continue;
                };
                img.put_pixel((cx + x) as u32, (cy + y) as u32, c);
            }
        }
        let w = crate::font::text_width(name, 1) as i32;
        crate::font::draw_text(&mut img, cx - w / 2, 98, name, 1, Rgb([200, 200, 200]));
    }
    crate::font::draw_text(&mut img, 194, 60, "+2", 2, Rgb([200, 200, 200]));
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_hook_is_in_use() {
        use HookKind::{Claude, Spotify, Status};
        assert_eq!(in_use(None, |_| false), None);
        assert_eq!(in_use(Some(Status), |_| true), Some(Status));
        // Several left by an old version, none chosen yet.
        assert_eq!(in_use(None, |k| k != Claude), Some(Status));
        // Removed outside the app.
        assert_eq!(in_use(Some(Claude), |k| k == Spotify), Some(Spotify));
        assert_eq!(in_use(Some(Claude), |_| false), None);
    }
}
