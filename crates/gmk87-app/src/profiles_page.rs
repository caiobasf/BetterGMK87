//! "Profiles" page: named sets of keyboard settings (lighting, side LED and remapped keys),
//! so they can be switched all at once. They live in the app settings and can be exported to
//! and imported from a `.json` file.

use eframe::egui::{self, vec2, RichText};
use serde::{Deserialize, Serialize};

use crate::app::{green, red, GmkApp, Message};
use crate::claude::AppSettings;
use crate::i18n::t;
use crate::keyboard_settings::KeyboardSettings;
use crate::{theme, tr};

/// A saved profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    /// When it was saved, already formatted.
    pub saved: String,
    pub keyboard: KeyboardSettings,
}

impl Profile {
    fn new(name: String, keyboard: &KeyboardSettings) -> Self {
        Self {
            name,
            saved: stamp(),
            keyboard: keyboard.clone(),
        }
    }

    /// Name of the effect on top of the profile's lighting (or "off").
    fn effect(&self) -> &'static str {
        self.keyboard
            .visible()
            .next()
            .map_or(t("Apagado"), |a| crate::lights_page::effect_name(a.effect))
    }
}

/// Date and time shown on a profile card.
fn stamp() -> String {
    chrono::Local::now().format("%d/%m/%Y %H:%M").to_string()
}

/// A name not yet in the list: "Perfil 1", "Perfil 2"...
fn free_name(list: &[Profile]) -> String {
    (1..)
        .map(|n| tr!("Perfil {n}", n = n))
        .find(|name| list.iter().all(|p| &p.name != name))
        .unwrap_or_default()
}

impl AppSettings {
    /// Saves the current lights and keys into the profile in use. With none yet, the first real
    /// edit (`may_create`) makes "Perfil N", so nothing is ever lost.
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
                let name = free_name(&self.profiles);
                self.profiles
                    .push(Profile::new(name.clone(), &self.keyboard));
                self.profile = Some(name);
            }
            None => {}
        }
    }
}

/// Action requested on a card, performed after drawing.
enum Action {
    Apply(usize),
    Overwrite(usize),
    Rename(usize),
    Export(usize),
    Delete(usize),
}

impl GmkApp {
    pub fn profiles_page(&mut self, ui: &mut egui::Ui) {
        if self.profile_name.is_empty() {
            self.profile_name = free_name(&self.settings.profiles);
        }
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::eyebrow(ui, t("Novo perfil"));
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.profile_name)
                        .desired_width(260.0)
                        .hint_text(t("Nome do perfil")),
                );
                let name = self.profile_name.trim().to_string();
                let taken = self.settings.profiles.iter().any(|p| p.name == name);
                if ui
                    .add_enabled(
                        !name.is_empty() && !taken,
                        theme::primary(t("Novo perfil a partir do atual")),
                    )
                    .on_disabled_hover_text(t("Escolha um nome que ainda não existe"))
                    .clicked()
                {
                    let profile = Profile::new(name.clone(), &self.settings.keyboard);
                    self.settings.profiles.push(profile);
                    self.settings.profile = Some(name);
                    self.profile_name.clear();
                    self.save_settings();
                }
                if ui.button(t("Importar…")).clicked() {
                    self.import_profile();
                }
            });
            ui.label(
                RichText::new(t(
                    "Um perfil guarda as luzes, o LED lateral e as teclas trocadas. As telas e as \
                     macros ficam no teclado e não mudam ao trocar de perfil.",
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
                ui.label(RichText::new(t("Nenhum perfil ainda")).font(theme::legend(22.0)));
                ui.label(
                    RichText::new(t(
                        "Deixe as luzes e as teclas como quiser e salve aqui. Depois é só um \
                         clique para voltar a elas.",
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

    /// See [`AppSettings::sync_profile`]; the key test lights the keyboard on its own, and those
    /// changes are not the user's.
    pub fn sync_active_profile(&mut self) {
        if self.keyboard_override.is_some() {
            return;
        }
        let editing = matches!(self.page, crate::app::Page::Lights | crate::app::Page::Keys);
        self.settings.sync_profile(editing);
    }

    /// Footer of the lights and keys pages: the profile that receives the edits.
    pub fn profile_footer(&mut self, ui: &mut egui::Ui) {
        let mut apply = None;
        let mut new = false;
        ui.horizontal(|ui| {
            theme::eyebrow(ui, t("Perfil"));
            let current = self.settings.profile.clone();
            let text = current
                .clone()
                .unwrap_or_else(|| t("Novo (criado na primeira edição)").to_string());
            egui::ComboBox::from_id_salt("perfil_rodape")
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
                .button(t("+ Novo"))
                .on_hover_text(t(
                    "Cria um perfil com os ajustes de agora e passa a editá-lo",
                ))
                .clicked()
            {
                new = true;
            }
        });
        if new {
            let name = free_name(&self.settings.profiles);
            let profile = Profile::new(name.clone(), &self.settings.keyboard);
            self.settings.profiles.push(profile);
            self.settings.profile = Some(name);
            self.save_settings();
        } else if let Some(i) = apply {
            // What is pending goes into the profile being left before switching.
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
                theme::eyebrow(ui, t("Perfil"));
                if active {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        theme::chip(ui, t("em uso"), theme::accent());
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
                    .on_hover_text(t("Clique duas vezes para renomear"))
                    .double_clicked()
                {
                    self.profile_rename = Some(i);
                    self.profile_rename_text = profile.name.clone();
                }
            }
            ui.label(
                RichText::new(tr!("salvo em {data}", data = profile.saved))
                    .small()
                    .color(theme::muted()),
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                theme::chip(ui, profile.effect(), theme::muted());
                let n = profile.keyboard.remaps.len();
                let keys = match n {
                    0 => t("teclas originais").to_string(),
                    1 => t("1 tecla trocada").to_string(),
                    _ => tr!("{n} teclas trocadas", n = n),
                };
                theme::chip(ui, &keys, theme::muted());
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!active, theme::primary(t("Aplicar")))
                    .clicked()
                {
                    action = Some(Action::Apply(i));
                }
                if ui
                    .button(t("Atualizar"))
                    .on_hover_text(t("Troca o que está guardado pelos ajustes de agora"))
                    .clicked()
                {
                    action = Some(Action::Overwrite(i));
                }
                ui.menu_button("···", |ui| {
                    if ui.button(t("Renomear")).clicked() {
                        self.profile_rename = Some(i);
                        self.profile_rename_text = profile.name.clone();
                    }
                    if ui.button(t("Exportar…")).clicked() {
                        action = Some(Action::Export(i));
                    }
                    if ui
                        .button(RichText::new(t("Excluir")).color(red()))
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
                    text: tr!("Perfil \"{nome}\" aplicado.", nome = p.name),
                });
            }
            Action::Overwrite(i) => {
                let keyboard = self.settings.keyboard.clone();
                if let Some(p) = self.settings.profiles.get_mut(i) {
                    *p = Profile::new(p.name.clone(), &keyboard);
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
                    if !name.is_empty() && free {
                        if self.settings.profile.as_deref() == Some(p.name.as_str()) {
                            self.settings.profile = Some(name.clone());
                        }
                        p.name = name;
                    }
                }
                self.profile_rename = None;
            }
            Action::Export(i) => {
                let Some(p) = self.settings.profiles.get(i) else {
                    return;
                };
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter(t("Perfil do GMK87"), &["json"])
                    .set_file_name(format!("{}.json", p.name))
                    .save_file()
                {
                    let result = serde_json::to_string_pretty(p)
                        .map_err(|e| e.to_string())
                        .and_then(|json| std::fs::write(&file, json).map_err(|e| e.to_string()));
                    self.profile_note = Some(match result {
                        Ok(()) => Message {
                            ok: true,
                            text: tr!("Perfil salvo em {arquivo}.", arquivo = file.display()),
                        },
                        Err(e) => Message {
                            ok: false,
                            text: tr!("Não deu para exportar: {erro}", erro = e),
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
            .add_filter(t("Perfil do GMK87"), &["json"])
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
                if self.settings.profiles.iter().any(|o| o.name == p.name) {
                    p.name = tr!("{nome} (importado)", nome = p.name);
                }
                let text = tr!("Perfil \"{nome}\" importado.", nome = p.name);
                self.settings.profiles.push(p);
                self.save_settings();
                Message { ok: true, text }
            }
            Err(e) => Message {
                ok: false,
                text: tr!("Arquivo recusado: {erro}", erro = e),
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
            "sem edição nas páginas, nada é criado"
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

    #[test]
    fn a_deleted_profile_is_not_recreated_outside_the_edit_pages() {
        let mut s = AppSettings {
            profile: Some("sumiu".into()),
            ..AppSettings::default()
        };
        s.sync_profile(false);
        assert!(s.profiles.is_empty());
    }
}
