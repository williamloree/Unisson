use anyhow::{Context, Result};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::{fmt, prelude::*, EnvFilter};
use unisson_config::ServerConfig;

pub const LOG_PREFIX: &str = "unisson";
pub const LOG_SUFFIX: &str = "log";

/// Journalisation vers la console et vers des fichiers avec rotation.
/// Le `WorkerGuard` doit vivre jusqu'à la fin du programme pour vider le tampon.
pub fn init(config: &ServerConfig) -> Result<WorkerGuard> {
    let dir = config.log_dir();
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("création du dossier de journaux {}", dir.display()))?;
    let rotation = match config.log.rotation.as_str() {
        "hourly" => Rotation::HOURLY,
        "never" => Rotation::NEVER,
        _ => Rotation::DAILY,
    };
    let appender = Builder::new()
        .rotation(rotation)
        .filename_prefix(LOG_PREFIX)
        .filename_suffix(LOG_SUFFIX)
        .max_log_files(config.log.max_files.max(1))
        .build(&dir)
        .context("initialisation des journaux")?;
    let (file_writer, guard) = tracing_appender::non_blocking(appender);

    // RUST_LOG, s'il est défini, prime sur la configuration.
    let filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new(format!("{},quinn=warn,rustls=warn", config.log.level)))
        .context("log.level invalide")?;

    tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_writer(std::io::stderr).with_target(false))
        .with(
            fmt::layer()
                .with_ansi(false)
                .with_target(false)
                .with_writer(file_writer),
        )
        .init();
    Ok(guard)
}
