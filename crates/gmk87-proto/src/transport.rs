use std::time::Duration;

use crate::error::Result;
use crate::packet::Packet;

/// Raw channel to the keyboard: writes 64-byte packets and reads input reports.
///
/// Implementations: [`crate::HidTransport`] (real keyboard), [`crate::mock::SimulatedKeyboard`]
/// and [`crate::mock::ScriptedTransport`] (tests).
pub trait Transport {
    /// Sends a packet.
    fn write(&mut self, packet: &Packet) -> Result<()>;

    /// Waits up to `timeout` for an input report. `Ok(None)` = nothing arrived in time.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>>;

    /// Firmware revision (USB bcdDevice), if known.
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
