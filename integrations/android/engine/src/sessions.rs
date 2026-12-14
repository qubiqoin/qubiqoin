//! Optional, process-only switching. Normal requests cannot reactivate a
//! parked wallet. Never cache passwords, reviews, or relay evidence here.
//! The lifecycle lock invalidates both the active slot and the parked set.
use super::{Engine, Lease, Result, Session};
use std::path::Path;

const MAX_PARKED: usize = 3;

impl Engine {
    pub(super) fn for_request(
        &self,
        root: &Path,
        op: &str,
        lease: Lease<'_>,
    ) -> Result<Option<Session>> {
        // The caller serializes all requests. Avoid keeping the lifecycle
        // mutex across disk access. Both paths acquire active before parked.
        if op != "switch" {
            let mut active = self.slot(lease)?;
            if self
                .parked
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains_key(root)
            {
                return Err("Select this wallet before using it.".into());
            }
            return Ok(active.take().filter(|s| s.root == root));
        }
        let current = self.slot(lease)?.take();
        let outgoing = current.filter(|s| s.backup_confirmed());
        let present = root.join("mobile.wallet").is_file();
        let mut slot = self.slot(lease)?;
        let mut parked = self.parked.lock().unwrap_or_else(|e| e.into_inner());
        if parked.len() >= MAX_PARKED
            && outgoing.is_some()
            && !parked.contains_key(root)
            && outgoing.as_ref().is_some_and(|s| s.root != root)
        {
            *slot = outgoing;
            return Err("Four wallets are open. Lock all before opening another wallet.".into());
        }
        if let Some(mut previous) = outgoing {
            previous.review = None;
            previous.pool = Default::default();
            previous.clear_change();
            parked.insert(previous.root.clone(), previous);
        }
        Ok(parked.remove(root).filter(|_| present))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use tempfile::tempdir;
    use zeroize::Zeroizing;

    #[test]
    fn switch_only_resumes_the_selected_backed_up_wallet_and_lock_clears_all() {
        let a = tempdir().unwrap();
        let b = tempdir().unwrap();
        let engine = Engine::default();
        let call = |home: &Path, op: &str, args: Value| {
            engine.request(home, op, Zeroizing::new(serde_json::to_vec(&args).unwrap()))
        };
        let act = |home: &Path, op: &str| call(home, op, json!({})).unwrap();
        let credentials = |n| json!({"network":"devnet","password":format!("private-test-only-{n}-never-on-chain")});
        let first = call(a.path(), "create", credentials(1)).unwrap()["address"].clone();
        act(a.path(), "confirmBackup");
        assert_eq!(act(b.path(), "switch")["exists"], false);
        assert!(call(a.path(), "newAddress", json!({})).is_err());
        let second = call(b.path(), "create", credentials(2)).unwrap()["address"].clone();
        assert_ne!(first, second);
        // An unconfirmed backup must be reopened and cannot be parked.
        assert_eq!(act(a.path(), "switch")["address"], first);
        assert_eq!(act(b.path(), "switch")["unlocked"], false);
        assert!(call(b.path(), "unlock", credentials(1)).is_err());
        call(b.path(), "unlock", credentials(2)).unwrap();
        act(b.path(), "confirmBackup");
        for (dest, expected) in [(a.path(), first), (b.path(), second)] {
            let view = act(dest, "switch");
            assert_eq!(view["address"], expected);
            assert_eq!(view["poolComplete"], false);
            assert!(view.get("phrase").is_none() && view.get("reviewId").is_none());
        }
        engine.lock();
        for root in [a.path(), b.path()] {
            assert_eq!(act(root, "switch"), json!({"exists":true,"unlocked":false}));
            assert!(call(root, "newAddress", json!({})).is_err());
        }
    }
}
