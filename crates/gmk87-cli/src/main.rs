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
    about = "Controls the screen of the Zuoya GMK87 keyboard (USB cable)"
)]
struct Cli {
    /// Shows the detailed log in the terminal (hex packets with -vv).
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    verbose: u8,

    /// Uses a simulated keyboard instead of the real device.
    #[arg(long, global = true)]
    sim: bool,

    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Lists the vendor's HID interfaces (VID 0x320F) without opening any.
    List {
        /// Lists all HID devices on the system.
        #[arg(long)]
        all: bool,
    },
    /// Reads and shows the keyboard state (read-only).
    Info,
    /// Sets the keyboard clock to the PC time.
    Time,
    /// Chooses what the screen shows: 0/clock, 1/slot0 or 2/slot1.
    Show {
        #[arg(value_parser = parse_mode)]
        mode: DisplayMode,
    },
    /// Saves config, keys and macros to a new folder (read-only; images cannot be read back).
    Backup { folder: std::path::PathBuf },
    /// Uploads images/GIFs to both slots (erases what was there).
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
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Cmd::List { all } => list(all),
        Cmd::Backup { folder } => {
            if cli.sim {
                anyhow::bail!("the simulated keyboard has no keys to save");
            }
            backup_cmd::run(&folder)
        }
        Cmd::Upload(args) => {
            // Convert and validate the images before opening the keyboard.
            let Some(prepared) = upload_cmd::prepare(&args)? else {
                return Ok(());
            };
            if cli.sim {
                println!("(simulated keyboard)");
                let mut kb = Keyboard::new(SimulatedKeyboard::default());
                upload_cmd::execute(&mut kb, &prepared)
            } else {
                upload_cmd::confirm(&args)?;
                let transport = open_keyboard()?;
                tracing::info!(interface = ?transport.interface(), "connected");
                upload_cmd::execute(&mut Keyboard::new(transport), &prepared)
            }
        }
        cmd => {
            if cli.sim {
                println!("(simulated keyboard)");
                execute(cmd, Keyboard::new(SimulatedKeyboard::default()))
            } else {
                let transport = open_keyboard()?;
                tracing::info!(interface = ?transport.interface(), "connected");
                execute(cmd, Keyboard::new(transport))
            }
        }
    }
}

fn execute<T: Transport>(cmd: Cmd, mut kb: Keyboard<T>) -> Result<()> {
    match cmd {
        Cmd::List { .. } | Cmd::Upload(_) | Cmd::Backup { .. } => unreachable!("handled in run()"),
        Cmd::Info => {
            let state = kb.read_state().context("failed to read the keyboard")?;
            print_state(&state);
        }
        Cmd::Time => {
            let now = Local::now().naive_local();
            let started = Instant::now();
            let config = kb.sync_time(now).context("failed to set the time")?;
            println!(
                "Time set: {} ({} ms)",
                config.datetime_display(),
                started.elapsed().as_millis()
            );
        }
        Cmd::Show { mode } => {
            let now = Local::now().naive_local();
            let started = Instant::now();
            kb.set_display_mode(mode, now)
                .with_context(|| format!("failed to switch the screen to {mode}"))?;
            let ms = started.elapsed().as_millis();
            tracing::info!(%mode, ms, "mode switched");
            println!("Screen: {mode} ({ms} ms)");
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
        println!("No device with VID 0x320F found.");
        println!(
            "Connect the keyboard with the USB cable (Bluetooth does not expose the configuration interface)."
        );
        return Ok(());
    }

    println!("VID:PID    IF  USAGE      PRODUCT");
    for i in &interfaces {
        let mark = if i.is_config_interface() {
            "  <- configuration (cable)"
        } else if i.is_receiver() && i.has_config_usage_page() {
            "  <- 2.4G receiver (the screen only responds over the cable)"
        } else if i.has_config_usage_page() {
            "  <- configuration usage page, different PID"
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
        println!("The configuration interface (usage page 0xFF1C, PID 0x5055) did not show up.");
    }
    Ok(())
}

fn print_state(state: &DeviceState) {
    let c: &Config = &state.config;
    let info = &state.info;
    let mode = c.display_mode().map_or_else(
        || format!("unknown ({})", c.byte(offset::DISPLAY_MODE)),
        |m| m.to_string(),
    );

    println!(
        "Device     {:04x}:{:04x}",
        info.vendor_id(),
        info.product_id()
    );
    println!("Screen     {mode}");
    println!(
        "Frames     slot 0: {}  slot 1: {}",
        c.slot0_frames(),
        c.slot1_frames()
    );
    println!("Delay      {} ms", c.frame_delay_ms());
    println!("Clock      {}", c.datetime_display());
    println!(
        "Underglow  effect {} brightness {} speed {}",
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
