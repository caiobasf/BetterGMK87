//! Fake transports for testing without the keyboard.
//!
//! - [`SimulatedKeyboard`]: responds like the keyboard, keeping the config in memory. Used by
//!   the CLI (`--sim`) and for developing the GUI.
//! - [`ScriptedTransport`]: replays a real capture and fails if a sent packet differs from the
//!   captured one, byte for byte.

use std::collections::VecDeque;
use std::time::Duration;

use crate::config::{CONFIG_LEN, INFO_LEN};
use crate::error::{Error, Result};
use crate::packet::{hex, Command, Packet, PACKET_LEN, RESPONSE_LEN};
use crate::transport::Transport;

/// Info block identical to the one in the captures.
pub const CAPTURED_INFO: [u8; INFO_LEN] = [
    0xaa, 0x55, 0x00, 0x00, 0x03, 0x00, 0x18, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x0f, 0x32, 0x55, 0x50, 0x00, 0x01, 0x00, 0x10, 0x01, 0x00, 0xf0,
    0x87, 0x02, 0x22, 0x5a, 0x00,
];

/// Config from the upload captured from the official app (`gmk87sniffed.pcapng`).
pub const CAPTURED_CONFIG: [u8; CONFIG_LEN] = [
    0x00, 0x08, 0x08, 0x01, 0x00, 0x00, 0x18, 0xff, 0x00, 0x0d, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0x02, 0x00,
    0x01, 0x02, 0x01, 0x56, 0x12, 0x13, 0x03, 0x22, 0x10, 0x25, 0x00, 0xe8, 0x03, 0x00, 0x01, 0x00,
];

/// Simulated keyboard: echoes each packet, answers reads and stores config writes.
#[derive(Debug, Clone)]
pub struct SimulatedKeyboard {
    pub info: [u8; INFO_LEN],
    pub config: [u8; CONFIG_LEN],
    /// Commands received, in order: (command, position, data length).
    pub history: Vec<(u8, u32, usize)>,
    pending: VecDeque<Vec<u8>>,
}

impl Default for SimulatedKeyboard {
    fn default() -> Self {
        Self::new(CAPTURED_INFO, CAPTURED_CONFIG)
    }
}

impl SimulatedKeyboard {
    pub fn new(info: [u8; INFO_LEN], config: [u8; CONFIG_LEN]) -> Self {
        Self {
            info,
            config,
            history: Vec::new(),
            pending: VecDeque::new(),
        }
    }

    /// Codes of the commands received, in order.
    pub fn commands(&self) -> Vec<u8> {
        self.history.iter().map(|&(c, _, _)| c).collect()
    }
}

impl Transport for SimulatedKeyboard {
    fn write(&mut self, packet: &Packet) -> Result<()> {
        let cmd = packet[3];
        let len = usize::from(packet[4]);
        let pos = u32::from_le_bytes([packet[5], packet[6], packet[7], 0]);
        let p = pos as usize;
        self.history.push((cmd, pos, len));

        let mut resp = packet[..RESPONSE_LEN].to_vec();
        if cmd == crate::video::COMMAND {
            // Video of the project firmware v6: palette and blocks have no response; the rest
            // answers "done" in the last byte.
            if !matches!(packet[5], 1 | 2) {
                resp[7] = 0;
                self.pending.push_back(resp);
            }
            return Ok(());
        }
        match Command::from_code(cmd) {
            Some(Command::ReadInfo) => {
                resp[4..8].fill(0);
                for i in 0..len.min(4) {
                    resp[4 + i] = self.info.get(p + i).copied().unwrap_or(0);
                }
            }
            Some(Command::ReadConfig) => {
                resp[4..8].fill(0);
                if len == 4 {
                    for i in 0..4 {
                        resp[4 + i] = self.config.get(p + i).copied().unwrap_or(0);
                    }
                }
            }
            Some(Command::WriteConfig) => {
                let n = len.min(CONFIG_LEN);
                self.config[..n].copy_from_slice(&packet[8..8 + n]);
            }
            Some(_) => {}
            None => {
                return Err(Error::UnexpectedPacket(format!(
                    "comando desconhecido 0x{cmd:02x}"
                )))
            }
        }
        self.pending.push_back(resp);
        Ok(())
    }

    fn read(&mut self, _timeout: Duration) -> Result<Option<Vec<u8>>> {
        Ok(self.pending.pop_front())
    }
}

/// A sent packet → response pair, as in a capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    pub out: Packet,
    pub response: Option<Vec<u8>>,
}

/// Reads a text fixture: lines `OUT <64-byte hex>` and `IN <hex>`; `#` starts a comment.
pub fn parse_fixture(text: &str) -> Result<Vec<Exchange>> {
    let bad = |line: &str| Error::InvalidValue(format!("linha de fixture inválida: {line}"));
    let decode = |s: &str, line: &str| -> Result<Vec<u8>> {
        if !s.len().is_multiple_of(2) {
            return Err(bad(line));
        }
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| bad(line)))
            .collect()
    };

    let mut out: Vec<Exchange> = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (dir, data) = line
            .split_once(char::is_whitespace)
            .ok_or_else(|| bad(line))?;
        let bytes = decode(data.trim(), line)?;
        match dir {
            "OUT" => {
                let packet: Packet = bytes.try_into().map_err(|_| bad(line))?;
                out.push(Exchange {
                    out: packet,
                    response: None,
                });
            }
            "IN" => {
                let last = out.last_mut().ok_or_else(|| bad(line))?;
                last.response = Some(bytes);
            }
            _ => return Err(bad(line)),
        }
    }
    Ok(out)
}

/// Replays a capture. Each `write` must be identical to the capture's next `OUT`.
#[derive(Debug, Clone)]
pub struct ScriptedTransport {
    script: VecDeque<Exchange>,
    pending: Option<Vec<u8>>,
    sent: usize,
}

impl ScriptedTransport {
    pub fn new(script: Vec<Exchange>) -> Self {
        Self {
            script: script.into(),
            pending: None,
            sent: 0,
        }
    }

    pub fn from_fixture(text: &str) -> Result<Self> {
        Ok(Self::new(parse_fixture(text)?))
    }

    /// Capture packets that have not been sent yet.
    pub fn remaining(&self) -> usize {
        self.script.len()
    }
}

impl Transport for ScriptedTransport {
    fn write(&mut self, packet: &Packet) -> Result<()> {
        let index = self.sent;
        self.sent += 1;
        let Some(expected) = self.script.pop_front() else {
            return Err(Error::UnexpectedPacket(format!(
                "pacote #{index} além do fim da captura: {}",
                hex(packet)
            )));
        };
        if expected.out != *packet {
            let diff: Vec<usize> = (0..PACKET_LEN)
                .filter(|&i| expected.out[i] != packet[i])
                .collect();
            return Err(Error::UnexpectedPacket(format!(
                "pacote #{index} difere nos bytes {diff:?}\n  esperado: {}\n  enviado:  {}",
                hex(&expected.out),
                hex(packet)
            )));
        }
        self.pending = expected.response;
        Ok(())
    }

    fn read(&mut self, _timeout: Duration) -> Result<Option<Vec<u8>>> {
        Ok(self.pending.take())
    }
}
