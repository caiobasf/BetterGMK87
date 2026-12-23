//! "Settings" page: the general tab (keyboard, factory settings, about) and the interface tab.

use eframe::egui::{self, pos2, vec2, Align2, RichText, Sense, Stroke};
use gmk87_proto::device::{PRODUCT_ID, RECEIVER_PRODUCT_ID, VENDOR_ID};
use gmk87_proto::{DeviceId, DeviceSummary};

use crate::app::GmkApp;
use crate::firmware_versions::HISTORY;
use crate::i18n::t;
use crate::keyboard_settings::{GlobalLight, KeyboardSettings};
use crate::theme::{self, Accent, ThemeMode};
use crate::tr;
use crate::worker::{Conn, Request};

use crate::app_update::REPOSITORY;

pub fn sheet() -> egui::Frame {
    theme::card().inner_margin(egui::Margin::symmetric(20, 16))
}

/// The left column takes `share` of the width; the app is passed to both, one at a time.
pub fn columns(
    app: &mut GmkApp,
    ui: &mut egui::Ui,
    share: f32,
    left: impl FnOnce(&mut GmkApp, &mut egui::Ui),
    right: impl FnOnce(&mut GmkApp, &mut egui::Ui),
) {
    let gap = 18.0;
    let width = ((ui.available_width() - gap) * share).floor();
    let down = egui::Layout::top_down(egui::Align::Min);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(width, 0.0), down, |ui| {
            ui.set_width(width);
            left(app, ui);
        });
        ui.add_space(gap);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), down, |ui| {
            right(app, ui)
        });
    });
}

fn open(target: &std::path::Path) {
    let _ = std::fs::create_dir_all(target);
    let _ = std::process::Command::new("explorer").arg(target).spawn();
}

impl GmkApp {
    fn keyboard_summary(&self) -> Option<&DeviceSummary> {
        let list = self.devices.as_ref()?.as_ref().ok()?;
        let wireless = matches!(self.conn, Conn::Project { wireless: true, .. });
        let want = self
            .settings
            .device
            .map(DeviceId::from)
            .unwrap_or(DeviceId {
                vendor_id: VENDOR_ID,
                product_id: if wireless {
                    RECEIVER_PRODUCT_ID
                } else {
                    PRODUCT_ID
                },
            });
        list.iter().find(|d| d.id == want)
    }

    pub fn firmware_label(&self) -> String {
        if let Some(v) = HISTORY.iter().find(|v| self.is_running(v)) {
            return v.name.to_string();
        }
        match &self.conn {
            Conn::Project { version, .. } => tr!("Project v{version}", version = version),
            Conn::Connected => t("Factory").into(),
            Conn::Simulated => t("Simulated").into(),
            _ => "—".into(),
        }
    }

    /// Black or white drawn keyboard.
    fn board_color_spec(&mut self, ui: &mut egui::Ui) {
        use crate::board::BoardColor;
        let mut color = self.settings.board_color;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            theme::eyebrow(ui, t("Keyboard color"));
            ui.horizontal(|ui| {
                for c in BoardColor::ALL {
                    ui.selectable_value(&mut color, c, c.label());
                }
            });
        });
        if color != self.settings.board_color {
            self.settings.board_color = color;
            self.save_settings();
        }
    }

    pub fn settings_general(&mut self, ui: &mut egui::Ui) {
        columns(
            self,
            ui,
            0.58,
            |app, ui| {
                app.keyboard_sheet(ui);
                if app.keyboard_ready() {
                    ui.add_space(12.0);
                    app.lights_sheet(ui);
                }
            },
            |app, ui| {
                app.about_sheet(ui);
                ui.add_space(12.0);
                app.privacy_sheet(ui);
                if app.keyboard_ready() {
                    ui.add_space(12.0);
                    app.reset_sheet(ui);
                }
            },
        );
    }

    fn keyboard_sheet(&mut self, ui: &mut egui::Ui) {
        if !self.keyboard_ready() {
            sheet().show(ui, |ui| {
                ui.set_width(ui.available_width());
                theme::eyebrow(ui, t("Your keyboard"));
                ui.label(RichText::new(t("No keyboard connected")).font(theme::legend(26.0)));
                ui.label(
                    RichText::new(t("Connect the GMK87 with the cable or the 2.4 GHz receiver."))
                        .color(theme::muted()),
                );
                ui.add_space(8.0);
                if ui
                    .add(theme::primary(t("Select device")))
                    .clicked()
                {
                    self.open_device_picker();
                }
            });
            return;
        }
        let simulated = self.conn == Conn::Simulated;
        let summary = (!simulated)
            .then(|| self.keyboard_summary().cloned())
            .flatten();
        let (color, link, _) = self.connection();
        let firmware = self.firmware_label();
        let none = || "—".to_string();
        let model = if simulated {
            t("Simulated GMK87").to_string()
        } else {
            summary
                .as_ref()
                .and_then(|s| s.product.clone())
                .filter(|p| !p.trim().is_empty())
                .unwrap_or_else(|| "GMK87".into())
        };
        let maker = summary
            .as_ref()
            .and_then(|s| s.manufacturer.clone())
            .unwrap_or_else(|| {
                if simulated {
                    t("No real device")
                } else {
                    "Zuoya"
                }
                .into()
            });
        let serial = summary.as_ref().and_then(|s| s.serial.clone());
        let revision = summary
            .as_ref()
            .map_or_else(none, |s| format!("{:04X}", s.revision));
        let ids = summary.as_ref().map_or_else(none, |s| {
            format!("{:04X}:{:04X}", s.id.vendor_id, s.id.product_id)
        });
        let interfaces = summary.as_ref().map_or_else(none, |s| {
            let mut v = Vec::new();
            if s.config {
                v.push(t("screen"));
            }
            if s.via {
                v.push("VIA");
            }
            if v.is_empty() {
                none()
            } else {
                v.join(" · ")
            }
        });

                sheet().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            theme::eyebrow(ui, t("Your keyboard"));
                            ui.label(RichText::new(&model).font(theme::legend(34.0)));
                            ui.label(RichText::new(&maker).color(theme::muted()));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            theme::chip(ui, link, color);
                        });
                    });
                    ui.add_space(18.0);
                    egui::Grid::new("device_card")
                        .num_columns(3)
                        .min_col_width(120.0)
                        .spacing([18.0, 16.0])
                        .show(ui, |ui| {
                            let serial =
                                serial.clone().unwrap_or_else(|| t("not provided").into());
                            theme::spec(ui, t("Serial number"), &serial);
                            theme::spec(ui, t("Firmware"), &firmware);
                            theme::spec(ui, t("USB revision"), &revision);
                            ui.end_row();
                            theme::spec(ui, "VID:PID", &ids);
                            theme::spec(ui, t("Interfaces"), &interfaces);
                            let device = if self.settings.device.is_some() {
                                t("chosen by hand")
                            } else {
                                t("automatic")
                            };
                            theme::spec(ui, t("Device"), device);
                            ui.end_row();
                        });
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        if ui.button(t("Select device")).clicked() {
                            self.open_device_picker();
                        }
                        if self.settings.device.is_some()
                            && ui.button(t("Back to automatic")).clicked()
                        {
                            self.use_device(None);
                        }
                        if ui.button(t("Read again")).clicked() {
                            self.worker.send(Request::ListDevices);
                        }
                    });
                });
    }

    /// What applies to every light, whatever the profile.
    fn lights_sheet(&mut self, ui: &mut egui::Ui) {
        let mut g = self.settings.global_light;
        // The factory firmware keeps every change in its flash, which wears out.
        let can_rest = matches!(self.conn, Conn::Project { .. } | Conn::Simulated);
        sheet().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::eyebrow(ui, t("Keyboard settings"));
            ui.label(RichText::new(t("Lights and rest")).font(theme::legend(20.0)));
            ui.add_space(4.0);
            ui.checkbox(&mut g.on, t("Keyboard lights on"))
                .on_hover_text(t("Turns off all the keys and the side LED, whatever the profile"));
            ui.add_space(6.0);
            ui.add_enabled_ui(g.on, |ui| {
                theme::slider(
                    ui,
                    t("Overall brightness"),
                    &mut g.brightness,
                    10..=100,
                    |v| format!("{v}%"),
                );
                ui.add_space(10.0);
                theme::eyebrow(ui, t("Turn the lights off without use"));
                ui.add_enabled_ui(can_rest, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for minutes in GlobalLight::IDLE_CHOICES {
                            let text = match minutes {
                                0 => t("Never").to_string(),
                                n => tr!("{n} min", n = n),
                            };
                            ui.selectable_value(&mut g.idle_minutes, minutes, text);
                        }
                    });
                });
            });
            let note = if can_rest {
                t("Counts the time without keys or mouse on this computer, with the app open. Any key or the mouse brings the lights back.")
            } else {
                t("Turning off without use needs the project firmware.")
            };
            ui.label(RichText::new(note).small().color(theme::muted()));
            ui.label(
                RichText::new(t(
                    "Without the cable, the keyboard also goes to sleep by itself to save battery. That time belongs to its firmware and cannot be changed here.",
                ))
                .small()
                .color(theme::muted()),
            );
        });
        self.set_global_light(g);
        if self.global_light_unsaved && !ui.input(|i| i.pointer.any_down()) {
            self.global_light_unsaved = false;
            self.save_settings();
        }
    }

    fn set_global_light(&mut self, g: GlobalLight) {
        if g == self.settings.global_light {
            return;
        }
        self.settings.global_light = g;
        // To turn the lights off and bring them back, the app must know what they were.
        let (k, side) = (&self.settings.keyboard, self.side_live());
        if !k.lights_set || (side && !k.side.set) {
            self.adopt_keyboard(|k| {
                k.ensure_animations();
                k.lights_set = true;
                k.side.set |= side;
            });
            self.keyboard_dirty = true;
        }
        self.worker.send(Request::GlobalLight(g));
        self.global_light_unsaved = true;
    }

    /// On the Lighting page, why the keyboard does not look like the drawing.
    pub fn global_light_note(&mut self, ui: &mut egui::Ui) {
        let mut g = self.settings.global_light;
        if g.on && g.brightness >= 100 {
            return;
        }
        ui.horizontal(|ui| {
            let text = if g.on {
                tr!("The overall brightness is at {n}%.", n = g.brightness)
            } else {
                t("The keyboard lights are turned off in Settings.").to_string()
            };
            ui.label(RichText::new(text).color(theme::orange()));
            let button = if g.on { t("Back to 100%") } else { t("Turn on") };
            if ui.button(button).clicked() {
                if g.on {
                    g.brightness = 100;
                }
                g.on = true;
                self.set_global_light(g);
                self.global_light_unsaved = false;
                self.save_settings();
            }
        });
        ui.add_space(6.0);
    }

    fn reset_sheet(&mut self, ui: &mut egui::Ui) {
        let frame = sheet().stroke(Stroke::new(1.0, theme::red().gamma_multiply(0.6)));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(t("Back to factory settings"))
                    .font(theme::legend(20.0))
                    .color(theme::red()),
            );
            ui.label(t(
                "You will lose all the keyboard's settings: lights, side LED, remapped keys and macros. It cannot be undone.",
            ));
            ui.add_space(8.0);
            let restore = theme::danger(t("Restore factory settings…"));
            if ui.add_enabled(self.busy.is_none(), restore).clicked() {
                self.reset_confirm = true;
                self.reset_ack = false;
            }
        });
    }

    fn reset_keyboard(&mut self) {
        // The profile in use keeps what it has: it is the way back.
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

    fn about_sheet(&mut self, ui: &mut egui::Ui) {
        sheet().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::eyebrow(ui, t("About"));
            ui.label(RichText::new("BetterGMK87").font(theme::legend(30.0)));
            ui.label(
                RichText::new(t(
                    "Screen, lights, keys and firmware for the Zuoya GMK87, plus the screen that follows Claude Code.",
                ))
                .color(theme::muted()),
            );
            ui.add_space(14.0);
            egui::Grid::new("about")
                .num_columns(2)
                .min_col_width(130.0)
                .spacing([22.0, 14.0])
                .show(ui, |ui| {
                    theme::spec(ui, t("Version"), env!("CARGO_PKG_VERSION"));
                    let build = if cfg!(debug_assertions) {
                        t("development")
                    } else {
                        t("release")
                    };
                    theme::spec(ui, t("Build"), build);
                    ui.end_row();
                    let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
                    theme::spec(ui, t("System"), &system);
                    theme::spec(ui, t("Latest firmware"), t(HISTORY[0].name));
                    ui.end_row();
                });
            ui.add_space(14.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(t("Settings folder")).clicked() {
                    open(&crate::claude::app_dir());
                }
                if ui.button(t("Logs folder")).clicked() {
                    open(&crate::logging::log_dir());
                }
                if ui.button(t("Code on GitHub")).clicked() {
                    let _ = std::process::Command::new("explorer")
                        .arg(REPOSITORY)
                        .spawn();
                }
            });
        });
    }

    fn privacy_sheet(&mut self, ui: &mut egui::Ui) {
        sheet().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::eyebrow(ui, t("Privacy"));
            let mut on = self.settings.crash_reports;
            if ui
                .checkbox(&mut on, t("Keep a report when the app crashes"))
                .changed()
            {
                self.settings.crash_reports = on;
                crate::crash::set_enabled(on);
                self.save_settings();
            }
            ui.label(
                RichText::new(t(
                    "It stays on this computer. The next time the app opens, it shows you the report and you decide whether to send it.",
                ))
                .small()
                .color(theme::muted()),
            );
            ui.add_space(4.0);
            if ui.button(t("Terms and privacy")).clicked() {
                let file = match self.settings.language {
                    crate::i18n::Language::Pt => "terms-pt.txt",
                    _ => "terms-en.txt",
                };
                let _ = std::process::Command::new("explorer")
                    .arg(format!("{REPOSITORY}/blob/main/installer/{file}"))
                    .spawn();
            }
        });
    }

    pub fn reset_dialog(&mut self, ctx: &egui::Context) {
        if !self.reset_confirm {
            return;
        }
        let macros = self.can_edit_macros();
        let modal = theme::modal("confirm_reset").show(ctx, |ui| {
            ui.set_width(430.0);
            ui.label(
                RichText::new(t("Lose all the keyboard's settings?"))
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
                        ui.label(*item);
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
            list(ui, t("What is erased"), &lost, theme::red());
            let mut kept = vec![
                t("Saved profiles, which can be applied again"),
                t("Uploaded screens and the clock"),
                t("Keyboard firmware"),
            ];
            if !macros {
                kept.push(t("Macros: this firmware does not let the app change them"));
            }
            list(ui, t("What stays"), &kept, theme::green());
            ui.checkbox(
                &mut self.reset_ack,
                t("I understand that this cannot be undone"),
            );
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                let erase = theme::danger(t("Erase and restore"));
                if ui.add_enabled(self.reset_ack, erase).clicked() {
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
            self.reset_confirm = false;
            self.reset_ack = false;
            if erase {
                self.reset_keyboard();
            }
        }
    }

    pub fn settings_interface(&mut self, ui: &mut egui::Ui) {
        // The language list has a name written in Chinese.
        theme::load_cjk(ui.ctx());
        let mut look = self.settings.appearance;
        columns(
            self,
            ui,
            0.55,
            |_, ui| {
                sheet().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::eyebrow(ui, t("Theme"));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        for mode in ThemeMode::ALL {
                            if theme_tile(ui, mode, look.mode == mode).clicked() {
                                look.mode = mode;
                            }
                        }
                    });
                    ui.add_space(18.0);
                    theme::eyebrow(ui, t("Accent color"));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        for accent in Accent::ALL {
                            if accent_dot(ui, accent, look.accent == accent).clicked() {
                                look.accent = accent;
                            }
                        }
                    });
                    ui.add_space(18.0);
                    theme::eyebrow(ui, t("Preview"));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let _ = ui.add(theme::primary(t("Main button")));
                        let _ = ui.button(t("Button"));
                        theme::chip(ui, t("Up to date"), theme::green());
                        theme::chip(ui, t("Highlight"), theme::accent());
                    });
                });
            },
            |app, ui| {
                sheet().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::eyebrow(ui, t("Language"));
                    ui.add_space(4.0);
                    let mut language = app.settings.language;
                    ui.horizontal_wrapped(|ui| {
                        for lang in crate::i18n::Language::ALL {
                            ui.selectable_value(&mut language, lang, lang.native());
                        }
                    });
                    if language != app.settings.language {
                        app.settings.language = language;
                        app.save_settings();
                    }
                    ui.add_space(18.0);
                    app.board_color_spec(ui);
                });
            },
        );
        if look != self.settings.appearance {
            self.settings.appearance = look;
            self.save_settings();
        }
    }
}

fn theme_tile(ui: &mut egui::Ui, mode: ThemeMode, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(128.0, 104.0), Sense::click());
    let p = ui.painter();
    let shot = egui::Rect::from_min_size(rect.min, vec2(rect.width(), 78.0));
    let draw = |p: &egui::Painter, area: egui::Rect, light: bool| {
        let [back, glass, mark] = theme::sample(light);
        p.rect_filled(area, 8.0, back);
        let livery = theme::Livery {
            top: area.top() + 14.0,
            stripe: 3.5,
            bend: area.right() - 26.0,
            angle: 0.6,
        };
        theme::stripes(p, area, livery, 1.0);
        let area = area.shrink(5.0);
        let side = area.with_max_x(area.left() + 26.0);
        p.rect_filled(side, 5.0, glass);
        p.circle_filled(pos2(side.center().x, side.top() + 10.0), 4.0, mark);
        let card = egui::Rect::from_min_max(pos2(side.right() + 12.0, area.top() + 34.0), area.max);
        p.rect_filled(card, 5.0, glass);
        for r in [side, card] {
            let edge = Stroke::new(1.0, mark.gamma_multiply(0.16));
            p.rect_stroke(r, 5.0, edge, egui::StrokeKind::Inside);
        }
    };
    let clip = p.with_clip_rect(shot);
    match mode {
        ThemeMode::Dark => draw(&clip, shot, false),
        ThemeMode::Light => draw(&clip, shot, true),
        ThemeMode::System => {
            draw(&clip, shot, false);
            let half = egui::Rect::from_min_max(pos2(shot.center().x, shot.top()), shot.max);
            draw(&p.with_clip_rect(half), shot, true);
        }
    }
    let ring = if selected {
        Stroke::new(2.0, theme::accent())
    } else if response.hovered() {
        Stroke::new(1.0, theme::muted())
    } else {
        Stroke::new(1.0, theme::line())
    };
    p.rect_stroke(shot, 8.0, ring, egui::StrokeKind::Outside);
    let color = if selected {
        theme::text()
    } else {
        theme::muted()
    };
    p.text(
        pos2(rect.left() + 2.0, rect.bottom() - 10.0),
        Align2::LEFT_CENTER,
        mode.label(),
        egui::FontId::proportional(13.0),
        color,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, mode.label())
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn accent_dot(ui: &mut egui::Ui, accent: Accent, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(62.0, 58.0), Sense::click());
    let p = ui.painter();
    let c = pos2(rect.center().x, rect.top() + 18.0);
    p.circle_filled(c, 15.0, accent.color());
    if selected {
        p.circle_stroke(c, 19.5, Stroke::new(2.0, accent.color()));
    } else if response.hovered() {
        p.circle_stroke(c, 19.5, Stroke::new(1.0, theme::line()));
    }
    let color = if selected {
        theme::text()
    } else {
        theme::muted()
    };
    p.text(
        pos2(rect.center().x, rect.bottom() - 8.0),
        Align2::CENTER_CENTER,
        accent.label(),
        egui::FontId::proportional(12.0),
        color,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, accent.label())
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
