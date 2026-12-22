//! "Profiles" page: named sets of keyboard settings (lighting, side LED, remaps), switched at
//! once. They live in the app settings and export to/import from `.json`.

use eframe::egui::{self, vec2, RichText};
use serde::{Deserialize, Serialize};

use crate::app::{green, red, GmkApp, Message};
use crate::claude::AppSettings;
use crate::i18n::t;
use crate::keyboard_settings::KeyboardSettings;
use crate::profile_icons::{self, ProfileIcon};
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
    #[serde(default)]
    pub icon: ProfileIcon,
}

/// The "New profile" and "Edit profile" dialog.
pub struct ProfileEditor {
    /// Which profile is being edited; `None` makes a new one.
    index: Option<usize>,
    name: String,
    icon: ProfileIcon,
}

impl Profile {
    fn new(name: String, keyboard: &KeyboardSettings) -> Self {
        Self {
            name,
            saved: stamp(),
            keyboard: keyboard.clone(),
            number: None,
            icon: ProfileIcon::default(),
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
    Edit(usize),
    Export(usize),
    Delete(usize),
}

const CARD: egui::Vec2 = vec2(270.0, 172.0);
const GAP: f32 = 12.0;

impl GmkApp {
    /// Called when the interface language changes.
    pub fn translate_profile_names(&mut self) {
        if let Some(e) = self.profile_editor.as_mut().filter(|e| e.index.is_none()) {
            // Still the suggestion: it is made again in the new language.
            if default_number(&e.name).is_some() {
                e.name = default_name(free_number(&self.settings.profiles));
            }
        }
        if self.settings.rename_defaults(default_name) {
            self.save_settings();
        }
    }

    pub fn profiles_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.add(theme::primary(t("New profile"))).clicked() {
                self.new_profile();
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
        let room = ui.available_width();
        let columns = ((room + GAP) / (CARD.x + GAP)).floor().max(1.0) as usize;
        let size = vec2(((room + GAP) / columns as f32 - GAP).min(CARD.x * 1.4), CARD.y);
        let profiles = self.settings.profiles.clone();
        for (row, chunk) in profiles.chunks(columns).enumerate() {
            let (line, _) = ui.allocate_exact_size(vec2(room, size.y), egui::Sense::hover());
            for (k, profile) in chunk.iter().enumerate() {
                let at = line.min + vec2(k as f32 * (size.x + GAP), 0.0);
                let rect = egui::Rect::from_min_size(at, size);
                if let Some(a) = self.profile_card(ui, row * columns + k, profile, rect) {
                    action = Some(a);
                }
            }
            ui.add_space(GAP - ui.spacing().item_spacing.y);
        }
        if let Some(a) = action {
            self.profile_action(a);
        }
    }

    /// List that opens from the profile in use, in the sidebar.
    pub fn profile_menu(&mut self, response: &egui::Response) {
        let mut apply = None;
        let mut new = false;
        // Switching would throw the unsaved changes away.
        let clean = !self.unsaved_changes();
        egui::Popup::menu(response).show(|ui| {
            ui.set_min_width(190.0);
            for (i, p) in self.settings.profiles.iter().enumerate() {
                let on = self.settings.profile.as_deref() == Some(p.name.as_str());
                let item = egui::Button::selectable(on, format!("          {}", p.name));
                let item = ui.add_enabled(clean || on, item);
                let at = item.rect.left_center() + vec2(16.0, 0.0);
                let ink = match (on, clean) {
                    (true, _) => ui.visuals().selection.stroke.color,
                    (_, true) => theme::text(),
                    _ => theme::muted(),
                };
                let mark = egui::Rect::from_center_size(at, vec2(15.0, 15.0));
                profile_icons::paint(ui.painter(), mark, p.icon, ink);
                if item
                    .on_disabled_hover_text(t("Save or discard the changes first"))
                    .clicked()
                    && !on
                {
                    apply = Some(i);
                }
            }
            if !self.settings.profiles.is_empty() {
                ui.separator();
            }
            new = ui
                .button(t("+ New"))
                .on_hover_text(t(
                    "Saves the current settings as a new profile and uses it from now on",
                ))
                .clicked();
        });
        if new {
            self.new_profile();
        } else if let Some(i) = apply {
            self.profile_action(Action::Apply(i));
        }
    }

    fn new_profile(&mut self) {
        self.profile_editor = Some(ProfileEditor {
            index: None,
            name: default_name(free_number(&self.settings.profiles)),
            icon: ProfileIcon::default(),
        });
    }

    pub fn profile_dialog(&mut self, ctx: &egui::Context) {
        let Some(editor) = &mut self.profile_editor else {
            return;
        };
        let new = editor.index.is_none();
        let name = editor.name.trim().to_string();
        let taken = self
            .settings
            .profiles
            .iter()
            .enumerate()
            .any(|(k, p)| Some(k) != editor.index && p.name == name);
        let modal = theme::modal("profile_editor").show(ctx, |ui| {
            ui.set_width(440.0);
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(52.0, 52.0), egui::Sense::hover());
                profile_icons::badge(ui.painter(), rect.center(), 52.0, editor.icon, true);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.heading(if new { t("New profile") } else { t("Edit profile") });
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut editor.name)
                            .desired_width(f32::INFINITY)
                            .char_limit(40)
                            .hint_text(t("Profile name")),
                    );
                    let id = egui::Id::unique("profile_editor_open");
                    // Only when it opens: afterwards the arrows and Tab reach the icons.
                    if !ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false)) {
                        ui.data_mut(|d| d.insert_temp(id, true));
                        edit.request_focus();
                    }
                });
            });
            ui.add_space(10.0);
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 260.0).max(120.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    profile_icons::picker(ui, &mut editor.icon);
                });
            if new {
                ui.label(
                    RichText::new(t("It starts with the lights and keys in use now."))
                        .small()
                        .color(theme::muted()),
                );
            }
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                let text = if new { t("Create profile") } else { t("Save") };
                let ok = !name.is_empty() && !taken;
                let button = ui
                    .add_enabled(ok, theme::primary(text))
                    .on_disabled_hover_text(t("Pick a name that does not exist yet"));
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter)) && ok;
                if button.clicked() || (enter && ui.memory(|m| m.focused().is_none())) {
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
        if let Some(save) = choice {
            ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("profile_editor_open")));
            if let Some(e) = self.profile_editor.take().filter(|_| save) {
                self.save_profile(e.index, name, e.icon);
            }
        }
    }

    fn save_profile(&mut self, index: Option<usize>, name: String, icon: ProfileIcon) {
        let Some(i) = index else {
            let mut profile = Profile::new(name.clone(), &self.settings.keyboard);
            // The suggestion left as it was is not a name of the user's own.
            let suggested = free_number(&self.settings.profiles);
            profile.number = (name == default_name(suggested)).then_some(suggested);
            profile.icon = icon;
            self.settings.profiles.push(profile);
            self.settings.profile = Some(name);
            self.commit_keyboard(false);
            return;
        };
        if let Some(p) = self.settings.profiles.get_mut(i) {
            p.icon = icon;
            if p.name != name {
                if self.settings.profile.as_deref() == Some(p.name.as_str()) {
                    self.settings.profile = Some(name.clone());
                }
                p.name = name;
                p.number = None;
            }
            self.save_settings();
        }
    }

    fn profile_card(
        &mut self,
        ui: &mut egui::Ui,
        i: usize,
        profile: &Profile,
        rect: egui::Rect,
    ) -> Option<Action> {
        let active = self.settings.profile.as_deref() == Some(profile.name.as_str());
        let mut action = None;
        ui.painter().rect(
            rect,
            12.0,
            theme::panel(),
            if active {
                egui::Stroke::new(1.5, theme::accent())
            } else {
                egui::Stroke::new(1.0, theme::line())
            },
            egui::StrokeKind::Inside,
        );
        let inner = rect.shrink(16.0);

        let round = egui::Rect::from_min_size(inner.min, vec2(44.0, 44.0));
        let icon = ui.interact(round, ui.scope_id().with(("icon", i)), egui::Sense::click());
        profile_icons::badge(ui.painter(), round.center(), 44.0, profile.icon, active);
        icon.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, t("Change the name or the icon"))
        });
        if icon.hovered() || icon.has_focus() {
            let ring = egui::Stroke::new(1.5, theme::muted());
            ui.painter().circle_stroke(round.center(), 24.0, ring);
        }
        if icon
            .on_hover_text(t("Change the name or the icon"))
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            action = Some(Action::Edit(i));
        }

        // Each part has its own place: a long name cannot push the others away.
        let part = |ui: &mut egui::Ui, area: egui::Rect, layout: egui::Layout| {
            let mut child =
                ui.new_child(egui::UiBuilder::new().id_salt((i, "card")).max_rect(area).layout(layout));
            child.set_clip_rect(area.expand(4.0).intersect(ui.clip_rect()));
            child
        };
        let down = egui::Layout::top_down(egui::Align::Min);
        let across = egui::Layout::left_to_right(egui::Align::Center);
        let head = egui::Rect::from_min_max(
            egui::pos2(round.right() + 12.0, inner.top()),
            egui::pos2(inner.right(), round.bottom() + 2.0),
        );
        let mut head = part(ui, head, down);
        head.spacing_mut().item_spacing.y = 2.0;
        head.add(egui::Label::new(RichText::new(&profile.name).font(theme::legend(19.0))).truncate());
        let when = if active {
            RichText::new(t("in use")).color(green())
        } else {
            RichText::new(tr!("saved on {data}", data = profile.saved)).color(theme::muted())
        };
        head.add(egui::Label::new(when.small()).truncate());

        let y = round.bottom() + 12.0;
        let chips = egui::Rect::from_min_max(
            egui::pos2(inner.left(), y),
            egui::pos2(inner.right(), y + 26.0),
        );
        let mut chips = part(ui, chips, across);
        chips.spacing_mut().item_spacing.x = 6.0;
        theme::chip(&mut chips, profile.effect(), theme::muted());
        let n = profile.keyboard.remaps.len();
        let keys = match n {
            0 => t("original keys").to_string(),
            1 => t("1 key changed").to_string(),
            _ => tr!("{n} keys changed", n = n),
        };
        theme::chip(&mut chips, &keys, theme::muted());

        let foot = inner.with_min_y(inner.bottom() - 32.0);
        let mut foot = part(ui, foot, across);
        let clean = !self.unsaved_changes();
        let mut apply = foot.add_enabled(!active && clean, theme::primary(t("Apply")));
        if !clean {
            apply = apply.on_disabled_hover_text(t("Save or discard the changes first"));
        }
        if apply.clicked() {
            action = Some(Action::Apply(i));
        }
        if foot
            .button(t("Refresh"))
            .on_hover_text(t("Replaces what is saved with the current settings"))
            .clicked()
        {
            action = Some(Action::Overwrite(i));
        }
        foot.menu_button("···", |ui| {
            if ui.button(t("Edit profile")).clicked() {
                action = Some(Action::Edit(i));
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
                self.commit_keyboard(false);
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
                    self.commit_keyboard(false);
                }
            }
            Action::Edit(i) => {
                if let Some(p) = self.settings.profiles.get(i) {
                    self.profile_editor = Some(ProfileEditor {
                        index: Some(i),
                        name: p.name.clone(),
                        icon: p.icon,
                    });
                }
                return;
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
    fn profiles_from_before_the_icons_still_open() {
        let mut json = serde_json::to_value(named("Games")).unwrap();
        json.as_object_mut().unwrap().remove("icon");
        let old: Profile = serde_json::from_value(json).unwrap();
        assert_eq!(old.icon, ProfileIcon::Person);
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
