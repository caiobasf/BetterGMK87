//! Páginas "Relógios" e "Atalhos".

use chrono::{Local, Timelike};
use eframe::egui::{self, Vec2};

use crate::app::{green, orange, red, texture, GmkApp, Message};
use crate::clock::ClockStyle;
use crate::clock_face::{self, ClockFace, DigitStyle, PALETTES};
use crate::i18n::{t, t_dyn};
use crate::screens::{clock_step, ScreenKind, Target};
use crate::shortcuts::{keys, Action, Shortcut};
use crate::theme;
use crate::tr;
use crate::worker::Request;

/// Quadros que um relógio pode usar para as 12 horas.
const CLOCK_STEPS: [u8; 4] = [72, 48, 24, 12];

impl GmkApp {
    pub fn clocks_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.keyboard_clock(ui, ctx);
        ui.add_space(14.0);
        crate::theme::section(ui, t("Relógios do app"), "");
        ui.label(t(
            "Telas gravadas pelo app que mostram a hora aproximada, trocadas sozinhas com o app \
             aberto. O relógio do teclado, acima, é o único que marca os minutos.",
        ));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(t("Avança a cada:"));
            for steps in CLOCK_STEPS {
                let label = match 720 / u32::from(steps) {
                    60 => tr!("1 hora ({steps} quadros)", steps = steps),
                    m => tr!("{m} min ({steps} quadros)", m = m, steps = steps),
                };
                ui.selectable_value(&mut self.clock_steps, steps, label);
            }
        });
        ui.weak(t(
            "Os quadros contam no limite de 90, e cada um leva ~2,7 s para enviar. O relógio só avança com o app aberto (pode ser \
             na bandeja) e o teclado no cabo.",
        ));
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
        let columns = ((ui.available_width() / 276.0) as usize).max(1);
        let cards: Vec<_> = ClockStyle::ALL.into_iter().zip(previews).collect();
        for row in cards.chunks(columns) {
            ui.horizontal_top(|ui| {
                for (style, preview) in row {
                    crate::theme::card().show(ui, |ui| {
                        ui.set_width(240.0);
                        ui.vertical(|ui| {
                            ui.strong(style.label());
                            ui.add(
                                egui::Image::new(*preview)
                                    .fit_to_exact_size(Vec2::new(240.0, 135.0)),
                            );
                            let add = egui::Button::new(t("Adicionar às telas"));
                            if ui.add_enabled(self.busy.is_none(), add).clicked() {
                                chosen = Some(*style);
                            }
                        });
                    });
                }
            });
        }
        if let Some(style) = chosen {
            let name = tr!("Relógio {style}", style = style.label().to_lowercase());
            if let Some(d) = self.add_draft(name, ScreenKind::Clock) {
                d.slot.generate(ctx, move || Ok(style.animation(steps)));
                self.go_screens();
            }
        }
    }

    /// O relógio do próprio teclado: paleta e algarismos novos sobre os desenhos originais.
    fn keyboard_clock(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        theme::section(
            ui,
            t("Relógio do teclado"),
            t("o relógio que marca os minutos, com outra paleta e outros algarismos"),
        );
        if self.face_original.is_none() {
            // A cópia importada aqui ou, sem ela, a de uma cópia de segurança.
            let from_backup = || {
                self.backups()
                    .iter()
                    .filter(|b| b.has_system())
                    .find_map(|b| gmk87_proto::system_image::SystemImage::parse(b.system()?).ok())
            };
            let original = clock_face::load_original().or_else(from_backup);
            self.face_original = Some(
                original
                    .ok_or_else(|| t("ainda não há uma cópia dos desenhos originais").to_string()),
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
                        "Para montar as variações, o app precisa da cópia dos desenhos originais do \
                         teclado (sistema_000000.bin), feita com o firmware do projeto v5.",
                    ));
                    ui.label(
                        egui::RichText::new(tr!(
                            "Ela fica em backup\\desenhos-originais na pasta do projeto. ({why})",
                            why = why
                        ))
                        .small()
                        .color(theme::muted()),
                    );
                    if ui.add(theme::primary(t("Abrir a cópia dos desenhos…"))).clicked() {
                        if let Some(file) = rfd::FileDialog::new()
                            .add_filter(t("Cópia dos desenhos"), &["bin"])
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
            ui.label(t("Cores"));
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
                ui.label(t("Personalizar:"));
                ui.spacing_mut().interact_size = Vec2::new(34.0, 26.0);
                ui.color_edit_button_srgb(&mut face.palette.background)
                    .on_hover_text(t("Fundo"));
                ui.color_edit_button_srgb(&mut face.palette.foreground)
                    .on_hover_text(t("Números e textos"));
                ui.color_edit_button_srgb(&mut face.palette.accent)
                    .on_hover_text(t("AM/PM e bateria"));
                ui.color_edit_button_srgb(&mut face.palette.detail)
                    .on_hover_text(t("Enfeites do fundo"));
            });
            ui.add_space(6.0);
            ui.label(t("Algarismos"));
            ui.horizontal_wrapped(|ui| {
                for style in DigitStyle::ALL {
                    ui.selectable_value(&mut face.digits, style, style.label());
                }
            });
            ui.checkbox(
                &mut face.decor,
                t("Enfeites do fundo (traço, quadrado e tracinhos)"),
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
            self.face_preview = Some(((face, minute), texture(ctx, "relogio-teclado", &img)));
        }
        if let Some((_, tex)) = &self.face_preview {
            ui.add(egui::Image::new(tex).fit_to_exact_size(Vec2::new(480.0, 270.0)));
        }
        ui.horizontal(|ui| {
            let protected = self.has_system_backup();
            let hint = if self.busy.is_some() {
                t("Espere a operação em andamento terminar")
            } else if !protected {
                t("Antes, faça uma cópia de segurança com os desenhos do relógio (página Firmware)")
            } else {
                t("Precisa do firmware do projeto v7 conectado (cabo ou 2.4 GHz)")
            };
            let can = self.can_write_clock() && protected;
            if ui
                .add_enabled(can, theme::primary(t("Gravar no teclado")))
                .on_disabled_hover_text(hint)
                .clicked()
            {
                if let Some((_, built)) = &self.face_built {
                    self.face_confirm = Some((built.bytes().to_vec(), false));
                }
            }
            if ui
                .add_enabled(can, egui::Button::new(t("Voltar ao original")))
                .on_hover_text(t("Grava de novo os desenhos de fábrica, da cópia guardada"))
                .on_disabled_hover_text(hint)
                .clicked()
            {
                self.face_confirm = Some((original.bytes().to_vec(), true));
            }
            if ui.button(t("Salvar arquivo…")).clicked() {
                if let Some(file) = rfd::FileDialog::new()
                    .set_file_name("relogio_sistema_000000.bin")
                    .save_file()
                {
                    let built = self.face_built.as_ref().map(|(_, b)| b.bytes().to_vec());
                    let png = file.with_extension("png");
                    let result = built
                        .ok_or_else(|| t("nada montado").to_string())
                        .and_then(|b| std::fs::write(&file, b).map_err(|e| e.to_string()))
                        .and_then(|()| {
                            let (_, b) = self.face_built.as_ref().ok_or(t("nada montado"))?;
                            clock_face::preview(b, Local::now().naive_local())
                                .save(&png)
                                .map_err(|e| e.to_string())
                        });
                    self.face_note = Some(match result {
                        Ok(()) => Message {
                            ok: true,
                            text: tr!(
                                "Salvo em {path} (e a prévia em .png).",
                                path = file.display()
                            ),
                        },
                        Err(e) => Message {
                            ok: false,
                            text: tr!("Não deu para salvar: {error}", error = e),
                        },
                    });
                }
            }
        });
        if let Some(note) = &self.face_note {
            ui.colored_label(if note.ok { green() } else { red() }, &note.text);
        }
    }

    /// Confirma antes de regravar os desenhos do sistema.
    pub fn clock_confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some((_, original)) = &self.face_confirm else {
            return;
        };
        let original = *original;
        let modal = egui::Modal::new(egui::Id::unique("confirm_clock")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.heading(if original {
                t("Voltar ao relógio original?")
            } else {
                t("Gravar o relógio no teclado?")
            });
            ui.add_space(6.0);
            ui.label(t(
                "Regrava os desenhos do sistema do teclado: fundo, números, meses e ícones de \
                 conexão e bateria. Os quadros das telas e a animação de abertura não mudam.",
            ));
            ui.label(t(
                "Leva cerca de 1 minuto pelo 2.4 GHz (menos pelo cabo). Não desligue o teclado \
                 nesse tempo; se for interrompido, é só gravar de novo. A cópia dos desenhos de \
                 fábrica fica guardada no computador para voltar ao original.",
            ));
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Gravar"))).clicked() {
                    choice = Some(true);
                }
                if ui.button(t("Cancelar")).clicked() {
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
            "O atalho deixa de funcionar nos outros programas enquanto este app estiver aberto. \
             \"Tela N\" é a posição na lista que está no teclado.",
        ));
        if let Err(e) = &self.hotkeys {
            ui.colored_label(orange(), tr!("Atalhos desligados: {error}", error = e));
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
                    if ui.button(t("Remover")).clicked() {
                        remove = Some(i);
                    }
                    match self.registered.get(i) {
                        Some(Ok(())) => ui.colored_label(green(), t("ativo")),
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
        if ui.button(t("+ Adicionar atalho")).clicked() {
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
            Action::Next => t("Próxima tela").into(),
            Action::Previous => t("Tela anterior").into(),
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
