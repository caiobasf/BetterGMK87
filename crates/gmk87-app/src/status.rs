//! Status screen (M6): Claude Code context and usage limits in a 240×135 image.
//!
//! The numbers come from the Claude Code status line (`gmk87-claude statusline`), which forwards
//! its JSON to the app through the pipe.

use chrono::{DateTime, Local, TimeZone};
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::font::{draw_text, text_width, GLYPH_H};

pub const WIDTH: u32 = 240;
pub const HEIGHT: u32 = 135;

const BG: Rgb<u8> = Rgb([12, 12, 16]);
const TEXT: Rgb<u8> = Rgb([236, 236, 236]);
const DIM: Rgb<u8> = Rgb([140, 140, 155]);
const TRACK: Rgb<u8> = Rgb([42, 42, 52]);
const GREEN: Rgb<u8> = Rgb([80, 190, 90]);
const YELLOW: Rgb<u8> = Rgb([230, 180, 50]);
const RED: Rgb<u8> = Rgb([230, 80, 64]);

/// Usage numbers, as the status line sends them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    /// Context used, in %.
    pub context_pct: Option<f32>,
    /// 5-hour limit used, in %.
    pub five_hour_pct: Option<f32>,
    /// When the 5-hour limit resets (seconds since 1970, UTC).
    pub five_hour_resets: Option<i64>,
    pub seven_day_pct: Option<f32>,
    pub seven_day_resets: Option<i64>,
    pub model: Option<String>,
}

impl Usage {
    /// Reads the JSON Claude Code sends to the status line. Missing fields become `None`.
    pub fn from_statusline(v: &Value) -> Self {
        let limit = |name: &str| v.get("rate_limits").and_then(|r| r.get(name));
        Self {
            context_pct: v
                .get("context_window")
                .and_then(|c| c.get("used_percentage"))
                .and_then(number),
            five_hour_pct: limit("five_hour")
                .and_then(|l| l.get("used_percentage"))
                .and_then(number),
            five_hour_resets: limit("five_hour")
                .and_then(|l| l.get("resets_at"))
                .and_then(timestamp),
            seven_day_pct: limit("seven_day")
                .and_then(|l| l.get("used_percentage"))
                .and_then(number),
            seven_day_resets: limit("seven_day")
                .and_then(|l| l.get("resets_at"))
                .and_then(timestamp),
            model: v
                .get("model")
                .and_then(|m| m.get("display_name").or_else(|| m.get("id")))
                .and_then(Value::as_str)
                .map(str::to_string),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.context_pct.is_none() && self.five_hour_pct.is_none() && self.seven_day_pct.is_none()
    }

    /// Did it change enough to justify a new upload? (Some number moved by `min_points` or
    /// more, or appeared/disappeared.)
    pub fn differs(&self, other: &Usage, min_points: f32) -> bool {
        let far = |a: Option<f32>, b: Option<f32>| match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() >= min_points,
            (None, None) => false,
            _ => true,
        };
        far(self.context_pct, other.context_pct)
            || far(self.five_hour_pct, other.five_hour_pct)
            || far(self.seven_day_pct, other.seven_day_pct)
    }

    /// Short line for the terminal and the panel.
    pub fn summary(&self) -> String {
        let pct = |p: Option<f32>| p.map_or("--".to_string(), |p| format!("{:.0}%", p));
        format!(
            "context {} · 5h {} · 7d {}",
            pct(self.context_pct),
            pct(self.five_hour_pct),
            pct(self.seven_day_pct)
        )
    }
}

/// How far a number must move to justify a new automatic upload.
pub const MIN_POINTS: f32 = 2.0;

/// Time to send the status screen again? `last` is the last upload (when and with which
/// numbers).
pub fn refresh_due(
    interval: std::time::Duration,
    last: Option<(std::time::Instant, &Usage)>,
    usage: &Usage,
    now: std::time::Instant,
) -> bool {
    if usage.is_empty() {
        return false;
    }
    match last {
        None => true,
        Some((at, prev)) => {
            now.saturating_duration_since(at) >= interval && usage.differs(prev, MIN_POINTS)
        }
    }
}

fn number(v: &Value) -> Option<f32> {
    v.as_f64().map(|n| n as f32).filter(|n| n.is_finite())
}

/// `resets_at` as seconds or milliseconds since 1970, or ISO 8601 text.
fn timestamp(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_f64() {
        let n = n as i64;
        // Above ~year 5000 in seconds, it can only be milliseconds.
        return Some(if n > 100_000_000_000 { n / 1000 } else { n });
    }
    let text = v.as_str()?;
    if let Ok(n) = text.parse::<i64>() {
        return timestamp(&Value::from(n));
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.timestamp())
}

fn local(ts: i64) -> Option<DateTime<Local>> {
    Local.timestamp_opt(ts, 0).single()
}

fn level_color(pct: f32) -> Rgb<u8> {
    if pct >= 90.0 {
        RED
    } else if pct >= 70.0 {
        YELLOW
    } else {
        GREEN
    }
}

/// Draws the status screen. `now` decides whether the reset time is "today" (shows the time) or
/// another day (shows the date).
pub fn render(usage: &Usage, now: DateTime<Local>) -> RgbImage {
    let mut img = RgbImage::from_pixel(WIDTH, HEIGHT, BG);
    let reset = |ts: Option<i64>| -> Option<String> {
        let t = local(ts?)?;
        Some(if t.date_naive() == now.date_naive() {
            t.format("%H:%M").to_string()
        } else {
            t.format("%d/%m").to_string()
        })
    };
    let rows = [
        ("CONTEXT".to_string(), usage.context_pct),
        (
            reset(usage.five_hour_resets).map_or("5 HOURS".into(), |r| format!("5H UNTIL {r}")),
            usage.five_hour_pct,
        ),
        (
            reset(usage.seven_day_resets).map_or("7 DAYS".into(), |r| format!("7D UNTIL {r}")),
            usage.seven_day_pct,
        ),
    ];
    for (i, (label, pct)) in rows.iter().enumerate() {
        draw_row(&mut img, i as u32 * 45, label, *pct);
    }
    img
}

fn draw_row(img: &mut RgbImage, y0: u32, label: &str, pct: Option<f32>) {
    const MARGIN: u32 = 6;
    draw_text(img, MARGIN as i32, (y0 + 5) as i32, label, 2, DIM);

    let value = pct.map_or("--".to_string(), |p| format!("{:.0}%", p.clamp(0.0, 999.0)));
    let w = text_width(&value, 3);
    let color = pct.map_or(DIM, level_color);
    draw_text(
        img,
        (WIDTH - MARGIN - w) as i32,
        (y0 + 2) as i32,
        &value,
        3,
        if pct.is_some() { TEXT } else { DIM },
    );

    let top = y0 + 2 + GLYPH_H * 3 + 4;
    let bar_h = 12;
    let full = WIDTH - 2 * MARGIN;
    let filled = pct.map_or(0, |p| {
        ((p.clamp(0.0, 100.0) / 100.0) * full as f32).round() as u32
    });
    for y in top..top + bar_h {
        for x in 0..full {
            let c = if x < filled { color } else { TRACK };
            img.put_pixel(MARGIN + x, y, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_statusline_json() {
        let v = json!({
            "model": {"id": "claude-opus-5-5", "display_name": "Opus"},
            "context_window": {"used_percentage": 42.4},
            "rate_limits": {
                "five_hour": {"used_percentage": 13, "resets_at": 1_765_000_000},
                "seven_day": {"used_percentage": 30.5, "resets_at": "2025-12-06T05:46:40Z"}
            }
        });
        let u = Usage::from_statusline(&v);
        assert_eq!(u.context_pct, Some(42.4));
        assert_eq!(u.five_hour_pct, Some(13.0));
        assert_eq!(u.five_hour_resets, Some(1_765_000_000));
        assert_eq!(u.seven_day_resets, Some(1_765_000_000));
        assert_eq!(u.model.as_deref(), Some("Opus"));
        assert_eq!(u.summary(), "context 42% · 5h 13% · 7d 30%");

        // Milliseconds too.
        assert_eq!(
            timestamp(&json!(1_765_000_000_000_i64)),
            Some(1_765_000_000)
        );
        // No limits (plan without rate_limits).
        let u = Usage::from_statusline(&json!({"context_window": {"used_percentage": 5}}));
        assert_eq!(u.five_hour_pct, None);
        assert!(!u.is_empty());
        assert!(Usage::from_statusline(&json!({})).is_empty());
    }

    #[test]
    fn differs_by_points() {
        let a = Usage {
            context_pct: Some(40.0),
            five_hour_pct: Some(10.0),
            ..Default::default()
        };
        let mut b = a.clone();
        b.context_pct = Some(41.5);
        assert!(!a.differs(&b, 2.0));
        b.context_pct = Some(42.0);
        assert!(a.differs(&b, 2.0));
        b = a.clone();
        b.seven_day_pct = Some(1.0);
        assert!(a.differs(&b, 2.0));

        let t0 = std::time::Instant::now();
        let min = std::time::Duration::from_secs(60);
        assert!(refresh_due(min, None, &a, t0));
        assert!(!refresh_due(min, None, &Usage::default(), t0));
        // Too soon, even though it changed.
        assert!(!refresh_due(min, Some((t0, &a)), &b, t0 + min / 2));
        assert!(refresh_due(min, Some((t0, &a)), &b, t0 + min));
        // No change: does not upload, even after the interval.
        assert!(!refresh_due(min, Some((t0, &a)), &a, t0 + 10 * min));
    }

    #[test]
    fn renders_bars() {
        let now = Local::now();
        let u = Usage {
            context_pct: Some(50.0),
            five_hour_pct: Some(95.0),
            five_hour_resets: Some(now.timestamp() + 3600),
            seven_day_pct: None,
            ..Default::default()
        };
        let img = render(&u, now);
        assert_eq!(img.dimensions(), (WIDTH, HEIGHT));
        // Context bar: half full (green), half empty.
        let bar_y = 2 + GLYPH_H * 3 + 4 + 5;
        assert_eq!(*img.get_pixel(10, bar_y), GREEN);
        assert_eq!(*img.get_pixel(230, bar_y), TRACK);
        // 5 hours at 95%: red.
        assert_eq!(*img.get_pixel(10, 45 + bar_y), RED);
        // 7 days with no data: empty track.
        assert_eq!(*img.get_pixel(10, 90 + bar_y), TRACK);
    }
}
