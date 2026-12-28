//! Shared session guard for recovery of existing time-locked deposits.
pub(crate) mod funding;
pub(crate) mod locked;
use crate::app::App;
use anyhow::{Context, Result, ensure};
use qubiqoin_wallet_core::RecoveryPhrase;
use serde_json::Value;
use std::sync::atomic::Ordering;
use zeroize::Zeroizing;
const CHANGED: &str = "The request or wallet changed. Review again.";

/// The wallet ID alone survives lock/unlock and switching away and back.
/// Reset under App::session at every change of the active session.
#[derive(Default)]
pub(crate) struct MarketSession {
    generation: u64,
    funding: Option<funding::Review>,
}

impl MarketSession {
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.funding = None;
    }

    pub(crate) fn review_pending(&self) -> bool {
        self.funding.as_ref().is_some_and(funding::Review::fresh)
    }
}

// Always lock in the same order as park_active and lock_wallet. Hold neither
// lock across a network request, wallet decryption, or signature calculation.
fn current<'a>(
    app: &'a App,
    id: &str,
    generation: Option<u64>,
) -> Result<parking_lot::MutexGuard<'a, MarketSession>> {
    let active = app.session.lock();
    let state = app.market_session.lock();
    ensure!(
        active.as_ref().is_some_and(|s| s.id == id)
            && generation.is_none_or(|g| state.generation == g)
            && !app.updating.load(Ordering::SeqCst)
            && !app.quitting.load(Ordering::SeqCst),
        CHANGED
    );
    Ok(state)
}

fn active_words(app: &App, id: &str) -> Result<RecoveryPhrase> {
    let session = app.session.lock();
    let w = &session
        .as_ref()
        .filter(|s| s.id == id)
        .context(CHANGED)?
        .wallet;
    Ok(w.recovery_phrase()?)
}
fn confirmation(app: &App, input: &mut Value) -> Result<Zeroizing<String>> {
    let mut password = Zeroizing::new(String::new());
    if let Value::String(p) = input["password"].take() {
        *password = p;
    }
    ensure!(
        input["confirmed"] == true && !password.is_empty() && !app.signing.is_active(),
        "Confirm the request with your wallet password."
    );
    Ok(password)
}
pub(crate) fn btc_generation(app: &App, id: &str) -> Result<u64> {
    Ok(current(app, id, None)?.generation)
}
