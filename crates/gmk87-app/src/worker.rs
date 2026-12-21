//! Thread that talks to the keyboard. The UI only sends requests and receives events, so it
//! never freezes waiting on USB.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use chrono::Local;
use gmk87_proto::lighting::{self, Lighting, Rgb, SideLight, LEDS, MAX_BRIGHTNESS, PER_KEY};
use gmk87_proto::mock::SimulatedKeyboard;
use gmk87_proto::project_store::{self, macros, Banks, Features2};
use gmk87_proto::project_upload::{upload_frames, FrameWrite};
use gmk87_proto::upload::{Progress, UploadRequest};
use gmk87_proto::via::read_backup;
use gmk87_proto::{
    list_interfaces, open_keyboard_on, open_project_on, project, summarize, Animation, Config,
    DeviceId, DeviceState, DeviceSummary, DisplayMode, Error, Keyboard, ListFilter, Packet,
    Transport, DEFAULT_FRAME_DELAY_MS, MAX_TOTAL_FRAMES, MAX_WRITABLE_REVISION, MIN_FRAME_DELAY_MS,
    PRODUCT_ID,
};
use tracing::{debug, info, warn};

use crate::autoswitch::{AutoSwitch, Poll};
use crate::claude::{AppSettings, ClaudeSettings, ClaudeState};
use crate::i18n::{t, t_dyn};
use crate::keyboard_settings::{KeyboardSettings, Plan, Remap};
use crate::screens::{Layout, ScreenKind, Target};
use crate::sent::{frame_data, layout_of, Screen, Sent, Stored};
use crate::shortcuts::Action;
use crate::status::{self, Usage};
use crate::tr;

/// How often to look for the keyboard when nothing is going on.
const PROBE_INTERVAL: Duration = Duration::from_secs(2);
/// How often to read the battery (v9).
const BATTERY_INTERVAL: Duration = Duration::from_secs(60);

/// Interval between "are you the project firmware?" queries when the keyboard does not answer.
const IDENTIFY_INTERVAL: Duration = Duration::from_secs(10);

/// After this long without talking to the wireless keyboard, check the screen before trusting it:
/// the keyboard may have power-cycled and gone back to its initial configuration. Only done when
/// a Claude state arrives, so the keyboard is not kept from sleeping.
const PROJECT_STALE: Duration = Duration::from_secs(15);

/// Wait after the last change before saving the settings to the keyboard (v8).
const SAVE_AFTER: Duration = Duration::from_secs(4);

/// After the keyboard hotkey, automatic switches wait this long.
const HOTKEY_HOLD: Duration = Duration::from_secs(30);

/// Request from the UI.
pub enum Request {
    /// Reads information and configuration.
    Refresh,
    SyncTime,
    Show(Target),
    Upload(Box<UploadJob>),
    /// State coming from the Claude Code hooks (`hook` is the originating event, for the log).
    Claude {
        state: ClaudeState,
        hook: Option<String>,
    },
    /// New integration settings.
    ClaudeSettings(ClaudeSettings),
    /// New status line numbers.
    Usage(Usage),
    /// Send the status screen now (UI button).
    StatusNow,
    /// Global hotkey.
    Shortcut(Action),
    /// Chosen lights and keys; only what changed goes to the keyboard.
    Keyboard(Box<KeyboardSettings>),
    ReadKeys,
    /// Lists the HID devices, for the user to choose from.
    ListDevices,
    /// Uses this device as the keyboard (`None`: go back to finding the GMK87 on its own).
    UseDevice(Option<DeviceId>),
    /// Rewrites the system graphics (pages 0-3) with this copy: the keyboard clock.
    WriteClock(Vec<u8>),
    /// Reads the chip and saves a backup on the computer.
    Backup,
    /// Writes the macro buffer to RAM (v8) and saves it.
    WriteMacros(Vec<u8>),
    /// Reads the state of the firmware banks (v8).
    Banks,
    /// Writes a firmware through the updater (cable, v8 confirmed, backup done).
    FlashFirmware(Vec<u8>),
    /// The image under test becomes permanent (`true`), or the keyboard returns to the previous
    /// one on power-cycle.
    Confirm(bool),
    /// Writes a firmware starting from the factory V0105, like the `flasher` tool: the first
    /// v8 installation, after going back to the factory firmware and power-cycling the keyboard.
    FlashFromFactory(Vec<u8>),
    /// Minigame frame (palette indices of [`crate::minigame`]); only the latest one counts. The
    /// first one opens the video session.
    GameFrame(Vec<u8>),
    /// The minigame closed: gives the screen back to its animation.
    GameEnd,
    /// Frame of a live screen of a hook (now playing), as indices of [`crate::nowplaying`]'s
    /// palette. The minigame has priority, and a Claude Code event pauses it for a while.
    LiveFrame(Vec<u8>),
    /// The live screen has nothing to show: the screen goes back to its animation.
    LiveEnd,
}

/// Who is using the video: the minigame or a hook's live screen. Each has its palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VideoOwner {
    Game,
    Live,
}

/// Where the minigame is showing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameScreen {
    /// On the keyboard's screen (and in the window).
    OnKeyboard,
    /// Only in the window: this connection has no video.
    WindowOnly,
    /// Stopped for a while: the keyboard went back to its animation until the game continues.
    Idle,
    /// The video failed; it tries again in a moment.
    Failed(String),
}

/// Most block packets per minigame frame; the rest goes in the next ones.
const GAME_BUDGET: usize = 30;
/// With no new frame for this long, shows the same one again: after 10 s without packets the
/// keyboard goes back to its animation.
const GAME_KEEPALIVE: Duration = Duration::from_secs(3);
/// Wait before trying to open the video again.
const GAME_RETRY: Duration = Duration::from_secs(2);
/// With no new frame for this long (game paused, window hidden), the screen goes back to its
/// animation; the next frame opens the video again.
const GAME_IDLE: Duration = Duration::from_secs(30);

/// A Claude Code event pauses the live screen this long, so its screen shows.
const LIVE_HOLD: Duration = Duration::from_secs(10);

/// Open video session of the minigame.
struct GameLink {
    video: gmk87_proto::video::Video<Box<dyn Transport>>,
    /// Whose palette the keyboard has now.
    palette: VideoOwner,
    sent_at: Instant,
    /// Last new frame from the window.
    fed_at: Instant,
}

/// Everything an upload needs, already converted. Rewrites all the keyboard's screens.
pub struct UploadJob {
    pub screens: Vec<Screen>,
    /// What to show when done.
    pub show: Target,
}

/// Connection status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conn {
    /// Not probed yet.
    Unknown,
    /// Configuration interface present (USB cable).
    Connected,
    /// Only the 2.4G receiver is connected, and the keyboard did not answer as project firmware.
    Receiver,
    /// Project firmware: screen switching (and, on versions that support it, image upload) over
    /// 2.4G or the cable.
    Project {
        /// Project firmware version.
        version: u8,
        wireless: bool,
        upload: bool,
        /// Full lighting control, with per-key color.
        lights: bool,
        /// Video on the screen over the cable (v6): the minigames.
        video: bool,
        /// Immediate side LED control.
        side: bool,
        /// Rewrites the system graphics (the keyboard clock).
        system: bool,
        /// Reads the chip's flash and the image memory (backup).
        read_flash: bool,
        read_images: bool,
        /// v8 features: saved settings, time, macros, banks and A/B update.
        features2: Features2,
    },
    /// The keyboard is paired over Bluetooth: it shows up, but the app does not configure it
    /// that way.
    Bluetooth,
    /// There is a device from the manufacturer, but without the configuration interface.
    Unsupported,
    NotFound,
    Simulated,
    /// The HID device search failed.
    Error(String),
}

/// What the thread reports to the UI.
pub enum Event {
    Conn(Conn),
    State(DeviceState),
    Config(Config),
    /// Screens stored on the keyboard and which one is showing now.
    Layout(Layout, Option<Target>),
    /// An operation started.
    Started(String),
    Progress(Progress),
    Finished {
        what: String,
        elapsed: Duration,
    },
    Failed(String),
    /// Short text about the Claude Code integration (last state, switch done/postponed).
    Claude(String),
    /// New status line numbers.
    Usage(Usage),
    /// Short text about the status screen.
    Status(String),
    /// Lights the keyboard already had on connect.
    Lights(Lighting),
    /// Function of each key, per layer, the VIA protocol and the macro buffer.
    Keys {
        layers: Vec<Vec<u16>>,
        protocol: u16,
        macros: Vec<u8>,
    },
    /// Result of saving the settings to the keyboard (v8).
    SavedOnKeyboard(Result<String, String>),
    /// Battery read from the keyboard (v9); `None` when the connection does not report it.
    Battery(Option<gmk87_proto::project_store::Battery>),
    /// State of the firmware banks (v8).
    Banks(Result<Banks, String>),
    /// Result of the last lights and keys apply.
    Keyboard(Result<(), String>),
    /// Result of the last side LED apply.
    Side(Result<(), String>),
    /// Backup finished: the folder, or the error.
    BackupDone(Result<PathBuf, String>),
    /// Side LED the keyboard already had on connect (project firmware v7).
    SideLight(SideLight),
    /// Connected HID devices (response to [`Request::ListDevices`]).
    Devices(Result<Vec<DeviceSummary>, String>),
    /// Where the minigame is showing (sent when it changes).
    Game(GameScreen),
}

/// UI end: sends requests, receives events.
pub struct WorkerHandle {
    tx: Sender<Request>,
    pub events: Receiver<Event>,
}

impl WorkerHandle {
    /// Lets other threads (the pipe server) send requests directly, bypassing the window.
    pub fn sender(&self) -> Sender<Request> {
        self.tx.clone()
    }

    pub fn send(&self, request: Request) {
        if self.tx.send(request).is_err() {
            warn!("keyboard thread ended; request ignored");
        }
    }
}

/// Starts the thread. `notify` is called on every event (to redraw the window).
pub fn spawn(
    simulated: bool,
    absent: bool,
    settings: &AppSettings,
    notify: impl Fn() + Send + 'static,
) -> WorkerHandle {
    let (tx, rx) = mpsc::channel();
    let (etx, events) = mpsc::channel();
    let sent_dir = crate::sent::dir(simulated);
    let backend = if simulated {
        Backend::Sim(SlowTransport::new(simulated_keyboard(&sent_dir)))
    } else {
        Backend::Hid
    };
    let status_last = last_status_upload(&sent_dir);
    let (claude, keyboard) = (settings.claude.clone(), settings.keyboard.clone());
    let device = settings.device.map(DeviceId::from);
    thread::Builder::new()
        .name("gmk87-keyboard".into())
        .spawn(move || {
            Worker {
                backend,
                conn: Conn::Unknown,
                events: etx,
                notify: Box::new(notify),
                auto: AutoSwitch::new(claude),
                layout: Layout::default(),
                current: None,
                clock_tried: None,
                last_state: None,
                usage: None,
                status_last,
                sent_dir,
                plain: None,
                identified_at: None,
                project_io: None,
                keyboard,
                device,
                sim_absent: absent,
                applied: Applied::default(),
                keyboard_due: None,
                save_due: None,
                frame_due: None,
                game: None,
                game_frame: None,
                game_dirty: false,
                game_retry: None,
                game_screen: None,
                video_owner: VideoOwner::Game,
                live_hold: None,
            }
            .run(rx)
        })
        .expect("could not create the keyboard thread");
    WorkerHandle { tx, events }
}

/// Simulated keyboard that "remembers" the last upload, like the real one.
fn simulated_keyboard(sent_dir: &std::path::Path) -> SimulatedKeyboard {
    let mut sim = SimulatedKeyboard::default();
    if let Some((a, b)) = Sent::layout(sent_dir).and_then(|l| l.upload_counts()) {
        let mut config = Config::from_bytes(sim.config);
        config.set_frame_counts(a, b);
        config.set_display_mode(DisplayMode::Slot0);
        sim.config = *config.as_bytes();
    }
    sim
}

enum Backend {
    /// Opens the HID interface for each operation and closes it at the end.
    Hid,
    Sim(SlowTransport<SimulatedKeyboard>),
}

struct Worker {
    backend: Backend,
    conn: Conn,
    events: Sender<Event>,
    notify: Box<dyn Fn() + Send>,
    auto: AutoSwitch,
    /// Screens stored on the keyboard.
    layout: Layout,
    /// What the screen shows (and the step, if it is an app clock), per the last config.
    current: Option<(Target, u8)>,
    /// Last clock step attempted, to avoid repeating a write that failed.
    clock_tried: Option<(Target, u8)>,
    last_state: Option<ClaudeState>,
    /// Latest status line numbers.
    usage: Option<Usage>,
    /// Last status screen upload and the numbers it showed.
    status_last: Option<(Instant, Usage)>,
    /// Where the copy of the last upload lives.
    sent_dir: PathBuf,
    /// Connection on which the keyboard answered that it is **not** the project firmware.
    plain: Option<Conn>,
    /// Last identification query.
    identified_at: Option<Instant>,
    /// Last successful exchange with the project firmware.
    project_io: Option<Instant>,
    /// Lights and keys the user wants.
    keyboard: KeyboardSettings,
    /// Device picked by hand, when the GMK87 is not recognized on its own.
    device: Option<DeviceId>,
    /// Simulator with no keyboard attached, until the user picks a device (to test the UI).
    sim_absent: bool,
    applied: Applied,
    /// When to apply what changed.
    keyboard_due: Option<Instant>,
    /// When to save the settings to the keyboard (v8), once the user stops fiddling.
    save_due: Option<Instant>,
    /// Next frame of an effect drawn by the app (sound).
    frame_due: Option<Instant>,
    /// Minigame: the video session, the latest frame, whether it still has to go out, when to
    /// try opening the video again and where it was last reported to show.
    game: Option<GameLink>,
    game_frame: Option<Vec<u8>>,
    game_dirty: bool,
    game_retry: Option<Instant>,
    game_screen: Option<GameScreen>,
    /// Whose frames the video shows, and until when the live screen waits (Claude Code event).
    video_owner: VideoOwner,
    live_hold: Option<Instant>,
}

/// What has already been sent on this connection.
#[derive(Default)]
struct Applied {
    lighting: Option<Lighting>,
    key_colors: Option<[Rgb; LEDS]>,
    remaps: Vec<Remap>,
    side: Option<SideLight>,
}

/// When the status screen was last uploaded (from the record's timestamp), to avoid resending
/// right after the app reopens.
fn last_status_upload(dir: &std::path::Path) -> Option<(Instant, Usage)> {
    let sent_status = Sent::layout(dir)?
        .screens
        .iter()
        .any(|s| s.kind == ScreenKind::Status);
    if !sent_status {
        return None;
    }
    let modified = std::fs::metadata(dir.join("meta.json"))
        .ok()?
        .modified()
        .ok()?;
    let age = modified.elapsed().unwrap_or_default();
    Some((Instant::now().checked_sub(age)?, Usage::default()))
}

impl Worker {
    fn run(mut self, rx: Receiver<Request>) {
        self.probe();
        let mut next_probe = Instant::now() + PROBE_INTERVAL;
        let (mut next_battery, mut battery_on) = (Instant::now(), false);
        loop {
            let now = Instant::now();
            let mut wait = next_probe.saturating_duration_since(now);
            if let Some(d) = self.auto.next_wake(now) {
                wait = wait.min(d);
            }
            if let Some(due) = self.keyboard_due.filter(|_| self.can_show()) {
                wait = wait.min(due.saturating_duration_since(now));
            }
            if let Some(due) = self.save_due {
                wait = wait.min(due.saturating_duration_since(now));
            }
            if let Some(due) = self.frame_due {
                wait = wait.min(due.saturating_duration_since(now));
            }
            if let Some(due) = self.game_due() {
                wait = wait.min(due.saturating_duration_since(now));
            }
            match rx.recv_timeout(wait) {
                Ok(request) => {
                    self.handle(request);
                    // Dragging a control sends many requests: only the latest state matters.
                    while let Ok(request) = rx.try_recv() {
                        self.handle(request);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if Instant::now() >= next_probe {
                self.probe();
                next_probe = Instant::now() + PROBE_INTERVAL;
            }
            self.drive_battery(&mut next_battery, &mut battery_on);
            self.drive_game();
            // While a minigame owns the screen, screen switches wait.
            if self.game.is_none() {
                self.drive_auto();
                self.drive_clock();
            }
            self.drive_frames();
            self.drive_keyboard();
            self.drive_save();
        }
    }

    fn emit(&self, event: Event) {
        let _ = self.events.send(event);
        (self.notify)();
    }

    fn set_conn(&mut self, conn: Conn) -> bool {
        if self.conn == conn {
            return false;
        }
        info!(?conn, "connection");
        self.conn = conn.clone();
        self.emit(Event::Conn(conn));
        self.reapply_keyboard();
        true
    }

    /// Only lists interfaces (opens nothing). On connect, reads the state once.
    fn probe(&mut self) {
        let mut newer = false;
        let conn = match (&self.backend, self.device) {
            (Backend::Sim(_), None) if self.sim_absent => Conn::NotFound,
            (Backend::Sim(_), _) => Conn::Simulated,
            (Backend::Hid, Some(id)) => match list_interfaces(ListFilter::All) {
                Ok(list) => {
                    let mine: Vec<_> = list.into_iter().filter(|i| id.matches(i)).collect();
                    let via = mine.iter().any(|i| i.is_via());
                    let config = summarize(&mine).first().is_some_and(|d| d.config);
                    if config {
                        // May be the project firmware on the cable: ask first.
                        newer = via;
                        Conn::Connected
                    } else if via {
                        Conn::Receiver
                    } else if mine.is_empty() {
                        Conn::NotFound
                    } else if mine.iter().all(|i| i.bluetooth) {
                        Conn::Bluetooth
                    } else {
                        Conn::Unsupported
                    }
                }
                Err(e) => Conn::Error(e.to_string()),
            },
            (Backend::Hid, None) => match list_interfaces(ListFilter::Vendor) {
                Ok(list)
                    if list
                        .iter()
                        .any(|i| i.is_config_interface() && i.revision > MAX_WRITABLE_REVISION) =>
                {
                    newer = true;
                    Conn::Connected
                }
                Ok(list) if list.iter().any(|i| i.is_config_interface()) => Conn::Connected,
                // With no usage page filled in, interface 3 of the cable PID also works.
                Ok(list)
                    if list.iter().any(|i| {
                        i.product_id == PRODUCT_ID
                            && i.usage_page == 0
                            && i.interface_number == gmk87_proto::CONFIG_INTERFACE
                    }) =>
                {
                    Conn::Connected
                }
                Ok(list) if list.iter().any(|i| i.is_receiver()) => Conn::Receiver,
                Ok(list) if list.iter().any(|i| i.bluetooth) => Conn::Bluetooth,
                Ok(list) if !list.is_empty() => Conn::Unsupported,
                Ok(_) if gmk87_by_bluetooth() => Conn::Bluetooth,
                Ok(_) => Conn::NotFound,
                Err(e) => Conn::Error(e.to_string()),
            },
        };
        if newer || conn == Conn::Receiver {
            return self.probe_project(conn);
        }
        self.plain = None;
        let changed = self.set_conn(conn);
        if changed && matches!(self.conn, Conn::Connected | Conn::Simulated) {
            self.handle(Request::Refresh);
        }
    }

    /// 2.4G receiver or new firmware on the cable: it may be the project's. Asks once per
    /// connection; if the keyboard is asleep, asks again every [`IDENTIFY_INTERVAL`].
    fn probe_project(&mut self, base: Conn) {
        let wireless = base == Conn::Receiver;
        let known = matches!(self.conn, Conn::Project { wireless: w, .. } if w == wireless);
        if known || self.plain.as_ref() == Some(&base) {
            return;
        }
        if self.conn != base {
            // New connection: ask right away.
            self.identified_at = None;
        }
        let now = Instant::now();
        if self
            .identified_at
            .is_some_and(|t| now < t + IDENTIFY_INTERVAL)
        {
            return;
        }
        self.identified_at = Some(now);
        self.plain = None;
        match open_project_on(wireless, self.device).and_then(|mut p| project::identify(&mut p)) {
            Ok(info) => {
                info!(version = info.version, wireless, "project firmware");
                self.set_conn(Conn::Project {
                    version: info.version,
                    wireless,
                    upload: info.can_upload,
                    lights: info.can_light,
                    video: info.can_play,
                    side: info.can_side,
                    system: info.can_system,
                    read_flash: info.can_read_flash,
                    read_images: info.can_read_images,
                    features2: info.features2,
                });
                self.project_io = Some(Instant::now());
                self.publish(info.config);
                self.read_keyboard(info.can_light);
                if info.can_side && !self.keyboard.side.set {
                    let side = open_project_on(wireless, self.device)
                        .and_then(|mut p| lighting::read_side(&mut p));
                    match side {
                        Ok(side) => self.emit(Event::SideLight(side)),
                        Err(e) => warn!(error = %e, "could not read the side LED"),
                    }
                }
            }
            Err(e) => {
                debug!(error = %e, ?base, "not the project firmware, or it did not respond");
                if matches!(e, Error::NotProjectFirmware) {
                    self.plain = Some(base.clone());
                }
                if self.set_conn(base) && self.conn == Conn::Connected {
                    self.handle(Request::Refresh);
                }
            }
        }
    }

    fn is_project(&self) -> bool {
        matches!(self.conn, Conn::Project { .. })
    }

    /// Can the screen be switched right now?
    fn can_show(&self) -> bool {
        self.is_project() || matches!(self.conn, Conn::Connected | Conn::Simulated)
    }

    fn publish(&mut self, config: Config) {
        let event = Event::Config(config);
        self.track(&event);
        self.emit(event);
    }

    /// Reads from the project firmware what the screen is showing.
    fn project_config(&mut self) -> gmk87_proto::Result<Config> {
        let Conn::Project { wireless, .. } = self.conn else {
            return Err(Error::NotProjectFirmware);
        };
        let result =
            open_project_on(wireless, self.device).and_then(|mut p| project::identify(&mut p));
        self.note_project(result.map(|i| i.config))
    }

    /// Records the result of an exchange with the project firmware. If a different firmware
    /// answered (the keyboard went back to the stock one), the connection no longer counts as such.
    /// Reads the battery on connecting to a firmware that reports it (v9), then every minute.
    fn drive_battery(&mut self, next: &mut Instant, on: &mut bool) {
        let Conn::Project {
            wireless,
            features2,
            ..
        } = self.conn
        else {
            if std::mem::take(on) {
                self.emit(Event::Battery(None));
            }
            return;
        };
        if !features2.battery() {
            if std::mem::take(on) {
                self.emit(Event::Battery(None));
            }
            return;
        }
        if *on && Instant::now() < *next {
            return;
        }
        *on = true;
        *next = Instant::now() + BATTERY_INTERVAL;
        let result =
            open_project_on(wireless, self.device).and_then(|mut p| project_store::battery(&mut p));
        match self.note_project(result) {
            Ok(b) => {
                debug!(?b, "battery");
                self.emit(Event::Battery(Some(b)));
            }
            Err(e) => debug!(error = %e, "battery not read"),
        }
    }

    fn note_project<R>(&mut self, result: gmk87_proto::Result<R>) -> gmk87_proto::Result<R> {
        match &result {
            Ok(_) => self.project_io = Some(Instant::now()),
            Err(Error::NotProjectFirmware) => {
                let base = if matches!(self.conn, Conn::Project { wireless: true, .. }) {
                    Conn::Receiver
                } else {
                    Conn::Connected
                };
                self.plain = Some(base.clone());
                self.set_conn(base);
            }
            Err(_) => {}
        }
        result
    }

    /// Shows a screen that is already stored, via whatever path the connection allows.
    fn show(&mut self, target: Target) -> gmk87_proto::Result<Config> {
        let layout = self.layout.clone();
        let Conn::Project { wireless, .. } = self.conn else {
            return self.with_keyboard(|kb| show_target(kb, &layout, target));
        };
        let step = match target {
            Target::Screen(i) => layout.step_now(i),
            Target::Clock => 0,
        };
        let result = open_project_on(wireless, self.device).and_then(|mut port| {
            let mut config = project::identify(&mut port)?.config;
            layout.place(&mut config, target, step)?;
            if config.frame_delay_ms() < MIN_FRAME_DELAY_MS {
                config.set_frame_delay_ms(DEFAULT_FRAME_DELAY_MS)?;
            }
            project::show(&mut port, &config)?;
            Ok(config)
        });
        self.note_project(result)
    }

    /// Can images be uploaded right now?
    fn can_upload(&self) -> bool {
        matches!(
            self.conn,
            Conn::Connected | Conn::Simulated | Conn::Project { upload: true, .. }
        )
    }

    /// Upload through the project firmware: only the frames that differ from those already on
    /// the keyboard.
    fn project_upload(
        &mut self,
        screens: Vec<Screen>,
        show: Target,
    ) -> gmk87_proto::Result<Config> {
        let Conn::Project {
            wireless,
            upload: true,
            ..
        } = self.conn
        else {
            return Err(Error::InvalidValue(
                t("this version of the project firmware can only switch screens").into(),
            ));
        };
        let frames = frame_data(&screens);
        if frames.is_empty() {
            return Err(Error::NoFrames);
        }
        if frames.len() > MAX_TOTAL_FRAMES {
            return Err(Error::TooManyFrames {
                total: frames.len(),
                max: MAX_TOTAL_FRAMES,
            });
        }
        let mut stored = Stored::load(&self.sent_dir);
        let changed: Vec<usize> = (0..frames.len())
            .filter(|&i| !stored.has(i, &frames[i]))
            .collect();
        let (all, new) = (frames.len(), changed.len());
        info!(all, new, wireless, "upload through the project firmware");
        if !changed.is_empty() {
            let writes: Vec<FrameWrite> = changed
                .iter()
                .map(|&i| FrameWrite {
                    index: i as u8,
                    pixels: &frames[i],
                })
                .collect();
            // Until it finishes, what is in these frames is unknown.
            stored.forget(&changed);
            stored.save(&self.sent_dir);
            let mut done = 0.0;
            let mut last = 0;
            let total = changed.len() * 1000;
            let result = open_project_on(wireless, self.device).and_then(|mut port| {
                upload_frames(&mut port, &writes, |p| {
                    done = p;
                    let sent = (p * 1000.0) as usize;
                    if sent > last + total / 200 || sent == total {
                        last = sent;
                        self.emit(Event::Progress(Progress { sent, total }));
                    }
                })
            });
            for &i in &changed[..(done as usize).min(new)] {
                stored.put(i, &frames[i]);
            }
            stored.save(&self.sent_dir);
            self.note_project(result)?;
        }
        self.layout = layout_of(&screens);
        let sent = Sent {
            screens,
            sent_at: Local::now().format("%d/%m %H:%M").to_string(),
        };
        if let Err(e) = sent.save(&self.sent_dir) {
            warn!(error = %e, "could not store the copy of the upload");
        }
        self.show(show)
    }

    fn handle(&mut self, request: Request) {
        let request = match request {
            Request::Claude { state, hook } => return self.on_claude(state, hook),
            Request::ClaudeSettings(settings) => {
                info!(?settings, "Claude Code integration");
                self.auto.set_settings(settings);
                return;
            }
            Request::Usage(usage) => return self.on_usage(usage),
            Request::StatusNow => return self.refresh_status(true),
            Request::Shortcut(action) => return self.on_shortcut(action),
            Request::Keyboard(settings) => {
                self.keyboard = *settings;
                // On the stock firmware every setting is written to flash: wait for the user to stop.
                let wait = if self.conn == Conn::Connected { 700 } else { 0 };
                self.keyboard_due = Some(Instant::now() + Duration::from_millis(wait));
                return;
            }
            Request::ReadKeys => return self.read_keyboard(false),
            Request::ListDevices => {
                let list = list_interfaces(ListFilter::All)
                    .map(|l| summarize(&l))
                    .map_err(|e| e.to_string());
                return self.emit(Event::Devices(list));
            }
            Request::WriteClock(image) => return self.write_clock(&image),
            Request::Backup => return self.backup(),
            Request::WriteMacros(buffer) => return self.write_macros(&buffer),
            Request::Banks => {
                let result = self.read_banks().map_err(|e| e.to_string());
                return self.emit(Event::Banks(result));
            }
            Request::FlashFirmware(image) => return self.flash_firmware(&image),
            Request::Confirm(keep) => return self.confirm(keep),
            Request::FlashFromFactory(image) => return self.flash_from_factory(&image),
            Request::GameFrame(frame) => {
                self.video_owner = VideoOwner::Game;
                self.game_frame = Some(frame);
                self.game_dirty = true;
                if let Some(link) = &mut self.game {
                    link.fed_at = Instant::now();
                }
                return;
            }
            Request::GameEnd => {
                if self.video_owner == VideoOwner::Game {
                    self.end_game();
                }
                return;
            }
            Request::LiveFrame(frame) => {
                let now = Instant::now();
                let game_on = self.video_owner == VideoOwner::Game && self.game_frame.is_some();
                if game_on || self.live_hold.is_some_and(|t| now < t) {
                    return;
                }
                self.live_hold = None;
                self.video_owner = VideoOwner::Live;
                self.game_frame = Some(frame);
                self.game_dirty = true;
                if let Some(link) = &mut self.game {
                    link.fed_at = now;
                }
                return;
            }
            Request::LiveEnd => {
                if self.video_owner == VideoOwner::Live && self.game_frame.is_some() {
                    self.end_game();
                }
                return;
            }
            Request::UseDevice(device) => {
                info!(?device, "device chosen");
                self.device = device;
                self.plain = None;
                self.identified_at = None;
                self.set_conn(Conn::Unknown);
                return self.probe();
            }
            Request::Show(target) => {
                // A manual choice holds until the Claude state changes.
                self.auto.choose_manually();
                Request::Show(target)
            }
            other => other,
        };
        let started = Instant::now();
        let what = match &request {
            Request::Refresh => "Reading".to_string(),
            Request::SyncTime => "Setting the time".to_string(),
            Request::Show(target) => self.layout.target_label(*target),
            Request::Upload(_) => "Upload".to_string(),
            _ => unreachable!(),
        };
        let writes = !matches!(request, Request::Refresh);
        self.emit(Event::Started(what.clone()));

        let events = self.events.clone();
        let sent_dir = self.sent_dir.clone();
        let result = match request {
            Request::Show(target) => self.show(target).map(Event::Config),
            Request::Refresh if self.is_project() => self.project_config().map(Event::Config),
            Request::Upload(job) if self.is_project() => self
                .project_upload(job.screens, job.show)
                .map(Event::Config),
            Request::SyncTime if self.is_project() => self.project_time().map(Event::Config),
            _ if self.is_project() => Err(Error::InvalidValue(
                t("request not supported by the project firmware").into(),
            )),
            request => self.with_keyboard(|kb| match request {
                Request::Refresh => kb.read_state().map(Event::State),
                Request::SyncTime => kb.sync_time(Local::now().naive_local()).map(Event::Config),
                Request::Upload(job) => {
                    let UploadJob { screens, show } = *job;
                    // If it fails midway, what was left behind is unknown.
                    Stored::unknown().save(&sent_dir);
                    let (first, rest) = join_screens(&screens)?;
                    let request = UploadRequest {
                        slot0: &first,
                        slot1: &rest,
                        delay_ms: screens[0].delay_ms,
                        show: match show {
                            Target::Clock => DisplayMode::Clock,
                            Target::Screen(_) => DisplayMode::Slot0,
                        },
                    };
                    // One event per ~0.5% is enough; there are tens of thousands of packets.
                    let mut last = usize::MAX;
                    kb.upload(&request, Local::now().naive_local(), |p| {
                        let step = (p.fraction() * 200.0) as usize;
                        if step != last || p.sent == p.total {
                            last = step;
                            let _ = events.send(Event::Progress(p));
                        }
                    })?;
                    let layout = layout_of(&screens);
                    let sent = Sent {
                        screens,
                        sent_at: Local::now().format("%d/%m %H:%M").to_string(),
                    };
                    match sent.save(&sent_dir) {
                        Ok(()) => Stored::from_sent(&sent).save(&sent_dir),
                        Err(e) => warn!(error = %e, "could not store the copy of the upload"),
                    }
                    // The upload puts the first screen in slot 0 and all the rest together in slot 1.
                    show_target(kb, &layout, show).map(Event::Config)
                }
                _ => unreachable!(),
            }),
        };
        if writes && !self.is_project() {
            // Even if it failed midway, something may have been written: counts toward the interval.
            self.auto.note_write(Instant::now());
        }

        match result {
            Ok(event) => {
                self.track(&event);
                self.emit(event);
                self.emit(Event::Finished {
                    what,
                    elapsed: started.elapsed(),
                });
            }
            Err(e) => {
                warn!(error = %e, "{what} failed");
                if matches!(e, Error::NotFound) {
                    self.set_conn(Conn::NotFound);
                }
                self.emit(Event::Failed(tr!(
                    "{what} failed: {error}",
                    what = t_dyn(&what),
                    error = e
                )));
            }
        }
    }

    /// Updates the known screens and the current screen from a keyboard config.
    fn track(&mut self, event: &Event) {
        let config = match event {
            Event::State(state) => &state.config,
            Event::Config(config) => config,
            _ => return,
        };
        // The record is only valid if it matches the keyboard's counts; otherwise another program
        // rewrote the images and only the two slots can be relied on.
        self.layout = Sent::layout(&self.sent_dir)
            .filter(|l| self.is_project() || l.matches(config))
            .unwrap_or_else(|| Layout::from_config(config));
        self.current = self.layout.locate(config);
        let current = self.current.map(|(t, _)| t);
        self.emit(Event::Layout(self.layout.clone(), current));
    }

    fn current_target(&self) -> Option<Target> {
        self.current.map(|(t, _)| t)
    }

    fn on_claude(&mut self, state: ClaudeState, hook: Option<String>) {
        // The live screen steps aside for a while, so the screen for this state shows.
        if self.video_owner == VideoOwner::Live && self.game_frame.is_some() {
            self.end_game();
            self.live_hold = Some(Instant::now() + LIVE_HOLD);
        }
        let hook = hook.unwrap_or_else(|| "?".into());
        let changed = self.last_state != Some(state);
        self.last_state = Some(state);
        self.recheck_project();
        let target = self.auto.on_state(state);
        // PreToolUse/PostToolUse arrive in droves; only log changes.
        if changed {
            info!(%state, %hook, "Claude Code state");
        } else {
            debug!(%state, %hook, "Claude Code state (repeated)");
        }
        if !changed {
            return;
        }
        if state == ClaudeState::Idle {
            // End of a task: a good moment to refresh the status screen.
            self.refresh_status(false);
        }
        let now = Local::now().format("%H:%M:%S");
        let text = if !self.auto.settings().enabled {
            tr!(
                "{state} ({now}) — integration off",
                state = t(state.label()),
                now = now
            )
        } else if target.is_none() {
            tr!(
                "{state} ({now}) — screen does not change",
                state = t(state.label()),
                now = now
            )
        } else {
            format!("{} ({now})", t(state.label()))
        };
        self.emit(Event::Claude(text));
    }

    /// See [`PROJECT_STALE`]. With no answer, things stay as they were: the switch itself will
    /// report the problem.
    fn recheck_project(&mut self) {
        let fresh = self.project_io.is_some_and(|t| t.elapsed() < PROJECT_STALE);
        if !self.is_project() || fresh {
            return;
        }
        if let Ok(config) = self.project_config() {
            if self.layout.locate(&config) != self.current {
                info!("the keyboard screen changed outside the app");
                self.reapply_keyboard();
                self.publish(config);
            }
        }
    }

    fn on_usage(&mut self, usage: Usage) {
        if self.usage.as_ref() == Some(&usage) {
            return;
        }
        debug!(?usage, "status line numbers");
        self.usage = Some(usage.clone());
        self.emit(Event::Usage(usage));
    }

    /// Sends the status screen (slot 1) along with the same slot 0 frames as the last upload.
    /// Without `force`, only if the option is on, the interval has elapsed and the numbers have
    /// changed.
    fn refresh_status(&mut self, force: bool) {
        let settings = self.auto.settings().clone();
        if !force && !settings.status_enabled {
            return;
        }
        let say = |w: &Self, text: &str| w.emit(Event::Status(text.to_string()));
        if !self.can_upload() {
            if force {
                say(self, t("Keyboard not connected."));
            }
            return;
        }
        let Some(usage) = self.usage.clone() else {
            if force {
                say(
                    self,
                    t("No numbers from the Claude Code status line have arrived yet."),
                );
            }
            return;
        };
        let last = self.status_last.as_ref().map(|(t, u)| (*t, u));
        if !force && !status::refresh_due(settings.status_interval(), last, &usage, Instant::now())
        {
            return;
        }
        let sent = Sent::load(&self.sent_dir).filter(|s| layout_of(&s.screens) == self.layout);
        let Some(Sent { mut screens, .. }) = sent else {
            say(
                self,
                t("Send the screens from this app once first: without the copy of the last upload, the others would be erased."),
            );
            return;
        };
        let frame = status::render(&usage, Local::now());
        let animation = match Animation::from_frames(vec![frame], vec![1000]) {
            Ok(a) => a,
            Err(e) => {
                warn!(error = %e, "invalid status screen");
                return;
            }
        };
        match screens.iter_mut().find(|s| s.kind == ScreenKind::Status) {
            Some(s) => s.animation = animation,
            None => {
                let used: usize = screens.iter().map(|s| s.animation.len()).sum();
                if used >= MAX_TOTAL_FRAMES {
                    say(
                        self,
                        t("There is no room for the status screen: leave 1 frame free in the screen list and send again."),
                    );
                    return;
                }
                screens.push(Screen {
                    name: "Claude status".into(),
                    kind: ScreenKind::Status,
                    animation,
                    delay_ms: 1000,
                });
            }
        }
        let show = self
            .last_state
            .filter(|_| settings.enabled)
            .and_then(|s| settings.choice(s).target())
            .or(self.current_target())
            .filter(|t| !matches!(t, Target::Screen(i) if usize::from(*i) >= screens.len()))
            .unwrap_or(Target::Clock);
        let frames: usize = screens.iter().map(|s| s.animation.len()).sum();
        info!(force, frames, summary = %usage.summary(), "sending the status screen");
        // Record it first: if it fails, the next attempt waits for the interval (no retry loop).
        self.status_last = Some((Instant::now(), usage.clone()));
        say(
            self,
            &tr!(
                "Sending status ({summary}), {frames} frames…",
                summary = usage.summary(),
                frames = frames
            ),
        );
        self.handle(Request::Upload(Box::new(UploadJob { screens, show })));
    }

    fn on_shortcut(&mut self, action: Action) {
        let current = self.current_target();
        let target = match action {
            Action::Next => self.layout.neighbor(current, true),
            Action::Previous => self.layout.neighbor(current, false),
            Action::Clock => Some(Target::Clock),
            Action::Screen(i) => Some(Target::Screen(i)),
        };
        info!(?action, ?target, "keyboard shortcut");
        let Some(target) = target else {
            return;
        };
        if current == Some(target) {
            return;
        }
        self.handle(Request::Show(target));
        self.auto.hold_until(Instant::now() + HOTKEY_HOLD);
    }

    /// If the current screen is an app clock, advances to the frame for the right time.
    fn drive_clock(&mut self) {
        let Some((target @ Target::Screen(i), step)) = self.current else {
            return;
        };
        if !self.can_show() {
            return;
        }
        let next = self.layout.step_now(i);
        if next == step || self.clock_tried == Some((target, next)) {
            return;
        }
        self.clock_tried = Some((target, next));
        match self.show(target) {
            Ok(config) => {
                debug!(step = next, "app clock advanced");
                let event = Event::Config(config);
                self.track(&event);
                self.emit(event);
            }
            Err(e) => warn!(error = %e, "app clock did not advance"),
        }
    }

    /// The keyboard may have power-cycled and forgotten lights and keys: send everything again.
    fn reapply_keyboard(&mut self) {
        self.applied = Applied::default();
        self.keyboard_due = Some(Instant::now());
    }

    /// Tells the UI what state the keyboard is in: keys and, if applicable, lights.
    fn read_keyboard(&mut self, lights: bool) {
        let Conn::Project { wireless, .. } = self.conn else {
            return;
        };
        let lights = lights && !self.keyboard.lights_set;
        let result = open_project_on(wireless, self.device).and_then(|mut port| {
            let light = lights.then(|| lighting::read(&mut port)).transpose()?;
            Ok((light, read_backup(&mut port)?))
        });
        match result {
            Ok((light, keys)) => {
                if let Some(l) = light {
                    self.emit(Event::Lights(l));
                }
                let layer = |l: &Vec<u8>| {
                    l.as_chunks()
                        .0
                        .iter()
                        .map(|b| u16::from_be_bytes(*b))
                        .collect()
                };
                self.emit(Event::Keys {
                    layers: keys.layers.iter().map(layer).collect(),
                    protocol: keys.protocol,
                    macros: keys.macros.clone(),
                });
            }
            Err(e) => warn!(error = %e, "could not read lights and keys"),
        }
    }

    /// Sends the lights and keys that changed since last time.
    fn drive_keyboard(&mut self) {
        if self.keyboard_due.is_none_or(|t| Instant::now() < t) || !self.can_show() {
            return;
        }
        self.keyboard_due = None;
        let want = self.keyboard.clone();
        let frames = matches!(
            self.conn,
            Conn::Project { lights: true, .. } | Conn::Simulated
        );
        let (light, colors, drawn) = match want.plan(frames) {
            Plan::Direct { light, keys } => (light, keys, false),
            Plan::Composed => {
                // Blended here frame by frame: the keyboard just shows each key's color, and
                // each layer already carries its own brightness.
                let light = Lighting {
                    effect: PER_KEY,
                    brightness: MAX_BRIGHTNESS,
                    ..Lighting::default()
                };
                (
                    light,
                    crate::layers::compose(&want, crate::layers::clock()),
                    true,
                )
            }
        };
        let new_light = want.lights_set && self.applied.lighting != Some(light);
        let new_colors =
            want.lights_set && light.effect == PER_KEY && self.applied.key_colors != Some(colors);
        let side = want.side.light();
        let new_side = want.side.set && self.applied.side != Some(side);
        if new_side {
            // On the stock firmware, lights and side LED go in a single write.
            let together = new_light && !self.is_project();
            self.drive_side(side, together.then_some(light));
        }
        let new_light = want.lights_set && self.applied.lighting != Some(light);
        if !new_light && !new_colors && want.remaps == self.applied.remaps {
            return;
        }
        // Only a new frame of an app-drawn effect: not saved and not reported.
        let frame_only = drawn && !new_light && want.remaps == self.applied.remaps;
        let result = match self.conn {
            Conn::Project {
                wireless, lights, ..
            } => {
                let keys = key_changes(&self.applied.remaps, &want.remaps);
                let result = open_project_on(wireless, self.device).and_then(|mut port| {
                    if new_colors && lights {
                        lighting::set_key_colors(&mut port, &colors)?;
                    }
                    if new_light && lights {
                        lighting::apply(&mut port, &light)?;
                    } else if new_light {
                        lighting::apply_via(&mut port, &light)?;
                    }
                    for (layer, position, code) in keys {
                        lighting::set_key(&mut port, layer, position, code)?;
                    }
                    Ok(())
                });
                self.note_project(result)
            }
            Conn::Simulated if light.effect == PER_KEY => Ok(()),
            _ if new_light => self
                .with_keyboard(|kb| {
                    kb.update_config(|c| {
                        light.write_to(c)?;
                        c.set_datetime(&Local::now().naive_local());
                        Ok(())
                    })
                })
                .map(|_| ()),
            _ => Ok(()),
        };
        if result.is_ok() {
            if !frame_only {
                self.schedule_save();
            }
            if new_light {
                self.applied.lighting = Some(light);
            }
            if new_colors {
                self.applied.key_colors = Some(colors);
            }
            self.applied.remaps = want.remaps;
        }
        if let Err(e) = &result {
            warn!(error = %e, "lights or keys not applied");
            if drawn {
                // Keyboard asleep or out of reach: try the next frame a bit later.
                self.frame_due = Some(Instant::now() + Duration::from_secs(2));
            }
        } else if frame_only {
            return;
        }
        self.emit(Event::Keyboard(result.map_err(|e| e.to_string())));
    }

    /// Effects drawn by the app (sound) need a new frame every few tens of milliseconds.
    fn drive_frames(&mut self) {
        let lights = matches!(self.conn, Conn::Project { lights: true, .. });
        let composed = matches!(self.keyboard.plan(true), Plan::Composed);
        if !lights || !self.keyboard.lights_set || !composed {
            self.frame_due = None;
            return;
        }
        let now = Instant::now();
        if self.frame_due.is_some_and(|t| now < t) {
            return;
        }
        // Each frame is 10 packets: the 2.4G takes longer per packet.
        let wireless = matches!(self.conn, Conn::Project { wireless: true, .. });
        let interval = Duration::from_millis(if wireless { 70 } else { 40 });
        self.frame_due = Some(now + interval);
        if self.keyboard_due.is_none() {
            self.keyboard_due = Some(now);
        }
    }

    /// When the minigame needs the loop again: a frame still going out (right away), the
    /// keepalive or the next attempt to open the video.
    fn game_due(&self) -> Option<Instant> {
        self.game_frame.as_ref()?;
        match &self.game {
            Some(_) if self.game_dirty => Some(Instant::now()),
            Some(link) => Some(link.sent_at + GAME_KEEPALIVE),
            None if self.game_dirty => Some(self.game_retry.unwrap_or_else(Instant::now)),
            None => None,
        }
    }

    /// Opens the video for the minigame: on the simulator, or on the project firmware with
    /// video, over the cable. `None`: this connection has no video.
    fn open_game(&self) -> gmk87_proto::Result<Option<GameLink>> {
        let transport: Box<dyn Transport> = match (&self.backend, &self.conn) {
            (Backend::Sim(_), Conn::Simulated) => Box::new(SimulatedKeyboard::default()),
            (
                Backend::Hid,
                Conn::Project {
                    wireless: false,
                    video: true,
                    ..
                },
            ) => Box::new(open_keyboard_on(self.device)?),
            _ => return Ok(None),
        };
        let mut video = gmk87_proto::video::Video::begin(transport)?;
        video.set_palette(&palette_of(self.video_owner))?;
        info!(owner = ?self.video_owner, "video opened");
        Ok(Some(GameLink {
            video,
            palette: self.video_owner,
            sent_at: Instant::now(),
            fed_at: Instant::now(),
        }))
    }

    fn note_game(&mut self, screen: GameScreen) {
        // Only the minigame page shows where the video is.
        if self.video_owner == VideoOwner::Game && self.game_screen.as_ref() != Some(&screen) {
            self.game_screen = Some(screen.clone());
            self.emit(Event::Game(screen));
        }
    }

    /// Sends the latest minigame frame (a little per pass if a lot changed), and shows it again
    /// now and then so the keyboard does not go back to its animation while the game is paused.
    fn drive_game(&mut self) {
        let Some(frame) = self.game_frame.take() else {
            return;
        };
        let now = Instant::now();
        if !self.game_dirty
            && self
                .game
                .as_ref()
                .is_some_and(|g| now >= g.fed_at + GAME_IDLE)
        {
            // Nothing new for a while: the keyboard goes back to its animation.
            self.end_game();
            return self.note_game(GameScreen::Idle);
        }
        let stale = self
            .game
            .as_ref()
            .is_some_and(|g| now >= g.sent_at + GAME_KEEPALIVE);
        if self.game_dirty || stale {
            self.send_game_frame(&frame, now);
        }
        self.game_frame = Some(frame);
    }

    fn send_game_frame(&mut self, frame: &[u8], now: Instant) {
        if self.game.is_none() {
            if self.game_retry.is_some_and(|t| now < t) {
                return;
            }
            self.game_retry = Some(now + GAME_RETRY);
            match self.open_game() {
                Ok(Some(link)) => {
                    self.game = Some(link);
                    self.note_game(GameScreen::OnKeyboard);
                }
                Ok(None) => {
                    self.game_dirty = false;
                    return self.note_game(GameScreen::WindowOnly);
                }
                Err(e) => {
                    warn!(error = %e, "could not open the minigame video");
                    return self.note_game(GameScreen::Failed(e.to_string()));
                }
            }
        }
        let Some(link) = self.game.as_mut() else {
            return;
        };
        let owner = self.video_owner;
        let palette = if link.palette == owner {
            Ok(())
        } else {
            link.palette = owner;
            link.video.set_palette(&palette_of(owner))
        };
        match palette.and_then(|()| link.video.frame(frame, GAME_BUDGET)) {
            Ok(sent) => {
                link.sent_at = now;
                // At the limit, more is left: the next pass continues.
                self.game_dirty = sent >= GAME_BUDGET;
            }
            Err(e) => {
                warn!(error = %e, "minigame frame was not sent");
                // Without a session the keyboard returns to its animation on its own after 10 s.
                self.game = None;
                self.game_retry = Some(now + GAME_RETRY);
                self.note_game(GameScreen::Failed(e.to_string()));
            }
        }
    }

    /// The minigame closed: the screen goes back to its animation.
    fn end_game(&mut self) {
        if let Some(link) = self.game.take() {
            match link.video.end() {
                Ok(()) => info!("minigame video closed"),
                Err(e) => warn!(error = %e, "end of the minigame video got no response"),
            }
        }
        self.game_frame = None;
        self.game_dirty = false;
        self.game_retry = None;
        self.game_screen = None;
    }

    /// Reads the entire flash (the data area twice, since it has no CRC of its own) and the system
    /// graphics, and stores everything on the computer. Read-only on the keyboard side.
    fn backup(&mut self) {
        let what = crate::app::BACKUP.to_string();
        let Conn::Project {
            wireless,
            read_flash: true,
            read_images,
            ..
        } = self.conn
        else {
            let e = t("the backup needs the project firmware connected").to_string();
            self.emit(Event::Failed(tr!(
                "{what}: {error}",
                what = t_dyn(&what),
                error = e
            )));
            self.emit(Event::BackupDone(Err(e)));
            return;
        };
        use gmk87_proto::chip::{read_flash, read_images as images, DATA_START, FLASH_LEN, SYSTEM};
        let started = Instant::now();
        self.emit(Event::Started(what.clone()));
        let device = self.device;
        let revision = list_interfaces(ListFilter::All).ok().and_then(|list| {
            list.into_iter()
                .find(|i| match device {
                    Some(id) => id.matches(i),
                    None => i.vendor_id == gmk87_proto::VENDOR_ID && i.product_id == PRODUCT_ID,
                })
                .map(|i| i.revision)
        });
        // Weight of each part in the progress bar.
        let data = FLASH_LEN - DATA_START;
        let system = if read_images { SYSTEM.len() } else { 0 };
        let total = FLASH_LEN + data + system;
        let mut last = 0;
        let mut report = |done: usize| {
            let sent = done * 1000 / total;
            if sent >= last + 2 || sent == 1000 {
                last = sent;
                self.emit(Event::Progress(Progress { sent, total: 1000 }));
            }
        };
        let result = open_project_on(wireless, device).and_then(|mut port| {
            let flash = read_flash(&mut port, 0, FLASH_LEN, &mut report)?;
            let again = read_flash(&mut port, DATA_START, data, |n| report(FLASH_LEN + n))?;
            if again[..] != flash[DATA_START..] {
                return Err(Error::Checksum(
                    t("the flash data area differed between the two reads").into(),
                ));
            }
            let system = if read_images {
                Some(images(&mut port, SYSTEM, |n| report(FLASH_LEN + data + n))?)
            } else {
                None
            };
            Ok((flash, system))
        });
        let result = self
            .note_project(result)
            .map_err(|e| e.to_string())
            .and_then(|(flash, system)| {
                let contents = crate::firmware_backup::Contents {
                    flash: Some(flash),
                    images: Vec::new(),
                    system,
                    revision,
                };
                let origin = if wireless {
                    "read from the keyboard, over 2.4 GHz"
                } else {
                    "read from the keyboard, over the cable"
                };
                crate::firmware_backup::save(&contents, origin)
            });
        match &result {
            Ok(dir) => {
                info!(dir = %dir.display(), "backup made");
                self.emit(Event::Finished {
                    what,
                    elapsed: started.elapsed(),
                });
            }
            Err(e) => {
                warn!(error = %e, "backup failed");
                self.emit(Event::Failed(tr!(
                    "{what} failed: {error}",
                    what = t_dyn(&what),
                    error = e
                )));
            }
        }
        self.emit(Event::BackupDone(result));
    }

    fn features2(&self) -> Features2 {
        match self.conn {
            Conn::Project { features2, .. } => features2,
            _ => Features2::default(),
        }
    }

    /// With v8, the settings sent stay in RAM only until saved: saves a few seconds after the
    /// last change, so flash is not worn on every step of a dragged control.
    fn schedule_save(&mut self) {
        if self.features2().save() {
            self.save_due = Some(Instant::now() + SAVE_AFTER);
        }
    }

    fn drive_save(&mut self) {
        if self.save_due.is_none_or(|t| Instant::now() < t) {
            return;
        }
        self.save_due = None;
        let Conn::Project {
            wireless,
            features2,
            ..
        } = self.conn
        else {
            return;
        };
        if !features2.save() {
            return;
        }
        let result =
            open_project_on(wireless, self.device).and_then(|mut p| project_store::save(&mut p));
        let result = self.note_project(result);
        match &result {
            Ok(s) if s.unchanged => debug!("settings were already saved on the keyboard"),
            Ok(s) => info!(sequence = s.sequence, "settings saved on the keyboard"),
            Err(e) => warn!(error = %e, "settings not saved on the keyboard"),
        }
        // Just the time: the page builds the sentence in the language in effect when it displays it.
        let text = result
            .map(|_| Local::now().format("%H:%M:%S").to_string())
            .map_err(|e| e.to_string());
        self.emit(Event::SavedOnKeyboard(text));
    }

    fn write_macros(&mut self, buffer: &[u8]) {
        let result = match self.conn {
            Conn::Project {
                wireless,
                features2,
                ..
            } if features2.macros() => {
                let r = open_project_on(wireless, self.device)
                    .and_then(|mut p| macros::write(&mut p, buffer));
                self.note_project(r)
            }
            Conn::Simulated => Ok(()),
            _ => Err(Error::InvalidValue(
                t("writing macros needs the project firmware v8").into(),
            )),
        };
        match result {
            Ok(()) => {
                info!("macros written");
                self.schedule_save();
                self.read_keyboard(false);
            }
            Err(e) => {
                warn!(error = %e, "macros not written");
                self.emit(Event::Keyboard(Err(e.to_string())));
            }
        }
    }

    /// Sets the time through project firmware v8 (cable or 2.4G).
    fn project_time(&mut self) -> gmk87_proto::Result<Config> {
        let Conn::Project {
            wireless,
            features2,
            ..
        } = self.conn
        else {
            return Err(Error::NotProjectFirmware);
        };
        if !features2.time() {
            return Err(Error::InvalidValue(
                t("setting the time needs the project firmware v8 (or the factory firmware, over the cable)")
                    .into(),
            ));
        }
        let now = Local::now().naive_local();
        let result = open_project_on(wireless, self.device).and_then(|mut port| {
            project_store::set_time(&mut port, &now)?;
            project::identify(&mut port).map(|i| i.config)
        });
        self.note_project(result)
    }

    fn read_banks(&mut self) -> gmk87_proto::Result<Banks> {
        let Conn::Project {
            wireless,
            features2,
            ..
        } = self.conn
        else {
            return Err(Error::NotProjectFirmware);
        };
        if !features2.banks() {
            return Err(Error::InvalidValue(
                t("the bank status needs the project firmware v8").into(),
            ));
        }
        let result =
            open_project_on(wireless, self.device).and_then(|mut p| project_store::banks(&mut p));
        self.note_project(result)
    }

    /// Writes a firmware. Requires: cable, v8 with the generic way back, this image active and
    /// confirmed, a backup containing the factory firmware and the flash, and an intact image.
    fn flash_firmware(&mut self, image: &[u8]) {
        let what = crate::app::FLASH.to_string();
        let fail = |w: &mut Self, e: String| {
            warn!(error = %e, "firmware not flashed");
            w.emit(Event::Failed(tr!(
                "{what}: {error}",
                what = t_dyn(&what),
                error = e
            )));
        };
        let check = || -> Result<(), String> {
            let Conn::Project {
                wireless,
                features2,
                ..
            } = self.conn
            else {
                return Err(t("connect the keyboard running the project firmware").into());
            };
            if wireless {
                return Err(t("firmware can only be flashed over the USB cable").into());
            }
            if !features2.ab() {
                return Err(t(
                    "this project firmware cannot update itself; install v8 with the wizard (Settings > Firmware)",
                )
                .into());
            }
            gmk87_proto::chip::check_image(image).map_err(|e| e.to_string())?;
            let backups = crate::firmware_backup::list();
            if !backups.iter().any(|b| b.has_factory() && b.has_flash()) {
                return Err(t(
                    "first make a backup that includes the factory firmware and the flash",
                )
                .into());
            }
            Ok(())
        };
        if let Err(e) = check() {
            return fail(self, e);
        }
        let banks = match self.read_banks() {
            Ok(b) => b,
            Err(e) => return fail(self, e.to_string()),
        };
        if !banks.can_update() {
            return fail(
                self,
                t("a version is being tested: confirm it or turn the keyboard off first").into(),
            );
        }
        let started = Instant::now();
        self.emit(Event::Started(what.clone()));
        let result = gmk87_proto::firmware_update::open_updater().and_then(|(mut port, _)| {
            let running = gmk87_proto::firmware_update::running_crc(&mut port)?;
            if running != banks.crc {
                return Err(Error::InvalidValue(tr!(
                    "the keyboard says it is running {running}, not {expected}; nothing was written",
                    running = format!("{running:08X}"),
                    expected = format!("{:08X}", banks.crc)
                )));
            }
            let mut last = 0;
            gmk87_proto::firmware_update::send_image(&mut port, image, |i, n| {
                let sent = i * 1000 / n;
                if sent >= last + 5 || i == n {
                    last = sent;
                    self.emit(Event::Progress(Progress { sent, total: 1000 }));
                }
            })
        });
        match result {
            Ok(()) => {
                info!("firmware flashed; the keyboard restarts");
                self.set_conn(Conn::Unknown);
                self.emit(Event::Finished {
                    what,
                    elapsed: started.elapsed(),
                });
            }
            Err(e) => fail(self, e.to_string()),
        }
    }

    /// First installation of a firmware that supports updating from the app (v8): the keyboard is
    /// on the factory V0105, over the cable. Same safeguards as the `flasher` tool: the image must
    /// be intact and must not be V0111, the USB revision and the V0105 CRC are checked before
    /// anything is sent, and nothing is retried.
    fn flash_from_factory(&mut self, image: &[u8]) {
        use gmk87_proto::firmware_update::{
            open_updater, running_crc, send_image, CRC_V0105, CRC_V0111, REVISION_V0105,
        };
        let what = crate::app::FLASH.to_string();
        let fail = |w: &mut Self, e: String| {
            warn!(error = %e, "firmware not flashed");
            w.emit(Event::Failed(tr!(
                "{what}: {error}",
                what = t_dyn(&what),
                error = e
            )));
        };
        if self.conn != Conn::Connected {
            return fail(
                self,
                t("connect the keyboard with the USB cable, running the factory firmware").into(),
            );
        }
        match gmk87_proto::chip::check_image(image) {
            Err(e) => return fail(self, e.to_string()),
            Ok(CRC_V0111) => return fail(
                self,
                t(
                    "the V0111 erases the firmware stored in the other bank at power-on; it is not installed from here",
                )
                .into(),
            ),
            Ok(_) => {}
        }
        let started = Instant::now();
        self.emit(Event::Started(what.clone()));
        let result = open_updater().and_then(|(mut port, revision)| {
            if revision != REVISION_V0105 {
                return Err(Error::InvalidValue(tr!(
                    "it only flashes from the factory V0105 (the keyboard reports revision {revision}); nothing was written",
                    revision = format!("{revision:04x}")
                )));
            }
            let running = running_crc(&mut port)?;
            if running != CRC_V0105 {
                return Err(Error::InvalidValue(tr!(
                    "the keyboard is running {running}, not the known V0105; nothing was written",
                    running = format!("{running:08X}")
                )));
            }
            info!("flashing firmware from V0105");
            let mut last = 0;
            send_image(&mut port, image, |i, n| {
                let sent = i * 1000 / n;
                if sent >= last + 5 || i == n {
                    last = sent;
                    self.emit(Event::Progress(Progress { sent, total: 1000 }));
                }
            })
        });
        match result {
            Ok(()) => {
                info!("firmware flashed from the factory one; the keyboard restarts");
                self.set_conn(Conn::Unknown);
                self.emit(Event::Finished {
                    what,
                    elapsed: started.elapsed(),
                });
            }
            Err(e) => fail(self, e.to_string()),
        }
    }

    fn confirm(&mut self, keep: bool) {
        let what = if keep {
            crate::app::CONFIRM
        } else {
            crate::app::ROLL_BACK
        };
        let result = match self.conn {
            Conn::Project {
                wireless: false, ..
            } => {
                let r = open_project_on(false, self.device).and_then(|mut p| {
                    if keep {
                        gmk87_proto::firmware_update::confirm(&mut p)
                    } else {
                        gmk87_proto::firmware_update::roll_back(&mut p)
                    }
                });
                self.note_project(r).map_err(|e| e.to_string())
            }
            _ => Err(t("only over the cable, with the project firmware").into()),
        };
        match result {
            Ok(()) => {
                info!(keep, "{what}");
                self.emit(Event::Finished {
                    what: what.into(),
                    elapsed: Duration::ZERO,
                });
            }
            Err(e) => self.emit(Event::Failed(tr!(
                "{what}: {error}",
                what = t_dyn(what),
                error = e
            ))),
        }
        // Before v8 there is no bank state to read.
        if matches!(self.conn, Conn::Project { features2, .. } if features2.banks()) {
            let banks = self.read_banks().map_err(|e| e.to_string());
            self.emit(Event::Banks(banks));
        }
    }

    /// Rewrites the keyboard clock (project firmware v7).
    fn write_clock(&mut self, image: &[u8]) {
        let what = "Keyboard clock".to_string();
        let Conn::Project {
            wireless,
            system: true,
            ..
        } = self.conn
        else {
            self.emit(Event::Failed(tr!(
                "{what}: needs the project firmware v7 connected",
                what = t_dyn(&what)
            )));
            return;
        };
        if !crate::firmware_backup::list()
            .iter()
            .any(|b| b.has_system())
        {
            self.emit(Event::Failed(tr!(
                "{what}: first make a backup that includes the clock artwork",
                what = t_dyn(&what)
            )));
            return;
        }
        let started = Instant::now();
        self.emit(Event::Started(what.clone()));
        info!(wireless, "writing the system artwork");
        let mut last = 0;
        let result = open_project_on(wireless, self.device).and_then(|mut port| {
            gmk87_proto::project_upload::write_system(&mut port, image, |f| {
                let sent = (f * 1000.0) as usize;
                if sent >= last + 5 || sent == 1000 {
                    last = sent;
                    self.emit(Event::Progress(Progress { sent, total: 1000 }));
                }
            })
        });
        match self.note_project(result) {
            Ok(()) => self.emit(Event::Finished {
                what,
                elapsed: started.elapsed(),
            }),
            Err(e) => {
                warn!(error = %e, "keyboard clock not written");
                self.emit(Event::Failed(tr!(
                    "{what} failed: {error}",
                    what = t_dyn(&what),
                    error = e
                )));
            }
        }
    }

    /// Side LED. On the stock firmware it goes in the same config write as the lights (`light`, if
    /// they changed too), so flash is written only once.
    fn drive_side(&mut self, side: SideLight, light: Option<Lighting>) {
        let result = match self.conn {
            Conn::Project {
                side: true,
                wireless,
                ..
            } => {
                let result = open_project_on(wireless, self.device)
                    .and_then(|mut port| lighting::apply_side(&mut port, &side));
                self.note_project(result)
            }
            Conn::Project { .. } => {
                debug!("side LED stored; this project firmware does not change it right away");
                return;
            }
            Conn::Connected | Conn::Simulated => self
                .with_keyboard(|kb| {
                    kb.update_config(|c| {
                        side.write_to(c)?;
                        if let Some(l) = light {
                            l.write_to(c)?;
                        }
                        c.set_datetime(&Local::now().naive_local());
                        Ok(())
                    })
                })
                .map(|_| ()),
            _ => return,
        };
        match &result {
            Ok(()) => {
                self.schedule_save();
                info!(?side, "side LED applied");
                if let Some(l) = light {
                    self.applied.lighting = Some(l);
                }
            }
            Err(e) => warn!(error = %e, "side LED not applied"),
        }
        self.applied.side = Some(side);
        self.emit(Event::Side(result.map_err(|e| e.to_string())));
    }

    /// Applies the pending switch when the interval allows it.
    fn drive_auto(&mut self) {
        if !self.can_show() {
            return;
        }
        let Poll::WriteNow(target, state) = self.auto.poll(self.current_target(), Instant::now())
        else {
            return;
        };
        let started = Instant::now();
        let layout = self.layout.clone();
        let label = layout.target_label(target);
        if matches!(target, Target::Screen(i) if usize::from(i) >= layout.screens.len()) {
            // The screens changed after configuring: not a keyboard error.
            debug!(%state, screen = %label, "the state's screen does not exist");
            self.emit(Event::Claude(tr!(
                "{state}: {screen}. Pick another screen in the list above.",
                state = t(state.label()),
                screen = label
            )));
            return;
        }
        let result = self.show(target);
        if self.is_project() {
            // Only changes the keyboard's RAM, with no wear: no interval needed between switches.
            if result.is_err() {
                self.auto.retry(target, state, Instant::now());
            }
        } else {
            self.auto.note_write(Instant::now());
        }
        let now = Local::now().format("%H:%M:%S");
        match result {
            Ok(config) => {
                info!(
                    %state,
                    screen = %label,
                    ms = started.elapsed().as_millis() as u64,
                    "automatic switch"
                );
                let event = Event::Config(config);
                self.track(&event);
                self.emit(event);
                self.emit(Event::Claude(tr!(
                    "{state}: {screen} at {time}",
                    state = t(state.label()),
                    screen = label,
                    time = now
                )));
            }
            Err(e) => {
                warn!(error = %e, "automatic switch failed");
                if matches!(e, Error::NotFound) {
                    self.set_conn(Conn::NotFound);
                }
                self.emit(Event::Claude(tr!(
                    "{state}: switching to {screen} failed ({error})",
                    state = t(state.label()),
                    screen = label,
                    error = e
                )));
            }
        }
    }

    fn with_keyboard<R>(
        &mut self,
        op: impl FnOnce(&mut Keyboard<&mut dyn Transport>) -> gmk87_proto::Result<R>,
    ) -> gmk87_proto::Result<R> {
        match &mut self.backend {
            Backend::Sim(sim) => op(&mut Keyboard::new(sim as &mut dyn Transport)),
            Backend::Hid => {
                let mut transport = open_keyboard_on(self.device)?;
                let result = op(&mut Keyboard::new(&mut transport as &mut dyn Transport));
                if result.is_ok() && self.conn != Conn::Connected {
                    self.conn = Conn::Connected;
                    let _ = self.events.send(Event::Conn(Conn::Connected));
                }
                result
            }
        }
    }
}

/// Keys to send to go from one set of remaps to another: (layer, position, function).
fn key_changes(old: &[Remap], new: &[Remap]) -> Vec<(u8, u8, u16)> {
    let same = |a: &Remap, b: &Remap| (a.layer, a.position) == (b.layer, b.position);
    let restored = old
        .iter()
        .filter(|o| !new.iter().any(|n| same(o, n)))
        .map(|o| (o.layer, o.position, o.original));
    let changed = new
        .iter()
        .filter(|n| !old.contains(n))
        .map(|n| (n.layer, n.position, n.code));
    restored.chain(changed).collect()
}

/// Shows a screen that is already stored: reads the config, changes only what is needed and writes it.
fn show_target(
    kb: &mut Keyboard<&mut dyn Transport>,
    layout: &Layout,
    target: Target,
) -> gmk87_proto::Result<Config> {
    let step = match target {
        Target::Screen(i) => layout.step_now(i),
        Target::Clock => 0,
    };
    kb.update_config(|c| {
        layout.apply(c, target, step)?;
        c.set_datetime(&Local::now().naive_local());
        Ok(())
    })
}

/// Splits the screens into what the upload understands: the first in slot 0 and the others, in
/// sequence, in slot 1 (a black frame if there are no others).
fn join_screens(screens: &[Screen]) -> gmk87_proto::Result<(Animation, Animation)> {
    let (first, rest) = screens.split_first().ok_or(Error::NoFrames)?;
    let rest = if rest.is_empty() {
        Animation::solid([0, 0, 0])
    } else {
        let frames: Vec<_> = rest
            .iter()
            .flat_map(|s| s.animation.frames().iter().cloned())
            .collect();
        let delays = vec![100; frames.len()];
        Animation::from_frames(frames, delays)?
    };
    Ok((first.animation.clone(), rest))
}

/// Gives the simulator a pace similar to the real keyboard, so the progress bar shows up.
struct SlowTransport<T> {
    inner: T,
    writes: u32,
}

impl<T> SlowTransport<T> {
    fn new(inner: T) -> Self {
        Self { inner, writes: 0 }
    }
}

impl<T: Transport> Transport for SlowTransport<T> {
    fn write(&mut self, packet: &Packet) -> gmk87_proto::Result<()> {
        self.writes = self.writes.wrapping_add(1);
        if self.writes.is_multiple_of(40) {
            thread::sleep(Duration::from_millis(4));
        }
        self.inner.write(packet)
    }

    fn read(&mut self, timeout: Duration) -> gmk87_proto::Result<Option<Vec<u8>>> {
        self.inner.read(timeout)
    }
}

/// Over Bluetooth the keyboard may not show the vendor ID: look it up by name.
fn gmk87_by_bluetooth() -> bool {
    list_interfaces(ListFilter::All).is_ok_and(|list| {
        list.iter().any(|i| {
            i.bluetooth
                && [&i.product, &i.manufacturer]
                    .into_iter()
                    .flatten()
                    .any(|n| n.to_uppercase().contains("GMK87"))
        })
    })
}

/// Palette of whoever uses the video.
fn palette_of(owner: VideoOwner) -> [[u8; 3]; 256] {
    match owner {
        VideoOwner::Game => crate::minigame::palette(),
        VideoOwner::Live => crate::nowplaying::palette(),
    }
}
