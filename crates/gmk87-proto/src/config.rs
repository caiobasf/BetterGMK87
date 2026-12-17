//! Config de 48 bytes e bloco de informações de 37 bytes (PROTOCOLO.md §4.2 e §6).

use std::fmt;
use std::str::FromStr;

use chrono::{Datelike, NaiveDateTime, Timelike};

use crate::error::{Error, Result};
use crate::packet::hex;
use crate::MIN_FRAME_DELAY_MS;

/// Tamanho da config.
pub const CONFIG_LEN: usize = 48;
/// Tamanho do bloco de informações lido com `0x03`.
pub const INFO_LEN: usize = 37;

/// Offsets conhecidos dentro da config. Os de iluminação vêm do gmk87-node (não confirmados
/// por nós); os da tela, das capturas do app oficial.
pub mod offset {
    pub const UNDERGLOW_EFFECT: usize = 1;
    pub const UNDERGLOW_BRIGHTNESS: usize = 2;
    pub const UNDERGLOW_SPEED: usize = 3;
    pub const UNDERGLOW_DIRECTION: usize = 4;
    pub const UNDERGLOW_RAINBOW: usize = 5;
    pub const UNDERGLOW_RGB: usize = 6;
    pub const WIN_LOCK: usize = 21;
    pub const LED_MODE: usize = 28;
    pub const LED_SATURATION: usize = 29;
    pub const LED_RAINBOW: usize = 31;
    pub const LED_COLOR: usize = 32;
    pub const DISPLAY_MODE: usize = 33;
    pub const SLOT0_FRAMES: usize = 34;
    /// Segundo, minuto, hora, dia da semana, dia, mês, ano.
    pub const DATETIME: usize = 35;
    pub const FRAME_DELAY: usize = 43;
    pub const SLOT1_FRAMES: usize = 46;
}

/// O que a tela mostra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DisplayMode {
    Clock,
    Slot0,
    Slot1,
}

impl DisplayMode {
    pub const fn as_byte(self) -> u8 {
        match self {
            Self::Clock => 0,
            Self::Slot0 => 1,
            Self::Slot1 => 2,
        }
    }

    pub fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Self::Clock),
            1 => Some(Self::Slot0),
            2 => Some(Self::Slot1),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Clock => "relógio",
            Self::Slot0 => "slot 0",
            Self::Slot1 => "slot 1",
        }
    }
}

impl fmt::Display for DisplayMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl FromStr for DisplayMode {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_lowercase().as_str() {
            "0" | "clock" | "relogio" | "relógio" => Ok(Self::Clock),
            "1" | "slot0" => Ok(Self::Slot0),
            "2" | "slot1" => Ok(Self::Slot1),
            other => Err(Error::InvalidValue(format!(
                "modo de tela '{other}' (use 0/clock, 1/slot0 ou 2/slot1)"
            ))),
        }
    }
}

/// Config do teclado. Sempre obtida por leitura e modificada só nos campos necessários.
#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    bytes: [u8; CONFIG_LEN],
}

impl Config {
    pub fn from_bytes(bytes: [u8; CONFIG_LEN]) -> Self {
        Self { bytes }
    }

    pub fn as_bytes(&self) -> &[u8; CONFIG_LEN] {
        &self.bytes
    }

    /// `None` se o byte tiver um valor fora de 0–2.
    pub fn display_mode(&self) -> Option<DisplayMode> {
        DisplayMode::from_byte(self.bytes[offset::DISPLAY_MODE])
    }

    pub fn set_display_mode(&mut self, mode: DisplayMode) {
        self.bytes[offset::DISPLAY_MODE] = mode.as_byte();
    }

    pub fn slot0_frames(&self) -> u8 {
        self.bytes[offset::SLOT0_FRAMES]
    }

    pub fn slot1_frames(&self) -> u8 {
        self.bytes[offset::SLOT1_FRAMES]
    }

    /// Usado na sessão de envio (M2).
    pub fn set_frame_counts(&mut self, slot0: u8, slot1: u8) {
        self.bytes[offset::SLOT0_FRAMES] = slot0;
        self.bytes[offset::SLOT1_FRAMES] = slot1;
    }

    /// Quadros que a tela está mostrando, como trecho da memória de imagens. `None` no relógio
    /// (ou num modo desconhecido).
    pub fn window(&self) -> Option<Window> {
        match self.display_mode()? {
            DisplayMode::Clock => None,
            DisplayMode::Slot0 => Some(Window {
                start: 0,
                len: self.slot0_frames(),
            }),
            DisplayMode::Slot1 => Some(Window {
                start: self.slot0_frames(),
                len: self.slot1_frames(),
            }),
        }
    }

    /// Mostra um trecho qualquer dos `total` quadros já gravados, mudando só as contagens e o
    /// modo (PROTOCOLO.md §7.1). Não envia imagens.
    pub fn set_window(&mut self, window: Window, total: u8) -> Result<()> {
        let (slot0, slot1) = window.counts(total)?;
        self.set_frame_counts(slot0, slot1);
        self.set_display_mode(if window.start == 0 {
            DisplayMode::Slot0
        } else {
            DisplayMode::Slot1
        });
        Ok(())
    }

    pub fn frame_delay_ms(&self) -> u16 {
        u16::from_le_bytes([
            self.bytes[offset::FRAME_DELAY],
            self.bytes[offset::FRAME_DELAY + 1],
        ])
    }

    pub fn set_frame_delay_ms(&mut self, ms: u16) -> Result<()> {
        if ms < MIN_FRAME_DELAY_MS {
            return Err(Error::InvalidValue(format!(
                "delay de {ms} ms (mínimo {MIN_FRAME_DELAY_MS} ms)"
            )));
        }
        self.bytes[offset::FRAME_DELAY..offset::FRAME_DELAY + 2].copy_from_slice(&ms.to_le_bytes());
        Ok(())
    }

    /// Grava data e hora (BCD; dia da semana: domingo = 0, segunda = 1 … sábado = 6).
    pub fn set_datetime(&mut self, now: &NaiveDateTime) {
        let year = (now.year().rem_euclid(100)) as u8;
        let fields = [
            to_bcd(now.second().min(59) as u8),
            to_bcd(now.minute() as u8),
            to_bcd(now.hour() as u8),
            now.weekday().num_days_from_sunday() as u8,
            to_bcd(now.day() as u8),
            to_bcd(now.month() as u8),
            to_bcd(year),
        ];
        self.bytes[offset::DATETIME..offset::DATETIME + 7].copy_from_slice(&fields);
    }

    /// Bytes crus da data/hora: segundo, minuto, hora, dia da semana, dia, mês, ano.
    pub fn datetime_raw(&self) -> [u8; 7] {
        let mut out = [0u8; 7];
        out.copy_from_slice(&self.bytes[offset::DATETIME..offset::DATETIME + 7]);
        out
    }

    /// Data/hora legível. Campos inválidos (o ano volta como `0xFF` na leitura) aparecem como `??`.
    pub fn datetime_display(&self) -> String {
        let [s, mi, h, _wd, d, mo, y] = self.datetime_raw();
        let f = |b: u8| from_bcd(b).map_or_else(|| "??".to_string(), |v| format!("{v:02}"));
        format!("{}/{}/20{} {}:{}:{}", f(d), f(mo), f(y), f(h), f(mi), f(s))
    }

    /// Bytes de luz ([`crate::lighting`]). `interval`: 0 é o mais rápido.
    pub(crate) fn set_lighting(
        &mut self,
        effect: u8,
        brightness: u8,
        interval: u8,
        rainbow: bool,
        color: [u8; 3],
    ) {
        self.bytes[offset::UNDERGLOW_EFFECT] = effect;
        self.bytes[offset::UNDERGLOW_BRIGHTNESS] = brightness;
        self.bytes[offset::UNDERGLOW_SPEED] = interval;
        self.bytes[offset::UNDERGLOW_RAINBOW] = u8::from(rainbow);
        self.bytes[offset::UNDERGLOW_RGB..offset::UNDERGLOW_RGB + 3].copy_from_slice(&color);
    }

    pub(crate) fn set_side_light(&mut self, mode: u8, level: u8, rainbow: u8, color: u8) {
        self.bytes[offset::LED_MODE] = mode;
        self.bytes[offset::LED_SATURATION] = level;
        self.bytes[offset::LED_RAINBOW] = rainbow;
        self.bytes[offset::LED_COLOR] = color;
    }

    pub fn byte(&self, offset: usize) -> u8 {
        self.bytes[offset]
    }
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Config({})", hex(&self.bytes))
    }
}

/// Trecho contínuo da memória de imagens do teclado, em quadros.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub start: u8,
    pub len: u8,
}

impl Window {
    /// Contagens (slot 0, slot 1) que fazem um dos slots cair neste trecho. O slot 1 começa
    /// onde o slot 0 termina, então `slot0 = start` aponta o slot 1 para `start`.
    pub fn counts(self, total: u8) -> Result<(u8, u8)> {
        let end = u16::from(self.start) + u16::from(self.len);
        // Os dois slots precisam de pelo menos 1 quadro, e nada pode passar do que foi gravado.
        if self.len == 0 || end > u16::from(total) || self.len == total {
            return Err(Error::InvalidValue(format!(
                "trecho de quadros inválido: {} a partir de {} (gravados: {total})",
                self.len, self.start
            )));
        }
        Ok(if self.start == 0 {
            (self.len, total - self.len)
        } else {
            (self.start, self.len)
        })
    }
}

/// Bloco de informações do aparelho (`0x03`). Só VID/PID têm significado conhecido.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    bytes: [u8; INFO_LEN],
}

impl DeviceInfo {
    pub fn from_bytes(bytes: [u8; INFO_LEN]) -> Self {
        Self { bytes }
    }

    pub fn as_bytes(&self) -> &[u8; INFO_LEN] {
        &self.bytes
    }

    pub fn vendor_id(&self) -> u16 {
        u16::from_le_bytes([self.bytes[0x15], self.bytes[0x16]])
    }

    pub fn product_id(&self) -> u16 {
        u16::from_le_bytes([self.bytes[0x17], self.bytes[0x18]])
    }
}

impl fmt::Debug for DeviceInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceInfo({})", hex(&self.bytes))
    }
}

/// 0–99 → BCD (`42` → `0x42`). Valores acima de 99 são limitados a 99.
pub fn to_bcd(n: u8) -> u8 {
    let n = n.min(99);
    ((n / 10) << 4) | (n % 10)
}

/// BCD → 0–99. `None` se algum dígito passar de 9.
pub fn from_bcd(b: u8) -> Option<u8> {
    let (hi, lo) = (b >> 4, b & 0x0f);
    (hi <= 9 && lo <= 9).then_some(hi * 10 + lo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, mo, d)
            .unwrap()
            .and_hms_opt(h, mi, s)
            .unwrap()
    }

    #[test]
    fn bcd_round_trip() {
        assert_eq!(to_bcd(0), 0x00);
        assert_eq!(to_bcd(20), 0x20);
        assert_eq!(to_bcd(59), 0x59);
        assert_eq!(to_bcd(99), 0x99);
        for n in 0..100 {
            assert_eq!(from_bcd(to_bcd(n)), Some(n));
        }
        assert_eq!(from_bcd(0xff), None);
        assert_eq!(from_bcd(0x1a), None);
    }

    /// Datas e bytes tirados de pacotes `0x06` do `sniffed-reports.txt`.
    #[test]
    fn datetime_matches_captures() {
        let cases = [
            // sexta, 17/10/2025 14:24:02
            (
                dt(2025, 10, 17, 14, 24, 2),
                [0x02, 0x24, 0x14, 0x05, 0x17, 0x10, 0x25],
            ),
            // quinta, 08/05/2025 00:09:05
            (
                dt(2025, 5, 8, 0, 9, 5),
                [0x05, 0x09, 0x00, 0x04, 0x08, 0x05, 0x25],
            ),
            // segunda, 14/09/2026 12:22:47
            (
                dt(2026, 9, 14, 12, 22, 47),
                [0x47, 0x22, 0x12, 0x01, 0x14, 0x09, 0x26],
            ),
        ];
        for (when, expected) in cases {
            let mut c = Config::from_bytes([0; CONFIG_LEN]);
            c.set_datetime(&when);
            assert_eq!(c.datetime_raw(), expected, "{when}");
        }
    }

    #[test]
    fn sunday_is_zero() {
        let mut c = Config::from_bytes([0; CONFIG_LEN]);
        c.set_datetime(&dt(2026, 12, 6, 10, 0, 0));
        assert_eq!(c.datetime_raw()[3], 0);
    }

    #[test]
    fn datetime_display_marks_invalid_year() {
        let mut bytes = [0u8; CONFIG_LEN];
        bytes[35..42].copy_from_slice(&[0x21, 0x22, 0x16, 0x02, 0x28, 0x10, 0xff]);
        let c = Config::from_bytes(bytes);
        assert_eq!(c.datetime_display(), "28/10/20?? 16:22:21");
    }

    #[test]
    fn setters_touch_only_their_bytes() {
        let original = Config::from_bytes(std::array::from_fn(|i| i as u8 ^ 0xa5));
        let mut c = original.clone();
        c.set_display_mode(DisplayMode::Slot1);
        c.set_frame_counts(3, 4);
        c.set_frame_delay_ms(250).unwrap();

        for i in 0..CONFIG_LEN {
            let touched = [
                offset::DISPLAY_MODE,
                offset::SLOT0_FRAMES,
                offset::SLOT1_FRAMES,
                offset::FRAME_DELAY,
                offset::FRAME_DELAY + 1,
            ];
            if !touched.contains(&i) {
                assert_eq!(c.byte(i), original.byte(i), "byte {i} mudou");
            }
        }
        assert_eq!(c.display_mode(), Some(DisplayMode::Slot1));
        assert_eq!((c.slot0_frames(), c.slot1_frames()), (3, 4));
        assert_eq!(c.frame_delay_ms(), 250);
    }

    #[test]
    fn rejects_delay_below_minimum() {
        let mut c = Config::from_bytes([0; CONFIG_LEN]);
        assert!(c.set_frame_delay_ms(59).is_err());
        assert!(c.set_frame_delay_ms(60).is_ok());
    }

    #[test]
    fn display_mode_parsing() {
        for (s, m) in [
            ("0", DisplayMode::Clock),
            ("clock", DisplayMode::Clock),
            ("Relógio", DisplayMode::Clock),
            ("1", DisplayMode::Slot0),
            ("slot0", DisplayMode::Slot0),
            ("2", DisplayMode::Slot1),
            ("SLOT1", DisplayMode::Slot1),
        ] {
            assert_eq!(s.parse::<DisplayMode>().unwrap(), m, "{s}");
        }
        assert!("3".parse::<DisplayMode>().is_err());
    }

    #[test]
    fn device_info_ids() {
        let mut bytes = [0u8; INFO_LEN];
        bytes[0x15..0x19].copy_from_slice(&[0x0f, 0x32, 0x55, 0x50]);
        let info = DeviceInfo::from_bytes(bytes);
        assert_eq!(info.vendor_id(), 0x320f);
        assert_eq!(info.product_id(), 0x5055);
    }

    #[test]
    fn window_moves_only_counts_and_mode() {
        let before = Config::from_bytes(crate::mock::CAPTURED_CONFIG);
        let mut c = before.clone();
        let w = Window { start: 4, len: 12 };
        c.set_window(w, 32).unwrap();
        assert_eq!((c.slot0_frames(), c.slot1_frames()), (4, 12));
        assert_eq!(c.window(), Some(w));
        for i in 0..CONFIG_LEN {
            if ![33, 34, 46].contains(&i) {
                assert_eq!(c.byte(i), before.byte(i), "offset {i}");
            }
        }

        c.set_window(Window { start: 0, len: 5 }, 32).unwrap();
        assert_eq!((c.slot0_frames(), c.slot1_frames()), (5, 27));
        assert_eq!(c.display_mode(), Some(DisplayMode::Slot0));
    }

    #[test]
    fn window_never_leaves_recorded_frames() {
        for (start, len, total) in [(0, 0, 4), (2, 3, 4), (0, 4, 4), (250, 10, 36)] {
            assert!(Window { start, len }.counts(total).is_err());
        }
        assert_eq!(Window { start: 3, len: 1 }.counts(4).unwrap(), (3, 1));
    }
}
