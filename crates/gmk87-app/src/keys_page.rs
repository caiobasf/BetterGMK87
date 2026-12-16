//! Página "Teclas": troca a função de uma tecla, na camada normal ou na do Fn.

use eframe::egui::{self, vec2};

use crate::app::GmkApp;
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

    /// Função da tecla agora: a troca do usuário, a lida do teclado ou a de fábrica.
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
                ui.selectable_value(&mut self.layer, layer, name);
            }
            let n = self.settings.keyboard.remaps.len();
            if n > 0 {
                ui.separator();
                ui.label(match n {
                    1 => "1 tecla trocada".to_string(),
                    _ => format!("{n} teclas trocadas"),
                });
                if ui.button("Restaurar todas").clicked() {
                    self.settings.keyboard.remaps.clear();
                    self.keyboard_dirty = true;
                }
            }
        });
        if !self.can_remap() {
            ui.horizontal(|ui| {
                if matches!(self.conn, Conn::Project { .. }) {
                    ui.colored_label(theme::ORANGE, "As teclas ainda não foram lidas.");
                    if ui.button("Ler agora").clicked() {
                        self.worker.send(Request::ReadKeys);
                    }
                } else {
                    ui.colored_label(
                        theme::ORANGE,
                        "Trocar teclas precisa do teclado conectado, com o firmware do projeto.",
                    );
                }
            });
        }
        if let Some(e) = &self.keyboard_error {
            ui.colored_label(theme::RED, format!("O teclado não aceitou: {e}"));
        }
        ui.add_space(4.0);

        let Some(position) = self.key else {
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.heading("Clique em uma tecla");
                ui.weak("Depois escolha aqui o que ela faz. O ponto marca as teclas trocadas.");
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

    fn key_card(&self, ui: &mut egui::Ui, position: u8, code: u16, choice: &mut Option<u16>) {
        let is_fn = keycodes::short(code) == "Fn";
        let enabled = self.can_remap() && !is_fn;
        ui.horizontal(|ui| {
            ui.heading(if position == board::KNOB {
                "Apertar o botão giratório".to_string()
            } else {
                let factory = keycodes::FACTORY[usize::from(position)];
                format!("Tecla {}", keycodes::long(factory))
            });
            ui.label(format!("faz: {}", keycodes::long(code)));
            if let Some(r) = self.settings.keyboard.remap(self.layer, position) {
                let text = format!("Restaurar ({})", keycodes::long(r.original));
                if ui.add_enabled(enabled, egui::Button::new(text)).clicked() {
                    *choice = Some(r.original);
                }
            }
        });
        if is_fn {
            ui.weak("A tecla Fn não pode ser trocada: sem ela, os atalhos do teclado somem.");
            return;
        }
        ui.add_space(4.0);
        ui.add_enabled_ui(enabled, |ui| {
            for (group, codes) in keycodes::GROUPS {
                ui.horizontal_top(|ui| {
                    let layout = egui::Layout::left_to_right(egui::Align::Center);
                    ui.allocate_ui_with_layout(vec2(150.0, 28.0), layout, |ui| {
                        ui.set_min_width(150.0);
                        ui.weak(group);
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
            if ui.selectable_label(off, "Desligar esta tecla").clicked() {
                *choice = Some(keycodes::NONE);
            }
        });
    }
}
