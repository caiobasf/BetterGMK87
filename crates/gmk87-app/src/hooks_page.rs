//! "Hooks" page: a store of automatic actions, in rows by kind. For now there are the Claude
//! Code ones: screen switching via its hooks (and the mascot) and the status screen.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Vec2};

use crate::app::{green, orange, red, texture, GmkApp, Message};
use crate::claude::{
    ClaudeState, ScreenChoice, MAX_MIN_INTERVAL_S, MAX_STATUS_MINUTES, MIN_STATUS_MINUTES,
};
use crate::i18n::t;
use crate::tr;
use crate::worker::Request;
use crate::{hooks, statusline};

/// A hook of the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookKind {
    /// Switches the screen as Claude Code works (its hooks in `~/.claude/settings.json`).
    Claude,
    /// Claude Code's usage drawn on the keyboard screen (its status line).
    Status,
    /// The song playing in Spotify, as live video ([`crate::nowplaying`]).
    Spotify,
    /// The voice call you are in. Coming: it needs Discord's local API.
    Discord,
}

impl HookKind {
    fn name(self) -> &'static str {
        match self {
            Self::Claude => t("Claude Code"),
            Self::Status => t("Tela de status"),
            Self::Spotify => "Spotify",
            Self::Discord => "Discord",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Claude => t("Troca a tela conforme o estado do Claude Code."),
            Self::Status => t("Uso da sessão do Claude Code desenhado na tela do teclado."),
            Self::Spotify => t("A música tocando no Spotify, com a capa e a linha de reprodução."),
            Self::Discord => t("A call em que você está e quem está nela."),
        }
    }

    /// Not available yet: the card shows "coming soon".
    fn coming(self) -> bool {
        self == Self::Discord
    }
}

/// The store's rows and their hooks; an empty row shows "coming soon".
const STORE: [(&str, &[HookKind]); 5] = [
    ("Código", &[HookKind::Claude, HookKind::Status]),
    ("Sistema", &[]),
    ("Mídia", &[HookKind::Spotify]),
    ("Social", &[HookKind::Discord]),
    ("Outros", &[]),
];

/// Size of a store card: the title, the demo screen (240×135) and the button.
const CARD: Vec2 = Vec2::new(272.0, 246.0);
const DEMO: Vec2 = Vec2::new(240.0, 135.0);

/// The demo screens of the cards, made once (the animated ones change their texture).
pub struct HookDemos {
    claude: Vec<egui::TextureHandle>,
    status: egui::TextureHandle,
    spotify: egui::TextureHandle,
    spotify_second: u64,
    discord: egui::TextureHandle,
}

impl HookDemos {
    fn new(ctx: &egui::Context) -> Self {
        use crate::mascot::Scene;
        let claude = Scene::ALL
            .iter()
            .flat_map(|s| s.frames())
            .enumerate()
            .map(|(i, img)| texture(ctx, &format!("demo_claude_{i}"), &img))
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

    /// The demo of `kind` at time `t` (seconds).
    fn frame(&mut self, kind: HookKind, t: f64) -> &egui::TextureHandle {
        match kind {
            HookKind::Claude => {
                let i = (t * 1000.0 / f64::from(crate::mascot::DELAY_MS)) as usize;
                &self.claude[i % self.claude.len()]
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
    /// "Hooks" page: a store of automatic actions, in rows by kind, with the installed ones on
    /// top. A card's settings slide up over the page.
    pub fn hooks_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let page = ui.available_rect_before_wrap();
        let open = ctx.animate_bool_with_time(
            egui::Id::unique("ajustes_hook"),
            self.hook_open.is_some(),
            0.25,
        );
        if self.hook_demos.is_none() {
            self.hook_demos = Some(HookDemos::new(ctx));
        }
        if open < 1.0 {
            egui::ScrollArea::vertical()
                .id_salt("loja_hooks")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let installed: Vec<HookKind> = STORE
                        .iter()
                        .flat_map(|(_, kinds)| kinds.iter().copied())
                        .filter(|&k| self.hook_installed(k))
                        .collect();
                    self.hook_row(ui, t("Instalados"), &installed, t("Nenhum hook instalado"));
                    for (title, kinds) in STORE {
                        self.hook_row(ui, t(title), kinds, t("Em breve"));
                    }
                });
            // The demos move.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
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

    /// One row of the store: its title and the cards side by side, scrolling sideways when
    /// they do not fit. Without cards, `empty` in a dashed card.
    fn hook_row(&mut self, ui: &mut egui::Ui, title: &str, kinds: &[HookKind], empty: &str) {
        ui.label(egui::RichText::new(title).font(crate::theme::legend(17.0)));
        ui.add_space(8.0);
        egui::ScrollArea::horizontal()
            .id_salt(("fileira_hooks", title))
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

    /// Card of a hook: its title, the demo of its screen and "Add" (installs it and opens its
    /// settings) or "Installed" (a click opens the settings).
    fn hook_card(&mut self, ui: &mut egui::Ui, kind: HookKind) {
        let installed = self.hook_installed(kind);
        let coming = kind.coming();
        let sense = if coming {
            egui::Sense::hover()
        } else {
            egui::Sense::click()
        };
        let (rect, response) = ui.allocate_exact_size(CARD, sense);
        let hovered = response.hovered() && !coming;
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
                t("Em breve"),
                egui::FontId::proportional(13.5),
                crate::theme::muted(),
            );
        } else if installed {
            let at = button.left_center();
            p.circle_filled(at + Vec2::new(5.0, 0.0), 3.5, green());
            p.text(
                at + Vec2::new(14.0, 0.0),
                egui::Align2::LEFT_CENTER,
                t("Instalado"),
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
            if ui
                .put(button, crate::theme::primary(t("Adicionar")))
                .clicked()
            {
                self.install_hook(kind);
                self.open_hook(kind);
            }
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.open_hook(kind);
            }
        }
    }

    fn install_hook(&mut self, kind: HookKind) {
        match kind {
            HookKind::Claude => self.change_hooks(true),
            HookKind::Status => self.change_statusline(true),
            HookKind::Spotify => self.set_spotify(true),
            HookKind::Discord => {}
        }
    }

    /// Turns the Spotify hook on or off (it only lives in the app's settings).
    fn set_spotify(&mut self, on: bool) {
        self.settings.spotify = on;
        self.spotify
            .enabled
            .store(on, std::sync::atomic::Ordering::Relaxed);
        self.save_settings();
    }

    /// Settings of the Spotify hook: what is playing now, and remove.
    fn spotify_panel(&mut self, ui: &mut egui::Ui) {
        let now = self.spotify.now.lock().ok().and_then(|n| n.clone());
        match &now {
            Some(n) => {
                let state = if n.playing {
                    t("Tocando")
                } else {
                    t("Pausado")
                };
                ui.label(format!("{state}: {} - {}", n.title, n.artist));
            }
            None if self.settings.spotify => {
                ui.weak(t("Spotify fechado ou sem música."));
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
                t("Aparece na tela com o firmware do projeto v6, pelo cabo."),
            );
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if self.settings.spotify {
                if ui.button(t("Remover")).clicked() {
                    self.set_spotify(false);
                    self.hook_open = None;
                }
            } else if ui.add(crate::theme::primary(t("Adicionar"))).clicked() {
                self.set_spotify(true);
            }
        });
    }

    fn open_hook(&mut self, kind: HookKind) {
        self.hook_open = Some(kind);
        self.hook_shown = kind;
    }

    /// The settings of a hook, sliding up over the page (`open` from 0 to 1).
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
                .id_salt("ajustes_hook")
                .max_rect(rect)
                .sense(egui::Sense::click()),
        );
        sheet.set_clip_rect(page.intersect(ui.clip_rect()));
        sheet
            .painter()
            .rect_filled(rect, 10.0, crate::theme::panel());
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
                    .on_hover_text(t("Fechar"))
                    .clicked()
                {
                    close = true;
                }
            });
        });
        ui.add_space(10.0);
        egui::ScrollArea::vertical()
            .id_salt(("ajustes_hook", kind as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| match kind {
                HookKind::Claude => {
                    self.claude_panel(ui);
                    ui.add_space(8.0);
                    if ui
                        .button(t("Adicionar o mascote às telas"))
                        .on_hover_text(t(
                            "Põe duas animações na lista: martelando (trabalhando) e parado (esperando ou \
                             terminou). Nada é enviado ao teclado sem clicar em Enviar.",
                        ))
                        .clicked()
                    {
                        self.add_mascot(ctx);
                    }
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
            t("Trocar a tela conforme o estado do Claude Code"),
        );
        ui.add_enabled_ui(s.enabled, |ui| {
            ui.label(t("Quando o Claude Code estiver... mostrar na tela:"));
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
                ui.label(t("Intervalo mínimo:"));
                ui.add(
                    egui::Slider::new(&mut s.min_interval_s, 2..=MAX_MIN_INTERVAL_S).suffix(" s"),
                )
                .on_hover_text(t(
                    "Tempo mínimo entre duas trocas automáticas. Cada troca grava a \
                         configuração do teclado; estados que chegam nesse meio tempo se \
                         juntam e só o último vale.",
                ));
            });
        });
        if s != self.settings.claude {
            self.settings.claude = s;
            self.save_settings();
        }
        match &self.claude_status {
            Some(text) => ui.label(tr!("Último: {text}", text = text)),
            None => ui.weak(t("Nenhum evento recebido ainda.")),
        };
        if !self.owns_pipe {
            ui.colored_label(orange(), t("Outra cópia do app está recebendo os hooks."));
        }

        ui.add_space(4.0);
        let (color, text) = match &self.hooks_status {
            Ok(hooks::Status::Installed) => (green(), t("Hooks instalados").to_string()),
            Ok(hooks::Status::Outdated) => (
                orange(),
                t("Hooks de outra versão ou de outro caminho").to_string(),
            ),
            Ok(hooks::Status::Missing) => (Color32::GRAY, t("Hooks não instalados").to_string()),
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
                t("Reinstalar")
            } else {
                t("Instalar hooks")
            };
            if ui
                .add_enabled(!installed, egui::Button::new(label))
                .on_hover_text(t(
                    "Adiciona os hooks em ~/.claude/settings.json, apontando para este \
                     executável. O resto do arquivo não muda e uma cópia é guardada antes.",
                ))
                .clicked()
            {
                self.change_hooks(true);
            }
            if ui
                .add_enabled(present, egui::Button::new(t("Remover")))
                .clicked()
            {
                self.change_hooks(false);
            }
            if ui
                .button(t("Verificar"))
                .on_hover_text(t("Ler o settings.json de novo"))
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
                        "O caminho do app tem espaços; os hooks funcionam no Git Bash, mas \
                     prefira uma pasta sem espaços.",
                    ),
                );
            }
        }
    }

    fn usage_panel(&mut self, ui: &mut egui::Ui) {
        let (color, text) = match &self.statusline_status {
            Ok(statusline::Status::Installed) => (green(), t("Status line instalada")),
            Ok(statusline::Status::Outdated) => (orange(), t("Status line de outro caminho")),
            Ok(statusline::Status::Other) => (
                Color32::GRAY,
                t("Há outra status line (ela continua aparecendo se instalar)"),
            ),
            Ok(statusline::Status::Missing) => (Color32::GRAY, t("Status line não instalada")),
            Err(e) if e.is_empty() => (Color32::GRAY, ""),
            Err(_) => (red(), t("Status line: erro ao ler o settings.json")),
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
                        t("Reinstalar")
                    } else {
                        t("Instalar status line")
                    }),
                )
                .on_hover_text(t(
                    "Põe este app como status line do Claude Code em ~/.claude/settings.json. \
                     Ela mostra contexto e uso no terminal e manda os números para cá. Uma \
                     status line que já existia é guardada e continua aparecendo.",
                ))
                .clicked()
            {
                self.change_statusline(true);
            }
            if ui
                .add_enabled(ours, egui::Button::new(t("Remover")))
                .clicked()
            {
                self.change_statusline(false);
            }
        });

        let mut s = self.settings.claude.clone();
        ui.checkbox(
            &mut s.status_enabled,
            t("Manter uma tela de status no teclado"),
        )
        .on_hover_text(t(
            "Quando o Claude termina uma tarefa, o app gera a imagem de status e envia tudo \
                 de novo: as outras telas iguais ao último envio, mais a de status (1 quadro). \
                 Só envia se os números mudaram e o intervalo passou.",
        ));
        ui.add_enabled_ui(s.status_enabled, |ui| {
            ui.horizontal(|ui| {
                ui.label(t("No máximo a cada"));
                ui.add(
                    egui::Slider::new(
                        &mut s.status_min_minutes,
                        MIN_STATUS_MINUTES..=MAX_STATUS_MINUTES,
                    )
                    .suffix(" min"),
                )
                .on_hover_text(t(
                    "Cada atualização regrava todas as telas (leva ~2,7 s por quadro gravado).",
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
                ui.weak(t("Nenhum número recebido da status line ainda."));
            }
        }
        if let Some(tex) = &self.usage_texture {
            ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(240.0, 135.0)));
        }
        if !self.recorded {
            ui.colored_label(
                orange(),
                t("Envie as telas por este app uma vez antes: ele guarda uma cópia para reenviar \
                 junto com o status."),
            );
        }
        let can = self.can_upload() && self.usage.is_some() && self.recorded;
        if ui
            .add_enabled(can, egui::Button::new(t("Enviar status agora")))
            .on_hover_text(t(
                "Regrava tudo: as outras telas iguais ao último envio, mais a de status.",
            ))
            .clicked()
        {
            self.worker.send(Request::StatusNow);
        }
        if let Some(text) = &self.status_message {
            ui.label(text);
        }
    }

    fn change_statusline(&mut self, install: bool) {
        let result = (|| -> std::io::Result<()> {
            if install {
                statusline::install_file(&std::env::current_exe()?)
            } else {
                statusline::remove_file()
            }
        })();
        self.message = Some(match result {
            Ok(()) => {
                tracing::info!(install, "status line do Claude Code");
                Message {
                    ok: true,
                    text: if install {
                        t("Status line instalada (cópia do anterior em settings.json.gmk87-backup). \
                           Vale para as próximas sessões do Claude Code.")
                        .to_string()
                    } else {
                        t("Status line removida (cópia do anterior em settings.json.gmk87-backup). \
                           Vale para as próximas sessões do Claude Code.")
                        .to_string()
                    },
                }
            }
            Err(e) => Message {
                ok: false,
                text: tr!("Não deu para alterar a status line: {error}", error = e),
            },
        });
        self.refresh_hooks_status();
    }

    pub fn refresh_hooks_status(&mut self) {
        self.statusline_status = std::env::current_exe()
            .and_then(|exe| statusline::file_status(&exe))
            .map_err(|e| e.to_string());
        self.hooks_status = (|| {
            let path = hooks::settings_path().ok_or(t("pasta do usuário desconhecida"))?;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let settings = hooks::read(&path).map_err(|e| e.to_string())?;
            Ok(hooks::status(&settings, &exe))
        })();
    }

    /// Installs (`true`) or removes (`false`) the hooks in `~/.claude/settings.json`.
    fn change_hooks(&mut self, install: bool) {
        let result = (|| -> Result<PathBuf, String> {
            let path = hooks::settings_path().ok_or(t("pasta do usuário desconhecida"))?;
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
        self.message = Some(match result {
            Ok(path) => {
                tracing::info!(install, path = %path.display(), "hooks do Claude Code");
                Message {
                    ok: true,
                    text: if install {
                        tr!(
                            "Hooks instalados em {path} (cópia do anterior em settings.json.gmk87-backup). \
                             Valem para as próximas sessões do Claude Code.",
                            path = path.display()
                        )
                    } else {
                        tr!(
                            "Hooks removidos em {path} (cópia do anterior em settings.json.gmk87-backup). \
                             Valem para as próximas sessões do Claude Code.",
                            path = path.display()
                        )
                    },
                }
            }
            Err(e) => Message {
                ok: false,
                text: tr!("Não deu para alterar os hooks: {error}", error = e),
            },
        });
        self.refresh_hooks_status();
    }

    /// Saves the mascot scenes to the library and adds both to the screen list.
    fn add_mascot(&mut self, ctx: &egui::Context) {
        use crate::mascot::Scene;
        let dir = self.library.dir().to_path_buf();
        let result = std::fs::create_dir_all(&dir)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                Scene::ALL
                    .iter()
                    .map(|s| {
                        let path = dir.join(s.file_name());
                        s.write_gif(&path).map(|()| path).map_err(|e| e.to_string())
                    })
                    .collect::<Result<Vec<_>, _>>()
            });
        self.library.refresh();
        match result {
            Ok(paths) => {
                for path in paths {
                    self.add_file(path, ctx);
                }
                self.go_screens();
            }
            Err(e) => {
                self.message = Some(Message {
                    ok: false,
                    text: tr!("Não deu para gravar as animações: {error}", error = e),
                });
            }
        }
    }
}

/// Dashed card with a gray text, where a row has no hooks.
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

/// Demo of the Discord screen: the call's name and the first three people, you first, with
/// "+N" for the rest.
fn discord_demo() -> image::RgbImage {
    use image::Rgb;
    let mut img = image::RgbImage::from_pixel(240, 135, Rgb([30, 31, 34]));
    crate::font::draw_text(&mut img, 10, 10, "# CALL", 2, Rgb([235, 235, 235]));
    let people = [
        ("VOCE", [88, 101, 242], true),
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
