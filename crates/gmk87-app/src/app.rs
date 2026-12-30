//! Main window: floating panels over the stripes (sidebar, top toolbar, the drawn keyboard and the
//! page's panel, with its save buttons).
//! Each page lives in its own `*_page.rs` module.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Sense, Vec2};
use gmk87_proto::lighting::{Lighting, Rgb, LEDS};
use gmk87_proto::upload::Progress;
use gmk87_proto::{DeviceId, DeviceState, DeviceSummary, MAX_TOTAL_FRAMES};

use crate::claude::AppSettings;
use crate::extras_page::{ExtrasTab, KeyTest};
use crate::hooks;
use crate::hotkey::{Hotkeys, Registered};
use crate::i18n::t;
use crate::keyboard_settings::KeyboardSettings;
use crate::library::Library;
use crate::lights_page::LightsTab;
use crate::screens::{Layout, ScreenKind, Target};
use crate::screens_page::Draft;
use crate::sent::{layout_of, Screen, Sent};
use crate::status::{self, Usage};
use crate::statusline;
use crate::theme::Icon;
use crate::tray::Tray;
use crate::worker::{Conn, Event, Request, UploadJob, WorkerHandle};
use crate::{board, keycodes, theme, tr};

/// Estimate: ~0.38 s erasing + ~2.3 s of data per frame.
const UPLOAD_SECS_PER_FRAME: f32 = 2.7;

pub use crate::theme::{blue, green, orange, red};

/// Operation names; the worker must use the same strings.
pub const UPLOAD: &str = "Upload";
pub const CLOCK_WRITE: &str = "Keyboard clock";
pub const BACKUP: &str = "Backup";
pub const FLASH: &str = "Firmware flash";
/// Confirm the version under test, or go back to the other bank's version.
pub const CONFIRM: &str = "Confirm firmware";
pub const ROLL_BACK: &str = "Revert to the previous firmware";

/// Minimum wait between lighting sends while a control is dragged.
const KEYBOARD_INTERVAL: Duration = Duration::from_millis(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Lights,
    Keys,
    Macros,
    Profiles,
    Screens,
    Hooks,
    Extras,
    Help,
    Settings,
}

impl Page {
    const MAIN: [Self; 7] = [
        Self::Lights,
        Self::Keys,
        Self::Screens,
        Self::Macros,
        Self::Profiles,
        Self::Hooks,
        Self::Extras,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Lights => t("Lighting"),
            Self::Keys => t("Remapping"),
            Self::Macros => t("Macros"),
            Self::Profiles => t("Profiles"),
            Self::Screens => t("Screen"),
            Self::Hooks => t("Hooks"),
            Self::Extras => t("Extras"),
            Self::Help => t("Help"),
            Self::Settings => t("Settings"),
        }
    }

    const fn icon(self) -> Icon {
        match self {
            Self::Lights => Icon::Light,
            Self::Keys => Icon::Keys,
            Self::Macros => Icon::Macro,
            Self::Profiles => Icon::Profiles,
            Self::Screens => Icon::Screen,
            Self::Hooks => Icon::Hook,
            Self::Extras => Icon::Extras,
            Self::Help => Icon::Help,
            Self::Settings => Icon::Gear,
        }
    }

    /// Hidden without a recognized keyboard; Settings always opens (theme and about need none).
    pub const fn needs_keyboard(self) -> bool {
        !matches!(self, Self::Help | Self::Settings)
    }

    /// Pages without tabs show their name at the top of the panel.
    const fn has_tabs(self) -> bool {
        !matches!(self, Self::Macros | Self::Profiles | Self::Hooks | Self::Help)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenTab {
    List,
    Clocks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    /// The app itself: appearance, version, privacy.
    General,
    /// The keyboard: details, firmware, lights, back to factory.
    Updates,
    Changelog,
}

type Route = (Page, Option<ScreenTab>, Option<SettingsTab>);

/// For `--page`: menu names plus a few short aliases ("lights", "clocks", "firmware"...).
fn route(name: &str) -> Option<Route> {
    let name = name.trim().to_lowercase();
    Some(match name.as_str() {
        "lighting" | "lights" => (Page::Lights, None, None),
        "remapping" | "keys" => (Page::Keys, None, None),
        "macros" => (Page::Macros, None, None),
        "profiles" => (Page::Profiles, None, None),
        "screen" | "screens" => (Page::Screens, Some(ScreenTab::List), None),
        "clocks" => (Page::Screens, Some(ScreenTab::Clocks), None),
        "hooks" | "claude" | "claude code" => (Page::Hooks, None, None),
        "shortcuts" => (Page::Settings, None, Some(SettingsTab::General)),
        "extras" | "test" | "typing" | "minigames" => (Page::Extras, None, None),
        "updates" | "firmware" | "keyboard" | "device" => {
            (Page::Settings, None, Some(SettingsTab::Updates))
        }
        "changelog" => (Page::Settings, None, Some(SettingsTab::Changelog)),
        "app" | "theme" | "interface" | "general" | "about" => {
            (Page::Settings, None, Some(SettingsTab::General))
        }
        "settings" => (Page::Settings, None, None),
        "help" | "report a problem" | "problem" | "bug" => (Page::Help, None, None),
        _ => return None,
    })
}

/// With the margin around the panel.
const SIDEBAR_WIDTH: f32 = 240.0;
const SIDEBAR_FOLDED: f32 = 76.0;
/// Below this window width the sidebar collapses on its own.
const NARROW_WINDOW: f32 = 1000.0;
const TITLE_HEIGHT: f32 = 46.0;
/// The band with the page's name, only in windows at least this tall.
const HEADER_HEIGHT: f32 = 104.0;
const HEADER_WINDOW: f32 = 760.0;
/// Below this title bar width the key groups go in the editor instead of the toolbar.
const GROUPS_WIDTH: f32 = 900.0;
/// Width of the border strip used for resizing.
const RESIZE_EDGE: f32 = 5.0;
const TOAST_TIME: Duration = Duration::from_secs(6);

pub struct Busy {
    pub what: String,
    started: Instant,
    progress: Option<Progress>,
}

pub struct Message {
    pub ok: bool,
    pub text: String,
}

pub struct Startup {
    pub worker: WorkerHandle,
    pub settings: AppSettings,
    pub preload: [Option<PathBuf>; 2],
    pub tray: Option<Tray>,
    /// Becomes `true` when the user picks "Quit" in the tray.
    pub quit: Arc<AtomicBool>,
    /// This process receives the hooks (it owns the pipe).
    pub owns_pipe: bool,
    pub background: bool,
    pub hotkeys: Result<Hotkeys, String>,
    pub page: Option<String>,
}

pub struct GmkApp {
    pub worker: WorkerHandle,
    pub settings: AppSettings,
    tray: Option<Tray>,
    quit: Arc<AtomicBool>,
    pub owns_pipe: bool,
    /// Frames in which the window still has to be hidden (eframe shows it after the 1st frame).
    hide_frames: u8,
    pub page: Page,
    pub screen_tab: ScreenTab,
    pub settings_tab: SettingsTab,
    pub extras_tab: ExtrasTab,
    pub lights_tab: LightsTab,
    /// The key groups to paint are in the top toolbar (it is wide enough).
    pub groups_on_top: bool,
    /// The effect list (Lighting > Add effect) is open.
    pub adding_animation: bool,
    /// Sidebar opened by hand while the window is narrow (it collapses on its own then).
    sidebar_peek: bool,
    pub key_test: KeyTest,
    pub typing: Option<crate::typing::Test>,
    pub arcade: crate::games_page::Arcade,
    /// Lights sent in place of the user's own (key test).
    pub keyboard_override: Option<KeyboardSettings>,
    edge: Option<(egui::viewport::ResizeDirection, egui::CursorIcon)>,
    pub report_text: String,
    /// Left by a crash, waiting for the user to send or delete it.
    pub crash_report: Option<String>,
    splash: Option<crate::splash::Splash>,
    /// "Profiles" page: name of the new one, which one is being renamed and the last notice.
    pub profile_editor: Option<crate::profiles_page::ProfileEditor>,
    /// Language the default profile names are written in.
    named_in: Option<crate::i18n::Language>,
    pub profile_note: Option<Message>,
    /// Last version check and the previous frame's page (to act when entering one).
    pub updates_checked: Option<chrono::DateTime<chrono::Local>>,
    last_page: Option<(Page, SettingsTab)>,
    /// Going back to factory, waiting for confirmation.
    pub reset_confirm: Option<crate::factory_reset::Way>,
    /// The factory firmware starts when the keyboard is turned off and on.
    pub factory_replug: bool,
    /// "I understand" ticked in the factory settings dialog.
    pub reset_ack: bool,
    /// The overall brightness is still being dragged.
    pub global_light_unsaved: bool,
    pub changelog: crate::changelog::View,
    scene: Scene,
    pub claude_status: Option<String>,
    pub hooks_status: Result<hooks::Status, String>,
    pub statusline_status: Result<statusline::Status, String>,
    pub hotkeys: Result<Hotkeys, String>,
    pub registered: Registered,
    pub usage: Option<Usage>,
    pub usage_texture: Option<egui::TextureHandle>,
    pub status_message: Option<String>,
    pub conn: Conn,
    state: Option<DeviceState>,
    pub layout: Layout,
    current: Option<Target>,
    /// The keyboard's screens were uploaded by this app (a copy of them exists).
    pub recorded: bool,
    pub busy: Option<Busy>,
    pub message: Option<Message>,
    pub editor: Option<crate::editor::Editor>,
    /// Screens just added, by `Draft::id`: the editor opens for each, one at a time.
    pub edit_next: std::collections::VecDeque<u64>,
    message_since: Option<Instant>,
    pub drafts: Vec<Draft>,
    pub next_draft_id: u64,
    /// The user has already touched the list (do not replace it with the keyboard's).
    pub edited: bool,
    pub library_rect: Option<egui::Rect>,
    pub auto_reduce: bool,
    confirm_upload: bool,
    pub library: Library,
    pub clock: Instant,
    pub paint: Rgb,
    /// Picked color with its HSV, so the hue is not lost when it turns gray or black.
    pub light_hsv: Option<(Rgb, [f32; 3])>,
    pub remap_target: Option<u16>,
    /// Color of the wave's gradient being edited, and the layer being dragged to a new place.
    pub gradient_stop: usize,
    pub layer_drag: Option<usize>,
    /// Hook whose settings are open (Hooks page), and the last one shown (it slides away).
    pub hook_open: Option<crate::hooks_page::HookKind>,
    pub hook_shown: crate::hooks_page::HookKind,
    pub hook_demos: Option<crate::hooks_page::HookDemos>,
    pub spotify: std::sync::Arc<crate::nowplaying::Shared>,
    pub app_update: std::sync::Arc<crate::app_update::Shared>,
    pub update_notes_open: bool,
    /// Distance from the top of the dragged layer row to where it was grabbed.
    pub layer_grab: f32,
    /// Where each layer row is drawn (it eases into place after a reorder).
    pub layer_y: Vec<f32>,
    /// The hook is swallowing keys while the page waits for the key to be pressed.
    pub remap_swallow: bool,
    pub key: Option<u8>,
    pub layer: u8,
    pub keys_macros: bool,
    pub keymap: Option<Vec<Vec<u16>>>,
    pub keyboard_error: Option<String>,
    /// No answer over 2.4G for a while; the worker keeps trying.
    pub keyboard_away: bool,
    /// Lights or keys changed and have not yet been sent to the keyboard.
    pub keyboard_dirty: bool,
    keyboard_sent: Instant,
    /// Lights and keys as last saved; `settings.keyboard` is the live edit shown on the keyboard.
    stored_keyboard: KeyboardSettings,
    /// Closing with unsaved changes: the question is open, or was already answered.
    close_confirm: bool,
    close_now: bool,
    /// "Select device" window open, the list received and whether it shows all devices.
    device_picker: bool,
    /// The window opened by "Try without a keyboard".
    pub demo: Option<std::process::Child>,
    pub devices: Option<Result<Vec<DeviceSummary>, String>>,
    all_devices: bool,
    pub clocks: crate::clocks_page::Gallery,
    pub live_clock: crate::clock_live::Shared,
    /// Copy of the factory clock's graphics (`None` = not looked up yet).
    pub face_original: Option<Result<gmk87_proto::system_image::SystemImage, String>>,
    pub face_note: Option<Message>,
    /// Clock write awaiting confirmation: the bytes and whether it reverts to the original.
    pub face_confirm: Option<(Vec<u8>, bool)>,
    /// Backups on disk (`None` = read again) and the last notice about them.
    pub backups: Option<Vec<crate::firmware_backup::Backup>>,
    pub backup_note: Option<Message>,
    /// The keyboard's VIA protocol and the macro buffer read; the text being edited for each macro.
    pub via_protocol: u16,
    pub macro_buffer: Option<Vec<u8>>,
    pub macro_drafts: Option<Vec<crate::keys_page::MacroDraft>>,
    /// Firmware banks (v8) and the firmware write waiting for confirmation (image and name).
    pub banks: Option<Result<gmk87_proto::project_store::Banks, String>>,
    pub flash_confirm: Option<(Vec<u8>, String)>,
    pub flash_typed: String,
    /// The write waiting for confirmation is the first one, from the factory firmware.
    pub flash_factory: bool,
    /// Install wizard: already asked to go back to the factory firmware; proceed without a backup.
    pub install_rolled: bool,
    pub install_skip_backup: bool,
    pub side_focus: bool,
    pub side_error: Option<String>,
    /// Battery in %, when the keyboard reports it; otherwise the card shows only charging.
    pub battery: Option<gmk87_proto::project_store::Battery>,
}

impl GmkApp {
    pub fn new(cc: &eframe::CreationContext<'_>, startup: Startup) -> Self {
        let Startup {
            worker,
            settings,
            preload,
            tray,
            quit,
            owns_pipe,
            background,
            hotkeys,
            page,
        } = startup;
        theme::apply(&cc.egui_ctx, settings.appearance);
        let spotify = crate::nowplaying::spawn(worker.sender(), settings.spotify);
        let live_clock =
            crate::clock_live::spawn(worker.sender(), settings.clock.running(), spotify.clone());
        worker.send(Request::GlobalLight(settings.global_light));
        let stored_keyboard = settings.keyboard.clone();
        let crash_report = settings.crash_reports.then(crate::crash::pending).flatten();
        let mut app = Self {
            worker,
            settings,
            tray,
            quit,
            owns_pipe,
            hide_frames: if background { 2 } else { 0 },
            page: Page::Lights,
            screen_tab: ScreenTab::List,
            settings_tab: SettingsTab::General,
            extras_tab: ExtrasTab::KeyTest,
            lights_tab: LightsTab::Animations,
            groups_on_top: false,
            adding_animation: false,
            sidebar_peek: false,
            key_test: KeyTest::default(),
            typing: None,
            arcade: crate::games_page::Arcade::default(),
            keyboard_override: None,
            edge: None,
            report_text: String::new(),
            crash_report,
            splash: (!background).then(Default::default),
            profile_editor: None,
            named_in: None,
            profile_note: None,
            updates_checked: None,
            last_page: None,
            reset_confirm: None,
            factory_replug: false,
            reset_ack: false,
            global_light_unsaved: false,
            changelog: Default::default(),
            scene: Scene::default(),
            claude_status: None,
            hooks_status: Err(String::new()),
            statusline_status: Err(String::new()),
            hotkeys,
            registered: Vec::new(),
            usage: None,
            usage_texture: None,
            status_message: None,
            conn: Conn::Unknown,
            state: None,
            layout: Layout::default(),
            current: None,
            recorded: false,
            busy: None,
            message: None,
            editor: None,
            edit_next: Default::default(),
            message_since: None,
            drafts: Vec::new(),
            next_draft_id: 0,
            edited: false,
            library_rect: None,
            auto_reduce: true,
            confirm_upload: false,
            library: Library::open(),
            clock: Instant::now(),
            paint: [0, 255, 255],
            light_hsv: None,
            key: None,
            layer: 0,
            keys_macros: false,
            remap_target: None,
            gradient_stop: 0,
            layer_drag: None,
            hook_open: None,
            hook_shown: crate::hooks_page::HookKind::Claude,
            hook_demos: None,
            spotify,
            app_update: Default::default(),
            update_notes_open: false,
            layer_grab: 0.0,
            layer_y: Vec::new(),
            remap_swallow: false,
            keymap: None,
            keyboard_error: None,
            keyboard_away: false,
            keyboard_dirty: false,
            keyboard_sent: Instant::now(),
            stored_keyboard,
            close_confirm: false,
            close_now: false,
            device_picker: false,
            demo: None,
            devices: None,
            all_devices: false,
            clocks: Default::default(),
            live_clock,
            face_original: None,
            face_note: None,
            face_confirm: None,
            backups: None,
            backup_note: None,
            via_protocol: 9,
            macro_buffer: None,
            macro_drafts: None,
            banks: None,
            flash_confirm: None,
            flash_typed: String::new(),
            flash_factory: false,
            install_rolled: false,
            install_skip_backup: false,
            side_focus: false,
            side_error: None,
            battery: None,
        };
        if let Some((p, screen, settings)) = page.as_deref().and_then(route) {
            app.page = p;
            app.screen_tab = screen.unwrap_or(app.screen_tab);
            app.settings_tab = settings.unwrap_or(app.settings_tab);
        }
        let name = page.as_deref().map(|n| n.trim().to_lowercase());
        app.extras_tab = match name.as_deref() {
            Some("typing") => ExtrasTab::Typing,
            Some("minigames") => ExtrasTab::Games,
            _ => app.extras_tab,
        };
        for path in preload.into_iter().flatten() {
            app.add_file(path, &cc.egui_ctx);
        }
        app.register_shortcuts();
        app.refresh_hooks_status();
        if !crate::demo::simulated() || std::env::var_os("GMK87_RELEASES_URL").is_some() {
            app.check_app_update(&cc.egui_ctx, false);
        }
        app
    }

    /// Unless `force`, only when the last automatic check is over a day old.
    pub fn check_app_update(&mut self, ctx: &egui::Context, force: bool) {
        let now = chrono::Utc::now().timestamp();
        if !self.settings.check_app_updates
            || !(force || crate::app_update::due(self.settings.last_app_check, now))
        {
            return;
        }
        self.settings.last_app_check = Some(now);
        self.save_settings();
        self.app_update.start(ctx);
    }

    pub fn app_update_offer(&self) -> Option<crate::app_update::Release> {
        if !self.settings.check_app_updates {
            return None;
        }
        let found = self.settings.pending_app_release.as_ref()?;
        let dismissed = self.settings.dismissed_app_version.as_deref();
        let current = crate::app_update::current();
        crate::app_update::worth_showing(found, &current, dismissed).then(|| found.clone())
    }

    /// Keeps what the check found: the next one may only run tomorrow.
    fn keep_app_release(&mut self) {
        use crate::app_update::State;
        let found = match self.app_update.state() {
            State::Available(release) => Some(release),
            State::UpToDate => None,
            _ => return,
        };
        if self.settings.pending_app_release != found {
            self.settings.pending_app_release = found;
            self.save_settings();
        }
    }

    pub fn register_shortcuts(&mut self) {
        self.registered = match &self.hotkeys {
            Ok(h) => h.set(&self.settings.shortcuts),
            Err(_) => Vec::new(),
        };
        for e in self.registered.iter().filter_map(|r| r.as_ref().err()) {
            tracing::warn!(error = %e, "shortcut not registered");
        }
    }

    /// Unsaved lights and keys stay out of the file. Returns whether it was written.
    pub fn save_settings(&mut self) -> bool {
        let result = if self.unsaved_changes() {
            let stored = self.stored_keyboard.clone();
            let live = std::mem::replace(&mut self.settings.keyboard, stored);
            let result = self.settings.save();
            self.settings.keyboard = live;
            result
        } else {
            self.settings.save()
        };
        let ok = result.is_ok();
        if let Err(e) = result {
            self.message = Some(Message {
                ok: false,
                text: tr!("Could not save the settings: {error}", error = e),
            });
        }
        self.worker
            .send(Request::ClaudeSettings(self.settings.hook_rules()));
        ok
    }

    pub fn unsaved_changes(&self) -> bool {
        !self.settings.keyboard.same_setup(&self.stored_keyboard)
    }

    /// Changes that are not the user's own (read from the keyboard, defaults) are not "unsaved".
    pub fn adopt_keyboard(&mut self, change: impl FnOnce(&mut KeyboardSettings)) {
        let clean = !self.unsaved_changes();
        change(&mut self.settings.keyboard);
        if clean {
            self.stored_keyboard = self.settings.keyboard.clone();
        }
    }

    /// Saves lights and keys: settings file, profile in use and the keyboard's own memory (v8).
    pub fn commit_keyboard(&mut self, may_create_profile: bool) -> bool {
        self.stored_keyboard = self.settings.keyboard.clone();
        self.settings.sync_profile(may_create_profile);
        self.keyboard_dirty = true;
        self.save_settings()
    }

    fn discard_keyboard(&mut self) {
        self.settings.keyboard = self.stored_keyboard.clone();
        self.remap_target = None;
        self.keyboard_dirty = true;
    }

    pub fn note_saved(&mut self) {
        self.message = Some(Message {
            ok: true,
            text: t("Changes saved.").into(),
        });
    }

    pub fn keyboard_ready(&self) -> bool {
        matches!(
            self.conn,
            Conn::Connected | Conn::Simulated | Conn::Project { .. }
        )
    }

    pub fn side_live(&self) -> bool {
        matches!(
            self.conn,
            Conn::Connected | Conn::Simulated | Conn::Project { side: true, .. }
        )
    }

    fn online(&self) -> bool {
        matches!(self.conn, Conn::Connected | Conn::Simulated)
    }

    pub fn can_show(&self) -> bool {
        (self.online() || matches!(self.conn, Conn::Project { .. })) && self.busy.is_none()
    }

    pub fn current_target(&self) -> Option<Target> {
        self.current
    }

    pub fn can_upload(&self) -> bool {
        (self.online() || matches!(self.conn, Conn::Project { upload: true, .. }))
            && self.busy.is_none()
    }

    /// Frame upload, clock write or backup: cannot be interrupted.
    fn uploading(&self) -> bool {
        self.busy
            .as_ref()
            .is_some_and(|b| [UPLOAD, CLOCK_WRITE, BACKUP, FLASH].contains(&b.what.as_str()))
    }

    pub fn can_write_clock(&self) -> bool {
        matches!(self.conn, Conn::Project { system: true, .. }) && self.busy.is_none()
    }

    /// Can the time be set: factory firmware on the cable, or project firmware v8.
    pub fn can_sync_time(&self) -> bool {
        let v8 = matches!(self.conn, Conn::Project { features2, .. } if features2.time());
        (self.online() || v8) && self.busy.is_none()
    }

    fn on_layout(&mut self, layout: Layout, current: Option<Target>) {
        self.current = current;
        if layout == self.layout {
            return;
        }
        let dir = crate::sent::dir(self.conn == Conn::Simulated);
        self.recorded = Sent::layout(&dir).is_some_and(|l| l == layout);
        self.layout = layout;
        if !self.recorded || self.edited {
            return;
        }
        if let Some(sent) = Sent::load(&dir) {
            self.drafts = sent
                .screens
                .into_iter()
                .map(|s| {
                    self.next_draft_id += 1;
                    Draft::from_screen(self.next_draft_id, s)
                })
                .collect();
        }
    }

    fn poll_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.worker.events.try_recv() {
            match event {
                Event::Conn(conn) => {
                    if !matches!(conn, Conn::Connected | Conn::Simulated) {
                        self.state = None;
                        self.current = None;
                    }
                    if !matches!(conn, Conn::Project { .. }) {
                        self.keymap = None;
                    }
                    if conn != self.conn {
                        // A different firmware may have booted: the banks are read again.
                        self.banks = None;
                    }
                    if conn == Conn::Connected {
                        self.factory_replug = false;
                    }
                    self.conn = conn;
                }
                Event::State(state) => {
                    if !self.settings.keyboard.side.set {
                        let side = gmk87_proto::lighting::SideLight::from_config(&state.config);
                        self.adopt_keyboard(|k| k.side.set_light(&side));
                    }
                    if !self.settings.keyboard.lights_set {
                        let lights = Lighting::from_config(&state.config);
                        self.settings.keyboard.set_lighting(&lights);
                    }
                    self.state = Some(state);
                }
                Event::Lights(lights) if !self.settings.keyboard.lights_set => {
                    self.settings.keyboard.set_lighting(&lights);
                }
                Event::Lights(_) => {}
                Event::Keys {
                    layers,
                    protocol,
                    macros,
                } => {
                    self.keymap = Some(layers);
                    self.via_protocol = protocol;
                    self.set_macros(macros);
                }
                Event::MacrosWritten(macros) => {
                    self.set_macros(macros);
                    self.keyboard_error = None;
                    self.note_saved();
                }
                Event::Battery(b) => self.battery = b,
                Event::NotSavedOnKeyboard(e) => {
                    self.message = Some(Message {
                        ok: false,
                        text: tr!("Not saved in the keyboard's memory: {error}", error = e),
                    });
                }
                Event::Banks(result) => self.banks = Some(result),
                Event::Keyboard(result) => {
                    self.keyboard_away = false;
                    self.keyboard_error = result.err();
                }
                Event::KeyboardAway => self.keyboard_away = true,
                Event::Side(result) => self.side_error = result.err(),
                Event::SideLight(side) if !self.settings.keyboard.side.set => {
                    self.adopt_keyboard(|k| k.side.set_light(&side));
                }
                Event::SideLight(_) => {}
                Event::BackupDone(result) => {
                    self.backups = None;
                    self.face_original = None;
                    self.backup_note = Some(match result {
                        Ok(dir) => Message {
                            ok: true,
                            text: tr!("Backup made and verified in {folder}.", folder = dir.display()),
                        },
                        Err(e) => Message {
                            ok: false,
                            text: tr!("The backup was not made: {error}", error = e),
                        },
                    });
                }
                Event::Devices(list) => self.devices = Some(list),
                Event::Game(screen) => self.arcade.screen = Some(screen),
                Event::Config(config) => {
                    if let Some(state) = &mut self.state {
                        state.config = config;
                    }
                }
                Event::Layout(layout, current) => self.on_layout(layout, current),
                Event::Started(what) => {
                    self.busy = Some(Busy {
                        what,
                        started: Instant::now(),
                        progress: None,
                    });
                }
                Event::Progress(p) => {
                    if let Some(busy) = &mut self.busy {
                        busy.progress = Some(p);
                    }
                }
                Event::Finished { what, elapsed } => {
                    self.busy = None;
                    if what == ROLL_BACK {
                        self.install_rolled = true;
                    }
                    if what != "Reading" {
                        self.message = Some(Message {
                            ok: true,
                            text: tr!(
                                "{what}: done in {time}",
                                what = crate::i18n::t_dyn(&what),
                                time = format_duration(elapsed)
                            ),
                        });
                    }
                }
                Event::FactoryReset(way) => {
                    use crate::factory_reset::Way;
                    self.busy = None;
                    self.banks = None;
                    self.factory_replug = way == Way::RollBack;
                    self.reset_keyboard();
                    let text = match way {
                        Way::RollBack => t("Settings erased. Turn the keyboard off and on to finish."),
                        _ => t("The keyboard is back to factory."),
                    };
                    self.message = Some(Message {
                        ok: true,
                        text: text.into(),
                    });
                }
                Event::Failed(text) => {
                    self.busy = None;
                    self.message = Some(Message { ok: false, text });
                }
                Event::Claude(text) => self.claude_status = Some(text),
                Event::Status(text) => self.status_message = Some(text),
                Event::Usage(usage) => {
                    let img = status::render(&usage, chrono::Local::now());
                    self.usage_texture = Some(texture(ctx, "status", &img));
                    self.usage = Some(usage);
                }
            }
        }
    }

    fn start_upload(&mut self) {
        let screens: Vec<Screen> = self.drafts.iter().filter_map(Draft::to_screen).collect();
        if screens.is_empty() || screens.len() != self.drafts.len() {
            return;
        }
        tracing::info!(layout = ?layout_of(&screens), "upload requested");
        self.message = None;
        // From here on, the list is the keyboard's.
        self.edited = false;
        self.worker.send(Request::Upload(Box::new(UploadJob {
            screens,
            show: Target::Screen(0),
        })));
    }

    // ---- window parts ----

    pub fn connection(&self) -> (Color32, &'static str, String) {
        match &self.conn {
            Conn::Unknown => (theme::muted(), t("Searching…"), String::new()),
            Conn::Connected => (
                green(),
                t("USB cable"),
                t("Factory firmware. Per-key color and key remapping need the project firmware.")
                    .into(),
            ),
            Conn::Simulated => (
                blue(),
                t("Simulated"),
                t("Nothing is sent to a real keyboard.").into(),
            ),
            Conn::Receiver => (
                orange(),
                t("Keyboard asleep?"),
                t("The 2.4 GHz receiver is plugged in. Press a key to wake the keyboard, or use the cable.")
                .into(),
            ),
            Conn::Project { wireless, .. } => (
                green(),
                if *wireless {
                    t("Wireless, 2.4 GHz")
                } else {
                    t("USB cable")
                },
                t("Running the project firmware.").into(),
            ),
            Conn::Bluetooth => (
                blue(),
                t("Bluetooth"),
                t("The keyboard works over Bluetooth, but the app can't configure it that way. Use the USB cable or the 2.4 GHz receiver.")
                .into(),
            ),
            Conn::Unsupported => (
                orange(),
                t("Use the USB cable"),
                t("Interface not found.").into(),
            ),
            Conn::NotFound => (red(), t("Keyboard not found"), String::new()),
            Conn::Error(e) => (red(), t("Search error"), e.clone()),
        }
    }

    fn update_available(&self) -> bool {
        self.firmware_update_available() || self.app_update_offer().is_some()
    }

    fn firmware_update_available(&self) -> bool {
        let latest = &crate::firmware_versions::HISTORY[0];
        match self.conn {
            Conn::Connected => true,
            Conn::Project { .. } => !self.is_running(latest),
            _ => false,
        }
    }

    /// On entering a page: the updates tab checks the versions; Settings reads the devices.
    fn entered(&mut self, ctx: &egui::Context) {
        let now = (self.page, self.settings_tab);
        if self.last_page == Some(now) {
            return;
        }
        self.last_page = Some(now);
        match now {
            (Page::Settings, SettingsTab::Updates) => {
                self.check_updates();
                self.worker.send(Request::ListDevices);
            }
            (Page::Settings, SettingsTab::General) => self.check_app_update(ctx, false),
            _ => {}
        }
    }

    pub fn go_screens(&mut self) {
        self.page = Page::Screens;
        self.screen_tab = ScreenTab::List;
    }

    /// With no recognized keyboard, only the device, the settings and the help show.
    fn sidebar(&mut self, ui: &mut egui::Ui, fold: f32) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let pill = ui.painter().add(egui::Shape::Noop);
        self.scene.nav = None;
        self.logo(ui, fold);
        ui.add_space(12.0);
        let ready = self.keyboard_ready();
        if ready {
            nav_section(ui, t("Profile"), fold);
            self.profile_block(ui, fold);
            ui.add_space(12.0);
        }
        nav_section(ui, t("Device"), fold);
        self.device_block(ui, fold);
        if ready {
            for page in Page::MAIN {
                self.nav_page(ui, page, 14.0, fold);
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            self.nav_page(ui, Page::Help, 0.0, fold);
            let badge = self.update_available();
            let item = self.nav_page(ui, Page::Settings, 0.0, fold);
            if badge {
                let open = egui::pos2(item.right() - 16.0, item.center().y);
                let folded = egui::pos2(item.left() + 29.0, item.top() + 10.0);
                theme::news_dot(ui.painter(), open.lerp(folded, fold));
            }
        });
        if let Some(r) = self.scene.nav {
            let id = egui::Id::unique("nav_pill");
            let y = theme::glide(ui.ctx(), id.with("y"), r.top(), 16.0);
            let x = theme::glide(ui.ctx(), id.with("x"), r.left(), 16.0);
            let end = egui::pos2(r.right(), y + r.height());
            let rect = egui::Rect::from_min_max(egui::pos2(x, y), end);
            self.scene.pill = Some(rect);
            ui.painter()
                .set(pill, egui::Shape::rect_filled(rect, 10.0, theme::accent()));
        }
    }

    fn nav_page(&mut self, ui: &mut egui::Ui, page: Page, indent: f32, fold: f32) -> egui::Rect {
        let selected = self.page == page;
        let item = theme::nav_item(
            ui,
            selected,
            page.icon(),
            page.label(),
            indent,
            fold,
            self.scene.pill,
        );
        if item.clicked() {
            self.page = page;
        }
        if selected {
            self.scene.nav = Some(item.rect.with_min_x(item.rect.left() + indent * (1.0 - fold)));
        }
        item.rect
    }

    /// The name and the button that folds the sidebar; the rest of the row drags the window.
    fn logo(&mut self, ui: &mut egui::Ui, fold: f32) {
        let size = Vec2::new(ui.available_width(), 34.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        self.drag_window(ui, rect, "logo_drag");
        let ink = (1.0 - fold * 2.0).clamp(0.0, 1.0);
        let text = RichText::new("BetterGMK87")
            .font(theme::legend(20.0))
            .color(theme::text().gamma_multiply(ink));
        if ink > 0.0 {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.with_min_x(rect.left() + 10.0))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            child.add(egui::Label::new(text).selectable(false).extend());
        }
        let open = rect.right() - 15.0;
        let x = open + (rect.center().x - open) * fold;
        self.menu_button(ui, egui::pos2(x, rect.center().y));
    }

    fn drag_window(&self, ui: &egui::Ui, rect: egui::Rect, id: &str) {
        let ctx = ui.ctx();
        let drag = ui.interact(rect, egui::Id::unique(id), Sense::click_and_drag());
        if drag.double_clicked() {
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) && self.edge.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }

    /// Connection and battery on the left, the page's tabs in the center, window buttons.
    fn title_bar(&mut self, ui: &mut egui::Ui, locked: bool) {
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        self.drag_window(ui, rect, "window_drag");

        let p = ui.painter();
        let size = if maximized {
            Icon::Restore
        } else {
            Icon::Maximize
        };
        let buttons = [
            (Icon::Close, t("Close")),
            (size, t("Maximize")),
            (Icon::Minimize, t("Minimize")),
        ];
        let width = 46.0;
        let ink = theme::text();
        for (i, (kind, label)) in buttons.into_iter().enumerate() {
            let right = rect.right() - width * i as f32;
            let r = egui::Rect::from_min_max(
                egui::pos2(right - width, rect.top()),
                egui::pos2(right, rect.top() + 32.0),
            );
            let response = ui.interact(r, egui::Id::unique(("window", i)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            let (fill, color) = match (response.hovered(), kind == Icon::Close) {
                (true, true) => (Color32::from_rgb(196, 43, 28), Color32::WHITE),
                (true, false) => (theme::raised(), ink),
                _ => (Color32::TRANSPARENT, ink),
            };
            p.rect_filled(r, 0.0, fill);
            let mark = egui::Rect::from_center_size(r.center(), Vec2::splat(10.0));
            theme::icon(p, mark, kind, color);
            if response.clicked() {
                ctx.send_viewport_cmd(match kind {
                    Icon::Close => egui::ViewportCommand::Close,
                    Icon::Minimize => egui::ViewportCommand::Minimized(true),
                    _ => egui::ViewportCommand::Maximized(!maximized),
                });
            }
        }
        let left = self.status_pill(ui, egui::pos2(rect.left() + 10.0, rect.center().y));
        if locked || !self.page.has_tabs() {
            return;
        }
        self.groups_on_top = self.painting() && rect.width() >= GROUPS_WIDTH;
        // Centered with the width of the previous frame.
        let id = egui::Id::unique("toolbar_width");
        let before: f32 = ctx.data(|d| d.get_temp(id)).unwrap_or(0.0);
        let right = rect.right() - 3.0 * width - 10.0;
        let x = (rect.center().x - before / 2.0)
            .min(right - before)
            .max(left + 10.0);
        let area = egui::Rect::from_min_max(
            egui::pos2(x, rect.top() + 7.0),
            egui::pos2(right.max(x + 1.0), rect.bottom()),
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(area)
                .layout(egui::Layout::left_to_right(egui::Align::Min)),
        );
        theme::toolbar(&mut child, |ui| self.page_tabs(ui));
        let now = child.min_rect().width();
        if (now - before).abs() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(id, now));
            ctx.request_repaint();
        }
    }

    /// How the keyboard is connected, and its battery. Returns where it ends.
    fn status_pill(&self, ui: &mut egui::Ui, at: egui::Pos2) -> f32 {
        let (color, text, hint) = self.connection();
        let link = self.link();
        // v9 reports charging; before that, on the cable, assume it is charging.
        let charging = match self.battery {
            Some(b) => b.charge == gmk87_proto::project_store::Charge::Charging,
            None => link == Some(Icon::Usb),
        };
        let p = ui.painter();
        let back = p.add(egui::Shape::Noop);
        let mut tip = vec![text.to_string()];
        let right = match link {
            Some(icon) => {
                // Orange: receiver not answering.
                let c = at + Vec2::new(18.0, 0.0);
                theme::icon(p, egui::Rect::from_center_size(c, Vec2::splat(14.0)), icon, color);
                let percent = self.battery.map(|b| b.percent);
                let (note, right) = battery(p, at + Vec2::new(33.0, 0.0), percent, charging);
                tip.push(note);
                right
            }
            None => {
                theme::dot(p, at + Vec2::new(15.0, 0.0), color);
                p.text(
                    at + Vec2::new(25.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    text,
                    egui::FontId::proportional(12.5),
                    theme::text(),
                )
                .right()
            }
        } + 13.0;
        let rect = egui::Rect::from_min_max(
            egui::pos2(at.x, at.y - 15.0),
            egui::pos2(right, at.y + 15.0),
        );
        p.set(back, egui::Shape::rect_filled(rect, 15.0, theme::glass()));
        p.rect_stroke(
            rect,
            15.0,
            egui::Stroke::new(1.0, theme::line()),
            egui::StrokeKind::Inside,
        );
        if !hint.is_empty() {
            tip.push(hint);
        }
        ui.interact(rect, egui::Id::unique("status_pill"), Sense::hover())
            .on_hover_text(tip.join("\n"));
        right
    }

    /// In a narrow window it is collapsed unless opened by hand.
    fn sidebar_folded(&self, ctx: &egui::Context) -> bool {
        if ctx.content_rect().width() < NARROW_WINDOW {
            !self.sidebar_peek
        } else {
            self.settings.sidebar_collapsed
        }
    }

    fn menu_button(&mut self, ui: &mut egui::Ui, at: egui::Pos2) {
        let ctx = ui.ctx().clone();
        let r = egui::Rect::from_center_size(at, Vec2::splat(28.0));
        let response = ui.interact(r, egui::Id::unique("side_menu"), Sense::click());
        let p = ui.painter();
        if response.hovered() {
            p.rect_filled(r, 4.0, theme::raised());
        }
        let color = if response.hovered() {
            theme::text()
        } else {
            theme::muted()
        };
        let mark = egui::Rect::from_center_size(r.center(), Vec2::splat(14.0));
        theme::icon(p, mark, Icon::Menu, color);
        let folded = self.sidebar_folded(&ctx);
        let tip = if folded {
            t("Expand menu")
        } else {
            t("Collapse menu")
        };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
        if response
            .on_hover_text(tip)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            if ctx.content_rect().width() < NARROW_WINDOW {
                self.sidebar_peek = folded;
            } else {
                self.settings.sidebar_collapsed = !folded;
                self.save_settings();
            }
        }
    }

    /// Without the Windows frame, the app handles resizing itself.
    fn find_edge(&mut self, ctx: &egui::Context) {
        use egui::viewport::ResizeDirection as Dir;
        use egui::CursorIcon as Cur;
        self.edge = None;
        let (whole, pos) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.maximized.unwrap_or(false) || v.fullscreen.unwrap_or(false),
                i.pointer.latest_pos(),
            )
        });
        let Some(pos) = pos.filter(|_| !whole) else {
            return;
        };
        let r = ctx.content_rect();
        let near = |d: f32| d < RESIZE_EDGE;
        let (l, rt, t, b) = (
            near(pos.x - r.left()),
            near(r.right() - pos.x),
            near(pos.y - r.top()),
            near(r.bottom() - pos.y),
        );
        self.edge = Some(match (l, rt, t, b) {
            (true, _, true, _) => (Dir::NorthWest, Cur::ResizeNwSe),
            (_, true, true, _) => (Dir::NorthEast, Cur::ResizeNeSw),
            (true, _, _, true) => (Dir::SouthWest, Cur::ResizeNeSw),
            (_, true, _, true) => (Dir::SouthEast, Cur::ResizeNwSe),
            (true, ..) => (Dir::West, Cur::ResizeHorizontal),
            (_, true, ..) => (Dir::East, Cur::ResizeHorizontal),
            (_, _, true, _) => (Dir::North, Cur::ResizeVertical),
            (_, _, _, true) => (Dir::South, Cur::ResizeVertical),
            _ => return,
        });
    }

    fn resize_window(&self, ctx: &egui::Context) {
        if let Some((dir, cursor)) = self.edge {
            ctx.set_cursor_icon(cursor);
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    }

    fn link(&self) -> Option<Icon> {
        match self.conn {
            Conn::Connected
            | Conn::Project {
                wireless: false, ..
            } => Some(Icon::Usb),
            Conn::Project { wireless: true, .. } | Conn::Receiver => Some(Icon::Radio),
            Conn::Bluetooth => Some(Icon::Bluetooth),
            _ => None,
        }
    }

    /// The profile in use; a click lists the others.
    fn profile_block(&mut self, ui: &mut egui::Ui, fold: f32) {
        let name = self
            .settings
            .profile
            .clone()
            .unwrap_or_else(|| t("New profile").to_string());
        let icon = self
            .settings
            .profiles
            .iter()
            .find(|p| p.name == name)
            .map_or_else(Default::default, |p| p.icon);
        let response = nav_block(ui, &name, fold, |p, at, ink| {
            let rect = egui::Rect::from_center_size(at, Vec2::splat(18.0));
            crate::profile_icons::paint(p, rect, icon, ink);
        });
        self.profile_menu(&response);
        response.on_hover_text(if self.settings.profile.is_some() {
            t("Click to switch profiles.")
        } else {
            t("New (created when you save)")
        });
    }

    fn device_block(&mut self, ui: &mut egui::Ui, fold: f32) {
        let (color, text, hint) = self.connection();
        let name = match (&self.conn, self.settings.device) {
            (Conn::Simulated, _) => t("Simulated GMK87").to_string(),
            (_, Some(d)) if self.keyboard_ready() => {
                format!("{:04X}:{:04X}", d.vendor_id, d.product_id)
            }
            (Conn::Bluetooth, _) => "Zuoya GMK87".to_string(),
            _ if self.keyboard_ready() => "Zuoya GMK87".to_string(),
            _ => t("No keyboard").to_string(),
        };
        let response = nav_block(ui, &name, fold, |p, at, ink| {
            theme::icon(p, egui::Rect::from_center_size(at, Vec2::splat(18.0)), Icon::Keys, ink);
            p.circle_filled(at + Vec2::new(9.0, -7.0), 3.0, color);
        });
        if self.busy.is_some() && !self.uploading() && fold < 0.5 {
            let at = egui::pos2(response.rect.right() - 36.0, response.rect.center().y);
            let spin = egui::Rect::from_center_size(at, Vec2::splat(14.0));
            ui.place(spin, egui::Spinner::new().size(12.0));
        }
        let mut tip = vec![text.to_string()];
        if !hint.is_empty() {
            tip.push(hint);
        }
        tip.push(t("Click to choose the device.").to_string());
        if response.on_hover_text(tip.join("\n")).clicked() {
            self.open_device_picker();
        }
    }

    pub fn open_device_picker(&mut self) {
        self.device_picker = true;
        self.devices = None;
        self.worker.send(Request::ListDevices);
    }

    pub fn use_device(&mut self, device: Option<DeviceId>) {
        self.settings.device = device.map(Into::into);
        self.save_settings();
        self.worker.send(Request::UseDevice(device));
        self.device_picker = false;
    }

    fn device_dialog(&mut self, ctx: &egui::Context) {
        if !self.device_picker {
            return;
        }
        let current: Option<DeviceId> = self.settings.device.map(Into::into);
        let mut choice: Option<Option<DeviceId>> = None;
        let mut refresh = false;
        let mut demo = false;
        let modal = theme::modal("device_picker").show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading(t("Select device"));
            ui.label(
                RichText::new(t(
                    "Use this when the keyboard is connected but the app does not recognize it on its own (another revision, another receiver). The app only talks to the device you pick.",
                ))
                .color(theme::muted()),
            );
            ui.add_space(8.0);
            let auto = theme::row().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.strong(t("Automatic"));
                        ui.label(
                            RichText::new(t("Looks for the GMK87 over the cable or the 2.4 GHz receiver."))
                                .small()
                                .color(theme::muted()),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if current.is_none() {
                            ui.label(RichText::new(t("in use")).color(theme::green()));
                            false
                        } else {
                            ui.button(t("Use")).clicked()
                        }
                    })
                    .inner
                })
                .inner
            });
            if auto.inner {
                choice = Some(None);
            }
            if self.conn != Conn::Simulated {
                ui.add_space(4.0);
                theme::row().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.strong(t("Simulated GMK87"));
                            ui.label(
                                RichText::new(t("Opens another window to explore the app; nothing is sent to a keyboard."))
                                    .small()
                                    .color(theme::muted()),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            demo = ui.button(t("Try")).clicked();
                        });
                    });
                });
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.all_devices, t("Show all HID devices"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    refresh = ui.button(t("Refresh list")).clicked();
                });
            });
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| match &self.devices {
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(t("Looking for devices…"));
                        });
                    }
                    Some(Err(e)) => {
                        ui.colored_label(red(), tr!("Could not list the devices: {error}", error = e));
                    }
                    Some(Ok(list)) => {
                        let shown: Vec<&DeviceSummary> = list
                            .iter()
                            .filter(|d| self.all_devices || d.is_candidate())
                            .collect();
                        if shown.is_empty() {
                            ui.label(
                                RichText::new(t(
                                    "No device that looks like the keyboard. Tick \"Show all\" to see the rest.",
                                ))
                                .color(theme::muted()),
                            );
                        }
                        for d in shown {
                            ui.add_space(4.0);
                            theme::row().show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.strong(&d.name);
                                        let mut tags = vec![format!(
                                            "{:04X}:{:04X} · rev. {:04X}",
                                            d.id.vendor_id, d.id.product_id, d.revision
                                        )];
                                        if d.config {
                                            tags.push(t("screen interface").into());
                                        }
                                        if d.via {
                                            tags.push("VIA".into());
                                        }
                                        ui.label(
                                            RichText::new(tags.join(" · "))
                                                .small()
                                                .color(theme::muted()),
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if current == Some(d.id) {
                                                ui.label(RichText::new(t("in use")).color(green()));
                                            } else if ui
                                                .add_enabled(
                                                    d.via || d.config,
                                                    egui::Button::new(t("Use")),
                                                )
                                                .on_disabled_hover_text(t(
                                                    "No interface the app knows how to use",
                                                ))
                                                .clicked()
                                            {
                                                choice = Some(Some(d.id));
                                            }
                                        },
                                    );
                                });
                            });
                        }
                    }
                });
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.button(t("Close")).clicked()
            })
            .inner
        });
        if refresh {
            self.devices = None;
            self.worker.send(Request::ListDevices);
        }
        if demo {
            self.open_demo();
            self.device_picker = false;
        } else if let Some(device) = choice {
            self.use_device(device);
        } else if modal.inner || modal.should_close() {
            self.device_picker = false;
        }
    }

    fn no_keyboard(&mut self, ui: &mut egui::Ui) {
        let (title, text) = match &self.conn {
            Conn::Unknown => (t("Looking for the keyboard…"), String::new()),
            Conn::Receiver => (
                t("Keyboard asleep?"),
                t("The 2.4 GHz receiver is plugged in, but the keyboard did not answer. Press a key to wake it, or plug in the USB cable.")
                .into(),
            ),
            Conn::Unsupported => (
                t("Keyboard not recognized"),
                t("A device is connected, but without the configuration interface. Use the USB cable or pick the right device from the list.")
                .into(),
            ),
            Conn::Error(e) => (t("Error while looking for devices"), e.clone()),
            Conn::Bluetooth => (
                t("Connected over Bluetooth"),
                t("The keyboard works over Bluetooth, but the app can only configure it through the USB cable or the 2.4 GHz receiver. Connect one of them to continue.")
                .into(),
            ),
            _ => (
                t("No keyboard found"),
                t("Connect the GMK87 with the USB cable or the 2.4 GHz receiver. If it is connected and still does not show up, pick the device from the list.")
                .into(),
            ),
        };
        ui.add_space(((ui.available_height() - 280.0) / 2.0).max(0.0));
        ui.vertical_centered(|ui| {
            ui.set_max_width(460.0);
            theme::card().show(ui, |ui| {
                ui.set_width(428.0);
                ui.vertical_centered(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                    ui.painter()
                        .circle_filled(rect.center(), 22.0, theme::raised());
                    theme::icon(ui.painter(), rect.shrink(11.0), Icon::Plug, theme::muted());
                    ui.add_space(6.0);
                    ui.label(RichText::new(title).font(theme::legend(19.0)));
                    if !text.is_empty() {
                        ui.label(RichText::new(text).color(theme::muted()));
                    }
                    if let Some(d) = self.settings.device {
                        ui.label(
                            RichText::new(tr!(
                                "Using the device you chose, {id}.",
                                id = format!("{:04X}:{:04X}", d.vendor_id, d.product_id)
                            ))
                            .small()
                            .color(theme::orange()),
                        );
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let width = if self.settings.device.is_some() {
                            360.0
                        } else {
                            180.0
                        };
                        ui.add_space((ui.available_width() - width).max(0.0) / 2.0);
                        if ui
                            .add(theme::primary(t("Select device")))
                            .clicked()
                        {
                            self.open_device_picker();
                        }
                        if self.settings.device.is_some()
                            && ui.button(t("Back to automatic")).clicked()
                        {
                            self.use_device(None);
                        }
                    });
                    if self.conn != Conn::Unknown {
                        ui.add_space(6.0);
                        let hint =
                            t("Opens another window to explore the app; nothing is sent to a keyboard.");
                        if ui
                            .button(t("Try without a keyboard"))
                            .on_hover_text(hint)
                            .clicked()
                        {
                            self.open_demo();
                        }
                    }
                });
            });
        });
    }

    /// The page's tabs, in the top toolbar.
    fn page_tabs(&mut self, ui: &mut egui::Ui) {
        let news = [
            (SettingsTab::General, self.app_update_offer().is_some()),
            (SettingsTab::Updates, self.firmware_update_available()),
        ]
        .map(|(tab, new)| new.then(|| (tab, t("Update available"))));
        match self.page {
            Page::Lights => {
                theme::tabs(
                    ui,
                    &mut self.lights_tab,
                    &[
                        (LightsTab::Animations, t("Animations")),
                        (LightsTab::Side, "LED"),
                    ],
                );
                if self.groups_on_top {
                    let (line, _) = ui.allocate_exact_size(Vec2::new(9.0, 26.0), Sense::hover());
                    let line = egui::Rect::from_center_size(line.center(), Vec2::new(1.0, 14.0));
                    ui.painter().rect_filled(line, 0.0, theme::line());
                    self.paint_groups(ui, |ui, text| {
                        theme::toolbar_button(ui, egui::Role::Button, false, text)
                    });
                }
            }
            Page::Keys => {
                // Keyboard, Fn layer and macros; on the macros tab the layer is picked in the card.
                let before = if self.keys_macros { 2 } else { self.layer };
                let mut tab = before;
                theme::tabs(
                    ui,
                    &mut tab,
                    &[(0, t("Keyboard")), (1, t("FN layer")), (2, t("Macros"))],
                );
                if tab != before {
                    self.keys_macros = tab == 2;
                    if tab < 2 {
                        self.layer = tab;
                    }
                    self.remap_target = None;
                }
            }
            Page::Screens => theme::tabs(
                ui,
                &mut self.screen_tab,
                &[
                    (ScreenTab::List, t("Screens")),
                    (ScreenTab::Clocks, t("Clocks")),
                ],
            ),
            Page::Settings => theme::tabs_with_news(
                ui,
                &mut self.settings_tab,
                &[
                    (SettingsTab::General, t("General")),
                    (SettingsTab::Updates, t("Updates")),
                    (SettingsTab::Changelog, t("Changelog")),
                ],
                &news,
            ),
            Page::Extras => theme::tabs(
                ui,
                &mut self.extras_tab,
                &[
                    (ExtrasTab::KeyTest, t("Keyboard test")),
                    (ExtrasTab::Typing, t("Typing test")),
                    (ExtrasTab::Games, t("Minigames")),
                ],
            ),
            Page::Hooks | Page::Macros | Page::Profiles | Page::Help => {}
        }
    }

    /// Top of the floating panel: the profile being edited, or the name of a page without tabs.
    fn panel_title(&self, ui: &mut egui::Ui) {
        let title = match self.page {
            Page::Lights | Page::Keys => match &self.settings.profile {
                Some(name) => name.as_str(),
                None => t("New profile"),
            },
            page if !page.has_tabs() && !self.scene.header => page.label(),
            _ => return,
        };
        ui.label(
            RichText::new(title.to_uppercase())
                .font(theme::legend(14.0))
                .extra_letter_spacing(0.6)
                .color(theme::nav_text()),
        );
        ui.add_space(4.0);
    }

    /// What the keyboard shows now, behind a menu button (Screens page).
    pub fn keyboard_menu(&mut self, ui: &mut egui::Ui) {
        let name = t("On the keyboard");
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name)
        });
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, 8.0, theme::hover());
        }
        theme::icon(ui.painter(), rect.shrink(7.0), theme::Icon::Menu, theme::text());
        let response = response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(name);
        if let Some(target) = self.current {
            ui.weak(tr!("Showing: {screen}", screen = self.layout.target_label(target)));
        }
        egui::Popup::menu(&response).show(|ui| {
            ui.set_min_width(220.0);
            self.keyboard_menu_items(ui);
        });
    }

    fn keyboard_menu_items(&mut self, ui: &mut egui::Ui) {
        let can_show = self.can_show();
        theme::eyebrow(ui, t("Show now"));
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            let screens = (0..self.layout.screens.len() as u8).map(Target::Screen);
            for target in std::iter::once(Target::Clock).chain(screens) {
                let text = self.layout.target_label(target);
                let button = egui::Button::selectable(self.current == Some(target), text);
                if ui.add_enabled(can_show, button).clicked() {
                    self.stop_live_clock();
                    self.worker.send(Request::Show(target));
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui
            .add_enabled(self.can_sync_time(), egui::Button::new(t("Sync time")))
            .on_hover_text(t("Writes the computer's time to the keyboard"))
            .on_disabled_hover_text(t(
                "Over the cable with the factory firmware, or with project firmware v8 (also wireless)",
            ))
            .clicked()
        {
            self.worker.send(Request::SyncTime);
            ui.close();
        }
        if ui
            .add_enabled(can_show, egui::Button::new(t("Read again")))
            .clicked()
        {
            self.worker.send(Request::Refresh);
            ui.close();
        }
    }

    fn screen_texture(&self) -> Option<&egui::TextureHandle> {
        let Some(Target::Screen(i)) = self.current else {
            return None;
        };
        if !self.recorded || self.edited {
            return None;
        }
        self.drafts
            .get(usize::from(i))?
            .texture(self.clock.elapsed().as_millis() as u64)
    }

    fn keyboard_view(&mut self, ui: &mut egui::Ui) {
        let room = ui.ctx().content_rect().height() * 0.37;
        let width = (ui.available_width() * 0.9)
            .min(980.0)
            .min(room / board::height_for(1.0));
        let keys = self.page == Page::Keys;
        let layer = self.layer;
        // Remapping shows plain keys: the effects get in the way of reading them.
        let lights = if keys {
            [Color32::BLACK; LEDS]
        } else {
            self.light_colors()
        };
        let pressed = self.key_test.held.clone();
        let held = |p: u8| pressed.contains(&p);
        // The drawing's color is chosen only in Settings > Keyboard.
        let touch = {
            let label = |p: u8| keycodes::short(self.key_code(if keys { layer } else { 0 }, p));
            let changed = |p: u8| keys && self.settings.keyboard.remap(layer, p).is_some();
            let view = board::View {
                lights: &lights,
                labels: &label,
                selected: self.key.filter(|_| keys),
                locked: keys,
                changed: &changed,
                held: &held,
                white: self.settings.board_color.is_white(),
                still: false,
                knob_turn: self.key_test.knob_angle,
                screen: self.screen_texture(),
                clock: chrono::Local::now().format("%H:%M").to_string(),
                side: (!keys).then(|| self.side_color()),
            };
            ui.vertical_centered(|ui| board::show(ui, width, &view))
                .inner
        };
        self.scene.board = touch.rect;
        if touch.screen {
            self.go_screens();
        } else if keys {
            self.keys_touch(&touch);
        } else {
            self.lights_touch(&touch);
        }
    }

    /// Shows lights and keys on the keyboard, without a message for every pixel dragged.
    fn drive_keyboard(&mut self, ctx: &egui::Context) {
        if !self.keyboard_dirty {
            return;
        }
        if self.keyboard_sent.elapsed() < KEYBOARD_INTERVAL {
            ctx.request_repaint_after(KEYBOARD_INTERVAL);
            return;
        }
        self.keyboard_dirty = false;
        self.keyboard_sent = Instant::now();
        let saved = self.keyboard_override.is_none() && !self.unsaved_changes();
        let settings = self.keyboard_override.as_ref();
        let settings = Box::new(settings.unwrap_or(&self.settings.keyboard).clone());
        self.worker.send(Request::Keyboard { settings, saved });
    }

    fn has_footer(&self) -> bool {
        match self.page {
            Page::Lights | Page::Keys | Page::Macros => true,
            Page::Screens => self.screen_tab == ScreenTab::List,
            _ => false,
        }
    }

    /// "Save changes" on the right of every page that edits what is on the keyboard.
    fn footer(&mut self, ui: &mut egui::Ui, total: usize) {
        ui.horizontal(|ui| {
            let layout = egui::Layout::right_to_left(egui::Align::Center);
            ui.with_layout(layout, |ui| match self.page {
                Page::Screens => {
                    self.send_button(ui, total);
                    if self.edited {
                        unsaved_note(ui);
                    }
                }
                Page::Macros => self.save_macros_buttons(ui),
                _ => {
                    let changed = self.unsaved_changes();
                    match save_buttons(ui, changed, changed) {
                        Some(true) => {
                            if self.commit_keyboard(true) {
                                self.note_saved();
                            }
                        }
                        Some(false) => self.discard_keyboard(),
                        None => {}
                    }
                }
            });
        });
    }

    /// The reason it may be unavailable goes in the tooltip.
    fn send_button(&mut self, ui: &mut egui::Ui, total: usize) {
        let over = total > MAX_TOTAL_FRAMES;
        let loading = self.drafts.iter().any(|d| d.slot.is_loading());
        let broken = self.drafts.iter().any(|d| d.slot.error().is_some());
        let ready = self.can_upload() && !over && !loading && !broken && !self.drafts.is_empty();
        let button = save_button();
        let project = matches!(self.conn, Conn::Project { upload: true, .. });
        let hint = if matches!(self.conn, Conn::Project { upload: false, .. }) {
            t("This version of the project firmware can only switch screens").to_string()
        } else if !project && !self.online() {
            t("Connect the keyboard with the USB cable").to_string()
        } else if self.drafts.is_empty() {
            t("Add at least one screen").to_string()
        } else if over {
            tr!(
                "The screens add up to {total} frames; the keyboard holds {max}. Remove screens or shorten the GIFs.",
                total = total,
                max = MAX_TOTAL_FRAMES
            )
        } else if broken {
            t("Replace or remove the screen with the error").to_string()
        } else if loading {
            t("Waiting for the images to load").to_string()
        } else {
            t("Erases the keyboard's screens and uploads the ones in this list").to_string()
        };
        if ui
            .add_enabled(ready, button)
            .on_hover_text(&hint)
            .on_disabled_hover_text(&hint)
            .clicked()
        {
            self.confirm_upload = true;
        }
    }

    fn progress_bar(&mut self, ui: &mut egui::Ui) {
        let Some(busy) = self.busy.as_ref().filter(|_| self.uploading()) else {
            return;
        };
        let action = match busy.what.as_str() {
            CLOCK_WRITE => t("Writing the clock"),
            BACKUP => t("Reading the chip"),
            FLASH => t("Flashing the firmware"),
            _ => t("Sending frames"),
        };
        let secs = busy.started.elapsed().as_secs_f32();
        let (fraction, text) = match busy.progress {
            None => (
                0.0,
                tr!(
                    "Erasing the keyboard memory… {secs} s (do not unplug the keyboard)",
                    secs = format!("{secs:.0}")
                ),
            ),
            Some(p) => {
                let f = p.fraction();
                let rest = if f > 0.01 {
                    tr!(
                        " · ~{secs} s left",
                        secs = format!("{:.0}", secs / f * (1.0 - f))
                    )
                } else {
                    String::new()
                };
                (
                    f,
                    tr!(
                        "{action}: {pct}%{rest} (do not unplug the keyboard)",
                        action = action,
                        pct = format!("{:.0}", f * 100.0),
                        rest = rest
                    ),
                )
            }
        };
        ui.add(egui::ProgressBar::new(fraction).text(text).animate(true));
    }

    /// Success notices disappear on their own.
    fn toast(&mut self, ctx: &egui::Context) {
        let Some(message) = &self.message else {
            self.message_since = None;
            return;
        };
        let since = *self.message_since.get_or_insert_with(Instant::now);
        if message.ok && since.elapsed() > TOAST_TIME {
            self.message = None;
            self.message_since = None;
            return;
        }
        let (ok, text) = (message.ok, message.text.clone());
        let mut close = false;
        // Above the footer, so it does not cover "Save changes".
        let bottom = if self.has_footer() { -76.0 } else { -24.0 };
        egui::Area::new(egui::Id::unique("notice"))
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-20.0, bottom))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                theme::card()
                    .fill(theme::popup())
                    .stroke(egui::Stroke::new(1.0, if ok { green() } else { red() }))
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.horizontal(|ui| {
                            ui.colored_label(if ok { green() } else { red() }, text);
                            close = ui.small_button("x").clicked();
                        });
                    });
            });
        if close {
            self.message = None;
            self.message_since = None;
        } else if ok {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, total: usize) {
        if !self.confirm_upload {
            return;
        }
        let simulated = self.conn == Conn::Simulated;
        let project = matches!(self.conn, Conn::Project { .. });
        let modal = theme::modal("confirm_upload").show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(t("Send to the keyboard?"));
            ui.add_space(6.0);
            ui.label(t(
                "Sending erases every image on the keyboard. The keyboard does not let them be read back, so they cannot be recovered from it.",
            ));
            ui.label(if project {
                tr!(
                    "{n} screen(s), {total} frames. Only the ones that changed are rewritten, about 1 s each (photos, around 10 s); do not turn the keyboard off meanwhile.",
                    n = self.drafts.len(),
                    total = total
                )
            } else {
                tr!(
                    "{n} screen(s), {total} frames. It takes about {secs} s; do not unplug the keyboard meanwhile.",
                    n = self.drafts.len(),
                    total = total,
                    secs = format!("{:.0}", total as f32 * UPLOAD_SECS_PER_FRAME)
                )
            });
            if simulated {
                ui.colored_label(blue(), t("Simulated mode: nothing is really written."));
            }
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Erase and send"))).clicked() {
                    choice = Some(true);
                }
                if ui.button(t("Cancel")).clicked() {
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
                self.confirm_upload = false;
                self.start_upload();
            }
            Some(false) => self.confirm_upload = false,
            None => {}
        }
    }

    /// If anything only works while the app is open, closing the window only hides it.
    fn needs_background(&self) -> bool {
        self.settings.claude.enabled
            || !self.settings.shortcuts.is_empty()
            || self
                .layout
                .screens
                .iter()
                .any(|s| s.kind == ScreenKind::Clock)
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if self.uploading() {
            // Closing mid-upload would leave the screen without images.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.message = Some(Message {
                ok: false,
                text: t("Wait for the upload to finish before closing.").into(),
            });
        } else if self.tray.is_some()
            && self.owns_pipe
            && self.needs_background()
            && !self.quit.load(Ordering::SeqCst)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            tracing::info!("window hidden; the app keeps running in the tray");
        } else if self.unsaved_changes() && !self.close_now {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_confirm = true;
        }
    }

    fn close_dialog(&mut self, ctx: &egui::Context) {
        if !self.close_confirm {
            return;
        }
        let modal = theme::modal("confirm_close").show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(t("Save the changes before closing?"));
            ui.add_space(6.0);
            ui.label(t("The lights or keys were changed and not saved."));
            ui.add_space(10.0);
            let mut answer = None;
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Save changes"))).clicked() {
                    answer = Some(true);
                }
                if ui.button(t("Discard")).clicked() {
                    answer = Some(false);
                }
                if ui.button(t("Cancel")).clicked() {
                    ui.close();
                }
            });
            answer
        });
        match modal.inner {
            // If the file could not be written, the window stays open with the error.
            Some(true) => self.close_now = self.commit_keyboard(true),
            Some(false) => {
                self.discard_keyboard();
                self.close_now = true;
            }
            None if modal.should_close() => {}
            None => return,
        }
        self.close_confirm = false;
        if self.close_now {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            // After "Quit" in the tray, closing the window goes back to only hiding it.
            self.quit.store(false, Ordering::SeqCst);
        }
    }
}

impl eframe::App for GmkApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::sync(&ctx, self.settings.appearance);
        crate::i18n::sync(&ctx, self.settings.language);
        if self.named_in != Some(self.settings.language) {
            self.named_in = Some(self.settings.language);
            self.translate_profile_names();
        }
        if let Some(tray) = &mut self.tray {
            tray.sync_language();
        }
        self.poll_events(&ctx);
        self.keep_app_release();
        self.handle_drops(&ctx);

        if self.hide_frames > 0 {
            self.hide_frames -= 1;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.request_repaint();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.handle_close(&ctx);
        }

        let total = self.prepare_drafts(&ctx);

        let ready = self.keyboard_ready();
        let locked = self.page.needs_keyboard() && !ready;
        self.entered(&ctx);
        let list = ready && self.page == Page::Screens && self.screen_tab == ScreenTab::List;
        let board = ready && (self.page == Page::Lights || self.page == Page::Keys);
        self.find_edge(&ctx);
        self.sync_key_hook(&ctx);
        self.sync_game(&ctx);
        self.scene(ui, board);
        if ctx.content_rect().width() >= NARROW_WINDOW {
            self.sidebar_peek = false;
        }
        let folded = self.sidebar_folded(&ctx);
        let fold = ctx.animate_bool_with_time(egui::Id::unique("menu_folded"), folded, 0.18);
        let fold = fold * fold * (3.0 - 2.0 * fold);
        egui::Panel::left("nav")
            .frame(egui::Frame::new().inner_margin(8.0))
            .resizable(false)
            .exact_size(SIDEBAR_WIDTH + (SIDEBAR_FOLDED - SIDEBAR_WIDTH) * fold)
            .show_separator_line(false)
            .show(ui, |ui| {
                let rect = ui.max_rect();
                theme::floating(ui.painter(), rect);
                let mut inside = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect.shrink(10.0))
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                self.sidebar(&mut inside, fold);
            });
        egui::Panel::top("window")
            .frame(egui::Frame::new())
            .exact_size(TITLE_HEIGHT)
            .resizable(false)
            .show_separator_line(false)
            .show(ui, |ui| self.title_bar(ui, locked));
        let margin = egui::Margin {
            left: 4,
            right: 12,
            top: 4,
            bottom: 10,
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(margin))
            .show(ui, |ui| {
                let id = egui::Id::unique("board_shown");
                if board {
                    let shown = theme::glide(&ctx, id, 1.0, 8.0);
                    ui.scope(|ui| {
                        ui.multiply_opacity(shown);
                        self.keyboard_view(ui);
                    });
                    ui.add_space(12.0);
                } else {
                    ctx.data_mut(|d| d.insert_temp(id, 0.0_f32));
                    self.page_header(ui);
                }
                let area = ui.available_rect_before_wrap();
                let rect = egui::Rect::from_center_size(
                    area.center(),
                    Vec2::new(area.width(), area.height().max(80.0)),
                );
                let frame = self.scene.panel(&ctx, rect);
                theme::floating(ui.painter(), frame);
                // A new page or tab rises into place.
                let shown = self.scene.enter(&ctx, (self.page, self.tab_index()));
                let inner = rect
                    .shrink2(Vec2::new(18.0, 14.0))
                    .translate(Vec2::new(0.0, 14.0 * (1.0 - shown)));
                let mut inside = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(inner)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                inside.multiply_opacity(shown);
                inside.set_clip_rect(frame.intersect(ui.clip_rect()));
                self.page_panel(&mut inside, &ctx, locked, list, total);
            });

        self.device_dialog(&ctx);
        self.clock_confirm_dialog(&ctx);
        self.profile_dialog(&ctx);
        self.flash_confirm_dialog(&ctx);
        self.reset_dialog(&ctx);
        self.update_notes_dialog(&ctx);
        self.confirm_dialog(&ctx, total);
        self.editor_dialog(&ctx);
        self.remap_dialog(&ctx);
        self.close_dialog(&ctx);
        if self.splash.is_none() {
            self.crash_dialog(&ctx);
        }
        self.toast(&ctx);
        theme::sweep(&ctx);
        let searched = self.conn != Conn::Unknown;
        if self.splash.as_mut().is_some_and(|s| !s.show(&ctx, searched)) {
            self.splash = None;
        }
        self.drive_keyboard(&ctx);
        self.resize_window(&ctx);

        let next = if board {
            33
        } else if list {
            self.drafts
                .iter()
                .filter(|d| d.slot.frames() > 1)
                .map(|d| u64::from(d.delay()))
                .min()
                .unwrap_or(1000)
        } else {
            1000
        };
        let next = if self.busy.is_some() {
            next.min(250)
        } else {
            next
        };
        ctx.request_repaint_after(Duration::from_millis(next));
    }
}

impl GmkApp {
    /// What goes in the floating panel: title, page, library and the buttons at the bottom.
    fn page_panel(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        locked: bool,
        list: bool,
        total: usize,
    ) {
        let bar = egui::Frame::new().inner_margin(egui::Margin {
            top: 10,
            ..egui::Margin::ZERO
        });
        // Screen upload: the progress is shown at the top of the Screens page.
        let shown_in_card = list && self.busy.as_ref().is_some_and(|b| b.what == UPLOAD);
        if self.uploading() && !shown_in_card {
            egui::Panel::bottom("progress")
                .frame(bar)
                .show_separator_line(false)
                .show(ui, |ui| self.progress_bar(ui));
        }
        if !locked && self.has_footer() {
            egui::Panel::bottom("footer")
                .frame(bar)
                .show_separator_line(false)
                .show(ui, |ui| self.footer(ui, total));
        }
        self.library_rect = None;
        if list {
            let left = egui::Margin {
                left: 14,
                ..egui::Margin::ZERO
            };
            egui::Panel::right("library")
                .frame(egui::Frame::new().inner_margin(left))
                .resizable(true)
                .default_size(230.0)
                .show(ui, |ui| self.library_panel(ui, ctx));
        }
        let right = egui::Margin {
            right: if list { 10 } else { 0 },
            ..egui::Margin::ZERO
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().inner_margin(right))
            .show(ui, |ui| {
                if locked {
                    self.no_keyboard(ui);
                    return;
                }
                self.panel_title(ui);
                self.page_content(ui, ctx);
            });
    }

    fn page_content(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // These pages fill the panel and scroll inside.
        match self.page {
            Page::Lights => return self.lights_page(ui),
            Page::Keys => return self.keys_page(ui),
            Page::Hooks => return self.hooks_page(ui, ctx),
            Page::Settings if self.settings_tab == SettingsTab::Changelog => {
                return self.settings_changelog(ui);
            }
            _ => {}
        }
        let id = (self.page, self.screen_tab, self.settings_tab);
        egui::ScrollArea::vertical()
            .id_salt(format!("{id:?}"))
            .auto_shrink([false, false])
            .show(ui, |ui| match self.page {
                Page::Macros => self.macros_section(ui),
                Page::Profiles => self.profiles_page(ui),
                Page::Extras => self.extras_page(ui, ctx),
                Page::Help => self.help_page(ui),
                Page::Settings => match self.settings_tab {
                    SettingsTab::General => self.settings_general(ui),
                    SettingsTab::Updates => self.updates_page(ui),
                    SettingsTab::Changelog => {}
                },
                Page::Screens => match self.screen_tab {
                    ScreenTab::List => {
                        if self.busy.as_ref().is_some_and(|b| b.what == UPLOAD) {
                            self.progress_bar(ui);
                            ui.add_space(10.0);
                        }
                        self.screens_page(ui, ctx);
                    }
                    ScreenTab::Clocks => self.clocks_page(ui, ctx),
                },
                Page::Lights | Page::Keys | Page::Hooks => {}
            });
    }
}

/// What moves behind and around the page; everything glides from one page to the next.
#[derive(Default)]
struct Scene {
    /// The drawn keyboard in the last frame it showed.
    board: Option<egui::Rect>,
    /// The page's name is in the header over the stripes, not in the panel.
    header: bool,
    /// The selected item of the menu, and the mark sliding to it.
    nav: Option<egui::Rect>,
    pill: Option<egui::Rect>,
    window: Option<egui::Rect>,
    page: Option<(Page, usize)>,
    /// The two pictures of the header: black and white keyboards.
    keyboards: Option<[egui::TextureHandle; 2]>,
}

impl Scene {
    /// The floating panel changes size gradually between pages, but follows the window at once.
    fn panel(&mut self, ctx: &egui::Context, to: egui::Rect) -> egui::Rect {
        let window = ctx.content_rect();
        let resized = self.window.replace(window) != Some(window);
        let edge = |name: &str, v: f32| {
            let id = egui::Id::unique("panel_edge").with(name);
            if resized {
                ctx.data_mut(|d| d.insert_temp(id, v));
            }
            theme::glide(ctx, id, v, 13.0)
        };
        egui::Rect::from_min_max(
            egui::pos2(edge("left", to.left()), edge("top", to.top())),
            egui::pos2(edge("right", to.right()), edge("bottom", to.bottom())),
        )
    }

    /// From 0 to 1 while a page or tab that has just opened comes in.
    fn enter(&mut self, ctx: &egui::Context, page: (Page, usize)) -> f32 {
        let id = egui::Id::unique("page_shown");
        if self.page.replace(page) != Some(page) {
            ctx.data_mut(|d| d.insert_temp(id, 0.0_f32));
        }
        theme::glide(ctx, id, 1.0, 11.0)
    }
}

impl GmkApp {
    fn tab_index(&self) -> usize {
        match self.page {
            Page::Lights => self.lights_tab as usize,
            Page::Keys if self.keys_macros => 2,
            Page::Keys => usize::from(self.layer),
            Page::Screens => self.screen_tab as usize,
            Page::Settings => self.settings_tab as usize,
            Page::Extras => self.extras_tab as usize,
            _ => 0,
        }
    }

    /// Background and stripes: behind the keyboard, or in the header of the other pages.
    fn scene(&mut self, ui: &mut egui::Ui, board: bool) {
        let ctx = ui.ctx().clone();
        let window = ctx.content_rect();
        ui.painter().rect_filled(window, 0.0, theme::back());
        self.scene.header = !board && window.height() >= HEADER_WINDOW;
        let livery = match self.scene.board.filter(|_| board) {
            Some(b) => theme::Livery {
                top: b.center().y - b.height() * 0.2,
                stripe: b.height() * 0.4 / 6.0,
                bend: b.right() + 4.0,
                angle: 0.55,
            },
            None if self.scene.header => theme::Livery {
                top: TITLE_HEIGHT + 4.0 + HEADER_HEIGHT / 2.0 - 30.0,
                stripe: 10.0,
                bend: window.right() - 150.0,
                angle: 0.5,
            },
            None => theme::Livery {
                top: 7.0,
                stripe: 5.0,
                bend: window.right() - 230.0,
                angle: 0.7,
            },
        };
        let id = egui::Id::unique("livery");
        // Runs in once, when the app opens.
        let started = id.with("drawn");
        let covered = self.splash.as_ref().is_some_and(|s| s.covers());
        if covered || ctx.data(|d| d.get_temp::<f32>(started)).is_none() {
            ctx.data_mut(|d| d.insert_temp(started, 0.0_f32));
        }
        let drawn = theme::glide(&ctx, started, 1.0, 3.2);
        theme::stripes(ui.painter(), window, livery.glide(&ctx, id), drawn);
        self.header_keyboard(ui, window);
    }

    /// The tilted keyboard of the header, black or white with the theme.
    fn header_keyboard(&mut self, ui: &mut egui::Ui, window: egui::Rect) {
        let ctx = ui.ctx().clone();
        let target = f32::from(u8::from(self.scene.header));
        let shown = theme::glide(&ctx, egui::Id::unique("header_keyboard"), target, 7.0);
        if shown < 0.01 {
            return;
        }
        let keyboards = &mut self.scene.keyboards;
        let textures = keyboards.get_or_insert_with(|| keyboard_pictures(&ctx));
        let width = 620.0;
        let size = Vec2::new(width, width * 833.0 / 2016.0);
        let center = egui::pos2(
            window.left() + window.width() * 0.66 + 90.0 * (1.0 - shown),
            TITLE_HEIGHT + 40.0 - 60.0 * (1.0 - shown),
        );
        let rect = egui::Rect::from_center_size(center, size);
        let texture = &textures[usize::from(self.settings.board_color.is_white())];
        egui::Image::new((texture.id(), size))
            .rotate(0.42, Vec2::splat(0.5))
            .tint(Color32::WHITE.gamma_multiply(shown))
            .paint_at(ui, rect);
    }

    /// The page's name on a card over the stripes.
    fn page_header(&mut self, ui: &mut egui::Ui) {
        if !self.scene.header {
            return;
        }
        let size = Vec2::new(ui.available_width(), HEADER_HEIGHT);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let text = self.page.label();
        let p = ui.painter();
        let galley = p.layout_no_wrap(text.to_string(), theme::legend(30.0), theme::text());
        let id = egui::Id::unique("header_card");
        let width = theme::glide(ui.ctx(), id, galley.size().x + 56.0, 13.0);
        let card = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 26.0, rect.center().y - 36.0),
            Vec2::new(width, 72.0),
        );
        theme::floating(p, card);
        let at = card.center() - galley.size() / 2.0;
        p.with_clip_rect(card).galley(at, galley, theme::text());
    }
}

/// The black and the white keyboard, seen from above.
pub fn keyboard_pictures(ctx: &egui::Context) -> [egui::TextureHandle; 2] {
    let load = |name: &str, png: &[u8]| {
        // Embedded in the program, so it always decodes.
        let img = image::load_from_memory(png).map(|i| i.thumbnail(1240, 1240).to_rgba8());
        let img = img.unwrap_or_else(|_| image::RgbaImage::new(1, 1));
        let size = [img.width() as usize, img.height() as usize];
        let img = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
        ctx.load_texture(name, img, egui::TextureOptions::LINEAR)
    };
    [
        load(
            "header-black",
            include_bytes!("../../../assets/board/keyboard-black.png"),
        ),
        load(
            "header-white",
            include_bytes!("../../../assets/board/keyboard-white.png"),
        ),
    ]
}

/// Small caps over a group of the sidebar; hidden while it is folded.
fn nav_section(ui: &mut egui::Ui, text: &str, fold: f32) {
    if fold < 0.5 {
        theme::eyebrow(ui, text);
        ui.add_space(4.0);
    }
}

/// Sidebar row that opens something: `mark` draws at the icon's center, in the text color.
fn nav_block(
    ui: &mut egui::Ui,
    name: &str,
    fold: f32,
    mark: impl FnOnce(&egui::Painter, egui::Pos2, Color32),
) -> egui::Response {
    let size = Vec2::new(ui.available_width(), 34.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let p = ui.painter();
    if response.hovered() || response.has_focus() {
        p.rect_filled(rect, 10.0, theme::hover());
    }
    mark(p, egui::pos2(rect.left() + 20.0, rect.center().y), theme::text());
    let clip = p.with_clip_rect(rect.with_max_x(rect.right() - 26.0).intersect(p.clip_rect()));
    theme::nav_label(&clip, rect, name, theme::text(), fold);
    if fold < 0.5 {
        let at = egui::pos2(rect.right() - 14.0, rect.center().y);
        let chevron = egui::Rect::from_center_size(at, Vec2::splat(12.0));
        theme::icon(p, chevron, Icon::Chevron, theme::muted());
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn save_button() -> egui::Button<'static> {
    theme::primary(t("Save changes")).min_size(Vec2::new(160.0, 34.0))
}

fn unsaved_note(ui: &mut egui::Ui) {
    ui.add_space(8.0);
    ui.label(RichText::new(t("Unsaved changes")).color(theme::muted()));
}

/// In a right-to-left row. `Some(true)`: save; `Some(false)`: discard.
pub fn save_buttons(ui: &mut egui::Ui, can_save: bool, changed: bool) -> Option<bool> {
    let mut answer = None;
    if ui.add_enabled(can_save, save_button()).clicked() {
        answer = Some(true);
    }
    if changed {
        let discard = egui::Button::new(t("Discard")).min_size(Vec2::new(0.0, 34.0));
        if ui.add(discard).clicked() {
            answer = Some(false);
        }
        unsaved_note(ui);
    }
    answer
}

/// Nearest-neighbor filtering, like the keyboard's screen.
pub fn texture(ctx: &egui::Context, name: &str, img: &image::RgbImage) -> egui::TextureHandle {
    let size = [img.width() as usize, img.height() as usize];
    let image = egui::ColorImage::from_rgb(size, img.as_raw());
    ctx.load_texture(name, image, egui::TextureOptions::NEAREST)
}

pub fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn format_duration(d: Duration) -> String {
    let secs = d.as_secs_f32();
    if secs < 1.0 {
        format!("{} ms", d.as_millis())
    } else {
        format!("{secs:.1} s")
    }
}

/// Drawn from `at` (left center). Returns the explanation for the tooltip and where it ends.
fn battery(
    p: &egui::Painter,
    at: egui::Pos2,
    percent: Option<u8>,
    charging: bool,
) -> (String, f32) {
    let body = egui::Rect::from_min_size(egui::pos2(at.x, at.y - 5.5), Vec2::new(21.0, 11.0));
    let nub = egui::Rect::from_min_size(
        egui::pos2(body.right() + 0.5, at.y - 2.5),
        Vec2::new(2.0, 5.0),
    );
    let level_color = match percent {
        Some(n) if n <= 15 => red(),
        Some(n) if n <= 30 => orange(),
        _ => green(),
    };
    p.rect_stroke(
        body,
        2.5,
        egui::Stroke::new(1.2, theme::muted()),
        egui::StrokeKind::Inside,
    );
    p.rect_filled(nub, 1.0, theme::muted());
    if let Some(n) = percent {
        let inner = body.shrink(2.5);
        let width = inner.width() * f32::from(n.min(100)) / 100.0;
        let level = egui::Rect::from_min_size(inner.min, Vec2::new(width, inner.height()));
        p.rect_filled(level, 1.0, level_color);
    }
    if charging {
        let c = body.center();
        let bolt = [
            c + egui::vec2(1.2, -4.2),
            c + egui::vec2(-2.6, 0.6),
            c + egui::vec2(-0.2, 0.6),
            c + egui::vec2(-1.2, 4.2),
            c + egui::vec2(2.6, -0.6),
            c + egui::vec2(0.2, -0.6),
        ];
        p.add(egui::Shape::convex_polygon(
            bolt[..3].to_vec(),
            green(),
            egui::Stroke::NONE,
        ));
        p.add(egui::Shape::convex_polygon(
            bolt[3..].to_vec(),
            green(),
            egui::Stroke::NONE,
        ));
        p.line_segment([bolt[2], bolt[5]], egui::Stroke::new(1.6, green()));
    }
    let label = match (percent, charging) {
        (Some(n), _) => format!("{n}%"),
        (None, true) => t("charging").to_string(),
        (None, false) => String::new(),
    };
    let mut right = nub.right();
    if !label.is_empty() {
        right = p.text(
            egui::pos2(nub.right() + 6.0, at.y),
            egui::Align2::LEFT_CENTER,
            &label,
            egui::FontId::proportional(12.0),
            theme::text(),
        )
        .right();
    }
    let note = match (percent, charging) {
        (Some(n), true) => tr!("Battery at {n}%, charging over the cable", n = n),
        (Some(n), false) => tr!("Battery at {n}%", n = n),
        (None, true) => t("Charging over the cable").to_string(),
        (None, false) => t("The keyboard doesn't report its battery level yet").to_string(),
    };
    (note, right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_names_and_aliases_open_the_same_pages() {
        let page = |n| route(n).map(|r| r.0);
        assert_eq!(page("Lighting"), Some(Page::Lights));
        assert_eq!(page("lights"), Some(Page::Lights));
        assert_eq!(page("remapping"), Some(Page::Keys));
        assert_eq!(page("keys"), Some(Page::Keys));
        assert_eq!(page("screen"), Some(Page::Screens));
        assert_eq!(page("shortcuts"), Some(Page::Settings));
        assert_eq!(page("hooks"), Some(Page::Hooks));
        assert_eq!(page("claude code"), Some(Page::Hooks));
        assert_eq!(page("help"), Some(Page::Help));
        let tab = |n| route(n).and_then(|r| r.2);
        assert_eq!(tab("updates"), Some(SettingsTab::Updates));
        assert_eq!(tab("changelog"), Some(SettingsTab::Changelog));
        assert_eq!(tab("interface"), Some(SettingsTab::General));
        assert_eq!(tab("keyboard"), Some(SettingsTab::Updates));
        assert_eq!(page("does not exist"), None);
    }
}
