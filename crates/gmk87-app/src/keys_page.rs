//! "Keys" page: changes a key's function, on the normal layer or the Fn layer, and the macros.

use eframe::egui::{self, vec2, Align2, Color32, CornerRadius, Pos2, RichText, Stroke, StrokeKind};
use gmk87_proto::project_store::macros::{self, Part};

use crate::app::GmkApp;
use crate::i18n::t;
use crate::tr;
use crate::worker::{Conn, Request};
use crate::{board, keycodes, theme};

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

    /// The key's current function: the user's remap, the one read from the keyboard or the
    /// factory one.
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

    /// A click on the drawn keyboard: the first one picks the key to remap (it darkens), the
    /// second one, on another key, gives it that key's function. Clicking it again lets go.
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

    /// Lets go of the key being remapped.
    fn cancel_remap(&mut self) {
        self.key = None;
        self.remap_target = None;
    }

    fn is_fn(&self, position: u8) -> bool {
        keycodes::short(self.key_code(self.layer, position)) == "Fn"
    }

    /// The new function for the key at `position`: asks first, unless it is going back to what
    /// the key had.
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

    /// The chosen key is waiting for the user to say which function it should get.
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
                    1 => t("1 tecla trocada").to_string(),
                    _ => tr!("{n} teclas trocadas", n = n),
                });
                if ui.button(t("Restaurar todas")).clicked() {
                    self.settings.keyboard.remaps.clear();
                    self.keyboard_dirty = true;
                }
            });
        }
        if !self.can_remap() {
            ui.horizontal(|ui| {
                if matches!(self.conn, Conn::Project { .. }) {
                    ui.colored_label(theme::orange(), t("As teclas ainda não foram lidas."));
                    if ui.button(t("Ler agora")).clicked() {
                        self.worker.send(Request::ReadKeys);
                    }
                } else {
                    ui.colored_label(
                        theme::orange(),
                        t("Trocar teclas precisa do teclado conectado, com o firmware do projeto."),
                    );
                }
            });
        }
        if let Some(e) = &self.keyboard_error {
            ui.colored_label(theme::red(), tr!("O teclado não aceitou: {e}", e = e));
        }
        ui.add_space(4.0);

        let mut choice = None;
        let mut cancel = false;
        let selected = self.key.map(|position| {
            let code = self.key_code(self.layer, position);
            let is_fn = keycodes::short(code) == "Fn";
            (position, code, is_fn, self.can_remap() && !is_fn)
        });
        // The card fills the page down to the footer, like the lighting one; its content scrolls.
        crate::lights_page::full_card(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("tecla_escolhida")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let Some((position, code, is_fn, enabled)) = selected else {
                        ui.heading(t("Clique em uma tecla"));
                        ui.weak(if self.keys_macros {
                            t("Depois escolha a macro que ela vai digitar.")
                        } else {
                            t("Depois clique na tecla cuja função ela vai ter. O ponto marca as teclas trocadas.")
                        });
                        return;
                    };
                    self.flow_header(ui, position, code, enabled, &mut choice, &mut cancel);
                    if is_fn {
                        ui.add_space(8.0);
                        ui.weak(t(
                            "A tecla Fn não pode ser trocada: sem ela, os atalhos do teclado somem.",
                        ));
                    } else if enabled {
                        ui.add_space(16.0);
                        if self.keys_macros {
                            self.macro_picker(ui, code, &mut choice);
                        } else {
                            self.functions_list(ui, code, &mut choice);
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

    /// Macros tab: the layer the macro goes on and the 16 macros.
    fn macro_picker(&mut self, ui: &mut egui::Ui, code: u16, choice: &mut Option<u16>) {
        ui.horizontal(|ui| {
            theme::eyebrow(ui, t("Camada"));
            ui.add_space(8.0);
            ui.selectable_value(&mut self.layer, 0, t("Normal"));
            ui.selectable_value(&mut self.layer, 1, t("Com Fn"));
        });
        ui.add_space(10.0);
        theme::eyebrow(ui, t("Macros"));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for i in 0..16u8 {
                let c = keycodes::macro_code(self.via_protocol, i);
                let on = keycodes::macro_index(code) == Some(i);
                let button = egui::Button::selectable(on, keycodes::long(c));
                if ui.add_sized(vec2(110.0, 34.0), button).clicked() {
                    *choice = Some(c);
                }
            }
        });
    }

    /// The chosen key, an arrow and the key it will become (or "?" while undecided).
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
                t("Apertar o botão giratório").to_string()
            } else {
                let factory = keycodes::FACTORY[usize::from(position)];
                tr!("Tecla {name}", name = keycodes::long(factory))
            });
            ui.label(tr!("faz: {name}", name = keycodes::long(code)));
            if let Some(r) = self.settings.keyboard.remap(self.layer, position) {
                let text = tr!("Restaurar ({name})", name = keycodes::long(r.original));
                if ui.add_enabled(enabled, egui::Button::new(text)).clicked() {
                    *choice = Some(r.original);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("Cancelar")).clicked() {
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
        // Arrow from one key to the other.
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
            t("Confirme na janela que abriu.")
        } else if self.keys_macros {
            t("Escolha abaixo a macro que ela vai digitar.")
        } else {
            t("Clique no teclado acima na tecla cuja função ela vai ter, ou aperte-a no teclado de verdade.")
        };
        ui.vertical_centered(|ui| ui.weak(hint));
    }

    /// Confirmation of a remap: "A becomes B?".
    pub fn remap_dialog(&mut self, ctx: &egui::Context) {
        let (Some(target), Some(position)) = (self.remap_target, self.key) else {
            return;
        };
        let current = self.key_code(self.layer, position);
        let factory = keycodes::FACTORY[usize::from(position)];
        let from = if position == board::KNOB {
            t("o botão giratório").to_string()
        } else {
            tr!("a tecla {name}", name = keycodes::long(factory))
        };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("confirmar_remapeamento")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(t("Remapear esta tecla?"));
            ui.add_space(6.0);
            ui.label(tr!(
                "Fazer {from} passar a ser {to}?",
                from = from,
                to = keycodes::long(target)
            ));
            if self.layer == 1 {
                ui.weak(t("Vale só com a tecla Fn apertada."));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Remapear"))).clicked() {
                    answer = Some(true);
                }
                if ui.button(t("Cancelar")).clicked() {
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

    fn can_edit_macros(&self) -> bool {
        match self.conn {
            Conn::Project { features2, .. } => features2.macros() && self.macro_buffer.is_some(),
            Conn::Simulated => true,
            _ => false,
        }
    }

    /// The 16 macros: text that the key types.
    pub fn macros_section(&mut self, ui: &mut egui::Ui) {
        theme::section(
            ui,
            t("Macros"),
            t("cada uma digita um texto; ponha \"Macro N\" numa tecla, na página Remapeamento"),
        );
        let editable = self.can_edit_macros();
        let decoded = macros::decode(self.macro_buffer.as_deref().unwrap_or(&[]));
        if self.macro_drafts.is_none() {
            self.macro_drafts = Some(
                decoded
                    .iter()
                    .map(|m| {
                        let only_text = m.iter().all(|p| matches!(p, Part::Text(_)));
                        let text: String = m
                            .iter()
                            .map(|p| match p {
                                Part::Text(t) => t.clone(),
                                Part::Action(_) => "[ação]".into(),
                            })
                            .collect();
                        (text, only_text)
                    })
                    .collect(),
            );
        }
        let mut write = false;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !editable {
                ui.colored_label(
                    theme::orange(),
                    t("Editar macros precisa do firmware do projeto v8. As teclas de macro tocam o \
                     que está gravado no teclado."),
                );
            }
            let Some(drafts) = self.macro_drafts.as_mut() else {
                return;
            };
            egui::Grid::new("macros")
                .num_columns(2)
                .spacing([10.0, 6.0])
                .show(ui, |ui| {
                    for (i, (text, free)) in drafts.iter_mut().enumerate() {
                        ui.label(tr!("Macro {n}", n = i + 1));
                        ui.horizontal(|ui| {
                            let edit = egui::TextEdit::singleline(text)
                                .desired_width(360.0)
                                .hint_text(t("vazia"));
                            ui.add_enabled(editable && *free, edit);
                            if !*free
                                && ui
                                    .add_enabled(editable, egui::Button::new(t("Trocar por texto")))
                                    .on_hover_text(t(
                                        "Esta tem ações além de texto (teclas apertadas, esperas)",
                                    ))
                                    .clicked()
                            {
                                text.retain(|_| false);
                                *free = true;
                            }
                        });
                        ui.end_row();
                    }
                });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                write = ui
                    .add_enabled(
                        editable && self.busy.is_none(),
                        theme::primary(t("Gravar macros")),
                    )
                    .clicked();
                ui.label(
                    RichText::new(t(
                        "Só letras sem acento, números e sinais do teclado americano.",
                    ))
                    .small()
                    .color(theme::muted()),
                );
            });
        });
        if write {
            let drafts = self.macro_drafts.clone().unwrap_or_default();
            let parts: Vec<Vec<Part>> = drafts
                .iter()
                .zip(decoded)
                .map(|((text, free), old)| {
                    if !free {
                        old
                    } else if text.is_empty() {
                        Vec::new()
                    } else {
                        vec![Part::Text(text.clone())]
                    }
                })
                .collect();
            match macros::encode(&parts) {
                Ok(buffer) => {
                    self.keyboard_error = None;
                    self.worker.send(Request::WriteMacros(buffer));
                }
                Err(e) => self.keyboard_error = Some(e.to_string()),
            }
        }
    }

    /// Every function that can be given to a key, in groups. The one picked goes to `choice`.
    fn functions_list(&self, ui: &mut egui::Ui, code: u16, choice: &mut Option<u16>) {
        ui.add_space(4.0);
        {
            for (group, codes) in keycodes::GROUPS {
                ui.horizontal_top(|ui| {
                    let layout = egui::Layout::left_to_right(egui::Align::Center);
                    ui.allocate_ui_with_layout(vec2(150.0, 28.0), layout, |ui| {
                        ui.set_min_width(150.0);
                        ui.weak(t(group));
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                        ui.spacing_mut().button_padding = vec2(9.0, 4.0);
                        for &c in codes {
                            let name = keycodes::long(c);
                            if ui.selectable_label(code == c, name).clicked() {
                                *choice = Some(c);
                            }
                        }
                    });
                });
            }
            let off = code == keycodes::NONE;
            if ui.selectable_label(off, t("Desligar esta tecla")).clicked() {
                *choice = Some(keycodes::NONE);
            }
        }
    }
}

/// What the drawn key shows for a position.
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

/// A big key cap: filled when it has a function, dashed-looking (outlined) when it is a blank.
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
