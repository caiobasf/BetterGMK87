//! "Profiles" page: named sets of keyboard settings (lighting, side LED, remaps), switched at
//! once. They live in the app settings and export to/import from `.json`.

use eframe::egui::{self, vec2, RichText};
use serde::{Deserialize, Serialize};

use crate::app::{green, red, GmkApp, Message};
use crate::claude::AppSettings;
use crate::i18n::t;
use crate::keyboard_settings::KeyboardSettings;
use crate::{theme, tr};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    /// Save time, already formatted for display.
    pub saved: String,
    pub keyboard: KeyboardSettings,
    /// N of a "Profile N" the app named: it follows the interface language. `None`: the user's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
}

impl Profile {
    fn new(name: String, keyboard: &KeyboardSettings) -> Self {
        Self {
            name,
            saved: stamp(),
            keyboard: keyboard.clone(),
            number: None,
        }
    }

    fn numbered(number: u32, keyboard: &KeyboardSettings) -> Self {
        Self {
            number: Some(number),
            ..Self::new(default_name(number), keyboard)
        }
    }

    fn effect(&self) -> &'static str {
        self.keyboard
            .visible()
            .next()
            .map_or(t("Off"), |a| crate::lights_page::effect_name(a.effect))
    }
}

fn stamp() -> String {
    chrono::Local::now().format("%d/%m/%Y %H:%M").to_string()
}

fn default_name(number: u32) -> String {
    tr!("Profile {n}", n = number)
}

/// The number of a default name written in any of the languages.
fn default_number(name: &str) -> Option<u32> {
    crate::i18n::in_all("Profile {n}").iter().find_map(|text| {
        let (before, after) = text.split_once("{n}")?;
        let digits = name.strip_prefix(before)?.strip_suffix(after)?;
        let plain = digits.bytes().all(|b| b.is_ascii_digit()) && !digits.starts_with('0');
        digits.parse().ok().filter(|_| plain)
    })
}

fn free_number(list: &[Profile]) -> u32 {
    (1..)
        .find(|&n| {
            let name = default_name(n);
            list.iter().all(|p| p.number != Some(n) && p.name != name)
        })
        .unwrap_or(1)
}

impl AppSettings {
    /// Files from before [`Profile::number`]: a default name in any language was given by the app.
    pub fn mark_default_names(&mut self) {
        if std::mem::replace(&mut self.profile_names_ready, true) {
            return;
        }
        for p in &mut self.profiles {
            p.number = default_number(&p.name);
        }
    }

    /// Rewrites the names given by the app with `name`. Returns whether any changed.
    fn rename_defaults(&mut self, name: impl Fn(u32) -> String) -> bool {
        let mut changed = false;
        for i in 0..self.profiles.len() {
            let Some(own) = self.profiles[i].number else {
                continue;
            };
            // Another profile may already have that name: the next free number is used.
            let others = |n: u32, text: &str| {
                self.profiles.iter().enumerate().any(|(k, p)| {
                    k != i && (p.name == text || (n != own && p.number == Some(n)))
                })
            };
            let Some((number, new)) = (own..)
                .map(|n| (n, name(n)))
                .find(|(n, text)| !others(*n, text))
            else {
                continue;
            };
            let p = &mut self.profiles[i];
            p.number = Some(number);
            if p.name != new {
                let old = std::mem::replace(&mut p.name, new.clone());
                if self.profile.as_ref() == Some(&old) {
                    self.profile = Some(new);
                }
                changed = true;
            }
        }
        changed
    }

    /// With no profile yet, the first real edit (`may_create`) makes "Profile N": nothing is lost.
    pub fn sync_profile(&mut self, may_create: bool) {
        let active = self
            .profile
            .as_deref()
            .and_then(|name| self.profiles.iter().position(|p| p.name == name));
        match active {
            Some(i) => {
                let p = &mut self.profiles[i];
                if p.keyboard != self.keyboard {
                    p.keyboard = self.keyboard.clone();
                    p.saved = stamp();
                }
            }
            None if may_create => {
                let p = Profile::numbered(free_number(&self.profiles), &self.keyboard);
                self.profile = Some(p.name.clone());
                self.profiles.push(p);
            }
            None => {}
        }
    }
}

enum Action {
    Apply(usize),
    Overwrite(usize),
    Rename(usize),
    Export(usize),
    Delete(usize),
}

impl GmkApp {
    /// Called when the interface language changes.
    pub fn translate_profile_names(&mut self) {
        if default_number(&self.profile_name).is_some() {
            // The page suggests it again, in the new language.
            self.profile_name.clear();
        }
        if self.settings.rename_defaults(default_name) {
            self.save_settings();
        }
    }

    pub fn profiles_page(&mut self, ui: &mut egui::Ui) {
        if self.profile_name.is_empty() {
            self.profile_name = default_name(free_number(&self.settings.profiles));
        }
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::eyebrow(ui, t("New profile"));
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.profile_name)
                        .desired_width(260.0)
                        .hint_text(t("Profile name")),
                );
                let name = self.profile_name.trim().to_string();
                let taken = self.settings.profiles.iter().any(|p| p.name == name);
                if ui
                    .add_enabled(
                        !name.is_empty() && !taken,
                        theme::primary(t("New profile from the current settings")),
                    )
                    .on_disabled_hover_text(t("Pick a name that does not exist yet"))
                    .clicked()
                {
                    let mut profile = Profile::new(name.clone(), &self.settings.keyboard);
                    // The suggestion left as it was is not a name of the user's own.
                    let suggested = free_number(&self.settings.profiles);
                    profile.number = (name == default_name(suggested)).then_some(suggested);
                    self.settings.profiles.push(profile);
                    self.settings.profile = Some(name);
                    self.profile_name.clear();
                    self.save_settings();
                }
                if ui.button(t("Import…")).clicked() {
                    self.import_profile();
                }
            });
            ui.label(
                RichText::new(t(
                    "A profile stores the lights, the side LED and the remapped keys. The screens and macros stay on the keyboard and do not change when you switch profiles.",
                ))
                .small()
                .color(theme::muted()),
            );
        });
        if let Some(note) = &self.profile_note {
            ui.colored_label(if note.ok { green() } else { red() }, &note.text);
        }
        ui.add_space(12.0);

        if self.settings.profiles.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(t("No profiles yet")).font(theme::legend(22.0)));
                ui.label(
                    RichText::new(t(
                        "Set the lights and keys the way you like and save them here. Later, one click brings them back.",
                    ))
                    .color(theme::muted()),
                );
            });
            return;
        }

        let mut action = None;
        let width = 300.0;
        let columns = ((ui.available_width() + 12.0) / (width + 12.0))
            .floor()
            .max(1.0) as usize;
        let profiles = self.settings.profiles.clone();
        for (row, chunk) in profiles.chunks(columns).enumerate() {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (k, profile) in chunk.iter().enumerate() {
                    let i = row * columns + k;
                    if let Some(a) = self.profile_card(ui, i, profile, width) {
                        action = Some(a);
                    }
                }
            });
            ui.add_space(12.0);
        }
        if let Some(a) = action {
            self.profile_action(a);
        }
    }

    /// See [`AppSettings::sync_profile`]; skipped while the key test lights the keyboard itself.
    pub fn sync_active_profile(&mut self) {
        if self.keyboard_override.is_some() {
            return;
        }
        let editing = matches!(self.page, crate::app::Page::Lights | crate::app::Page::Keys);
        self.settings.sync_profile(editing);
    }

    pub fn profile_footer(&mut self, ui: &mut egui::Ui) {
        let mut apply = None;
        let mut new = false;
        ui.horizontal(|ui| {
            theme::eyebrow(ui, t("Profile"));
            let current = self.settings.profile.clone();
            let text = current
                .clone()
                .unwrap_or_else(|| t("New (created on the first edit)").to_string());
            egui::ComboBox::from_id_salt("profile_footer")
                .selected_text(text)
                .width(220.0)
                .show_ui(ui, |ui| {
                    for (i, p) in self.settings.profiles.iter().enumerate() {
                        let on = current.as_deref() == Some(p.name.as_str());
                        if ui.selectable_label(on, &p.name).clicked() && !on {
                            apply = Some(i);
                        }
                    }
                });
            if ui
                .button(t("+ New"))
                .on_hover_text(t(
                    "Creates a profile from the current settings and edits it from now on",
                ))
                .clicked()
            {
                new = true;
            }
        });
        if new {
            let number = free_number(&self.settings.profiles);
            let profile = Profile::numbered(number, &self.settings.keyboard);
            self.settings.profile = Some(profile.name.clone());
            self.settings.profiles.push(profile);
            self.save_settings();
        } else if let Some(i) = apply {
            self.sync_active_profile();
            self.profile_action(Action::Apply(i));
        }
    }

    fn profile_card(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        profile: &Profile,
        width: f32,
    ) -> Option<Action> {
        let active = self.settings.profile.as_deref() == Some(profile.name.as_str());
        let mut action = None;
        let frame = egui::Frame::new()
            .fill(theme::panel())
            .stroke(if active {
                egui::Stroke::new(1.5, theme::accent())
            } else {
                egui::Stroke::NONE
            })
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(18, 16));
        frame.show(ui, |ui| {
            ui.set_width(width - 36.0);
            ui.horizontal(|ui| {
                theme::eyebrow(ui, t("Profile"));
                if active {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        theme::chip(ui, t("in use"), theme::accent());
                    });
                }
            });
            if self.profile_rename == Some(i) {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.profile_rename_text)
                        .desired_width(f32::INFINITY),
                );
                if edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    action = Some(Action::Rename(i));
                } else {
                    edit.request_focus();
                }
            } else {
                let name = ui.add(
                    egui::Label::new(RichText::new(&profile.name).font(theme::legend(22.0)))
                        .truncate()
                        .sense(egui::Sense::click()),
                );
                if name
                    .on_hover_text(t("Double-click to rename"))
                    .double_clicked()
                {
                    self.profile_rename = Some(i);
                    self.profile_rename_text = profile.name.clone();
                }
            }
            ui.label(
                RichText::new(tr!("saved on {data}", data = profile.saved))
                    .small()
                    .color(theme::muted()),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                theme::chip(ui, profile.effect(), theme::muted());
                let n = profile.keyboard.remaps.len();
                let keys = match n {
                    0 => t("original keys").to_string(),
                    1 => t("1 key changed").to_string(),
                    _ => tr!("{n} keys changed", n = n),
                };
                theme::chip(ui, &keys, theme::muted());
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!active, theme::primary(t("Apply")))
                    .clicked()
                {
                    action = Some(Action::Apply(i));
                }
                if ui
                    .button(t("Refresh"))
                    .on_hover_text(t("Replaces what is saved with the current settings"))
                    .clicked()
                {
                    action = Some(Action::Overwrite(i));
                }
                ui.menu_button("···", |ui| {
                    if ui.button(t("Rename")).clicked() {
                        self.profile_rename = Some(i);
                        self.profile_rename_text = profile.name.clone();
                    }
                    if ui.button(t("Export…")).clicked() {
                        action = Some(Action::Export(i));
                    }
                    if ui
                        .button(RichText::new(t("Delete")).color(red()))
                        .clicked()
                    {
                        action = Some(Action::Delete(i));
                    }
                });
            });
        });
        action
    }

    fn profile_action(&mut self, action: Action) {
        match action {
            Action::Apply(i) => {
                let Some(p) = self.settings.profiles.get(i).cloned() else {
                    return;
                };
                let mut keyboard = p.keyboard;
                // The profile is applied to the keyboard, not just stored.
                keyboard.lights_set = true;
                keyboard.side.set = true;
                self.settings.keyboard = keyboard;
                self.settings.profile = Some(p.name.clone());
                self.keyboard_dirty = true;
                self.profile_note = Some(Message {
                    ok: true,
                    text: tr!("Profile \"{name}\" applied.", name = p.name),
                });
            }
            Action::Overwrite(i) => {
                let keyboard = self.settings.keyboard.clone();
                if let Some(p) = self.settings.profiles.get_mut(i) {
                    p.keyboard = keyboard;
                    p.saved = stamp();
                    self.settings.profile = Some(p.name.clone());
                }
            }
            Action::Rename(i) => {
                let name = self.profile_rename_text.trim().to_string();
                let free = !self
                    .settings
                    .profiles
                    .iter()
                    .enumerate()
                    .any(|(k, p)| k != i && p.name == name);
                if let Some(p) = self.settings.profiles.get_mut(i) {
                    if !name.is_empty() && free && name != p.name {
                        if self.settings.profile.as_deref() == Some(p.name.as_str()) {
                            self.settings.profile = Some(name.clone());
                        }
                        p.name = name;
                        p.number = None;
                    }
                }
                self.profile_rename = None;
            }
            Action::Export(i) => {
                let Some(p) = self.settings.profiles.get(i) else {
                    return;
                };
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter(t("GMK87 profile"), &["json"])
                    .set_file_name(format!("{}.json", p.name))
                    .save_file()
                {
                    let result = serde_json::to_string_pretty(p)
                        .map_err(|e| e.to_string())
                        .and_then(|json| std::fs::write(&file, json).map_err(|e| e.to_string()));
                    self.profile_note = Some(match result {
                        Ok(()) => Message {
                            ok: true,
                            text: tr!("Profile saved to {file}.", file = file.display()),
                        },
                        Err(e) => Message {
                            ok: false,
                            text: tr!("Could not export: {error}", error = e),
                        },
                    });
                }
                return;
            }
            Action::Delete(i) => {
                if i < self.settings.profiles.len() {
                    let gone = self.settings.profiles.remove(i);
                    if self.settings.profile.as_deref() == Some(gone.name.as_str()) {
                        self.settings.profile = None;
                    }
                }
            }
        }
        self.save_settings();
    }

    fn import_profile(&mut self) {
        let Some(file) = rfd::FileDialog::new()
            .add_filter(t("GMK87 profile"), &["json"])
            .pick_file()
        else {
            return;
        };
        let result = std::fs::read_to_string(&file)
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str::<Profile>(&s).map_err(|e| e.to_string()));
        self.profile_note = Some(match result {
            Ok(mut p) => {
                p.keyboard.migrate_layers();
                // The number belongs to the list it came from.
                p.number = None;
                if self.settings.profiles.iter().any(|o| o.name == p.name) {
                    p.name = tr!("{name} (imported)", name = p.name);
                }
                let text = tr!("Profile \"{name}\" imported.", name = p.name);
                self.settings.profiles.push(p);
                self.save_settings();
                Message { ok: true, text }
            }
            Err(e) => Message {
                ok: false,
                text: tr!("File rejected: {error}", error = e),
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_edit_creates_a_profile_and_the_next_ones_update_it() {
        let mut s = AppSettings::default();
        s.sync_profile(false);
        assert!(
            s.profiles.is_empty(),
            "without edits on the pages, nothing is created"
        );
        s.keyboard.brightness = 2;
        s.sync_profile(true);
        assert_eq!(s.profiles.len(), 1);
        assert_eq!(s.profile.as_deref(), Some(s.profiles[0].name.as_str()));
        s.keyboard.brightness = 4;
        s.sync_profile(false);
        assert_eq!(s.profiles.len(), 1);
        assert_eq!(s.profiles[0].keyboard.brightness, 4);
    }

    fn named(name: &str) -> Profile {
        Profile::new(name.into(), &KeyboardSettings::default())
    }

    #[test]
    fn default_names_are_recognized_in_every_language() {
        assert_eq!(default_number("Profile 1"), Some(1));
        assert_eq!(default_number("Perfil 12"), Some(12));
        assert_eq!(default_number("配置方案 3"), Some(3));
        for own in ["Perfil", "Perfil dois", "Perfil 1 (imported)", "Perfil +1", "Games"] {
            assert_eq!(default_number(own), None, "{own}");
        }
    }

    #[test]
    fn default_names_follow_the_language_and_own_names_stay() {
        let mut s = AppSettings {
            profiles: vec![named("Perfil 1"), named("Games"), named("Perfil 2")],
            profile: Some("Perfil 2".into()),
            ..AppSettings::default()
        };
        s.mark_default_names();
        let names = |s: &AppSettings| -> Vec<String> {
            s.profiles.iter().map(|p| p.name.clone()).collect()
        };
        assert!(s.rename_defaults(|n| format!("Profile {n}")));
        assert_eq!(names(&s), ["Profile 1", "Games", "Profile 2"]);
        assert_eq!(s.profile.as_deref(), Some("Profile 2"), "still the one in use");
        assert!(!s.rename_defaults(|n| format!("Profile {n}")));

        // Named by the user from now on, even if it looks like a default name.
        s.profiles[0].number = None;
        s.mark_default_names();
        assert!(s.rename_defaults(|n| format!("Perfil {n}")));
        assert_eq!(names(&s), ["Profile 1", "Games", "Perfil 2"]);
    }

    #[test]
    fn a_translated_name_never_repeats_another_profile() {
        let mut s = AppSettings {
            profiles: vec![named("Perfil 1"), named("Profile 1"), named("Perfil 2")],
            ..AppSettings::default()
        };
        s.profiles[0].number = Some(1);
        s.profiles[2].number = Some(2);
        s.rename_defaults(|n| format!("Profile {n}"));
        let names: Vec<&str> = s.profiles.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Profile 3", "Profile 1", "Profile 2"]);
    }

    #[test]
    fn a_deleted_profile_is_not_recreated_outside_the_edit_pages() {
        let mut s = AppSettings {
            profile: Some("vanished".into()),
            ..AppSettings::default()
        };
        s.sync_profile(false);
        assert!(s.profiles.is_empty());
    }
}
