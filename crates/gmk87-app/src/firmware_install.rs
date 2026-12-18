//! Assistente da primeira instalação da versão mais recente (v8), para quem ainda não a tem.
//!
//! Só o firmware de fábrica (V0105) sabe receber outro firmware, e as versões do projeto antes da
//! v8 não sabem reiniciar sozinhas. Por isso o caminho é: cópia de segurança, marcar o de fábrica
//! para ligar, religar o teclado (a única coisa que o app não faz), gravar e testar. Cada etapa se
//! dá por feita olhando o teclado: o app procura o teclado a cada 2 s e percebe quando ele volta
//! com o firmware de fábrica ou com a versão nova.

use eframe::egui::{self, pos2, vec2, Align2, FontId, RichText, Sense, Stroke};

use crate::app::{green, orange, red, GmkApp, BACKUP, FLASH};
use crate::firmware_versions::{self, HISTORY};
use crate::i18n::t;
use crate::theme;
use crate::tr;
use crate::worker::{Conn, Request};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Done,
    Now,
    Later,
}

/// Uma etapa. Feita ou por fazer: uma linha só. A atual: aberta, com a explicação e os controles.
fn step(
    ui: &mut egui::Ui,
    n: usize,
    state: Step,
    title: &str,
    note: &str,
    body: impl FnOnce(&mut egui::Ui),
) {
    let now = state == Step::Now;
    let frame = egui::Frame::new()
        .fill(if now {
            theme::panel()
        } else {
            egui::Color32::TRANSPARENT
        })
        .stroke(if now {
            Stroke::new(1.0, theme::accent().gamma_multiply(0.55))
        } else {
            Stroke::NONE
        })
        .corner_radius(10)
        .inner_margin(if now {
            egui::Margin::symmetric(14, 12)
        } else {
            egui::Margin::symmetric(14, 5)
        });
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
            let p = ui.painter();
            let c = rect.center();
            match state {
                Step::Done => {
                    p.circle_filled(c, 11.0, green());
                    let mark = Stroke::new(2.0, theme::panel());
                    p.line_segment([c + vec2(-4.5, 0.5), c + vec2(-1.2, 3.8)], mark);
                    p.line_segment([c + vec2(-1.2, 3.8), c + vec2(5.0, -3.5)], mark);
                }
                Step::Now => {
                    p.circle_filled(c, 11.0, theme::accent());
                    let n = n.to_string();
                    p.text(
                        c,
                        Align2::CENTER_CENTER,
                        n,
                        theme::legend(13.5),
                        theme::on_accent(),
                    );
                }
                Step::Later => {
                    p.circle_stroke(c, 10.5, Stroke::new(1.3, theme::line()));
                    let n = n.to_string();
                    p.text(
                        c,
                        Align2::CENTER_CENTER,
                        n,
                        theme::legend(13.5),
                        theme::muted(),
                    );
                }
            }
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let color = match state {
                    Step::Later => theme::muted(),
                    _ => theme::text(),
                };
                ui.add_space(2.0);
                ui.label(RichText::new(title).font(theme::legend(15.0)).color(color));
                if now {
                    ui.label(RichText::new(note).small().color(theme::muted()));
                    ui.add_space(6.0);
                    ui.spacing_mut().item_spacing.y = 6.0;
                    body(ui);
                }
            });
        });
    });
}

/// Linha "esperando…" com o indicador girando.
fn waiting(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(RichText::new(text).color(theme::muted()));
    });
}

/// O religar em quatro passos: o cabo sai, a chave desliga e liga, o cabo volta.
fn replug_picture(ui: &mut egui::Ui) {
    let width = ui.available_width().min(380.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 50.0), Sense::hover());
    let p = ui.painter();
    let labels = [
        t("tire o cabo"),
        t("chave em OFF"),
        t("chave em ON"),
        t("cabo de volta"),
    ];
    let w = rect.width() / labels.len() as f32;
    for (i, label) in labels.iter().enumerate() {
        let cx = rect.left() + w * (i as f32 + 0.5);
        let c = pos2(cx, rect.top() + 14.0);
        p.circle_filled(c, 13.0, theme::raised());
        let n = (i + 1).to_string();
        p.text(
            c,
            Align2::CENTER_CENTER,
            n,
            theme::legend(13.5),
            theme::accent(),
        );
        p.text(
            pos2(cx, rect.top() + 40.0),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(11.5),
            theme::muted(),
        );
        if i + 1 < labels.len() {
            let a = pos2(cx + 18.0, c.y);
            let b = pos2(cx + w - 18.0, c.y);
            p.line_segment([a, b], Stroke::new(1.0, theme::line()));
        }
    }
}

impl GmkApp {
    /// Assistente de instalação da versão mais recente, por etapas.
    pub fn install_wizard(&mut self, ui: &mut egui::Ui) {
        let latest = &HISTORY[0];
        // "v8": o nome curto, que combina com "a" ("Instalar a v8").
        let short = latest.name.trim_start_matches("Projeto ");
        theme::eyebrow(ui, &tr!("Instalar a {short} · uma vez só", short = short));
        ui.label(
            RichText::new(tr!(
                "Depois da {short}, as atualizações são feitas daqui, com um clique. Para chegar \
                 nela, o teclado passa um momento pelo firmware de fábrica, o único que aceita \
                 receber outro.",
                short = short
            ))
            .small()
            .color(theme::muted()),
        );
        ui.add_space(6.0);

        let file = firmware_versions::locate(latest);
        let protected = self
            .backups()
            .iter()
            .any(|b| b.has_factory() && b.has_flash());
        let factory = self.conn == Conn::Connected;
        let project = match self.conn {
            Conn::Project {
                version,
                wireless,
                read_flash,
                ..
            } => Some((version, wireless, read_flash)),
            _ => None,
        };
        let busy = self.busy.as_ref().map(|b| b.what.clone());
        let flashing = busy.as_deref() == Some(FLASH);
        let backing_up = busy.as_deref() == Some(BACKUP);
        ui.spacing_mut().item_spacing.y = 2.0;

        // 1. Cópia de segurança. Com o de fábrica não dá para ler o chip; dá para seguir sem.
        let backup_ok = protected || self.install_skip_backup;
        let can_back_up = project.is_some_and(|(_, _, read)| read);
        step(
            ui,
            1,
            if backup_ok { Step::Done } else { Step::Now },
            t("Cópia de segurança"),
            t("Guarda no computador tudo o que está no chip, para poder voltar atrás."),
            |ui| {
                if backing_up {
                    waiting(
                        ui,
                        t("Lendo o chip… não desconecte o teclado (uns 3 minutos)."),
                    );
                } else if can_back_up {
                    let button = theme::primary(t("Fazer cópia de segurança"));
                    if ui.add_enabled(self.busy.is_none(), button).clicked() {
                        self.backup_note = None;
                        self.worker.send(Request::Backup);
                    }
                } else {
                    ui.label(
                        RichText::new(t(
                            "Este firmware não deixa ler o chip. Sem a cópia, a volta é o próprio \
                             firmware de fábrica, que continua guardado no outro banco.",
                        ))
                        .small()
                        .color(theme::muted()),
                    );
                    ui.checkbox(
                        &mut self.install_skip_backup,
                        t("Seguir sem cópia de segurança"),
                    );
                }
            },
        );

        // 2. Marcar o de fábrica para ligar na próxima vez.
        let rolled = self.install_rolled || factory;
        step(
            ui,
            2,
            match (backup_ok, rolled) {
                (_, true) => Step::Done,
                (true, false) => Step::Now,
                _ => Step::Later,
            },
            t("Voltar ao firmware de fábrica"),
            t(
                "Marca o de fábrica para ligar na próxima vez. Nada é apagado, e o teclado segue \
                 funcionando até ser religado.",
            ),
            |ui| match project {
                Some((_, true, _)) => {
                    ui.colored_label(orange(), t("Ligue o teclado pelo cabo USB."));
                }
                Some(_) => {
                    let button = theme::primary(t("Voltar ao de fábrica"));
                    if ui.add_enabled(self.busy.is_none(), button).clicked() {
                        self.worker.send(Request::Confirm(false));
                    }
                }
                None => {
                    ui.colored_label(orange(), t("Conecte o teclado pelo cabo USB."));
                }
            },
        );

        // 3. Religar: a única etapa que o app não consegue fazer.
        let replug = match (rolled, factory) {
            (_, true) => Step::Done,
            (true, false) => Step::Now,
            _ => Step::Later,
        };
        step(
            ui,
            3,
            replug,
            t("Desligar e ligar o teclado"),
            t(
                "O firmware de agora não sabe reiniciar sozinho, e o teclado tem bateria: só tirar o \
                 cabo não basta.",
            ),
            |ui| {
                replug_picture(ui);
                waiting(
                    ui,
                    if matches!(self.conn, Conn::Project { .. }) {
                        t("Esperando o teclado voltar com o firmware de fábrica…")
                    } else {
                        t("Esperando o teclado aparecer de novo no cabo…")
                    },
                );
            },
        );

        // 4. Gravar a versão nova, pelo atualizador do firmware de fábrica.
        step(
            ui,
            4,
            if factory && backup_ok {
                Step::Now
            } else {
                Step::Later
            },
            &tr!("Gravar a {short}", short = short),
            t("Cerca de 1 minuto. Não tire o cabo nem desligue o computador nesse tempo."),
            |ui| {
                if flashing {
                    waiting(ui, t("Gravando… acompanhe a barra embaixo."));
                    return;
                }
                let Some(file) = &file else {
                    ui.colored_label(
                        red(),
                        tr!(
                            "Arquivo não encontrado: firmware\\projeto\\{file}",
                            file = latest.file
                        ),
                    );
                    return;
                };
                let label = tr!("Gravar a {short}", short = short);
                if ui
                    .add_enabled(self.busy.is_none(), theme::primary(&label))
                    .clicked()
                {
                    self.prepare_flash(file, Some(latest.crc));
                    self.flash_factory = self.flash_confirm.is_some();
                }
            },
        );

        // 5. Testar e confirmar: abre sozinho quando o teclado volta com a versão nova.
        step(ui, 5, Step::Later, t("Testar e confirmar"), "", |_| {});

        if let Some(note) = &self.backup_note {
            ui.add_space(4.0);
            ui.colored_label(if note.ok { green() } else { red() }, &note.text);
        }
        if replug == Step::Now || flashing || backing_up {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
    }
}
