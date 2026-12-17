//! Firmware do projeto (V0111 com os nossos remendos): comando VIA `0x04`, que responde pelo cabo e
//! pelo receptor 2.4G. Formato em `firmware/README.md`.
//!
//! Trocar a tela por aqui só muda a RAM do teclado: nada é gravado, e ao religar ele volta à
//! configuração inicial.

use std::time::{Duration, Instant};

use tracing::{trace, warn};

use crate::config::{Config, DisplayMode, CONFIG_LEN};
use crate::error::{Error, Result};
use crate::packet::hex;
use crate::via::{ViaPort, VIA_PACKET};

pub(crate) const COMMAND: u8 = 0x04;
const IDENTIFY: u8 = 0x00;
const SHOW: u8 = 0x01;
const SIGNATURE: &[u8] = b"KS";
const FEATURE_SHOW: u8 = 1;
/// Leitura da flash do chip (VIA `0x03`).
const FEATURE_READ_FLASH: u8 = 2;
/// Leitura da memória de imagens (`04 1A`/`04 1B`, v5).
const FEATURE_READ_IMAGES: u8 = 16;
const FEATURE_UPLOAD: u8 = 8;
const FEATURE_LIGHTS: u8 = 32;
const FEATURE_VIDEO: u8 = 64;
/// LED lateral e regravação dos desenhos do sistema (v7).
const FEATURE_SIDE: u8 = 128;
/// Ida e volta medida no 2.4G: 5–19 ms. Sem resposta, o teclado costuma estar dormindo.
const TIMEOUT: Duration = Duration::from_millis(400);

/// O que o firmware conta sobre si.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectInfo {
    pub version: u8,
    /// Respondeu pelo 2.4G (senão, pelo cabo).
    pub wireless: bool,
    /// Aceita envio de imagens ([`crate::project_upload`]).
    pub can_upload: bool,
    /// Aceita cor por tecla e ajuste completo das luzes ([`crate::lighting`]).
    pub can_light: bool,
    /// Aceita vídeo pelo cabo ([`crate::video`]).
    pub can_play: bool,
    /// Config da tela em uso: só modo, contagens e atraso; o resto é zero.
    pub config: Config,
    /// Muda o LED lateral na hora.
    pub can_side: bool,
    /// Regrava os desenhos do sistema (fundo e relógio).
    pub can_system: bool,
    /// Lê a flash do chip, para a cópia de segurança.
    pub can_read_flash: bool,
    /// Lê a memória de imagens.
    pub can_read_images: bool,
    /// Recursos da v8 em diante (byte 12); zero nas anteriores.
    pub features2: crate::project_store::Features2,
}

/// Pergunta quem é. [`Error::NotProjectFirmware`] se o teclado respondeu, mas é outro firmware.
pub fn identify(port: &mut impl ViaPort) -> Result<ProjectInfo> {
    let r = request(port, &[COMMAND, IDENTIFY])?;
    if &r[2..4] != SIGNATURE || r[5] & FEATURE_SHOW == 0 {
        return Err(Error::NotProjectFirmware);
    }
    let mut config = Config::from_bytes([0; CONFIG_LEN]);
    // Um modo desconhecido vira relógio: na próxima troca a config é mandada inteira.
    config.set_display_mode(DisplayMode::from_byte(r[7]).unwrap_or(DisplayMode::Clock));
    config.set_frame_counts(r[8], r[9]);
    // Um atraso fora do limite fica em zero e também é corrigido na próxima troca.
    let _ = config.set_frame_delay_ms(u16::from_le_bytes([r[10], r[11]]));
    Ok(ProjectInfo {
        version: r[4],
        wireless: r[6] == 1,
        can_upload: r[5] & FEATURE_UPLOAD != 0,
        can_light: r[5] & FEATURE_LIGHTS != 0,
        can_play: r[5] & FEATURE_VIDEO != 0,
        can_side: r[5] & FEATURE_SIDE != 0,
        can_read_flash: r[5] & FEATURE_READ_FLASH != 0,
        can_read_images: r[5] & FEATURE_READ_IMAGES != 0,
        can_system: r[5] & FEATURE_SIDE != 0 && r[5] & FEATURE_UPLOAD != 0,
        features2: crate::project_store::Features2(if r[4] >= 8 { r[12] } else { 0 }),
        config,
    })
}

/// Mostra o que `config` descreve (modo, contagens e atraso).
pub fn show(port: &mut impl ViaPort, config: &Config) -> Result<()> {
    let mode = config
        .display_mode()
        .ok_or_else(|| Error::InvalidValue("modo de tela desconhecido".into()))?;
    let [lo, hi] = config.frame_delay_ms().to_le_bytes();
    let (a, b) = (config.slot0_frames(), config.slot1_frames());
    let r = request(port, &[COMMAND, SHOW, mode.as_byte(), a, b, lo, hi])?;
    if r[2] != 0 {
        return Err(Error::InvalidValue(format!(
            "o teclado recusou a tela (modo {}, quadros {a}/{b})",
            mode.as_byte()
        )));
    }
    Ok(())
}

/// Manda um pedido e espera a resposta dele, sem repetir.
fn request(port: &mut impl ViaPort, args: &[u8]) -> Result<[u8; VIA_PACKET]> {
    let mut packet = [0u8; VIA_PACKET];
    packet[..args.len()].copy_from_slice(args);
    exchange(port, &packet, 2)
}

/// Manda um pacote e espera a resposta com os mesmos `key` primeiros bytes.
pub(crate) fn exchange(
    port: &mut impl ViaPort,
    packet: &[u8; VIA_PACKET],
    key: usize,
) -> Result<[u8; VIA_PACKET]> {
    trace!(target: "gmk87::usb", "VIA OUT {}", hex(packet));
    port.write(packet)?;
    let deadline = Instant::now() + TIMEOUT;
    let mut other = false;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let reply = if left.is_zero() {
            None
        } else {
            port.read(left)?
        };
        let Some(reply) = reply else {
            return Err(if other {
                Error::NotProjectFirmware
            } else {
                Error::Timeout {
                    command: COMMAND,
                    pos: 0,
                    timeout: TIMEOUT,
                }
            });
        };
        trace!(target: "gmk87::usb", "VIA IN  {}", hex(&reply));
        match <[u8; VIA_PACKET]>::try_from(reply.as_slice()) {
            Ok(r) if r[..key] == packet[..key] => return Ok(r),
            // "Comando não tratado" do firmware original, ou resposta a outro programa.
            _ => {
                warn!("resposta VIA de outro pedido: {}", hex(&reply));
                // Atrasada, mas deste firmware: continua esperando a certa.
                other |= reply.first() != Some(&COMMAND);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        replies: Vec<Vec<u8>>,
        sent: Vec<[u8; VIA_PACKET]>,
    }

    impl Fake {
        fn new(replies: &[&[u8]]) -> Self {
            let full = |r: &&[u8]| {
                let mut v = r.to_vec();
                v.resize(VIA_PACKET, 0);
                v
            };
            Self {
                replies: replies.iter().rev().map(full).collect(),
                sent: Vec::new(),
            }
        }
    }

    impl ViaPort for Fake {
        fn write(&mut self, p: &[u8; VIA_PACKET]) -> Result<()> {
            self.sent.push(*p);
            Ok(())
        }
        fn read(&mut self, _: Duration) -> Result<Option<Vec<u8>>> {
            Ok(self.replies.pop())
        }
    }

    /// Resposta real do teclado pelo receptor 2.4G (2026-12-16).
    const REAL: [u8; 12] = [4, 0, 0x4B, 0x53, 2, 7, 1, 2, 8, 9, 0x64, 0];

    #[test]
    fn reads_the_real_reply() {
        let info = identify(&mut Fake::new(&[&REAL])).unwrap();
        assert_eq!((info.version, info.wireless), (2, true));
        assert_eq!(info.config.display_mode(), Some(DisplayMode::Slot1));
        assert_eq!(
            (info.config.slot0_frames(), info.config.slot1_frames()),
            (8, 9)
        );
        assert_eq!(info.config.frame_delay_ms(), 100);
    }

    #[test]
    fn other_firmware_and_silence_are_different() {
        let unhandled: &[u8] = &[1, 0, 9];
        assert!(matches!(
            identify(&mut Fake::new(&[unhandled])),
            Err(Error::NotProjectFirmware)
        ));
        // Um firmware que só devolve o pacote também não é o nosso.
        assert!(matches!(
            identify(&mut Fake::new(&[&[4, 0]])),
            Err(Error::NotProjectFirmware)
        ));
        assert!(matches!(
            identify(&mut Fake::new(&[])),
            Err(Error::Timeout { .. })
        ));
        // Uma resposta atrasada de outro programa não atrapalha.
        assert!(identify(&mut Fake::new(&[unhandled, &REAL])).is_ok());
    }

    #[test]
    fn show_sends_the_exact_packet() {
        let config = identify(&mut Fake::new(&[&REAL])).unwrap().config;
        let mut fake = Fake::new(&[&[4, 1, 0]]);
        show(&mut fake, &config).unwrap();
        assert_eq!(fake.sent.len(), 1);
        assert_eq!(fake.sent[0][..8], [4, 1, 2, 8, 9, 0x64, 0, 0]);
        assert!(matches!(
            show(&mut Fake::new(&[&[4, 1, 1]]), &config),
            Err(Error::InvalidValue(_))
        ));
    }
}
