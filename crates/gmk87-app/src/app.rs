//! Main window: title bar drawn by the app, sidebar (Lights, Keys, Screen and, at the bottom,
//! Report a problem and Settings), the drawn keyboard, the bottom bar (upload) and status.
//! The pages live in `lights_page.rs`, `keys_page.rs`, `screens_page.rs`, `other_pages.rs`,
//! `claude_page.rs`, `firmware_page.rs` and `report_page.rs`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Sense, Vec2};
use gmk87_proto::lighting::{Lighting, Rgb};
use gmk87_proto::upload::Progress;
use gmk87_proto::{DeviceId, DeviceState, DeviceSummary, Fit, MAX_TOTAL_FRAMES};

use crate::claude::AppSettings;
use crate::extras_page::{ExtrasTab, KeyTest};
use crate::hooks;
use crate::hotkey::{Hotkeys, Registered};
use crate::i18n::t;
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

/// Upload estimate, measured in spike S3: ~0.38 s erasing + ~2.3 s of data per frame.
const UPLOAD_SECS_PER_FRAME: f32 = 2.7;

pub use crate::theme::{blue, green, orange, red};

/// Name of the screen upload (the same one the worker uses).
pub const UPLOAD: &str = "Envio";
/// Name of the operation that writes the keyboard clock (the same one the worker uses).
pub const CLOCK_WRITE: &str = "Relógio do teclado";
/// Name of the backup operation.
pub const BACKUP: &str = "Cópia de segurança";
/// Name of the firmware write operation.
pub const FLASH: &str = "Gravação do firmware";
/// Names for confirming the version under test and for going back to the other bank's version.
pub const CONFIRM: &str = "Confirmar firmware";
pub const ROLL_BACK: &str = "Voltar ao firmware anterior";

/// Wait between two lighting sends while the user drags a control.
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
    Updates,
    Report,
    Settings,
}

impl Page {
    /// Keyboard configuration pages, at the top of the sidebar.
    const MAIN: [Self; 7] = [
        Self::Lights,
        Self::Keys,
        Self::Macros,
        Self::Screens,
        Self::Hooks,
        Self::Profiles,
        Self::Extras,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Lights => t("Iluminação"),
            Self::Keys => t("Remapeamento"),
            Self::Macros => t("Macros"),
            Self::Profiles => t("Perfis"),
            Self::Screens => t("Tela"),
            Self::Hooks => t("Hooks"),
            Self::Extras => t("Extras"),
            Self::Updates => t("Atualizações"),
            Self::Report => t("Reportar problema"),
            Self::Settings => t("Configurações"),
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
            Self::Updates => Icon::Update,
            Self::Report => Icon::Bug,
            Self::Settings => Icon::Gear,
        }
    }

    /// Page that configures the keyboard: without a recognized keyboard, it does not appear. The
    /// settings always open (the theme and "about" do not depend on the keyboard).
    pub const fn needs_keyboard(self) -> bool {
        !matches!(self, Self::Report | Self::Settings)
    }

    /// Information and settings page: fits in the window, no scrolling.
    const fn fixed(self) -> bool {
        matches!(self, Self::Updates | Self::Report | Self::Settings)
    }
}

/// Tabs of the "Screen" page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenTab {
    List,
    Clocks,
}

/// Tabs of the "Settings" page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Keyboard,
    App,
}

/// Page and tab for the name given in `--page`.
type Route = (Page, Option<ScreenTab>, Option<SettingsTab>);

/// Accepts the current menu names and the old ones ("Relógios", "Firmware"...).
fn route(name: &str) -> Option<Route> {
    let name = name.trim().to_lowercase();
    Some(match name.as_str() {
        "iluminação" | "iluminacao" | "luzes" => (Page::Lights, None, None),
        "remapeamento" | "teclas" => (Page::Keys, None, None),
        "macros" => (Page::Macros, None, None),
        "perfis" => (Page::Profiles, None, None),
        "tela" | "telas" => (Page::Screens, Some(ScreenTab::List), None),
        "relógios" | "relogios" => (Page::Screens, Some(ScreenTab::Clocks), None),
        "hooks" | "claude" | "claude code" => (Page::Hooks, None, None),
        "atalhos" => (Page::Screens, Some(ScreenTab::List), None),
        "extras" | "testar" | "typing" | "minigames" => (Page::Extras, None, None),
        "firmware" | "atualizações" | "atualizacoes" => (Page::Updates, None, None),
        "teclado" | "dispositivo" => (Page::Settings, None, Some(SettingsTab::Keyboard)),
        "app" | "tema" | "sobre" => (Page::Settings, None, Some(SettingsTab::App)),
        "configurações" | "configuracoes" => (Page::Settings, None, None),
        "reportar problema" | "problema" | "bug" => (Page::Report, None, None),
        _ => return None,
    })
}

/// Sidebar width.
const SIDEBAR_WIDTH: f32 = 224.0;
/// Width of the collapsed sidebar: only the icons.
const SIDEBAR_FOLDED: f32 = 64.0;
/// Below this window width the sidebar collapses on its own.
const NARROW_WINDOW: f32 = 1000.0;
/// Height of the title bar (drag, minimize, maximize, close).
const TITLE_HEIGHT: f32 = 38.0;
/// Width of the window border strip used for resizing.
const RESIZE_EDGE: f32 = 5.0;
/// How long a success notice stays visible.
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

/// What `main` prepares before opening the window.
pub struct Startup {
    pub worker: WorkerHandle,
    pub settings: AppSettings,
    pub preload: [Option<PathBuf>; 2],
    pub tray: Option<Tray>,
    /// Becomes `true` when the user picks "Quit" in the tray.
    pub quit: Arc<AtomicBool>,
    /// This process receives the hooks (it owns the pipe).
    pub owns_pipe: bool,
    /// Start with only the tray icon.
    pub background: bool,
    /// Global hotkeys (or the reason there are none).
    pub hotkeys: Result<Hotkeys, String>,
    /// Initial page, by its menu name.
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
    /// The effect list (Lighting > Add effect) is open.
    pub adding_animation: bool,
    /// Sidebar opened by hand while the window is narrow (it collapses on its own then).
    sidebar_peek: bool,
    /// Key test and typing test (Extras page).
    pub key_test: KeyTest,
    pub typing: Option<crate::typing::Test>,
    /// Minigame in progress (Extras page).
    pub arcade: crate::games_page::Arcade,
    /// Lights sent in place of the user's own (key test).
    pub keyboard_override: Option<crate::keyboard_settings::KeyboardSettings>,
    /// Window edge under the cursor (resizes on click).
    edge: Option<(egui::viewport::ResizeDirection, egui::CursorIcon)>,
    /// Text of the problem, on the "Report a problem" page.
    pub report_text: String,
    /// "Profiles" page: name of the new one, which one is being renamed and the last notice.
    pub profile_name: String,
    pub profile_rename: Option<usize>,
    pub profile_rename_text: String,
    pub profile_note: Option<Message>,
    /// Last version check and the previous frame's page (to act when entering one).
    pub updates_checked: Option<chrono::DateTime<chrono::Local>>,
    last_page: Option<Page>,
    /// Request to return to factory settings, waiting for confirmation.
    pub reset_confirm: bool,
    pub claude_status: Option<String>,
    pub hooks_status: Result<hooks::Status, String>,
    pub statusline_status: Result<statusline::Status, String>,
    pub hotkeys: Result<Hotkeys, String>,
    pub registered: Registered,
    /// Latest status line numbers and the preview of the status screen.
    pub usage: Option<Usage>,
    pub usage_texture: Option<egui::TextureHandle>,
    pub status_message: Option<String>,
    pub conn: Conn,
    state: Option<DeviceState>,
    /// Screens stored on the keyboard and the one showing now.
    pub layout: Layout,
    current: Option<Target>,
    /// The keyboard's screens were uploaded by this app (a copy of them exists).
    pub recorded: bool,
    pub busy: Option<Busy>,
    pub message: Option<Message>,
    /// Image editor open (zoom, position, GIF range).
    pub editor: Option<crate::editor::Editor>,
    /// Since when the `message` notice has been visible.
    message_since: Option<Instant>,
    /// List the user is building to upload.
    pub drafts: Vec<Draft>,
    pub next_draft_id: u64,
    /// The user has already touched the list (do not replace it with the keyboard's).
    pub edited: bool,
    pub library_rect: Option<egui::Rect>,
    pub fit: Fit,
    pub auto_reduce: bool,
    confirm_upload: bool,
    pub library: Library,
    pub clock: Instant,
    /// Brush color for per-key painting.
    pub paint: Rgb,
    /// Lighting color picker: the color and its hue/saturation/value, so the hue is not lost
    /// when the color turns gray or black.
    pub light_hsv: Option<(Rgb, [f32; 3])>,
    /// Function picked as the new one for the chosen key, waiting for the user's confirmation.
    pub remap_target: Option<u16>,
    /// Color of the wave's gradient being edited, and the layer being dragged to a new place.
    pub gradient_stop: usize,
    pub layer_drag: Option<usize>,
    /// Hook whose settings are open (Hooks page), and the last one shown (it slides away).
    pub hook_open: Option<crate::hooks_page::HookKind>,
    pub hook_shown: crate::hooks_page::HookKind,
    /// Demo screens of the hook store, made on the first visit.
    pub hook_demos: Option<crate::hooks_page::HookDemos>,
    /// The Spotify hook's reading thread.
    pub spotify: std::sync::Arc<crate::nowplaying::Shared>,
    /// Distance from the top of the dragged layer row to where it was grabbed.
    pub layer_grab: f32,
    /// Where each layer row is drawn (it eases into place after a reorder).
    pub layer_y: Vec<f32>,
    /// The hook is swallowing keys while the page waits for the key to be pressed.
    pub remap_swallow: bool,
    /// Chosen key and layer, on the "Keys" page.
    pub key: Option<u8>,
    pub layer: u8,
    /// Remap page on its Macros tab (the layer is chosen in the card).
    pub keys_macros: bool,
    /// Functions read from the keyboard, per layer.
    pub keymap: Option<Vec<Vec<u16>>>,
    pub keyboard_error: Option<String>,
    /// Lights or keys changed and have not yet been sent or saved.
    pub keyboard_dirty: bool,
    keyboard_sent: Instant,
    keyboard_unsaved: bool,
    /// "Select device" window open, the list received and whether it shows all devices.
    device_picker: bool,
    pub devices: Option<Result<Vec<DeviceSummary>, String>>,
    all_devices: bool,
    /// Keyboard clock: copy of the original graphics (`None` = not looked up yet), the built
    /// version, the preview (for which look and minute) and the last notice.
    pub face_original: Option<Result<gmk87_proto::system_image::SystemImage, String>>,
    pub face_built: Option<(
        crate::clock_face::ClockFace,
        gmk87_proto::system_image::SystemImage,
    )>,
    pub face_preview: Option<((crate::clock_face::ClockFace, u32), egui::TextureHandle)>,
    pub face_note: Option<Message>,
    /// Clock write waiting for confirmation: the bytes and whether it is the revert to the original.
    pub face_confirm: Option<(Vec<u8>, bool)>,
    /// Backups on disk (`None` = read again) and the last notice about them.
    pub backups: Option<Vec<crate::firmware_backup::Backup>>,
    pub backup_note: Option<Message>,
    /// The keyboard's VIA protocol and the macro buffer read; the text being edited for each macro.
    pub via_protocol: u16,
    pub macro_buffer: Option<Vec<u8>>,
    /// Text of each macro and whether it can be edited (those with actions beyond text stay as
    /// they are).
    pub macro_drafts: Option<Vec<(String, bool)>>,
    /// Last result of saving the settings to the keyboard (v8).
    pub keyboard_saved: Option<Result<String, String>>,
    /// Firmware banks (v8) and the firmware write waiting for confirmation (image and name).
    pub banks: Option<Result<gmk87_proto::project_store::Banks, String>>,
    pub flash_confirm: Option<(Vec<u8>, String)>,
    /// What the user typed in the firmware write confirmation.
    pub flash_typed: String,
    /// The write waiting for confirmation is the first one, from the factory firmware.
    pub flash_factory: bool,
    /// Install wizard: already asked to go back to the factory firmware; proceed without a backup.
    pub install_rolled: bool,
    pub install_skip_backup: bool,
    /// Clicked the drawn side LED: show its settings.
    pub side_focus: bool,
    /// Last error applying the side LED.
    pub side_error: Option<String>,
    /// Battery in %, when the keyboard reports it. No firmware reports it yet: without it, the
    /// keyboard card only shows whether it is charging (on the cable).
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
        let mut app = Self {
            worker,
            settings,
            tray,
            quit,
            owns_pipe,
            hide_frames: if background { 2 } else { 0 },
            page: Page::Lights,
            screen_tab: ScreenTab::List,
            settings_tab: SettingsTab::Keyboard,
            extras_tab: ExtrasTab::KeyTest,
            lights_tab: LightsTab::Animations,
            adding_animation: false,
            sidebar_peek: false,
            key_test: KeyTest::default(),
            typing: None,
            arcade: crate::games_page::Arcade::default(),
            keyboard_override: None,
            edge: None,
            report_text: String::new(),
            profile_name: String::new(),
            profile_rename: None,
            profile_rename_text: String::new(),
            profile_note: None,
            updates_checked: None,
            last_page: None,
            reset_confirm: false,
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
            message_since: None,
            drafts: Vec::new(),
            next_draft_id: 0,
            edited: false,
            library_rect: None,
            fit: Fit::Cover,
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
            layer_grab: 0.0,
            layer_y: Vec::new(),
            remap_swallow: false,
            keymap: None,
            keyboard_error: None,
            keyboard_dirty: false,
            keyboard_sent: Instant::now(),
            keyboard_unsaved: false,
            device_picker: false,
            devices: None,
            all_devices: false,
            face_original: None,
            face_built: None,
            face_preview: None,
            face_note: None,
            face_confirm: None,
            backups: None,
            backup_note: None,
            via_protocol: 9,
            macro_buffer: None,
            macro_drafts: None,
            keyboard_saved: None,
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
        app
    }

    pub fn register_shortcuts(&mut self) {
        self.registered = match &self.hotkeys {
            Ok(h) => h.set(&self.settings.shortcuts),
            Err(_) => Vec::new(),
        };
        for e in self.registered.iter().filter_map(|r| r.as_ref().err()) {
            tracing::warn!(error = %e, "atalho não registrado");
        }
    }

    pub fn save_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            self.message = Some(Message {
                ok: false,
                text: tr!("Não deu para salvar a configuração: {erro}", erro = e),
            });
        }
        self.worker
            .send(Request::ClaudeSettings(self.settings.claude.clone()));
    }

    /// A keyboard is recognized (any firmware) or the simulated one is in use.
    pub fn keyboard_ready(&self) -> bool {
        matches!(
            self.conn,
            Conn::Connected | Conn::Simulated | Conn::Project { .. }
        )
    }

    /// Does the side LED change immediately with this connection?
    pub fn side_live(&self) -> bool {
        matches!(
            self.conn,
            Conn::Connected | Conn::Simulated | Conn::Project { side: true, .. }
        )
    }

    fn online(&self) -> bool {
        matches!(self.conn, Conn::Connected | Conn::Simulated)
    }

    /// Can the screen be switched?
    pub fn can_show(&self) -> bool {
        (self.online() || matches!(self.conn, Conn::Project { .. })) && self.busy.is_none()
    }

    /// What the keyboard's screen is showing now, if the app knows.
    pub fn current_target(&self) -> Option<Target> {
        self.current
    }

    /// Can images be uploaded?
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

    /// Can the keyboard clock be rewritten?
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
        // Opens the list with what is already on the keyboard, so screens can be added or removed.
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
                    self.conn = conn;
                }
                Event::State(state) => {
                    if !self.settings.keyboard.side.set {
                        let side = gmk87_proto::lighting::SideLight::from_config(&state.config);
                        self.settings.keyboard.side.set_light(&side);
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
                    self.macro_drafts = None;
                    self.macro_buffer = Some(macros);
                }
                Event::Battery(b) => self.battery = b,
                Event::SavedOnKeyboard(result) => self.keyboard_saved = Some(result),
                Event::Banks(result) => self.banks = Some(result),
                Event::Keyboard(result) => self.keyboard_error = result.err(),
                Event::Side(result) => self.side_error = result.err(),
                Event::SideLight(side) if !self.settings.keyboard.side.set => {
                    self.settings.keyboard.side.set_light(&side);
                }
                Event::SideLight(_) => {}
                Event::BackupDone(result) => {
                    self.backups = None;
                    self.backup_note = Some(match result {
                        Ok(dir) => Message {
                            ok: true,
                            text: tr!("Cópia feita e conferida em {pasta}.", pasta = dir.display()),
                        },
                        Err(e) => Message {
                            ok: false,
                            text: tr!("A cópia não foi feita: {erro}", erro = e),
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
                    if what != "Leitura" {
                        self.message = Some(Message {
                            ok: true,
                            text: tr!(
                                "{what}: pronto em {tempo}",
                                what = crate::i18n::t_dyn(&what),
                                tempo = format_duration(elapsed)
                            ),
                        });
                    }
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
        tracing::info!(layout = ?layout_of(&screens), "envio pedido");
        self.message = None;
        // From here on, the list is the keyboard's.
        self.edited = false;
        self.worker.send(Request::Upload(Box::new(UploadJob {
            screens,
            show: Target::Screen(0),
        })));
    }

    // ---- window parts ----

    /// Connection status: color, short text and explanation.
    pub fn connection(&self) -> (Color32, &'static str, String) {
        match &self.conn {
            Conn::Unknown => (theme::muted(), t("Procurando…"), String::new()),
            Conn::Connected => (
                green(),
                t("Cabo USB"),
                t("Firmware original. Cor por tecla e troca de teclas precisam do firmware do projeto.")
                    .into(),
            ),
            Conn::Simulated => (
                blue(),
                t("Simulado"),
                t("Nada vai para um teclado de verdade.").into(),
            ),
            Conn::Receiver => (
                orange(),
                t("Teclado dormindo?"),
                t("O receptor 2.4 GHz está ligado. Aperte uma tecla para acordar o teclado, ou use o \
                 cabo.")
                .into(),
            ),
            Conn::Project { wireless, .. } => (
                green(),
                if *wireless {
                    t("Sem fio, 2.4 GHz")
                } else {
                    t("Cabo USB")
                },
                t("Com o firmware do projeto.").into(),
            ),
            Conn::Bluetooth => (
                blue(),
                t("Bluetooth"),
                t("Pelo Bluetooth o teclado funciona, mas o app não consegue configurá-lo. Use o \
                 cabo USB ou o receptor 2.4 GHz.")
                .into(),
            ),
            Conn::Unsupported => (
                orange(),
                t("Use o cabo USB"),
                t("Interface não encontrada.").into(),
            ),
            Conn::NotFound => (red(), t("Teclado não encontrado"), String::new()),
            Conn::Error(e) => (red(), t("Erro na busca"), e.clone()),
        }
    }

    /// There is a firmware version newer than the keyboard's.
    fn update_available(&self) -> bool {
        let latest = &crate::firmware_versions::HISTORY[0];
        match self.conn {
            Conn::Connected => true,
            Conn::Project { .. } => !self.is_running(latest),
            _ => false,
        }
    }

    /// On entering a page: Updates checks the versions; Settings reads the devices.
    fn entered(&mut self) {
        if self.last_page == Some(self.page) {
            return;
        }
        self.last_page = Some(self.page);
        match self.page {
            Page::Updates => self.check_updates(),
            Page::Settings => self.worker.send(Request::ListDevices),
            _ => {}
        }
    }

    /// Opens the screen list (after putting a screen into it).
    pub fn go_screens(&mut self) {
        self.page = Page::Screens;
        self.screen_tab = ScreenTab::List;
    }

    /// Sidebar: device, keyboard pages and, at the bottom, problem report and settings.
    /// With no recognized keyboard, only the device and the problem report.
    fn sidebar(&mut self, ui: &mut egui::Ui, fold: f32) {
        ui.add_space(10.0);
        self.device_block(ui, fold);
        ui.add_space(14.0);
        let ready = self.keyboard_ready();
        ui.spacing_mut().item_spacing.y = 3.0;
        if ready {
            for page in Page::MAIN {
                let selected = self.page == page;
                if theme::nav_item(ui, selected, true, page.icon(), page.label(), fold).clicked() {
                    self.page = page;
                }
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(12.0);
            let footer: &[Page] = if ready {
                &[Page::Report, Page::Updates]
            } else {
                &[Page::Report]
            };
            let badge = self.update_available();
            for &page in footer {
                let selected = self.page == page;
                let item = theme::nav_item(ui, selected, true, page.icon(), page.label(), fold);
                if page == Page::Updates && badge {
                    // Right end of the item; collapsed, on the icon's corner.
                    let open = egui::pos2(item.rect.right() - 16.0, item.rect.center().y);
                    let folded = egui::pos2(item.rect.left() + 29.0, item.rect.top() + 10.0);
                    let at = open.lerp(folded, fold);
                    ui.painter().circle_filled(at, 4.0, theme::accent());
                }
                if item.clicked() {
                    self.page = page;
                }
            }
            ui.add_space(4.0);
            let line = Vec2::new(ui.available_width(), 1.0);
            let (rect, _) = ui.allocate_exact_size(line, Sense::hover());
            ui.painter()
                .rect_filled(rect.shrink2(Vec2::new(6.0, 0.0)), 0.0, theme::raised());
        });
    }

    /// Title bar, in place of Windows': brand, drag area and the three buttons.
    fn title_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

        let drag = ui.interact(
            rect,
            egui::Id::unique("janela_arrastar"),
            Sense::click_and_drag(),
        );
        if drag.double_clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) && self.edge.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        self.menu_button(ui, rect);
        let p = ui.painter();
        let name = p.text(
            egui::pos2(rect.left() + 52.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            "GMK87",
            theme::legend(17.0),
            theme::text(),
        );
        let tag = if self.conn == Conn::Simulated {
            t("SCREEN · SIMULADO")
        } else {
            "SCREEN"
        };
        p.text(
            egui::pos2(name.right() + 7.0, rect.center().y + 1.0),
            egui::Align2::LEFT_CENTER,
            tag,
            theme::legend(11.5),
            theme::muted(),
        );

        let size = if maximized {
            Icon::Restore
        } else {
            Icon::Maximize
        };
        let buttons = [
            (Icon::Close, t("Fechar")),
            (size, t("Maximizar")),
            (Icon::Minimize, t("Minimizar")),
        ];
        let width = 46.0;
        for (i, (kind, label)) in buttons.into_iter().enumerate() {
            let right = rect.right() - width * i as f32;
            let r = egui::Rect::from_min_max(
                egui::pos2(right - width, rect.top()),
                egui::pos2(right, rect.bottom()),
            );
            let response = ui.interact(r, egui::Id::unique(("janela", i)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            let (fill, color) = match (response.hovered(), kind == Icon::Close) {
                (true, true) => (Color32::from_rgb(196, 43, 28), Color32::WHITE),
                (true, false) => (theme::raised(), theme::text()),
                _ => (Color32::TRANSPARENT, theme::muted()),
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
        let right = rect.right() - width * 3.0;
        let line = egui::Rect::from_center_size(
            egui::pos2(right - 3.0, rect.center().y),
            Vec2::new(1.0, 16.0),
        );
        ui.painter().rect_filled(line, 0.0, theme::line());
        self.title_tools(ui, rect, right - 6.0);
    }

    /// Whether the sidebar shows only the icons: the user's choice or, in a narrow window,
    /// collapsed unless opened by hand.
    fn sidebar_folded(&self, ctx: &egui::Context) -> bool {
        if ctx.content_rect().width() < NARROW_WINDOW {
            !self.sidebar_peek
        } else {
            self.settings.sidebar_collapsed
        }
    }

    /// Button at the left of the title bar that collapses and expands the sidebar.
    fn menu_button(&mut self, ui: &mut egui::Ui, bar: egui::Rect) {
        let ctx = ui.ctx().clone();
        let r = egui::Rect::from_center_size(
            egui::pos2(bar.left() + 26.0, bar.center().y),
            Vec2::splat(30.0),
        );
        let response = ui.interact(r, egui::Id::unique("menu_lateral"), Sense::click());
        let p = ui.painter();
        if response.hovered() {
            p.rect_filled(r, 7.0, theme::raised());
        }
        let color = if response.hovered() {
            theme::text()
        } else {
            theme::muted()
        };
        let mark = egui::Rect::from_center_size(r.center(), Vec2::splat(15.0));
        theme::icon(p, mark, Icon::Menu, color);
        let folded = self.sidebar_folded(&ctx);
        let tip = if folded {
            t("Expandir menu")
        } else {
            t("Recolher menu")
        };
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

    /// Settings, language and theme, in the title bar, to the left of its buttons.
    fn title_tools(&mut self, ui: &mut egui::Ui, rect: egui::Rect, right: f32) {
        let light = theme::is_light();
        let tools = [
            (if light { Icon::Light } else { Icon::Moon }, 0),
            (Icon::Globe, 1),
            (Icon::Gear, 2),
        ];
        let mut x = right - 6.0;
        for (kind, which) in tools {
            let r = egui::Rect::from_center_size(
                egui::pos2(x - 16.0, rect.center().y),
                Vec2::splat(30.0),
            );
            x -= 34.0;
            let response = ui.interact(r, egui::Id::unique(("ferramenta", which)), Sense::click());
            let on = which == 2 && self.page == Page::Settings;
            let p = ui.painter();
            if response.hovered() || on {
                p.rect_filled(r, 7.0, theme::raised());
            }
            let color = if response.hovered() || on {
                theme::text()
            } else {
                theme::muted()
            };
            let mark = egui::Rect::from_center_size(r.center(), Vec2::splat(15.0));
            theme::icon(p, mark, kind, color);
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            match which {
                0 => {
                    let tip = if light {
                        crate::i18n::t("Tema escuro")
                    } else {
                        crate::i18n::t("Tema claro")
                    };
                    if response.on_hover_text(tip).clicked() {
                        self.settings.appearance.mode = if light {
                            theme::ThemeMode::Dark
                        } else {
                            theme::ThemeMode::Light
                        };
                        self.save_settings();
                    }
                }
                1 => {
                    let current = self.settings.language;
                    let mut chosen = None;
                    egui::Popup::menu(&response).show(|ui| {
                        ui.set_min_width(150.0);
                        for lang in crate::i18n::Language::ALL {
                            let text = format!("{}   {}", lang.code(), lang.native());
                            if ui.selectable_label(lang == current, text).clicked() {
                                chosen = Some(lang);
                            }
                        }
                    });
                    response.on_hover_text(crate::i18n::t("Idioma"));
                    if let Some(lang) = chosen.filter(|l| *l != current) {
                        self.settings.language = lang;
                        self.save_settings();
                    }
                }
                _ => {
                    if response
                        .on_hover_text(crate::i18n::t("Configurações"))
                        .clicked()
                    {
                        self.page = Page::Settings;
                    }
                }
            }
        }
    }

    /// Window edge under the cursor: without the Windows frame, the app handles resizing itself.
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

    /// Resize cursor and the start of the resize (after the other controls).
    fn resize_window(&self, ctx: &egui::Context) {
        if let Some((dir, cursor)) = self.edge {
            ctx.set_cursor_icon(cursor);
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    }

    /// How the keyboard is connected, when it is.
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

    /// Device card, at the top of the sidebar: the connection icon (USB, 2.4 GHz or Bluetooth),
    /// the battery and the name. Opens the device picker.
    fn device_block(&mut self, ui: &mut egui::Ui, fold: f32) {
        let (color, text, hint) = self.connection();
        let name = match (&self.conn, self.settings.device) {
            (Conn::Simulated, _) => t("GMK87 simulado").to_string(),
            (_, Some(d)) if self.keyboard_ready() => {
                format!("{:04X}:{:04X}", d.vendor_id, d.product_id)
            }
            (Conn::Bluetooth, _) => "Zuoya GMK87".to_string(),
            _ if self.keyboard_ready() => "Zuoya GMK87".to_string(),
            _ => t("Nenhum teclado").to_string(),
        };
        let link = self.link();
        // With v9 the keyboard reports whether it is charging; before that, on the cable, assume it is.
        let charging = match self.battery {
            Some(b) => b.charge == gmk87_proto::project_store::Charge::Charging,
            None => link == Some(Icon::Usb),
        };
        let size = Vec2::new(ui.available_width(), 56.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let p = ui.painter();
        let fill = if response.hovered() {
            theme::raised()
        } else {
            theme::panel()
        };
        p.rect_filled(rect, 8.0, fill);
        let mut battery_note = String::new();
        if fold > 0.5 {
            // Collapsed: the connection icon and, below it, the battery, without text.
            let cx = rect.center().x;
            match link {
                Some(icon) => {
                    let mark = egui::Rect::from_center_size(
                        egui::pos2(cx, rect.top() + 20.0),
                        Vec2::splat(15.0),
                    );
                    theme::icon(p, mark, icon, color);
                    let at = egui::pos2(cx - 12.0, rect.top() + 40.0);
                    let percent = self.battery.map(|b| b.percent);
                    battery_note = battery(p, at, percent, charging, false);
                }
                None => theme::dot(p, rect.center(), color),
            }
        } else {
            let top = rect.top() + 18.0;
            match link {
                Some(icon) => {
                    // Connection icon, in the status color (orange: receiver not answering).
                    let mark = egui::Rect::from_center_size(
                        egui::pos2(rect.left() + 19.0, top),
                        Vec2::splat(14.0),
                    );
                    theme::icon(p, mark, icon, color);
                    let at = egui::pos2(rect.left() + 34.0, top);
                    let percent = self.battery.map(|b| b.percent);
                    battery_note = battery(p, at, percent, charging, true);
                }
                None => {
                    theme::dot(p, egui::pos2(rect.left() + 16.0, top), color);
                    p.text(
                        egui::pos2(rect.left() + 26.0, top),
                        egui::Align2::LEFT_CENTER,
                        text,
                        egui::FontId::proportional(12.0),
                        theme::muted(),
                    );
                }
            }
            p.text(
                egui::pos2(rect.left() + 12.0, rect.top() + 39.0),
                egui::Align2::LEFT_CENTER,
                &name,
                egui::FontId::proportional(14.5),
                theme::text(),
            );
            let chevron = egui::Rect::from_center_size(
                egui::pos2(rect.right() - 18.0, rect.center().y),
                Vec2::splat(14.0),
            );
            theme::icon(p, chevron, Icon::Chevron, theme::muted());
            if self.busy.is_some() && !self.uploading() {
                let spin = egui::Rect::from_center_size(
                    egui::pos2(rect.right() - 40.0, rect.center().y),
                    Vec2::splat(14.0),
                );
                ui.put(spin, egui::Spinner::new().size(12.0));
            }
        }
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut tip = vec![text.to_string()];
        if !battery_note.is_empty() {
            tip.push(battery_note);
        }
        if !hint.is_empty() {
            tip.push(hint);
        }
        tip.push(t("Clique para escolher o dispositivo.").to_string());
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

    /// Window listing the connected HID devices, to use one as the keyboard.
    fn device_dialog(&mut self, ctx: &egui::Context) {
        if !self.device_picker {
            return;
        }
        let current: Option<DeviceId> = self.settings.device.map(Into::into);
        let mut choice: Option<Option<DeviceId>> = None;
        let mut refresh = false;
        let modal = egui::Modal::new(egui::Id::unique("device_picker")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading(t("Selecionar dispositivo"));
            ui.label(
                RichText::new(t(
                    "Use quando o teclado está ligado mas o app não o reconhece sozinho (outra \
                     revisão, outro receptor). O app só fala com o aparelho escolhido.",
                ))
                .color(theme::muted()),
            );
            ui.add_space(8.0);
            let auto = theme::row().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.strong(t("Automático"));
                        ui.label(
                            RichText::new(t("Procura o GMK87 pelo cabo ou pelo receptor 2.4 GHz."))
                                .small()
                                .color(theme::muted()),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if current.is_none() {
                            ui.label(RichText::new(t("em uso")).color(theme::green()));
                            false
                        } else {
                            ui.button(t("Usar")).clicked()
                        }
                    })
                    .inner
                })
                .inner
            });
            if auto.inner {
                choice = Some(None);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.all_devices, t("Mostrar todos os aparelhos HID"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    refresh = ui.button(t("Atualizar lista")).clicked();
                });
            });
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| match &self.devices {
                    None => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(t("Procurando aparelhos…"));
                        });
                    }
                    Some(Err(e)) => {
                        ui.colored_label(red(), tr!("Não deu para listar: {erro}", erro = e));
                    }
                    Some(Ok(list)) => {
                        let shown: Vec<&DeviceSummary> = list
                            .iter()
                            .filter(|d| self.all_devices || d.is_candidate())
                            .collect();
                        if shown.is_empty() {
                            ui.label(
                                RichText::new(t(
                                    "Nenhum aparelho parecido com o teclado. Marque \"Mostrar \
                                     todos\" para ver o resto.",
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
                                            tags.push(t("interface da tela").into());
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
                                                ui.label(RichText::new(t("em uso")).color(green()));
                                            } else if ui
                                                .add_enabled(
                                                    d.via || d.config,
                                                    egui::Button::new(t("Usar")),
                                                )
                                                .on_disabled_hover_text(t(
                                                    "Sem interface que o app saiba usar",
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
                ui.button(t("Fechar")).clicked()
            })
            .inner
        });
        if refresh {
            self.devices = None;
            self.worker.send(Request::ListDevices);
        }
        if let Some(device) = choice {
            self.use_device(device);
        } else if modal.inner || modal.should_close() {
            self.device_picker = false;
        }
    }

    /// No recognized keyboard: no settings, only a prompt to connect or pick the device, in the
    /// middle of the window.
    fn no_keyboard(&mut self, ui: &mut egui::Ui) {
        let (title, text) = match &self.conn {
            Conn::Unknown => (t("Procurando o teclado…"), String::new()),
            Conn::Receiver => (
                t("Teclado dormindo?"),
                t("O receptor 2.4 GHz está ligado, mas o teclado não respondeu. Aperte uma tecla \
                 para acordá-lo, ou ligue o cabo USB.")
                .into(),
            ),
            Conn::Unsupported => (
                t("Teclado não reconhecido"),
                t("Há um aparelho ligado, mas sem a interface de configuração. Use o cabo USB ou \
                 escolha o aparelho certo na lista.")
                .into(),
            ),
            Conn::Error(e) => (t("Erro ao procurar aparelhos"), e.clone()),
            Conn::Bluetooth => (
                t("Conectado pelo Bluetooth"),
                t("O teclado funciona pelo Bluetooth, mas o app só consegue configurá-lo pelo cabo USB ou pelo receptor 2.4 GHz. Ligue um dos dois para continuar.")
                .into(),
            ),
            _ => (
                t("Nenhum teclado encontrado"),
                t("Ligue o GMK87 pelo cabo USB ou pelo receptor 2.4 GHz. Se ele estiver ligado e \
                 mesmo assim não aparecer, escolha o aparelho na lista.")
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
                                "Usando o aparelho escolhido {id}.",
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
                            .add(theme::primary(t("Selecionar dispositivo")))
                            .clicked()
                        {
                            self.open_device_picker();
                        }
                        if self.settings.device.is_some()
                            && ui.button(t("Voltar ao automático")).clicked()
                        {
                            self.use_device(None);
                        }
                    });
                });
            });
        });
    }

    /// Short explanation of the open page (and tab).
    /// Page title and, below, its tabs.
    fn page_header(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(self.page.label()).font(theme::legend(22.0)));
        ui.add_space(4.0);
        match self.page {
            Page::Screens => theme::tabs(
                ui,
                &mut self.screen_tab,
                &[
                    (ScreenTab::List, t("Telas")),
                    (ScreenTab::Clocks, t("Relógios")),
                ],
            ),
            Page::Settings => theme::tabs(
                ui,
                &mut self.settings_tab,
                &[
                    (SettingsTab::Keyboard, t("Teclado")),
                    (SettingsTab::App, t("App")),
                ],
            ),
            Page::Extras => theme::tabs(
                ui,
                &mut self.extras_tab,
                &[
                    (ExtrasTab::KeyTest, t("Testar o teclado")),
                    (ExtrasTab::Typing, "Typing test"),
                    (ExtrasTab::Games, t("Minigames")),
                ],
            ),
            Page::Lights
            | Page::Keys
            | Page::Hooks
            | Page::Macros
            | Page::Profiles
            | Page::Updates
            | Page::Report => {}
        }
        ui.add_space(6.0);
    }

    /// Keyboard card: what it is showing now, the screen commands and the upload.
    fn keyboard_card(&mut self, ui: &mut egui::Ui, total: usize) {
        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.send_button(ui, total);
                    ui.add_space(8.0);
                    let wrap =
                        egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true);
                    ui.with_layout(wrap, |ui| self.show_now(ui));
                });
            });
            if self.busy.as_ref().is_some_and(|b| b.what == UPLOAD) {
                ui.add_space(6.0);
                self.progress_bar(ui);
            }
        });
    }

    /// What the keyboard is showing now, and the screen commands.
    fn show_now(&mut self, ui: &mut egui::Ui) {
        {
            let can_show = self.can_show();
            ui.label(t("Mostrar agora"));
            let screens = (0..self.layout.screens.len() as u8).map(Target::Screen);
            for target in std::iter::once(Target::Clock).chain(screens) {
                let text = self.layout.target_label(target);
                let button = egui::Button::selectable(self.current == Some(target), text);
                if ui.add_enabled(can_show, button).clicked() {
                    self.worker.send(Request::Show(target));
                }
            }
            ui.separator();
            if ui
                .add_enabled(
                    self.can_sync_time(),
                    egui::Button::new(t("Sincronizar hora")),
                )
                .on_hover_text(t("Grava a hora do computador no teclado"))
                .on_disabled_hover_text(t(
                    "Pelo cabo com o firmware de fábrica, ou com o firmware do projeto v8 (também \
                     sem fio)",
                ))
                .clicked()
            {
                self.worker.send(Request::SyncTime);
            }
            if ui
                .add_enabled(can_show, egui::Button::new(t("Ler de novo")))
                .clicked()
            {
                self.worker.send(Request::Refresh);
            }
        }
    }

    /// Image currently on the keyboard's screen, if the app knows it.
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

    /// The drawn keyboard, on the pages where it is the control.
    fn keyboard_view(&mut self, ui: &mut egui::Ui) {
        // The tabs of the page sit centered above the drawing.
        match self.page {
            Page::Lights => theme::tabs_centered(
                ui,
                &mut self.lights_tab,
                &[
                    (LightsTab::Animations, t("Animações")),
                    (LightsTab::Side, "LED"),
                ],
            ),
            _ => {
                // Keyboard, Fn layer and macros; on the macros tab the layer is picked in the card.
                let before = if self.keys_macros { 2 } else { self.layer };
                let mut tab = before;
                theme::tabs_centered(
                    ui,
                    &mut tab,
                    &[(0, t("Teclado")), (1, t("Camada FN")), (2, t("Macros"))],
                );
                if tab != before {
                    self.keys_macros = tab == 2;
                    if tab < 2 {
                        self.layer = tab;
                    }
                    self.remap_target = None;
                }
            }
        }
        ui.add_space(8.0);
        // Leaves room for the controls below.
        // Smaller than the page: the keyboard is a reference, the settings stay in view.
        let room = ui.ctx().content_rect().height() * 0.36;
        let width = (ui.available_width() * 0.78)
            .min(860.0)
            .min(room / board::height_for(1.0));
        let keys = self.page == Page::Keys;
        let (lights, layer) = (self.light_colors(), self.layer);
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
                color: self.settings.board_color,
                knob_turn: self.key_test.knob_angle,
                screen: self.screen_texture(),
                clock: chrono::Local::now().format("%H:%M").to_string(),
                side: (!keys).then(|| self.side_color()),
            };
            ui.vertical_centered(|ui| board::show(ui, width, &view))
                .inner
        };
        if touch.screen {
            self.go_screens();
        } else if keys {
            self.keys_touch(&touch);
        } else {
            self.lights_touch(&touch);
        }
    }

    /// Sends and saves lights and keys, without a message for every pixel dragged.
    fn drive_keyboard(&mut self, ctx: &egui::Context) {
        if self.keyboard_dirty && self.keyboard_sent.elapsed() >= KEYBOARD_INTERVAL {
            self.keyboard_dirty = false;
            self.keyboard_unsaved = true;
            self.keyboard_sent = Instant::now();
            // During the key test, the test's lights; afterwards, the user's.
            let settings = Box::new(
                self.keyboard_override
                    .clone()
                    .unwrap_or_else(|| self.settings.keyboard.clone()),
            );
            self.worker.send(Request::Keyboard(settings));
        }
        if self.keyboard_unsaved && !ctx.input(|i| i.pointer.any_down()) {
            self.keyboard_unsaved = false;
            self.sync_active_profile();
            if let Err(e) = self.settings.save() {
                self.keyboard_error =
                    Some(tr!("não deu para salvar a configuração: {erro}", erro = e));
            }
        }
        if self.keyboard_dirty || self.keyboard_unsaved {
            ctx.request_repaint_after(KEYBOARD_INTERVAL);
        }
    }

    /// "Send to keyboard": the reason it may be unavailable goes in the tooltip.
    fn send_button(&mut self, ui: &mut egui::Ui, total: usize) {
        let over = total > MAX_TOTAL_FRAMES;
        let loading = self.drafts.iter().any(|d| d.slot.is_loading());
        let broken = self.drafts.iter().any(|d| d.slot.error().is_some());
        let ready = self.can_upload() && !over && !loading && !broken && !self.drafts.is_empty();
        let button = theme::primary(t("Enviar para o teclado")).min_size(Vec2::new(180.0, 34.0));
        let project = matches!(self.conn, Conn::Project { upload: true, .. });
        let hint = if matches!(self.conn, Conn::Project { upload: false, .. }) {
            t("Esta versão do firmware do projeto só troca de tela").to_string()
        } else if !project && !self.online() {
            t("Conecte o teclado pelo cabo USB").to_string()
        } else if self.drafts.is_empty() {
            t("Adicione pelo menos uma tela").to_string()
        } else if over {
            tr!(
                "As telas somam {total} quadros; o teclado guarda {max}. Tire telas ou reduza os GIFs.",
                total = total,
                max = MAX_TOTAL_FRAMES
            )
        } else if broken {
            t("Troque ou remova a tela com erro").to_string()
        } else if loading {
            t("Esperando as imagens carregarem").to_string()
        } else {
            t("Apaga as telas do teclado e grava as desta lista").to_string()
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

    /// Progress of what cannot be interrupted (upload, clock, backup, firmware).
    fn progress_bar(&mut self, ui: &mut egui::Ui) {
        let Some(busy) = self.busy.as_ref().filter(|_| self.uploading()) else {
            return;
        };
        let action = match busy.what.as_str() {
            CLOCK_WRITE => t("Gravando o relógio"),
            BACKUP => t("Lendo o chip"),
            FLASH => t("Gravando o firmware"),
            _ => t("Enviando quadros"),
        };
        let secs = busy.started.elapsed().as_secs_f32();
        let (fraction, text) = match busy.progress {
            None => (
                0.0,
                tr!(
                    "Apagando a memória do teclado… {secs} s (não desconecte o teclado)",
                    secs = format!("{secs:.0}")
                ),
            ),
            Some(p) => {
                let f = p.fraction();
                let rest = if f > 0.01 {
                    tr!(
                        " · faltam ~{secs} s",
                        secs = format!("{:.0}", secs / f * (1.0 - f))
                    )
                } else {
                    String::new()
                };
                (
                    f,
                    tr!(
                        "{action}: {pct}%{rest} (não desconecte o teclado)",
                        action = action,
                        pct = format!("{:.0}", f * 100.0),
                        rest = rest
                    ),
                )
            }
        };
        ui.add(egui::ProgressBar::new(fraction).text(text).animate(true));
    }

    /// Result of the last request, as a notice in the corner: disappears on its own if it succeeded.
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
        egui::Area::new(egui::Id::unique("aviso"))
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-20.0, -20.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                theme::card()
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
        let modal = egui::Modal::new(egui::Id::unique("confirm_upload")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(t("Enviar para o teclado?"));
            ui.add_space(6.0);
            ui.label(t(
                "O envio apaga todas as imagens que estão no teclado. Ele não deixa ler essas \
                 imagens de volta, então elas não podem ser recuperadas de lá.",
            ));
            ui.label(if project {
                tr!(
                    "{n} tela(s), {total} quadros. Só os que mudaram são regravados, cerca de 1 s \
                     cada (fotos, uns 10 s); não desligue o teclado nesse tempo.",
                    n = self.drafts.len(),
                    total = total
                )
            } else {
                tr!(
                    "{n} tela(s), {total} quadros. Leva cerca de {secs} s; não desconecte o teclado \
                     nesse tempo.",
                    n = self.drafts.len(),
                    total = total,
                    secs = format!("{:.0}", total as f32 * UPLOAD_SECS_PER_FRAME)
                )
            });
            if simulated {
                ui.colored_label(blue(), t("Modo simulado: nada é gravado de verdade."));
            }
            ui.add_space(8.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                if ui.add(theme::primary(t("Apagar e enviar"))).clicked() {
                    choice = Some(true);
                }
                if ui.button(t("Cancelar")).clicked() {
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

    /// Is there anything that only works while the app is open? Then closing the window only hides it.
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
                text: t("Espere o envio terminar antes de fechar.").into(),
            });
        } else if self.tray.is_some()
            && self.owns_pipe
            && self.needs_background()
            && !self.quit.load(Ordering::SeqCst)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            tracing::info!("janela escondida; o app continua na bandeja");
        }
    }
}

impl eframe::App for GmkApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        theme::sync(&ctx, self.settings.appearance);
        crate::i18n::sync(&ctx, self.settings.language);
        if let Some(tray) = &mut self.tray {
            tray.sync_language();
        }
        self.poll_events(&ctx);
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

        let space = |x, y| egui::Margin::symmetric(x, y);
        let ready = self.keyboard_ready();
        let locked = self.page.needs_keyboard() && !ready;
        self.entered();
        let list = ready && self.page == Page::Screens && self.screen_tab == ScreenTab::List;
        let board = ready && (self.page == Page::Lights || self.page == Page::Keys);
        self.find_edge(&ctx);
        self.sync_key_hook(&ctx);
        self.sync_game(&ctx);
        egui::Panel::top("janela")
            .frame(egui::Frame::new().fill(theme::sidebar()))
            .exact_size(TITLE_HEIGHT)
            .resizable(false)
            .show_separator_line(false)
            .show(ui, |ui| self.title_bar(ui));
        if ctx.content_rect().width() >= NARROW_WINDOW {
            self.sidebar_peek = false;
        }
        let folded = self.sidebar_folded(&ctx);
        let fold = ctx.animate_bool_with_time(egui::Id::unique("menu_recolhido"), folded, 0.18);
        let fold = fold * fold * (3.0 - 2.0 * fold);
        egui::Panel::left("nav")
            .frame(
                egui::Frame::new()
                    .fill(theme::sidebar())
                    .inner_margin(space(12, 0)),
            )
            .resizable(false)
            .exact_size(SIDEBAR_WIDTH + (SIDEBAR_FOLDED - SIDEBAR_WIDTH) * fold)
            .show_separator_line(false)
            .show(ui, |ui| self.sidebar(ui, fold));
        let bar = egui::Frame::new().fill(theme::sidebar());
        // Screen upload: the progress is shown in the Screens page card.
        let shown_in_card = list && self.busy.as_ref().is_some_and(|b| b.what == UPLOAD);
        if self.uploading() && !shown_in_card {
            egui::Panel::bottom("andamento")
                .frame(bar.inner_margin(space(24, 8)))
                .show_separator_line(false)
                .show(ui, |ui| self.progress_bar(ui));
        }
        // The profile being edited, on the pages that change what a profile stores.
        if !locked && matches!(self.page, Page::Lights | Page::Keys) {
            egui::Panel::bottom("perfil")
                .frame(bar.inner_margin(space(24, 8)))
                .show_separator_line(false)
                .show(ui, |ui| self.profile_footer(ui));
        }
        let back = egui::Frame::new().fill(theme::bg());
        if !locked {
            egui::Panel::top("titulo")
                .frame(back.inner_margin(egui::Margin {
                    left: 24,
                    right: 24,
                    top: 16,
                    bottom: 4,
                }))
                .show_separator_line(false)
                .show(ui, |ui| self.page_header(ui));
        }
        if board {
            egui::Panel::top("teclado")
                .frame(back.inner_margin(space(24, 10)))
                .show_separator_line(false)
                .show(ui, |ui| self.keyboard_view(ui));
        }
        self.library_rect = None;
        if list {
            egui::Panel::right("library")
                .frame(egui::Frame::new().fill(theme::sidebar()).inner_margin(12.0))
                .resizable(true)
                .default_size(230.0)
                .show(ui, |ui| self.library_panel(ui, &ctx));
        }
        let page = back.inner_margin(space(24, 10));
        egui::CentralPanel::default().frame(page).show(ui, |ui| {
            if locked {
                self.no_keyboard(ui);
                return;
            }
            // These pages fill the window and scroll inside: the lighting card down to the
            // footer, the hook store under its settings panel.
            match self.page {
                Page::Lights => return self.lights_page(ui),
                Page::Keys => return self.keys_page(ui),
                Page::Hooks => return self.hooks_page(ui, &ctx),
                _ => {}
            }
            if self.page.fixed() {
                // Information and settings: everything in view, no scrolling.
                match self.page {
                    Page::Updates => self.updates_page(ui),
                    Page::Report => self.report_page(ui),
                    _ => match self.settings_tab {
                        SettingsTab::Keyboard => self.settings_keyboard(ui),
                        SettingsTab::App => self.settings_app(ui),
                    },
                }
                return;
            }
            let id = (self.page, self.screen_tab, self.settings_tab);
            egui::ScrollArea::vertical()
                .id_salt(format!("{id:?}"))
                .auto_shrink([false, false])
                .show(ui, |ui| match self.page {
                    Page::Macros => self.macros_section(ui),
                    Page::Profiles => self.profiles_page(ui),
                    Page::Extras => self.extras_page(ui, &ctx),
                    Page::Screens => match self.screen_tab {
                        ScreenTab::List => {
                            self.keyboard_card(ui, total);
                            ui.add_space(10.0);
                            self.screens_page(ui, &ctx);
                            ui.add_space(14.0);
                            theme::section(
                                ui,
                                t("Atalhos"),
                                t("combinações que trocam a tela, com qualquer programa em foco"),
                            );
                            self.shortcuts_page(ui);
                        }
                        ScreenTab::Clocks => self.clocks_page(ui, &ctx),
                    },
                    Page::Lights
                    | Page::Keys
                    | Page::Hooks
                    | Page::Updates
                    | Page::Report
                    | Page::Settings => {}
                });
        });

        self.device_dialog(&ctx);
        self.clock_confirm_dialog(&ctx);
        self.flash_confirm_dialog(&ctx);
        self.reset_dialog(&ctx);
        self.confirm_dialog(&ctx, total);
        self.editor_dialog(&ctx);
        self.remap_dialog(&ctx);
        self.toast(&ctx);
        self.drive_keyboard(&ctx);
        self.resize_window(&ctx);

        // Animates the previews and updates the upload time.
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

/// Texture with crisp pixels when scaled up, like the keyboard's screen.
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

/// Battery drawn from `at` (left center): the outline, the level and the %, or the charging
/// bolt. Returns the explanation for the tooltip.
fn battery(
    p: &egui::Painter,
    at: egui::Pos2,
    percent: Option<u8>,
    charging: bool,
    show_label: bool,
) -> String {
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
        // Bolt in the middle of the battery.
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
        (None, true) => t("carregando").to_string(),
        (None, false) => String::new(),
    };
    if show_label && !label.is_empty() {
        p.text(
            egui::pos2(nub.right() + 6.0, at.y),
            egui::Align2::LEFT_CENTER,
            &label,
            egui::FontId::proportional(12.0),
            if charging { green() } else { theme::muted() },
        );
    }
    match (percent, charging) {
        (Some(n), true) => tr!("Bateria em {n}%, carregando pelo cabo", n = n),
        (Some(n), false) => tr!("Bateria em {n}%", n = n),
        (None, true) => t("Carregando pelo cabo").to_string(),
        (None, false) => t("O teclado ainda não informa o nível da bateria").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_names_old_and_new_open_the_same_pages() {
        let page = |n| route(n).map(|r| r.0);
        assert_eq!(page("Iluminação"), Some(Page::Lights));
        assert_eq!(page("luzes"), Some(Page::Lights));
        assert_eq!(page("remapeamento"), Some(Page::Keys));
        assert_eq!(page("teclas"), Some(Page::Keys));
        assert_eq!(page("tela"), Some(Page::Screens));
        assert_eq!(page("atalhos"), Some(Page::Screens));
        assert_eq!(page("hooks"), Some(Page::Hooks));
        assert_eq!(page("claude code"), Some(Page::Hooks));
        assert_eq!(page("não existe"), None);
    }
}
