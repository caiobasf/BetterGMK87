//! "Spotify" hook: the song playing in the Spotify app, read from the Windows media session (no
//! login: Windows shares what the player reports), drawn on the keyboard screen with the cover,
//! the title, the artist and the playback line. It goes as live video (project firmware v6, over
//! the cable, app open): a thread reads the session once a second and hands each frame to the
//! worker, which gives the minigame priority and steps aside for a Claude Code event.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gmk87_proto::video;
use image::{imageops, Rgb, RgbImage};

use crate::font;
use crate::worker::Request;

/// Size of the live screen (the video's).
pub const W: u32 = video::WIDTH as u32;
pub const H: u32 = video::HEIGHT as u32;

const BG: Rgb<u8> = Rgb([18, 18, 18]);
const GREEN: Rgb<u8> = Rgb([30, 215, 96]);
const WHITE: Rgb<u8> = Rgb([240, 240, 240]);
const GRAY: Rgb<u8> = Rgb([160, 160, 160]);
const TRACK: Rgb<u8> = Rgb([70, 70, 70]);

/// What is playing.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub cover: Option<Arc<RgbImage>>,
    pub position: Duration,
    pub duration: Duration,
    pub playing: bool,
}

/// What the reading thread and the window share.
#[derive(Default)]
pub struct Shared {
    /// The hook is on (the user added it in the store).
    pub enabled: AtomicBool,
    /// The latest reading (`None`: Spotify closed or nothing playing).
    pub now: Mutex<Option<NowPlaying>>,
}

/// Starts the thread that reads the media session and feeds the worker.
pub fn spawn(tx: Sender<Request>, enabled: bool) -> Arc<Shared> {
    let shared = Arc::new(Shared::default());
    shared.enabled.store(enabled, Ordering::Relaxed);
    let reader = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("spotify".into())
        .spawn(move || run(&reader, &tx));
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "sem a thread do Spotify");
    }
    shared
}

fn run(shared: &Shared, tx: &Sender<Request>) {
    let mut session = Session::default();
    let mut showing = false;
    loop {
        let now = if shared.enabled.load(Ordering::Relaxed) {
            session.read()
        } else {
            None
        };
        if let Ok(mut slot) = shared.now.lock() {
            slot.clone_from(&now);
        }
        match now.filter(|n| n.playing) {
            Some(n) => {
                showing = true;
                if tx.send(Request::LiveFrame(indices(&render(&n)))).is_err() {
                    return;
                }
            }
            None if showing => {
                showing = false;
                if tx.send(Request::LiveEnd).is_err() {
                    return;
                }
            }
            None => {}
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// The screen: cover on the left, "Spotify", title and artist on the right, and the playback
/// line with the times at the bottom.
pub fn render(n: &NowPlaying) -> RgbImage {
    let mut img = RgbImage::from_pixel(W, H, BG);
    let side = 84;
    let (cx, cy) = (8, 8);
    match &n.cover {
        Some(cover) => {
            let small = imageops::resize(&**cover, side, side, imageops::FilterType::Triangle);
            imageops::overlay(&mut img, &small, cx, cy);
        }
        None => {
            fill(
                &mut img,
                cx as i32,
                cy as i32,
                side,
                side,
                Rgb([40, 40, 40]),
            );
            // No cover: three bars, like a level meter.
            for (i, h) in [22, 40, 30].into_iter().enumerate() {
                let x = cx as i32 + 24 + i as i32 * 14;
                fill(&mut img, x, cy as i32 + 62 - h, 8, h as u32, GREEN);
            }
        }
    }
    let x = (cx + i64::from(side) + 10) as i32;
    let room = W as i32 - x - 8;
    font::draw_text(&mut img, x, 10, "SPOTIFY", 1, GREEN);
    let title_scale = if font::text_width(&n.title, 2) as i32 <= room {
        2
    } else {
        1
    };
    let lines = wrap(
        &n.title,
        room,
        title_scale,
        if title_scale == 2 { 1 } else { 3 },
    );
    let mut y = 26;
    for line in &lines {
        font::draw_text(&mut img, x, y, line, title_scale, WHITE);
        y += 8 * title_scale as i32 + 2;
    }
    for line in wrap(&n.artist, room, 1, 2) {
        font::draw_text(&mut img, x, y + 4, &line, 1, GRAY);
        y += 10;
    }
    // Playback line.
    let (left, right, bar_y) = (8, W as i32 - 8, H as i32 - 14);
    let total = n.duration.as_secs_f32().max(1.0);
    let done = (n.position.as_secs_f32() / total).clamp(0.0, 1.0);
    fill(&mut img, left, bar_y, (right - left) as u32, 3, TRACK);
    let filled = ((right - left) as f32 * done) as u32;
    fill(&mut img, left, bar_y, filled, 3, WHITE);
    fill(&mut img, left + filled as i32 - 2, bar_y - 2, 5, 7, WHITE);
    let (spent, length) = (clock(n.position), clock(n.duration));
    font::draw_text(&mut img, left, bar_y - 12, &spent, 1, GRAY);
    let w = font::text_width(&length, 1) as i32;
    font::draw_text(&mut img, right - w, bar_y - 12, &length, 1, GRAY);
    img
}

/// A song as an example, for the store's demo; the line moves with `t` (seconds).
pub fn sample(t: f64) -> NowPlaying {
    let cover = RgbImage::from_fn(64, 64, |x, y| {
        Rgb([
            (120 + x * 2) as u8,
            (40 + y) as u8,
            (180 - (x + y) / 2) as u8,
        ])
    });
    let length = 214.0;
    NowPlaying {
        title: "Nome da musica".into(),
        artist: "Artista".into(),
        cover: Some(Arc::new(cover)),
        position: Duration::from_secs_f64((40.0 + t) % length),
        duration: Duration::from_secs_f64(length),
        playing: true,
    }
}

/// "m:ss".
fn clock(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

/// Breaks `text` into at most `max` lines of `width` pixels; the last one ends in "..." when it
/// does not fit.
fn wrap(text: &str, width: i32, scale: u32, max: usize) -> Vec<String> {
    let fits = |s: &str| font::text_width(s, scale) as i32 <= width;
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if fits(&candidate) || line.is_empty() {
            line = candidate;
        } else {
            lines.push(std::mem::replace(&mut line, word.to_string()));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > max {
        lines.truncate(max);
        if let Some(last) = lines.last_mut() {
            last.push_str("...");
        }
    }
    for l in &mut lines {
        while !fits(l) && l.chars().count() > 3 {
            let cut: String = l.chars().take(l.chars().count() - 4).collect();
            *l = format!("{cut}...");
        }
    }
    lines
}

fn fill(img: &mut RgbImage, x: i32, y: i32, w: u32, h: u32, c: Rgb<u8>) {
    for yy in y.max(0)..(y + h as i32).min(H as i32) {
        for xx in x.max(0)..(x + w as i32).min(W as i32) {
            img.put_pixel(xx as u32, yy as u32, c);
        }
    }
}

/// Levels per channel of the live palette: a 6×7×6 color cube, then four grays.
const LEVELS: [u32; 3] = [6, 7, 6];

/// The palette of the live screen: any picture, like an album cover, keeps its colors.
pub fn palette() -> [[u8; 3]; 256] {
    let mut p = [[0u8; 3]; 256];
    let level = |i: u32, n: u32| (i * 255 / (n - 1)) as u8;
    let mut k = 0;
    for r in 0..LEVELS[0] {
        for g in 0..LEVELS[1] {
            for b in 0..LEVELS[2] {
                p[k] = [
                    level(r, LEVELS[0]),
                    level(g, LEVELS[1]),
                    level(b, LEVELS[2]),
                ];
                k += 1;
            }
        }
    }
    for (i, v) in [40u8, 90, 160, 210].into_iter().enumerate() {
        p[k + i] = [v; 3];
    }
    p
}

/// The picture as indices of [`palette`].
pub fn indices(img: &RgbImage) -> Vec<u8> {
    let step = |v: u8, n: u32| (u32::from(v) * (n - 1) + 127) / 255;
    img.pixels()
        .map(|Rgb([r, g, b])| {
            let (r, g, b) = (
                step(*r, LEVELS[0]),
                step(*g, LEVELS[1]),
                step(*b, LEVELS[2]),
            );
            ((r * LEVELS[1] + g) * LEVELS[2] + b) as u8
        })
        .collect()
}

/// The Windows media session, kept between readings.
#[derive(Default)]
struct Session {
    #[cfg(windows)]
    manager: Option<windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager>,
    /// Cover of the current song (decoding it every second would be a waste).
    cover: Option<(String, Arc<RgbImage>)>,
    com: bool,
}

impl Session {
    #[cfg(not(windows))]
    fn read(&mut self) -> Option<NowPlaying> {
        None
    }

    /// The Spotify session, if open.
    #[cfg(windows)]
    fn read(&mut self) -> Option<NowPlaying> {
        use windows::Media::Control::{
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        };
        if !std::mem::replace(&mut self.com, true) {
            // SAFETY: called once, on this thread, before any WinRT call.
            let _ = unsafe {
                windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_MULTITHREADED,
                )
            };
        }
        if self.manager.is_none() {
            self.manager = Manager::RequestAsync().ok()?.join().ok();
        }
        let sessions = self.manager.as_ref()?.GetSessions().ok()?;
        let session = (0..sessions.Size().ok()?)
            .filter_map(|i| sessions.GetAt(i).ok())
            .find(|s| {
                s.SourceAppUserModelId()
                    .is_ok_and(|id| id.to_string().to_lowercase().contains("spotify"))
            })?;
        let props = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let title = props.Title().ok()?.to_string();
        if title.is_empty() {
            return None;
        }
        let artist = props.Artist().map(|a| a.to_string()).unwrap_or_default();
        let key = format!("{title}\n{artist}");
        let cover = match &self.cover {
            Some((k, img)) if *k == key => Some(img.clone()),
            _ => {
                let img = props
                    .Thumbnail()
                    .ok()
                    .and_then(|r| thumbnail(&r))
                    .map(Arc::new);
                self.cover = img.clone().map(|i| (key, i));
                img
            }
        };
        let playing = session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? == Status::Playing;
        let timeline = session.GetTimelineProperties().ok()?;
        let span = |ticks: i64| Duration::from_nanos(ticks.max(0) as u64 * 100);
        let duration = span(timeline.EndTime().ok()?.Duration);
        let mut position = span(timeline.Position().ok()?.Duration);
        // The player reports the position now and then: add the time since.
        if let (true, Ok(updated)) = (playing, timeline.LastUpdatedTime()) {
            let unix = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?;
            // Windows time counts 100 ns steps since 1601.
            let now = (unix.as_nanos() / 100) as i64 + 116_444_736_000_000_000;
            position += span(now - updated.UniversalTime);
        }
        if !duration.is_zero() {
            position = position.min(duration);
        }
        Some(NowPlaying {
            title,
            artist,
            cover,
            position,
            duration,
            playing,
        })
    }
}

/// Reads the cover the player shared.
#[cfg(windows)]
fn thumbnail(r: &windows::Storage::Streams::IRandomAccessStreamReference) -> Option<RgbImage> {
    use windows::Storage::Streams::DataReader;
    let stream = r.OpenReadAsync().ok()?.join().ok()?;
    let size = u32::try_from(stream.Size().ok()?).ok()?;
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size).ok()?.join().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    image::load_from_memory(&bytes).ok().map(|i| i.to_rgb8())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_keeps_pure_colors() {
        let p = palette();
        for c in [
            [0, 0, 0],
            [255, 255, 255],
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
        ] {
            let img = RgbImage::from_pixel(1, 1, Rgb(c));
            assert_eq!(p[usize::from(indices(&img)[0])], c);
        }
    }

    #[test]
    fn the_screen_has_the_video_size() {
        let img = render(&sample(3.0));
        assert_eq!((img.width(), img.height()), (W, H));
        assert_eq!(indices(&img).len(), video::WIDTH * video::HEIGHT);
    }

    #[test]
    fn long_titles_are_cut() {
        let lines = wrap(
            "uma musica com um nome bem comprido demais para a tela",
            60,
            1,
            2,
        );
        assert_eq!(lines.len(), 2);
        assert!(lines[1].ends_with("..."));
        assert!(lines.iter().all(|l| font::text_width(l, 1) <= 60));
    }
}
