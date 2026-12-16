//! Envio de quadros ao firmware do projeto, pelo cabo ou pelo 2.4G (`firmware/README.md`).
//!
//! Só os quadros pedidos são regravados; os outros ficam como estão. Cada um é montado na RAM do
//! teclado, conferido por CRC, gravado, lido de volta e conferido de novo.

use std::thread::sleep;
use std::time::{Duration, Instant};

use tracing::{debug, warn};

use crate::error::{Error, Result};
use crate::frame_codec::{encode, EncodedFrame, FRAME_BYTES};
use crate::project::{exchange, COMMAND};
use crate::via::{ViaPort, VIA_PACKET};
use crate::MAX_TOTAL_FRAMES;

const START: u8 = 0x10;
const PIXELS: u8 = 0x11;
const CHECKSUM: u8 = 0x12;
const ERASE: u8 = 0x13;
const READY: u8 = 0x14;
const WRITE: u8 = 0x15;
const READ_BACK: u8 = 0x16;
const FINISH: u8 = 0x17;
const PIXELS_PALETTE: u8 = 0x18;
const PALETTE: u8 = 0x19;

const BLOCKS: u8 = 16;
const COLORS_PER_PACKET: usize = 14;
/// Tentativas de um mesmo pedido sem resposta. Todos podem ser repetidos sem efeito colateral.
const ATTEMPTS: u32 = 8;
/// Apagar um quadro leva ~0,35 s; a folha de dados admite bem mais.
const BUSY_LIMIT: Duration = Duration::from_secs(5);

/// Um quadro a gravar.
pub struct FrameWrite<'a> {
    /// Posição entre os 90 do teclado.
    pub index: u8,
    /// Pixels RGB565 (o começo de [`crate::image::encode_frame`]).
    pub pixels: &'a [u8],
}

/// Regrava os quadros, na ordem dada (a melhor é a da animação: cada um é comprimido em relação ao
/// anterior). `progress` recebe quantos quadros terminaram, com fração.
pub fn upload_frames(
    port: &mut impl ViaPort,
    frames: &[FrameWrite],
    mut progress: impl FnMut(f32),
) -> Result<()> {
    for f in frames {
        if usize::from(f.index) >= MAX_TOTAL_FRAMES || f.pixels.len() != FRAME_BYTES {
            return Err(Error::InvalidValue(format!("quadro {} inválido", f.index)));
        }
    }
    command(port, START, 0, 0)?;
    let mut previous: Option<&[u8]> = None;
    let result = frames.iter().enumerate().try_for_each(|(i, frame)| {
        let mut step = |part: f32| progress(i as f32 + part);
        let mut done = write_frame(port, frame, previous, &mut step);
        if let Err(Error::Checksum(_)) = done {
            // O quadro anterior na RAM pode não ser o que se pensava (uma tecla Fn de tela o apaga).
            warn!(index = frame.index, "quadro não conferiu; de novo, inteiro");
            done = write_frame(port, frame, None, &mut step);
        }
        previous = Some(frame.pixels);
        done
    });
    // Mesmo com erro, devolve a animação (sem isto ela volta sozinha em 10 s).
    let finished = command(port, FINISH, 0, 0);
    result.and(finished.map(|_| ()))
}

fn write_frame(
    port: &mut impl ViaPort,
    frame: &FrameWrite,
    previous: Option<&[u8]>,
    step: &mut impl FnMut(f32),
) -> Result<()> {
    let started = Instant::now();
    let index = frame.index;
    // Apaga enquanto os pixels viajam.
    when_ready(port, ERASE, index, 0)?;
    let encoded = encode(frame.pixels, previous);
    send_pixels(port, &encoded, |p| step(p * 0.6))?;
    let expected = checksum(frame.pixels);
    check(port, index, expected, "na chegada")?;
    for block in 0..BLOCKS {
        when_ready(port, WRITE, index, block)?;
        step(0.6 + 0.35 * f32::from(block + 1) / f32::from(BLOCKS));
    }
    when_ready(port, READ_BACK, index, 0)?;
    check(port, index, expected, "depois de gravado")?;
    step(1.0);
    debug!(
        index,
        packets = encoded.packets(),
        ms = started.elapsed().as_millis() as u64,
        "quadro gravado"
    );
    Ok(())
}

fn send_pixels(
    port: &mut impl ViaPort,
    encoded: &EncodedFrame,
    mut step: impl FnMut(f32),
) -> Result<()> {
    let mut packet = [0u8; VIA_PACKET];
    packet[0] = COMMAND;
    for (i, colors) in encoded
        .palette
        .iter()
        .flat_map(|p| p.chunks(COLORS_PER_PACKET))
        .enumerate()
    {
        packet[1] = PALETTE;
        packet[2] = (i * COLORS_PER_PACKET) as u8;
        packet[3] = colors.len() as u8;
        for (to, color) in packet[4..].as_chunks_mut::<2>().0.iter_mut().zip(colors) {
            to.copy_from_slice(color);
        }
        accepted(send(port, &packet)?)?;
    }
    packet[1] = if encoded.palette.is_some() {
        PIXELS_PALETTE
    } else {
        PIXELS
    };
    for (i, (start, ops)) in encoded.chunks.iter().enumerate() {
        packet[2..4].copy_from_slice(&start.to_le_bytes());
        packet[4..].copy_from_slice(ops);
        accepted(send(port, &packet)?)?;
        step((i + 1) as f32 / encoded.chunks.len() as f32);
    }
    Ok(())
}

fn check(port: &mut impl ViaPort, index: u8, expected: u32, when: &str) -> Result<()> {
    let r = when_ready(port, CHECKSUM, 0, 0)?;
    let got = u32::from_le_bytes([r[5], r[6], r[7], r[8]]);
    if got != expected {
        return Err(Error::Checksum(format!("quadro {index}, {when}")));
    }
    Ok(())
}

/// CRC32 sem a inversão final, como o firmware calcula.
pub fn checksum(data: &[u8]) -> u32 {
    data.iter().fold(u32::MAX, |c, &b| {
        (0..8).fold(c ^ u32::from(b), |c, _| {
            c >> 1 ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    })
}

fn command(port: &mut impl ViaPort, sub: u8, a: u8, b: u8) -> Result<[u8; VIA_PACKET]> {
    let mut p = [0u8; VIA_PACKET];
    p[..4].copy_from_slice(&[COMMAND, sub, a, b]);
    accepted(send(port, &p)?)
}

/// Faz o pedido, esperando enquanto a memória de imagens estiver ocupada.
fn when_ready(port: &mut impl ViaPort, sub: u8, a: u8, b: u8) -> Result<[u8; VIA_PACKET]> {
    let started = Instant::now();
    let mut p = [0u8; VIA_PACKET];
    loop {
        p[..4].copy_from_slice(&[COMMAND, READY, 0, 0]);
        if send(port, &p)?[4] == 0 {
            p[..4].copy_from_slice(&[COMMAND, sub, a, b]);
            let r = send(port, &p)?;
            if r[4] != 2 {
                return accepted(r);
            }
        }
        if started.elapsed() > BUSY_LIMIT {
            return Err(Error::InvalidValue(
                "a memória de imagens do teclado não ficou pronta".into(),
            ));
        }
        sleep(Duration::from_millis(5));
    }
}

fn accepted(r: [u8; VIA_PACKET]) -> Result<[u8; VIA_PACKET]> {
    match r[4] {
        0 => Ok(r),
        s => Err(Error::InvalidValue(format!(
            "o teclado recusou o pedido 0x{:02x} do envio ({s})",
            r[1]
        ))),
    }
}

/// Manda e espera a resposta do mesmo pedido (4 primeiros bytes), repetindo se ela não vier.
fn send(port: &mut impl ViaPort, packet: &[u8; VIA_PACKET]) -> Result<[u8; VIA_PACKET]> {
    let mut attempt = 1;
    loop {
        match exchange(port, packet, 4) {
            Err(Error::Timeout { .. }) if attempt < ATTEMPTS => {
                attempt += 1;
                debug!(attempt, sub = packet[1], "sem resposta; repetindo");
            }
            other => return other,
        }
    }
}
