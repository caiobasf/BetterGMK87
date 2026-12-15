use std::time::Duration;

use crate::error::Result;
use crate::packet::Packet;

/// Canal bruto com o teclado: escreve pacotes de 64 bytes e lê relatórios de entrada.
///
/// Implementações: [`crate::HidTransport`] (teclado real), [`crate::mock::SimulatedKeyboard`] e
/// [`crate::mock::ScriptedTransport`] (testes).
pub trait Transport {
    /// Envia um pacote.
    fn write(&mut self, packet: &Packet) -> Result<()>;

    /// Espera um relatório de entrada por até `timeout`. `Ok(None)` = nada chegou a tempo.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>>;

    /// Revisão do firmware (bcdDevice do USB), se for conhecida.
    fn firmware_revision(&self) -> Option<u16> {
        None
    }
}

impl<T: Transport + ?Sized> Transport for &mut T {
    fn write(&mut self, packet: &Packet) -> Result<()> {
        (**self).write(packet)
    }

    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>> {
        (**self).read(timeout)
    }

    fn firmware_revision(&self) -> Option<u16> {
        (**self).firmware_revision()
    }
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn write(&mut self, packet: &Packet) -> Result<()> {
        (**self).write(packet)
    }

    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>> {
        (**self).read(timeout)
    }

    fn firmware_revision(&self) -> Option<u16> {
        (**self).firmware_revision()
    }
}
