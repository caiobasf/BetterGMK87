//! "Report a problem" page.

use eframe::egui::{self, RichText};

use crate::app::GmkApp;
use crate::i18n::t;
use crate::worker::Conn;
use crate::{theme, tr};

/// Where project issues are opened.
const ISSUES: &str = "https://github.com/caiobasf/BetterGMK87/issues/new";

impl GmkApp {
    /// App version, system and keyboard: what helps in understanding a problem.
    fn diagnostics(&self) -> String {
        let (_, conn, _) = self.connection();
        let firmware = match &self.conn {
            Conn::Project {
                version, wireless, ..
            } => tr!(
                "project v{version} ({link})",
                version = version,
                link = if *wireless { "2.4 GHz" } else { t("cable") }
            ),
            Conn::Connected => t("factory (cable)").into(),
            Conn::Simulated => t("simulated").into(),
            _ => t("none").into(),
        };
        let device = self.settings.device.map_or_else(
            || t("automatic").to_string(),
            |d| format!("{:04X}:{:04X}", d.vendor_id, d.product_id),
        );
        [
            tr!(
                "App: gmk87-claude {version}",
                version = env!("CARGO_PKG_VERSION")
            ),
            tr!(
                "System: {os} {arch}",
                os = std::env::consts::OS,
                arch = std::env::consts::ARCH
            ),
            tr!("Connection: {conn}", conn = conn),
            tr!("Firmware: {firmware}", firmware = firmware),
            tr!("Device: {device}", device = device),
        ]
        .join("\n")
    }

    pub fn report_page(&mut self, ui: &mut egui::Ui) {
        theme::section(
            ui,
            t("What happened?"),
            t("what you did, what you expected and what you saw"),
        );
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::TextEdit::multiline(&mut self.report_text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(7)
                    .hint_text(t(
                        "E.g. when sending two screens over 2.4 GHz, the bar stopped at 40%…",
                    )),
            );
        });

        ui.add_space(14.0);
        theme::section(
            ui,
            t("Included"),
            t("nothing personal: only versions and the connection state"),
        );
        let info = self.diagnostics();
        theme::row().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&info).monospace().color(theme::muted()));
        });

        ui.add_space(14.0);
        let body = format!(
            "{}\n\n---\n{info}\n\n{}",
            self.report_text.trim(),
            t("(attach today's log, from the app's logs folder)")
        );
        ui.horizontal(|ui| {
            let title = self
                .report_text
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(80)
                .collect::<String>();
            if ui
                .add(theme::primary(t("Open on GitHub")))
                .on_hover_text(t(
                    "Opens the project's new issue page, already filled in",
                ))
                .clicked()
            {
                let url = format!(
                    "{ISSUES}?title={}&body={}",
                    encode(title.trim()),
                    encode(&body)
                );
                if let Err(e) = std::process::Command::new("explorer").arg(&url).spawn() {
                    tracing::warn!(error = %e, "could not open the browser");
                }
            }
            if ui.button(t("Copy text")).clicked() {
                ui.ctx().copy_text(body.clone());
            }
            if ui
                .button(t("Open logs folder"))
                .on_hover_text(t("Today's log helps a lot: attach it to your report"))
                .clicked()
            {
                let dir = crate::logging::log_dir();
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer").arg(&dir).spawn();
            }
        });
    }
}

/// Encodes text for use in a URL (RFC 3986: only letters, digits and `-._~` pass through).
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::encode;

    #[test]
    fn encodes_reserved_and_accented_characters() {
        assert_eq!(encode("a b&c=ç\n"), "a%20b%26c%3D%C3%A7%0A");
        assert_eq!(encode("v0.1-x_y~"), "v0.1-x_y~");
    }
}
