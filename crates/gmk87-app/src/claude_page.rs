//! "Claude Code" page: screen switching via hooks, the status screen and the mascot.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Vec2};

use crate::app::{green, orange, red, GmkApp, Message};
use crate::claude::{
    ClaudeState, ScreenChoice, MAX_MIN_INTERVAL_S, MAX_STATUS_MINUTES, MIN_STATUS_MINUTES,
};
use crate::i18n::t;
use crate::tr;
use crate::worker::Request;
use crate::{hooks, statusline};

impl GmkApp {
    pub fn claude_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        crate::theme::section(
            ui,
            t("Integração"),
            t("Opcional: troca a tela conforme o estado do Claude Code."),
        );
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
        ui.separator();
        crate::theme::section(
            ui,
            t("Tela de status"),
            t("Uso da sessão desenhado na tela do teclado."),
        );
        self.usage_panel(ui);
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
