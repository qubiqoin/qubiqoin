// Derived from Genoryn Krypton (apps/krypton-miner/src/main.rs, `STOP`,
// `ON_DEVICE`, `give_up`, `watch_stdin`); see NOTICE.

//! Stopping in order.
//!
//! With `--stdin-control` the miner reads lines from standard input. The
//! line `stop` ends the miner: the search ends after the launch that is
//! running, the devices are released in order and the process ends by
//! itself with exit status 0. A process that is killed in the middle of a
//! GPU launch leaves the driver to tear the work down, and on a desktop the
//! same card draws the screen.
//!
//! Two more lines are understood: `pause` (the search stops, the devices
//! and the dataset are kept) and `resume`. Anything else is ignored. The end
//! of the input is not a stop: a miner started without a terminal (a rig, a
//! service) has none, and keeps mining.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Set when the miner was asked to stop.
static STOP: AtomicBool = AtomicBool::new(false);
/// Set while the miner is asked to pause.
static PAUSE: AtomicBool = AtomicBool::new(false);
/// True while the main thread is in a call that works on a device: a
/// launch, building the dataset, releasing the device.
static ON_DEVICE: AtomicBool = AtomicBool::new(false);

/// How long a stop may take before the process ends anyway when no device
/// is busy (a node that does not answer, a dataset that is being built on
/// the CPU): ending then harms nothing, and the caller is not kept waiting.
pub const STOP_PATIENCE: Duration = Duration::from_secs(3);

/// How long a stop waits for a device that is busy (the dataset is being
/// built on the graphics card: seconds). Ending in the middle of that is
/// what stopping in order is there to avoid; the limit is for a driver that
/// hangs.
pub const DEVICE_PATIENCE: Duration = Duration::from_secs(10);

pub fn stopping() -> bool {
    STOP.load(Ordering::Relaxed)
}

pub fn paused() -> bool {
    PAUSE.load(Ordering::Relaxed)
}

/// Asks the miner to stop (what the line `stop` does).
pub fn request_stop() {
    STOP.store(true, Ordering::Relaxed);
}

/// Marks the time spent in a call that works on a device.
pub struct OnDevice;

impl OnDevice {
    pub fn enter() -> OnDevice {
        ON_DEVICE.store(true, Ordering::Relaxed);
        OnDevice
    }
}

impl Drop for OnDevice {
    fn drop(&mut self) {
        ON_DEVICE.store(false, Ordering::Relaxed);
    }
}

/// What a line on standard input asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Stop,
    Pause,
    Resume,
}

/// The command a line carries, if any. Only the bare word counts.
pub fn command(line: &str) -> Option<Command> {
    let word = line.trim();
    if word.eq_ignore_ascii_case("stop") {
        Some(Command::Stop)
    } else if word.eq_ignore_ascii_case("pause") {
        Some(Command::Pause)
    } else if word.eq_ignore_ascii_case("resume") {
        Some(Command::Resume)
    } else {
        None
    }
}

/// Whether a miner that was asked to stop this long ago ends now, by itself
/// having failed to: after the patience when no device is busy, and when
/// one is, only at the limit.
pub fn give_up(waited: Duration, on_device: bool) -> bool {
    waited >= STOP_PATIENCE && (!on_device || waited >= DEVICE_PATIENCE)
}

/// Sleeps for `total`, in short steps, and returns early when the miner is
/// asked to stop.
pub fn sleep(total: Duration) {
    let until = Instant::now() + total;
    while !stopping() {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

/// Reads standard input for commands. `forced` runs when the miner was
/// asked to stop and did not end by itself in time; the process then ends
/// with status 0.
pub fn watch_stdin(forced: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut line = String::new();
        loop {
            line.clear();
            match stdin.read_line(&mut line) {
                // The end of the input is not a stop.
                Ok(0) | Err(_) => return,
                Ok(_) => match command(&line) {
                    Some(Command::Stop) => break,
                    Some(Command::Pause) => PAUSE.store(true, Ordering::Relaxed),
                    Some(Command::Resume) => PAUSE.store(false, Ordering::Relaxed),
                    None => {}
                },
            }
        }
        request_stop();
        // The main thread ends the process itself as soon as it is back in
        // its loop. Still here after the patience: it waits for the node or
        // builds a dataset on the CPU, and ending now harms nothing. A
        // device that is busy is waited for.
        let asked = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(50));
            if give_up(asked.elapsed(), ON_DEVICE.load(Ordering::Relaxed)) {
                forced();
                std::process::exit(0);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ported from upstream `only_the_word_stop_stops`.
    #[test]
    fn only_the_bare_words_are_commands() {
        for yes in ["stop", "stop\n", "  STOP\r\n", "Stop "] {
            assert_eq!(command(yes), Some(Command::Stop), "{yes:?}");
        }
        assert_eq!(command("pause\r\n"), Some(Command::Pause));
        assert_eq!(command(" Resume "), Some(Command::Resume));
        for no in [
            "",
            "\n",
            "stop now",
            "stopped",
            "st op",
            "quit",
            "{\"stop\":true}",
            "pause 5",
            "resume!",
        ] {
            assert_eq!(command(no), None, "{no:?}");
        }
        assert!(!stopping());
        assert!(!paused());
    }

    // Ported from upstream `a_stop_waits_for_a_busy_device`.
    #[test]
    fn a_stop_waits_for_a_busy_device() {
        let ms = Duration::from_millis;
        assert!(STOP_PATIENCE < DEVICE_PATIENCE);
        for on_device in [false, true] {
            assert!(!give_up(ms(0), on_device));
            assert!(!give_up(STOP_PATIENCE - ms(1), on_device));
            assert!(give_up(DEVICE_PATIENCE, on_device));
            assert!(give_up(DEVICE_PATIENCE + ms(1), on_device));
        }
        assert!(give_up(STOP_PATIENCE, false));
        assert!(!give_up(STOP_PATIENCE, true));
        assert!(!give_up(DEVICE_PATIENCE - ms(1), true));

        // The mark is set for exactly the time of the call it guards.
        assert!(!ON_DEVICE.load(Ordering::Relaxed));
        {
            let _busy = OnDevice::enter();
            assert!(ON_DEVICE.load(Ordering::Relaxed));
        }
        assert!(!ON_DEVICE.load(Ordering::Relaxed));
    }
}
