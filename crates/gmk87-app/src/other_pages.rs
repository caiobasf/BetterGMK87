//! Shortcuts that switch the screen (Settings > General).

use eframe::egui;

use crate::app::{green, orange, red, GmkApp};
use crate::i18n::t;
use crate::screens::Target;
use crate::shortcuts::{keys, Action, Shortcut};
use crate::tr;

impl GmkApp {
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

/// Ctrl+Alt+number for the screen with that number, skipping combinations already in use.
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
