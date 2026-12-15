//! Tela de status (M6): contexto e limites de uso do Claude Code numa imagem 240×135.
//!
//! Os números vêm da status line do Claude Code (`gmk87-claude statusline`), que repassa o
//! JSON dela para o app pelo pipe.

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

/// Números de uso, como a status line manda.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    /// Contexto usado, em %.
    pub context_pct: Option<f32>,
    /// Limite de 5 horas usado, em %.
    pub five_hour_pct: Option<f32>,
    /// Quando o limite de 5 horas zera (segundos desde 1970, UTC).
    pub five_hour_resets: Option<i64>,
    pub seven_day_pct: Option<f32>,
    pub seven_day_resets: Option<i64>,
    pub model: Option<String>,
}

impl Usage {
    /// Lê o JSON que o Claude Code manda para a status line. Campos ausentes ficam `None`.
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

    /// Mudou o bastante para valer um novo envio? (Algum número andou `min_points` ou mais,
    /// ou apareceu/sumiu.)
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

    /// Linha curta para o terminal e para o painel.
    pub fn summary(&self) -> String {
        let pct = |p: Option<f32>| p.map_or("--".to_string(), |p| format!("{:.0}%", p));
        format!(
            "contexto {} · 5h {} · 7d {}",
            pct(self.context_pct),
            pct(self.five_hour_pct),
            pct(self.seven_day_pct)
        )
    }
}

/// Quanto um número precisa andar para justificar um novo envio automático.
pub const MIN_POINTS: f32 = 2.0;

/// Hora de mandar a tela de status de novo? `last` é o último envio (quando e com quais
/// números).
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

/// `resets_at` como segundos ou milissegundos desde 1970, ou texto ISO 8601.
fn timestamp(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_f64() {
        let n = n as i64;
        // Acima de ~ano 5000 em segundos, só pode ser milissegundos.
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

/// Desenha a tela de status. `now` decide se o horário de reset é "hoje" (mostra a hora) ou
/// outro dia (mostra a data).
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
        ("CONTEXTO".to_string(), usage.context_pct),
        (
            reset(usage.five_hour_resets).map_or("5 HORAS".into(), |r| format!("5H ATE {r}")),
            usage.five_hour_pct,
        ),
        (
            reset(usage.seven_day_resets).map_or("7 DIAS".into(), |r| format!("7D ATE {r}")),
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
        assert_eq!(u.summary(), "contexto 42% · 5h 13% · 7d 30%");

        // Milissegundos também.
        assert_eq!(
            timestamp(&json!(1_765_000_000_000_i64)),
            Some(1_765_000_000)
        );
        // Sem limites (plano sem rate_limits).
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
        // Cedo demais, mesmo tendo mudado.
        assert!(!refresh_due(min, Some((t0, &a)), &b, t0 + min / 2));
        assert!(refresh_due(min, Some((t0, &a)), &b, t0 + min));
        // Sem mudança, não envia nem depois do intervalo.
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
        // Barra do contexto: metade cheia (verde), metade vazia.
        let bar_y = 2 + GLYPH_H * 3 + 4 + 5;
        assert_eq!(*img.get_pixel(10, bar_y), GREEN);
        assert_eq!(*img.get_pixel(230, bar_y), TRACK);
        // 5 horas em 95%: vermelho.
        assert_eq!(*img.get_pixel(10, 45 + bar_y), RED);
        // 7 dias sem dado: trilho vazio.
        assert_eq!(*img.get_pixel(10, 90 + bar_y), TRACK);
    }
}
