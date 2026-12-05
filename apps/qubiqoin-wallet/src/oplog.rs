//! The wallet's own log: what it did, for the person who has to find out
//! why something failed.
//!
//! **Nothing secret is ever written here.** The log has no access to request
//! bodies: a line is made of a fixed event name and values the caller passes
//! one by one, and callers pass heights, counts, identifiers of wallets and
//! transactions, and error texts of wallet-core (which carry no secret by
//! its own rule). Passwords and recovery phrases are never handed to this
//! module; the tests of the local server check the file for them.

use parking_lot::Mutex;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The log is started again when it reaches this size.
const MAX_LOG_BYTES: u64 = 1 << 20;

pub struct Log {
    path: PathBuf,
    lock: Mutex<()>,
}

impl Log {
    pub fn new(dir: &Path) -> Self {
        Self {
            path: dir.join("wallet.log"),
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes `event` and its values as one line.
    pub fn line(&self, event: &str, values: &[(&str, &dyn core::fmt::Display)]) {
        let _held = self.lock.lock();
        if std::fs::metadata(&self.path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
            let _ = std::fs::remove_file(&self.path);
        }
        let event = crate::chain::clean_text(event, 80);
        let mut text = format!("{} {event}", qubiqoin_core::now());
        for (k, v) in values {
            let v = crate::chain::clean_text(&v.to_string(), 400);
            text.push_str(&format!(" {k}={v:?}"));
        }
        text.push('\n');
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = f.write_all(text.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_an_event_and_its_values() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::new(dir.path());
        log.line("wallet_unlocked", &[("wallet", &"a1b2"), ("height", &7u64)]);
        log.line("multi\nline", &[("why", &"first\nsecond\u{1b}[0m")]);
        let text = std::fs::read_to_string(log.path()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "one line per event: {text:?}");
        assert!(lines[0].ends_with(r#"wallet_unlocked wallet="a1b2" height="7""#));
        assert!(lines[1].contains("multiline"));
        assert!(!text.contains('\u{1b}'));
    }

    #[test]
    fn the_log_does_not_grow_without_bound() {
        let dir = tempfile::tempdir().unwrap();
        let log = Log::new(dir.path());
        std::fs::write(log.path(), vec![b'x'; (MAX_LOG_BYTES + 10) as usize]).unwrap();
        log.line("after", &[]);
        assert!(std::fs::metadata(log.path()).unwrap().len() < 200);
    }
}
