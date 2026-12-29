//! DOOM on the keyboard screen. The engine is a program of its own (`doom/`, GPL), started here and
//! spoken to over pipes: frames of 256 colors + 320 × 200 indices come in, keys go out. The game's
//! data (a WAD file) is not part of the project: the user picks it.

use std::collections::BTreeSet;
use std::io::{self, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::minigame::{Glow, Palette, Phase, H, W};

pub const SRC_W: usize = 320;
pub const SRC_H: usize = 200;
const COLORS: usize = 256 * 3;
/// The engine draws more often than its world moves (35 times a second).
const FRAME_EVERY: Duration = Duration::from_millis(28);
const EXE: &str = "BetterGMK87-doom.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Pauses and gives the keys back to Windows; the game itself does not use it.
pub const PAUSE_KEY: u16 = 0x13;

pub const GLOW: Glow = Glow {
    base: [24, 0, 0],
    keys: [255, 60, 0],
};

/// A frame ready to show: in the window (RGB, full size) and on the keyboard (palette indices).
pub struct Frame {
    pub window: Vec<u8>,
    pub px: Vec<u8>,
    pub palette: Arc<Palette>,
}

#[derive(Default)]
struct Shared {
    latest: Option<Frame>,
    ended: bool,
}

struct Run {
    child: Child,
    keys: ChildStdin,
    shared: Arc<Mutex<Shared>>,
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Default)]
pub struct Doom {
    run: Option<Run>,
    paused: bool,
    held: BTreeSet<u8>,
    pub error: Option<String>,
}

/// Where the WAD files, the saved games and the engine's log are.
pub fn folder() -> PathBuf {
    crate::claude::app_dir().join("doom")
}

/// The engine: next to the app or, when running from the project, where cargo leaves it.
pub fn engine() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let built = dir.join("../../doom/target/release").join(EXE);
    [dir.join(EXE), built].into_iter().find(|p| p.is_file())
}

/// The chosen file, or the first one in the folder.
pub fn wad(chosen: Option<&str>) -> Option<String> {
    let mut found: Vec<String> = std::fs::read_dir(folder())
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.to_ascii_lowercase().ends_with(".wad"))
        .collect();
    found.sort();
    let i = found.iter().position(|n| Some(n.as_str()) == chosen);
    (!found.is_empty()).then(|| found.swap_remove(i.unwrap_or(0)))
}

/// The engine opens files by their ANSI name and tells the games apart by it.
fn plain_name(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let plain = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if plain && name.ends_with(".wad") && !name.starts_with('-') {
        name
    } else {
        "game.wad".into()
    }
}

/// Copies a game's data to [`folder`]. Returns its name there.
pub fn import(path: &Path) -> io::Result<String> {
    let mut magic = [0; 4];
    std::fs::File::open(path)?.read_exact(&mut magic)?;
    if &magic != b"IWAD" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            crate::i18n::t("this file is not the data of a DOOM game (IWAD)"),
        ));
    }
    let name = plain_name(path);
    let target = folder().join(&name);
    std::fs::create_dir_all(folder())?;
    // Picking the copy itself would empty it.
    if std::fs::canonicalize(path).ok() != std::fs::canonicalize(&target).ok() {
        std::fs::copy(path, &target)?;
    }
    Ok(name)
}

/// Engine key (`doomkeys.h`) for a keyboard key.
pub fn key(hid: u16) -> Option<u8> {
    Some(match hid {
        0x52 | 0x1A => 0xAD,
        0x51 | 0x16 => 0xAF,
        0x50 => 0xAC,
        0x4F => 0xAE,
        // A and D step sideways.
        0x04 => 0xA0,
        0x07 => 0xA1,
        // Space or E: open. Ctrl or the knob: fire.
        0x2C | 0x08 => 0xA2,
        0xE0 | 0xE4 | 0xA8 => 0xA3,
        0xE1 | 0xE5 => 0xB6,
        0x28 | 0x58 => 13,
        0x29 => 27,
        0x2B => 9,
        0x2A => 0x7F,
        // The menu asks "press Y or N".
        0x1C => b'y',
        0x11 => b'n',
        0x1E..=0x26 => b'1' + (hid - 0x1E) as u8,
        0x27 => b'0',
        0x2D => b'-',
        0x2E => b'=',
        0x3A..=0x43 => 0xBB + (hid - 0x3A) as u8,
        0x44 => 0xD7,
        _ => return None,
    })
}

/// Keys lit on the keyboard during the game.
pub fn lit(hid: u16) -> bool {
    hid == PAUSE_KEY || (key(hid).is_some() && !matches!(hid, 0x1C | 0x11 | 0x2A | 0x2D..=0x44))
}

impl Doom {
    pub fn phase(&self) -> Phase {
        match &self.run {
            None => Phase::Ready,
            Some(_) if self.paused => Phase::Paused,
            Some(_) => Phase::Playing,
        }
    }

    pub fn start(&mut self, wad: &str, ctx: &egui::Context) {
        self.stop();
        match launch(wad, ctx) {
            Ok(run) => self.run = Some(run),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn stop(&mut self) {
        self.run = None;
        self.paused = false;
        self.held.clear();
        self.error = None;
    }

    fn send(&mut self, messages: &[u8]) {
        if let Some(run) = &mut self.run {
            // A closed pipe is the end of the game: `take_frame` finds out.
            let _ = run.keys.write_all(messages).and_then(|()| run.keys.flush());
        }
    }

    pub fn key(&mut self, hid: u16, down: bool) {
        if self.phase() != Phase::Playing {
            return;
        }
        if hid == PAUSE_KEY {
            if down {
                self.pause();
            }
            return;
        }
        let Some(k) = key(hid) else {
            return;
        };
        let changed = if down {
            self.held.insert(k)
        } else {
            self.held.remove(&k)
        };
        if changed {
            self.send(&[u8::from(down), k]);
        }
    }

    pub fn pause(&mut self) {
        if self.phase() != Phase::Playing {
            return;
        }
        // Their release would not be seen while paused.
        let mut messages: Vec<u8> = std::mem::take(&mut self.held)
            .into_iter()
            .flat_map(|k| [0, k])
            .collect();
        messages.extend([2, 1]);
        self.send(&messages);
        self.paused = true;
    }

    pub fn resume(&mut self) {
        if self.phase() == Phase::Paused {
            self.send(&[2, 0]);
            self.paused = false;
        }
    }

    /// The newest frame not taken yet. Notices when the game ended (its menu has "Quit game").
    pub fn take_frame(&mut self) -> Option<Frame> {
        let run = self.run.as_mut()?;
        let (frame, ended) = {
            let mut s = run.shared.lock().ok()?;
            (s.latest.take(), s.ended)
        };
        if ended {
            let failed = run.child.wait().is_ok_and(|status| !status.success());
            self.stop();
            if failed {
                self.error = Some(last_words());
            }
            return None;
        }
        frame
    }
}

fn log_file() -> PathBuf {
    folder().join("log.txt")
}

fn last_words() -> String {
    let log = std::fs::read(log_file()).unwrap_or_default();
    String::from_utf8_lossy(&log)
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("?")
        .to_string()
}

fn launch(wad: &str, ctx: &egui::Context) -> io::Result<Run> {
    let engine = engine().ok_or(io::ErrorKind::NotFound)?;
    let mut child = Command::new(engine)
        .args(["-nogui", "-iwad", wad])
        .current_dir(folder())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(std::fs::File::create(log_file())?)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    let (Some(keys), Some(frames)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        return Err(io::ErrorKind::BrokenPipe.into());
    };
    let shared = Arc::new(Mutex::new(Shared::default()));
    let run = Run {
        child,
        keys,
        shared: shared.clone(),
    };
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("doom".into())
        .spawn(move || {
            read_frames(frames, &shared, &ctx);
            if let Ok(mut s) = shared.lock() {
                s.ended = true;
            }
            ctx.request_repaint();
        })?;
    tracing::info!(wad, "DOOM started");
    Ok(run)
}

fn read_frames(mut from: impl Read, shared: &Mutex<Shared>, ctx: &egui::Context) {
    let mut raw = vec![0; COLORS + SRC_W * SRC_H];
    let mut shrink: Option<Shrink> = None;
    let mut last: Option<Instant> = None;
    while from.read_exact(&mut raw).is_ok() {
        if last.is_some_and(|t| t.elapsed() < FRAME_EVERY) {
            continue;
        }
        let (colors, indices) = raw.split_at(COLORS);
        let colors: Palette = std::array::from_fn(|i| std::array::from_fn(|k| colors[i * 3 + k]));
        if colors.iter().all(|c| *c == [0; 3]) {
            // Before the game sets its colors.
            continue;
        }
        last = Some(Instant::now());
        let shrink = shrink.get_or_insert_with(|| Shrink::new(colors));
        let frame = Frame {
            window: indices
                .iter()
                .flat_map(|&i| colors[usize::from(i)])
                .collect(),
            px: shrink.indices(indices, &colors),
            palette: shrink.palette.clone(),
        };
        let Ok(mut s) = shared.lock() else {
            return;
        };
        s.latest = Some(frame);
        drop(s);
        ctx.request_repaint();
    }
}

/// From the game's frame to the keyboard's. The keyboard keeps the first palette: the game changes
/// its own for a moment (red when hit), and those colors go to the nearest ones.
struct Shrink {
    palette: Arc<Palette>,
    /// Nearest palette color for each RGB555 color.
    nearest: Vec<u8>,
}

impl Shrink {
    fn new(mut palette: Palette) -> Self {
        // The video starts black and counts on it.
        palette[0] = [0; 3];
        let nearest = (0..1u32 << 15)
            .map(|c| {
                let v = [c >> 10 & 31, c >> 5 & 31, c & 31].map(|v| (v * 255 / 31) as i32);
                let distance = |p: &[u8; 3]| -> i32 {
                    (0..3).map(|k| (i32::from(p[k]) - v[k]).pow(2)).sum()
                };
                (0..=255u8)
                    .min_by_key(|&i| distance(&palette[usize::from(i)]))
                    .unwrap_or(0)
            })
            .collect();
        Self {
            palette: Arc::new(palette),
            nearest,
        }
    }

    /// Each pixel is the mean of the ones it covers: skipping some would break the numbers.
    fn indices(&self, frame: &[u8], colors: &Palette) -> Vec<u8> {
        let mut out = Vec::with_capacity(W * H);
        for y in 0..H {
            let rows = y * SRC_H / H..((y + 1) * SRC_H).div_ceil(H);
            for x in 0..W {
                let columns = x * SRC_W / W..((x + 1) * SRC_W).div_ceil(W);
                let mut sum = [0u32; 3];
                for row in rows.clone() {
                    for &i in &frame[row * SRC_W + columns.start..row * SRC_W + columns.end] {
                        let c = colors[usize::from(i)];
                        for k in 0..3 {
                            sum[k] += u32::from(c[k]);
                        }
                    }
                }
                let n = (rows.len() * columns.len()) as u32;
                let [r, g, b] = sum.map(|s| (s / n * 31 + 127) / 255);
                out.push(self.nearest[(r << 10 | g << 5 | b) as usize]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors() -> Palette {
        std::array::from_fn(|i| match i {
            0 => [0; 3],
            1 => [255, 0, 0],
            2 => [0, 0, 255],
            _ => [i as u8; 3],
        })
    }

    #[test]
    fn frames_shrink_to_the_keyboard_screen() {
        let p = colors();
        let shrink = Shrink::new(p);
        let mut frame = vec![1; SRC_W * SRC_H];
        for row in frame.chunks_mut(SRC_W) {
            row[SRC_W / 2..].fill(2);
        }
        let px = shrink.indices(&frame, &p);
        assert_eq!(px.len(), W * H);
        assert_eq!((px[0], px[W - 1]), (1, 2));
        assert_eq!((px[(H - 1) * W], px[H * W - 1]), (1, 2));
    }

    #[test]
    fn a_tinted_palette_uses_the_nearest_first_colors() {
        let first = colors();
        let shrink = Shrink::new(first);
        let mut hit = first;
        hit[0] = [250, 10, 10];
        let px = shrink.indices(&vec![0; SRC_W * SRC_H], &hit);
        assert!(px.iter().all(|&i| i == 1));
        assert_eq!(shrink.palette[0], [0; 3]);
    }

    #[test]
    fn keys_reach_the_engine_with_its_codes() {
        assert_eq!(key(0x52), Some(0xAD));
        assert_eq!(key(0xE0), Some(0xA3));
        assert_eq!(key(0x1E), Some(b'1'));
        assert_eq!(key(0x3A), Some(0xBB));
        assert_eq!(key(PAUSE_KEY), None);
        assert!(lit(PAUSE_KEY) && lit(0x1A) && !lit(0x1C));
    }

    #[test]
    fn wad_names_stay_plain() {
        assert_eq!(plain_name(Path::new("C:/x/DOOM1.WAD")), "doom1.wad");
        assert_eq!(plain_name(Path::new("C:/x/ação.wad")), "game.wad");
        assert_eq!(plain_name(Path::new("C:/x/my doom.wad")), "game.wad");
    }

    /// Needs the engine built and a WAD: `GMK87_WAD=file cargo test doom -- --ignored`.
    #[test]
    #[ignore]
    fn the_engine_plays() {
        let exe = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../doom/target/release")
            .join(EXE);
        let wad = std::env::var("GMK87_WAD").expect("GMK87_WAD");
        let dir = std::env::temp_dir().join("gmk87-doom-test");
        std::fs::create_dir_all(&dir).unwrap();
        let mut child = Command::new(exe)
            .args(["-nogui", "-iwad", &wad])
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let _keys = child.stdin.take();
        let mut out = child.stdout.take().unwrap();
        let mut raw = vec![0; COLORS + SRC_W * SRC_H];
        for _ in 0..90 {
            out.read_exact(&mut raw).unwrap();
        }
        child.kill().unwrap();
        let _ = child.wait();
        let (c, frame) = raw.split_at(COLORS);
        let p: Palette = std::array::from_fn(|i| std::array::from_fn(|k| c[i * 3 + k]));
        let shrink = Shrink::new(p);
        let px = shrink.indices(frame, &p);
        let shown = gmk87_proto::video::preview(&shrink.palette, &px);
        let mut img = image::RgbImage::new(W as u32, H as u32);
        for (i, pixel) in img.pixels_mut().enumerate() {
            *pixel = image::Rgb(shrink.palette[usize::from(shown[i])]);
        }
        assert!(img.pixels().any(|p| p.0[0] > 100));
        img.save(dir.join("keyboard.png")).unwrap();
    }
}
