//! Log em arquivo (`%APPDATA%\gmk87-claude\logs\gmk87.log.AAAA-MM-DD`) + terminal.

use std::path::PathBuf;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, Layer};

/// Pasta de logs. Sem `APPDATA`, usa `./logs`.
pub fn log_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(|d| PathBuf::from(d).join("gmk87-claude").join("logs"))
        .unwrap_or_else(|| PathBuf::from("logs"))
}

/// Arquivo: sempre `debug` (pacotes em hex ficam em `trace`, só com -vv).
/// Terminal: avisos e erros; `-v` = debug; `-vv` = trace.
/// Guarde o retorno até o fim do programa para o arquivo ser gravado por completo.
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
            .with_target("gmk87", level)
            .with_target("gmk87_proto", level)
    };

    let console = fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .with_target(false)
        .without_time()
        // O erro final já é impresso por main(); no terminal ele não sai de novo.
        .with_filter(only_ours(console_level).with_target("gmk87::exit", LevelFilter::OFF));

    let dir = log_dir();
    let (file_layer, guard) = match std::fs::create_dir_all(&dir) {
        Ok(()) => {
            let appender = tracing_appender::rolling::daily(&dir, "gmk87.log");
            let (writer, guard) = tracing_appender::non_blocking(appender);
            let layer = fmt::layer()
                .with_writer(writer)
                .with_ansi(false)
                .with_filter(only_ours(file_level));
            (Some(layer), Some(guard))
        }
        Err(e) => {
            eprintln!("aviso: sem log em arquivo ({}): {e}", dir.display());
            (None, None)
        }
    };

    tracing_subscriber::registry()
        .with(console)
        .with(file_layer)
        .init();
    tracing::debug!(args = ?std::env::args().collect::<Vec<_>>(), "início");
    guard
}
