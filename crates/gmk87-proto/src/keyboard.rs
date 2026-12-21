//! High-level command sequences of the original firmware.

use std::thread;
use std::time::{Duration, Instant};

use chrono::NaiveDateTime;
use tracing::{debug, trace, warn};

use crate::config::{Config, DeviceInfo, DisplayMode, CONFIG_LEN, INFO_LEN};
use crate::device::MAX_WRITABLE_REVISION;
use crate::error::{Error, Result};
use crate::packet::{build_packet, hex, Command, Response};
use crate::transport::Transport;

/// Measured ACK time is 1.5-5 ms.
pub const DEFAULT_ACK_TIMEOUT: Duration = Duration::from_millis(150);
/// `0x02` may write to flash.
pub const COMMIT_ACK_TIMEOUT: Duration = Duration::from_millis(1_000);
/// `0x23` erases the image area before answering, so it grows with the frame count
/// ([`begin_upload_timeout`]).
pub const BEGIN_UPLOAD_ACK_TIMEOUT: Duration = Duration::from_millis(3_000);
pub const BEGIN_UPLOAD_PER_FRAME: Duration = Duration::from_millis(1_000);
/// Pause before each `0x02`, as the official app does.
pub const COMMIT_DELAY: Duration = Duration::from_millis(20);

pub fn ack_timeout(command: Command) -> Duration {
    match command {
        Command::Commit => COMMIT_ACK_TIMEOUT,
        Command::BeginUpload => BEGIN_UPLOAD_ACK_TIMEOUT,
        _ => DEFAULT_ACK_TIMEOUT,
    }
}

pub fn begin_upload_timeout(frames: usize) -> Duration {
    BEGIN_UPLOAD_ACK_TIMEOUT + BEGIN_UPLOAD_PER_FRAME * frames as u32
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceState {
    pub info: DeviceInfo,
    pub config: Config,
}

pub struct Keyboard<T: Transport> {
    transport: T,
    commit_delay: Duration,
}

impl<T: Transport> Keyboard<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            commit_delay: COMMIT_DELAY,
        }
    }

    /// Tests use zero.
    pub fn with_commit_delay(mut self, delay: Duration) -> Self {
        self.commit_delay = delay;
        self
    }

    pub fn transport(&self) -> &T {
        &self.transport
    }

    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    pub fn into_inner(self) -> T {
        self.transport
    }

    /// Foreign responses are discarded. No ACK in time gives [`Error::Timeout`]; never resends.
    pub fn send(&mut self, command: Command, pos: u32, data: &[u8]) -> Result<[u8; 4]> {
        self.send_with_timeout(command, pos, data, ack_timeout(command))
    }

    pub fn send_with_timeout(
        &mut self,
        command: Command,
        pos: u32,
        data: &[u8],
        timeout: Duration,
    ) -> Result<[u8; 4]> {
        let packet = build_packet(command, pos, data)?;

        if command == Command::Commit && !self.commit_delay.is_zero() {
            thread::sleep(self.commit_delay);
        }

        trace!(target: "gmk87::usb", "OUT {}", hex(&packet));
        self.transport.write(&packet)?;

        let started = Instant::now();
        let deadline = started + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let timed_out = || Error::Timeout {
                command: command.code(),
                pos,
                timeout,
            };
            if remaining.is_zero() {
                return Err(timed_out());
            }
            let Some(bytes) = self.transport.read(remaining)? else {
                return Err(timed_out());
            };
            trace!(target: "gmk87::usb", "IN  {}", hex(&bytes));
            match Response::from_bytes(&bytes) {
                Some(resp) if resp.acknowledges(&packet) => {
                    if command == Command::BeginUpload {
                        debug!(ms = started.elapsed().as_millis() as u64, "ACK of 0x23");
                    }
                    return Ok(resp.data());
                }
                _ => warn!(
                    "reply discarded (expected ACK of 0x{:02x}): {}",
                    command.code(),
                    hex(&bytes)
                ),
            }
        }
    }

    /// Official app's sequence: `01`, `03`×10, `02`, `05`×13.
    pub fn read_state(&mut self) -> Result<DeviceState> {
        debug!("reading info and config");
        self.send(Command::Init, 0, &[])?;

        let mut info = [0u8; INFO_LEN];
        for pos in (0..0x24).step_by(4) {
            let data = self.send(Command::ReadInfo, pos as u32, &[0; 4])?;
            info[pos..pos + 4].copy_from_slice(&data);
        }
        let data = self.send(Command::ReadInfo, 0x24, &[0])?;
        info[0x24] = data[0];

        self.send(Command::Commit, 0, &[])?;

        // First 1-byte read is discarded, as in the official app.
        self.send(Command::ReadConfig, 0, &[0])?;
        let mut config = [0u8; CONFIG_LEN];
        for pos in (0..CONFIG_LEN).step_by(4) {
            let data = self.send(Command::ReadConfig, pos as u32, &[0; 4])?;
            config[pos..pos + 4].copy_from_slice(&data);
        }

        let state = DeviceState {
            info: DeviceInfo::from_bytes(info),
            config: Config::from_bytes(config),
        };
        debug!(?state, "state read");
        Ok(state)
    }

    pub fn read_config(&mut self) -> Result<Config> {
        Ok(self.read_state()?.config)
    }

    /// `01`, `06`, `02`. Only with a config obtained by reading.
    pub fn write_config(&mut self, config: &Config) -> Result<()> {
        self.check_writable()?;
        debug!(?config, "writing config");
        self.send(Command::Init, 0, &[])?;
        self.send(Command::WriteConfig, 0, config.as_bytes())?;
        self.send(Command::Commit, 0, &[])?;
        Ok(())
    }

    /// Refuses firmware newer than [`MAX_WRITABLE_REVISION`].
    pub(crate) fn check_writable(&self) -> Result<()> {
        match self.transport.firmware_revision() {
            Some(r) if r > MAX_WRITABLE_REVISION => Err(Error::UnsupportedFirmware(r)),
            _ => Ok(()),
        }
    }

    /// Read, modify, write; returns what was written.
    pub fn update_config(
        &mut self,
        modify: impl FnOnce(&mut Config) -> Result<()>,
    ) -> Result<Config> {
        let mut config = self.read_config()?;
        modify(&mut config)?;
        self.write_config(&config)?;
        Ok(config)
    }

    pub fn sync_time(&mut self, now: NaiveDateTime) -> Result<Config> {
        self.update_config(|c| {
            c.set_datetime(&now);
            Ok(())
        })
    }

    /// Also sets the time, as the official app does on every write.
    pub fn set_display_mode(&mut self, mode: DisplayMode, now: NaiveDateTime) -> Result<Config> {
        self.update_config(|c| {
            c.set_display_mode(mode);
            c.set_datetime(&now);
            Ok(())
        })
    }
}
