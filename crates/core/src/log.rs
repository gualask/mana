//! Line log to stderr and, on the TV, to a file readable over SSH.
//!
//! Two levels: `log!` for what a viewing, a list or the app does once in a
//! while (a start, an error, a switch), always written; `debug!` for what
//! repeats while playing (positions, sections, decoder events, keys),
//! written only while debugging (`set_debug`), and not even formatted
//! otherwise.
//!
//! Never log URLs with tokens, cookies or keys.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Result, Seek, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static FILE: Mutex<Option<File>> = Mutex::new(None);
static DEBUG: AtomicBool = AtomicBool::new(false);
/// The log lives in RAM on the TV (/tmp) and system libraries write to it
/// through stderr too, some 150 lines a second on certain streams: past
/// this size their lines are taken out.
const MAX_LOG_BYTES: u64 = 4 * 1024 * 1024;

pub fn init(path: Option<&str>) {
    if let Some(path) = path {
        // Append mode: stderr shares this file and truncation must not leave
        // either writer at a stale offset.
        let file = OpenOptions::new().create(true).read(true).append(true).open(path).ok();
        let file = file.filter(|f| f.set_len(0).is_ok());
        *FILE.lock().unwrap() = file;
    }
    std::panic::set_hook(Box::new(|info| write(&format!("panic: {info}"))));
}

/// Writes the `debug!` lines too, or stops writing them.
pub fn set_debug(on: bool) {
    DEBUG.store(on, Ordering::Relaxed);
}

/// Whether the `debug!` lines are written.
pub fn debugging() -> bool {
    DEBUG.load(Ordering::Relaxed)
}

/// Leaves the log with the app's own lines once it exceeds MAX_LOG_BYTES,
/// or empty when they alone take half of it.
pub fn trim() {
    let mut guard = FILE.lock().unwrap();
    let Some(file) = guard.as_mut() else { return };
    if !file.metadata().is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        return;
    }
    let mut own = file.rewind().and_then(|()| own_lines(BufReader::new(&*file))).unwrap_or_default();
    if own.len() as u64 > MAX_LOG_BYTES / 2 {
        own.clear();
    }
    if file.set_len(0).is_ok() {
        // Without a time, so that the next one replaces it.
        own.extend_from_slice(b"log over its size limit: lines taken out\n");
        let _ = file.write_all(&own);
    }
}

/// The lines that `write` wrote: they start with the time, those of the
/// system libraries do not.
fn own_lines(mut log: impl BufRead) -> Result<Vec<u8>> {
    let (mut own, mut line) = (Vec::new(), Vec::new());
    while log.read_until(b'\n', &mut line)? > 0 {
        if line[0].is_ascii_digit() {
            own.extend_from_slice(&line);
        }
        line.clear();
    }
    Ok(own)
}

pub fn write(message: &str) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let line = format!("{}.{:03} {message}\n", now.as_secs(), now.subsec_millis());
    match FILE.lock().unwrap().as_mut() {
        // On the TV stderr is redirected to this file too (crash.c).
        Some(file) => {
            let _ = file.write_all(line.as_bytes());
            let _ = file.flush();
        }
        None => {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
    }
}

#[doc(hidden)]
#[macro_export]
macro_rules! __log {
    ($($arg:tt)*) => { $crate::log::write(&format!($($arg)*)) };
}
/// `log!("…", …)`: one formatted line, as `write`.
pub use __log as log;

#[doc(hidden)]
#[macro_export]
macro_rules! __debug {
    ($($arg:tt)*) => {
        if $crate::log::debugging() {
            $crate::log::write(&format!($($arg)*))
        }
    };
}
/// `debug!("…", …)`: as `log!`, only while debugging.
pub use __debug as debug;

#[cfg(test)]
mod tests {
    use super::own_lines;

    #[test]
    fn the_lines_of_system_libraries_are_told_from_the_app_s_own() {
        let log = b"1798141128.136 source: h264 1280\xc3\x97720\n\
            \n** (mana:32031): CRITICAL **: 20:38:48.767: assertion 'sample != NULL' failed\n\
            [NULL @ 0x6d733310] non-existing SPS 0 referenced in buffering period\n\
            1798141128.876 Starfish Play after 175 ms\n";
        let own = b"1798141128.136 source: h264 1280\xc3\x97720\n1798141128.876 Starfish Play after 175 ms\n";
        assert_eq!(own_lines(&log[..]).unwrap(), own);
    }
}
