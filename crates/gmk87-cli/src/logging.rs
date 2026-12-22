//! Daily file log in `%APPDATA%\BetterGMK87\logs` plus the terminal.

use std::path::PathBuf;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, Layer};

/// Falls back to `./logs` without `APPDATA`.
pub fn log_dir() -> PathBuf {
    gmk87_proto::data_dir::data_dir()
        .map(|d| d.join("logs"))
        .unwrap_or_else(|| PathBuf::from("logs"))
}

/// File is always `debug` (hex packets are `trace`, `-vv`); terminal is warnings, `-v` debug.
/// Keep the guard alive until exit so the file is flushed.
pub fn init(verbose: u8) -> Option<WorkerGuard> {
    let console_level = match verbose {
        0 => LevelFilter::WARN,
        1 => LevelFilter::DEBUG,
        _ => LevelFilter::TRACE,
    };
    let file_level = if verbose >= 2 {
        LevelFilter::TRACE
    } else {
        LevelFilter::DEBUG
    };
    let only_ours = |level| {
        Targets::new()
            .with_target("BetterGMK87_cli", level)
            // The packets, logged by the protocol library.
            .with_target("gmk87", level)
            .with_target("gmk87_proto", level)
    };

    let console = fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .with_target(false)
        .without_time()
        // main() already prints the final error.
        .with_filter(only_ours(console_level).with_target("BetterGMK87_cli::exit", LevelFilter::OFF));

    let dir = log_dir();
    let (file_layer, guard) = match std::fs::create_dir_all(&dir) {
        Ok(()) => {
            let appender = tracing_appender::rolling::daily(&dir, "BetterGMK87-cli.log");
            let (writer, guard) = tracing_appender::non_blocking(appender);
            let layer = fmt::layer()
                .with_writer(writer)
                .with_ansi(false)
                .with_filter(only_ours(file_level));
            (Some(layer), Some(guard))
        }
        Err(e) => {
            eprintln!("warning: no file log ({}): {e}", dir.display());
            (None, None)
        }
    };

    tracing_subscriber::registry()
        .with(console)
        .with(file_layer)
        .init();
    tracing::debug!(args = ?std::env::args().collect::<Vec<_>>(), "start");
    guard
}
