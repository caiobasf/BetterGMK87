//! Estados do Claude Code (vindos dos hooks) e o que a tela mostra em cada um.

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::i18n::t;
use crate::keyboard_settings::KeyboardSettings;
use crate::screens::{Layout, Target};
use crate::shortcuts::Shortcut;

/// Estado do Claude Code, como os hooks informam.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClaudeState {
    /// Processando um pedido (`UserPromptSubmit`, `PreToolUse`).
    Working,
    /// Esperando o usuário: pedido de permissão (`Notification`).
    Waiting,
    /// Terminou a resposta (`Stop`) ou a sessão acabou.
    Idle,
}

impl ClaudeState {
    pub const ALL: [Self; 3] = [Self::Working, Self::Waiting, Self::Idle];

    pub fn label(self) -> &'static str {
        match self {
            Self::Working => t("Trabalhando"),
            Self::Waiting => t("Esperando você"),
            Self::Idle => t("Parado"),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Idle => "idle",
        }
    }
}

impl fmt::Display for ClaudeState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ClaudeState {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_lowercase().as_str() {
            "working" | "trabalhando" => Ok(Self::Working),
            "waiting" | "esperando" => Ok(Self::Waiting),
            "idle" | "parado" => Ok(Self::Idle),
            other => Err(format!(
                "estado '{other}' desconhecido (use working, waiting ou idle)"
            )),
        }
    }
}

/// O que fazer com a tela num estado. No arquivo é um texto: `keep`, `clock` ou `slotN`
/// (tela N, a partir de 0; o nome vem de quando só havia os slots 0 e 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum ScreenChoice {
    /// Não mexe na tela.
    Keep,
    Clock,
    Screen(u8),
}

impl From<ScreenChoice> for String {
    fn from(c: ScreenChoice) -> Self {
        match c {
            ScreenChoice::Keep => "keep".into(),
            ScreenChoice::Clock => "clock".into(),
            ScreenChoice::Screen(i) => format!("slot{i}"),
        }
    }
}

impl TryFrom<String> for ScreenChoice {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        match s.as_str() {
            "keep" => Ok(Self::Keep),
            "clock" => Ok(Self::Clock),
            other => other
                .strip_prefix("slot")
                .and_then(|n| n.parse().ok())
                .map(Self::Screen)
                .ok_or_else(|| format!("tela '{other}' desconhecida")),
        }
    }
}

impl ScreenChoice {
    pub fn label(self, layout: &Layout) -> String {
        match self.target() {
            None => t("não mudar").into(),
            Some(t) => layout.target_label(t),
        }
    }

    pub fn target(self) -> Option<Target> {
        match self {
            Self::Keep => None,
            Self::Clock => Some(Target::Clock),
            Self::Screen(i) => Some(Target::Screen(i)),
        }
    }
}

/// Configuração da integração, salva em `%APPDATA%\gmk87-claude\settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaudeSettings {
    pub enabled: bool,
    pub working: ScreenChoice,
    pub waiting: ScreenChoice,
    pub idle: ScreenChoice,
    /// Tempo mínimo entre duas trocas automáticas (protege a flash; veja o spike S4).
    pub min_interval_s: u32,
    /// Uma das telas é a de status (contexto e limites de uso), regravada de vez em quando.
    pub status_enabled: bool,
    /// Tempo mínimo entre dois envios da tela de status (cada envio regrava todas as telas).
    pub status_min_minutes: u32,
}

impl Default for ClaudeSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            working: ScreenChoice::Screen(0),
            // Ordem do botão do mascote: martelando primeiro, parado depois.
            waiting: ScreenChoice::Screen(1),
            idle: ScreenChoice::Screen(1),
            min_interval_s: DEFAULT_MIN_INTERVAL_S,
            status_enabled: false,
            status_min_minutes: DEFAULT_STATUS_MINUTES,
        }
    }
}

pub const DEFAULT_STATUS_MINUTES: u32 = 30;
pub const MIN_STATUS_MINUTES: u32 = 5;
pub const MAX_STATUS_MINUTES: u32 = 240;

/// Padrão conservador enquanto o S4 não diz se cada troca grava na flash.
pub const DEFAULT_MIN_INTERVAL_S: u32 = 10;
pub const MAX_MIN_INTERVAL_S: u32 = 300;

impl ClaudeSettings {
    pub fn choice(&self, state: ClaudeState) -> ScreenChoice {
        match state {
            ClaudeState::Working => self.working,
            ClaudeState::Waiting => self.waiting,
            ClaudeState::Idle => self.idle,
        }
    }

    pub fn choice_mut(&mut self, state: ClaudeState) -> &mut ScreenChoice {
        match state {
            ClaudeState::Working => &mut self.working,
            ClaudeState::Waiting => &mut self.waiting,
            ClaudeState::Idle => &mut self.idle,
        }
    }

    pub fn min_interval(&self) -> Duration {
        Duration::from_secs(u64::from(self.min_interval_s.min(MAX_MIN_INTERVAL_S)))
    }

    pub fn status_interval(&self) -> Duration {
        let m = self
            .status_min_minutes
            .clamp(MIN_STATUS_MINUTES, MAX_STATUS_MINUTES);
        Duration::from_secs(u64::from(m) * 60)
    }
}

/// Tudo o que o app guarda entre execuções.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub claude: ClaudeSettings,
    pub shortcuts: Vec<Shortcut>,
    pub keyboard: KeyboardSettings,
    /// Aparelho escolhido à mão; sem ele, o app procura o GMK87 sozinho.
    pub device: Option<SavedDevice>,
    /// Visual escolhido para o relógio do próprio teclado.
    pub clock_face: crate::clock_face::ClockFace,
    /// Tema e cor de destaque do app.
    pub appearance: crate::theme::Appearance,
    /// Idioma da interface.
    pub language: crate::i18n::Language,
    /// Perfis guardados e o último aplicado ou salvo.
    pub profiles: Vec<crate::profiles_page::Profile>,
    pub profile: Option<String>,
    /// Idioma, modo e recordes do typing test.
    pub typing: crate::typing::TypingSettings,
    /// Cor do teclado desenhado.
    pub board_color: crate::board::BoardColor,
}

/// VID/PID guardados do aparelho escolhido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDevice {
    pub vendor_id: u16,
    pub product_id: u16,
}

impl From<SavedDevice> for gmk87_proto::DeviceId {
    fn from(d: SavedDevice) -> Self {
        Self {
            vendor_id: d.vendor_id,
            product_id: d.product_id,
        }
    }
}

impl From<gmk87_proto::DeviceId> for SavedDevice {
    fn from(d: gmk87_proto::DeviceId) -> Self {
        Self {
            vendor_id: d.vendor_id,
            product_id: d.product_id,
        }
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            device: None,
            clock_face: crate::clock_face::ClockFace::default(),
            appearance: crate::theme::Appearance::default(),
            language: crate::i18n::Language::default(),
            profiles: Vec::new(),
            profile: None,
            claude: ClaudeSettings::default(),
            shortcuts: vec![Shortcut::default()],
            keyboard: KeyboardSettings::default(),
            typing: crate::typing::TypingSettings::default(),
            board_color: crate::board::BoardColor::default(),
        }
    }
}

pub fn app_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|d| PathBuf::from(d).join("gmk87-claude"))
        .unwrap_or_else(|| PathBuf::from("."))
}

impl AppSettings {
    fn path() -> PathBuf {
        // O simulador não mexe nos ajustes do app de verdade.
        let simulated = std::env::args().any(|a| a == "--sim" || a == "--sim-ausente");
        app_dir().join(if simulated {
            "settings-sim.json"
        } else {
            "settings.json"
        })
    }

    /// Lê do disco; se não existir ou estiver inválido, usa o padrão (e avisa no log).
    pub fn load() -> Self {
        let path = Self::path();
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!(error = %e, path = %path.display(), "configuração inválida; usando o padrão");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        // Grava num temporário e troca, para não deixar o arquivo pela metade.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_parse_in_both_languages() {
        assert_eq!("working".parse(), Ok(ClaudeState::Working));
        assert_eq!(" Esperando ".parse(), Ok(ClaudeState::Waiting));
        assert_eq!("IDLE".parse(), Ok(ClaudeState::Idle));
        assert!("dormindo".parse::<ClaudeState>().is_err());
    }

    #[test]
    fn settings_fill_missing_fields_with_defaults() {
        let s: AppSettings = serde_json::from_str(r#"{"claude":{"idle":"keep"}}"#).unwrap();
        assert_eq!(s.claude.idle, ScreenChoice::Keep);
        assert_eq!(s.claude.working, ScreenChoice::Screen(0));
        assert_eq!(s.claude.min_interval_s, DEFAULT_MIN_INTERVAL_S);
        let round: AppSettings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(round, s);
        assert_eq!(s.shortcuts, [Shortcut::default()]);
    }

    #[test]
    fn old_slot_names_still_load() {
        let s: AppSettings = serde_json::from_str(
            r#"{"claude":{"working":"slot0","waiting":"slot1","idle":"slot5"},"shortcuts":[]}"#,
        )
        .unwrap();
        assert_eq!(s.claude.waiting, ScreenChoice::Screen(1));
        assert_eq!(s.claude.idle, ScreenChoice::Screen(5));
        assert!(s.shortcuts.is_empty());
        assert!(serde_json::from_str::<AppSettings>(r#"{"claude":{"idle":"x"}}"#).is_err());
    }
}
