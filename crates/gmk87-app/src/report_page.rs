//! Página "Reportar problema".

use eframe::egui::{self, RichText};

use crate::app::GmkApp;
use crate::i18n::t;
use crate::worker::Conn;
use crate::{theme, tr};

/// Onde os problemas do projeto são abertos.
const ISSUES: &str = "https://github.com/caiobasf/KeyboardScreen/issues/new";

impl GmkApp {
    /// Versão do app, sistema e teclado: o que ajuda a entender um problema.
    fn diagnostics(&self) -> String {
        let (_, conn, _) = self.connection();
        let firmware = match &self.conn {
            Conn::Project {
                version, wireless, ..
            } => tr!(
                "projeto v{version} ({link})",
                version = version,
                link = if *wireless { "2.4 GHz" } else { t("cabo") }
            ),
            Conn::Connected => t("de fábrica (cabo)").into(),
            Conn::Simulated => t("simulado").into(),
            _ => t("nenhum").into(),
        };
        let device = self.settings.device.map_or_else(
            || t("automático").to_string(),
            |d| format!("{:04X}:{:04X}", d.vendor_id, d.product_id),
        );
        [
            tr!(
                "App: gmk87-claude {versao}",
                versao = env!("CARGO_PKG_VERSION")
            ),
            tr!(
                "Sistema: {os} {arch}",
                os = std::env::consts::OS,
                arch = std::env::consts::ARCH
            ),
            tr!("Conexão: {conn}", conn = conn),
            tr!("Firmware: {firmware}", firmware = firmware),
            tr!("Aparelho: {device}", device = device),
        ]
        .join("\n")
    }

    pub fn report_page(&mut self, ui: &mut egui::Ui) {
        theme::section(
            ui,
            t("O que aconteceu?"),
            t("o que você fez, o que esperava e o que viu"),
        );
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::TextEdit::multiline(&mut self.report_text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(7)
                    .hint_text(t(
                        "Ex.: ao enviar duas telas pelo 2.4 GHz, a barra parou em 40%…",
                    )),
            );
        });

        ui.add_space(14.0);
        theme::section(
            ui,
            t("Vai junto"),
            t("nada pessoal: só versões e o estado da conexão"),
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
            t("(anexe o log de hoje, da pasta de logs do app)")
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
                .add(theme::primary(t("Abrir no GitHub")))
                .on_hover_text(t(
                    "Abre a página de novo problema do projeto, já preenchida",
                ))
                .clicked()
            {
                let url = format!(
                    "{ISSUES}?title={}&body={}",
                    encode(title.trim()),
                    encode(&body)
                );
                if let Err(e) = std::process::Command::new("explorer").arg(&url).spawn() {
                    tracing::warn!(error = %e, "não abriu o navegador");
                }
            }
            if ui.button(t("Copiar texto")).clicked() {
                ui.ctx().copy_text(body.clone());
            }
            if ui
                .button(t("Abrir pasta de logs"))
                .on_hover_text(t("O log do dia ajuda muito: anexe-o ao relato"))
                .clicked()
            {
                let dir = crate::logging::log_dir();
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer").arg(&dir).spawn();
            }
        });
    }
}

/// Codifica um texto para ir no endereço (RFC 3986: só letras, números e `-._~` passam).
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
