//! `gmk87` — CLI for testing the GMK87 screen.

mod backup_cmd;
mod logging;
mod upload_cmd;

use std::time::Instant;

use anyhow::{Context, Result};
use chrono::Local;
use clap::{Parser, Subcommand};
use gmk87_proto::config::offset;
use gmk87_proto::mock::SimulatedKeyboard;
use gmk87_proto::{
    list_interfaces, open_keyboard, Config, DeviceState, DisplayMode, Keyboard, ListFilter,
    Transport,
};

#[derive(Parser)]
#[command(
    name = "gmk87",
    version,
    about = "Controla a tela do teclado Zuoya GMK87 (cabo USB)"
)]
struct Cli {
    /// Mostra o log detalhado no terminal (pacotes em hex com -vv).
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    verbose: u8,

    /// Usa um teclado simulado em vez do aparelho.
    #[arg(long, global = true)]
    sim: bool,

    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Lista as interfaces HID do fabricante (VID 0x320F) sem abrir nenhuma.
    List {
        /// Lista todos os aparelhos HID do sistema.
        #[arg(long)]
        all: bool,
    },
    /// Lê e mostra o estado do teclado (só leitura).
    Info,
    /// Acerta o relógio do teclado com a hora do PC.
    Time,
    /// Escolhe o que a tela mostra: 0/clock, 1/slot0 ou 2/slot1.
    Show {
        #[arg(value_parser = parse_mode)]
        mode: DisplayMode,
    },
    /// Salva config, teclas e macros numa pasta nova (só leitura; imagens não podem ser lidas).
    Backup { pasta: std::path::PathBuf },
    /// Envia imagens/GIFs para os dois slots (apaga o que estava lá).
    Upload(upload_cmd::UploadArgs),
}

fn parse_mode(s: &str) -> std::result::Result<DisplayMode, String> {
    s.parse().map_err(|e: gmk87_proto::Error| e.to_string())
}

fn main() {
    let cli = Cli::parse();
    let _log_guard = logging::init(cli.verbose);

    if let Err(e) = run(cli) {
        tracing::error!(target: "gmk87::exit", "{e:#}");
        eprintln!("erro: {e:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Cmd::List { all } => list(all),
        Cmd::Backup { pasta } => {
            if cli.sim {
                anyhow::bail!("o teclado simulado não tem teclas para salvar");
            }
            backup_cmd::run(&pasta)
        }
        Cmd::Upload(args) => {
            // Convert and validate the images before opening the keyboard.
            let Some(prepared) = upload_cmd::prepare(&args)? else {
                return Ok(());
            };
            if cli.sim {
                println!("(teclado simulado)");
                let mut kb = Keyboard::new(SimulatedKeyboard::default());
                upload_cmd::execute(&mut kb, &prepared)
            } else {
                upload_cmd::confirm(&args)?;
                let transport = open_keyboard()?;
                tracing::info!(interface = ?transport.interface(), "conectado");
                upload_cmd::execute(&mut Keyboard::new(transport), &prepared)
            }
        }
        cmd => {
            if cli.sim {
                println!("(teclado simulado)");
                execute(cmd, Keyboard::new(SimulatedKeyboard::default()))
            } else {
                let transport = open_keyboard()?;
                tracing::info!(interface = ?transport.interface(), "conectado");
                execute(cmd, Keyboard::new(transport))
            }
        }
    }
}

fn execute<T: Transport>(cmd: Cmd, mut kb: Keyboard<T>) -> Result<()> {
    match cmd {
        Cmd::List { .. } | Cmd::Upload(_) | Cmd::Backup { .. } => unreachable!("tratado em run()"),
        Cmd::Info => {
            let state = kb.read_state().context("falha ao ler o teclado")?;
            print_state(&state);
        }
        Cmd::Time => {
            let now = Local::now().naive_local();
            let started = Instant::now();
            let config = kb.sync_time(now).context("falha ao acertar a hora")?;
            println!(
                "Hora acertada: {} ({} ms)",
                config.datetime_display(),
                started.elapsed().as_millis()
            );
        }
        Cmd::Show { mode } => {
            let now = Local::now().naive_local();
            let started = Instant::now();
            kb.set_display_mode(mode, now)
                .with_context(|| format!("falha ao trocar a tela para {mode}"))?;
            let ms = started.elapsed().as_millis();
            tracing::info!(%mode, ms, "modo trocado");
            println!("Tela: {mode} ({ms} ms)");
        }
    }
    Ok(())
}

fn list(all: bool) -> Result<()> {
    let filter = if all {
        ListFilter::All
    } else {
        ListFilter::Vendor
    };
    let interfaces = list_interfaces(filter)?;

    if interfaces.is_empty() {
        println!("Nenhum aparelho com VID 0x320F encontrado.");
        println!(
            "Conecte o teclado pelo cabo USB (Bluetooth não expõe a interface de configuração)."
        );
        return Ok(());
    }

    println!("VID:PID    IF  USAGE      PRODUTO");
    for i in &interfaces {
        let mark = if i.is_config_interface() {
            "  <- configuração (cabo)"
        } else if i.is_receiver() && i.has_config_usage_page() {
            "  <- receptor 2.4G (a tela só responde pelo cabo)"
        } else if i.has_config_usage_page() {
            "  <- usage page de configuração, PID diferente"
        } else {
            ""
        };
        println!(
            "{:04x}:{:04x}  {:>2}  {:04x}:{:04x}  {}{}",
            i.vendor_id,
            i.product_id,
            i.interface_number,
            i.usage_page,
            i.usage,
            i.product.as_deref().unwrap_or("-"),
            mark
        );
        tracing::debug!(path = %i.path, "interface");
    }

    if !interfaces.iter().any(|i| i.is_config_interface()) {
        println!();
        println!("A interface de configuração (usage page 0xFF1C, PID 0x5055) não apareceu.");
    }
    Ok(())
}

fn print_state(state: &DeviceState) {
    let c: &Config = &state.config;
    let info = &state.info;
    let mode = c.display_mode().map_or_else(
        || format!("desconhecido ({})", c.byte(offset::DISPLAY_MODE)),
        |m| m.to_string(),
    );

    println!(
        "Aparelho   {:04x}:{:04x}",
        info.vendor_id(),
        info.product_id()
    );
    println!("Tela       {mode}");
    println!(
        "Quadros    slot 0: {}  slot 1: {}",
        c.slot0_frames(),
        c.slot1_frames()
    );
    println!("Delay      {} ms", c.frame_delay_ms());
    println!("Relógio    {}", c.datetime_display());
    println!(
        "Underglow  efeito {} brilho {} velocidade {}",
        c.byte(offset::UNDERGLOW_EFFECT),
        c.byte(offset::UNDERGLOW_BRIGHTNESS),
        c.byte(offset::UNDERGLOW_SPEED)
    );
    println!("Config     {}", hex(c.as_bytes()));
    println!("Info       {}", hex(info.as_bytes()));
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .chunks(16)
        .map(gmk87_proto::packet::hex)
        .collect::<Vec<_>>()
        .join("\n           ")
}
