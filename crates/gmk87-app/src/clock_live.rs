//! Clocks drawn by the app every second and sent as live video: seconds, weekday, processor and
//! memory. Needs firmware v6 over the cable, with the app open.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{DateTime, Datelike, Local, Timelike};
use gmk87_proto::project_store::{Battery, Charge};
use gmk87_proto::video;
use image::RgbImage;
use serde::{Deserialize, Serialize};

use crate::canvas::{polar, Align, Canvas, Font, Ink, Point, Rgb};
use crate::clock_designs::{battery, short, Parts};
use crate::computer::{Load, Meter};
use crate::i18n::t;
use crate::worker::Request;

const INK: Rgb = [255, 255, 255];
const SOFT: Rgb = [160, 160, 160];
const DIM: Rgb = [40, 40, 40];

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LiveFace {
    #[default]
    Stripes,
    Dashboard,
    Analog,
    Orbit,
    Tachometer,
}

impl LiveFace {
    pub const ALL: [Self; 5] = [
        Self::Stripes,
        Self::Dashboard,
        Self::Analog,
        Self::Orbit,
        Self::Tachometer,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Stripes => t("Racing stripes"),
            Self::Dashboard => t("Dashboard"),
            Self::Analog => t("Analog"),
            Self::Orbit => t("Orbit"),
            Self::Tachometer => t("Tachometer"),
        }
    }
}

/// One moment to draw.
#[derive(Clone)]
pub struct Moment {
    pub now: DateTime<Local>,
    pub load: Load,
    /// Percent and whether it is charging, when the keyboard tells.
    pub battery: Option<(u8, bool)>,
}

/// The keyboard's last answer, kept by the worker: 0 to 100, +128 while charging; 255 is unknown.
static BATTERY: AtomicU8 = AtomicU8::new(255);

pub fn note_battery(b: Option<Battery>) {
    let value = b.map_or(255, |b| {
        b.percent.min(100) | if b.charge == Charge::Charging { 128 } else { 0 }
    });
    BATTERY.store(value, Ordering::Relaxed);
}

pub fn last_battery() -> Option<(u8, bool)> {
    match BATTERY.load(Ordering::Relaxed) {
        255 => None,
        v => Some((v & 127, v & 128 != 0)),
    }
}

/// What the thread draws; `None` while no live clock is in use.
pub type Shared = Arc<Mutex<Option<(LiveFace, Parts)>>>;

pub fn spawn(
    tx: Sender<Request>,
    first: Option<(LiveFace, Parts)>,
    spotify: Arc<crate::nowplaying::Shared>,
) -> Shared {
    let shared: Shared = Arc::new(Mutex::new(first));
    let reader = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("live-clock".into())
        .spawn(move || run(&reader, &tx, &spotify));
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "no live clock thread");
    }
    shared
}

fn run(shared: &Shared, tx: &Sender<Request>, spotify: &crate::nowplaying::Shared) {
    let mut meter = Meter::default();
    let mut showing = false;
    loop {
        let chosen = shared.lock().map_or(None, |s| *s);
        // A song playing takes the screen.
        let song = spotify.enabled.load(Ordering::Relaxed)
            && spotify
                .now
                .lock()
                .is_ok_and(|n| n.as_ref().is_some_and(|n| n.playing));
        let request = match chosen {
            Some((face, parts)) if !song => {
                showing = true;
                let moment = Moment {
                    now: Local::now(),
                    load: meter.load(),
                    battery: last_battery(),
                };
                Some(Request::LiveFrame(crate::nowplaying::indices(&render(
                    face, &parts, &moment,
                ))))
            }
            None if std::mem::take(&mut showing) && !song => Some(Request::LiveEnd),
            _ => None,
        };
        if request.is_some_and(|r| tx.send(r).is_err()) {
            return;
        }
        // Just after the second turns.
        let late = u64::from(Local::now().timestamp_subsec_millis() % 1000);
        std::thread::sleep(Duration::from_millis(1010 - late.min(1000)));
    }
}

pub fn render(face: LiveFace, parts: &Parts, m: &Moment) -> RgbImage {
    let mut c = Canvas::new(video::WIDTH, video::HEIGHT, [0; 3]);
    match face {
        LiveFace::Stripes => stripes(&mut c, parts, m),
        LiveFace::Dashboard => dashboard(&mut c, parts, m),
        LiveFace::Analog => analog(&mut c, parts, m),
        LiveFace::Orbit => orbit(&mut c, parts, m),
        LiveFace::Tachometer => tachometer(&mut c, parts, m),
    }
    c.image()
}

impl Moment {
    fn time(&self) -> String {
        self.now.format("%H:%M").to_string()
    }

    fn second(&self) -> f32 {
        self.now.second() as f32
    }

    fn weekday(&self) -> String {
        short(WEEKDAYS[self.now.weekday().num_days_from_monday() as usize])
    }

    fn date(&self) -> String {
        let month = short(crate::changelog::MONTHS[self.now.month0() as usize]);
        format!("{} {month}", self.now.day())
    }

    /// Name, value from 0 to 1 and text of each meter that is on.
    fn meters(&self, parts: &Parts) -> Vec<(&'static str, f32, String)> {
        let percent = |name, v: u8| (name, f32::from(v) / 100.0, format!("{v}%"));
        let mut out = Vec::new();
        if parts.system {
            out.push(percent("CPU", self.load.cpu));
            out.push(percent("RAM", self.load.memory));
        }
        if let Some((level, _)) = self.battery.filter(|_| parts.battery) {
            out.push(percent("BAT", level));
        }
        out
    }
}

fn corner_battery(c: &mut Canvas, parts: &Parts, m: &Moment, at: Point) {
    if let Some((level, charging)) = m.battery.filter(|_| parts.battery) {
        battery(c, at, f32::from(level) / 100.0, charging, INK, [98, 200, 90]);
    }
}

/// Each stripe is a measure: hour, minute, second, processor, memory and battery.
fn stripes(c: &mut Canvas, parts: &Parts, m: &Moment) {
    c.sky(&[(0.0, [12, 12, 14])]);
    c.text([10.0, 27.0], Align::Left, Font::Narrow, 52.0, &m.time(), INK);
    if parts.date {
        c.text([230.0, 17.0], Align::Right, Font::Narrow, 19.0, &m.weekday(), INK);
        c.text([230.0, 37.0], Align::Right, Font::Narrow, 19.0, &m.date(), SOFT);
    }
    let minute = m.now.minute() as f32 + m.second() / 60.0;
    let mut bars = vec![
        ("H", (m.now.hour() as f32 + minute / 60.0) / 24.0, m.now.hour().to_string()),
        ("M", minute / 60.0, m.now.minute().to_string()),
    ];
    if parts.seconds {
        bars.push(("S", m.second() / 59.0, m.now.second().to_string()));
    }
    bars.extend(m.meters(parts));
    let pitch = 78.0 / bars.len() as f32;
    let tall = (pitch - 3.0).min(16.0);
    for (i, ((name, value, text), color)) in bars.iter().zip(crate::theme::STRIPES).enumerate() {
        let y = 52.0 + pitch * i as f32;
        let mid = y + tall / 2.0;
        c.text([10.0, mid], Align::Left, Font::Narrow, 12.0, name, SOFT);
        c.rect([36.0, y, 168.0, tall], 0.0, DIM);
        let ink = [color.r(), color.g(), color.b()];
        c.rect([36.0, y, 168.0 * value.clamp(0.0, 1.0), tall], 0.0, ink);
        c.text([232.0, mid], Align::Right, Font::Narrow, 13.0, text, INK);
    }
}

fn dashboard(c: &mut Canvas, parts: &Parts, m: &Moment) {
    c.sky(&[(0.0, [8, 14, 30])]);
    let width = c.text([12.0, 32.0], Align::Left, Font::Narrow, 60.0, &m.time(), INK);
    if parts.seconds {
        let text = m.now.format("%S").to_string();
        c.text([20.0 + width, 43.0], Align::Left, Font::Narrow, 26.0, &text, [94, 200, 255]);
    }
    if parts.date {
        c.text([230.0, 19.0], Align::Right, Font::Narrow, 20.0, &m.weekday(), [94, 200, 255]);
        c.text([230.0, 42.0], Align::Right, Font::Narrow, 20.0, &m.date(), INK);
    }
    let meters = m.meters(parts);
    let tints = [[94, 200, 255], [186, 130, 255], [98, 220, 130]];
    let step = 240.0 / meters.len().max(1) as f32;
    for (i, (name, value, text)) in meters.iter().enumerate() {
        let ink = tints[if *name == "BAT" { 2 } else { i }];
        let at = [step * i as f32 + step / 2.0 - 14.0, 98.0];
        c.arc(at, 20.0, (0.0, 1.0), 6.0, DIM);
        if *value > 0.0 {
            c.arc(at, 20.0, (0.0, *value), 6.0, ink);
        }
        c.text(at, Align::Center, Font::Narrow, 14.0, name, INK);
        c.text([at[0] + 26.0, at[1]], Align::Left, Font::Narrow, 17.0, text, ink);
    }
}

fn hand(c: &mut Canvas, at: Point, turn: f32, long: f32, width: f32, ink: Rgb) {
    c.line(&[polar(at, -7.0, turn), polar(at, long, turn)], width, ink);
}

fn analog(c: &mut Canvas, parts: &Parts, m: &Moment) {
    c.sky(&[(0.0, [210, 210, 210])]);
    let (black, red): (Rgb, Rgb) = ([24, 24, 28], [224, 58, 62]);
    let at = [68.0, 66.0];
    c.circle(at, 62.0, black);
    c.circle(at, 58.0, [255, 255, 255]);
    for i in 0..60 {
        let turn = i as f32 / 60.0;
        let (from, width) = if i % 5 == 0 { (45.0, 3.4) } else { (51.0, 1.2) };
        c.line(&[polar(at, from, turn), polar(at, 53.0, turn)], width, black);
    }
    let minute = m.now.minute() as f32 + m.second() / 60.0;
    let hour = (m.now.hour() % 12) as f32 + minute / 60.0;
    hand(c, at, hour / 12.0, 30.0, 6.0, black);
    hand(c, at, minute / 60.0, 45.0, 4.4, black);
    if parts.seconds {
        hand(c, at, m.second() / 60.0, 48.0, 2.0, red);
    }
    c.circle(at, 5.0, red);

    let x = 148.0;
    c.text([x, 22.0], Align::Left, Font::Narrow, 36.0, &m.time(), black);
    if parts.date {
        c.text([x, 48.0], Align::Left, Font::Narrow, 18.0, &m.weekday(), red);
        c.text([x + 34.0, 48.0], Align::Left, Font::Narrow, 18.0, &m.date(), black);
    }
    for (i, (name, value, text)) in m.meters(parts).iter().enumerate() {
        let y = 70.0 + 21.0 * i as f32;
        c.text([x, y], Align::Left, Font::Narrow, 14.0, name, black);
        c.text([232.0, y], Align::Right, Font::Narrow, 14.0, text, black);
        c.rect([x, y + 8.0, 84.0, 4.0], 0.0, [160, 160, 160]);
        c.rect([x, y + 8.0, 84.0 * value, 4.0], 0.0, if i == 2 { red } else { black });
    }
}

fn orbit(c: &mut Canvas, parts: &Parts, m: &Moment) {
    c.sky(&[(0.0, [10, 6, 24])]);
    let at = [120.0, 66.0];
    let minute = m.now.minute() as f32 + m.second() / 60.0;
    let mut rings = vec![
        (59.0, ((m.now.hour() % 12) as f32 + minute / 60.0) / 12.0, [255, 92, 138]),
        (49.0, minute / 60.0, [255, 190, 80]),
    ];
    if parts.seconds {
        rings.push((39.0, m.second() / 60.0, [86, 226, 214]));
    }
    for (r, turn, ink) in rings {
        c.arc(at, r, (0.0, 1.0), 6.0, [51, 42, 102]);
        c.arc(at, r, (0.0, turn.max(0.004)), 6.0, ink);
        c.circle(polar(at, r, turn), 5.0, INK);
    }
    c.text(at, Align::Center, Font::Narrow, 27.0, &m.time(), INK);
    if parts.date {
        c.text([10.0, 16.0], Align::Left, Font::Narrow, 19.0, &m.weekday(), [255, 190, 80]);
        c.text([10.0, 36.0], Align::Left, Font::Narrow, 19.0, &m.date(), INK);
    }
    corner_battery(c, parts, m, [234.0, 16.0]);
    if parts.system {
        for (x, align, name, v) in [
            (10.0, Align::Left, "CPU", m.load.cpu),
            (230.0, Align::Right, "RAM", m.load.memory),
        ] {
            c.text([x, 97.0], align, Font::Narrow, 14.0, name, SOFT);
            c.text([x, 116.0], align, Font::Narrow, 21.0, &format!("{v}%"), INK);
        }
    }
}

/// The needle counts the seconds; without them, it shows the processor.
fn tachometer(c: &mut Canvas, parts: &Parts, m: &Moment) {
    c.sky(&[(0.0, [14, 14, 16])]);
    let (red, white): (Rgb, Rgb) = ([236, 48, 44], [240, 240, 236]);
    let at = [76.0, 72.0];
    let turn = |k: f32| -0.36 + 0.72 * k;
    c.arc(at, 64.0, (turn(5.0 / 6.0), turn(1.0)), 5.0, red);
    for i in 0..=30 {
        let k = i as f32 / 30.0;
        let big = i % 5 == 0;
        let ink = if i >= 25 { red } else { white };
        let from = if big { 52.0 } else { 58.0 };
        c.line(&[polar(at, from, turn(k)), polar(at, 64.0, turn(k))], if big { 3.0 } else { 1.2 }, ink);
        if big {
            let p = polar(at, 42.0, turn(k));
            c.text(p, Align::Center, Font::Narrow, 14.0, &(i / 5).to_string(), ink);
        }
    }
    let (value, name) = if parts.seconds {
        (m.second() / 60.0, "SEC x10")
    } else {
        (f32::from(m.load.cpu) / 100.0, "CPU")
    };
    c.text([at[0], 103.0], Align::Center, Font::Narrow, 11.0, name, SOFT);
    c.line(&[polar(at, -10.0, turn(value)), polar(at, 56.0, turn(value))], 3.6, red);
    c.circle(at, 8.0, [60, 60, 66]);
    c.circle(at, 4.0, Ink::Solid(white));

    c.text([232.0, 28.0], Align::Right, Font::Narrow, 44.0, &m.time(), white);
    if parts.date {
        let text = format!("{} {}", m.weekday(), m.date());
        c.text([232.0, 56.0], Align::Right, Font::Narrow, 17.0, &text, [255, 190, 70]);
    }
    for (i, (name, value, text)) in m.meters(parts).iter().enumerate() {
        let y = 78.0 + 19.0 * i as f32;
        c.text([152.0, y], Align::Left, Font::Narrow, 13.0, name, SOFT);
        // Lamps, like a shift light.
        for k in 0..8 {
            let on = *value * 8.0 > k as f32;
            let ink = match (on, k) {
                (false, _) => DIM,
                (true, 6..) if *name != "BAT" => red,
                (true, _) => white,
            };
            c.rect([176.0 + 4.0 * k as f32, y - 5.0, 3.0, 10.0], 0.0, ink);
        }
        c.text([234.0, y], Align::Right, Font::Narrow, 13.0, text, white);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn moment(second: u32) -> Moment {
        Moment {
            now: Local.with_ymd_and_hms(2026, 12, 22, 21, 47, second).unwrap(),
            load: Load { cpu: 34, memory: 61 },
            battery: Some((90, false)),
        }
    }

    #[test]
    fn every_face_moves_with_the_seconds_and_fits_the_video() {
        for face in LiveFace::ALL {
            let parts = Parts::default();
            let (a, b) = (moment(10), moment(11));
            let img = render(face, &parts, &a);
            assert_eq!((img.width(), img.height()), (240, 132));
            assert_ne!(img, render(face, &parts, &b), "{face:?} stands still");
            let still = Parts { seconds: false, ..parts };
            assert_ne!(img, render(face, &still, &a), "{face:?} ignores the option");
        }
    }

    #[test]
    fn battery_survives_the_trip_through_the_worker() {
        let b = |percent, charge| Some(Battery { percent, charge });
        note_battery(b(90, Charge::Discharging));
        assert_eq!(last_battery(), Some((90, false)));
        note_battery(b(100, Charge::Charging));
        assert_eq!(last_battery(), Some((100, true)));
        note_battery(b(100, Charge::Full));
        assert_eq!(last_battery(), Some((100, false)));
        note_battery(None);
        assert_eq!(last_battery(), None);
    }
}
