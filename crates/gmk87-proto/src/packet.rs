//! Building 64-byte packets and parsing 8-byte responses (PROTOCOLO.md §2–§3).

use std::fmt;

use crate::error::{Error, Result};

/// Size of a sent packet, including the report ID.
pub const PACKET_LEN: usize = 64;
/// Size of a response, including the report ID.
pub const RESPONSE_LEN: usize = 8;
/// Report ID of all config packets.
pub const REPORT_ID: u8 = 0x04;
/// Maximum number of data bytes in a packet.
pub const MAX_PAYLOAD: usize = 56;
/// Largest representable position (24 bits).
pub const MAX_POSITION: u32 = 0x00FF_FFFF;

/// A packet ready to send.
pub type Packet = [u8; PACKET_LEN];

/// Commands observed in the official app's captures. There is no variant for anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Command {
    /// Opens a transaction.
    Init = 0x01,
    /// Closes the transaction and applies it.
    Commit = 0x02,
    /// Reads 4 bytes of the device's info block.
    ReadInfo = 0x03,
    /// Reads 4 bytes of the config.
    ReadConfig = 0x05,
    /// Writes the entire config.
    WriteConfig = 0x06,
    /// Sends a chunk of the image.
    FrameData = 0x21,
    /// Starts the image upload session.
    BeginUpload = 0x23,
}

impl Command {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub fn from_code(code: u8) -> Option<Self> {
        Some(match code {
            0x01 => Self::Init,
            0x02 => Self::Commit,
            0x03 => Self::ReadInfo,
            0x05 => Self::ReadConfig,
            0x06 => Self::WriteConfig,
            0x21 => Self::FrameData,
            0x23 => Self::BeginUpload,
            _ => return None,
        })
    }
}

/// 16-bit (wrapping) sum of bytes 3..63.
pub fn checksum(packet: &Packet) -> u16 {
    packet[3..]
        .iter()
        .fold(0u16, |acc, &b| acc.wrapping_add(u16::from(b)))
}

/// Builds a packet: report ID, checksum, command, length, 24-bit position and data.
pub fn build_packet(command: Command, pos: u32, data: &[u8]) -> Result<Packet> {
    if data.len() > MAX_PAYLOAD {
        return Err(Error::PayloadTooLarge(data.len()));
    }
    if pos > MAX_POSITION {
        return Err(Error::PositionOutOfRange(pos));
    }

    let mut packet = [0u8; PACKET_LEN];
    packet[0] = REPORT_ID;
    packet[3] = command.code();
    packet[4] = data.len() as u8; // <= 56, fits in u8
    packet[5..8].copy_from_slice(&pos.to_le_bytes()[..3]);
    packet[8..8 + data.len()].copy_from_slice(data);

    let sum = checksum(&packet);
    packet[1..3].copy_from_slice(&sum.to_le_bytes());
    Ok(packet)
}

/// Keyboard response: echo of the sent bytes 0–3 + 4 data bytes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Response {
    raw: [u8; RESPONSE_LEN],
}

impl Response {
    /// Parses the bytes read. Returns `None` if it is not a response from the config channel.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < RESPONSE_LEN || bytes[0] != REPORT_ID {
            return None;
        }
        let mut raw = [0u8; RESPONSE_LEN];
        raw.copy_from_slice(&bytes[..RESPONSE_LEN]);
        Some(Self { raw })
    }

    pub fn command(&self) -> u8 {
        self.raw[3]
    }

    /// Bytes 4–7: data from `ReadInfo`/`ReadConfig`; an echo for the other commands.
    pub fn data(&self) -> [u8; 4] {
        [self.raw[4], self.raw[5], self.raw[6], self.raw[7]]
    }

    /// Is this the ACK for this packet? Report ID, checksum and command must match. The checksum
    /// includes the position, so this also tells apart consecutive reads of the same command.
    pub fn acknowledges(&self, sent: &Packet) -> bool {
        self.raw[..4] == sent[..4]
    }

    pub fn as_bytes(&self) -> &[u8; RESPONSE_LEN] {
        &self.raw
    }
}

impl fmt::Debug for Response {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Response({})", hex(&self.raw))
    }
}

/// Space-separated hex bytes, for logs.
pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(&format!("{b:02x}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_hex(s: &str) -> Vec<u8> {
        let s: String = s.split_whitespace().collect();
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    fn head(packet: &Packet, n: usize) -> Vec<u8> {
        packet[..n].to_vec()
    }

    #[test]
    fn control_packets_match_captures() {
        let init = build_packet(Command::Init, 0, &[]).unwrap();
        assert_eq!(head(&init, 8), from_hex("04 01 00 01 00 00 00 00"));
        assert!(init[8..].iter().all(|&b| b == 0));

        let commit = build_packet(Command::Commit, 0, &[]).unwrap();
        assert_eq!(head(&commit, 8), from_hex("04 02 00 02 00 00 00 00"));

        let begin = build_packet(Command::BeginUpload, 0, &[]).unwrap();
        assert_eq!(head(&begin, 8), from_hex("04 23 00 23 00 00 00 00"));
    }

    #[test]
    fn read_packets_match_captures() {
        let last_info = build_packet(Command::ReadInfo, 0x24, &[0]).unwrap();
        assert_eq!(head(&last_info, 8), from_hex("04 28 00 03 01 24 00 00"));

        let first_cfg = build_packet(Command::ReadConfig, 0, &[0]).unwrap();
        assert_eq!(head(&first_cfg, 8), from_hex("04 06 00 05 01 00 00 00"));

        let cfg_2c = build_packet(Command::ReadConfig, 0x2c, &[0; 4]).unwrap();
        assert_eq!(head(&cfg_2c, 8), from_hex("04 35 00 05 04 2c 00 00"));
    }

    /// Image packets from `sniffed-reports.txt` (ikkentim/gmk87-usb-reverse).
    #[test]
    fn frame_data_packets_match_captures() {
        let red = [0xf8, 0x00].repeat(28);
        let p = build_packet(Command::FrameData, 0, &red).unwrap();
        assert_eq!(head(&p, 8), from_hex("04 79 1b 21 38 00 00 00"));

        let green = [0x07, 0xe0].repeat(28);
        let p = build_packet(Command::FrameData, 0x00af38, &green).unwrap();
        assert_eq!(head(&p, 8), from_hex("04 84 1a 21 38 38 af 00"));

        let blue = [0x00, 0x1f].repeat(28);
        let p = build_packet(Command::FrameData, 0x0087d8, &blue).unwrap();
        assert_eq!(head(&p, 8), from_hex("04 1c 05 21 38 d8 87 00"));
    }

    #[test]
    fn last_frame_packet_uses_third_position_byte() {
        // Last packet of a 2-frame upload (131 072 bytes): 32 bytes at position 0x01ffe0.
        let p = build_packet(Command::FrameData, 0x01ffe0, &[0; 32]).unwrap();
        assert_eq!(&p[3..8], &[0x21, 0x20, 0xe0, 0xff, 0x01]);
    }

    #[test]
    fn rejects_oversized_payload_and_position() {
        assert!(matches!(
            build_packet(Command::FrameData, 0, &[0; 57]),
            Err(Error::PayloadTooLarge(57))
        ));
        assert!(matches!(
            build_packet(Command::FrameData, 0x0100_0000, &[]),
            Err(Error::PositionOutOfRange(_))
        ));
    }

    #[test]
    fn checksum_sums_command_header_and_data() {
        let p = build_packet(Command::FrameData, 0, &[0xff; 56]).unwrap();
        let expected = (0x21u32 + 56 + 0xff * 56) as u16;
        assert_eq!(u16::from_le_bytes([p[1], p[2]]), expected);
    }

    #[test]
    fn response_ack_requires_matching_checksum() {
        let sent = build_packet(Command::ReadConfig, 0x04, &[0; 4]).unwrap();
        let ok = Response::from_bytes(&from_hex("04 0d 00 05 00 00 f8 ff")).unwrap();
        assert!(ok.acknowledges(&sent));
        assert_eq!(ok.data(), [0x00, 0x00, 0xf8, 0xff]);

        // Same command 0x05 response, but from another position: not the ACK.
        let stale = Response::from_bytes(&from_hex("04 09 00 05 00 00 09 00")).unwrap();
        assert!(!stale.acknowledges(&sent));
    }

    #[test]
    fn response_rejects_short_or_foreign_reports() {
        assert!(Response::from_bytes(&[0x04, 0x01, 0x00]).is_none());
        assert!(Response::from_bytes(&[0x01, 0, 0, 0, 0, 0, 0, 0]).is_none());
    }

    #[test]
    fn command_codes_round_trip() {
        for c in [
            Command::Init,
            Command::Commit,
            Command::ReadInfo,
            Command::ReadConfig,
            Command::WriteConfig,
            Command::FrameData,
            Command::BeginUpload,
        ] {
            assert_eq!(Command::from_code(c.code()), Some(c));
        }
        assert_eq!(Command::from_code(0x00), None);
    }
}
