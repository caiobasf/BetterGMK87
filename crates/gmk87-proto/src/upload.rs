//! Image upload session (PROTOCOLO.md §4.1 and §7).
//!
//! An upload rewrites **both slots**. Official app sequence, after the read:
//! `01`, `01`, `06`, `02`, `23`, `21`×N, `02`.

use std::time::Instant;

use chrono::NaiveDateTime;
use tracing::{debug, info};

use crate::config::{Config, DisplayMode};
use crate::error::{Error, Result};
use crate::image::{Animation, FRAME_BYTES};
use crate::keyboard::{begin_upload_timeout, Keyboard};
use crate::packet::{Command, MAX_PAYLOAD, MAX_POSITION};
use crate::transport::Transport;
use crate::MAX_TOTAL_FRAMES;

/// What to upload.
#[derive(Debug, Clone, Copy)]
pub struct UploadRequest<'a> {
    pub slot0: &'a Animation,
    pub slot1: &'a Animation,
    /// A single delay for both slots (the keyboard does not store a per-frame delay).
    pub delay_ms: u16,
    /// What the screen shows when done.
    pub show: DisplayMode,
}

/// Upload progress, in image bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub sent: usize,
    pub total: usize,
}

impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            1.0
        } else {
            self.sent as f32 / self.total as f32
        }
    }
}

/// Checks the frame limit and builds the `[slot 0…, slot 1…]` buffer.
pub fn build_upload_buffer(slot0: &Animation, slot1: &Animation) -> Result<Vec<u8>> {
    let total = slot0.len() + slot1.len();
    if slot0.is_empty() || slot1.is_empty() {
        return Err(Error::NoFrames);
    }
    if total > MAX_TOTAL_FRAMES {
        return Err(Error::TooManyFrames {
            total,
            max: MAX_TOTAL_FRAMES,
        });
    }
    let mut data = slot0.encode();
    data.extend_from_slice(&slot1.encode());
    Ok(data)
}

/// How many frames each slot can have to fit in [`MAX_TOTAL_FRAMES`], split in proportion
/// to the original frame counts (each slot keeps at least 1).
pub fn split_frame_budget(slot0: usize, slot1: usize) -> (usize, usize) {
    let (c0, c1) = (slot0.max(1), slot1.max(1));
    if c0 + c1 <= MAX_TOTAL_FRAMES {
        return (c0, c1);
    }
    let share = (MAX_TOTAL_FRAMES * c0 + (c0 + c1) / 2) / (c0 + c1);
    let a0 = share.clamp(1, MAX_TOTAL_FRAMES - 1).min(c0);
    let a1 = (MAX_TOTAL_FRAMES - a0).min(c1);
    let a0 = (MAX_TOTAL_FRAMES - a1).min(c0);
    (a0, a1)
}

/// Like [`split_frame_budget`], for any number of animations: splits `max` in proportion
/// to the original frame counts, with at least 1 for each.
pub fn split_frames(counts: &[usize], max: usize) -> Vec<usize> {
    let total: usize = counts.iter().sum();
    if total <= max {
        return counts.to_vec();
    }
    let mut out: Vec<usize> = counts.iter().map(|c| (c * max / total).max(1)).collect();
    // Rounding leaves leftovers (or an excess, because of the minimum): adjust one frame at a time.
    while out.iter().sum::<usize>() > max {
        match (0..out.len())
            .filter(|&i| out[i] > 1)
            .max_by_key(|&i| out[i])
        {
            Some(i) => out[i] -= 1,
            None => break,
        }
    }
    while out.iter().sum::<usize>() < max {
        match (0..out.len())
            .filter(|&i| out[i] < counts[i])
            .max_by_key(|&i| (counts[i] * 1000) / out[i])
        {
            Some(i) => out[i] += 1,
            None => break,
        }
    }
    out
}

/// How many `0x21` packets a buffer produces.
pub fn packet_count(data_len: usize) -> usize {
    data_len.div_ceil(MAX_PAYLOAD)
}

impl<T: Transport> Keyboard<T> {
    /// Reads the config, adjusts frames/delay/mode/time and uploads the two animations.
    /// Returns the config that was written.
    pub fn upload(
        &mut self,
        request: &UploadRequest<'_>,
        now: NaiveDateTime,
        progress: impl FnMut(Progress),
    ) -> Result<Config> {
        let data = build_upload_buffer(request.slot0, request.slot1)?;

        let mut config = self.read_config()?;
        // build_upload_buffer already guaranteed each count fits within the limit.
        config.set_frame_counts(request.slot0.len() as u8, request.slot1.len() as u8);
        config.set_frame_delay_ms(request.delay_ms)?;
        config.set_display_mode(request.show);
        config.set_datetime(&now);

        self.upload_raw(&config, &data, progress)?;
        Ok(config)
    }

    /// Just the upload session, with a config that was already read and adjusted:
    /// `01`, `01`, `06`, `02`, `23`, `21`×N, `02`.
    ///
    /// `data` must have exactly `(slot 0 frames + slot 1 frames) × 65 536` bytes, as given by
    /// the config. Do not interrupt midway: the keyboard is left waiting for frames.
    pub fn upload_raw(
        &mut self,
        config: &Config,
        data: &[u8],
        mut progress: impl FnMut(Progress),
    ) -> Result<()> {
        self.check_writable()?;
        let frames = usize::from(config.slot0_frames()) + usize::from(config.slot1_frames());
        if config.slot0_frames() == 0 || config.slot1_frames() == 0 {
            return Err(Error::InvalidValue(
                "a config precisa de pelo menos 1 quadro em cada slot".into(),
            ));
        }
        if data.len() != frames * FRAME_BYTES {
            return Err(Error::InvalidValue(format!(
                "buffer de {} bytes não bate com {frames} quadros de {FRAME_BYTES} bytes",
                data.len()
            )));
        }
        if data.len() > MAX_POSITION as usize + 1 {
            return Err(Error::PositionOutOfRange(data.len() as u32));
        }

        let started = Instant::now();
        info!(
            frames,
            bytes = data.len(),
            packets = packet_count(data.len()),
            "iniciando envio"
        );

        self.send(Command::Init, 0, &[])?;
        self.send(Command::Init, 0, &[])?;
        self.send(Command::WriteConfig, 0, config.as_bytes())?;
        self.send(Command::Commit, 0, &[])?;
        self.send_with_timeout(Command::BeginUpload, 0, &[], begin_upload_timeout(frames))?;

        let total = data.len();
        progress(Progress { sent: 0, total });
        for (i, chunk) in data.chunks(MAX_PAYLOAD).enumerate() {
            let pos = i * MAX_PAYLOAD;
            self.send(Command::FrameData, pos as u32, chunk)?;
            progress(Progress {
                sent: pos + chunk.len(),
                total,
            });
        }

        self.send(Command::Commit, 0, &[])?;
        debug!(ms = started.elapsed().as_millis() as u64, "envio concluído");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_budget_is_proportional_and_fits() {
        assert_eq!(split_frame_budget(10, 5), (10, 5));
        assert_eq!(split_frame_budget(120, 1), (89, 1));
        assert_eq!(split_frame_budget(100, 100), (45, 45));
        assert_eq!(split_frame_budget(1, 200), (1, 89));
        assert_eq!(split_frame_budget(20, 100), (15, 75));
        let (a, b) = split_frame_budget(89, 20);
        assert_eq!(a + b, MAX_TOTAL_FRAMES);
    }

    #[test]
    fn split_frames_fits_any_number_of_screens() {
        assert_eq!(split_frames(&[10, 5, 1], 36), [10, 5, 1]);
        assert_eq!(split_frames(&[40, 40], 36), [18, 18]);
        for counts in [vec![100, 1, 1], vec![30, 20, 10, 5], vec![90; 12]] {
            let out = split_frames(&counts, 36);
            assert_eq!(out.iter().sum::<usize>(), 36, "{counts:?} -> {out:?}");
            assert!(out.iter().zip(&counts).all(|(o, c)| *o >= 1 && o <= c));
        }
    }

    #[test]
    fn two_frames_need_2341_packets() {
        // Same as the official app's capture: 131 072 bytes → 2 340 full packets + 1 of 32 bytes.
        assert_eq!(packet_count(2 * FRAME_BYTES), 2341);
    }

    #[test]
    fn buffer_is_slot0_then_slot1() {
        let white = Animation::solid([255, 255, 255]);
        let black = Animation::solid([0, 0, 0]);
        let data = build_upload_buffer(&white, &black).unwrap();
        assert_eq!(data.len(), 2 * FRAME_BYTES);
        assert_eq!(&data[..2], &[0xff, 0xff]);
        assert_eq!(&data[FRAME_BYTES..FRAME_BYTES + 2], &[0, 0]);
    }

    #[test]
    fn rejects_more_than_the_maximum() {
        let frames = vec![Animation::solid([0, 0, 0]).frames()[0].clone(); 50];
        let many = Animation::from_frames(frames, vec![100; 50]).unwrap();
        let err = build_upload_buffer(&many, &many).unwrap_err();
        assert!(matches!(
            err,
            Error::TooManyFrames {
                total: 100,
                max: MAX_TOTAL_FRAMES
            }
        ));
    }
}
