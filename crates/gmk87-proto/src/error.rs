use std::time::Duration;

/// Library errors. The messages can be shown to the user.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "GMK87 keyboard not found (VID 0x320F, PID 0x5055, interface 0xFF1C). \
         Connect the keyboard with the USB cable."
    )]
    NotFound,

    #[error("HID error: {0}")]
    Hid(String),

    #[error("the keyboard did not answer command 0x{command:02x} (position 0x{pos:06x}) within {} ms", timeout.as_millis())]
    Timeout {
        command: u8,
        pos: u32,
        timeout: Duration,
    },

    #[error("data too large for one packet: {0} bytes (maximum 56)")]
    PayloadTooLarge(usize),

    #[error("position out of the 24-bit range: 0x{0:x}")]
    PositionOutOfRange(u32),

    #[error("invalid value: {0}")]
    InvalidValue(String),

    #[error("packet outside the expected script: {0}")]
    UnexpectedPacket(String),

    #[error(
        "firmware V{0:04x} is newer than the known ones: the app only reads this keyboard, because \
         writing could corrupt its configuration"
    )]
    UnsupportedFirmware(u16),

    #[error("this keyboard is not running the project firmware")]
    NotProjectFirmware,

    #[error("the keyboard received the image with an error ({0})")]
    Checksum(String),

    #[error("image error: {0}")]
    Image(String),

    #[error("too many frames: {total} in total (maximum {max} across both slots)")]
    TooManyFrames { total: usize, max: usize },

    #[error("the image has no frames")]
    NoFrames,
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<hidapi::HidError> for Error {
    fn from(e: hidapi::HidError) -> Self {
        Error::Hid(e.to_string())
    }
}

impl From<image::ImageError> for Error {
    fn from(e: image::ImageError) -> Self {
        Error::Image(e.to_string())
    }
}
