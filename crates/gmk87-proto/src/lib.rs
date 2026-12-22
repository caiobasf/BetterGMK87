//! USB HID protocol for the Zuoya GMK87 keyboard screen, with no GUI. All keyboard traffic goes
//! through [`Transport`]. Sends only sequences captured from the official app; never resends
//! without an ACK.

pub mod chip;
pub mod config;
pub mod data_dir;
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

pub const DISPLAY_WIDTH: usize = 240;
pub const DISPLAY_HEIGHT: usize = 135;
/// Across both slots combined.
pub const MAX_TOTAL_FRAMES: usize = 90;
/// Smallest delay the keyboard accepts.
pub const MIN_FRAME_DELAY_MS: u16 = 60;
pub const DEFAULT_FRAME_DELAY_MS: u16 = 100;
