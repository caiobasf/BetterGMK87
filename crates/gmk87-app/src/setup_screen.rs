//! `setup-screen`: the window of the installer. Inno Setup (`installer/BetterGMK87.iss`) runs it from
//! a temporary copy; it asks the questions and then runs the same installer silently.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use eframe::egui::{self, pos2, vec2, Rect, RichText, Sense};

use crate::claude::AppSettings;
use crate::i18n::{self, t, Language};
use crate::{ipc, theme, tr};

const SIZE: egui::Vec2 = vec2(840.0, 620.0);
const HERO: f32 = 200.0;
const TERMS: [&str; 2] = [
    include_str!("../../../installer/terms-en.txt"),
    include_str!("../../../installer/terms-pt.txt"),
];

/// What the installer found out before opening the window.
#[derive(Debug, Default, PartialEq, Eq)]
struct Found {
    setup: PathBuf,
    portuguese: bool,
    /// Where the app already is; empty on a new install.
    dir: Option<PathBuf>,
    desktop: bool,
}

fn parse(args: impl Iterator<Item = String>) -> Option<Found> {
    let mut found = Found::default();
    let mut args = args;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--setup" => found.setup = args.next()?.into(),
            "--lang" => found.portuguese = args.next()? == "pt",
            "--dir" => found.dir = Some(args.next()?.into()),
            "--desktop" => found.desktop = true,
            _ => return None,
        }
    }
    (!found.setup.as_os_str().is_empty()).then_some(found)
}

/// Not 0 when the window could not be used: the installer then shows its own.
pub fn run(args: impl Iterator<Item = String>, icon: Option<egui::IconData>) -> i32 {
    let Some(found) = parse(args) else {
        eprintln!("usage: BetterGMK87 setup-screen --setup FILE [--lang en|pt] [--dir FOLDER] [--desktop]");
        return 2;
    };
    let settings = AppSettings::load();
    let base = std::env::var_os("LOCALAPPDATA").map_or_else(PathBuf::new, PathBuf::from);
    let screen = Screen {
        update: found.dir.is_some(),
        dir: found
            .dir
            .unwrap_or_else(|| base.join("Programs").join("BetterGMK87")),
        setup: found.setup,
        language: if found.portuguese {
            Language::Pt
        } else {
            Language::En
        },
        accepted: false,
        crash_reports: settings.crash_reports,
        desktop: found.desktop,
        look: settings.appearance,
        step: Step::Welcome,
        at: 0.0,
        keyboards: None,
    };
    open_window(SIZE, screen.look, icon, screen)
}

/// A small window without a frame, in the middle of the main monitor. Returns the exit code.
pub fn open_window(
    size: egui::Vec2,
    look: theme::Appearance,
    icon: Option<egui::IconData>,
    app: impl eframe::App + 'static,
) -> i32 {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("BetterGMK87")
        .with_inner_size(size)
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
            Ok(Box::new(app))
        }),
    );
    i32::from(result.is_err())
}

enum Step {
    Welcome,
    Terms,
    /// The app is open; the installation starts by itself once it is closed.
    Blocked(Instant),
    Working(Receiver<Result<(), String>>),
    Done,
    Failed(String),
}

struct Screen {
    setup: PathBuf,
    dir: PathBuf,
    update: bool,
    language: Language,
    accepted: bool,
    crash_reports: bool,
    desktop: bool,
    look: theme::Appearance,
    step: Step,
    at: f32,
    keyboards: Option<[egui::TextureHandle; 2]>,
}

/// The stripes and the tilted keyboard; `at` goes from 0 to 1 as they come in.
pub fn hero(ui: &egui::Ui, rect: Rect, keyboard: &egui::TextureHandle, at: f32) {
    let scale = rect.width() / SIZE.x;
    let left = 1.0 - at.clamp(0.0, 1.0);
    let shown = 1.0 - left * left * left;
    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    p.rect_filled(rect, 0.0, theme::back());
    let livery = theme::Livery {
        top: rect.top() + 52.0 * scale,
        stripe: 17.0 * scale,
        bend: rect.right() - 210.0 * scale,
        angle: 0.55,
    };
    theme::stripes(&p, rect, livery, shown);
    let size = vec2(1.0, 833.0 / 2016.0) * 500.0 * scale;
    let center = pos2(
        rect.right() - (235.0 - 80.0 * (1.0 - shown)) * scale,
        rect.top() + 112.0 * scale,
    );
    let mut picture = egui::Mesh::with_texture(keyboard.id());
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let tint = egui::Color32::WHITE.gamma_multiply(shown);
    picture.add_rect_with_uv(Rect::from_center_size(center, size), whole, tint);
    picture.rotate(egui::emath::Rot2::from_angle(0.2), center);
    p.add(picture);
}

impl Screen {
    fn working(&self) -> bool {
        matches!(self.step, Step::Working(_))
    }

    /// Waits for the app to be closed, then installs.
    fn start(&mut self, ctx: &egui::Context) {
        if ipc::app_is_open() {
            self.step = Step::Blocked(Instant::now());
            return;
        }
        let log = std::env::temp_dir().join("BetterGMK87-setup.log");
        let mut command = std::process::Command::new(&self.setup);
        command
            .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
            .arg(match self.language {
                Language::Pt => "/LANG=pt",
                _ => "/LANG=en",
            })
            .arg(format!("/DIR={}", self.dir.display()))
            .arg(if self.desktop {
                "/TASKS=desktopicon"
            } else {
                "/TASKS="
            })
            .arg(format!("/LOG={}", log.display()));
        let (language, crash_reports) = (self.language, self.crash_reports);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = match command.status() {
                Ok(s) if s.success() => keep_answers(language, crash_reports),
                Ok(s) => Err(tr!(
                    "The installer stopped with code {code}. Details in {file}.",
                    code = s.code().unwrap_or(-1),
                    file = log.display()
                )),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.step = Step::Working(rx);
    }

    fn follow(&mut self, ctx: &egui::Context) {
        match &self.step {
            Step::Working(rx) => {
                let result = match rx.try_recv() {
                    Ok(result) => result,
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => Err("the installation thread ended".into()),
                };
                self.step = match result {
                    Ok(()) => Step::Done,
                    Err(e) => Step::Failed(e),
                };
            }
            Step::Blocked(checked) => {
                if checked.elapsed() > Duration::from_millis(700) {
                    self.start(ctx);
                }
                ctx.request_repaint_after(Duration::from_millis(250));
            }
            _ => {}
        }
    }

    fn languages(&mut self, ui: &mut egui::Ui) {
        for (language, name) in [(Language::Pt, "PT"), (Language::En, "EN")] {
            ui.selectable_value(&mut self.language, language, name)
                .on_hover_text(language.native());
        }
    }

    fn welcome(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            let title = if self.update {
                t("Update BetterGMK87")
            } else {
                t("Install BetterGMK87")
            };
            ui.label(RichText::new(title).font(theme::legend(34.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.languages(ui);
            });
        });
        ui.label(
            RichText::new(t("Your GMK87's lights, keys and screen, your way."))
                .color(theme::muted()),
        );
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.accepted, t("I read and accept the terms"));
            if ui.link(t("Read the terms")).clicked() {
                self.step = Step::Terms;
            }
        });
        ui.checkbox(
            &mut self.crash_reports,
            t("Keep a report when the app crashes (optional)"),
        )
        .on_hover_text(t(
            "It stays on this computer. The next time the app opens, it shows you the report and you decide whether to send it.",
        ));
        ui.checkbox(&mut self.desktop, t("Create a desktop shortcut"));
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.horizontal(|ui| {
                let text = if self.update {
                    t("Update")
                } else {
                    t("Install")
                };
                let button = theme::primary(text).min_size(vec2(180.0, 42.0));
                if ui
                    .add_enabled(self.accepted, button)
                    .on_disabled_hover_text(t("Accept the terms to continue"))
                    .clicked()
                {
                    self.start(ctx);
                }
                ui.add_space(8.0);
                if ui.button(t("Change folder")).clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.dir = own_folder(dir);
                    }
                }
                let dir = RichText::new(self.dir.display().to_string());
                ui.add(egui::Label::new(dir.small().color(theme::muted())).truncate());
            });
        });
    }

    fn terms(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(t("Terms and privacy")).font(theme::legend(26.0)));
        let text = TERMS[usize::from(self.language == Language::Pt)];
        egui::Panel::bottom("terms_back")
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                top: 12,
                ..egui::Margin::ZERO
            }))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.add(theme::primary(t("Accept"))).clicked() {
                        self.accepted = true;
                        self.step = Step::Welcome;
                    }
                    if ui.button(t("Back")).clicked() {
                        self.step = Step::Welcome;
                    }
                });
            });
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(
                    RichText::new(text.trim_start_matches('\u{feff}')).color(theme::nav_text()),
                );
            });
    }

    fn message(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let (title, text) = match &self.step {
            Step::Blocked(_) => (
                t("Close BetterGMK87 to continue"),
                t("Right-click its icon next to the clock and pick Quit. The installation continues by itself.").to_string(),
            ),
            Step::Working(_) => (t("Installing…"), t("It takes a few seconds.").to_string()),
            Step::Failed(e) => (t("Could not install"), e.clone()),
            _ => (
                t("All set!"),
                t("BetterGMK87 is installed. You find it in the Start menu.").to_string(),
            ),
        };
        ui.add_space(20.0);
        ui.label(RichText::new(title).font(theme::legend(34.0)));
        ui.label(RichText::new(text).color(theme::muted()));
        if matches!(self.step, Step::Working(_) | Step::Blocked(_)) {
            ui.add_space(24.0);
            running_stripes(ui);
        }
        let big = vec2(180.0, 42.0);
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.horizontal(|ui| match &self.step {
                Step::Done => {
                    if ui
                        .add(theme::primary(t("Open BetterGMK87")).min_size(big))
                        .clicked()
                    {
                        // Its folder, not the temporary one, which is deleted when this closes.
                        if let Err(e) = std::process::Command::new(self.dir.join("BetterGMK87.exe"))
                            .current_dir(&self.dir)
                            .spawn()
                        {
                            self.step = Step::Failed(e.to_string());
                            return;
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button(t("Close")).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                Step::Failed(_) => {
                    if ui
                        .add(theme::primary(t("Try again")).min_size(big))
                        .clicked()
                    {
                        self.step = Step::Welcome;
                    }
                }
                Step::Blocked(_) if ui.button(t("Back")).clicked() => {
                    self.step = Step::Welcome;
                }
                _ => {}
            });
        });
    }
}

/// The program goes in a folder of its own, not loose in the one picked.
fn own_folder(picked: PathBuf) -> PathBuf {
    if picked
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("BetterGMK87"))
    {
        picked
    } else {
        picked.join("BetterGMK87")
    }
}

/// The answers go straight to the settings of the app. The language only on a new install.
fn keep_answers(language: Language, crash_reports: bool) -> Result<(), String> {
    if let Err(e) = gmk87_proto::data_dir::migrate() {
        tracing::warn!(error = %e, "still using the old data folder");
    }
    let fresh = !crate::claude::app_dir().join("settings.json").exists();
    let mut settings = AppSettings::load();
    settings.crash_reports = crash_reports;
    if fresh {
        settings.language = language;
    }
    crate::crash::set_enabled(crash_reports);
    settings
        .save()
        .map_err(|e| tr!("Could not save the settings: {error}", error = e))
}

/// The six colors passing by: the silent installer does not tell how far it is.
fn running_stripes(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.0), Sense::hover());
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, 5.0, theme::inset());
    let each = 34.0;
    let band = each * theme::STRIPES.len() as f32;
    let x = (ui.input(|i| i.time) as f32 * 420.0) % (rect.width() + band);
    for (i, color) in theme::STRIPES.into_iter().enumerate() {
        let left = rect.left() + x - each * (i + 1) as f32;
        let part = Rect::from_min_size(pos2(left, rect.top()), vec2(each + 0.5, rect.height()));
        p.rect_filled(part, 0.0, color);
    }
    ui.ctx().request_repaint();
}

impl eframe::App for Screen {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::sync(&ctx, self.look);
        i18n::set(self.language);
        self.follow(&ctx);
        if self.working() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.at < 1.0 {
            self.at += ctx.input(|i| i.stable_dt).min(0.05) / 1.1;
            ctx.request_repaint();
        }
        let window = ctx.content_rect();
        let drag = ui.interact(window, egui::Id::unique("setup_drag"), Sense::drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.painter().rect_filled(window, 0.0, theme::back());
        let keyboards = self
            .keyboards
            .get_or_insert_with(|| crate::app::keyboard_pictures(&ctx));
        hero(
            ui,
            window,
            &keyboards[usize::from(theme::is_light())],
            self.at,
        );

        if !self.working() {
            let at =
                Rect::from_min_size(pos2(window.right() - 46.0, window.top()), vec2(46.0, 32.0));
            let x = ui.interact(at, egui::Id::unique("setup_close"), Sense::click());
            x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t("Close")));
            if x.hovered() {
                ui.painter().rect_filled(at, 0.0, theme::raised());
            }
            let mark = Rect::from_center_size(at.center(), egui::Vec2::splat(10.0));
            theme::icon(ui.painter(), mark, theme::Icon::Close, theme::text());
            if x.clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        // The terms need the room.
        let reading = matches!(self.step, Step::Terms);
        let top = theme::glide(
            &ctx,
            egui::Id::unique("setup_card"),
            if reading { 44.0 } else { HERO + 40.0 },
            13.0,
        );
        let card = Rect::from_min_max(window.min + vec2(36.0, top), window.max - vec2(36.0, 36.0));
        theme::floating(ui.painter(), card);
        let mut inside = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(card.shrink2(vec2(34.0, 26.0)))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        match self.step {
            Step::Welcome => self.welcome(&mut inside, &ctx),
            Step::Terms => self.terms(&mut inside),
            _ => self.message(&mut inside, &ctx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_installer_found() {
        let read = |args: &[&str]| parse(args.iter().map(ToString::to_string));
        assert_eq!(read(&[]), None);
        assert_eq!(read(&["--setup"]), None);
        assert_eq!(read(&["--setup", "a.exe", "--other"]), None);
        let new = read(&["--setup", "a.exe", "--lang", "en"]).unwrap();
        assert!(!new.portuguese && new.dir.is_none() && !new.desktop);
        let old = read(&[
            "--setup",
            "a.exe",
            "--lang",
            "pt",
            "--dir",
            r"C:\a b",
            "--desktop",
        ]);
        let old = old.unwrap();
        assert!(old.portuguese && old.desktop);
        assert_eq!(old.dir, Some(r"C:\a b".into()));
    }

    #[test]
    fn a_picked_folder_gets_one_of_its_own() {
        assert_eq!(
            own_folder(r"D:\Apps".into()),
            PathBuf::from(r"D:\Apps\BetterGMK87")
        );
        assert_eq!(
            own_folder(r"D:\bettergmk87".into()),
            PathBuf::from(r"D:\bettergmk87")
        );
    }
}
