//! High-level command sequences (PROTOCOLO.md §4.1).

use std::thread;
use std::time::{Duration, Instant};

use chrono::NaiveDateTime;
use tracing::{debug, trace, warn};

use crate::config::{Config, DeviceInfo, DisplayMode, CONFIG_LEN, INFO_LEN};
use crate::device::MAX_WRITABLE_REVISION;
use crate::error::{Error, Result};
use crate::packet::{build_packet, hex, Command, Response};
use crate::transport::Transport;

/// ACK timeout for most commands (measured: 1.5–5 ms).
pub const DEFAULT_ACK_TIMEOUT: Duration = Duration::from_millis(150);
/// `0x02` may write to flash.
pub const COMMIT_ACK_TIMEOUT: Duration = Duration::from_millis(1_000);
/// `0x23` erases the image area before responding; the time grows with the number of frames
/// (captures: 260–320 ms for 2 frames). See [`begin_upload_timeout`].
pub const BEGIN_UPLOAD_ACK_TIMEOUT: Duration = Duration::from_millis(3_000);
/// Per-frame margin on the `0x23` timeout.
pub const BEGIN_UPLOAD_PER_FRAME: Duration = Duration::from_millis(1_000);
/// Pause before each `0x02`, like the official app (~20 ms in the captures).
pub const COMMIT_DELAY: Duration = Duration::from_millis(20);

/// ACK timeout per command.
pub fn ack_timeout(command: Command) -> Duration {
    match command {
        Command::Commit => COMMIT_ACK_TIMEOUT,
        Command::BeginUpload => BEGIN_UPLOAD_ACK_TIMEOUT,
        _ => DEFAULT_ACK_TIMEOUT,
    }
}

/// `0x23` timeout for an upload of `frames` frames: 3 s + 1 s per frame.
pub fn begin_upload_timeout(frames: usize) -> Duration {
    BEGIN_UPLOAD_ACK_TIMEOUT + BEGIN_UPLOAD_PER_FRAME * frames as u32
}

/// What is read from the keyboard on connect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceState {
    pub info: DeviceInfo,
    pub config: Config,
}

/// Keyboard connected through a [`Transport`].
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

    /// Changes the pause before `0x02` (tests use zero).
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

    /// Sends a command and waits for the ACK. Responses that do not belong to this packet are
    /// discarded. No ACK in time → [`Error::Timeout`]; the command is **not** resent.
    pub fn send(&mut self, command: Command, pos: u32, data: &[u8]) -> Result<[u8; 4]> {
        self.send_with_timeout(command, pos, data, ack_timeout(command))
    }

    /// Like [`Self::send`], with a timeout chosen by the caller.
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
                        debug!(ms = started.elapsed().as_millis() as u64, "ACK de 0x23");
                    }
                    return Ok(resp.data());
                }
                _ => warn!(
                    "resposta descartada (esperava ACK de 0x{:02x}): {}",
                    command.code(),
                    hex(&bytes)
                ),
            }
        }
    }

    /// Reads the info block and the config, in the official app's sequence:
    /// `01`, `03`×10, `02`, `05`×13.
    pub fn read_state(&mut self) -> Result<DeviceState> {
        debug!("lendo informações e config");
        self.send(Command::Init, 0, &[])?;

        let mut info = [0u8; INFO_LEN];
        for pos in (0..0x24).step_by(4) {
            let data = self.send(Command::ReadInfo, pos as u32, &[0; 4])?;
            info[pos..pos + 4].copy_from_slice(&data);
        }
        let data = self.send(Command::ReadInfo, 0x24, &[0])?;
        info[0x24] = data[0];

        self.send(Command::Commit, 0, &[])?;

        // The first read (1 byte) is discarded, as in the official app.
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
        debug!(?state, "estado lido");
        Ok(state)
    }

    /// Shortcut for [`Self::read_state`] when only the config matters.
    pub fn read_config(&mut self) -> Result<Config> {
        Ok(self.read_state()?.config)
    }

    /// Writes the config: `01`, `06`, `02`. Use only with a config obtained by reading.
    pub fn write_config(&mut self, config: &Config) -> Result<()> {
        self.check_writable()?;
        debug!(?config, "gravando config");
        self.send(Command::Init, 0, &[])?;
        self.send(Command::WriteConfig, 0, config.as_bytes())?;
        self.send(Command::Commit, 0, &[])?;
        Ok(())
    }

    /// Refuses to write on firmware newer than the known ones.
    pub(crate) fn check_writable(&self) -> Result<()> {
        match self.transport.firmware_revision() {
            Some(r) if r > MAX_WRITABLE_REVISION => Err(Error::UnsupportedFirmware(r)),
            _ => Ok(()),
        }
    }

    /// Read → modify → write. Returns the config that was written.
    pub fn update_config(
        &mut self,
        modify: impl FnOnce(&mut Config) -> Result<()>,
    ) -> Result<Config> {
        let mut config = self.read_config()?;
        modify(&mut config)?;
        self.write_config(&config)?;
        Ok(config)
    }

    /// Sets the keyboard clock.
    pub fn sync_time(&mut self, now: NaiveDateTime) -> Result<Config> {
        self.update_config(|c| {
            c.set_datetime(&now);
            Ok(())
        })
    }

    /// Changes what the screen shows. Also sets the time, as the official app does on every write.
    pub fn set_display_mode(&mut self, mode: DisplayMode, now: NaiveDateTime) -> Result<Config> {
        self.update_config(|c| {
            c.set_display_mode(mode);
            c.set_datetime(&now);
            Ok(())
        })
    }
}
