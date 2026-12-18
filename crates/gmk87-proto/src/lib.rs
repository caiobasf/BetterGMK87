//! Protocolo USB HID da tela do teclado Zuoya GMK87.
//!
//! Referência completa: `docs/PROTOCOLO.md`. Esta biblioteca não tem GUI; toda a conversa com o
//! teclado passa pela trait [`Transport`], o que permite testar sequências sem o aparelho
//! (ver [`mock`]).
//!
//! Regras que a API garante:
//! - só envia as sequências capturadas do app oficial;
//! - toda escrita de config é ler → modificar → gravar;
//! - comando sem ACK vira erro, sem reenvio automático.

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

/// Largura da tela em pixels.
pub const DISPLAY_WIDTH: usize = 240;
/// Altura da tela em pixels.
pub const DISPLAY_HEIGHT: usize = 135;
/// Máximo de quadros somando os dois slots.
///
/// A memória de imagens tem 8 MB e os quadros começam em 0x260000: cabem 90 de 64 KB
/// (`docs/PESQUISA_HARDWARE.md`). O teclado do projeto veio com 89 + 1 gravados.
pub const MAX_TOTAL_FRAMES: usize = 90;
/// Menor delay entre quadros aceito pelo teclado.
pub const MIN_FRAME_DELAY_MS: u16 = 60;
/// Delay padrão entre quadros.
pub const DEFAULT_FRAME_DELAY_MS: u16 = 100;
