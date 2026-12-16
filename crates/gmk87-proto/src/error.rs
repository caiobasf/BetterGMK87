use std::time::Duration;

/// Erros da biblioteca. As mensagens são mostradas ao usuário, por isso estão em português.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "teclado GMK87 não encontrado (VID 0x320F, PID 0x5055, interface 0xFF1C). \
         Conecte o teclado pelo cabo USB."
    )]
    NotFound,

    #[error("erro HID: {0}")]
    Hid(String),

    #[error("o teclado não respondeu ao comando 0x{command:02x} (posição 0x{pos:06x}) em {} ms", timeout.as_millis())]
    Timeout {
        command: u8,
        pos: u32,
        timeout: Duration,
    },

    #[error("dados grandes demais para um pacote: {0} bytes (máximo 56)")]
    PayloadTooLarge(usize),

    #[error("posição fora do limite de 24 bits: 0x{0:x}")]
    PositionOutOfRange(u32),

    #[error("valor inválido: {0}")]
    InvalidValue(String),

    #[error("pacote fora do roteiro esperado: {0}")]
    UnexpectedPacket(String),

    #[error(
        "firmware V{0:04x} mais novo que os conhecidos: o app só lê este teclado, porque gravar \
         poderia estragar a configuração dele"
    )]
    UnsupportedFirmware(u16),

    #[error("este teclado não está com o firmware do projeto")]
    NotProjectFirmware,

    #[error("imagem recebida com erro pelo teclado ({0})")]
    Checksum(String),

    #[error("erro na imagem: {0}")]
    Image(String),

    #[error("quadros demais: {total} no total (máximo {max} somando os dois slots)")]
    TooManyFrames { total: usize, max: usize },

    #[error("a imagem não tem nenhum quadro")]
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
