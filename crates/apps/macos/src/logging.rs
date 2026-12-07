use std::io;
use std::path::Path;
use std::sync::Mutex;

use platform::sync::lock;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::writer::MakeWriterExt;

const KEPT_LOG_FILES: usize = 7;

static GUARD: Mutex<Option<WorkerGuard>> = Mutex::new(None);

/// Logs to stderr and to a daily file in `dir`, keeping a week.
/// Call `flush` before the process ends, or the last lines may never reach the file.
pub fn init(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("core")
        .filename_suffix("log")
        .max_log_files(KEPT_LOG_FILES)
        .build(dir)
        .map_err(io::Error::other)?;
    let (file, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(io::stderr.and(file))
        .with_ansi(false)
        .init();
    *lock(&GUARD) = Some(guard);
    Ok(())
}

/// Writes what is still queued for the log file and stops the file writer.
pub fn flush() {
    drop(lock(&GUARD).take());
}
