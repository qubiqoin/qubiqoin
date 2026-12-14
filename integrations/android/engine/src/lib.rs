//! Android bridge for the QUBIQOIN wallet engine.
//!
//! Only the Android process owns the engine. No local server, URLs containing
//! credentials, wallet pointers, signing keys or file passwords cross the ABI
//! as outputs. The two phrase screens are the sole exception for recovery data.

mod addresses;
#[cfg(test)]
#[path = "../../../../crates/qubiqoin-client/tests/devnet/mod.rs"]
mod devnet;
mod incoming;
mod payments;
mod sessions;
#[cfg(test)]
#[path = "../../../../crates/qubiqoin-wallet-core/tests/common/mod.rs"]
mod test_chain;
#[cfg(test)]
mod tests;
mod wallet;

use jni::{
    JNIEnv,
    objects::{JByteArray, JObject, JString},
    sys::jbyteArray,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};
use wallet::Session;
use zeroize::{Zeroize, Zeroizing};

type Result<T> = std::result::Result<T, String>;
const LOCKED: &str = "The wallet is locked. Unlock it to continue.";
const INVALID: &str = "Invalid wallet request.";
const ENGINE_ERROR: &str = "The wallet operation failed. Unlock the wallet and try again.";

#[derive(Deserialize, Zeroize)]
struct Recipient {
    address: String,
    amount: String,
}

#[derive(Default, Deserialize, Zeroize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Args {
    password: String,
    phrase: String,
    network: String,
    node: String,
    name: String,
    source_address: String,
    review_id: String,
    invoice_expires: u64,
    express: bool,
    fee_tier: String,
    recipients: Vec<Recipient>,
}

#[derive(Default)]
struct Engine {
    epoch: AtomicU64,
    requests: Mutex<()>,
    active: Mutex<Option<Session>>,
    parked: Mutex<std::collections::BTreeMap<std::path::PathBuf, Session>>,
}

/// Invalidates queued work and checks the session again before signing,
/// submitting a transaction, or returning sensitive data to Android.
#[derive(Clone, Copy)]
struct Lease<'a> {
    engine: &'a Engine,
    epoch: u64,
}

impl Lease<'_> {
    fn check(self) -> Result<()> {
        if self.epoch != self.engine.epoch.load(Ordering::SeqCst) {
            return Err(LOCKED.into());
        }
        Ok(())
    }
}

impl Engine {
    fn lock(&self) {
        // Only a session handoff uses this mutex. The lifecycle callback
        // never waits for the request queue, a network call or key derivation.
        let mut slot = self.active.lock().unwrap_or_else(|e| e.into_inner());
        self.epoch.fetch_add(1, Ordering::SeqCst);
        *slot = None;
        self.parked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    fn slot(&self, lease: Lease<'_>) -> Result<MutexGuard<'_, Option<Session>>> {
        let slot = self.active.lock().unwrap_or_else(|e| e.into_inner());
        lease.check()?;
        Ok(slot)
    }

    fn request(&self, root: &Path, op: &str, payload: Zeroizing<Vec<u8>>) -> Result<Value> {
        let lease = Lease {
            engine: self,
            epoch: self.epoch.load(Ordering::SeqCst),
        };
        let mut args: Zeroizing<Args> =
            Zeroizing::new(serde_json::from_slice(&payload).map_err(|_| INVALID)?);
        drop(payload);
        let _worker = self.requests.lock().unwrap_or_else(|e| e.into_inner());
        let mut active = self.for_request(root, op, lease)?;
        let op = if op == "switch" { "status" } else { op };
        let source = if op == "watch" {
            // Match against the wallet only after the public requests return.
            // Leave secret material available to the lifecycle lock meanwhile.
            let session = active.as_mut().ok_or(LOCKED)?;
            session.clear_change();
            let network = session.wallet.network();
            let mut pool = std::mem::take(&mut session.pool);
            *self.slot(lease)? = active;
            pool.watch(network, &args.node, lease)?;
            active = self.slot(lease)?.take();
            active.as_mut().ok_or(LOCKED)?.pool = pool;
            None
        } else if matches!(op, "sync" | "resolve" | "review" | "send") {
            let session = active.as_mut().ok_or(LOCKED)?;
            session.clear_change();
            let settings = payments::prepare(session, op, &args);
            args.password.zeroize();
            // Consume an authenticated approval even on a transport failure.
            // A second attempt always needs a fresh review and credential.
            let approved = if op == "send" && settings.is_ok() {
                session.review.take()
            } else {
                None
            };
            // Header verification may take minutes. It needs no secrets.
            // Return the keys to the slot so lock() can drop them immediately.
            *self.slot(lease)? = active;
            let (network, node) = settings?;
            let source = payments::connect(root, network, &node, lease)?;
            active = self.slot(lease)?.take();
            active.as_mut().ok_or(LOCKED)?.review = approved;
            Some(source)
        } else {
            None
        };
        let answer = wallet::run(&mut active, root, op, &args, lease, source);
        *self.slot(lease)? = active;
        answer
    }
}

static ENGINE: std::sync::LazyLock<Engine> = std::sync::LazyLock::new(Engine::default);

// A thousand full addresses and amounts exceed the usual request budget.
// No other operation needs a larger input, including the one-use approval.
fn request_limit(op: &str) -> i32 {
    if op == "review" {
        192 * 1024
    } else {
        64 * 1024
    }
}

// SAFETY: these are unique JNI symbols matching NativeWallet.kt. There are
// no raw handle dereferences. Java arrays are copied, bounded and then wiped.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_qubiqoin_mobile_NativeWallet_lock(_env: JNIEnv, _this: JObject) {
    let _ = catch_unwind(|| ENGINE.lock());
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_qubiqoin_mobile_NativeWallet_dispatch(
    mut env: JNIEnv,
    _this: JObject,
    root: JString,
    op: JString,
    request: JByteArray,
) -> jbyteArray {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<Value> {
        let operation: String = env.get_string(&op).map_err(|_| INVALID)?.into();
        if env.get_array_length(&request).map_err(|_| INVALID)? > request_limit(&operation) {
            return Err(INVALID.into());
        }
        let path: String = env.get_string(&root).map_err(|_| INVALID)?.into();
        let input = Zeroizing::new(env.convert_byte_array(&request).map_err(|_| INVALID)?);
        env.set_byte_array_region(&request, 0, &vec![0; input.len()])
            .map_err(|_| INVALID)?;
        ENGINE.request(Path::new(&path), &operation, input)
    }));
    catch_unwind(AssertUnwindSafe(|| {
        let mut reply = match result {
            Ok(Ok(value)) => value,
            Ok(Err(message)) => json!({"error": message}),
            Err(_) => {
                ENGINE.lock();
                json!({"error": ENGINE_ERROR})
            }
        };
        let bytes = Zeroizing::new(serde_json::to_vec(&reply).unwrap_or_default());
        if let Some(Value::String(words)) = reply.get_mut("phrase") {
            words.zeroize();
        }
        env.byte_array_from_slice(&bytes)
            .map_or(std::ptr::null_mut(), JByteArray::into_raw)
    }))
    .unwrap_or(std::ptr::null_mut())
}
