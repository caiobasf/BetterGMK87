//! Mede se o teclado responde ao VIA pelo receptor 2.4G e em quanto tempo. **Só leitura**: os únicos
//! comandos são `0x01` (versão do protocolo VIA) e `0x12` (ler teclas). Para na primeira falta de
//! resposta, sem repetir.
//!
//! Sem argumento, só mostra as interfaces. `--enviar` mede o tempo; `--teclas` lê as 4 camadas e
//! as imprime em hex, uma por linha (no mesmo formato do `gmk87 backup`).

use std::time::{Duration, Instant};

const VID: u16 = 0x320F;
const PID_RECEPTOR: u16 = 0x5088;
const USAGE_PAGE_VIA: u16 = 0xFF60;
const GET_PROTOCOL_VERSION: u8 = 0x01;
const GET_KEYMAP_BUFFER: u8 = 0x12;
const CAMADAS: usize = 4;
const BYTES_CAMADA: usize = 240;
/// Divide `BYTES_CAMADA`: nenhuma leitura atravessa duas camadas.
const TRECHO: usize = 24;
const MEDIDAS: usize = 50;

/// Envia um comando e espera a resposta que repete o comando e os `args`.
fn pede(
    dev: &hidapi::HidDevice,
    comando: u8,
    args: &[u8],
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    // Byte 0 = report ID (a interface não usa, então 0), depois os 32 bytes do VIA.
    let mut pacote = [0u8; 33];
    pacote[1] = comando;
    pacote[2..2 + args.len()].copy_from_slice(args);
    dev.write(&pacote)?;
    let mut r = [0u8; 64];
    let n = dev.read_timeout(&mut r, 1000)?;
    if n == 0 {
        return Err("sem resposta em 1 s; não repetir".into());
    }
    if n < 32 || r[0] != comando || r[1..1 + args.len()] != *args {
        return Err(format!("resposta inesperada: {:02x?}", &r[..n]).into());
    }
    Ok(r[..32].to_vec())
}

fn consulta(dev: &hidapi::HidDevice) -> Result<(u16, Duration), Box<dyn std::error::Error>> {
    let inicio = Instant::now();
    let r = pede(dev, GET_PROTOCOL_VERSION, &[])?;
    Ok((u16::from_be_bytes([r[1], r[2]]), inicio.elapsed()))
}

fn le_teclas(dev: &hidapi::HidDevice) -> Result<(), Box<dyn std::error::Error>> {
    let inicio = Instant::now();
    let mut teclas = Vec::with_capacity(CAMADAS * BYTES_CAMADA);
    while teclas.len() < CAMADAS * BYTES_CAMADA {
        let [alto, baixo] = (teclas.len() as u16).to_be_bytes();
        let r = pede(dev, GET_KEYMAP_BUFFER, &[alto, baixo, TRECHO as u8])?;
        teclas.extend_from_slice(&r[4..4 + TRECHO]);
    }
    eprintln!("{} bytes em {:?}", teclas.len(), inicio.elapsed());
    for camada in teclas.chunks(BYTES_CAMADA) {
        let hex: String = camada.iter().map(|b| format!("{b:02x}")).collect();
        println!("camada {hex}");
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let api = hidapi::HidApi::new()?;
    for d in api.device_list().filter(|d| d.vendor_id() == VID) {
        println!(
            "{:04x} · interface {} · usage page {:04x}",
            d.product_id(),
            d.interface_number(),
            d.usage_page()
        );
    }
    let info = api
        .device_list()
        .find(|d| {
            d.vendor_id() == VID
                && d.product_id() == PID_RECEPTOR
                && d.usage_page() == USAGE_PAGE_VIA
        })
        .ok_or("interface VIA (FF60) do receptor não encontrada")?;
    println!("interface VIA do receptor encontrada");
    let modo = std::env::args().nth(1);
    if !matches!(modo.as_deref(), Some("--enviar" | "--teclas")) {
        println!("nada enviado (use --enviar ou --teclas)");
        return Ok(());
    }

    let dev = info.open_device(&api)?;
    if modo.as_deref() == Some("--teclas") {
        return le_teclas(&dev);
    }
    let (versao, primeiro) = consulta(&dev)?;
    println!("protocolo VIA {versao} · primeira resposta em {primeiro:?}");
    let mut tempos = Vec::with_capacity(MEDIDAS);
    for _ in 0..MEDIDAS {
        tempos.push(consulta(&dev)?.1);
    }
    tempos.sort();
    println!(
        "{MEDIDAS} consultas: mínimo {:?} · mediana {:?} · máximo {:?}",
        tempos[0],
        tempos[MEDIDAS / 2],
        tempos[MEDIDAS - 1]
    );
    Ok(())
}
