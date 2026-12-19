//! Claude Code states (coming from the hooks) and what the screen shows in each one.

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::i18n::t;
use crate::keyboard_settings::KeyboardSettings;
use crate::screens::{Layout, Target};
use crate::shortcuts::Shortcut;

/// Claude Code state, as reported by the hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClaudeState {
    /// Processing a request (`UserPromptSubmit`, `PreToolUse`).
    Working,
    /// Waiting for the user: permission request (`Notification`).
    Waiting,
    /// Finished the response (`Stop`) or the session ended.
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

/// What to do with the screen in a given state. In the file it is a string: `keep`, `clock` or
/// `slotN` (screen N, counting from 0; the name dates from when there were only slots 0 and 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum ScreenChoice {
    /// Leave the screen alone.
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

/// Integration settings, saved in `%APPDATA%\gmk87-claude\settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaudeSettings {
    pub enabled: bool,
    pub working: ScreenChoice,
    pub waiting: ScreenChoice,
    pub idle: ScreenChoice,
    /// Minimum time between two automatic switches (protects the flash; see spike S4).
    pub min_interval_s: u32,
    /// One of the screens is the status screen (context and usage limits), rewritten now and then.
    pub status_enabled: bool,
    /// Minimum time between two uploads of the status screen (each upload rewrites all screens).
    pub status_min_minutes: u32,
}

impl Default for ClaudeSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            working: ScreenChoice::Screen(0),
            // Mascot button order: hammering first, idle afterwards.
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

/// Conservative default until S4 tells us whether each switch writes to flash.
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

/// Everything the app keeps between runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub claude: ClaudeSettings,
    pub shortcuts: Vec<Shortcut>,
    pub keyboard: KeyboardSettings,
    /// Device picked by hand; without it, the app looks for the GMK87 on its own.
    pub device: Option<SavedDevice>,
    /// Look chosen for the keyboard's own clock.
    pub clock_face: crate::clock_face::ClockFace,
    /// App theme and accent color.
    pub appearance: crate::theme::Appearance,
    /// Interface language.
    pub language: crate::i18n::Language,
    /// Saved profiles and the last one applied or saved.
    pub profiles: Vec<crate::profiles_page::Profile>,
    pub profile: Option<String>,
    /// Language, mode and records of the typing test.
    pub typing: crate::typing::TypingSettings,
    /// Color of the drawn keyboard.
    pub board_color: crate::board::BoardColor,
    /// Sidebar collapsed to its icons.
    pub sidebar_collapsed: bool,
    /// Minigame records and options.
    pub games: crate::games_page::GameSettings,
    /// The Spotify hook is on (Hooks page).
    pub spotify: bool,
}

/// Saved VID/PID of the chosen device.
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
            sidebar_collapsed: false,
            keyboard: KeyboardSettings::default(),
            typing: crate::typing::TypingSettings::default(),
            board_color: crate::board::BoardColor::default(),
            games: crate::games_page::GameSettings::default(),
            spotify: false,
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
        // The simulator does not touch the real app's settings.
        let simulated = std::env::args().any(|a| a == "--sim" || a == "--sim-ausente");
        app_dir().join(if simulated {
            "settings-sim.json"
        } else {
            "settings.json"
        })
    }

    /// Reads from disk; if missing or invalid, falls back to the default (and logs a warning).
    pub fn load() -> Self {
        let path = Self::path();
        let loaded = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!(error = %e, path = %path.display(), "configuração inválida; usando o padrão");
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        loaded.settled()
    }

    /// Brings old files up to date and gives a fresh install its first lighting layer.
    fn settled(mut self) -> Self {
        for p in &mut self.profiles {
            p.keyboard.migrate_layers();
        }
        self.keyboard.ensure_animations();
        self
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        // Write to a temp file and swap, so the file is never left half-written.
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
    fn a_fresh_install_starts_lit_and_old_files_are_updated() {
        let fresh = AppSettings::default().settled();
        assert!(fresh.keyboard.lights_set);
        assert_eq!(fresh.keyboard.animations.len(), 1);
        let old: AppSettings = serde_json::from_str(
            r#"{"keyboard":{"lights_set":true,"animations_ready":true,"active":1,
                "animations":[{"effect":1},{"effect":4}]}}"#,
        )
        .unwrap();
        let old = old.settled();
        let visible: Vec<bool> = old.keyboard.animations.iter().map(|a| a.visible).collect();
        assert_eq!(visible, [false, true]);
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
