//! The panic hook of the harness.
//!
//! Two things need care:
//!
//! * libFuzzer's Rust runtime aborts the process from its panic hook, at
//!   the moment of the panic. Code under test that deliberately contains a
//!   panic boundary (`qubiqoin-store` turns a panic of the database engine
//!   on a damaged file into an error) would then look like a crash. A
//!   target that expects such a boundary runs the call inside [`guarded`]:
//!   panics raised there are recorded and unwinding goes on to the
//!   boundary; every other panic still reaches the hook that was installed
//!   before (libFuzzer's, which aborts).
//! * The smoke harness catches the panic of an input with `catch_unwind`
//!   and must also see a panic on another thread (a task of the node's
//!   runtime), which never reaches it by unwinding. Its hook records every
//!   panic ([`install_recording`]); the runner asks [`take`] after every
//!   input.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, Once};

static LAST: Mutex<Option<String>> = Mutex::new(None);
static GUARD_DEPTH: AtomicUsize = AtomicUsize::new(0);
static RECORD_ALL: AtomicBool = AtomicBool::new(false);
static INSTALL: Once = Once::new();

fn describe(info: &std::panic::PanicHookInfo<'_>) -> String {
    let location = info
        .location()
        .map(|l| format!("{}:{}", l.file().replace('\\', "/"), l.line()))
        .unwrap_or_default();
    let payload = info.payload();
    let text = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".to_string());
    format!("{text} [at {location}]")
}

fn install() {
    INSTALL.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if RECORD_ALL.load(Ordering::SeqCst) || GUARD_DEPTH.load(Ordering::SeqCst) > 0 {
                if let Ok(mut last) = LAST.lock() {
                    *last = Some(describe(info));
                }
            } else {
                previous(info);
            }
        }));
    });
}

/// Every panic from now on is recorded and printed by nobody (the smoke
/// harness reports it with the input that caused it).
pub fn install_recording() {
    install();
    RECORD_ALL.store(true, Ordering::SeqCst);
}

/// The last recorded panic, if any; forgets it.
pub fn take() -> Option<String> {
    LAST.lock().ok().and_then(|mut l| l.take())
}

/// Runs `f`, inside which the code under test may panic behind a panic
/// boundary of its own. Returns the result and the panic that was caught
/// by that boundary, if there was one.
pub fn guarded<T>(f: impl FnOnce() -> T) -> (T, Option<String>) {
    install();
    let before = take();
    GUARD_DEPTH.fetch_add(1, Ordering::SeqCst);
    let out = f();
    GUARD_DEPTH.fetch_sub(1, Ordering::SeqCst);
    let caught = take();
    // A panic recorded before the guarded call is not this call's.
    if let (Some(b), Ok(mut last)) = (before, LAST.lock()) {
        *last = Some(b);
    }
    (out, caught)
}
