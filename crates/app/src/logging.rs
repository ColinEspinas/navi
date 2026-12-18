//! Where the application's own messages go: the terminal it was started from.
//!
//! Warnings and errors by default. `BROWSER_LOG=info`, `debug` or `trace`
//! says more. Each line begins with the seconds since the program began.

use log::{LevelFilter, Log, Metadata, Record};

struct Terminal;

impl Log for Terminal {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            // Seconds since the program began, for what is measured
            // from the log: see `crate::timing`.
            eprintln!(
                "{:9.3} {:5} {}: {}",
                crate::timing::since_start().as_secs_f64(),
                record.level(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

pub fn init() {
    let level = match std::env::var("BROWSER_LOG").as_deref() {
        Ok("trace") => LevelFilter::Trace,
        Ok("debug") => LevelFilter::Debug,
        Ok("info") => LevelFilter::Info,
        _ => LevelFilter::Warn,
    };
    if log::set_logger(&Terminal).is_ok() {
        log::set_max_level(level);
    }
}
