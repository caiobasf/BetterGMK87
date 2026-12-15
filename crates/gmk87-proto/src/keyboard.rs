//! Sequências de comandos de alto nível (PROTOCOLO.md §4.1).

use std::thread;
use std::time::{Duration, Instant};

use chrono::NaiveDateTime;
use tracing::{debug, trace, warn};

use crate::config::{Config, DeviceInfo, DisplayMode, CONFIG_LEN, INFO_LEN};
use crate::device::MAX_WRITABLE_REVISION;
use crate::error::{Error, Result};
use crate::packet::{build_packet, hex, Command, Response};
use crate::transport::Transport;

/// Timeout de ACK para a maioria dos comandos (medido: 1,5–5 ms).
pub const DEFAULT_ACK_TIMEOUT: Duration = Duration::from_millis(150);
/// `0x02` pode gravar na flash.
pub const COMMIT_ACK_TIMEOUT: Duration = Duration::from_millis(1_000);
/// `0x23` apaga a área de imagens antes de responder; o tempo cresce com o número de quadros
/// (capturas: 260–320 ms para 2 quadros). Ver [`begin_upload_timeout`].
pub const BEGIN_UPLOAD_ACK_TIMEOUT: Duration = Duration::from_millis(3_000);
/// Margem por quadro no timeout de `0x23`.
pub const BEGIN_UPLOAD_PER_FRAME: Duration = Duration::from_millis(1_000);
/// Pausa antes de cada `0x02`, como o app oficial (~20 ms nas capturas).
pub const COMMIT_DELAY: Duration = Duration::from_millis(20);

/// Timeout de ACK por comando.
pub fn ack_timeout(command: Command) -> Duration {
    match command {
        Command::Commit => COMMIT_ACK_TIMEOUT,
        Command::BeginUpload => BEGIN_UPLOAD_ACK_TIMEOUT,
        _ => DEFAULT_ACK_TIMEOUT,
    }
}

/// Timeout de `0x23` para um envio de `frames` quadros: 3 s + 1 s por quadro.
pub fn begin_upload_timeout(frames: usize) -> Duration {
    BEGIN_UPLOAD_ACK_TIMEOUT + BEGIN_UPLOAD_PER_FRAME * frames as u32
}

/// O que se lê do teclado ao conectar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceState {
    pub info: DeviceInfo,
    pub config: Config,
}

/// Teclado conectado por um [`Transport`].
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

    /// Troca a pausa antes de `0x02` (os testes usam zero).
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

    /// Envia um comando e espera o ACK. Respostas que não são deste pacote são descartadas.
    /// Sem ACK no prazo → [`Error::Timeout`]; o comando **não** é reenviado.
    pub fn send(&mut self, command: Command, pos: u32, data: &[u8]) -> Result<[u8; 4]> {
        self.send_with_timeout(command, pos, data, ack_timeout(command))
    }

    /// Como [`Self::send`], com timeout escolhido por quem chama.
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

    /// Lê o bloco de informações e a config, na sequência do app oficial:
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

        // A primeira leitura (1 byte) é descartada, como no app oficial.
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

    /// Atalho para [`Self::read_state`] quando só a config interessa.
    pub fn read_config(&mut self) -> Result<Config> {
        Ok(self.read_state()?.config)
    }

    /// Grava a config: `01`, `06`, `02`. Use só com uma config obtida por leitura.
    pub fn write_config(&mut self, config: &Config) -> Result<()> {
        self.check_writable()?;
        debug!(?config, "gravando config");
        self.send(Command::Init, 0, &[])?;
        self.send(Command::WriteConfig, 0, config.as_bytes())?;
        self.send(Command::Commit, 0, &[])?;
        Ok(())
    }

    /// Recusa gravar em firmware mais novo que os conhecidos.
    pub(crate) fn check_writable(&self) -> Result<()> {
        match self.transport.firmware_revision() {
            Some(r) if r > MAX_WRITABLE_REVISION => Err(Error::UnsupportedFirmware(r)),
            _ => Ok(()),
        }
    }

    /// Lê → modifica → grava. Devolve a config gravada.
    pub fn update_config(
        &mut self,
        modify: impl FnOnce(&mut Config) -> Result<()>,
    ) -> Result<Config> {
        let mut config = self.read_config()?;
        modify(&mut config)?;
        self.write_config(&config)?;
        Ok(config)
    }

    /// Acerta o relógio do teclado.
    pub fn sync_time(&mut self, now: NaiveDateTime) -> Result<Config> {
        self.update_config(|c| {
            c.set_datetime(&now);
            Ok(())
        })
    }

    /// Troca o que a tela mostra. Também acerta a hora, como o app oficial faz em toda gravação.
    pub fn set_display_mode(&mut self, mode: DisplayMode, now: NaiveDateTime) -> Result<Config> {
        self.update_config(|c| {
            c.set_display_mode(mode);
            c.set_datetime(&now);
            Ok(())
        })
    }
}
