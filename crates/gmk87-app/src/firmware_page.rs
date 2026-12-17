//! Página "Firmware": o que está no teclado e as cópias de segurança guardadas no computador.

use eframe::egui::{self, RichText};

use gmk87_proto::chip::{check_image, identify_firmware, Origin};

use crate::app::{GmkApp, Message, BACKUP, GREEN, ORANGE, RED};
use crate::firmware_backup::{self, Backup};
use crate::theme;
use crate::worker::{Conn, Request};

/// Marca das imagens com volta para qualquer firmware (v8 em diante).
const AB_MARK: &[u8] = b"GMK87-AB1";

fn has_mark(img: &[u8]) -> bool {
    img.windows(AB_MARK.len()).any(|w| w == AB_MARK)
}

impl GmkApp {
    /// Atualização de firmware: o estado dos bancos e a gravação, com a v8.
    fn update_section(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Atualizar firmware", "pelo cabo; a versão anterior fica guardada para voltar");
        let (ab, wireless) = match self.conn {
            Conn::Project { features2, wireless, .. } => (features2.ab(), wireless),
            _ => (false, false),
        };
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !ab {
                ui.label(
                    "Gravar firmware pelo app precisa da v8 do projeto no teclado. A primeira vez é \
                     pelo gravador, com o Claude Code e o app fechados, pelo cabo:",
                );
                for step in [
                    "0. antes, Fazer cópia de segurança (acima): a v5 já deixa ler o chip",
                    "1. tela.exe voltar; desligar e ligar o teclado (volta o firmware de fábrica)",
                    "2. gravador.exe firmware\\projeto\\gmk87_projeto_v8_2EE78D02.bin --gravar 2EE78D02",
                    "3. testar e, se estiver tudo certo, tela.exe confirmar",
                ] {
                    ui.label(RichText::new(step).monospace().color(theme::MUTED));
                }
                ui.label(
                    RichText::new(
                        "Depois disso, as próximas versões são gravadas por aqui, e desligar antes \
                         de confirmar volta à anterior.",
                    )
                    .small()
                    .color(theme::MUTED),
                );
                return;
            }
            if self.banks.is_none() && self.busy.is_none() {
                self.banks = Some(Err("lendo…".into()));
                self.worker.send(Request::Banks);
            }
            let banks = match &self.banks {
                Some(Ok(b)) => *b,
                Some(Err(e)) => {
                    ui.colored_label(ORANGE, format!("Bancos: {e}"));
                    if ui.button("Ler de novo").clicked() {
                        self.worker.send(Request::Banks);
                    }
                    return;
                }
                None => return,
            };
            let name = |crc: u32| identify_firmware(crc).0;
            ui.label(format!(
                "Em uso: {} (banco {:#x}){}",
                name(banks.crc),
                banks.bank,
                if banks.confirmed { ", confirmada" } else { "" }
            ));
            ui.label(match banks.other_crc {
                Some(crc) => format!("No outro banco, para voltar: {}", name(crc)),
                None => "O outro banco não tem firmware íntegro: sem volta.".into(),
            });
            if banks.testing() {
                ui.add_space(4.0);
                ui.colored_label(
                    ORANGE,
                    "Versão nova em teste. Confira teclas, luzes e conexões; desligar agora volta à \
                     anterior.",
                );
                ui.horizontal(|ui| {
                    let cable = !wireless && self.busy.is_none();
                    if ui
                        .add_enabled(cable, theme::primary("Confirmar esta versão"))
                        .on_disabled_hover_text("Só pelo cabo")
                        .clicked()
                    {
                        self.worker.send(Request::Confirm(true));
                    }
                    if ui
                        .add_enabled(cable, egui::Button::new("Voltar à anterior"))
                        .on_disabled_hover_text("Só pelo cabo")
                        .clicked()
                    {
                        self.worker.send(Request::Confirm(false));
                    }
                });
                return;
            }
            let protected = self.backups().iter().any(|b| b.has_factory() && b.has_flash());
            let hint = if wireless {
                "Ligue o cabo USB"
            } else if !protected {
                "Faça antes uma cópia de segurança (firmware de fábrica e flash)"
            } else if !banks.can_update() {
                "Confirme ou desfaça a versão em teste antes"
            } else {
                ""
            };
            ui.add_space(4.0);
            if ui
                .add_enabled(
                    hint.is_empty() && self.busy.is_none(),
                    theme::primary("Gravar firmware…"),
                )
                .on_disabled_hover_text(hint)
                .clicked()
            {
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter("Firmware do GMK87", &["bin"])
                    .pick_file()
                {
                    match std::fs::read(&file).map_err(|e| e.to_string()).and_then(|img| {
                        check_image(&img).map_err(|e| e.to_string()).map(|crc| (img, crc))
                    }) {
                        Ok((img, crc)) => {
                            let (name, _) = identify_firmware(crc);
                            self.flash_typed.clear();
                            self.flash_confirm = Some((img, format!("{name} ({crc:08X})")));
                        }
                        Err(e) => {
                            self.backup_note = Some(Message {
                                ok: false,
                                text: format!("Arquivo recusado: {e}"),
                            });
                        }
                    }
                }
            }
            if !hint.is_empty() {
                ui.colored_label(ORANGE, hint);
            }
        });
    }

    /// Confirma a gravação de firmware: o usuário digita GRAVAR.
    pub fn flash_confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some((img, label)) = &self.flash_confirm else {
            return;
        };
        let crc = check_image(img).unwrap_or(0);
        let origin = identify_firmware(crc).1;
        let mark = has_mark(img);
        let label = label.clone();
        let modal = egui::Modal::new(egui::Id::unique("confirm_flash")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading("Gravar firmware?");
            ui.add_space(6.0);
            ui.label(format!("Gravar {label} no banco livre do teclado."));
            match (origin, mark) {
                (_, true) => ui.label(
                    "Ao reiniciar, ela fica em teste: confira o teclado e confirme aqui. Desligar \
                     antes de confirmar volta à versão de agora.",
                ),
                (Origin::Project, false) => ui.colored_label(
                    RED,
                    "Esta versão do projeto é anterior à v8: fica ativa na hora e não tem volta \
                     automática para outra versão de fábrica.",
                ),
                _ => ui.colored_label(
                    RED,
                    "Firmware de fábrica: fica ativo na hora, sem volta. Ao ligar, ele apaga o \
                     outro banco (a versão do projeto some) e pode zerar teclas e macros. A cópia \
                     de segurança continua no computador.",
                ),
            };
            ui.label(
                "Não tire o cabo nem desligue o computador durante a gravação. Isto pode \
                 inutilizar o teclado.",
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Para gravar, digite GRAVAR:");
                ui.add(egui::TextEdit::singleline(&mut self.flash_typed).desired_width(120.0));
            });
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                let ready = self.flash_typed.trim() == "GRAVAR";
                if ui.add_enabled(ready, theme::primary("Gravar")).clicked() {
                    choice = Some(true);
                }
                if ui.button("Cancelar").clicked() {
                    choice = Some(false);
                }
            });
            choice
        });
        let choice = modal
            .inner
            .or_else(|| modal.should_close().then_some(false));
        match choice {
            Some(true) => {
                if let Some((img, _)) = self.flash_confirm.take() {
                    self.banks = None;
                    self.worker.send(Request::FlashFirmware(img));
                }
            }
            Some(false) => self.flash_confirm = None,
            None => {}
        }
    }

    /// Cópias no disco (lidas uma vez e de novo depois de cada cópia nova).
    pub fn backups(&mut self) -> &[Backup] {
        self.backups.get_or_insert_with(firmware_backup::list)
    }

    /// Há uma cópia conferida dos desenhos do sistema (para poder regravar o relógio).
    pub fn has_system_backup(&mut self) -> bool {
        self.backups().iter().any(Backup::has_system)
    }

    pub fn firmware_page(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "No teclado", "");
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (now, can, hint) = match &self.conn {
                Conn::Project {
                    version,
                    wireless,
                    read_flash,
                    read_images,
                    ..
                } => (
                    format!(
                        "Firmware do projeto v{version}, {}.",
                        if *wireless { "pelo 2.4 GHz" } else { "pelo cabo" }
                    ),
                    *read_flash,
                    if !read_flash {
                        "Esta versão do projeto não lê o chip."
                    } else if !read_images {
                        "Esta versão não lê os desenhos do sistema: a cópia terá só a flash."
                    } else {
                        ""
                    },
                ),
                Conn::Connected => (
                    "Firmware de fábrica, pelo cabo.".into(),
                    false,
                    "O firmware de fábrica não deixa ler o chip. A cópia é feita logo depois da \
                     primeira instalação do firmware do projeto, enquanto o de fábrica ainda está \
                     guardado no outro banco, e antes de qualquer outra gravação.",
                ),
                Conn::Simulated => ("Teclado simulado.".into(), false, "Não há chip para ler."),
                _ => ("Nenhum teclado.".into(), false, ""),
            };
            ui.label(now);
            ui.label(
                RichText::new(
                    "A cópia lê a flash inteira (os dois bancos de firmware, a config, as teclas e \
                     os pareamentos) e os desenhos do relógio, confere tudo e guarda no computador. \
                     Nada é gravado no teclado. Leva uns 3 minutos pelo cabo e mais pelo 2.4 GHz.",
                )
                .color(theme::MUTED),
            );
            if !hint.is_empty() {
                ui.colored_label(ORANGE, hint);
            }
            ui.add_space(4.0);
            let enabled = can && self.busy.is_none();
            if ui
                .add_enabled(enabled, theme::primary("Fazer cópia de segurança"))
                .clicked()
            {
                self.backup_note = None;
                self.worker.send(Request::Backup);
            }
            if self.busy.as_ref().is_some_and(|b| b.what == BACKUP) {
                ui.label("Lendo o chip… não desconecte o teclado.");
            }
        });

        ui.add_space(10.0);
        self.update_section(ui);
        ui.add_space(10.0);
        let (factory, flash, system) = {
            let list = self.backups();
            (
                list.iter().any(Backup::has_factory),
                list.iter().any(Backup::has_flash),
                list.iter().any(Backup::has_system),
            )
        };
        theme::row().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong("Proteção");
            for (ok, text) in [
                (factory, "firmware de fábrica guardado (para voltar ao original)"),
                (flash, "flash inteira guardada (config, teclas e pareamentos)"),
                (system, "desenhos do relógio guardados (libera gravar o relógio)"),
            ] {
                ui.colored_label(
                    if ok { GREEN } else { ORANGE },
                    format!("{} {text}", if ok { "sim:" } else { "falta:" }),
                );
            }
        });

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            theme::section(
                ui,
                "Cópias no computador",
                "a flash tem as chaves de pareamento: não compartilhe",
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Abrir pasta").clicked() {
                    let dir = firmware_backup::root();
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                }
                if ui
                    .button("Importar de uma pasta…")
                    .on_hover_text(
                        "Junta a flash, firmwares e desenhos de uma pasta de cópia já feita (por \
                         exemplo backup\\v0105 e backup\\desenhos-originais)",
                    )
                    .clicked()
                {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        let result = firmware_backup::scan_folder(&dir).and_then(|c| {
                            firmware_backup::save(&c, &format!("importada de {}", dir.display()))
                        });
                        self.backup_note = Some(match result {
                            Ok(_) => Message {
                                ok: true,
                                text: "Cópia importada e conferida.".into(),
                            },
                            Err(e) => Message {
                                ok: false,
                                text: format!("Não deu para importar: {e}"),
                            },
                        });
                        self.backups = None;
                    }
                }
            });
        });
        if let Some(note) = &self.backup_note {
            ui.colored_label(if note.ok { GREEN } else { RED }, &note.text);
        }
        let list = self.backups().to_vec();
        if list.is_empty() {
            ui.label(
                RichText::new(
                    "Nenhuma cópia ainda. Sem uma cópia conferida, o app não deixa regravar o \
                     relógio nem o firmware.",
                )
                .color(ORANGE),
            );
        }
        for b in &list {
            ui.add_space(4.0);
            theme::row().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.strong(&b.manifest.feita_em);
                        let mut parts = vec![b.manifest.origem.clone()];
                        if let Some(r) = &b.manifest.revisao_usb {
                            parts.push(format!("revisão USB {r}"));
                        }
                        ui.label(RichText::new(parts.join(" · ")).small().color(theme::MUTED));
                        for bank in &b.manifest.bancos {
                            let state = match (bank.inicio, bank.ativo) {
                                (usize::MAX, _) => "arquivo".to_string(),
                                (start, true) => format!("banco {start:#x}, em uso"),
                                (start, false) => format!("banco {start:#x}, guardado"),
                            };
                            let tag = if bank.fabrica { " · de fábrica" } else { "" };
                            ui.label(format!("{} ({}){tag}", bank.nome, state));
                        }
                        let mut has = Vec::new();
                        if b.manifest.flash.is_some() {
                            has.push("flash inteira");
                        }
                        if b.manifest.sistema.is_some() {
                            has.push("desenhos do relógio");
                        }
                        if !has.is_empty() {
                            ui.label(RichText::new(has.join(" · ")).small().color(theme::MUTED));
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Abrir").clicked() {
                            let _ = std::process::Command::new("explorer").arg(&b.dir).spawn();
                        }
                        match &b.verified {
                            Ok(()) => ui.colored_label(GREEN, "conferida"),
                            Err(e) => ui.colored_label(RED, format!("com problema: {e}")),
                        };
                    });
                });
            });
        }
    }
}
