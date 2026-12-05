//! Property checks for every parser of untrusted input in QUBIQOIN.
//!
//! One function per entry point, `fn(&[u8])`. The libFuzzer targets in
//! `fuzz/fuzz_targets` and the stable smoke harness in `fuzz/stable` both
//! call exactly these functions, so a property is written once and checked
//! by both.
//!
//! A function returns normally when every property holds and panics
//! otherwise. Three kinds of failure exist:
//!
//! * a panic, abort, hang or out-of-memory inside the code under test;
//! * `PROPERTY VIOLATED: ...`: an assertion of this crate about the result
//!   (round trip, canonical form, two code paths that disagree, an
//!   allocation above the stated bound);
//! * `FINDING QBQ-F-n: ...`: a property that is already known to be
//!   violated and has an entry in `findings::KNOWN`. Those panic only when
//!   `QBQ_FUZZ_STRICT=1`; otherwise they are counted, so that fuzzing goes
//!   on past them and the smoke harness stays green until the owner fixes
//!   the code.
//!
//! No `unsafe` code: the counting allocator comes from the `cap` crate.

#![forbid(unsafe_code)]

pub mod alloc;
pub mod findings;
pub mod mutate;
pub mod panics;
pub mod rng;
pub mod seeds;
pub mod targets;

/// One fuzz target: an entry point with the properties checked on it.
pub struct Target {
    /// Name of the libFuzzer binary, the seed directory and the corpus
    /// directory.
    pub name: &'static str,
    /// The crate whose entry point it is.
    pub krate: &'static str,
    /// The entry point(s) fed.
    pub entry: &'static str,
    /// The properties asserted, for the report.
    pub properties: &'static str,
    pub run: fn(&[u8]),
    /// Consensus-critical decoders get the long run.
    pub critical: bool,
    /// Needs loopback TCP inside this process (a listener on 127.0.0.1).
    /// Run only inside the fuzzing container or with `QBQ_FUZZ_NET=1`.
    pub needs_net: bool,
    /// Longest input worth generating at random for this target.
    pub max_len: usize,
    /// libFuzzer `-timeout` in seconds for one input.
    pub timeout_secs: u32,
    /// The smoke harness runs `1 / smoke_div` of its usual number of
    /// mutated and random inputs on this target (slow targets: a signature
    /// verification, a proof of work, a TCP handshake or a database file
    /// per input).
    pub smoke_div: usize,
}

/// Every target, in the fixed order the smoke harness runs them.
pub fn targets() -> &'static [Target] {
    targets::ALL
}

pub fn target(name: &str) -> Option<&'static Target> {
    targets::ALL.iter().find(|t| t.name == name)
}

/// Fails the current input with a property violation.
#[macro_export]
macro_rules! prop {
    ($cond:expr, $($arg:tt)+) => {
        if !$cond {
            panic!("PROPERTY VIOLATED: {}", format!($($arg)+));
        }
    };
}

/// `a == b` as a property, without printing megabytes when it fails.
#[macro_export]
macro_rules! prop_eq {
    ($a:expr, $b:expr, $($arg:tt)+) => {
        if $a != $b {
            panic!("PROPERTY VIOLATED: {} (the two values differ)", format!($($arg)+));
        }
    };
}
