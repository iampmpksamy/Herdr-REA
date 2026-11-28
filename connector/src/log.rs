//! `connector/connector.log`: what the daemon did, for Connection diagnostics. Redacted by
//! construction: callers pass only states, codes, ids and counts (never keys, codes, tokens,
//! document bodies or input), and every line is stripped of control characters and capped.
//! Rotated at 5 MiB (one previous file, `connector.log.1`).

use crate::paths::{self, Home};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

static LOG: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<PathBuf>> {
    LOG.get_or_init(|| Mutex::new(None))
}

/// Sends later [`line`]s to this home's connector.log (the daemon calls it once).
pub fn init(home: &Home) {
    *slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(home.log());
}

/// One log line. Without [`init`] (CLI commands, tests) nothing is written.
pub fn line(level: &str, msg: &str) {
    let guard = slot().lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = guard.as_ref() else { return };
    let text = format!("{} {level} {}\n", paths::now_ms(), rea_protocol::sanitize::display(msg, 400));
    if std::fs::metadata(path).is_ok_and(|m| m.len() + text.len() as u64 > rea_protocol::limits::LOG_ROTATE_BYTES) {
        crate::audit::rotate(path, 2);
    }
    if let Ok(mut f) = paths::append_private(path) {
        let _ = f.write_all(text.as_bytes());
    }
}

#[macro_export]
macro_rules! info {
    ($($t:tt)*) => { $crate::log::line("info", &format!($($t)*)) };
}

#[macro_export]
macro_rules! warn {
    ($($t:tt)*) => { $crate::log::line("warn", &format!($($t)*)) };
}
