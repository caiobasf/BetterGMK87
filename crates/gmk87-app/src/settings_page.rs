//! "Settings" page: the keyboard card (info, reset to defaults) and the app card (theme, about).

use eframe::egui::{self, pos2, vec2, Align2, CornerRadius, RichText, Sense, Stroke};
use gmk87_proto::device::{PRODUCT_ID, RECEIVER_PRODUCT_ID, VENDOR_ID};
use gmk87_proto::{DeviceId, DeviceSummary};

use crate::app::GmkApp;
use crate::firmware_versions::HISTORY;
use crate::i18n::t;
use crate::keyboard_settings::KeyboardSettings;
use crate::theme::{self, Accent, ThemeMode};
use crate::tr;
use crate::worker::{Conn, Request};

use crate::app_update::REPOSITORY;

fn sheet() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::panel())
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(24, 20))
}

/// The left column takes `share` of the width; the app is passed to both, one at a time.
fn columns(
    app: &mut GmkApp,
    ui: &mut egui::Ui,
    share: f32,
    left: impl FnOnce(&mut GmkApp, &mut egui::Ui),
    right: impl FnOnce(&mut GmkApp, &mut egui::Ui),
) {
    let gap = 18.0;
    let width = ((ui.available_width() - gap) * share).floor();
    let height = ui.available_height();
    let down = egui::Layout::top_down(egui::Align::Min);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(width, height), down, |ui| {
            ui.set_width(width);
            left(app, ui);
        });
        ui.add_space(gap);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), height), down, |ui| {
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

    /// Black or white drawn keyboard; chosen only here.
    fn board_color_spec(&mut self, ui: &mut egui::Ui) {
        use crate::board::BoardColor;
        let mut color = self.settings.board_color;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            theme::eyebrow(ui, t("Keyboard color"));
            ui.horizontal(|ui| {
                for (c, name) in [
                    (BoardColor::Black, t("Black")),
                    (BoardColor::White, t("White")),
                ] {
                    ui.selectable_value(&mut color, c, name);
                }
            });
        });
        if color != self.settings.board_color {
            self.settings.board_color = color;
            self.save_settings();
        }
    }

    pub fn settings_keyboard(&mut self, ui: &mut egui::Ui) {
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
                ui.add_space(14.0);
                self.board_color_spec(ui);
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

        columns(
            self,
            ui,
            0.6,
            |app, ui| {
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
                        .min_col_width(150.0)
                        .spacing([22.0, 16.0])
                        .show(ui, |ui| {
                            let serial =
                                serial.clone().unwrap_or_else(|| t("not provided").into());
                            theme::spec(ui, t("Serial number"), &serial);
                            theme::spec(ui, t("Firmware"), &firmware);
                            theme::spec(ui, t("USB revision"), &revision);
                            ui.end_row();
                            theme::spec(ui, "VID:PID", &ids);
                            theme::spec(ui, t("Interfaces"), &interfaces);
                            let device = if app.settings.device.is_some() {
                                t("chosen by hand")
                            } else {
                                t("automatic")
                            };
                            theme::spec(ui, t("Device"), device);
                            ui.end_row();
                            app.board_color_spec(ui);
                            ui.end_row();
                        });
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        if ui.button(t("Select device")).clicked() {
                            app.open_device_picker();
                        }
                        if app.settings.device.is_some()
                            && ui.button(t("Back to automatic")).clicked()
                        {
                            app.use_device(None);
                        }
                        if ui.button(t("Read again")).clicked() {
                            app.worker.send(Request::ListDevices);
                        }
                    });
                });
            },
            |app, ui| {
                sheet().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::eyebrow(ui, t("Versions"));
                    ui.add_space(6.0);
                    egui::Grid::new("versions")
                        .num_columns(2)
                        .min_col_width(120.0)
                        .spacing([22.0, 10.0])
                        .show(ui, |ui| {
                            theme::spec(ui, t("Firmware"), &firmware);
                            let app = format!("BetterGMK87 {}", env!("CARGO_PKG_VERSION"));
                            theme::spec(ui, t("Software"), &app);
                            ui.end_row();
                        });
                });
                ui.add_space(14.0);
                sheet().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::eyebrow(ui, t("Back to the start"));
                    ui.label(
                        RichText::new(t("Factory settings")).font(theme::legend(20.0)),
                    );
                    ui.label(
                        RichText::new(t(
                            "Lights, side LED and remapped keys go back to how they came. The uploaded screens, the macros and the firmware do not change.",
                        ))
                        .color(theme::muted()),
                    );
                    ui.add_space(8.0);
                    if ui
                        .add_enabled(
                            app.busy.is_none(),
                            egui::Button::new(t("Restore defaults…")),
                        )
                        .clicked()
                    {
                        app.reset_confirm = true;
                    }
                });
            },
        );
    }

    pub fn reset_dialog(&mut self, ctx: &egui::Context) {
        if !self.reset_confirm {
            return;
        }
        let modal = egui::Modal::new(egui::Id::unique("confirm_reset")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(t("Go back to factory settings?"));
            ui.add_space(6.0);
            ui.label(t(
                "The lights go back to the factory rainbow, the side LED to its default, and every remapped key returns to its original function.",
            ));
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Restore"))).clicked() {
                    choice = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
                    choice = Some(false);
                }
            });
            choice
        });
        match modal
            .inner
            .or_else(|| modal.should_close().then_some(false))
        {
            Some(true) => {
                self.reset_confirm = false;
                // Like "Restore all" on the keys page: no stored remaps, so each key returns to
                // its original function; lighting and side LED go to defaults and are applied.
                let mut fresh = KeyboardSettings::default();
                fresh.lights_set = true;
                fresh.side.set = true;
                self.settings.keyboard = fresh;
                self.keyboard_dirty = true;
                self.save_settings();
            }
            Some(false) => self.reset_confirm = false,
            None => {}
        }
    }

    pub fn settings_app(&mut self, ui: &mut egui::Ui) {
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
                            let system =
                                format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
                            theme::spec(ui, t("System"), &system);
                            theme::spec(ui, t("Latest firmware"), HISTORY[0].name);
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
                    ui.add_space(10.0);
                    let mut check = app.settings.check_app_updates;
                    let toggle = ui
                        .checkbox(&mut check, t("Check for app updates once a day"))
                        .on_hover_text(t(
                            "Asks GitHub for the latest release. Nothing about you or your keyboard is sent, and nothing is installed.",
                        ));
                    if toggle.changed() {
                        app.settings.check_app_updates = check;
                        app.save_settings();
                    }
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
        let [bg, side, card, mark] = theme::sample(light);
        p.rect_filled(area, 0.0, bg);
        let bar = egui::Rect::from_min_max(area.min, pos2(area.left() + 30.0, area.bottom()));
        p.rect_filled(bar, 0.0, side);
        for (i, w) in [44.0, 70.0].into_iter().enumerate() {
            let top = area.top() + 14.0 + i as f32 * 26.0;
            let r = egui::Rect::from_min_size(pos2(bar.right() + 10.0, top), vec2(w, 18.0));
            p.rect_filled(r, 3.0, card);
        }
        let dot = pos2(bar.center().x, area.top() + 16.0);
        p.circle_filled(dot, 4.0, mark);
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
