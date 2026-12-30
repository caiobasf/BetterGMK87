//! Claude Code states (coming from the hooks) and what the screen shows in each one.

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::hooks_page::HookKind;
use crate::i18n::t;
use crate::keyboard_settings::KeyboardSettings;
use crate::mascot::Scene;
use crate::screens::{Layout, Target};
use crate::shortcuts::Shortcut;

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
            Self::Working => t("Working"),
            Self::Waiting => t("Waiting for you"),
            Self::Idle => t("Idle"),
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
            "working" => Ok(Self::Working),
            "waiting" => Ok(Self::Waiting),
            "idle" => Ok(Self::Idle),
            other => Err(format!(
                "unknown state '{other}' (use working, waiting or idle)"
            )),
        }
    }
}

/// File form: `keep`, `clock` or `slotN` (screen N from 0; the name predates multiple screens).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum ScreenChoice {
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
                .ok_or_else(|| format!("unknown screen '{other}'")),
        }
    }
}

impl ScreenChoice {
    pub fn label(self, layout: &Layout) -> String {
        match self.target() {
            None => t("don't change").into(),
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaudeSettings {
    pub enabled: bool,
    pub working: ScreenChoice,
    pub waiting: ScreenChoice,
    pub idle: ScreenChoice,
    /// The character for each state, in the order of `ClaudeState::ALL`.
    pub clawd: [Scene; 3],
    /// Minimum time between automatic switches (protects the flash).
    pub min_interval_s: u32,
    /// One screen shows context and usage limits, rewritten periodically.
    pub status_enabled: bool,
    /// Minimum time between status uploads (each rewrites all screens).
    pub status_min_minutes: u32,
}

impl Default for ClaudeSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            working: ScreenChoice::Screen(0),
            waiting: ScreenChoice::Screen(1),
            idle: ScreenChoice::Screen(1),
            clawd: [Scene::Coding, Scene::Question, Scene::Sleeping],
            min_interval_s: DEFAULT_MIN_INTERVAL_S,
            status_enabled: false,
            status_min_minutes: DEFAULT_STATUS_MINUTES,
        }
    }
}

pub const DEFAULT_STATUS_MINUTES: u32 = 30;
pub const MIN_STATUS_MINUTES: u32 = 5;
pub const MAX_STATUS_MINUTES: u32 = 240;

/// Conservative: on the stock firmware each switch writes the config.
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
    /// Picked by hand; without it the app looks for the GMK87 on its own.
    pub device: Option<SavedDevice>,
    pub clock_face: crate::clock_face::ClockFace,
    pub clock: crate::clocks_page::ClockSettings,
    pub global_light: crate::keyboard_settings::GlobalLight,
    pub appearance: crate::theme::Appearance,
    pub language: crate::i18n::Language,
    /// `profile` is the last one applied or saved.
    pub profiles: Vec<crate::profiles_page::Profile>,
    pub profile: Option<String>,
    /// Old files did not tell the names given by the app from the user's own.
    pub profile_names_ready: bool,
    /// The hook in use: only one drives the keyboard at a time.
    pub hook: Option<HookKind>,
    pub typing: crate::typing::TypingSettings,
    pub board_color: crate::board::BoardColor,
    pub sidebar_collapsed: bool,
    pub games: crate::games_page::GameSettings,
    pub spotify: bool,
    /// Consent to write crash reports; the installer looks for this name in the file.
    pub crash_reports: bool,
    pub check_app_updates: bool,
    /// Unix seconds of the last automatic check.
    pub last_app_check: Option<i64>,
    pub dismissed_app_version: Option<String>,
    /// The newer release found by the last check, so the notice survives a restart.
    pub pending_app_release: Option<crate::app_update::Release>,
}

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
            clock: crate::clocks_page::ClockSettings::default(),
            global_light: crate::keyboard_settings::GlobalLight::default(),
            appearance: crate::theme::Appearance::default(),
            language: crate::i18n::Language::default(),
            profiles: Vec::new(),
            profile: None,
            profile_names_ready: false,
            hook: None,
            claude: ClaudeSettings::default(),
            shortcuts: vec![Shortcut::default()],
            sidebar_collapsed: false,
            keyboard: KeyboardSettings::default(),
            typing: crate::typing::TypingSettings::default(),
            board_color: crate::board::BoardColor::default(),
            games: crate::games_page::GameSettings::default(),
            spotify: false,
            crash_reports: false,
            check_app_updates: true,
            last_app_check: None,
            dismissed_app_version: None,
            pending_app_release: None,
        }
    }
}

pub fn app_dir() -> PathBuf {
    gmk87_proto::data_dir::data_dir().unwrap_or_else(|| PathBuf::from("."))
}

impl AppSettings {
    fn path() -> PathBuf {
        Self::path_for(crate::demo::simulated())
    }

    /// The simulator does not touch the real app's settings.
    fn path_for(simulated: bool) -> PathBuf {
        app_dir().join(if simulated {
            "settings-sim.json"
        } else {
            "settings.json"
        })
    }

    /// A missing or invalid file gives the defaults (invalid is logged).
    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    /// The demonstration opens in the language and theme in use here; the rest it keeps to itself.
    pub fn prepare_demo(real: &Self) -> std::io::Result<()> {
        let path = Self::path_for(true);
        let mut demo = Self::load_from(&path);
        demo.language = real.language;
        demo.appearance = real.appearance;
        demo.save_to(&path)
    }

    fn load_from(path: &std::path::Path) -> Self {
        let loaded = match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!(error = %e, path = %path.display(), "invalid settings; using the defaults");
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        loaded.settled()
    }

    /// Migrates old files; a fresh install gets its first lighting layer.
    fn settled(mut self) -> Self {
        for p in &mut self.profiles {
            p.keyboard.migrate_layers();
        }
        self.mark_default_names();
        // The keyboard drawing used to be black unless white was picked; now it follows the theme.
        if self.appearance.migrate() && self.board_color == crate::board::BoardColor::Black {
            self.board_color = crate::board::BoardColor::Theme;
        }
        self.keyboard.ensure_animations();
        self
    }

    /// The Claude Code rules in force: the ones of a hook that is not in use are off.
    pub fn hook_rules(&self) -> ClaudeSettings {
        let mut rules = self.claude.clone();
        rules.enabled &= self.hook.is_none_or(|h| h == HookKind::Claude);
        rules.status_enabled &= self.hook.is_none_or(|h| h == HookKind::Status);
        rules
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::path())
    }

    fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        // Write to a temp file and swap, so the file is never left half-written.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_parse_ignoring_case_and_spaces() {
        assert_eq!("working".parse(), Ok(ClaudeState::Working));
        assert_eq!(" Waiting ".parse(), Ok(ClaudeState::Waiting));
        assert_eq!("IDLE".parse(), Ok(ClaudeState::Idle));
        assert!("sleeping".parse::<ClaudeState>().is_err());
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
        assert!(!s.crash_reports, "only with consent");
        let on = AppSettings { crash_reports: true, ..s };
        let text = serde_json::to_string_pretty(&on).unwrap();
        assert!(text.contains("\"crash_reports\": true"), "read by the installer");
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
    fn old_files_get_the_new_accent_once() {
        use crate::theme::Accent;
        let accent = |json: &str| {
            let s: AppSettings = serde_json::from_str(json).unwrap();
            let s = s.settled();
            // Saved and opened again, the choice stays.
            let again: AppSettings =
                serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
            assert_eq!(again.settled().appearance, s.appearance);
            s.appearance.accent
        };
        assert_eq!(accent("{}"), Accent::Ink);
        assert_eq!(accent(r#"{"appearance":{"accent":"Orange"}}"#), Accent::Ink);
        assert_eq!(accent(r#"{"appearance":{"accent":"Blue"}}"#), Accent::Blue);
        let glass = r#"{"appearance":{"accent":"Blue","glass":true}}"#;
        assert_eq!(accent(glass), Accent::Ink);
        assert_eq!(accent(r#"{"appearance":{"accent":"Rose"}}"#), Accent::Rose);
        let chosen = r#"{"appearance":{"accent":"Orange","glass":true}}"#;
        assert_eq!(accent(chosen), Accent::Orange);
    }

    #[test]
    fn only_the_rules_of_the_hook_in_use_apply() {
        let mut s = AppSettings::default();
        s.claude.status_enabled = true;
        let on = |s: &AppSettings| (s.hook_rules().enabled, s.hook_rules().status_enabled);
        assert_eq!(on(&s), (true, true), "no hook chosen: nothing is blocked");
        s.hook = Some(HookKind::Claude);
        assert_eq!(on(&s), (true, false));
        s.hook = Some(HookKind::Status);
        assert_eq!(on(&s), (false, true));
        s.hook = Some(HookKind::Spotify);
        assert_eq!(on(&s), (false, false));
        assert!(s.claude.enabled, "the user's choices are kept");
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
