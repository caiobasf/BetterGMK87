//! "Try without a keyboard": a second window of the app, with the simulated keyboard. It is another
//! process (`--sim`), so the real settings and the search for the real keyboard are not touched.

use crate::app::{GmkApp, Message};
use crate::claude::AppSettings;
use crate::i18n::t;
use crate::tr;

/// Whether this process runs with the simulated keyboard.
pub fn simulated() -> bool {
    std::env::args().any(|a| a == "--sim" || a == "--sim-absent")
}

impl GmkApp {
    pub fn open_demo(&mut self) {
        if let Some(demo) = &mut self.demo {
            if matches!(demo.try_wait(), Ok(None)) {
                self.message = Some(Message {
                    ok: true,
                    text: t("The demonstration is already open in another window.").into(),
                });
                return;
            }
        }
        if let Err(e) = AppSettings::prepare_demo(&self.settings) {
            tracing::warn!(error = %e, "the demonstration keeps its own language and theme");
        }
        let started = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .arg("--sim")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
        });
        match started {
            Ok(demo) => self.demo = Some(demo),
            Err(e) => {
                self.message = Some(Message {
                    ok: false,
                    text: tr!("Could not open the demonstration: {error}", error = e),
                });
            }
        }
    }

    /// Claude Code's settings are real even in the demonstration. Returns whether it was refused.
    pub fn refuse_in_demo(&mut self) -> bool {
        if simulated() {
            self.message = Some(Message {
                ok: false,
                text: t("Not available in the demonstration: it would change Claude Code's real settings.")
                    .into(),
            });
        }
        simulated()
    }
}
