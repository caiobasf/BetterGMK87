//! Páginas "Relógios" e "Atalhos".

use chrono::{Local, Timelike};
use eframe::egui::{self, Vec2};

use crate::app::{texture, GmkApp, Page, GREEN, ORANGE, RED};
use crate::clock::ClockStyle;
use crate::screens::{clock_step, ScreenKind, Target};
use crate::shortcuts::{keys, Action, Shortcut};

/// Quadros que um relógio pode usar para as 12 horas.
const CLOCK_STEPS: [u8; 4] = [72, 48, 24, 12];

impl GmkApp {
    pub fn clocks_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Relógios");
        ui.label(
            "Mostram a hora aproximada. O relógio original do teclado continua disponível e é o \
             único que marca os minutos: este app não muda o visual dele.",
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Avança a cada:");
            for steps in CLOCK_STEPS {
                let label = match 720 / u32::from(steps) {
                    60 => format!("1 hora ({steps} quadros)"),
                    m => format!("{m} min ({steps} quadros)"),
                };
                ui.selectable_value(&mut self.clock_steps, steps, label);
            }
        });
        ui.weak(
            "Os quadros contam no limite de 90, e cada um leva ~2,7 s para enviar. O relógio só avança com o app aberto (pode ser \
             na bandeja) e o teclado no cabo.",
        );
        ui.add_space(8.0);

        let now = Local::now();
        let steps = self.clock_steps;
        let key = (steps, clock_step(now.hour(), now.minute(), steps));
        if self.clock_previews.as_ref().map(|(k, _)| *k) != Some(key) {
            let textures = ClockStyle::ALL
                .iter()
                .map(|s| texture(ctx, s.label(), &s.frame(key.1, steps)))
                .collect();
            self.clock_previews = Some((key, textures));
        }
        let previews = self.clock_previews.as_ref().map_or(&[][..], |(_, t)| t);

        let mut chosen = None;
        let columns = ((ui.available_width() / 264.0) as usize).max(1);
        let cards: Vec<_> = ClockStyle::ALL.into_iter().zip(previews).collect();
        for row in cards.chunks(columns) {
            ui.horizontal_top(|ui| {
                for (style, preview) in row {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(240.0);
                        ui.vertical(|ui| {
                            ui.strong(style.label());
                            ui.add(
                                egui::Image::new(*preview)
                                    .fit_to_exact_size(Vec2::new(240.0, 135.0)),
                            );
                            let add = egui::Button::new("Adicionar às telas");
                            if ui.add_enabled(self.busy.is_none(), add).clicked() {
                                chosen = Some(*style);
                            }
                        });
                    });
                }
            });
        }
        if let Some(style) = chosen {
            let name = format!("Relógio {}", style.label().to_lowercase());
            if let Some(d) = self.add_draft(name, ScreenKind::Clock) {
                d.slot.generate(ctx, move || Ok(style.animation(steps)));
                self.page = Page::Screens;
            }
        }
    }

    pub fn shortcuts_page(&mut self, ui: &mut egui::Ui) {
        ui.heading("Atalhos");
        ui.label("Combinações que trocam a tela do teclado, com qualquer programa em foco.");
        ui.weak(
            "O atalho deixa de funcionar nos outros programas enquanto este app estiver aberto. \
             \"Tela N\" é a posição na lista que está no teclado.",
        );
        if let Err(e) = &self.hotkeys {
            ui.colored_label(ORANGE, format!("Atalhos desligados: {e}"));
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
                    if ui.button("Remover").clicked() {
                        remove = Some(i);
                    }
                    match self.registered.get(i) {
                        Some(Ok(())) => ui.colored_label(GREEN, "ativo"),
                        Some(Err(e)) => ui.colored_label(RED, e),
                        None => ui.label(""),
                    };
                    ui.end_row();
                }
            });
        if let Some(i) = remove {
            list.remove(i);
        }
        ui.add_space(6.0);
        if ui.button("+ Adicionar atalho").clicked() {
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
            Action::Next => "Próxima tela".into(),
            Action::Previous => "Tela anterior".into(),
            Action::Clock => self.layout.target_label(Target::Clock),
            Action::Screen(i) => self.layout.target_label(Target::Screen(i)),
        }
    }
}

/// Sugere Ctrl+Alt+número para a tela de mesmo número, pulando o que já estiver em uso.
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
