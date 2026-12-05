//! A counting global allocator and the allocation bounds of the decoders.
//!
//! `cap::Cap` wraps the system allocator and counts every byte handed out.
//! The counter is process-wide, so a measurement is exact only while one
//! thread runs harness code: libFuzzer runs a target on one thread, and the
//! smoke harness runs the targets one after another.
//!
//! What is measured is the **sum of all allocations** made during a call,
//! not the peak. The sum is at least the peak, so a bound on the sum is a
//! bound on the peak, and it also catches a decoder that allocates and
//! frees a large buffer for a small input.

use cap::Cap;
use std::alloc::System;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[global_allocator]
static ALLOCATOR: Cap<System> = Cap::new(System, usize::MAX);

/// Bytes allocated since the process started (never decreases).
pub fn total() -> usize {
    ALLOCATOR.total_allocated()
}

/// Runs `f` and returns its result with the bytes it allocated.
pub fn measured<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = total();
    let out = f();
    (out, total().wrapping_sub(before))
}

/// The largest allocation seen per label: (bytes allocated, input length).
static WORST: Mutex<BTreeMap<&'static str, (usize, usize)>> = Mutex::new(BTreeMap::new());

/// An allocation bound: `per_byte * input_len + fixed` bytes in total.
#[derive(Clone, Copy, Debug)]
pub struct Bound {
    pub per_byte: usize,
    pub fixed: usize,
}

impl Bound {
    pub const fn new(per_byte: usize, fixed: usize) -> Self {
        Self { per_byte, fixed }
    }
    pub fn limit(&self, input_len: usize) -> usize {
        self.per_byte
            .saturating_mul(input_len)
            .saturating_add(self.fixed)
    }
}

/// Records the measurement and reports whether it is within the bound.
pub fn within(label: &'static str, input_len: usize, used: usize, bound: Bound) -> bool {
    if let Ok(mut worst) = WORST.lock() {
        let e = worst.entry(label).or_insert((0, 0));
        if used > e.0 {
            *e = (used, input_len);
        }
    }
    used <= bound.limit(input_len)
}

/// Asserts the bound as a property.
pub fn check(label: &'static str, input_len: usize, used: usize, bound: Bound) {
    if !within(label, input_len, used, bound) {
        panic!(
            "PROPERTY VIOLATED: {label} allocated {used} bytes for an input of {input_len} bytes; the stated bound is {} * len + {} = {}",
            bound.per_byte,
            bound.fixed,
            bound.limit(input_len)
        );
    }
}

/// The largest allocations seen so far, for the smoke harness's report.
pub fn worst() -> Vec<(&'static str, usize, usize)> {
    WORST
        .lock()
        .map(|w| w.iter().map(|(k, v)| (*k, v.0, v.1)).collect())
        .unwrap_or_default()
}
