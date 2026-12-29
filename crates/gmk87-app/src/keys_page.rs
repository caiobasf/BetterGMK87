//! "Keys" page: changes a key's function, on the normal layer or the Fn layer, and the macros.

use eframe::egui::{self, vec2, Align2, Color32, CornerRadius, Pos2, RichText, Stroke, StrokeKind};
use gmk87_proto::project_store::macros::{self, Part};

use crate::app::GmkApp;
use crate::i18n::t;
use crate::tr;
use crate::worker::{Conn, Request};
use crate::{board, keycodes, theme};

/// One of the keyboard's 16 macro slots, as edited in the Macros page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroDraft {
    text: String,
    /// Macros with actions beyond text stay as they are.
    editable: bool,
    /// Shown in the list: it has something saved, or the user just added it.
    listed: bool,
}

impl MacroDraft {
    fn new(parts: &[Part]) -> Self {
        let text = parts.iter().map(|p| match p {
            Part::Text(t) => t.as_str(),
            Part::Action(_) => "[action]",
        });
        Self {
            text: text.collect(),
            editable: parts.iter().all(|p| matches!(p, Part::Text(_))),
            listed: !parts.is_empty(),
        }
    }

    fn clear(&mut self, listed: bool) {
        *self = Self {
            text: String::new(),
            editable: true,
            listed,
        };
    }

    /// `old` is what the slot has on the keyboard.
    fn parts(&self, old: Vec<Part>) -> Vec<Part> {
        if !self.editable {
            old
        } else if self.text.is_empty() {
            Vec::new()
        } else {
            vec![Part::Text(self.text.clone())]
        }
    }
}

/// Slot for a new macro; one that no key uses comes first.
fn free_slot(drafts: &[MacroDraft], in_use: impl Fn(u8) -> bool) -> Option<usize> {
    let free = || (0..drafts.len()).filter(|&i| !drafts[i].listed);
    free().find(|&i| !in_use(i as u8)).or_else(|| free().next())
}

/// HID code of Esc: on the real keyboard it lets go of the key being remapped.
const ESC: u16 = 0x29;

impl GmkApp {
    fn can_remap(&self) -> bool {
        match self.conn {
            Conn::Project { .. } => self.keymap.is_some(),
            Conn::Simulated => true,
            _ => false,
        }
    }

    /// The user's remap, else the one read from the keyboard, else the factory one.
    pub fn key_code(&self, layer: u8, position: u8) -> u16 {
        if let Some(r) = self.settings.keyboard.remap(layer, position) {
            return r.code;
        }
        let i = usize::from(position);
        let layers = self.keymap.as_ref();
        layers
            .and_then(|m| m.get(usize::from(layer))?.get(i).copied())
            .unwrap_or(if layer == 0 {
                keycodes::FACTORY[i]
            } else {
                keycodes::NONE
            })
    }

    /// First click picks the key to remap; a click on another key gives it that function.
    pub fn keys_touch(&mut self, touch: &board::Touch) {
        let Some(clicked) = touch.clicked else {
            return;
        };
        match self.key {
            Some(source) if source == clicked => self.cancel_remap(),
            // On the macros tab another key is just another key to give a macro.
            Some(source) if self.can_remap() && !self.is_fn(source) && !self.keys_macros => {
                let c = keycodes::FACTORY[usize::from(clicked)];
                if c != keycodes::NONE && keycodes::short(c) != "Fn" {
                    self.choose_target(source, c);
                }
            }
            _ => {
                self.key = Some(clicked);
                self.remap_target = None;
            }
        }
    }

    fn cancel_remap(&mut self) {
        self.key = None;
        self.remap_target = None;
    }

    fn is_fn(&self, position: u8) -> bool {
        keycodes::short(self.key_code(self.layer, position)) == "Fn"
    }

    /// Asks first, unless it goes back to what the key had.
    fn choose_target(&mut self, position: u8, c: u16) {
        let code = self.key_code(self.layer, position);
        if c == code {
            self.remap_target = None;
        } else if self
            .settings
            .keyboard
            .remap(self.layer, position)
            .is_some_and(|r| r.original == c)
        {
            self.settings
                .keyboard
                .set_key(self.layer, position, c, code);
            self.keyboard_dirty = true;
            self.remap_target = None;
        } else {
            self.remap_target = Some(c);
        }
    }

    pub fn waiting_for_target(&self) -> bool {
        self.page == crate::app::Page::Keys
            && self.key.is_some()
            && self.remap_target.is_none()
            && self.can_remap()
    }

    pub fn keys_page(&mut self, ui: &mut egui::Ui) {
        let n = self.settings.keyboard.remaps.len();
        if n > 0 {
            ui.horizontal(|ui| {
                ui.label(match n {
                    1 => t("1 key changed").to_string(),
                    _ => tr!("{n} keys changed", n = n),
                });
                if ui.button(t("Restore all")).clicked() {
                    self.settings.keyboard.remaps.clear();
                    self.keyboard_dirty = true;
                }
            });
        }
        if !self.can_remap() {
            ui.horizontal(|ui| {
                if matches!(self.conn, Conn::Project { .. }) {
                    ui.colored_label(theme::orange(), t("The keys haven't been read yet."));
                    if ui.button(t("Read now")).clicked() {
                        self.worker.send(Request::ReadKeys);
                    }
                } else {
                    ui.colored_label(
                        theme::orange(),
                        t("Remapping keys needs the keyboard connected, with the project firmware."),
                    );
                }
            });
        }
        if let Some(e) = &self.keyboard_error {
            ui.colored_label(theme::red(), tr!("The keyboard rejected it: {e}", e = e));
        }
        if self.keyboard_away {
            ui.colored_label(theme::orange(), t("The keyboard is not answering over 2.4G. Press any key to wake it; what is missing is sent by itself."));
        }
        ui.add_space(4.0);

        let mut choice = None;
        let mut cancel = false;
        let selected = self.key.map(|position| {
            let code = self.key_code(self.layer, position);
            let is_fn = keycodes::short(code) == "Fn";
            (position, code, is_fn, self.can_remap() && !is_fn)
        });
        crate::lights_page::full_card(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("chosen_key")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let Some((position, code, is_fn, enabled)) = selected else {
                        ui.heading(t("Click a key"));
                        ui.weak(if self.keys_macros {
                            t("Then pick the macro it will type.")
                        } else {
                            t("Then click the key whose function it should get. The dot marks remapped keys.")
                        });
                        return;
                    };
                    self.flow_header(ui, position, code, enabled, &mut choice, &mut cancel);
                    if is_fn {
                        ui.add_space(8.0);
                        ui.weak(t(
                            "The Fn key can't be remapped: without it, the keyboard shortcuts disappear.",
                        ));
                    } else if enabled {
                        ui.add_space(16.0);
                        if self.keys_macros {
                            self.macro_picker(ui, code, &mut choice);
                        } else {
                            ui.vertical_centered(|ui| {
                                let off = code == keycodes::NONE;
                                let button = egui::Button::new(t("Disable this key"));
                                if ui.add_enabled(!off, button).clicked() {
                                    choice = Some(keycodes::NONE);
                                }
                            });
                        }
                    }
                });
        });
        let Some((position, code, _, enabled)) = selected else {
            return;
        };
        if cancel {
            self.cancel_remap();
            return;
        }
        if let Some(c) = choice {
            self.choose_target(position, c);
        }
        // Esc lets go of the key (on the real keyboard too: there the hook takes it first).
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let pressed = self.key_test.pressed.take();
        if self.remap_target.is_none() && (esc || pressed == Some(ESC)) {
            self.cancel_remap();
            return;
        }
        // A key pressed on the real keyboard is the new function (not on the macros tab).
        if let Some(hid) = pressed.filter(|_| !self.keys_macros) {
            if enabled && hid != code && keycodes::short(hid) != "Fn" {
                self.remap_target = Some(hid);
            }
        }
    }

    fn macro_picker(&mut self, ui: &mut egui::Ui, code: u16, choice: &mut Option<u16>) {
        ui.horizontal(|ui| {
            theme::eyebrow(ui, t("Layer"));
            ui.add_space(8.0);
            ui.selectable_value(&mut self.layer, 0, t("Normal"));
            ui.selectable_value(&mut self.layer, 1, t("With Fn"));
        });
        ui.add_space(10.0);
        theme::eyebrow(ui, t("Macros"));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for (i, parts) in self.stored_macros().iter().enumerate() {
                let c = keycodes::macro_code(self.via_protocol, i as u8);
                let on = keycodes::macro_index(code) == Some(i as u8);
                if parts.is_empty() && !on {
                    continue;
                }
                let text = MacroDraft::new(parts).text;
                let mut label = keycodes::long(c);
                if !text.is_empty() {
                    let short: String = text.chars().take(18).collect();
                    let more = if text.chars().count() > 18 { "…" } else { "" };
                    label = format!("{label} · {short}{more}");
                }
                let button = egui::Button::selectable(on, label).min_size(vec2(110.0, 34.0));
                if ui.add(button).on_hover_text(text).clicked() {
                    *choice = Some(c);
                }
            }
            let add = egui::Button::new(format!("+ {}", t("Add macro")));
            if ui.add(add.min_size(vec2(110.0, 34.0))).clicked() {
                self.page = crate::app::Page::Macros;
            }
        });
    }

    fn flow_header(
        &self,
        ui: &mut egui::Ui,
        position: u8,
        code: u16,
        enabled: bool,
        choice: &mut Option<u16>,
        cancel: &mut bool,
    ) {
        ui.horizontal(|ui| {
            ui.heading(if position == board::KNOB {
                t("Press the knob").to_string()
            } else {
                let factory = keycodes::FACTORY[usize::from(position)];
                tr!("Key {name}", name = keycodes::long(factory))
            });
            ui.label(tr!("does: {name}", name = keycodes::long(code)));
            if let Some(r) = self.settings.keyboard.remap(self.layer, position) {
                let text = tr!("Restore ({name})", name = keycodes::long(r.original));
                if ui.add_enabled(enabled, egui::Button::new(text)).clicked() {
                    *choice = Some(r.original);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("Cancel")).clicked() {
                    *cancel = true;
                }
            });
        });
        ui.add_space(6.0);
        let cap = 64.0;
        let gap = 70.0;
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), cap), egui::Sense::hover());
        let p = ui.painter();
        let mid = rect.center();
        let left = egui::Rect::from_center_size(
            Pos2::new(mid.x - gap / 2.0 - cap / 2.0, mid.y),
            vec2(cap, cap),
        );
        let right = egui::Rect::from_center_size(
            Pos2::new(mid.x + gap / 2.0 + cap / 2.0, mid.y),
            vec2(cap, cap),
        );
        let factory = keycodes::FACTORY[usize::from(position)];
        keycap(p, left, &key_text(position, factory), theme::text(), true);
        let stroke = Stroke::new(2.0, theme::accent());
        let (a, b) = (
            Pos2::new(left.right() + 8.0, mid.y),
            Pos2::new(right.left() - 8.0, mid.y),
        );
        p.line_segment([a, b], stroke);
        p.line_segment([b, b + vec2(-9.0, -7.0)], stroke);
        p.line_segment([b, b + vec2(-9.0, 7.0)], stroke);
        match self.remap_target {
            Some(c) => keycap(p, right, &keycodes::short(c), theme::text(), true),
            None => keycap(p, right, "?", theme::muted(), false),
        }
        if !enabled {
            return;
        }
        let hint = if self.remap_target.is_some() {
            t("Confirm in the window that opened.")
        } else if self.keys_macros {
            t("Pick below the macro it will type.")
        } else {
            t("Click, on the keyboard above, the key whose function it should get, or press it on the real keyboard.")
        };
        ui.vertical_centered(|ui| ui.weak(hint));
    }

    pub fn remap_dialog(&mut self, ctx: &egui::Context) {
        let (Some(target), Some(position)) = (self.remap_target, self.key) else {
            return;
        };
        let current = self.key_code(self.layer, position);
        let factory = keycodes::FACTORY[usize::from(position)];
        let from = if position == board::KNOB {
            t("the rotary knob").to_string()
        } else {
            tr!("the {name} key", name = keycodes::long(factory))
        };
        let mut answer = None;
        let modal = theme::modal("confirm_remap").show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(t("Remap this key?"));
            ui.add_space(6.0);
            ui.label(tr!(
                "Make {from} become {to}?",
                from = from,
                to = keycodes::long(target)
            ));
            if self.layer == 1 {
                ui.weak(t("Only applies while Fn is held."));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Remap"))).clicked() {
                    answer = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                self.settings
                    .keyboard
                    .set_key(self.layer, position, target, current);
                self.keyboard_dirty = true;
                self.remap_target = None;
            }
            Some(false) => self.remap_target = None,
            None => {}
        }
    }

    pub fn can_edit_macros(&self) -> bool {
        match self.conn {
            Conn::Project { features2, .. } => features2.macros() && self.macro_buffer.is_some(),
            Conn::Simulated => true,
            _ => false,
        }
    }

    /// The macros on the keyboard, always 16 slots.
    fn stored_macros(&self) -> Vec<Vec<Part>> {
        macros::decode(self.macro_buffer.as_deref().unwrap_or(&[]))
    }

    fn edited_macros(&self) -> Vec<Vec<Part>> {
        let stored = self.stored_macros();
        match &self.macro_drafts {
            Some(drafts) => drafts.iter().zip(stored).map(|(d, m)| d.parts(m)).collect(),
            None => stored,
        }
    }

    fn macros_changed(&self) -> bool {
        self.edited_macros() != self.stored_macros()
    }

    /// Edits not yet saved survive a new read of the keyboard.
    pub fn set_macros(&mut self, buffer: Vec<u8>) {
        let clean = !self.macros_changed();
        self.macro_buffer = Some(buffer);
        if clean || !self.macros_changed() {
            self.macro_drafts = None;
        }
    }

    pub fn save_macros_buttons(&mut self, ui: &mut egui::Ui) {
        let changed = self.macros_changed();
        let can_save = changed && self.can_edit_macros() && self.busy.is_none();
        match crate::app::save_buttons(ui, can_save, changed) {
            Some(true) => match macros::encode(&self.edited_macros()) {
                Ok(buffer) => {
                    self.keyboard_error = None;
                    self.worker.send(Request::WriteMacros(buffer));
                }
                Err(e) => self.keyboard_error = Some(e.to_string()),
            },
            Some(false) => {
                self.macro_drafts = None;
                self.keyboard_error = None;
            }
            None => {}
        }
    }

    pub fn macros_section(&mut self, ui: &mut egui::Ui) {
        ui.weak(t(
            "Each macro types a text. Put it on a key in Remapping, in the Macros tab.",
        ));
        ui.add_space(8.0);
        if let Some(e) = &self.keyboard_error {
            ui.colored_label(theme::red(), tr!("The keyboard rejected it: {e}", e = e));
        }
        let editable = self.can_edit_macros();
        if !editable {
            ui.colored_label(
                theme::orange(),
                t("Editing macros needs project firmware v8. Macro keys play what is saved on the keyboard."),
            );
        }
        let stored = self.stored_macros();
        let remaps = &self.settings.keyboard.remaps;
        let in_use = |i: u8| {
            remaps
                .iter()
                .any(|r| keycodes::macro_index(r.code) == Some(i))
        };
        let drafts = self
            .macro_drafts
            .get_or_insert_with(|| stored.iter().map(|m| MacroDraft::new(m)).collect());
        let edit_id = |i: usize| egui::Id::unique(("macro", i));
        if editable {
            if let Some(slot) = free_slot(drafts, in_use) {
                if crate::lights_page::add_button(ui, t("Add macro")).clicked() {
                    drafts[slot].clear(true);
                    ui.memory_mut(|m| m.request_focus(edit_id(slot)));
                }
                ui.add_space(10.0);
            }
        }
        if drafts.iter().all(|d| !d.listed) {
            ui.weak(t("No macros saved yet."));
            return;
        }
        for (i, draft) in drafts.iter_mut().enumerate().filter(|(_, d)| d.listed) {
            theme::row().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add_sized(
                        vec2(74.0, 30.0),
                        egui::Label::new(tr!("Macro {n}", n = i + 1)),
                    );
                    let layout = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(layout, |ui| {
                        let remove = egui::Button::new(t("Remove"));
                        if ui.add_enabled(editable, remove).clicked() {
                            draft.clear(false);
                        }
                        if !draft.editable
                            && ui
                                .add_enabled(editable, egui::Button::new(t("Replace with text")))
                                .on_hover_text(t(
                                    "This one has actions besides text (key presses, waits)",
                                ))
                                .clicked()
                        {
                            draft.clear(true);
                        }
                        let free = draft.editable;
                        let edit = egui::TextEdit::singleline(&mut draft.text)
                            .id(edit_id(i))
                            .desired_width(ui.available_width())
                            .hint_text(t("Text the key will type"));
                        ui.add_enabled(editable && free, edit);
                    });
                });
            });
            ui.add_space(6.0);
        }
        ui.label(
            RichText::new(t(
                "Only unaccented letters, numbers and US keyboard symbols.",
            ))
            .small()
            .color(theme::muted()),
        );
    }
}

fn key_text(position: u8, factory: u16) -> String {
    if position == board::KNOB {
        "◉".to_string()
    } else {
        let short = keycodes::short(factory);
        if short.is_empty() {
            keycodes::long(factory)
        } else {
            short
        }
    }
}

fn keycap(p: &egui::Painter, rect: egui::Rect, text: &str, color: Color32, filled: bool) {
    let round = CornerRadius::same(10);
    if filled {
        p.rect_filled(rect, round, theme::raised());
        p.rect_stroke(
            rect,
            round,
            Stroke::new(1.5, theme::accent()),
            StrokeKind::Inside,
        );
    } else {
        p.rect_stroke(
            rect,
            round,
            Stroke::new(1.5, theme::line()),
            StrokeKind::Inside,
        );
    }
    let font = if text.chars().count() > 4 {
        theme::legend(14.0)
    } else {
        theme::legend(22.0)
    };
    p.text(rect.center(), Align2::CENTER_CENTER, text, font, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_saved_macros_are_listed_and_a_new_one_takes_a_free_slot() {
        let stored = [
            vec![Part::Text("hi".into())],
            Vec::new(),
            vec![Part::Action(vec![1, 1, 4])],
            Vec::new(),
        ];
        let mut drafts: Vec<MacroDraft> = stored.iter().map(|m| MacroDraft::new(m)).collect();
        let listed: Vec<bool> = drafts.iter().map(|d| d.listed).collect();
        assert_eq!(listed, [true, false, true, false]);
        assert!(!drafts[2].editable, "actions are kept as they are");
        for (d, old) in drafts.iter().zip(&stored) {
            assert_eq!(&d.parts(old.clone()), old, "nothing edited, nothing changes");
        }
        assert_eq!(free_slot(&drafts, |_| false), Some(1));
        assert_eq!(free_slot(&drafts, |i| i == 1), Some(3), "a key uses slot 1");
        assert_eq!(free_slot(&drafts, |_| true), Some(1));
        drafts[2].clear(false);
        assert!(drafts[2].parts(stored[2].clone()).is_empty(), "removed");
        drafts.iter_mut().for_each(|d| d.listed = true);
        assert_eq!(free_slot(&drafts, |_| false), None);
    }
}
