//! `gmk87 backup`: saves whatever can be read from the keyboard.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{bail, Context, Result};
use chrono::Local;
use gmk87_proto::via::{read_backup, ViaBackup};
use gmk87_proto::{open_keyboard, open_via, DeviceState, Keyboard, Transport};

pub fn run(dir: &Path) -> Result<()> {
    let file = dir.join("teclado.json");
    if file.exists() {
        bail!("{} já existe; escolha outra pasta", file.display());
    }
    let transport = open_keyboard()?;
    let revision = transport.firmware_revision().unwrap_or(0);
    let state = Keyboard::new(transport)
        .read_state()
        .context("falha ao ler a configuração")?;
    let via = read_backup(&mut open_via()?).context("falha ao ler as teclas")?;

    std::fs::create_dir_all(dir)?;
    let when = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    std::fs::write(&file, to_json(&when, revision, &state, &via))?;
    println!(
        "Salvo em {}: config, {} camadas de teclas e {} bytes de macros (protocolo VIA {}).",
        file.display(),
        via.layers.len(),
        via.macros.len(),
        via.protocol
    );
    println!("As imagens não podem ser lidas do teclado: guarde os arquivos originais.");
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Only numbers and hexadecimal, so there is no text to escape.
fn to_json(when: &str, revision: u16, state: &DeviceState, via: &ViaBackup) -> String {
    let layers: Vec<_> = via
        .layers
        .iter()
        .map(|l| format!("    \"{}\"", hex(l)))
        .collect();
    format!(
        "{{\n  \"salvo_em\": \"{when}\",\n  \"firmware\": \"{revision:04x}\",\n  \
         \"config\": \"{}\",\n  \"info\": \"{}\",\n  \"via_protocolo\": {},\n  \
         \"camadas\": [\n{}\n  ],\n  \"macros_quantidade\": {},\n  \"macros\": \"{}\"\n}}\n",
        hex(state.config.as_bytes()),
        hex(state.info.as_bytes()),
        via.protocol,
        layers.join(",\n"),
        via.macro_count,
        hex(&via.macros)
    )
}
