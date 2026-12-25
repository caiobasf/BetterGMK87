//! Back to factory: erases the keyboard's settings and brings back the firmware it came with, the
//! one in the first backup. Never the project's.

use eframe::egui::{self, vec2, RichText, Sense, Stroke};
use gmk87_proto::chip::{identify_firmware, Origin};
use gmk87_proto::firmware_update::CRC_V0105;
use gmk87_proto::project_store::Banks;

use crate::app::GmkApp;
use crate::firmware_backup;
use crate::firmware_page::firmware_name;
use crate::i18n::t;
use crate::keyboard_settings::{GlobalLight, KeyboardSettings};
use crate::settings_page::sheet;
use crate::theme;
use crate::tr;
use crate::worker::{Conn, Request};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// The factory firmware is already running (or there is no real keyboard).
    SettingsOnly,
    /// It is still in the other bank: it starts when the keyboard is turned off and on.
    RollBack,
    /// Another version took its place: the image of the first backup is flashed.
    Flash { crc: u32 },
}

/// How to get to the factory firmware from here, or why it is not possible now.
/// `original` is the factory firmware of the first backup.
pub fn way(conn: &Conn, banks: Option<Banks>, original: Option<u32>) -> Result<Way, &'static str> {
    let features2 = match conn {
        Conn::Connected | Conn::Simulated => return Ok(Way::SettingsOnly),
        Conn::Project { wireless: true, .. } => return Err(t("Plug in the USB cable")),
        Conn::Project { features2, .. } => *features2,
        _ => return Err(t("No keyboard connected")),
    };
    // Up to v7 the project firmware only knows the way back to the factory V0105.
    if !features2.ab() {
        return Ok(Way::RollBack);
    }
    let Some(banks) = banks else {
        return Err(t("reading…"));
    };
    let there = banks.other_crc.is_some_and(|crc| match original {
        Some(original) => crc == original,
        None => identify_firmware(crc).1 == Origin::Factory,
    });
    match original {
        _ if there => Ok(Way::RollBack),
        Some(_) if !banks.can_update() => Err(t("Confirm or undo the version on trial first")),
        Some(crc) => Ok(Way::Flash { crc }),
        None => Err(t(
            "No backup with this keyboard's factory firmware and flash was found. Import it in Backups, on this page.",
        )),
    }
}

impl GmkApp {
    fn factory_way(&mut self) -> Result<Way, &'static str> {
        let original = firmware_backup::original(self.backups()).map(|o| o.crc);
        let banks = self.banks.as_ref().and_then(|b| b.as_ref().ok()).copied();
        way(&self.conn, banks, original)
    }

    pub fn reset_sheet(&mut self, ui: &mut egui::Ui) {
        let way = self.factory_way();
        let frame = sheet().stroke(Stroke::new(1.0, theme::red().gamma_multiply(0.6)));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(t("Back to factory settings"))
                    .font(theme::legend(20.0))
                    .color(theme::red()),
            );
            ui.label(t(
                "Erases all the keyboard's settings and brings back the firmware it came with, the one in your first backup. It cannot be undone.",
            ));
            ui.add_space(8.0);
            let restore = theme::danger(t("Restore factory settings…"));
            let ready = self.busy.is_none() && way.is_ok();
            if ui.add_enabled(ready, restore).clicked() {
                self.reset_confirm = way.ok();
                self.reset_ack = false;
                self.flash_typed.clear();
            }
            if let Err(why) = way {
                ui.colored_label(theme::orange(), why);
            }
        });
    }

    /// The factory firmware is marked to start; only turning the keyboard off and on is missing.
    pub fn factory_replug_sheet(&mut self, ui: &mut egui::Ui) {
        sheet().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::eyebrow(ui, t("Back to factory settings"));
            ui.label(
                RichText::new(t("One step left: turn the keyboard off and on"))
                    .font(theme::legend(20.0)),
            );
            ui.label(
                RichText::new(t(
                    "The current firmware cannot restart by itself, and the keyboard has a battery: just unplugging the cable is not enough.",
                ))
                .color(theme::muted()),
            );
            ui.add_space(8.0);
            crate::firmware_install::replug_picture(ui);
            crate::firmware_install::waiting(
                ui,
                t("Waiting for the keyboard to come back with the factory firmware…"),
            );
        });
    }

    /// The firmware part worked (or was not needed): now the settings.
    pub fn reset_keyboard(&mut self) {
        // The profile in use keeps what it has.
        self.settings.profile = None;
        let mut fresh = KeyboardSettings::default();
        fresh.ensure_animations();
        fresh.lights_set = true;
        fresh.side.set = true;
        self.settings.keyboard = fresh;
        self.settings.global_light = GlobalLight::default();
        self.worker
            .send(Request::GlobalLight(self.settings.global_light));
        self.commit_keyboard(false);
        if self.can_edit_macros() {
            let size = self.macro_buffer.as_ref().map_or(0, Vec::len);
            if size > 0 {
                self.macro_drafts = None;
                self.worker.send(Request::WriteMacros(vec![0; size]));
            }
        }
    }

    pub fn reset_dialog(&mut self, ctx: &egui::Context) {
        let Some(way) = self.reset_confirm else {
            return;
        };
        let macros = self.can_edit_macros();
        let word = t("FLASH");
        let modal = theme::modal("confirm_reset").show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(
                RichText::new(t("Go back to factory?"))
                    .font(theme::legend(22.0))
                    .color(theme::red()),
            );
            ui.add_space(6.0);
            let list = |ui: &mut egui::Ui, title: &str, items: &[&str], color| {
                ui.label(RichText::new(title).strong());
                for item in items {
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(vec2(12.0, 16.0), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 3.0, color);
                        ui.add(egui::Label::new(*item).wrap());
                    });
                }
                ui.add_space(6.0);
            };
            let mut lost = vec![
                t("Lighting: every layer, color and brightness"),
                t("Side LED"),
                t("Remapped keys"),
            ];
            if macros {
                lost.push(t("Macros stored on the keyboard"));
            }
            lost.push(t("Overall brightness and rest time"));
            if way != Way::SettingsOnly {
                lost.push(t("Project firmware, and what only works with it"));
            }
            list(ui, t("What is erased"), &lost, theme::red());
            let mut kept = vec![
                t("Saved profiles, which can be applied again"),
                t("Uploaded screens and the clock"),
            ];
            if way == Way::SettingsOnly {
                kept.push(t("Keyboard firmware"));
                if !macros {
                    kept.push(t("Macros: this firmware does not let the app change them"));
                }
            } else {
                kept.push(t(
                    "Keys and macros the factory firmware had already stored: the app cannot erase them",
                ));
                kept.push(t("Backups on this computer"));
            }
            list(ui, t("What stays"), &kept, theme::green());
            match way {
                Way::SettingsOnly => {}
                Way::RollBack => {
                    ui.label(t(
                        "The factory firmware is still stored on the keyboard. It starts when you turn the keyboard off and on, and the app shows how.",
                    ));
                }
                Way::Flash { crc } => {
                    ui.label(tr!(
                        "The firmware of your first backup, {name}, will be flashed to the keyboard.",
                        name = firmware_name(crc)
                    ));
                    if crc != CRC_V0105 {
                        ui.colored_label(
                            theme::red(),
                            t("From this version, the app cannot install the project firmware again."),
                        );
                    }
                    ui.colored_label(
                        theme::red(),
                        t("Do not unplug the cable or turn off the computer while flashing. This could brick the keyboard."),
                    );
                    ui.horizontal(|ui| {
                        ui.label(tr!("To flash, type {word}:", word = word));
                        let typed = egui::TextEdit::singleline(&mut self.flash_typed);
                        ui.add(typed.desired_width(120.0));
                    });
                }
            }
            ui.add_space(4.0);
            ui.checkbox(
                &mut self.reset_ack,
                t("I understand that this cannot be undone"),
            );
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                let typed = !matches!(way, Way::Flash { .. }) || self.flash_typed.trim() == word;
                let erase = theme::danger(t("Erase and restore"));
                if ui.add_enabled(self.reset_ack && typed, erase).clicked() {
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
        if let Some(erase) = choice {
            self.reset_confirm = None;
            self.reset_ack = false;
            match way {
                _ if !erase => {}
                Way::SettingsOnly => self.reset_keyboard(),
                // The settings are only erased when the worker says the firmware part worked.
                _ => self.worker.send(Request::FactoryReset(way)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gmk87_proto::project_store::Features2;

    const V8: u32 = 0x2EE7_8D02;
    const V9: u32 = 0x9A0F_F193;
    const V0111: u32 = 0xB890_4DD7;

    fn project(version: u8, wireless: bool) -> Conn {
        Conn::Project {
            version,
            wireless,
            upload: true,
            lights: true,
            video: true,
            side: true,
            system: true,
            read_flash: true,
            read_images: true,
            features2: Features2(if version >= 8 { 0x3F } else { 0 }),
        }
    }

    fn banks(other: Option<u32>) -> Banks {
        Banks {
            active: true,
            confirmed: true,
            other_valid: other.is_some(),
            other_active: false,
            bank: 0,
            crc: V9,
            other_crc: other,
        }
    }

    #[test]
    fn factory_firmware_only_loses_the_settings() {
        assert_eq!(way(&Conn::Connected, None, None), Ok(Way::SettingsOnly));
        assert!(way(&Conn::NotFound, None, None).is_err());
    }

    #[test]
    fn needs_the_cable() {
        let both = Some(banks(Some(CRC_V0105)));
        assert!(way(&project(9, true), both, Some(CRC_V0105)).is_err());
        assert!(way(&project(5, true), None, Some(CRC_V0105)).is_err());
    }

    #[test]
    fn rolls_back_while_the_factory_one_is_on_the_keyboard() {
        assert_eq!(way(&project(5, false), None, None), Ok(Way::RollBack));
        let there = Some(banks(Some(CRC_V0105)));
        let v9 = project(9, false);
        assert_eq!(way(&v9, there, Some(CRC_V0105)), Ok(Way::RollBack));
        assert_eq!(way(&v9, there, None), Ok(Way::RollBack));
    }

    #[test]
    fn never_goes_back_to_a_project_version() {
        let v9 = project(9, false);
        let updated = Some(banks(Some(V8)));
        let flash = Ok(Way::Flash { crc: CRC_V0105 });
        assert_eq!(way(&v9, updated, Some(CRC_V0105)), flash);
        assert_eq!(way(&v9, Some(banks(None)), Some(CRC_V0105)), flash);
        assert!(way(&v9, updated, None).is_err(), "no backup");
        assert!(way(&v9, None, Some(CRC_V0105)).is_err(), "banks not read");
    }

    #[test]
    fn the_backup_wins_over_another_factory_version() {
        let other = Some(banks(Some(V0111)));
        let got = way(&project(9, false), other, Some(CRC_V0105));
        assert_eq!(got, Ok(Way::Flash { crc: CRC_V0105 }));
    }

    #[test]
    fn a_version_on_trial_is_decided_first() {
        let trial = Banks {
            active: false,
            confirmed: false,
            other_active: true,
            ..banks(Some(V8))
        };
        assert!(way(&project(9, false), Some(trial), Some(CRC_V0105)).is_err());
    }
}
