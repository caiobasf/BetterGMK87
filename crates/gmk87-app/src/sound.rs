//! "Sound" animation: the keys follow the computer's audio. The level comes from the default
//! output's peak meter (`IAudioMeterInformation`, the same one as the volume mixer): nothing is
//! captured or recorded. The firmware has no such effect: the app draws each frame and sends it
//! in per-key mode, so it needs project firmware v6 and the app open.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use gmk87_proto::lighting::{Rgb, LEDS};

use crate::board;

/// App-only effect number (the firmware stops at 18; per-key mode is 0x55).
pub const SOUND: u8 = 0x60;

/// Level samples kept: the newest sits in the middle of the keyboard, the oldest at the edges.
const HISTORY: usize = 24;
const POLL: Duration = Duration::from_millis(33);
/// With nobody asking for frames for this long, the meter stops being read.
const IDLE: Duration = Duration::from_secs(2);

struct State {
    /// Left and right peaks, 0 to 1, newest first.
    history: VecDeque<[f32; 2]>,
    /// Loudest recent peak, for the automatic gain (decays slowly).
    loudest: f32,
    wanted: Instant,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        std::thread::Builder::new()
            .name("sound".into())
            .spawn(meter_thread)
            .ok();
        Mutex::new(State {
            history: VecDeque::from(vec![[0.0; 2]; HISTORY]),
            loudest: 0.0,
            wanted: Instant::now(),
        })
    })
}

/// The keys right now, in LED order. Asking for a frame keeps the meter running.
pub fn frame(color: Rgb, rainbow: bool) -> [Rgb; LEDS] {
    let (history, gain) = {
        let Ok(mut s) = state().lock() else {
            return [[0; 3]; LEDS];
        };
        s.wanted = Instant::now();
        (s.history.clone(), 1.0 / s.loudest.max(0.25))
    };
    draw(&history, gain, color, rainbow)
}

/// Bars that rise from the bottom row. The middle columns show the current level and the sound
/// spreads to the edges; the left half follows the left channel and the right half, the right.
fn draw(history: &VecDeque<[f32; 2]>, gain: f32, color: Rgb, rainbow: bool) -> [Rgb; LEDS] {
    /// Rows of keys (function row included).
    const ROWS: f32 = 6.0;
    let mut out = [[0u8; 3]; LEDS];
    let half = board::WIDTH_KEYS / 2.0;
    let lit_keys = || board::keys().iter().filter(|k| k.led.is_some());
    let (top, bottom) = lit_keys().fold((f32::MAX, f32::MIN), |(lo, hi), k| {
        (lo.min(k.center().1), hi.max(k.center().1))
    });
    for key in lit_keys() {
        let Some(led) = key.led else { continue };
        let (x, y) = key.center();
        let distance = ((x - half).abs() / half).clamp(0.0, 1.0);
        let i = ((distance * (HISTORY - 1) as f32).round() as usize).min(history.len() - 1);
        let channel = usize::from(x >= half);
        let level = (history[i][channel] * gain).clamp(0.0, 1.0).sqrt();
        // 0 on the bottom row, 1 on the top one.
        let height = ((bottom - y) / (bottom - top).max(1e-3)).clamp(0.0, 1.0);
        // Level each row needs, and a soft edge: the row just above is partly lit.
        let needed = (height * (ROWS - 1.0) + 0.5) / ROWS;
        let lit = ((level - needed) * ROWS + 0.5).clamp(0.0, 1.0);
        // A faint glow so the keyboard is never completely dark in silence.
        let amount = 0.04 + 0.96 * lit;
        let base = if rainbow {
            crate::gradient::hue(120.0 - 120.0 * height)
        } else {
            color
        };
        out[usize::from(led)] = base.map(|c| (f32::from(c) * amount).round() as u8);
    }
    out
}

fn meter_thread() {
    let mut meter = None;
    let mut opened_at = Instant::now();
    loop {
        let wanted = state()
            .lock()
            .map(|s| s.wanted.elapsed() < IDLE)
            .unwrap_or(false);
        if !wanted {
            // The default output may change in the meantime: reopen when it is needed again.
            meter = None;
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        // Reopens now and then, to follow a change of the default output.
        if meter.is_none() || opened_at.elapsed() > Duration::from_secs(5) {
            meter = windows_meter::open();
            opened_at = Instant::now();
        }
        let peaks = meter.as_ref().and_then(windows_meter::peaks);
        if peaks.is_none() {
            meter = None;
        }
        if let Ok(mut s) = state().lock() {
            let p = peaks.unwrap_or([0.0; 2]);
            s.loudest = (s.loudest * 0.995).max(p[0]).max(p[1]);
            s.history.push_front(p);
            s.history.truncate(HISTORY);
        }
        std::thread::sleep(if peaks.is_some() {
            POLL
        } else {
            Duration::from_secs(1)
        });
    }
}

#[cfg(windows)]
mod windows_meter {
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    pub struct Meter(IAudioMeterInformation);

    pub fn open() -> Option<Meter> {
        // SAFETY: plain COM calls on this thread; the interfaces are released on drop.
        unsafe {
            // Already initialized on this thread is fine too.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            device
                .Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
                .ok()
                .map(Meter)
        }
    }

    /// Left and right peaks (a mono output repeats the same one).
    pub fn peaks(meter: &Meter) -> Option<[f32; 2]> {
        // SAFETY: `meter` is a live interface; the slice has room for the channels asked.
        unsafe {
            let channels = meter.0.GetMeteringChannelCount().ok()?;
            if channels >= 2 {
                let mut all = vec![0f32; channels as usize];
                meter.0.GetChannelsPeakValues(&mut all).ok()?;
                Some([all[0], all[1]])
            } else {
                let p = meter.0.GetPeakValue().ok()?;
                Some([p, p])
            }
        }
    }
}

#[cfg(not(windows))]
mod windows_meter {
    pub struct Meter;
    pub fn open() -> Option<Meter> {
        None
    }
    pub fn peaks(_: &Meter) -> Option<[f32; 2]> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn silence_is_dim_and_loud_sound_reaches_the_top() {
        let quiet = VecDeque::from(vec![[0.0; 2]; HISTORY]);
        let colors = draw(&quiet, 1.0, [255, 0, 0], false);
        assert!(colors.iter().all(|c| c[0] < 20 && c[1] == 0));

        let loud = VecDeque::from(vec![[1.0; 2]; HISTORY]);
        let colors = draw(&loud, 1.0, [255, 0, 0], false);
        assert!(colors[led_at(true)][0] > 200, "top lit");

        let half = VecDeque::from(vec![[0.2; 2]; HISTORY]);
        let colors = draw(&half, 1.0, [255, 0, 0], false);
        assert!(
            colors[led_at(false)][0] > colors[led_at(true)][0],
            "rises from the bottom"
        );
    }

    #[test]
    fn rainbow_goes_green_at_the_bottom_to_red_at_the_top() {
        let loud = VecDeque::from(vec![[1.0; 2]; HISTORY]);
        let colors = draw(&loud, 1.0, [0; 3], true);
        let (bottom, top) = (colors[led_at(false)], colors[led_at(true)]);
        assert!(bottom[1] > bottom[0]);
        assert!(top[0] > top[1]);
    }
}
