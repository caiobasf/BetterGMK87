//! "Keys" page: changes a key's function, on the normal layer or the Fn layer, and the macros.

use eframe::egui::{self, vec2, RichText};
use gmk87_proto::project_store::macros::{self, Part};

use crate::app::GmkApp;
use crate::i18n::t;
use crate::tr;
use crate::worker::{Conn, Request};
use crate::{board, keycodes, theme};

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

    pub fn keys_touch(&mut self, touch: &board::Touch) {
        if touch.clicked.is_some() {
            self.key = touch.clicked;
        }
    }

    pub fn keys_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (layer, name) in [(0, "Sem Fn"), (1, "Com Fn apertado")] {
                ui.selectable_value(&mut self.layer, layer, t(name));
            }
            let n = self.settings.keyboard.remaps.len();
            if n > 0 {
                ui.separator();
                ui.label(match n {
                    1 => t("1 tecla trocada").to_string(),
                    _ => tr!("{n} teclas trocadas", n = n),
                });
                if ui.button(t("Restaurar todas")).clicked() {
                    self.settings.keyboard.remaps.clear();
                    self.keyboard_dirty = true;
                }
            }
        });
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
        self.saved_note(ui);
        ui.add_space(4.0);

        let Some(position) = self.key else {
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.heading(t("Clique em uma tecla"));
                ui.weak(t(
                    "Depois escolha aqui o que ela faz. O ponto marca as teclas trocadas.",
                ));
            });
            return;
        };
        let code = self.key_code(self.layer, position);
        let mut choice = None;
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            self.key_card(ui, position, code, &mut choice);
        });
        if let Some(c) = choice.filter(|&c| c != code) {
            self.settings
                .keyboard
                .set_key(self.layer, position, c, code);
            self.keyboard_dirty = true;
        }
    }

    /// With v8, tells whether the settings have already been saved to the keyboard.
    pub fn saved_note(&self, ui: &mut egui::Ui) {
        let v8 = matches!(self.conn, Conn::Project { features2, .. } if features2.save());
        match (&self.keyboard_saved, v8) {
            (Some(Ok(time)), true) => {
                let note = tr!(
                    "Ajustes salvos no teclado às {time}; ficam ao desligar.",
                    time = time
                );
                ui.colored_label(theme::green(), note);
            }
            (Some(Err(e)), true) => {
                ui.colored_label(
                    theme::red(),
                    tr!("Não deu para salvar no teclado: {e}", e = e),
                );
            }
            _ => {}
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
            t("cada uma digita um texto; ponha \"Macro N\" numa tecla, na aba Teclas"),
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

    fn key_card(&self, ui: &mut egui::Ui, position: u8, code: u16, choice: &mut Option<u16>) {
        let is_fn = keycodes::short(code) == "Fn";
        let enabled = self.can_remap() && !is_fn;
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
        });
        if is_fn {
            ui.weak(t(
                "A tecla Fn não pode ser trocada: sem ela, os atalhos do teclado somem.",
            ));
            return;
        }
        ui.add_space(4.0);
        ui.add_enabled_ui(enabled, |ui| {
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
            ui.horizontal_top(|ui| {
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(vec2(150.0, 28.0), layout, |ui| {
                    ui.set_min_width(150.0);
                    ui.weak(t("Macros"));
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
                    ui.spacing_mut().button_padding = vec2(9.0, 4.0);
                    for i in 0..16u8 {
                        let c = keycodes::macro_code(self.via_protocol, i);
                        let selected = keycodes::macro_index(code) == Some(i);
                        if ui.selectable_label(selected, keycodes::long(c)).clicked() {
                            *choice = Some(c);
                        }
                    }
                });
            });
            let off = code == keycodes::NONE;
            if ui.selectable_label(off, t("Desligar esta tecla")).clicked() {
                *choice = Some(keycodes::NONE);
            }
        });
    }
}
