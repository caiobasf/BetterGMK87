//! USB HID protocol for the Zuoya GMK87 keyboard screen.
//!
//! Full reference: `docs/PROTOCOLO.md`. This library has no GUI; all communication with the
//! keyboard goes through the [`Transport`] trait, which makes it possible to test sequences
//! without the device (see [`mock`]).
//!
//! Rules the API guarantees:
//! - it only sends sequences captured from the official app;
//! - every config write is read → modify → write;
//! - a command without an ACK becomes an error, with no automatic resend.

pub mod chip;
pub mod config;
pub mod device;
pub mod error;
pub mod firmware_update;
pub mod frame_codec;
pub mod image;
pub mod keyboard;
pub mod lighting;
pub mod mock;
pub mod packet;
pub mod project;
pub mod project_store;
pub mod project_upload;
pub mod system_image;
pub mod transport;
pub mod upload;
pub mod via;
pub mod video;

pub use config::{Config, DeviceInfo, DisplayMode, Window, CONFIG_LEN, INFO_LEN};
pub use device::{
    list_interfaces, open_keyboard, open_keyboard_on, open_project, open_project_on, open_via,
    summarize, DeviceId, DeviceSummary, HidInterface, HidTransport, HidVia, ListFilter,
    CONFIG_INTERFACE, CONFIG_USAGE_PAGE, MAX_WRITABLE_REVISION, PRODUCT_ID, RECEIVER_PRODUCT_ID,
    VENDOR_ID,
};
pub use error::{Error, Result};
pub use image::{Animation, Fit, Framing, LoadOptions, Source};
pub use keyboard::{DeviceState, Keyboard};
pub use packet::{Command, Packet, Response};
pub use transport::Transport;
pub use upload::{Progress, UploadRequest};

/// Screen width in pixels.
pub const DISPLAY_WIDTH: usize = 240;
/// Screen height in pixels.
pub const DISPLAY_HEIGHT: usize = 135;
/// Maximum number of frames across both slots combined.
///
/// The image memory is 8 MB and frames start at 0x260000: 90 frames of 64 KB fit
/// (`docs/PESQUISA_HARDWARE.md`). The project keyboard shipped with 89 + 1 written.
pub const MAX_TOTAL_FRAMES: usize = 90;
/// Smallest delay between frames the keyboard accepts.
pub const MIN_FRAME_DELAY_MS: u16 = 60;
/// Default delay between frames.
pub const DEFAULT_FRAME_DELAY_MS: u16 = 100;
