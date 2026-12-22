//! Updates tab of the settings: versions on the keyboard and latest, update or install wizard, history.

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
    match name.strip_prefix("unknown ") {
        Some(rest) => tr!("unknown {crc}", crc = rest),
        None => t_dyn(&name),
    }
}

impl GmkApp {
    /// Before v8: the install wizard; with v8: bank state, version on trial and flashing.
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
        theme::eyebrow(ui, t("Update the firmware"));
        ui.add_space(2.0);
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.banks.is_none() && self.busy.is_none() {
                self.banks = Some(Err(t("reading…").into()));
                self.worker.send(Request::Banks);
            }
            let banks = match &self.banks {
                Some(Ok(b)) => *b,
                Some(Err(e)) => {
                    ui.colored_label(orange(), tr!("Banks: {error}", error = e));
                    if ui.button(t("Read again")).clicked() {
                        self.worker.send(Request::Banks);
                    }
                    return;
                }
                None => return,
            };
            if banks.other_crc.is_none() {
                ui.colored_label(
                    orange(),
                    t("The other bank has no intact firmware: there is no way back."),
                );
            }
            if banks.testing() {
                ui.label(
                    RichText::new(tr!(
                        "{name} installed and on trial",
                        name = firmware_name(banks.crc)
                    ))
                    .font(theme::legend(17.0)),
                );
                ui.label(t(
                    "Use the keyboard for a while and check it before confirming. Turning the keyboard off without confirming goes back to the previous version.",
                ));
                for item in [
                    t("all the keys, including Fn and the shortcuts with it"),
                    t("lights and side LED (Lighting page)"),
                    t("the screen: switching screens and the clock"),
                    t("2.4 GHz: unplug the cable, use it through the receiver, then plug the cable back in"),
                    t("macros (Macros page)"),
                ] {
                    ui.label(RichText::new(format!("•  {item}")).color(theme::muted()));
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let cable = !wireless && self.busy.is_none();
                    if ui
                        .add_enabled(cable, theme::primary(t("All good: confirm")))
                        .on_disabled_hover_text(t("Cable only"))
                        .clicked()
                    {
                        self.worker.send(Request::Confirm(true));
                    }
                    if ui
                        .add_enabled(cable, egui::Button::new(t("Go back to the previous one")))
                        .on_hover_text(t("The previous version starts when the keyboard is turned off and on again"))
                        .on_disabled_hover_text(t("Cable only"))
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
                    tr!("{name} is the latest version.", name = t(latest.name)),
                );
            } else if let Some(file) = firmware_versions::locate(latest) {
                ui.label(tr!(
                    "There is a newer version: {name}.",
                    name = t(latest.name)
                ));
                let label = tr!("Update to {name}", name = t(latest.name));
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
                    egui::Button::new(t("Flash another file…")),
                )
                .on_hover_text(t(
                    "Pick a .bin file; the project versions are in the history below",
                ))
                .on_disabled_hover_text(hint)
                .clicked()
            {
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter(t("GMK87 firmware"), &["bin"])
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
            t("Needs project v8 on the keyboard (see the wizard next to this)")
        } else if wireless {
            t("Plug in the USB cable")
        } else if self.busy.is_some() {
            t("Wait for the current operation to finish")
        } else if !protected {
            t("Make a backup first (factory firmware and flash)")
        } else if !banks.is_some_and(|b| b.can_update()) {
            t("Confirm or undo the version on trial first")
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
                    "the file's CRC32 is {file}, and this version's is {want}",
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
                    text: tr!("File rejected: {error}", error = e),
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

    /// Summaries show on hover; with v8 any project version can be flashed from here.
    fn history_list(&mut self, ui: &mut egui::Ui) {
        theme::eyebrow(ui, t("Version history"));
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
                        if ui.available_width() > 250.0 {
                            ui.label(
                                RichText::new(format!("{:08X}", v.crc))
                                    .monospace()
                                    .size(11.0)
                                    .color(theme::muted()),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if running {
                                theme::chip(ui, t("on the keyboard"), green());
                            } else if v.crc == 0xB890_4DD7 {
                                theme::chip(ui, t("do not install"), red());
                            } else if !v.factory() {
                                let why = if file.is_none() {
                                    Some(t("File not found in firmware\\project"))
                                } else {
                                    block
                                };
                                let button = egui::Button::new(RichText::new(t("Flash")).small())
                                    .min_size(egui::vec2(0.0, 22.0));
                                if ui
                                    .add_enabled(why.is_none(), button)
                                    .on_disabled_hover_text(why.unwrap_or_default())
                                    .clicked()
                                {
                                    chosen = file.clone().map(|f| (f, v.crc));
                                }
                                if !v.tested {
                                    theme::chip(ui, t("not tested"), orange());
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

    /// The user must type the word FLASH (translated) to confirm.
    pub fn flash_confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some((img, label)) = &self.flash_confirm else {
            return;
        };
        let crc = check_image(img).unwrap_or(0);
        let origin = identify_firmware(crc).1;
        let mark = has_mark(img);
        let label = label.clone();
        let word = t("FLASH");
        let modal = theme::modal("confirm_flash").show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(t("Flash firmware?"));
            ui.add_space(6.0);
            ui.label(tr!("Flash {label} to the keyboard's free bank.", label = label));
            match (origin, mark) {
                (_, true) => ui.label(t(
                    "After restarting, it stays on trial: check the keyboard and confirm here. Turning it off before confirming goes back to the current version.",
                )),
                (Origin::Project, false) => ui.colored_label(
                    red(),
                    t("This project version is older than v8: it becomes active right away and has no automatic way back to another factory version."),
                ),
                _ => ui.colored_label(
                    red(),
                    t("Factory firmware: it becomes active right away, with no way back. When it starts, it erases the other bank (the project version disappears) and may reset keys and macros. The backup stays on the computer."),
                ),
            };
            ui.label(t(
                "Do not unplug the cable or turn off the computer while flashing. This could brick the keyboard.",
            ));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(tr!("To flash, type {word}:", word = word));
                ui.add(egui::TextEdit::singleline(&mut self.flash_typed).desired_width(120.0));
            });
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                let ready = self.flash_typed.trim() == word;
                if ui.add_enabled(ready, theme::primary(t("Flash"))).clicked() {
                    choice = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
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

    /// Cached; reset after each new backup.
    pub fn backups(&mut self) -> &[Backup] {
        self.backups.get_or_insert_with(firmware_backup::list)
    }

    /// A verified system-graphics backup exists (needed to rewrite the clock).
    pub fn has_system_backup(&mut self) -> bool {
        self.backups().iter().any(Backup::has_system)
    }

    /// Re-reads the keyboard and the backups: on opening the page and on "Check now".
    pub fn check_updates(&mut self) {
        self.banks = None;
        self.backups = None;
        self.updates_checked = Some(chrono::Local::now());
        if self.keyboard_ready() && self.busy.is_none() {
            self.worker.send(Request::Refresh);
        }
    }

    fn updates_hero(&mut self, ui: &mut egui::Ui) {
        let ab = matches!(self.conn, Conn::Project { features2, .. } if features2.ab());
        if ab && self.banks.is_none() && self.busy.is_none() {
            self.banks = Some(Err(t("reading…").into()));
            self.worker.send(Request::Banks);
        }
        let latest = &HISTORY[0];
        let current = HISTORY.iter().find(|v| self.is_running(v));
        // "v8": the short name; strips the "Project " prefix before translating.
        let short = |name: &'static str| t(name.trim_start_matches("Project ")).to_string();
        let link = match self.conn {
            Conn::Project { wireless: true, .. } => t("over 2.4 GHz"),
            _ => t("over the cable"),
        };
        let (now, now_note) = match (&self.conn, current) {
            (_, Some(v)) => (
                short(v.name),
                tr!("Project firmware, {link}", link = link),
            ),
            (Conn::Connected, _) => (
                t("Factory").to_string(),
                t("Original firmware, over the cable").into(),
            ),
            (Conn::Simulated, _) => (
                t("Simulated").to_string(),
                t("No real keyboard").into(),
            ),
            _ => ("—".to_string(), t("No keyboard").into()),
        };
        let up_to_date = current.is_some_and(|v| v.crc == latest.crc);
        let testing = matches!(&self.banks, Some(Ok(b)) if b.testing());

        let frame = crate::settings_page::sheet();
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let column = |ui: &mut egui::Ui, label: &str, big: &str, note: &str, color| {
                    // Leaves room for the button on the right.
                    let room = (ui.available_width() - 170.0).max(90.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(room);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        theme::eyebrow(ui, label);
                        ui.label(RichText::new(big).font(theme::legend(46.0)).color(color));
                        ui.label(RichText::new(note).small().color(theme::muted()));
                    });
                };
                column(ui, t("On the keyboard"), &now, &now_note, theme::text());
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
                        t(" · not yet tested on a keyboard")
                    }
                );
                column(ui, t("Latest"), &short(latest.name), &note, accent);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                            if testing {
                                theme::chip(ui, t("New version on trial"), orange());
                            } else if up_to_date {
                                theme::chip(ui, t("Up to date"), green());
                            } else if current.is_some() || self.conn == Conn::Connected {
                                theme::chip(ui, t("Update available"), theme::accent());
                            } else {
                                theme::chip(ui, t("No keyboard"), theme::muted());
                            }
                            let when = self.updates_checked.map_or_else(
                                || t("Not checked yet").to_string(),
                                |at| tr!("Checked at {time}", time = at.format("%H:%M")),
                            );
                            ui.label(RichText::new(when).small().color(theme::muted()));
                            if ui
                                .add_enabled(
                                    self.busy.is_none(),
                                    egui::Button::new(t("Check now")),
                                )
                                .clicked()
                            {
                                self.check_updates();
                                self.check_app_update(&ui.ctx().clone(), true);
                            }
                        });
                    });
                });
            });
        });
    }

    fn app_update_banner(&mut self, ui: &mut egui::Ui) {
        let Some(release) = self.app_update_offer() else {
            return;
        };
        let frame = egui::Frame::new()
            .fill(theme::panel())
            .stroke(egui::Stroke::new(1.0, theme::accent()))
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(20, 14));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new(tr!(
                            "BetterGMK87 {version} is available",
                            version = release.version
                        ))
                        .strong(),
                    );
                    let note = tr!(
                        "You have {version}. Updating is optional: the app keeps working as it is.",
                        version = crate::app_update::current()
                    );
                    ui.label(RichText::new(note).small().color(theme::muted()));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(theme::primary(t("Download"))).clicked() {
                        let _ = std::process::Command::new("explorer")
                            .arg(&release.url)
                            .spawn();
                    }
                    if ui.button(t("Dismiss")).clicked() {
                        self.settings.dismissed_app_version = Some(release.version.to_string());
                        self.save_settings();
                    }
                    if !release.notes.is_empty() && ui.button(t("What's new")).clicked() {
                        self.update_notes_open = true;
                    }
                });
            });
        });
        ui.add_space(12.0);
    }

    pub fn update_notes_dialog(&mut self, ctx: &egui::Context) {
        if !self.update_notes_open {
            return;
        }
        let Some(release) = self.app_update_offer() else {
            self.update_notes_open = false;
            return;
        };
        let modal = theme::modal("update_notes").show(ctx, |ui| {
            ui.set_width(460.0);
            ui.heading(tr!("What's new in {version}", version = release.version));
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                ui.label(&release.notes);
            });
            ui.add_space(10.0);
            ui.button(t("Close")).clicked()
        });
        if modal.inner || modal.should_close() {
            self.update_notes_open = false;
        }
    }

    /// The app's own version and the once-a-day check.
    fn app_version_sheet(&mut self, ui: &mut egui::Ui) {
        use crate::app_update::State;
        crate::settings_page::sheet().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                theme::spec(ui, t("App"), &format!("BetterGMK87 {}", crate::app_update::current()));
                ui.add_space(12.0);
                if self.settings.check_app_updates {
                    let (text, color) = match self.app_update.state() {
                        // Found before the app was last closed.
                        State::Idle if self.app_update_offer().is_some() => {
                            (t("Update available"), theme::accent())
                        }
                        State::Idle => (t("Not checked yet"), theme::muted()),
                        State::Checking => (t("Checking for app updates…"), theme::muted()),
                        State::UpToDate => (t("The app is up to date"), green()),
                        State::Failed(_) => (t("Could not check for app updates"), orange()),
                        State::Available(_) => (t("Update available"), theme::accent()),
                    };
                    theme::chip(ui, text, color);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut check = self.settings.check_app_updates;
                    let toggle = ui
                        .checkbox(&mut check, t("Check for app updates once a day"))
                        .on_hover_text(t(
                            "Asks GitHub for the latest release. Nothing about you or your keyboard is sent, and nothing is installed.",
                        ));
                    if toggle.changed() {
                        self.settings.check_app_updates = check;
                        self.save_settings();
                    }
                });
            });
        });
        ui.add_space(12.0);
    }

    pub fn updates_page(&mut self, ui: &mut egui::Ui) {
        self.app_update_banner(ui);
        self.app_version_sheet(ui);
        if !self.keyboard_ready() {
            ui.label(
                RichText::new(t("Connect a keyboard to see its firmware updates."))
                    .color(theme::muted()),
            );
            return;
        }
        self.updates_hero(ui);
        ui.add_space(16.0);
        let gap = 18.0;
        let total = ui.available_width();
        let share = if total < 860.0 { 0.5 } else { 0.57 };
        let left = ((total - gap) * share).floor();
        ui.horizontal_top(|ui| {
            let down = egui::Layout::top_down(egui::Align::Min);
            ui.allocate_ui_with_layout(egui::vec2(left, 0.0), down, |ui| {
                ui.set_width(left);
                self.update_section(ui);
            });
            ui.add_space(gap);
            ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 0.0), down, |ui| {
                self.history_list(ui);
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t("Backups:"))
                            .small()
                            .color(theme::muted()),
                    );
                    if ui.small_button(t("Open folder")).clicked() {
                        let dir = firmware_backup::root();
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                    }
                    if ui
                        .small_button(t("Import…"))
                        .on_hover_text(t(
                            "Brings in the flash, firmwares and drawings from a folder of an existing backup",
                        ))
                        .clicked()
                    {
                        self.import_backup();
                    }
                });
            });
        });
    }

    /// Imports a backup made outside the app (e.g. by the flasher tool).
    fn import_backup(&mut self) {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let result = firmware_backup::scan_folder(&dir)
            .and_then(|c| firmware_backup::save(&c, &format!("imported from {}", dir.display())));
        self.backup_note = Some(match result {
            Ok(_) => Message {
                ok: true,
                text: t("Backup imported and verified.").into(),
            },
            Err(e) => Message {
                ok: false,
                text: tr!("Could not import: {error}", error = e),
            },
        });
        self.backups = None;
    }
}
