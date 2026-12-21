//! Wizard for the first install of the latest version (v8), for those who don't have it yet.
//!
//! Only the factory firmware (V0105) can receive another firmware, and project versions before
//! v8 cannot restart on their own. So the path is: backup, mark the factory one to boot,
//! power-cycle the keyboard (the one thing the app can't do), flash and test. Each step is
//! considered done by watching the keyboard: the app looks for the keyboard every 2 s and
//! notices when it comes back with the factory firmware or with the new version.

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

/// One step. Done or pending: a single line. The current one: expanded, with the explanation and
/// the controls.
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

/// A "waiting…" line with a spinning indicator.
fn waiting(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(RichText::new(text).color(theme::muted()));
    });
}

/// The power-cycle in four steps: unplug the cable, switch off and on, plug the cable back.
fn replug_picture(ui: &mut egui::Ui) {
    let width = ui.available_width().min(380.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 50.0), Sense::hover());
    let p = ui.painter();
    let labels = [
        t("unplug cable"),
        t("switch OFF"),
        t("switch ON"),
        t("cable back in"),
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
    /// Step-by-step install wizard for the latest version.
    pub fn install_wizard(&mut self, ui: &mut egui::Ui) {
        let latest = &HISTORY[0];
        // "v8": the short name, which reads well after the article ("Install v8").
        let short = latest.name.trim_start_matches("Project ");
        theme::eyebrow(ui, &tr!("Install {short} · one time only", short = short));
        ui.label(
            RichText::new(tr!(
                "Once you have {short}, updates are done from here with one click. To get there, the keyboard briefly goes through the factory firmware, the only one that accepts another.",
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

        // 1. Backup. With the factory firmware the chip can't be read; proceeding without is allowed.
        let backup_ok = protected || self.install_skip_backup;
        let can_back_up = project.is_some_and(|(_, _, read)| read);
        step(
            ui,
            1,
            if backup_ok { Step::Done } else { Step::Now },
            t("Backup"),
            t("Saves everything on the chip to the computer, so you can go back."),
            |ui| {
                if backing_up {
                    waiting(
                        ui,
                        t("Reading the chip… do not disconnect the keyboard (about 3 minutes)."),
                    );
                } else if can_back_up {
                    let button = theme::primary(t("Make a backup"));
                    if ui.add_enabled(self.busy.is_none(), button).clicked() {
                        self.backup_note = None;
                        self.worker.send(Request::Backup);
                    }
                } else {
                    ui.label(
                        RichText::new(t(
                            "This firmware does not allow reading the chip. Without the backup, the way back is the factory firmware itself, which is still stored in the other bank.",
                        ))
                        .small()
                        .color(theme::muted()),
                    );
                    ui.checkbox(
                        &mut self.install_skip_backup,
                        t("Continue without a backup"),
                    );
                }
            },
        );

        // 2. Mark the factory firmware to boot next time.
        let rolled = self.install_rolled || factory;
        step(
            ui,
            2,
            match (backup_ok, rolled) {
                (_, true) => Step::Done,
                (true, false) => Step::Now,
                _ => Step::Later,
            },
            t("Go back to the factory firmware"),
            t(
                "Marks the factory one to start next time. Nothing is erased, and the keyboard keeps working until it is turned off and on again.",
            ),
            |ui| match project {
                Some((_, true, _)) => {
                    ui.colored_label(orange(), t("Connect the keyboard with the USB cable."));
                }
                Some(_) => {
                    let button = theme::primary(t("Go back to factory"));
                    if ui.add_enabled(self.busy.is_none(), button).clicked() {
                        self.worker.send(Request::Confirm(false));
                    }
                }
                None => {
                    ui.colored_label(orange(), t("Connect the keyboard with the USB cable."));
                }
            },
        );

        // 3. Power-cycle: the only step the app can't do.
        let replug = match (rolled, factory) {
            (_, true) => Step::Done,
            (true, false) => Step::Now,
            _ => Step::Later,
        };
        step(
            ui,
            3,
            replug,
            t("Turn the keyboard off and on"),
            t(
                "The current firmware cannot restart by itself, and the keyboard has a battery: just unplugging the cable is not enough.",
            ),
            |ui| {
                replug_picture(ui);
                waiting(
                    ui,
                    if matches!(self.conn, Conn::Project { .. }) {
                        t("Waiting for the keyboard to come back with the factory firmware…")
                    } else {
                        t("Waiting for the keyboard to show up on the cable again…")
                    },
                );
            },
        );

        // 4. Flash the new version, through the factory firmware's updater.
        step(
            ui,
            4,
            if factory && backup_ok {
                Step::Now
            } else {
                Step::Later
            },
            &tr!("Flash {short}", short = short),
            t("About 1 minute. Do not unplug the cable or turn off the computer during this time."),
            |ui| {
                if flashing {
                    waiting(ui, t("Flashing… follow the bar at the bottom."));
                    return;
                }
                let Some(file) = &file else {
                    ui.colored_label(
                        red(),
                        tr!(
                            "File not found: firmware\\project\\{file}",
                            file = latest.file
                        ),
                    );
                    return;
                };
                let label = tr!("Flash {short}", short = short);
                if ui
                    .add_enabled(self.busy.is_none(), theme::primary(&label))
                    .clicked()
                {
                    self.prepare_flash(file, Some(latest.crc));
                    self.flash_factory = self.flash_confirm.is_some();
                }
            },
        );

        // 5. Test and confirm: opens by itself when the keyboard comes back with the new version.
        step(ui, 5, Step::Later, t("Test and confirm"), "", |_| {});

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
