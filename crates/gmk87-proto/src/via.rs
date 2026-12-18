//! Reading keys and macros through the VIA interface (`0xFF60`), for backup. **Read-only**: the
//! only commands this module knows how to send are in [`ViaRead`].
//!
//! 32-byte packets in both directions, no report ID; the response repeats the command in the
//! first byte. Format checked against the V0111 firmware and the GMK87Control app
//! (`docs/PESQUISA_HARDWARE.md`).

use std::time::Duration;

use tracing::trace;

use crate::error::{Error, Result};
use crate::packet::hex;

pub const VIA_PACKET: usize = 32;
/// Key bytes per layer: 120 positions of 2 bytes.
pub const LAYER_BYTES: usize = 240;
/// Size of each read. Divides [`LAYER_BYTES`]: no read spans two layers, which the firmware
/// stores in different places.
const CHUNK: usize = 24;
const TIMEOUT: Duration = Duration::from_millis(600);

/// VIA commands that only read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViaRead {
    Protocol = 0x01,
    MacroCount = 0x0C,
    MacroSize = 0x0D,
    Macros = 0x0E,
    LayerCount = 0x11,
    Keymap = 0x12,
}

/// Channel to the VIA interface.
pub trait ViaPort {
    fn write(&mut self, packet: &[u8; VIA_PACKET]) -> Result<()>;
    /// Waits for a response; `Ok(None)` = nothing arrived in time.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>>;
}

/// Everything that can be read through VIA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViaBackup {
    pub protocol: u16,
    /// Keys of each layer, as they come from the keyboard (2 bytes per key, high byte first).
    pub layers: Vec<Vec<u8>>,
    pub macro_count: u8,
    pub macros: Vec<u8>,
}

/// Reads keys and macros. Stops at the first error, without repeating commands.
pub fn read_backup(port: &mut impl ViaPort) -> Result<ViaBackup> {
    let r = request(port, ViaRead::Protocol, &[])?;
    let protocol = u16::from_be_bytes([r[1], r[2]]);

    let layer_count = request(port, ViaRead::LayerCount, &[])?[1];
    if !(1..=8).contains(&layer_count) {
        return Err(Error::InvalidValue(format!(
            "o teclado informou {layer_count} camadas de teclas"
        )));
    }
    let keys = read_block(
        port,
        ViaRead::Keymap,
        usize::from(layer_count) * LAYER_BYTES,
    )?;

    let macro_count = request(port, ViaRead::MacroCount, &[])?[1];
    let r = request(port, ViaRead::MacroSize, &[])?;
    let macro_size = usize::from(u16::from_be_bytes([r[1], r[2]]));
    if macro_size > 4096 {
        return Err(Error::InvalidValue(format!(
            "o teclado informou {macro_size} bytes de macros"
        )));
    }
    let macros = read_block(port, ViaRead::Macros, macro_size)?;

    Ok(ViaBackup {
        protocol,
        layers: keys.chunks(LAYER_BYTES).map(<[u8]>::to_vec).collect(),
        macro_count,
        macros,
    })
}

fn read_block(port: &mut impl ViaPort, command: ViaRead, total: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(total);
    while out.len() < total {
        let n = CHUNK.min(total - out.len());
        let [hi, lo] = (out.len() as u16).to_be_bytes();
        let args = [hi, lo, n as u8];
        let r = request(port, command, &args)?;
        if r[1..4] != args {
            return Err(Error::UnexpectedPacket(format!(
                "resposta VIA de outro trecho: {}",
                hex(&r)
            )));
        }
        out.extend_from_slice(&r[4..4 + n]);
    }
    Ok(out)
}

fn request(port: &mut impl ViaPort, command: ViaRead, args: &[u8]) -> Result<[u8; VIA_PACKET]> {
    let code = command as u8;
    let mut packet = [0u8; VIA_PACKET];
    packet[0] = code;
    packet[1..1 + args.len()].copy_from_slice(args);
    trace!(target: "gmk87::usb", "VIA OUT {}", hex(&packet));
    port.write(&packet)?;
    let reply = port.read(TIMEOUT)?.ok_or(Error::Timeout {
        command: code,
        pos: 0,
        timeout: TIMEOUT,
    })?;
    trace!(target: "gmk87::usb", "VIA IN  {}", hex(&reply));
    let reply: [u8; VIA_PACKET] = reply
        .get(..VIA_PACKET)
        .and_then(|r| r.try_into().ok())
        .filter(|r: &[u8; VIA_PACKET]| r[0] == code)
        .ok_or_else(|| {
            // This also happens if another program (VIA) is using the same interface.
            Error::UnexpectedPacket(format!(
                "resposta VIA inesperada para 0x{code:02x}: {}",
                hex(&reply)
            ))
        })?;
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fake VIA keyboard that also records what it received.
    struct Fake {
        keys: Vec<u8>,
        macros: Vec<u8>,
        sent: Vec<u8>,
        reply: Option<Vec<u8>>,
        mute: bool,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                keys: (0..4 * LAYER_BYTES).map(|i| (i % 251) as u8).collect(),
                macros: (0..512).map(|i| (i % 13) as u8).collect(),
                sent: Vec::new(),
                reply: None,
                mute: false,
            }
        }
    }

    impl ViaPort for Fake {
        fn write(&mut self, p: &[u8; VIA_PACKET]) -> Result<()> {
            self.sent.push(p[0]);
            let mut r = p.to_vec();
            let pos = usize::from(u16::from_be_bytes([p[1], p[2]]));
            let n = usize::from(p[3]);
            match p[0] {
                0x01 => r[2] = 9,
                0x0C => r[1] = 16,
                0x0D => r[1] = 2,
                0x11 => r[1] = 4,
                0x0E => r[4..4 + n].copy_from_slice(&self.macros[pos..pos + n]),
                0x12 => {
                    assert_eq!(pos / LAYER_BYTES, (pos + n - 1) / LAYER_BYTES);
                    r[4..4 + n].copy_from_slice(&self.keys[pos..pos + n]);
                }
                other => panic!("comando 0x{other:02x} não é de leitura"),
            }
            self.reply = (!self.mute).then_some(r);
            Ok(())
        }

        fn read(&mut self, _timeout: Duration) -> Result<Option<Vec<u8>>> {
            Ok(self.reply.take())
        }
    }

    #[test]
    fn reads_everything() {
        let mut fake = Fake::new();
        let b = read_backup(&mut fake).unwrap();
        assert_eq!((b.protocol, b.macro_count), (9, 16));
        assert_eq!(b.layers.len(), 4);
        assert_eq!(b.layers.concat(), fake.keys);
        assert_eq!(b.macros, fake.macros);
    }

    #[test]
    fn stops_at_the_first_silence() {
        let mut fake = Fake::new();
        fake.mute = true;
        assert!(matches!(
            read_backup(&mut fake),
            Err(Error::Timeout { command: 1, .. })
        ));
        assert_eq!(fake.sent, [0x01]);
    }
}
