//! "Sound" effect: keys follow what the computer is playing (nothing is recorded). The app draws
//! the frames in per-key mode, so it needs firmware v6 and the app open.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use gmk87_proto::lighting::{Rgb, LEDS};
use serde::{Deserialize, Serialize};

use crate::board;
use crate::spectrum::{self, BANDS};

/// App-only effect number (the firmware stops at 18; per-key mode is 0x55).
pub const SOUND: u8 = 0x60;

/// Level samples kept: the newest sits in the middle of the keyboard, the oldest at the edges.
const HISTORY: usize = 24;
const POLL: Duration = Duration::from_millis(33);
/// No frame requests for this long: the sound stops being read.
const IDLE: Duration = Duration::from_secs(2);
/// Rows of keys (function row included).
const ROWS: f32 = 6.0;
/// Levels below this (after the gain) count as silence: the keys stay off.
const SILENCE: f32 = 0.01;
/// The equalizer shows this range, in decibels; quieter bands stay off.
const EQ_FLOOR: f32 = -50.0;
const EQ_RANGE: f32 = 40.0;

/// How the sound is drawn on the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Bars that start in the middle and run to the sides.
    #[default]
    Flow,
    /// One bar per frequency band, bass on the left.
    Equalizer,
    /// The whole keyboard rises with the volume, a channel per half.
    Volume,
    /// Every key at once, brighter when louder.
    Pulse,
    /// A circle that grows from the middle.
    Circle,
}

impl Mode {
    /// Name (a translation key) of each one, in menu order.
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::Flow, "Continuous"),
        (Self::Equalizer, "Equalizer"),
        (Self::Volume, "Volume bar"),
        (Self::Pulse, "Pulse"),
        (Self::Circle, "Circle"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundSettings {
    pub mode: Mode,
    /// 0-100; 50 is neutral.
    pub sensitivity: u8,
}

impl Default for SoundSettings {
    fn default() -> Self {
        Self {
            mode: Mode::default(),
            sensitivity: 50,
        }
    }
}

impl SoundSettings {
    /// Multiplies the sound: 1/8 at 0, 1 at 50, 8 at 100.
    fn factor(self) -> f32 {
        8f32.powf((f32::from(self.sensitivity.min(100)) - 50.0) / 50.0)
    }
}

/// What was heard lately.
#[derive(Clone)]
struct Heard {
    /// Left and right peaks, 0 to 1, newest first.
    history: VecDeque<[f32; 2]>,
    /// Amplitude per frequency band; only read while an equalizer is on.
    bands: [f32; BANDS],
}

impl Heard {
    fn silence() -> Self {
        Self {
            history: VecDeque::from(vec![[0.0; 2]; HISTORY]),
            bands: [0.0; BANDS],
        }
    }
}

struct State {
    heard: Heard,
    /// Loudest recent peak, for the automatic gain (decays slowly).
    loudest: f32,
    wanted: Instant,
    bands_wanted: Option<Instant>,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        std::thread::Builder::new()
            .name("sound".into())
            .spawn(listen)
            .ok();
        Mutex::new(State {
            heard: Heard::silence(),
            loudest: 0.0,
            wanted: Instant::now(),
            bands_wanted: None,
        })
    })
}

/// The keys right now, in LED order. Asking for a frame keeps the sound being read.
pub fn frame(settings: SoundSettings, color: Rgb, rainbow: bool) -> [Rgb; LEDS] {
    let (heard, gain) = {
        let Ok(mut s) = state().lock() else {
            return [[0; 3]; LEDS];
        };
        let now = Instant::now();
        s.wanted = now;
        if settings.mode == Mode::Equalizer {
            s.bands_wanted = Some(now);
        }
        (s.heard.clone(), 1.0 / s.loudest.max(0.25))
    };
    draw(&heard, settings, gain * settings.factor(), color, rainbow)
}

/// Peak to bar height, 0 to 1.
fn level(peak: f32, gain: f32) -> f32 {
    (peak * gain - SILENCE).clamp(0.0, 1.0).sqrt()
}

/// Band amplitude to bar height, 0 to 1.
fn band_level(amplitude: f32, gain: f32) -> f32 {
    let db = 20.0 * (amplitude * gain).max(1e-6).log10();
    ((db - EQ_FLOOR) / EQ_RANGE).clamp(0.0, 1.0)
}

/// How lit a key is when its bar reaches `level`: 0 is the start of the bar and 1 its end. The
/// key where the bar ends is partly lit (soft edge), and at level 0 every key is off.
fn reached(level: f32, place: f32) -> f32 {
    let needed = (place * (ROWS - 1.0) + 0.5) / ROWS;
    ((level - needed) * ROWS + 0.5).clamp(0.0, 1.0)
}

fn draw(
    heard: &Heard,
    settings: SoundSettings,
    gain: f32,
    color: Rgb,
    rainbow: bool,
) -> [Rgb; LEDS] {
    let mut out = [[0u8; 3]; LEDS];
    let half = board::WIDTH_KEYS / 2.0;
    let lit_keys = || board::keys().iter().filter(|k| k.led.is_some());
    let (top, bottom) = lit_keys().fold((f32::MAX, f32::MIN), |(lo, hi), k| {
        (lo.min(k.center().1), hi.max(k.center().1))
    });
    let history = &heard.history;
    let newest = history.front().copied().unwrap_or_default();
    for key in lit_keys() {
        let Some(led) = key.led else { continue };
        let (x, y) = key.center();
        // 0 in the middle, 1 at the left and right edges.
        let side = ((x - half).abs() / half).clamp(0.0, 1.0);
        let channel = usize::from(x >= half);
        // 0 on the bottom row, 1 on the top one.
        let height = ((bottom - y) / (bottom - top).max(1e-3)).clamp(0.0, 1.0);
        let up = 120.0 - 120.0 * height;
        let (amount, hue) = match settings.mode {
            Mode::Flow => {
                let i = ((side * (HISTORY - 1) as f32).round() as usize)
                    .min(history.len().saturating_sub(1));
                let peak = history.get(i).map_or(0.0, |p| p[channel]);
                (reached(level(peak, gain), height), up)
            }
            Mode::Equalizer => {
                let i = (x / board::WIDTH_KEYS * BANDS as f32).max(0.0) as usize;
                let band = band_level(heard.bands[i.min(BANDS - 1)], gain);
                (reached(band, height), up)
            }
            Mode::Volume => (reached(level(newest[channel], gain), height), up),
            Mode::Pulse => {
                let peak = newest[0].max(newest[1]);
                (level(peak, gain), 360.0 * x / board::WIDTH_KEYS)
            }
            Mode::Circle => {
                let peak = newest[0].max(newest[1]);
                // The keyboard is wide: measured in keys, the circle stays round.
                let away = (x - half).hypot(y - (top + bottom) / 2.0) / half;
                (reached(level(peak, gain), away.min(1.0)), 300.0 * away)
            }
        };
        let base = if rainbow {
            crate::gradient::hue(hue)
        } else {
            color
        };
        out[usize::from(led)] = base.map(|c| (f32::from(c) * amount).round() as u8);
    }
    out
}

/// Bands drop slowly instead of flickering.
fn settle(old: [f32; BANDS], new: [f32; BANDS]) -> [f32; BANDS] {
    std::array::from_fn(|i| new[i].max(old[i] * 0.75))
}

/// The sound thread: reads the default output while somebody asks for frames.
fn listen() {
    let mut output: Option<windows_output::Output> = None;
    let mut checked_at = Instant::now();
    loop {
        let recent = |t: Instant| t.elapsed() < IDLE;
        let (wanted, bands_wanted) = state()
            .lock()
            .map(|s| (recent(s.wanted), s.bands_wanted.is_some_and(recent)))
            .unwrap_or_default();
        if !wanted {
            output = None;
            if let Ok(mut s) = state().lock() {
                s.heard = Heard::silence();
            }
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        // Looks again now and then, to follow a change of the default output.
        if output.is_none() || checked_at.elapsed() > Duration::from_secs(5) {
            output = windows_output::follow(output);
            checked_at = Instant::now();
        }
        let peaks = output.as_ref().and_then(windows_output::Output::peaks);
        if peaks.is_none() {
            output = None;
        }
        let bands = match &mut output {
            Some(o) if bands_wanted => o.bands(),
            Some(o) => {
                o.stop_bands();
                [0.0; BANDS]
            }
            None => [0.0; BANDS],
        };
        if let Ok(mut s) = state().lock() {
            let p = peaks.unwrap_or([0.0; 2]);
            s.loudest = (s.loudest * 0.995).max(p[0]).max(p[1]);
            s.heard.history.push_front(p);
            s.heard.history.truncate(HISTORY);
            s.heard.bands = settle(s.heard.bands, bands);
        }
        std::thread::sleep(if peaks.is_some() {
            POLL
        } else {
            Duration::from_secs(1)
        });
    }
}

#[cfg(windows)]
mod windows_output {
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    use super::{spectrum, BANDS, POLL};
    use crate::spectrum::{Capture, WINDOW};

    /// The default output: its peak meter, and what it plays when the bands are asked for.
    pub struct Output {
        id: String,
        device: IMMDevice,
        meter: IAudioMeterInformation,
        capture: Option<Capture>,
        /// The capture failed: not tried again on this device.
        no_capture: bool,
        samples: Vec<f32>,
    }

    fn default_device() -> Option<(String, IMMDevice)> {
        // SAFETY: plain COM calls on this thread; the id is copied before it is freed, once.
        unsafe {
            // Already initialized on this thread is fine too.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            let raw = device.GetId().ok()?;
            let id = raw.to_string();
            CoTaskMemFree(Some(raw.0.cast()));
            Some((id.ok()?, device))
        }
    }

    /// The same output while it is still the default one, else the new default.
    pub fn follow(old: Option<Output>) -> Option<Output> {
        let (id, device) = default_device()?;
        if let Some(same) = old.filter(|o| o.id == id) {
            return Some(same);
        }
        // SAFETY: plain COM call; the interface is released on drop.
        let meter = unsafe { device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None) }.ok()?;
        Some(Output {
            id,
            device,
            meter,
            capture: None,
            no_capture: false,
            samples: Vec::new(),
        })
    }

    impl Output {
        /// Left and right peaks (a mono output repeats the same one).
        pub fn peaks(&self) -> Option<[f32; 2]> {
            // SAFETY: the meter is a live interface; the slice has room for the channels asked.
            unsafe {
                let channels = self.meter.GetMeteringChannelCount().ok()?;
                if channels >= 2 {
                    let mut all = vec![0f32; channels as usize];
                    self.meter.GetChannelsPeakValues(&mut all).ok()?;
                    Some([all[0], all[1]])
                } else {
                    let p = self.meter.GetPeakValue().ok()?;
                    Some([p, p])
                }
            }
        }

        pub fn bands(&mut self) -> [f32; BANDS] {
            if self.capture.is_none() && !self.no_capture {
                self.capture = Capture::open(&self.device).unwrap_or_else(|e| {
                    tracing::warn!(error = %e, "could not listen to the output");
                    None
                });
                self.no_capture = self.capture.is_none();
            }
            let Some(capture) = &mut self.capture else {
                return [0.0; BANDS];
            };
            let before = self.samples.len();
            if let Err(e) = capture.read(&mut self.samples) {
                tracing::warn!(error = %e, "stopped listening to the output");
                self.stop_bands();
                return [0.0; BANDS];
            }
            // Nothing playing sends no samples: silence takes their place.
            if self.samples.len() == before {
                let missing = (capture.rate * POLL.as_secs_f32()) as usize;
                self.samples.resize(before + missing, 0.0);
            }
            let extra = self.samples.len().saturating_sub(WINDOW);
            self.samples.drain(..extra);
            spectrum::bands(&self.samples, capture.rate)
        }

        pub fn stop_bands(&mut self) {
            self.capture = None;
            self.samples.clear();
        }
    }
}

#[cfg(not(windows))]
mod windows_output {
    use super::BANDS;

    pub struct Output;
    pub fn follow(_: Option<Output>) -> Option<Output> {
        None
    }
    impl Output {
        pub fn peaks(&self) -> Option<[f32; 2]> {
            None
        }
        pub fn bands(&mut self) -> [f32; BANDS] {
            [0.0; BANDS]
        }
        pub fn stop_bands(&mut self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = [255, 0, 0];

    fn led_at(top: bool) -> usize {
        // Lowest (or highest) key near the middle of the keyboard.
        let half = board::WIDTH_KEYS / 2.0;
        let mut keys: Vec<_> = board::keys()
            .iter()
            .filter(|k| k.led.is_some() && (k.center().0 - half).abs() < 1.5)
            .collect();
        keys.sort_by(|a, b| a.center().1.total_cmp(&b.center().1));
        let k = if top { keys[0] } else { keys[keys.len() - 1] };
        usize::from(k.led.unwrap())
    }

    fn all_at(peak: f32) -> Heard {
        Heard {
            history: VecDeque::from(vec![[peak; 2]; HISTORY]),
            bands: [peak; BANDS],
        }
    }

    fn with(mode: Mode) -> SoundSettings {
        SoundSettings {
            mode,
            ..SoundSettings::default()
        }
    }

    fn lit(frame: &[Rgb; LEDS]) -> usize {
        frame.iter().filter(|c| **c != [0; 3]).count()
    }

    #[test]
    fn silence_is_completely_dark_in_every_mode() {
        for (mode, name) in Mode::ALL {
            for rainbow in [false, true] {
                let max = SoundSettings {
                    mode,
                    sensitivity: 100,
                };
                // As sensitive as it gets, with the highest automatic gain.
                let frame = draw(&all_at(0.0), max, 4.0 * max.factor(), RED, rainbow);
                assert_eq!(lit(&frame), 0, "{name}");
            }
        }
    }

    #[test]
    fn loud_sound_lights_the_keyboard_in_every_mode() {
        for (mode, name) in Mode::ALL {
            let frame = draw(&all_at(1.0), with(mode), 1.0, RED, false);
            assert!(lit(&frame) > 60, "{name}: {}", lit(&frame));
        }
    }

    #[test]
    fn bars_rise_from_the_bottom() {
        for mode in [Mode::Flow, Mode::Volume] {
            let frame = draw(&all_at(0.2), with(mode), 1.0, RED, false);
            assert!(frame[led_at(false)][0] > frame[led_at(true)][0]);
        }
    }

    #[test]
    fn the_equalizer_puts_bass_on_the_left_and_treble_on_the_right() {
        let columns = |band: usize| -> Vec<f32> {
            let mut heard = Heard::silence();
            heard.bands[band] = 1.0;
            let frame = draw(&heard, with(Mode::Equalizer), 1.0, RED, false);
            board::keys()
                .iter()
                .filter(|k| k.led.is_some_and(|l| frame[usize::from(l)] != [0; 3]))
                .map(|k| k.center().0)
                .collect()
        };
        let (bass, treble) = (columns(0), columns(BANDS - 1));
        assert!(!bass.is_empty() && !treble.is_empty());
        assert!(bass.iter().all(|x| *x < board::WIDTH_KEYS * 0.2));
        assert!(treble.iter().all(|x| *x > board::WIDTH_KEYS * 0.8));
    }

    #[test]
    fn more_sensitivity_lights_more_keys() {
        let count = |mode, sensitivity| {
            let s = SoundSettings { mode, sensitivity };
            let frame = draw(&all_at(0.1), s, s.factor(), RED, false);
            frame.iter().map(|c| usize::from(c[0])).sum::<usize>()
        };
        for (mode, name) in Mode::ALL {
            assert!(count(mode, 0) < count(mode, 50), "{name}");
            assert!(count(mode, 50) < count(mode, 100), "{name}");
        }
    }

    #[test]
    fn rainbow_goes_green_at_the_bottom_to_red_at_the_top() {
        let colors = draw(&all_at(1.0), with(Mode::Flow), 1.0, [0; 3], true);
        let (bottom, top) = (colors[led_at(false)], colors[led_at(true)]);
        assert!(bottom[1] > bottom[0]);
        assert!(top[0] > top[1]);
    }

    /// Needs something playing: `cargo test -- --ignored --nocapture hears_the_computer`.
    #[test]
    #[ignore]
    fn hears_the_computer() {
        for _ in 0..20 {
            frame(with(Mode::Equalizer), RED, false);
            std::thread::sleep(Duration::from_millis(100));
        }
        let heard = state().lock().unwrap().heard.clone();
        println!("peaks {:?}\nbands {:?}", heard.history[0], heard.bands);
        assert!(heard.bands.iter().any(|b| *b > 0.0));
    }
}
