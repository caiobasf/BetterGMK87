//! Thread that talks to the keyboard. The UI only sends requests and receives events, so it
//! never freezes waiting on USB.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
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
use crate::factory_reset::Way;
use crate::firmware_backup;
use crate::i18n::{t, t_dyn};
use crate::keyboard_settings::{GlobalLight, KeyboardSettings, Plan, Remap};
use crate::minigame::Palette;
use crate::screens::{Layout, ScreenKind, Target};
use crate::sent::{frame_data, layout_of, Screen, Sent, Stored};
use crate::shortcuts::Action;
use crate::status::{self, Usage};
use crate::tr;

const PROBE_INTERVAL: Duration = Duration::from_secs(2);
const BATTERY_INTERVAL: Duration = Duration::from_secs(60);

const IDENTIFY_INTERVAL: Duration = Duration::from_secs(10);

/// Wireless idle limit before the screen is re-checked (only on a Claude state).
const PROJECT_STALE: Duration = Duration::from_secs(15);

/// Debounce before saving the settings to the keyboard (v8).
const SAVE_AFTER: Duration = Duration::from_secs(4);

const HOTKEY_HOLD: Duration = Duration::from_secs(30);

pub enum Request {
    Refresh,
    SyncTime,
    Show(Target),
    Upload(Box<UploadJob>),
    /// `hook` is the originating event, for the log.
    Claude {
        state: ClaudeState,
        hook: Option<String>,
    },
    ClaudeSettings(ClaudeSettings),
    Usage(Usage),
    StatusNow,
    Shortcut(Action),
    /// Only what changed goes to the keyboard. Not `saved`: shown, but kept out of its memory (v8).
    Keyboard {
        settings: Box<KeyboardSettings>,
        saved: bool,
    },
    /// Over all the lights: on or off, brightness and rest.
    GlobalLight(GlobalLight),
    ReadKeys,
    ListDevices,
    /// `None`: go back to finding the GMK87 on its own.
    UseDevice(Option<DeviceId>),
    /// Rewrites the system graphics (pages 0-3): the keyboard clock.
    WriteClock(Vec<u8>),
    Backup,
    /// Writes the macro buffer to RAM (v8) and saves it.
    WriteMacros(Vec<u8>),
    Banks,
    /// Updater write: cable only, v8 confirmed, backup done first.
    FlashFirmware(Vec<u8>),
    /// `true`: the image under test becomes permanent; `false`: undo on power-cycle.
    Confirm(bool),
    /// First v8 install, from factory V0105 after a power-cycle (like the `flasher` tool).
    FlashFromFactory(Vec<u8>),
    /// The firmware part of going back to factory, the way the user confirmed.
    FactoryReset(Way),
    /// Palette indices and their colors; only the latest counts; the first opens the video.
    GameFrame(Vec<u8>, Arc<Palette>),
    /// Gives the screen back to its animation.
    GameEnd,
    /// Palette indices of [`crate::nowplaying`]; the minigame has priority over it.
    LiveFrame(Vec<u8>),
    LiveEnd,
}

/// Who owns the video.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VideoOwner {
    Game,
    Live,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameScreen {
    OnKeyboard,
    /// This connection has no video.
    WindowOnly,
    /// Keyboard went back to its animation until the game continues.
    Idle,
    /// Video failed; retries shortly.
    Failed(String),
}

/// Max block packets per minigame frame; the rest goes in the next ones.
const GAME_BUDGET: usize = 30;
/// Resend the last frame: after 10 s without packets the keyboard returns to its animation.
const GAME_KEEPALIVE: Duration = Duration::from_secs(3);
const GAME_RETRY: Duration = Duration::from_secs(2);
/// No new frame this long: back to the animation; the next frame reopens the video.
const GAME_IDLE: Duration = Duration::from_secs(30);

/// A Claude Code event pauses the live screen this long.
const LIVE_HOLD: Duration = Duration::from_secs(10);

/// Attempts without an answer over 2.4G before the window says so.
const AWAY_AFTER: u8 = 3;

struct GameLink {
    video: gmk87_proto::video::Video<Box<dyn Transport>>,
    palette: Arc<Palette>,
    sent_at: Instant,
    fed_at: Instant,
}

/// Rewrites all the keyboard's screens.
pub struct UploadJob {
    pub screens: Vec<Screen>,
    pub show: Target,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conn {
    Unknown,
    /// Configuration interface present (USB cable).
    Connected,
    /// Only the 2.4G receiver, and it did not answer as project firmware.
    Receiver,
    /// Project firmware, over 2.4G or the cable; the flags are what this version supports.
    Project {
        version: u8,
        wireless: bool,
        upload: bool,
        lights: bool,
        video: bool,
        side: bool,
        system: bool,
        read_flash: bool,
        read_images: bool,
        features2: Features2,
    },
    /// Paired over Bluetooth: listed, but not configured by the app.
    Bluetooth,
    /// Manufacturer device without the configuration interface.
    Unsupported,
    NotFound,
    Simulated,
    Error(String),
}

pub enum Event {
    Conn(Conn),
    State(DeviceState),
    Config(Config),
    /// Screens stored on the keyboard and which one is showing now.
    Layout(Layout, Option<Target>),
    Started(String),
    Progress(Progress),
    Finished {
        what: String,
        elapsed: Duration,
    },
    Failed(String),
    /// Last state, switch done/postponed.
    Claude(String),
    Usage(Usage),
    Status(String),
    /// Lights the keyboard already had on connect.
    Lights(Lighting),
    /// Function of each key per layer, the VIA protocol and the macro buffer.
    Keys {
        layers: Vec<Vec<u16>>,
        protocol: u16,
        macros: Vec<u8>,
    },
    /// Lights and keys did not reach the keyboard's own memory (v8).
    NotSavedOnKeyboard(String),
    /// The macro buffer now on the keyboard.
    MacrosWritten(Vec<u8>),
    /// `None` when the connection does not report it (v9).
    Battery(Option<gmk87_proto::project_store::Battery>),
    Banks(Result<Banks, String>),
    Keyboard(Result<(), String>),
    /// No answer over 2.4G for a while: what is missing goes when the keyboard is back.
    KeyboardAway,
    Side(Result<(), String>),
    BackupDone(Result<PathBuf, String>),
    /// The factory firmware is in place: the app erases the settings.
    FactoryReset(Way),
    /// Side LED the keyboard already had on connect (v7).
    SideLight(SideLight),
    Devices(Result<Vec<DeviceSummary>, String>),
    Game(GameScreen),
}

pub struct WorkerHandle {
    tx: Sender<Request>,
    pub events: Receiver<Event>,
}

impl WorkerHandle {
    /// For other threads (the pipe server): sends requests bypassing the window.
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
    let (claude, keyboard) = (settings.hook_rules(), settings.keyboard.clone());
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
                keyboard_saved: true,
                global: GlobalLight::default(),
                asleep: false,
                waking: None,
                missed: 0,
                save_missed: 0,
                trouble: false,
                device,
                sim_absent: absent,
                applied: Applied::default(),
                keyboard_due: None,
                save_due: None,
                frame_due: None,
                game: None,
                game_frame: None,
                game_palette: Arc::new(crate::minigame::palette()),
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
    /// Opens the HID interface per operation and closes it at the end.
    Hid,
    Sim(SlowTransport<SimulatedKeyboard>),
}

struct Worker {
    backend: Backend,
    conn: Conn,
    events: Sender<Event>,
    notify: Box<dyn Fn() + Send>,
    auto: AutoSwitch,
    layout: Layout,
    /// What the screen shows (and the step, if an app clock), per the last config.
    current: Option<(Target, u8)>,
    /// Last clock step attempted, to avoid repeating a failed write.
    clock_tried: Option<(Target, u8)>,
    last_state: Option<ClaudeState>,
    usage: Option<Usage>,
    /// Last status screen upload and the numbers it showed.
    status_last: Option<(Instant, Usage)>,
    sent_dir: PathBuf,
    /// Connection on which the keyboard answered that it is **not** the project firmware.
    plain: Option<Conn>,
    identified_at: Option<Instant>,
    /// Last successful exchange with the project firmware.
    project_io: Option<Instant>,
    keyboard: KeyboardSettings,
    /// `keyboard` is what the user saved, not a preview.
    keyboard_saved: bool,
    global: GlobalLight,
    /// The lights are off because nobody is using the computer.
    asleep: bool,
    /// Failed attempts to bring the lights back after a rest; `None` once they are back.
    waking: Option<u8>,
    /// Attempts in a row with no answer over 2.4G: lights and keys, and saving to the keyboard.
    missed: u8,
    save_missed: u8,
    /// The window shows an error or a wait that the next success must clear.
    trouble: bool,
    /// Device picked by hand, when the GMK87 is not recognized on its own.
    device: Option<DeviceId>,
    /// Simulator with no keyboard until the user picks a device (to test the UI).
    sim_absent: bool,
    applied: Applied,
    keyboard_due: Option<Instant>,
    save_due: Option<Instant>,
    /// Next frame of an app-drawn effect (sound).
    frame_due: Option<Instant>,
    game: Option<GameLink>,
    game_frame: Option<Vec<u8>>,
    game_palette: Arc<Palette>,
    game_dirty: bool,
    game_retry: Option<Instant>,
    game_screen: Option<GameScreen>,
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

/// From the record's timestamp, to avoid resending right after the app reopens.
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
            if let Some(d) = self.next_idle() {
                wait = wait.min(d);
            }
            if let Some(due) = self.save_due.filter(|_| !self.resting()) {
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
                    // Dragging a control floods requests: only the latest state matters.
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
            self.drive_idle();
            self.drive_battery(&mut next_battery, &mut battery_on);
            self.drive_game();
            // A running minigame owns the screen: switches wait.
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
        self.save_missed = 0;
        self.back_in_reach();
        self.reapply_keyboard();
        true
    }

    /// Lists interfaces only (opens nothing); reads the state once on connect.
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
                // Usage page may be 0: fall back to interface 3 of the cable PID.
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

    /// Asks once per connection; re-asks every [`IDENTIFY_INTERVAL`] while the keyboard is asleep.
    fn probe_project(&mut self, base: Conn) {
        let wireless = base == Conn::Receiver;
        let known = matches!(self.conn, Conn::Project { wireless: w, .. } if w == wireless);
        if known || self.plain.as_ref() == Some(&base) {
            return;
        }
        if self.conn != base {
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

    fn can_show(&self) -> bool {
        self.is_project() || matches!(self.conn, Conn::Connected | Conn::Simulated)
    }

    fn publish(&mut self, config: Config) {
        let event = Event::Config(config);
        self.track(&event);
        self.emit(event);
    }

    fn project_config(&mut self) -> gmk87_proto::Result<Config> {
        let Conn::Project { wireless, .. } = self.conn else {
            return Err(Error::NotProjectFirmware);
        };
        let result =
            open_project_on(wireless, self.device).and_then(|mut p| project::identify(&mut p));
        self.note_project(result.map(|i| i.config))
    }

    /// Reads the battery on connect (v9), then every minute.
    fn drive_battery(&mut self, next: &mut Instant, on: &mut bool) {
        let Conn::Project {
            wireless,
            features2,
            ..
        } = self.conn
        else {
            if std::mem::take(on) {
                crate::clock_live::note_battery(None);
                self.emit(Event::Battery(None));
            }
            return;
        };
        if !features2.battery() {
            if std::mem::take(on) {
                crate::clock_live::note_battery(None);
                self.emit(Event::Battery(None));
            }
            return;
        }
        // Asking would keep a wireless keyboard awake.
        if *on && (self.asleep || Instant::now() < *next) {
            return;
        }
        *on = true;
        *next = Instant::now() + BATTERY_INTERVAL;
        let result =
            open_project_on(wireless, self.device).and_then(|mut p| project_store::battery(&mut p));
        match self.note_project(result) {
            Ok(b) => {
                debug!(?b, "battery");
                crate::clock_live::note_battery(Some(b));
                self.emit(Event::Battery(Some(b)));
            }
            Err(e) => debug!(error = %e, "battery not read"),
        }
    }

    /// A non-project answer drops the connection back to plain (the keyboard returned to stock).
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

    /// No answer over 2.4G: a lost packet or a sleeping keyboard, not a refusal.
    fn out_of_reach(&self, e: &Error) -> bool {
        matches!(self.conn, Conn::Project { wireless: true, .. })
            && matches!(e, Error::Timeout { .. })
    }

    /// Lights and keys did not get there: what is missing is sent again later.
    fn try_later(&mut self) {
        self.missed = self.missed.saturating_add(1);
        self.keyboard_due = Some(Instant::now() + retry_after(self.missed));
        if self.missed == AWAY_AFTER && !self.resting() {
            self.trouble = true;
            self.emit(Event::KeyboardAway);
        }
    }

    fn back_in_reach(&mut self) {
        self.missed = 0;
        if std::mem::take(&mut self.trouble) {
            self.emit(Event::Keyboard(Ok(())));
        }
    }

    fn show(&mut self, target: Target) -> gmk87_proto::Result<Config> {
        let layout = self.layout.clone();
        let Conn::Project { wireless, .. } = self.conn else {
            return self.with_keyboard(|kb| show_target(kb, &layout, target));
        };
        let step = match target {
            Target::Screen(i) => layout.step_now(i),
            Target::Clock => 0,
        };
        let device = self.device;
        let switch = || {
            open_project_on(wireless, device).and_then(|mut port| {
                let mut config = project::identify(&mut port)?.config;
                layout.place(&mut config, target, step)?;
                if config.frame_delay_ms() < MIN_FRAME_DELAY_MS {
                    config.set_frame_delay_ms(DEFAULT_FRAME_DELAY_MS)?;
                }
                project::show(&mut port, &config)?;
                Ok(config)
            })
        };
        let mut result = switch();
        // It only changes the keyboard's RAM: a lost answer is worth another try.
        for _ in 0..2 {
            if result.as_ref().is_err_and(|e| self.out_of_reach(e)) {
                result = switch();
            }
        }
        self.note_project(result)
    }

    fn can_upload(&self) -> bool {
        matches!(
            self.conn,
            Conn::Connected | Conn::Simulated | Conn::Project { upload: true, .. }
        )
    }

    /// Sends only the frames that differ from those already on the keyboard.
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
            Request::Keyboard { settings, saved } => {
                self.keyboard = *settings;
                self.keyboard_saved = saved;
                if saved {
                    // What is showing may already be applied, from before it was saved.
                    self.schedule_save();
                }
                // Stock firmware writes every setting to flash: wait until the user stops.
                let wait = if self.conn == Conn::Connected { 700 } else { 0 };
                self.keyboard_due = Some(Instant::now() + Duration::from_millis(wait));
                return;
            }
            Request::GlobalLight(global) => {
                self.global = global;
                if self.keyboard_saved {
                    self.schedule_save();
                }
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
            Request::FactoryReset(way) => return self.factory_reset(way),
            Request::GameFrame(frame, palette) => {
                self.video_owner = VideoOwner::Game;
                self.game_palette = palette;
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
                self.game_palette = Arc::new(crate::nowplaying::palette());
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
                    // First screen goes to slot 0, the rest together in slot 1.
                    show_target(kb, &layout, show).map(Event::Config)
                }
                _ => unreachable!(),
            }),
        };
        if writes && !self.is_project() {
            // A failed write may still have changed something: counts toward the interval.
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

    fn track(&mut self, event: &Event) {
        let config = match event {
            Event::State(state) => &state.config,
            Event::Config(config) => config,
            _ => return,
        };
        // Record not matching the counts: another program rewrote the images; trust two slots.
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
        // The live screen steps aside for a while, so the screen for this state shows. Not when
        // these rules are off: then the live screen is the hook in use.
        if self.auto.settings().enabled
            && self.video_owner == VideoOwner::Live
            && self.game_frame.is_some()
        {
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

    /// See [`PROJECT_STALE`]. No answer: leave things as they are; the switch reports it.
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
        // With the status screen as the hook in use, no "task finished" event arrives: the new
        // numbers are the cue (the interval still holds).
        if !self.auto.settings().enabled {
            self.refresh_status(false);
        }
    }

    /// Resends the last upload with the status screen; without `force`, only when due.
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

    /// Advances an app clock to the frame for the current time.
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

    /// The factory firmware writes every change to its flash: there the lights never rest.
    fn may_rest(&self) -> bool {
        self.global.on
            && self.global.idle_minutes > 0
            && self.keyboard.forced.is_none()
            && !(self.video_owner == VideoOwner::Game && self.game_frame.is_some())
            && (self.is_project() || self.conn == Conn::Simulated)
    }

    /// The lights on the keyboard are not the user's: nothing may be saved in its memory.
    fn resting(&self) -> bool {
        self.asleep || self.waking.is_some()
    }

    fn dark(&self) -> bool {
        self.asleep || !self.global.on
    }

    fn next_idle(&self) -> Option<Duration> {
        if self.asleep {
            return Some(Duration::from_millis(300));
        }
        let limit = Duration::from_secs(u64::from(self.global.idle_minutes) * 60);
        self.may_rest().then(|| {
            limit
                .saturating_sub(crate::computer::idle())
                .max(Duration::from_millis(500))
        })
    }

    fn drive_idle(&mut self) {
        let rest = self.may_rest() && self.global.rests(crate::computer::idle());
        if rest == self.asleep {
            return;
        }
        info!(rest, "lights and computer use");
        self.asleep = rest;
        self.waking = (!rest).then_some(0);
        self.keyboard_due = Some(Instant::now());
    }

    /// After a rest the keyboard itself may be asleep: the lights are sent until they arrive.
    fn note_waking(&mut self, ok: bool) {
        if let Some(n) = self.waking {
            let n = n.saturating_add(1);
            self.waking = (!ok).then_some(n);
            if !ok {
                self.keyboard_due = Some(Instant::now() + retry_after(n));
            }
        }
    }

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
        let global = self.global;
        let (light, colors, drawn) = match want.plan(frames) {
            Plan::Direct { light, keys } if want.forced.is_some() => (light, keys, false),
            _ if self.dark() => {
                let off = Lighting {
                    effect: 0,
                    ..Lighting::default()
                };
                (off, want.key_colors(), false)
            }
            Plan::Direct { light, keys } => (global.dim(light), keys, false),
            Plan::Composed => {
                // Blended here: each layer already carries its own brightness.
                let light = Lighting {
                    effect: PER_KEY,
                    brightness: MAX_BRIGHTNESS,
                    ..Lighting::default()
                };
                (
                    light,
                    global.dim_keys(crate::layers::compose(&want, crate::layers::clock())),
                    true,
                )
            }
        };
        let new_light = want.lights_set && self.applied.lighting != Some(light);
        let new_colors =
            want.lights_set && light.effect == PER_KEY && self.applied.key_colors != Some(colors);
        let side = if self.dark() {
            SideLight {
                mode: lighting::SIDE_OFF,
                ..want.side.light()
            }
        } else {
            global.dim_side(want.side.light())
        };
        let resting = self.resting();
        let mut side_ok = true;
        let new_side = want.side.set && self.applied.side != Some(side);
        if new_side {
            // On the stock firmware, lights and side LED go in a single write.
            let together = new_light && !self.is_project() && light.effect != PER_KEY;
            side_ok = self.drive_side(side, together.then_some(light));
        }
        let new_light = want.lights_set && self.applied.lighting != Some(light);
        if !new_light && !new_colors && want.remaps == self.applied.remaps {
            self.note_waking(side_ok);
            if side_ok {
                self.back_in_reach();
            }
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
            if !frame_only && self.keyboard_saved && !resting {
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
        let lost = result.as_ref().is_err_and(|e| self.out_of_reach(e));
        if lost {
            self.try_later();
        }
        self.note_waking(side_ok && result.is_ok());
        match &result {
            Err(e) => {
                if lost && self.missed > 1 {
                    debug!(error = %e, missed = self.missed, "lights or keys still not applied");
                } else {
                    warn!(error = %e, "lights or keys not applied");
                }
                if drawn {
                    // Try the next frame a bit later.
                    let later = Instant::now() + Duration::from_secs(2);
                    self.frame_due = Some(self.keyboard_due.filter(|_| lost).unwrap_or(later));
                }
                if lost {
                    return;
                }
            }
            Ok(()) => {
                if side_ok {
                    self.back_in_reach();
                }
                if frame_only {
                    return;
                }
            }
        }
        if resting {
            // Not something the user asked for: no message.
            return;
        }
        self.trouble |= result.is_err();
        self.emit(Event::Keyboard(result.map_err(|e| e.to_string())));
    }

    fn drive_frames(&mut self) {
        let lights = matches!(self.conn, Conn::Project { lights: true, .. });
        let composed = matches!(self.keyboard.plan(true), Plan::Composed);
        if !lights || !self.keyboard.lights_set || !composed || self.dark() {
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

    /// When the minigame needs the loop again: pending frame, keepalive or video retry.
    fn game_due(&self) -> Option<Instant> {
        self.game_frame.as_ref()?;
        match &self.game {
            Some(_) if self.game_dirty => Some(Instant::now()),
            Some(link) => Some(link.sent_at + GAME_KEEPALIVE),
            None if self.game_dirty => Some(self.game_retry.unwrap_or_else(Instant::now)),
            None => None,
        }
    }

    /// `None`: this connection has no video (cable and v6 only).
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
        video.set_palette(&self.game_palette)?;
        info!(owner = ?self.video_owner, "video opened");
        Ok(Some(GameLink {
            video,
            palette: self.game_palette.clone(),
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

    /// Sends the latest frame, and resends it so a paused game keeps the video open.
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
        let palette = if link.palette == self.game_palette {
            Ok(())
        } else {
            link.palette = self.game_palette.clone();
            link.video.set_palette(&link.palette)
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

    /// Read-only on the keyboard. Reads the data area twice (it has no CRC of its own).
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
                let contents = firmware_backup::Contents {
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
                firmware_backup::save(&contents, origin)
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

    /// v8 settings stay in RAM until saved; debounced so a dragged control does not wear flash.
    fn schedule_save(&mut self) {
        if self.features2().save() {
            self.save_due = Some(Instant::now() + SAVE_AFTER);
        }
    }

    fn drive_save(&mut self) {
        if self.resting() || self.save_due.is_none_or(|t| Instant::now() < t) {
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
        match result {
            Ok(_) => self.save_missed = 0,
            Err(e) if self.out_of_reach(&e) => {
                self.save_missed = self.save_missed.saturating_add(1);
                self.save_due = Some(Instant::now() + retry_after(self.save_missed));
                if self.save_missed == AWAY_AFTER {
                    let e = t("no answer over 2.4G; the app keeps trying");
                    self.emit(Event::NotSavedOnKeyboard(e.to_string()));
                }
            }
            Err(e) => self.emit(Event::NotSavedOnKeyboard(e.to_string())),
        }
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
                self.emit(Event::MacrosWritten(buffer.to_vec()));
                self.schedule_save();
                self.read_keyboard(false);
            }
            Err(e) => {
                warn!(error = %e, "macros not written");
                self.emit(Event::Keyboard(Err(e.to_string())));
            }
        }
    }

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

    /// Can brick the keyboard: every precondition is checked here (CODE_NOTES_APP_SYSTEM.md,
    /// "worker.rs").
    fn try_flash(&mut self, image: &[u8]) -> Result<(), String> {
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
            let backups = firmware_backup::list();
            if !backups.iter().any(|b| b.has_factory() && b.has_flash()) {
                return Err(t(
                    "first make a backup that includes the factory firmware and the flash",
                )
                .into());
            }
            Ok(())
        };
        check()?;
        let banks = self.read_banks().map_err(|e| e.to_string())?;
        if !banks.can_update() {
            return Err(
                t("a version is being tested: confirm it or turn the keyboard off first").into(),
            );
        }
        self.emit(Event::Started(crate::app::FLASH.into()));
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
        result.map_err(|e| e.to_string())?;
        info!("firmware flashed; the keyboard restarts");
        self.set_conn(Conn::Unknown);
        Ok(())
    }

    fn flash_firmware(&mut self, image: &[u8]) {
        let what = crate::app::FLASH.to_string();
        let started = Instant::now();
        match self.try_flash(image) {
            Ok(()) => self.emit(Event::Finished {
                what,
                elapsed: started.elapsed(),
            }),
            Err(e) => {
                warn!(error = %e, "firmware not flashed");
                self.emit(Event::Failed(tr!(
                    "{what}: {error}",
                    what = t_dyn(&what),
                    error = e
                )));
            }
        }
    }

    fn factory_reset(&mut self, asked: Way) {
        match self.try_factory_reset(asked) {
            Ok(()) => {
                info!(?asked, "factory firmware in place");
                self.emit(Event::FactoryReset(asked));
            }
            Err(e) => {
                warn!(error = %e, ?asked, "not back to factory");
                // The keyboard's own copy of the settings may already be gone: save it again.
                self.schedule_save();
                self.emit(Event::Failed(tr!(
                    "The keyboard did not go back to factory, and your settings were kept: {error}",
                    error = e
                )));
            }
        }
    }

    /// Decides again from what the keyboard says now: it may have changed since the confirmation.
    fn try_factory_reset(&mut self, asked: Way) -> Result<(), String> {
        let original = firmware_backup::original(&firmware_backup::list());
        let banks = if self.features2().banks() {
            Some(self.read_banks().map_err(|e| e.to_string())?)
        } else {
            None
        };
        let crc = original.as_ref().map(|o| o.crc);
        if crate::factory_reset::way(&self.conn, banks, crc)? != asked {
            return Err(t("the keyboard changed meanwhile; try again").into());
        }
        let image = match (asked, &original) {
            (Way::Flash { crc }, Some(o)) => {
                let image = std::fs::read(&o.file).map_err(|e| e.to_string())?;
                let found = gmk87_proto::chip::check_image(&image).map_err(|e| e.to_string())?;
                if found != crc {
                    return Err(t("the backup changed meanwhile; nothing was written").into());
                }
                Some(image)
            }
            _ => None,
        };
        if self.features2().save() {
            self.save_due = None;
            let erased = open_project_on(false, self.device)
                .and_then(|mut p| project_store::erase_saved(&mut p));
            // Only the project firmware reads that copy: not a reason to stop.
            if let Err(e) = self.note_project(erased) {
                warn!(error = %e, "settings saved on the keyboard not erased");
            }
        }
        match (asked, image) {
            (Way::Flash { .. }, Some(image)) => self.try_flash(&image),
            (Way::RollBack, _) => {
                let r = open_project_on(false, self.device)
                    .and_then(|mut p| gmk87_proto::firmware_update::roll_back(&mut p));
                self.note_project(r).map_err(|e| e.to_string())
            }
            _ => Ok(()),
        }
    }

    /// Can brick the keyboard: factory V0105 over the cable only; nothing is retried.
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
        if !firmware_backup::list()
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

    /// Stock firmware: goes in the same config write as `light`, so flash is written once.
    /// Returns whether it arrived.
    fn drive_side(&mut self, side: SideLight, light: Option<Lighting>) -> bool {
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
                return true;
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
            _ => return true,
        };
        match &result {
            Ok(()) => {
                if self.keyboard_saved && !self.resting() {
                    self.schedule_save();
                }
                info!(?side, "side LED applied");
                if let Some(l) = light {
                    self.applied.lighting = Some(l);
                }
            }
            Err(e) if self.out_of_reach(e) => {
                debug!(error = %e, "side LED not applied; it is sent again later");
                self.try_later();
                return false;
            }
            Err(e) => warn!(error = %e, "side LED not applied"),
        }
        let ok = result.is_ok();
        // A light that did not change with the rest is sent again when it ends.
        self.applied.side = (ok || !self.resting()).then_some(side);
        if !self.resting() {
            self.emit(Event::Side(result.map_err(|e| e.to_string())));
        }
        ok
    }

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
            // RAM only, no wear: no interval needed between switches.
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

/// First screen in slot 0, the others in sequence in slot 1 (a black frame if none).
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

/// Paces the simulator like the real keyboard so the progress bar shows.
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

/// Seconds until the next attempt, after `missed` in a row without an answer.
fn retry_after(missed: u8) -> Duration {
    Duration::from_secs(if missed <= 5 { 2 } else { 15 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lost_answers_are_retried_ever_less_often() {
        assert_eq!(retry_after(1), Duration::from_secs(2));
        assert_eq!(retry_after(5), Duration::from_secs(2));
        assert_eq!(retry_after(6), Duration::from_secs(15));
        assert_eq!(retry_after(u8::MAX), Duration::from_secs(15));
    }
}
