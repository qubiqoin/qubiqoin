//! Failure injection for the store's own tests.
//!
//! In a normal build every method here is an empty inline function: there is
//! no way to arm a hook outside `cfg(test)`.

use crate::error::Result;
use qubiqoin_core::consensus::BlockEffects;

#[cfg(test)]
pub(crate) type Tamper = Box<dyn Fn(&mut BlockEffects) + Send>;
#[cfg(test)]
pub(crate) type Observer = Box<dyn FnMut(&'static str) + Send>;

#[cfg(test)]
#[derive(Default)]
pub(crate) struct TestHooks {
    /// Fail at this point once it has been passed `skip` more times.
    pub fail_at: Option<(&'static str, u64)>,
    /// Every unspent-output read during validation fails.
    pub fail_utxo_reads: bool,
    /// Changes the effects of a validated block before they are applied.
    pub tamper: Option<Tamper>,
    /// Called at every point with its name.
    pub observer: Option<Observer>,
}

#[derive(Default)]
pub(crate) struct Hooks {
    #[cfg(test)]
    pub inner: parking_lot::Mutex<TestHooks>,
}

#[cfg(test)]
thread_local! {
    /// Hooks the next store opened on this thread starts with (to inject a
    /// failure into what `open` itself does).
    static NEXT_OPEN: std::cell::RefCell<Option<TestHooks>> =
        const { std::cell::RefCell::new(None) };
}

/// Arms hooks for the next store opened on this thread.
#[cfg(test)]
pub(crate) fn arm_next_open(hooks: TestHooks) {
    NEXT_OPEN.with(|n| *n.borrow_mut() = Some(hooks));
}

impl Hooks {
    /// The hooks of a store being opened.
    pub fn for_open() -> Self {
        #[cfg(test)]
        {
            Self {
                inner: parking_lot::Mutex::new(
                    NEXT_OPEN
                        .with(|n| n.borrow_mut().take())
                        .unwrap_or_default(),
                ),
            }
        }
        #[cfg(not(test))]
        {
            Self::default()
        }
    }

    /// A named point in a write path. Returns an injected error when a test
    /// armed this point.
    #[cfg(test)]
    pub fn point(&self, name: &'static str) -> Result<()> {
        let mut h = self.inner.lock();
        if let Some(obs) = h.observer.as_mut() {
            obs(name);
        }
        if let Some((at, skip)) = h.fail_at
            && at == name
        {
            if skip == 0 {
                h.fail_at = None;
                return Err(crate::error::StoreError::Injected(name));
            }
            h.fail_at = Some((at, skip - 1));
        }
        Ok(())
    }
    #[cfg(not(test))]
    #[inline(always)]
    pub fn point(&self, _name: &'static str) -> Result<()> {
        Ok(())
    }

    #[cfg(test)]
    pub fn utxo_reads_fail(&self) -> bool {
        self.inner.lock().fail_utxo_reads
    }
    #[cfg(not(test))]
    #[inline(always)]
    pub fn utxo_reads_fail(&self) -> bool {
        false
    }

    #[cfg(test)]
    pub fn tamper(&self, fx: &mut BlockEffects) {
        if let Some(t) = self.inner.lock().tamper.as_ref() {
            t(fx);
        }
    }
    #[cfg(not(test))]
    #[inline(always)]
    pub fn tamper(&self, _fx: &mut BlockEffects) {}
}
