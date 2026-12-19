//! "Atualizações" (Updates) page: the version on the keyboard and the latest one, the update (or
//! the first-install wizard) and the version history.

use eframe::egui::{self, RichText};

use gmk87_proto::chip::{check_image, identify_firmware, Origin};

use crate::app::{green, orange, red, GmkApp, Message};
use crate::firmware_backup::{self, Backup};
use crate::firmware_versions::{self, Version, HISTORY};
use crate::i18n::{t, t_dyn};
use crate::theme;
use crate::tr;
use crate::worker::{Conn, Request};

/// Marker of images that can switch back to any firmware (v8 onward).
const AB_MARK: &[u8] = b"GMK87-AB1";

fn has_mark(img: &[u8]) -> bool {
    img.windows(AB_MARK.len()).any(|w| w == AB_MARK)
}

/// Firmware name by CRC, in the current language.
pub fn firmware_name(crc: u32) -> String {
    let (name, _) = identify_firmware(crc);
    match name.strip_prefix("desconhecido ") {
        Some(rest) => tr!("desconhecido {crc}", crc = rest),
        None => t_dyn(&name),
    }
}

impl GmkApp {
    /// Firmware update. Before v8, the install wizard; with it, the state of the banks, the
    /// version on trial and flashing another version.
    fn update_section(&mut self, ui: &mut egui::Ui) {
        let (ab, wireless) = match self.conn {
            Conn::Project {
                features2,
                wireless,
                ..
            } => (features2.ab(), wireless),
            _ => (false, false),
        };
        if !ab {
            self.install_wizard(ui);
            return;
        }
        theme::eyebrow(ui, t("Atualizar o firmware"));
        ui.add_space(2.0);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.banks.is_none() && self.busy.is_none() {
                self.banks = Some(Err(t("lendo…").into()));
                self.worker.send(Request::Banks);
            }
            let banks = match &self.banks {
                Some(Ok(b)) => *b,
                Some(Err(e)) => {
                    ui.colored_label(orange(), tr!("Bancos: {error}", error = e));
                    if ui.button(t("Ler de novo")).clicked() {
                        self.worker.send(Request::Banks);
                    }
                    return;
                }
                None => return,
            };
            if banks.other_crc.is_none() {
                ui.colored_label(
                    orange(),
                    t("O outro banco não tem firmware íntegro: sem volta."),
                );
            }
            if banks.testing() {
                ui.label(
                    RichText::new(tr!(
                        "{name} instalada e em teste",
                        name = firmware_name(banks.crc)
                    ))
                    .font(theme::legend(17.0)),
                );
                ui.label(t(
                    "Use o teclado um pouco e confira, antes de confirmar. Desligar o teclado sem \
                     confirmar volta à versão anterior.",
                ));
                for item in [
                    t("todas as teclas, inclusive Fn e os atalhos com ela"),
                    t("luzes e LED lateral (página Iluminação)"),
                    t("a tela: troca de telas e o relógio"),
                    t("o 2.4 GHz: tire o cabo, use pelo receptor e volte ao cabo"),
                    t("macros (página Macros)"),
                ] {
                    ui.label(RichText::new(format!("•  {item}")).color(theme::muted()));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let cable = !wireless && self.busy.is_none();
                    if ui
                        .add_enabled(cable, theme::primary(t("Está tudo certo: confirmar")))
                        .on_disabled_hover_text(t("Só pelo cabo"))
                        .clicked()
                    {
                        self.worker.send(Request::Confirm(true));
                    }
                    if ui
                        .add_enabled(cable, egui::Button::new(t("Voltar à anterior")))
                        .on_hover_text(t("A versão anterior liga quando o teclado for religado"))
                        .on_disabled_hover_text(t("Só pelo cabo"))
                        .clicked()
                    {
                        self.worker.send(Request::Confirm(false));
                    }
                });
                return;
            }
            let hint = self.flash_block().unwrap_or_default();
            let latest = &HISTORY[0];
            if banks.crc == latest.crc {
                ui.colored_label(
                    green(),
                    tr!("{name} é a versão mais recente.", name = t(latest.name)),
                );
            } else if let Some(file) = firmware_versions::locate(latest) {
                ui.label(tr!(
                    "Há uma versão mais nova: {name}.",
                    name = t(latest.name)
                ));
                let label = tr!("Atualizar para {name}", name = t(latest.name));
                if ui
                    .add_enabled(hint.is_empty(), theme::primary(&label))
                    .on_disabled_hover_text(hint)
                    .clicked()
                {
                    self.prepare_flash(&file, Some(latest.crc));
                }
            }
            ui.add_space(4.0);
            if ui
                .add_enabled(
                    hint.is_empty(),
                    egui::Button::new(t("Gravar outro arquivo…")),
                )
                .on_hover_text(t(
                    "Escolher um .bin; as versões do projeto estão no histórico abaixo",
                ))
                .on_disabled_hover_text(hint)
                .clicked()
            {
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter(t("Firmware do GMK87"), &["bin"])
                    .pick_file()
                {
                    self.prepare_flash(&file, None);
                }
            }
            if !hint.is_empty() {
                ui.colored_label(orange(), hint);
            }
        });
    }

    /// Why firmware can't be flashed right now (`None` = it can).
    fn flash_block(&mut self) -> Option<&'static str> {
        let (ab, wireless) = match self.conn {
            Conn::Project {
                features2,
                wireless,
                ..
            } => (features2.ab(), wireless),
            _ => (false, false),
        };
        let protected = self
            .backups()
            .iter()
            .any(|b| b.has_factory() && b.has_flash());
        let banks = self.banks.as_ref().and_then(|b| b.as_ref().ok()).copied();
        Some(if !ab {
            t("Precisa da v8 do projeto no teclado (veja o assistente ao lado)")
        } else if wireless {
            t("Ligue o cabo USB")
        } else if self.busy.is_some() {
            t("Espere a operação em andamento terminar")
        } else if !protected {
            t("Faça antes uma cópia de segurança (firmware de fábrica e flash)")
        } else if !banks.is_some_and(|b| b.can_update()) {
            t("Confirme ou desfaça a versão em teste antes")
        } else {
            return None;
        })
    }

    /// Reads and checks a firmware file and opens the flash confirmation.
    pub fn prepare_flash(&mut self, file: &std::path::Path, expected: Option<u32>) {
        let result = std::fs::read(file)
            .map_err(|e| e.to_string())
            .and_then(|img| {
                check_image(&img)
                    .map_err(|e| e.to_string())
                    .map(|crc| (img, crc))
            })
            .and_then(|(img, crc)| match expected {
                Some(want) if want != crc => Err(tr!(
                    "o CRC32 do arquivo é {file}, e o desta versão é {want}",
                    file = format!("{crc:08X}"),
                    want = format!("{want:08X}")
                )),
                _ => Ok((img, crc)),
            });
        match result {
            Ok((img, crc)) => {
                let name = firmware_name(crc);
                self.flash_typed.clear();
                self.flash_confirm = Some((img, format!("{name} ({crc:08X})")));
            }
            Err(e) => {
                self.backup_note = Some(Message {
                    ok: false,
                    text: tr!("Arquivo recusado: {error}", error = e),
                });
            }
        }
    }

    /// Version currently running: by the banks' CRC (v8) or by the number the firmware reports.
    pub fn is_running(&self, v: &Version) -> bool {
        if let Some(Ok(banks)) = &self.banks {
            return banks.crc == v.crc;
        }
        match self.conn {
            // v1 and v1b both report 1: mark only the newer of the two.
            Conn::Project { version, .. } => {
                v.number == Some(version)
                    && HISTORY
                        .iter()
                        .find(|h| h.number == Some(version))
                        .map(|h| h.crc)
                        == Some(v.crc)
            }
            _ => false,
        }
    }

    /// All versions in a short list: each one's summary appears under the cursor. With v8,
    /// any project version can be flashed from here.
    fn history_list(&mut self, ui: &mut egui::Ui) {
        theme::eyebrow(ui, t("Histórico de versões"));
        ui.add_space(2.0);
        let block = self.flash_block();
        let mut chosen = None;
        ui.spacing_mut().item_spacing.y = 3.0;
        for v in &HISTORY {
            let running = self.is_running(v);
            let file = firmware_versions::locate(v);
            let row = egui::Frame::new()
                .fill(if running {
                    theme::raised()
                } else {
                    theme::panel()
                })
                .corner_radius(6)
                .inner_margin(egui::Margin::symmetric(12, 3));
            let response = row
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.set_height(22.0);
                        ui.label(RichText::new(t(v.name)).strong());
                        ui.label(
                            RichText::new(format!("{:08X}", v.crc))
                                .monospace()
                                .size(11.0)
                                .color(theme::muted()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if running {
                                theme::chip(ui, t("no teclado"), green());
                            } else if v.crc == 0xB890_4DD7 {
                                theme::chip(ui, t("não instalar"), red());
                            } else if !v.factory() {
                                let why = if file.is_none() {
                                    Some(t("Arquivo não encontrado em firmware\\projeto"))
                                } else {
                                    block
                                };
                                let button = egui::Button::new(RichText::new(t("Gravar")).small())
                                    .min_size(egui::vec2(0.0, 22.0));
                                if ui
                                    .add_enabled(why.is_none(), button)
                                    .on_disabled_hover_text(why.unwrap_or_default())
                                    .clicked()
                                {
                                    chosen = file.clone().map(|f| (f, v.crc));
                                }
                                if !v.tested {
                                    theme::chip(ui, t("não testada"), orange());
                                }
                            }
                        });
                    });
                })
                .response;
            response.on_hover_text(t(v.summary));
        }
        if let Some((file, crc)) = chosen {
            self.prepare_flash(&file, Some(crc));
        }
    }

    /// Confirms the firmware flash: the user types GRAVAR (the Portuguese word for "flash").
    pub fn flash_confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some((img, label)) = &self.flash_confirm else {
            return;
        };
        let crc = check_image(img).unwrap_or(0);
        let origin = identify_firmware(crc).1;
        let mark = has_mark(img);
        let label = label.clone();
        let word = t("GRAVAR");
        let modal = egui::Modal::new(egui::Id::unique("confirm_flash")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(t("Gravar firmware?"));
            ui.add_space(6.0);
            ui.label(tr!("Gravar {label} no banco livre do teclado.", label = label));
            match (origin, mark) {
                (_, true) => ui.label(t(
                    "Ao reiniciar, ela fica em teste: confira o teclado e confirme aqui. Desligar \
                     antes de confirmar volta à versão de agora.",
                )),
                (Origin::Project, false) => ui.colored_label(
                    red(),
                    t("Esta versão do projeto é anterior à v8: fica ativa na hora e não tem volta \
                       automática para outra versão de fábrica."),
                ),
                _ => ui.colored_label(
                    red(),
                    t("Firmware de fábrica: fica ativo na hora, sem volta. Ao ligar, ele apaga o \
                       outro banco (a versão do projeto some) e pode zerar teclas e macros. A cópia \
                       de segurança continua no computador."),
                ),
            };
            ui.label(t(
                "Não tire o cabo nem desligue o computador durante a gravação. Isto pode \
                 inutilizar o teclado.",
            ));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(tr!("Para gravar, digite {word}:", word = word));
                ui.add(egui::TextEdit::singleline(&mut self.flash_typed).desired_width(120.0));
            });
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                let ready = self.flash_typed.trim() == word;
                if ui.add_enabled(ready, theme::primary(t("Gravar"))).clicked() {
                    choice = Some(true);
                }
                if ui.button(t("Cancelar")).clicked() {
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
                    self.worker.send(if self.flash_factory {
                        Request::FlashFromFactory(img)
                    } else {
                        Request::FlashFirmware(img)
                    });
                }
                self.flash_factory = false;
            }
            Some(false) => {
                self.flash_confirm = None;
                self.flash_factory = false;
            }
            None => {}
        }
    }

    /// Backups on disk (read once, and again after each new backup).
    pub fn backups(&mut self) -> &[Backup] {
        self.backups.get_or_insert_with(firmware_backup::list)
    }

    /// There is a verified backup of the system graphics (so the clock can be rewritten).
    pub fn has_system_backup(&mut self) -> bool {
        self.backups().iter().any(Backup::has_system)
    }

    /// Re-checks the keyboard and the backups: on opening the page and on "Verificar agora"
    /// (check now).
    pub fn check_updates(&mut self) {
        self.banks = None;
        self.backups = None;
        self.updates_checked = Some(chrono::Local::now());
        if self.keyboard_ready() && self.busy.is_none() {
            self.worker.send(Request::Refresh);
        }
    }

    /// At the top: the version on the keyboard, the latest one and whether an update exists.
    fn updates_hero(&mut self, ui: &mut egui::Ui) {
        let ab = matches!(self.conn, Conn::Project { features2, .. } if features2.ab());
        if ab && self.banks.is_none() && self.busy.is_none() {
            self.banks = Some(Err(t("lendo…").into()));
            self.worker.send(Request::Banks);
        }
        let latest = &HISTORY[0];
        let current = HISTORY.iter().find(|v| self.is_running(v));
        // "v8": the short name; strips the "Projeto " prefix before translating.
        let short = |name: &'static str| t(name.trim_start_matches("Projeto ")).to_string();
        let link = match self.conn {
            Conn::Project { wireless: true, .. } => t("pelo 2.4 GHz"),
            _ => t("pelo cabo"),
        };
        let (now, now_note) = match (&self.conn, current) {
            (_, Some(v)) => (
                short(v.name),
                tr!("Firmware do projeto, {link}", link = link),
            ),
            (Conn::Connected, _) => (
                t("Fábrica").to_string(),
                t("Firmware original, pelo cabo").into(),
            ),
            (Conn::Simulated, _) => (
                t("Simulado").to_string(),
                t("Sem teclado de verdade").into(),
            ),
            _ => ("—".to_string(), t("Nenhum teclado").into()),
        };
        let up_to_date = current.is_some_and(|v| v.crc == latest.crc);
        let testing = matches!(&self.banks, Some(Ok(b)) if b.testing());

        let frame = egui::Frame::new()
            .fill(theme::panel())
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(26, 20));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let column = |ui: &mut egui::Ui, label: &str, big: &str, note: &str, color| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        theme::eyebrow(ui, label);
                        ui.label(RichText::new(big).font(theme::legend(46.0)).color(color));
                        ui.label(RichText::new(note).small().color(theme::muted()));
                    });
                };
                column(ui, t("No teclado"), &now, &now_note, theme::text());
                ui.add_space(28.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(36.0, 60.0), egui::Sense::hover());
                let y = rect.center().y + 4.0;
                let stroke = egui::Stroke::new(1.6, theme::muted());
                ui.painter().line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    stroke,
                );
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.right() - 7.0, y - 6.0),
                        egui::pos2(rect.right(), y),
                    ],
                    stroke,
                );
                ui.painter().line_segment(
                    [
                        egui::pos2(rect.right() - 7.0, y + 6.0),
                        egui::pos2(rect.right(), y),
                    ],
                    stroke,
                );
                ui.add_space(28.0);
                let accent = if up_to_date {
                    theme::text()
                } else {
                    theme::accent()
                };
                let note = format!(
                    "{} · {:08X}{}",
                    t(latest.name),
                    latest.crc,
                    if latest.tested {
                        ""
                    } else {
                        t(" · ainda não testada num teclado")
                    }
                );
                column(ui, t("Mais recente"), &short(latest.name), &note, accent);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                            if testing {
                                theme::chip(ui, t("Versão nova em teste"), orange());
                            } else if up_to_date {
                                theme::chip(ui, t("Em dia"), green());
                            } else if current.is_some() || self.conn == Conn::Connected {
                                theme::chip(ui, t("Atualização disponível"), theme::accent());
                            } else {
                                theme::chip(ui, t("Sem teclado"), theme::muted());
                            }
                            let when = self.updates_checked.map_or_else(
                                || t("Ainda não verificado").to_string(),
                                |at| tr!("Verificado às {time}", time = at.format("%H:%M")),
                            );
                            ui.label(RichText::new(when).small().color(theme::muted()));
                            if ui
                                .add_enabled(
                                    self.busy.is_none(),
                                    egui::Button::new(t("Verificar agora")),
                                )
                                .clicked()
                            {
                                self.check_updates();
                            }
                        });
                    });
                });
            });
        });
    }

    /// "Atualizações" (Updates) page: the top with the versions and, below, the update (or the
    /// first-install wizard) next to the history. Fits in the window, without scrolling.
    pub fn updates_page(&mut self, ui: &mut egui::Ui) {
        self.updates_hero(ui);
        ui.add_space(16.0);
        let gap = 18.0;
        let total = ui.available_width();
        let left = ((total - gap) * 0.57).floor();
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            let down = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(egui::vec2(left, height), down, |ui| {
                ui.set_width(left);
                self.update_section(ui);
            });
            ui.add_space(gap);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), height), down, |ui| {
                self.history_list(ui);
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t("Cópias de segurança:"))
                            .small()
                            .color(theme::muted()),
                    );
                    if ui.small_button(t("Abrir pasta")).clicked() {
                        let dir = firmware_backup::root();
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                    }
                    if ui
                        .small_button(t("Importar…"))
                        .on_hover_text(t(
                            "Junta a flash, firmwares e desenhos de uma pasta de cópia já feita",
                        ))
                        .clicked()
                    {
                        self.import_backup();
                    }
                });
            });
        });
    }

    /// Imports a backup made outside the app (for example, by `copia.exe`).
    fn import_backup(&mut self) {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let result = firmware_backup::scan_folder(&dir)
            .and_then(|c| firmware_backup::save(&c, &format!("importada de {}", dir.display())));
        self.backup_note = Some(match result {
            Ok(_) => Message {
                ok: true,
                text: t("Cópia importada e conferida.").into(),
            },
            Err(e) => Message {
                ok: false,
                text: tr!("Não deu para importar: {error}", error = e),
            },
        });
        self.backups = None;
    }
}
