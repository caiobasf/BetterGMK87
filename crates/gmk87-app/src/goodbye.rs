//! `goodbye [en|pt]`: the last screen of the uninstaller, which runs it from a temporary copy once
//! the app is gone.

use eframe::egui::{self, vec2, Rect, RichText, Sense};

use crate::claude::AppSettings;
use crate::i18n::{self, t, Language};
use crate::theme;

const SIZE: egui::Vec2 = vec2(760.0, 470.0);

pub fn run(language: Option<&str>, icon: Option<egui::IconData>) -> i32 {
    let language = match language {
        Some("pt") => Language::Pt,
        _ => Language::En,
    };
    i18n::set(language);
    let look = AppSettings::load().appearance;
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("BetterGMK87")
        .with_inner_size(SIZE)
        .with_resizable(false)
        .with_decorations(false);
    if let Some(icon) = icon {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    let result = eframe::run_native(
        "BetterGMK87",
        options,
        Box::new(move |cc| {
            theme::apply(&cc.egui_ctx, look);
            Ok(Box::new(Goodbye { look, at: 0.0 }))
        }),
    );
    i32::from(result.is_err())
}

struct Goodbye {
    look: theme::Appearance,
    at: f32,
}

impl eframe::App for Goodbye {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::sync(&ctx, self.look);
        let window = ctx.content_rect();
        if self.at < 1.0 {
            self.at += ctx.input(|i| i.stable_dt).min(0.05) / 1.1;
            ctx.request_repaint();
        }

        let drag = ui.interact(window, egui::Id::unique("goodbye_drag"), Sense::drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let p = ui.painter();
        p.rect_filled(window, 0.0, theme::back());
        let livery = theme::Livery {
            top: window.top() + 34.0,
            stripe: 14.0,
            bend: window.right() - 170.0,
            angle: 0.55,
        };
        let left = 1.0 - self.at.min(1.0);
        theme::stripes(p, window, livery, 1.0 - left * left * left);
        let card = Rect::from_min_max(
            window.min + vec2(40.0, 76.0),
            window.max - vec2(40.0, 40.0),
        );
        theme::floating(p, card);

        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut inside = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(card.shrink2(vec2(36.0, 28.0)))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let ui = &mut inside;
        ui.label(RichText::new(t("See you!")).font(theme::legend(40.0)));
        ui.label(t("BetterGMK87 was uninstalled. Thank you for using it."));
        ui.add_space(10.0);
        ui.label(
            RichText::new(t(
                "Your settings, images and keyboard backups are still on this computer, in case you come back. To erase them, delete the settings folder.",
            ))
            .color(theme::muted()),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(t(
                "Was something missing? Tell us on GitHub. What you write there is public.",
            ))
            .color(theme::muted()),
        );
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                close |= ui.add(theme::primary(t("Close"))).clicked();
                if ui.button(t("Tell us why")).clicked() {
                    let body = concat!("Version: ", env!("CARGO_PKG_VERSION"), "\n\n");
                    crate::report_page::open_issue("Why I uninstalled BetterGMK87", body);
                }
                if ui.button(t("Settings folder")).clicked() {
                    let _ = std::process::Command::new("explorer")
                        .arg(crate::claude::app_dir())
                        .spawn();
                }
            });
        });
        if close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
