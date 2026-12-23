//! Crash reports, off until the user agrees: a panic leaves one text file on this computer, and the
//! next start shows it and offers to open it as a GitHub issue. Nothing is sent from here.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, RichText};

use crate::app::GmkApp;
use crate::i18n::t;
use crate::theme;

static ENABLED: AtomicBool = AtomicBool::new(false);

/// The report travels in a link, and Windows cuts the long ones.
const MAX_MESSAGE: usize = 500;

fn path() -> PathBuf {
    let simulated = std::env::args().any(|a| a == "--sim" || a == "--sim-absent");
    crate::claude::app_dir()
        .join("crashes")
        .join(if simulated { "last-sim.txt" } else { "last.txt" })
}

/// Every panic goes to the log; the report is written only with the user's consent.
pub fn watch(enabled: bool) {
    set_enabled(enabled);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("unknown");
        let place = info.location().map(ToString::to_string);
        let place = place.unwrap_or_else(|| "unknown".into());
        let thread = std::thread::current();
        let thread = thread.name().unwrap_or("unnamed");
        tracing::error!(thread, place, message, "panic");
        if ENABLED.load(Ordering::Relaxed) {
            let home = std::env::var("USERPROFILE").unwrap_or_default();
            let _ = keep(&path(), &describe(thread, &place, message, &home));
        }
        before(info);
    }));
}

/// Turning it off also deletes the report that was waiting.
pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
    if !enabled {
        discard();
    }
}

fn describe(thread: &str, place: &str, message: &str, home: &str) -> String {
    let message: String = without_home(message, home)
        .chars()
        .take(MAX_MESSAGE)
        .collect();
    format!(
        "App: BetterGMK87 {}\nSystem: {} {}\nWhen: {}\nThread: {thread}\nPlace: {}\nError: {message}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        chrono::Utc::now().format("%Y-%m-%d %H:%M UTC"),
        without_home(place, home),
    )
}

/// The user's folder usually has their name in it.
fn without_home(text: &str, home: &str) -> String {
    if home.is_empty() {
        return text.to_string();
    }
    // As is, as `{:?}` prints it, and with forward slashes.
    [home.replace('\\', "\\\\"), home.into(), home.replace('\\', "/")]
        .iter()
        .fold(text.to_string(), |text, home| text.replace(home, "~"))
}

/// The first crash stays until it is dealt with: the ones after it are often its consequence.
fn keep(path: &Path, report: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::File::create_new(path)?;
    file.write_all(report.as_bytes())
}

pub fn pending() -> Option<String> {
    let text = std::fs::read_to_string(path()).ok()?;
    (!text.trim().is_empty()).then_some(text)
}

fn discard() {
    match std::fs::remove_file(path()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            tracing::warn!(error = %e, "could not delete the crash report");
        }
        _ => {}
    }
}

impl GmkApp {
    pub fn crash_dialog(&mut self, ctx: &egui::Context) {
        let Some(report) = &self.crash_report else {
            return;
        };
        let modal = theme::modal("crash_report").show(ctx, |ui| {
            ui.set_width(480.0);
            ui.heading(t("The app crashed last time"));
            ui.add_space(6.0);
            ui.label(t(
                "Want to report it? This is everything the report has:",
            ));
            theme::row().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(RichText::new(report).monospace().color(theme::muted()))
                        .wrap(),
                );
            });
            ui.label(
                RichText::new(t(
                    "It opens on GitHub, in your browser, already filled in. You can edit it there, and it is only published when you submit it. Reports on GitHub are public and show your user name.",
                ))
                .small()
                .color(theme::muted()),
            );
            ui.add_space(8.0);
            // `Some(true)`: open it; `Some(false)`: delete it.
            let mut choice = None;
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Open on GitHub"))).clicked() {
                    choice = Some(true);
                }
                if ui.button(t("Delete report")).clicked() {
                    choice = Some(false);
                }
                if ui.button(t("Later")).clicked() {
                    ui.close();
                }
            });
            choice
        });
        match modal.inner {
            Some(open) => {
                if open {
                    crate::report_page::open_issue("Crash report", report);
                }
                discard();
                self.crash_report = None;
            }
            // Asked again on the next start.
            None if modal.should_close() => self.crash_report = None,
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_leaves_the_user_folder_out() {
        let home = r"C:\Users\Someone";
        let message = r#"no file C:\Users\Someone\a.gif, "C:\\Users\\Someone\\b", C:/Users/Someone/c"#;
        let report = describe("worker", r"C:\Users\Someone\src\x.rs:1:2", message, home);
        assert!(!report.contains("Someone"), "{report}");
        assert!(report.contains(r"Place: ~\src\x.rs:1:2"));
        assert!(report.contains(env!("CARGO_PKG_VERSION")));
        assert_eq!(without_home("same", ""), "same");
    }

    #[test]
    fn long_messages_are_cut_between_characters() {
        let report = describe("main", "x.rs:1:1", &"ç".repeat(5000), "");
        assert_eq!(report.matches('ç').count(), MAX_MESSAGE);
    }

    /// Run by the next test in a process of its own: the panic hook is global.
    #[test]
    #[ignore]
    fn crash_here() {
        watch(std::env::var_os("CRASH_CONSENT").is_some());
        panic!("example");
    }

    #[test]
    fn a_crash_is_only_written_with_consent() {
        let dir = std::env::temp_dir().join(format!("gmk87-panic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("BetterGMK87").join("crashes").join("last.txt");
        let crash = |consent: bool| {
            let mut run = std::process::Command::new(std::env::current_exe().unwrap());
            run.args(["crash::tests::crash_here", "--exact", "--ignored"]);
            run.env("APPDATA", &dir).env_remove("CRASH_CONSENT");
            if consent {
                run.env("CRASH_CONSENT", "1");
            }
            assert!(!run.output().unwrap().status.success());
        };
        crash(false);
        assert!(!file.exists());
        crash(true);
        let report = std::fs::read_to_string(&file).unwrap();
        assert!(report.contains("Error: example"), "{report}");
        assert!(report.contains("crash.rs:"), "{report}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_first_crash_is_kept() {
        let dir = std::env::temp_dir().join(format!("gmk87-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("last.txt");
        keep(&file, "first").unwrap();
        assert!(keep(&file, "second").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "first");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
