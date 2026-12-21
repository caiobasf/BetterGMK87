//! "Clocks" and "Shortcuts" pages.

use chrono::{Local, Timelike};
use eframe::egui::{self, Vec2};

use crate::app::{green, orange, red, texture, GmkApp, Message};
use crate::clock_face::{self, ClockFace, DigitStyle, PALETTES};
use crate::i18n::{t, t_dyn};
use crate::screens::Target;
use crate::shortcuts::{keys, Action, Shortcut};
use crate::theme;
use crate::tr;
use crate::worker::Request;

impl GmkApp {
    /// Keyboard clock only: it lives in the system drawings, using no screen frames.
    pub fn clocks_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
            let showing = self.current_target() == Some(Target::Clock);
            let show = egui::Button::selectable(showing, t("Show the clock now"));
            if ui.add_enabled(self.can_show(), show).clicked() {
                self.worker.send(Request::Show(Target::Clock));
            }
            if ui
                .add_enabled(
                    self.can_sync_time(),
                    egui::Button::new(t("Sync time")),
                )
                .on_hover_text(t("Writes the computer's time to the keyboard"))
                .on_disabled_hover_text(t(
                    "Over the cable with the factory firmware, or with project firmware v8 (also wireless)",
                ))
                .clicked()
            {
                self.worker.send(Request::SyncTime);
            }
        });
        ui.add_space(10.0);
        self.keyboard_clock(ui, ctx);
    }

    /// The keyboard's own clock: new palette and digits over the original drawings.
    fn keyboard_clock(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        theme::section(
            ui,
            t("Keyboard clock"),
            t("the clock that shows the minutes, with a different palette and different digits"),
        );
        if self.face_original.is_none() {
            // The copy imported here or, failing that, the one from a backup.
            let from_backup = || {
                self.backups()
                    .iter()
                    .filter(|b| b.has_system())
                    .find_map(|b| gmk87_proto::system_image::SystemImage::parse(b.system()?).ok())
            };
            let original = clock_face::load_original().or_else(from_backup);
            self.face_original = Some(
                original
                    .ok_or_else(|| t("there is no copy of the original drawings yet").to_string()),
            );
        }
        let original = match &self.face_original {
            Some(Ok(img)) => img.clone(),
            other => {
                let why = match other {
                    Some(Err(e)) => e.clone(),
                    _ => String::new(),
                };
                theme::card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(t(
                        "To build the variations, the app needs the copy of the keyboard's original drawings (system_000000.bin), made with project firmware v5.",
                    ));
                    ui.label(
                        egui::RichText::new(tr!(
                            "It is kept in backup\\original-artwork in the project folder. ({why})",
                            why = why
                        ))
                        .small()
                        .color(theme::muted()),
                    );
                    if ui.add(theme::primary(t("Open the drawings copy…"))).clicked() {
                        if let Some(file) = rfd::FileDialog::new()
                            .add_filter(t("Drawings copy"), &["bin"])
                            .pick_file()
                        {
                            self.face_original = Some(clock_face::import_original(&file));
                        }
                    }
                });
                return;
            }
        };

        let mut face = self.settings.clock_face;
        let wide = ui.available_width() > 900.0;
        let controls = |ui: &mut egui::Ui, face: &mut ClockFace| {
            ui.label(t("Colors"));
            ui.horizontal_wrapped(|ui| {
                for (name, palette) in PALETTES {
                    let name = t_dyn(name);
                    let name = name.as_str();
                    let selected = face.palette == palette;
                    let (rect, response) =
                        ui.allocate_exact_size(Vec2::new(96.0, 54.0), egui::Sense::click());
                    let p = ui.painter();
                    let c = |c: [u8; 3]| egui::Color32::from_rgb(c[0], c[1], c[2]);
                    p.rect_filled(rect, 6.0, c(palette.background));
                    p.text(
                        rect.center() - egui::vec2(0.0, 6.0),
                        egui::Align2::CENTER_CENTER,
                        "12:34",
                        theme::legend(17.0),
                        c(palette.foreground),
                    );
                    p.text(
                        rect.center_bottom() - egui::vec2(0.0, 9.0),
                        egui::Align2::CENTER_CENTER,
                        name,
                        egui::FontId::proportional(11.0),
                        c(palette.accent),
                    );
                    if selected || response.hovered() {
                        let stroke = egui::Stroke::new(
                            2.0,
                            if selected {
                                theme::accent()
                            } else {
                                theme::muted()
                            },
                        );
                        p.rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Outside);
                    }
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name)
                    });
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        face.palette = palette;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(t("Customize:"));
                ui.spacing_mut().interact_size = Vec2::new(34.0, 26.0);
                ui.color_edit_button_srgb(&mut face.palette.background)
                    .on_hover_text(t("Background"));
                ui.color_edit_button_srgb(&mut face.palette.foreground)
                    .on_hover_text(t("Numbers and text"));
                ui.color_edit_button_srgb(&mut face.palette.accent)
                    .on_hover_text(t("AM/PM and battery"));
                ui.color_edit_button_srgb(&mut face.palette.detail)
                    .on_hover_text(t("Background decorations"));
            });
            ui.add_space(6.0);
            ui.label(t("Digits"));
            ui.horizontal_wrapped(|ui| {
                for style in DigitStyle::ALL {
                    ui.selectable_value(&mut face.digits, style, style.label());
                }
            });
            ui.checkbox(
                &mut face.decor,
                t("Background decorations (line, square and ticks)"),
            );
        };
        let now = Local::now().naive_local();
        let key = (face, now.hour() * 60 + now.minute());
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if wide {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 500.0);
                        controls(ui, &mut face);
                    });
                    ui.vertical(|ui| self.face_preview_box(ui, ctx, key, &original));
                });
            } else {
                controls(ui, &mut face);
                ui.add_space(8.0);
                self.face_preview_box(ui, ctx, key, &original);
            }
        });
        if face != self.settings.clock_face {
            self.settings.clock_face = face;
            self.save_settings();
        }
    }

    fn face_preview_box(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        (face, minute): (ClockFace, u32),
        original: &gmk87_proto::system_image::SystemImage,
    ) {
        if self.face_built.as_ref().map(|(f, _)| *f) != Some(face) {
            self.face_built = Some((face, clock_face::build(original, &face)));
        }
        let Some((_, built)) = &self.face_built else {
            return;
        };
        if self.face_preview.as_ref().map(|(k, _)| *k) != Some((face, minute)) {
            let img = clock_face::preview(built, Local::now().naive_local());
            self.face_preview = Some(((face, minute), texture(ctx, "keyboard-clock", &img)));
        }
        if let Some((_, tex)) = &self.face_preview {
            ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(480.0, 270.0)));
        }
        ui.horizontal(|ui| {
            let protected = self.has_system_backup();
            let hint = if self.busy.is_some() {
                t("Wait for the current operation to finish")
            } else if !protected {
                t("First, make a backup that includes the clock drawings (Firmware page)")
            } else {
                t("Needs project firmware v7 connected (cable or 2.4 GHz)")
            };
            let can = self.can_write_clock() && protected;
            if ui
                .add_enabled(can, theme::primary(t("Write to the keyboard")))
                .on_disabled_hover_text(hint)
                .clicked()
            {
                if let Some((_, built)) = &self.face_built {
                    self.face_confirm = Some((built.bytes().to_vec(), false));
                }
            }
            if ui
                .add_enabled(can, egui::Button::new(t("Restore the original")))
                .on_hover_text(t("Writes the factory drawings again, from the saved copy"))
                .on_disabled_hover_text(hint)
                .clicked()
            {
                self.face_confirm = Some((original.bytes().to_vec(), true));
            }
            if ui.button(t("Save file…")).clicked() {
                if let Some(file) = rfd::FileDialog::new()
                    .set_file_name("clock_system_000000.bin")
                    .save_file()
                {
                    let built = self.face_built.as_ref().map(|(_, b)| b.bytes().to_vec());
                    let png = file.with_extension("png");
                    let result = built
                        .ok_or_else(|| t("nothing built").to_string())
                        .and_then(|b| std::fs::write(&file, b).map_err(|e| e.to_string()))
                        .and_then(|()| {
                            let (_, b) = self.face_built.as_ref().ok_or(t("nothing built"))?;
                            clock_face::preview(b, Local::now().naive_local())
                                .save(&png)
                                .map_err(|e| e.to_string())
                        });
                    self.face_note = Some(match result {
                        Ok(()) => Message {
                            ok: true,
                            text: tr!(
                                "Saved to {path} (and the preview as .png).",
                                path = file.display()
                            ),
                        },
                        Err(e) => Message {
                            ok: false,
                            text: tr!("Couldn't save: {error}", error = e),
                        },
                    });
                }
            }
        });
        if let Some(note) = &self.face_note {
            ui.colored_label(if note.ok { green() } else { red() }, &note.text);
        }
    }

    /// Asks for confirmation before rewriting the system drawings.
    pub fn clock_confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some((_, original)) = &self.face_confirm else {
            return;
        };
        let original = *original;
        let modal = egui::Modal::new(egui::Id::unique("confirm_clock")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.heading(if original {
                t("Restore the original clock?")
            } else {
                t("Write the clock to the keyboard?")
            });
            ui.add_space(6.0);
            ui.label(t(
                "Rewrites the keyboard's system drawings: background, numbers, months and the connection and battery icons. The screens' frames and the startup animation don't change.",
            ));
            ui.label(t(
                "Takes about 1 minute over 2.4 GHz (less over the cable). Don't turn the keyboard off meanwhile; if it gets interrupted, just write again. A copy of the factory drawings is kept on the computer so you can restore the original.",
            ));
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Flash"))).clicked() {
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
                if let Some((bytes, _)) = self.face_confirm.take() {
                    self.worker.send(Request::WriteClock(bytes));
                }
            }
            Some(false) => self.face_confirm = None,
            None => {}
        }
    }

    pub fn shortcuts_page(&mut self, ui: &mut egui::Ui) {
        ui.weak(t(
            "The shortcut stops working in other programs while this app is open. \"Screen N\" is the position in the list that is on the keyboard.",
        ));
        if let Err(e) = &self.hotkeys {
            ui.colored_label(orange(), tr!("Shortcuts are off: {error}", error = e));
        }
        ui.add_space(8.0);

        let mut list = self.settings.shortcuts.clone();
        let mut remove = None;
        egui::Grid::new("shortcuts")
            .num_columns(4)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                for (i, s) in list.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut s.ctrl, "Ctrl");
                        ui.checkbox(&mut s.alt, "Alt");
                        ui.checkbox(&mut s.shift, "Shift");
                        egui::ComboBox::from_id_salt(("key", i))
                            .selected_text(&s.key)
                            .width(60.0)
                            .show_ui(ui, |ui| {
                                for key in keys() {
                                    let text = key.clone();
                                    ui.selectable_value(&mut s.key, key, text);
                                }
                            });
                    });
                    egui::ComboBox::from_id_salt(("action", i))
                        .selected_text(self.action_label(s.action))
                        .width(220.0)
                        .show_ui(ui, |ui| {
                            let screens = (0..self.layout.screens.len() as u8).map(Action::Screen);
                            for a in [Action::Next, Action::Previous, Action::Clock]
                                .into_iter()
                                .chain(screens)
                            {
                                ui.selectable_value(&mut s.action, a, self.action_label(a));
                            }
                        });
                    if ui.button(t("Remove")).clicked() {
                        remove = Some(i);
                    }
                    match self.registered.get(i) {
                        Some(Ok(())) => ui.colored_label(green(), t("active")),
                        Some(Err(e)) => ui.colored_label(red(), e),
                        None => ui.label(""),
                    };
                    ui.end_row();
                }
            });
        if let Some(i) = remove {
            list.remove(i);
        }
        ui.add_space(6.0);
        if ui.button(t("+ Add shortcut")).clicked() {
            list.push(new_shortcut(&list));
        }
        if list != self.settings.shortcuts {
            self.settings.shortcuts = list;
            self.save_settings();
            self.register_shortcuts();
        }
    }

    fn action_label(&self, action: Action) -> String {
        match action {
            Action::Next => t("Next screen").into(),
            Action::Previous => t("Previous screen").into(),
            Action::Clock => self.layout.target_label(Target::Clock),
            Action::Screen(i) => self.layout.target_label(Target::Screen(i)),
        }
    }
}

/// Suggests Ctrl+Alt+number for the screen with the same number, skipping what is already in use.
fn new_shortcut(list: &[Shortcut]) -> Shortcut {
    (1..=9u8)
        .map(|n| Shortcut {
            key: n.to_string(),
            action: Action::Screen(n - 1),
            ..Shortcut::default()
        })
        .find(|s| list.iter().all(|o| o.label() != s.label()))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggested_shortcuts_do_not_repeat() {
        let mut list = vec![Shortcut::default()];
        for n in 1..=9u8 {
            let s = new_shortcut(&list);
            assert_eq!(s.action, Action::Screen(n - 1));
            list.push(s);
        }
    }
}
