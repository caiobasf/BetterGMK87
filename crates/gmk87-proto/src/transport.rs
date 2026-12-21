use std::time::Duration;

use crate::error::Result;
use crate::packet::Packet;

/// Raw channel to the keyboard: 64-byte packets out, input reports in.
pub trait Transport {
    fn write(&mut self, packet: &Packet) -> Result<()>;

    /// `Ok(None)` = nothing arrived within `timeout`.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>>;

    /// USB bcdDevice, if known.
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
