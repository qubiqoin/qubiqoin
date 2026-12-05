//! `qubiqoin-wallet-core`: PSQT, descriptors, the wallet-file header,
//! watch-only lists, chunked transfer, the recovery phrase and signed
//! messages.

use super::common::{Gen, devnet, domains as network_domains, text};
use super::core_policy::{check_decoded_policy, gen_branch};
use super::core_tx::gen_txout;
use crate::alloc::{self, Bound};
use crate::{findings, prop, prop_eq};
use qubiqoin_core::consensus::TxContext;
use qubiqoin_core::policy::{Policy, policy_commitment};
use qubiqoin_core::tx::{OutPoint, Transaction, TxOut};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_crypto::hash::{sha256, tagged};
use qubiqoin_wallet_core::descriptor::{self, Descriptor};
use qubiqoin_wallet_core::file::{FileKey, RECOVERY_MAGIC, WALLET_MAGIC};
use qubiqoin_wallet_core::keys::{ENTROPY_LEN, PHRASE_WORDS};
use qubiqoin_wallet_core::message::{LoginExpectation, LoginMessage, SignedLogin, verify_login};
use qubiqoin_wallet_core::psqt::{
    KeyHint, MAX_PSQT_BYTES, Psqt, PsqtInput, PsqtOutput, SignerState,
};
use qubiqoin_wallet_core::transfer::{
    CHUNK_OVERHEAD, ChunkAssembler, MAX_CHUNK_DATA, ObjectKind, base64_decode, base64_encode,
    split, split_text,
};
use qubiqoin_wallet_core::wallet::WatchOnlyExport;
use qubiqoin_wallet_core::{KeyPath, MasterSeed, Purpose, RecoveryPhrase, WalletError};
use std::sync::OnceLock;

// ---- PSQT ----

/// A PSQT decodes to its transaction (see `core_tx::TX_ALLOC`) and, per
/// input, to one entry; an authorization is three boxes.
pub const PSQT_ALLOC: Bound = Bound::new(96, 64 * 1024);

/// Everything that must hold for a PSQT that `Psqt::from_bytes` returned
/// for `bytes`.
pub fn check_decoded_psqt(p: &Psqt, bytes: &[u8]) {
    let enc = p.to_bytes();
    if enc.as_slice() != bytes {
        findings::known("QBQ-F-1", || {
            format!(
                "Psqt::from_bytes accepted a non-canonical encoding: {} bytes decode to a PSQT whose encoding is {} bytes",
                bytes.len(),
                enc.len()
            )
        });
    }
    prop!(
        bytes.len() <= MAX_PSQT_BYTES,
        "a PSQT above the size limit decoded"
    );
    prop!(
        p.check().is_ok(),
        "from_bytes returned a PSQT that check() rejects: {:?}",
        p.check()
    );
    match Psqt::from_bytes(&enc) {
        Ok(again) => prop_eq!(&again, p, "decode(encode(psqt)) != psqt"),
        Err(e) => panic!("PROPERTY VIOLATED: the encoding of a decoded PSQT does not decode: {e}"),
    }
    match Psqt::from_base64(&p.to_base64()) {
        Ok(again) => prop_eq!(&again, p, "PSQT does not round-trip through Base64"),
        Err(e) => panic!("PROPERTY VIOLATED: the Base64 form of a PSQT does not decode: {e}"),
    }
    check_psqt_invariants(p);
}

/// What holds for every well-formed PSQT, however it was made.
pub fn check_psqt_invariants(p: &Psqt) {
    prop!(
        p.tx.witnesses.is_empty(),
        "the transaction of a PSQT carries witnesses"
    );
    prop!(
        p.inputs.len() == p.tx.inputs.len() && p.outputs.len() == p.tx.outputs.len(),
        "entries per input and output"
    );
    // The transaction id: from the PSQT, from its transaction and from the
    // base bytes.
    prop_eq!(p.txid(), p.tx.txid(), "Psqt::txid != Transaction::txid");
    prop_eq!(
        p.txid(),
        tagged(qubiqoin_crypto::domains::TXID, &p.tx.base_bytes()),
        "Psqt::txid is not the hash of the base"
    );
    let known_network = network_domains()
        .iter()
        .find(|(_, d)| *d == p.domain)
        .map(|(n, _)| *n);
    prop!(p.network() == known_network, "Psqt::network");
    for (i, input) in p.inputs.iter().enumerate() {
        prop!(
            input.spent.is_spendable(),
            "input {i} spends an unspendable output"
        );
        if input.policy.is_empty() {
            prop!(
                input.auths.is_empty() && input.hints.is_empty() && input.preimage.is_none(),
                "input {i} has data but no policy"
            );
            continue;
        }
        let policy = match Policy::decode(&input.policy) {
            Ok(policy) => policy,
            Err(e) => panic!("PROPERTY VIOLATED: a PSQT carries a non-canonical policy: {e}"),
        };
        check_decoded_policy(&policy, &input.policy);
        prop!(
            Some(&policy_commitment(&input.policy)) == input.spent.commitment(),
            "input {i}: the policy is not the one the spent output commits to"
        );
        let Some(branch) = policy.branch(input.branch) else {
            panic!("PROPERTY VIOLATED: input {i} selects a branch its policy lacks");
        };
        if let (Some(lock), Some(pre)) = (&branch.hashlock, &input.preimage) {
            prop!(
                sha256(pre) == *lock,
                "input {i}: a preimage that does not open the lock"
            );
        }
        prop!(
            branch.hashlock.is_some() || input.preimage.is_none(),
            "input {i}: a preimage without a hash lock"
        );
        prop!(
            input
                .hints
                .windows(2)
                .all(|w| w[0].key_index < w[1].key_index),
            "input {i}: hints out of order"
        );
        prop!(
            input
                .auths
                .windows(2)
                .all(|w| w[0].key_index < w[1].key_index),
            "input {i}: signatures out of order"
        );
        for a in &input.auths {
            prop!(
                (a.key_index as usize) < branch.keys.len(),
                "input {i}: signature of a key the branch lacks"
            );
            prop!(
                a.ml_sig.is_some() || a.slh_sig.is_some(),
                "input {i}: an empty signature entry"
            );
        }
        // One component is never a complete authorization.
        match p.signer_states(i) {
            Ok(states) => {
                prop!(states.len() == input.auths.len(), "signer_states length");
                for ((_, state), a) in states.iter().zip(&input.auths) {
                    if !a.has_both() {
                        prop!(
                            *state != SignerState::Complete,
                            "input {i}: a participant with one signature component counts as complete"
                        );
                    }
                }
            }
            Err(e) => panic!("PROPERTY VIOLATED: signer_states failed on a well-formed PSQT: {e}"),
        }
    }
    // The summary an offline signer shows.
    match p.inspect() {
        Ok(s) => {
            prop_eq!(s.txid, p.txid(), "summary txid");
            prop!(
                s.inputs.len() == p.inputs.len() && s.outputs.len() == p.outputs.len(),
                "summary lengths"
            );
            let total_in: u128 = p.inputs.iter().map(|i| u128::from(i.spent.value())).sum();
            let total_out: u128 = p.tx.outputs.iter().map(|o| u128::from(o.value())).sum();
            prop!(
                u128::from(s.total_in) == total_in && u128::from(s.total_out) == total_out,
                "summary totals"
            );
            prop!(
                s.fee == s.total_in.checked_sub(s.total_out),
                "summary fee is not inputs minus outputs"
            );
            prop!(s.final_size == p.final_size(), "summary size");
            if s.complete {
                prop!(
                    s.inputs.iter().all(|i| i.complete && i.policy_known),
                    "a PSQT is complete although an input is not"
                );
            }
            for (i, si) in s.inputs.iter().enumerate() {
                let done = si
                    .signers
                    .iter()
                    .filter(|(_, st)| *st == SignerState::Complete)
                    .count();
                if si.complete {
                    prop!(
                        si.policy_known && done >= usize::from(si.required) && si.required >= 1,
                        "input {i} is complete with {done} of {} authorizations",
                        si.required
                    );
                    prop!(
                        !si.needs_preimage || si.has_preimage,
                        "input {i} is complete without its preimage"
                    );
                }
            }
        }
        Err(WalletError::Psqt(_)) => {}
        Err(e) => panic!("PROPERTY VIOLATED: inspect failed with {e}"),
    }
    // Finalizing against the PSQT's own claims: extract works exactly when
    // finalize did.
    let mut f = p.clone();
    let params = devnet();
    let ctx = TxContext {
        params,
        domain: p.domain,
        height: 1_000,
        mtp: 1_900_000_000,
    };
    let view = p.self_view();
    let finalized = f.finalize(&ctx, &view);
    prop!(
        f.is_finalized() == finalized.is_ok(),
        "is_finalized after finalize"
    );
    match (&finalized, f.extract()) {
        (Ok(_), Ok(tx)) => {
            prop_eq!(
                tx.txid(),
                p.txid(),
                "the extracted transaction has another txid"
            );
            prop!(
                tx.check_bounds().is_ok(),
                "the extracted transaction breaks a bound"
            );
            prop!(
                Transaction::from_bytes(&tx.to_bytes()).as_ref() == Ok(&tx),
                "the extracted transaction does not decode"
            );
            match p.inspect() {
                Ok(s) => prop!(
                    s.complete,
                    "a PSQT that finalizes is not complete in its summary"
                ),
                Err(e) => panic!("PROPERTY VIOLATED: inspect failed on a PSQT that finalizes: {e}"),
            }
        }
        (Err(_), Err(_)) => {}
        (Ok(_), Err(e)) => panic!("PROPERTY VIOLATED: extract failed after finalize: {e}"),
        (Err(e), Ok(_)) => {
            panic!("PROPERTY VIOLATED: a transaction was extracted although finalize failed: {e}")
        }
    }
    prop!(
        p.extract().is_err(),
        "a transaction was extracted from a PSQT that was never finalized"
    );
    // Combining a PSQT with itself changes nothing.
    let mut twice = p.clone();
    match twice.combine(p) {
        Ok(()) => prop_eq!(&twice, p, "combine(p, p) != p"),
        Err(e) => panic!("PROPERTY VIOLATED: a well-formed PSQT does not combine with itself: {e}"),
    }
}

/// `Psqt::from_bytes` and `Psqt::from_base64` on raw input.
pub fn psqt_decode(data: &[u8]) {
    let (res, used) = alloc::measured(|| Psqt::from_bytes(data));
    if !alloc::within("Psqt::from_bytes", data.len(), used, PSQT_ALLOC) {
        findings::known("QBQ-F-2", || {
            format!(
                "Psqt::from_bytes allocated {used} bytes for an input of {} bytes (stated bound {})",
                data.len(),
                PSQT_ALLOC.limit(data.len())
            )
        });
    }
    match res {
        Ok(p) => check_decoded_psqt(&p, data),
        Err(WalletError::Psqt(_)) => {}
        Err(e) => panic!("PROPERTY VIOLATED: Psqt::from_bytes failed with {e}"),
    }
    // The text form.
    if let Ok(s) = std::str::from_utf8(data) {
        match Psqt::from_base64(s) {
            Ok(p) => {
                // Surrounding white space is ignored; nothing else is.
                prop!(
                    p.to_base64() == s.trim(),
                    "Psqt::from_base64 accepted text that is not the Base64 form of the PSQT"
                );
            }
            Err(WalletError::Psqt(_)) => {}
            Err(e) => panic!("PROPERTY VIOLATED: Psqt::from_base64 failed with {e}"),
        }
    }
}

/// The PSQTs of the seed directory (the ones made from the signed test
/// vectors), decoded once: starting points for `psqt_structured`.
fn base_psqts() -> &'static Vec<Psqt> {
    static BASES: OnceLock<Vec<Psqt>> = OnceLock::new();
    BASES.get_or_init(|| {
        crate::seeds::read_dir(&crate::seeds::seed_dir("psqt_decode"))
            .into_iter()
            .filter_map(|(_, bytes)| Psqt::from_bytes(&bytes).ok())
            .take(8)
            .collect()
    })
}

fn gen_path(g: &mut Gen) -> KeyPath {
    KeyPath::new(
        g.u32() % 3,
        Purpose::ALL
            .get(g.range(0, 5))
            .copied()
            .unwrap_or(Purpose::Receive),
        g.u32() % 50,
    )
}

/// An unsigned PSQT over generated policies. Consistent unless the input
/// says otherwise.
fn gen_psqt(g: &mut Gen) -> (Hash32, Transaction, Vec<PsqtInput>, Vec<PsqtOutput>) {
    let domain = match g.range(0, 4) {
        0 => g.hash(),
        i => network_domains().get(i % 3).map(|d| d.1).unwrap_or([0; 32]),
    };
    let n_in = g.range(1, 3);
    let mut inputs = Vec::with_capacity(n_in);
    let mut outpoints = Vec::with_capacity(n_in);
    for i in 0..n_in {
        outpoints.push(OutPoint {
            txid: g.hash(),
            index: i as u32,
        });
        let branches: Vec<_> = (0..g.range(1, 3)).map(|_| gen_branch(g)).collect();
        let known = g.chance(7, 8);
        let (policy_bytes, n_branches, n_keys, lock) = match Policy::new(branches) {
            Ok(p) if known => {
                let b = p.branch(0).cloned();
                (
                    p.encode(),
                    p.branches().len(),
                    b.as_ref().map_or(0, |b| b.keys.len()),
                    b.and_then(|b| b.hashlock),
                )
            }
            _ => (Vec::new(), 0, 0, None),
        };
        let commitment = if policy_bytes.is_empty() || g.chance(1, 16) {
            g.hash()
        } else {
            policy_commitment(&policy_bytes)
        };
        let spent = match g.range(0, 7) {
            0 => TxOut::NameCommit {
                value: u64::from(g.u32()),
                commitment,
                commit_hash: g.hash(),
            },
            1 => gen_txout(g),
            _ => TxOut::Pay {
                value: u64::from(g.u32()),
                commitment,
            },
        };
        let branch = if n_branches > 0 && g.chance(15, 16) {
            0
        } else {
            g.u8() % 4
        };
        let mut input = PsqtInput::new(spent, g.u64(), g.bool(), policy_bytes, branch);
        if g.chance(1, 8) {
            input.sighash = g.u8();
        }
        if n_keys > 0 {
            for k in 0..n_keys {
                if g.bool() {
                    input.hints.push(KeyHint {
                        key_index: if g.chance(15, 16) { k as u8 } else { g.u8() },
                        path: gen_path(g),
                    });
                }
            }
        }
        if let Some(lock) = lock
            && g.chance(1, 4)
        {
            // Only a preimage of a lock that is its own hash would be
            // valid; this one is wrong on purpose.
            input.preimage = Some(lock);
        }
        inputs.push(input);
    }
    let n_out = g.range(1, 3);
    let outputs: Vec<TxOut> = (0..n_out).map(|_| gen_txout(g)).collect();
    let metas: Vec<PsqtOutput> = (0..n_out)
        .map(|_| PsqtOutput {
            hint: if g.bool() { Some(gen_path(g)) } else { None },
        })
        .collect();
    let tx = Transaction {
        version: 1,
        inputs: outpoints,
        outputs,
        witnesses: Vec::new(),
    };
    (domain, tx, inputs, metas)
}

/// A copy of `base` with some of what was collected removed (what one of
/// several signers would hold), and now and then something changed that
/// makes it a PSQT about something else.
fn variant(base: &Psqt, g: &mut Gen) -> Psqt {
    let mut p = base.clone();
    for input in p.inputs.iter_mut() {
        match g.range(0, 15) {
            0 => {
                // The policy is not known to this party.
                input.policy.clear();
                input.branch = 0;
                input.preimage = None;
                input.hints.clear();
                input.auths.clear();
                continue;
            }
            1 => input.preimage = None,
            2 => input.spent_height = input.spent_height.wrapping_add(1),
            3 => input.reward = !input.reward,
            _ => {}
        }
        input.hints.retain(|_| g.chance(3, 4));
        if g.chance(1, 16)
            && let Some(h) = input.hints.first_mut()
        {
            h.path = gen_path(g);
        }
        let mut auths = std::mem::take(&mut input.auths);
        auths.retain(|_| g.chance(3, 4));
        for a in auths.iter_mut() {
            match g.range(0, 7) {
                0 => a.ml_sig = None,
                1 => a.slh_sig = None,
                2 => {
                    if let Some(s) = a.ml_sig.as_mut()
                        && let Some(b) = s.first_mut()
                    {
                        *b ^= 1;
                    }
                }
                _ => {}
            }
        }
        auths.retain(|a| a.ml_sig.is_some() || a.slh_sig.is_some());
        input.auths = auths;
    }
    for o in p.outputs.iter_mut() {
        match g.range(0, 7) {
            0 => o.hint = None,
            1 => o.hint = Some(gen_path(g)),
            _ => {}
        }
    }
    if g.chance(1, 32) {
        p.domain[0] ^= 1;
    }
    p
}

/// What `combined` must hold of `part`: every signature component, hint and
/// preimage that `part` had.
fn check_contains(combined: &Psqt, part: &Psqt, who: &str) {
    for (i, (c, p)) in combined.inputs.iter().zip(&part.inputs).enumerate() {
        if p.policy.is_empty() {
            continue;
        }
        prop!(
            c.policy == p.policy && c.branch == p.branch,
            "combine lost the policy of input {i} of {who}"
        );
        if p.preimage.is_some() {
            prop!(
                c.preimage == p.preimage,
                "combine lost the preimage of input {i} of {who}"
            );
        }
        for h in &p.hints {
            prop!(
                c.hints.contains(h),
                "combine lost a hint of input {i} of {who}"
            );
        }
        for a in &p.auths {
            let Some(m) = c.auths.iter().find(|m| m.key_index == a.key_index) else {
                panic!(
                    "PROPERTY VIOLATED: combine lost the signatures of key {} of input {i} of {who}",
                    a.key_index
                );
            };
            if a.ml_sig.is_some() {
                prop!(
                    m.ml_sig == a.ml_sig,
                    "combine lost an ML-DSA component of input {i} of {who}"
                );
            }
            if a.slh_sig.is_some() {
                prop!(
                    m.slh_sig == a.slh_sig,
                    "combine lost an SLH-DSA component of input {i} of {who}"
                );
            }
        }
    }
    for (i, (c, p)) in combined.outputs.iter().zip(&part.outputs).enumerate() {
        if p.hint.is_some() {
            prop!(
                c.hint == p.hint,
                "combine lost the hint of output {i} of {who}"
            );
        }
    }
}

/// PSQTs built in memory: create, encode, decode, combine in both orders,
/// finalize.
pub fn psqt_structured(data: &[u8]) {
    let mut g = Gen::new(data);
    let bases = base_psqts();
    // A base with real signatures now and then only: every `check()` of
    // such a PSQT parses its ML-DSA keys again, which under the sanitizer
    // costs a large part of a second, and `combine` checks six times.
    let from_seed = !bases.is_empty() && g.chance(1, 16);
    let base: Psqt = if from_seed {
        let i = g.range(0, bases.len() - 1);
        match bases.get(i) {
            Some(b) => b.clone(),
            None => return,
        }
    } else {
        let (domain, tx, inputs, outputs) = gen_psqt(&mut g);
        match Psqt::create(domain, tx, inputs, outputs) {
            Ok(p) => p,
            Err(WalletError::Psqt(_)) => return,
            Err(e) => panic!("PROPERTY VIOLATED: Psqt::create failed with {e}"),
        }
    };
    // What create accepts, the decoder returns unchanged.
    let bytes = base.to_bytes();
    let (res, used) = alloc::measured(|| Psqt::from_bytes(&bytes));
    alloc::check("Psqt::from_bytes", bytes.len(), used, PSQT_ALLOC);
    match res {
        Ok(d) => prop_eq!(&d, &base, "decode(encode(psqt)) != psqt"),
        Err(e) => panic!("PROPERTY VIOLATED: a PSQT that create() accepted does not decode: {e}"),
    }
    if !from_seed && g.chance(1, 4) {
        check_psqt_invariants(&base);
    }

    let a = variant(&base, &mut g);
    let b = variant(&base, &mut g);
    let (a_ok, b_ok) = (a.check().is_ok(), b.check().is_ok());
    let mut ab = a.clone();
    let r_ab = ab.combine(&b);
    let mut ba = b.clone();
    let r_ba = ba.combine(&a);
    prop!(
        r_ab.is_ok() == r_ba.is_ok(),
        "combine(a, b) {} but combine(b, a) {}",
        if r_ab.is_ok() { "succeeds" } else { "fails" },
        if r_ba.is_ok() { "succeeds" } else { "fails" }
    );
    match r_ab {
        Ok(()) => {
            prop!(a_ok && b_ok, "combine accepted a malformed PSQT");
            prop_eq!(&ab, &ba, "combine(a, b) != combine(b, a)");
            prop!(
                ab.check().is_ok(),
                "the result of combine is malformed: {:?}",
                ab.check()
            );
            check_contains(&ab, &a, "a");
            check_contains(&ab, &b, "b");
            let mut again = ab.clone();
            prop!(
                again.combine(&a).is_ok() && again == ab,
                "combining a part again changes the result"
            );
            if !from_seed {
                prop!(
                    again.combine(&b).is_ok() && again == ab,
                    "combining a part again changes the result"
                );
            }
            let enc = ab.to_bytes();
            match Psqt::from_bytes(&enc) {
                Ok(d) => prop_eq!(&d, &ab, "a combined PSQT does not round-trip"),
                Err(e) => panic!("PROPERTY VIOLATED: a combined PSQT does not decode: {e}"),
            }
            if g.chance(1, if from_seed { 8 } else { 2 }) {
                check_psqt_invariants(&ab);
            }
        }
        Err(_) => {
            prop_eq!(&ab, &a, "a refused combine changed the PSQT");
            prop_eq!(&ba, &b, "a refused combine changed the PSQT");
        }
    }
}

// ---- Descriptors ----

fn descriptor_checksum(text: &str) -> String {
    hex::encode(
        tagged(
            qubiqoin_wallet_core::domains::DESCRIPTOR_CHECKSUM,
            text.as_bytes(),
        )
        .get(..4)
        .unwrap_or(&[]),
    )
}

fn check_descriptor(text: &str) {
    let (res, used) = alloc::measured(|| descriptor::parse(text));
    alloc::check("descriptor::parse", text.len(), used, Bound::new(48, 8192));
    match res {
        Ok((network, d)) => {
            prop!(
                d.encode(network) == text,
                "descriptor::parse accepted text that is not the canonical text of the descriptor"
            );
            let policy = match d.policy() {
                Ok(p) => p,
                Err(e) => panic!("PROPERTY VIOLATED: a parsed descriptor is not a policy: {e}"),
            };
            check_decoded_policy(&policy, &policy.encode());
            // The descriptor a wallet derives from the policy stands for
            // the same policy (it may be another template, never another
            // contract).
            let derived = Descriptor::from_policy(&policy);
            match derived.policy() {
                Ok(q) => prop_eq!(
                    q.commitment(),
                    policy.commitment(),
                    "from_policy changed the contract"
                ),
                Err(e) => {
                    panic!("PROPERTY VIOLATED: from_policy made a descriptor without a policy: {e}")
                }
            }
            prop!(!d.roles().is_empty(), "a descriptor without participants");
            if let Descriptor::Raw { policy: raw } = &d {
                prop_eq!(
                    raw,
                    &policy.encode(),
                    "a raw descriptor with a non-canonical policy parsed"
                );
            }
        }
        Err(WalletError::Descriptor(_)) => {}
        Err(e) => panic!("PROPERTY VIOLATED: descriptor::parse failed with {e}"),
    }
}

/// `descriptor::parse` on arbitrary text, with the checksum as given and
/// with the right checksum appended (so the body is reached).
pub fn descriptor_parse(data: &[u8]) {
    let s = text(data);
    check_descriptor(&s);
    let body = s.rsplit_once('#').map_or(s.as_str(), |(head, _)| head);
    let with_sum = format!("{body}#{}", descriptor_checksum(body));
    check_descriptor(&with_sum);
}

// ---- Wallet file, watch-only list ----

fn master() -> &'static MasterSeed {
    static M: OnceLock<MasterSeed> = OnceLock::new();
    M.get_or_init(|| RecoveryPhrase::from_entropy(&[7; ENTROPY_LEN]).master_seed("fuzz"))
}

/// The wallet-file header, the recovery bundle and the watch-only list.
pub fn wallet_file(data: &[u8]) {
    for magic in [WALLET_MAGIC, RECOVERY_MAGIC] {
        let (res, used) = alloc::measured(|| FileKey::needs_password(magic, data));
        alloc::check(
            "FileKey::needs_password",
            data.len(),
            used,
            Bound::new(0, 1024),
        );
        match res {
            Ok(needs_password) => {
                prop!(
                    data.starts_with(magic),
                    "a file of another kind was recognised"
                );
                // Nobody can make a container that opens without its key.
                let opened = FileKey::open_with_seed(magic, data, master());
                prop!(
                    matches!(opened, Err(WalletError::Unlock)),
                    "a container opened with a seed it was not sealed for"
                );
                // The password path costs what the header says, within the
                // bounds; only the cheapest settings are tried here.
                let cost = |at: usize| {
                    data.get(magic.len() + at..magic.len() + at + 4)
                        .and_then(|b| <[u8; 4]>::try_from(b).ok())
                        .map(u32::from_le_bytes)
                        .unwrap_or(u32::MAX)
                };
                let (m, t, p) = (cost(5), cost(9), cost(13));
                if needs_password && m <= 2048 && t <= 2 && p <= 2 {
                    let opened = FileKey::open_with_password(magic, data, "password");
                    prop!(
                        matches!(opened, Err(WalletError::Unlock)),
                        "a container opened with a password it was not sealed with"
                    );
                }
            }
            Err(WalletError::File(_)) => {
                let (opened, used) =
                    alloc::measured(|| FileKey::open_with_seed(magic, data, master()));
                alloc::check(
                    "FileKey::open_with_seed (refused header)",
                    data.len(),
                    used,
                    Bound::new(0, 1024),
                );
                prop!(opened.is_err(), "a file with a refused header opened");
                // Refused before any key derivation work: this returns at once.
                let (opened, used) =
                    alloc::measured(|| FileKey::open_with_password(magic, data, "password"));
                alloc::check(
                    "FileKey::open_with_password (refused header)",
                    data.len(),
                    used,
                    Bound::new(0, 1024),
                );
                prop!(opened.is_err(), "a file with a refused header opened");
            }
            Err(e) => panic!("PROPERTY VIOLATED: needs_password failed with {e}"),
        }
    }

    // A container sealed here opens; one changed byte anywhere and it does not.
    let mut g = Gen::new(data);
    let plaintext = g.bytes(200);
    if let Ok(key) = FileKey::from_seed(master())
        && let Ok(sealed) = key.seal(RECOVERY_MAGIC, &plaintext)
    {
        match FileKey::open_with_seed(RECOVERY_MAGIC, &sealed, master()) {
            Ok((_, opened)) => prop!(
                *opened == plaintext,
                "a sealed container opens to other bytes"
            ),
            Err(e) => panic!("PROPERTY VIOLATED: a sealed container does not open: {e}"),
        }
        prop!(
            FileKey::needs_password(RECOVERY_MAGIC, &sealed) == Ok(false),
            "a seed-mode container asks for a password"
        );
        prop!(
            FileKey::needs_password(WALLET_MAGIC, &sealed).is_err(),
            "a recovery bundle was taken for a wallet file"
        );
        let mut damaged = sealed.clone();
        let at = g.range(0, damaged.len() - 1);
        let bit = 1u8 << (g.u8() % 8);
        if let Some(b) = damaged.get_mut(at) {
            *b ^= bit;
        }
        prop!(
            FileKey::open_with_seed(RECOVERY_MAGIC, &damaged, master()).is_err(),
            "a container with byte {at} changed still opens"
        );
        let cut = g.range(0, sealed.len() - 1);
        prop!(
            FileKey::open_with_seed(RECOVERY_MAGIC, sealed.get(..cut).unwrap_or(&[]), master())
                .is_err(),
            "a container cut at {cut} still opens"
        );
    }

    // The watch-only list.
    let (res, used) = alloc::measured(|| WatchOnlyExport::from_bytes(data));
    alloc::check(
        "WatchOnlyExport::from_bytes",
        data.len(),
        used,
        Bound::new(2, 1024),
    );
    match res {
        Ok(w) => {
            prop_eq!(
                w.to_bytes().as_slice(),
                data,
                "WatchOnlyExport::from_bytes accepted a non-canonical encoding"
            );
            prop!(
                w.keys.windows(2).all(|p| p[0].0 < p[1].0),
                "watch-only paths out of order"
            );
            prop!(
                w.keys.iter().all(|(p, _)| p.account == w.account),
                "a key of another account"
            );
        }
        Err(WalletError::Invalid(_)) => {}
        Err(e) => panic!("PROPERTY VIOLATED: WatchOnlyExport::from_bytes failed with {e}"),
    }
}

// ---- Base64 and chunked transfer ----

/// A chunk assembler holds one slot per announced chunk and, when asked
/// for the object, a buffer of the announced size.
pub const CHUNK_ALLOC: Bound = Bound::new(8, 64 * 1024);

fn chunk_with_checksum(body: &[u8]) -> Vec<u8> {
    let mut chunk = body.to_vec();
    let sum = tagged(qubiqoin_wallet_core::domains::CHUNK_CHECKSUM, body);
    chunk.extend_from_slice(sum.get(..4).unwrap_or(&[]));
    chunk
}

/// Base64 and the chunks an air-gapped signer reads (QR codes, files).
pub fn wallet_transfer(data: &[u8]) {
    // Base64: exactly the strings the encoder writes decode.
    let s = text(data);
    let (res, used) = alloc::measured(|| base64_decode(&s));
    alloc::check("base64_decode", s.len(), used, Bound::new(1, 64));
    if let Ok(bytes) = res {
        prop!(
            base64_encode(&bytes) == s,
            "base64_decode accepted text the encoder does not write"
        );
    }
    let enc = base64_encode(data);
    prop!(
        base64_decode(&enc).as_deref() == Ok(data),
        "Base64 does not round-trip"
    );
    prop!(enc.len() == data.len().div_ceil(3) * 4, "Base64 length");

    // One chunk from outside: as given, and with the checksum of the
    // format appended (so the body is reached).
    for chunk in [data.to_vec(), chunk_with_checksum(data)] {
        let mut asm = ChunkAssembler::new();
        let (res, used) = alloc::measured(|| asm.add(&chunk));
        if !alloc::within("ChunkAssembler::add", chunk.len(), used, CHUNK_ALLOC) {
            findings::known("QBQ-F-3", || {
                format!(
                    "ChunkAssembler::add allocated {used} bytes for a chunk of {} bytes (stated bound {})",
                    chunk.len(),
                    CHUNK_ALLOC.limit(chunk.len())
                )
            });
        }
        if let Ok((have, need)) = res {
            prop!(
                have == 1 && need >= 1 && need <= usize::from(u16::MAX),
                "chunk counts ({have}, {need})"
            );
            prop!(asm.is_complete() == (need == 1), "is_complete");
            prop!(
                chunk.len() <= CHUNK_OVERHEAD + MAX_CHUNK_DATA,
                "a chunk above the largest size was accepted"
            );
            // The same chunk again is fine and changes nothing.
            prop!(
                asm.add(&chunk).ok() == Some((1, need)),
                "a repeated chunk was not accepted as the same"
            );
            let (finished, used) = alloc::measured(|| asm.finish());
            if !alloc::within("ChunkAssembler::finish", chunk.len(), used, CHUNK_ALLOC) {
                findings::known("QBQ-F-3", || {
                    format!(
                        "ChunkAssembler::finish allocated {used} bytes after one chunk of {} bytes (stated bound {})",
                        chunk.len(),
                        CHUNK_ALLOC.limit(chunk.len())
                    )
                });
            }
            if let Ok((_, object)) = finished {
                prop!(
                    need == 1 && !object.is_empty(),
                    "an object finished from one chunk of {need}"
                );
            }
        }
        let mut asm = ChunkAssembler::new();
        let _ = asm.add_text(&String::from_utf8_lossy(&chunk));
        let _ = asm.add_text(&base64_encode(&chunk));
    }

    // An object split here and put together again in any order.
    let mut g = Gen::new(data);
    let kind = [
        ObjectKind::Psqt,
        ObjectKind::WatchOnlyExport,
        ObjectKind::RecoveryBundle,
        ObjectKind::SignedMessage,
    ]
    .get(g.range(0, 3))
    .copied()
    .unwrap_or(ObjectKind::Psqt);
    let max_data = g.range(16, 80);
    let n_order = g.range(0, 40);
    let order: Vec<usize> = (0..n_order).map(|_| usize::from(g.u8())).collect();
    let damage_at = g.u16();
    let object = g.rest();
    let object = object.get(..object.len().min(2000)).unwrap_or(&[]);
    match split(kind, object, max_data) {
        Ok(chunks) => {
            prop!(!object.is_empty(), "an empty object was split");
            prop!(
                chunks.len() == object.len().div_ceil(max_data),
                "number of chunks"
            );
            let mut asm = ChunkAssembler::new();
            // First in the order the input asks for (with repeats), then
            // whatever is still missing.
            for i in order
                .iter()
                .map(|i| i % chunks.len())
                .chain(0..chunks.len())
            {
                let Some(c) = chunks.get(i) else { continue };
                match asm.add(c) {
                    Ok((have, need)) => prop!(have <= need && need == chunks.len(), "chunk counts"),
                    Err(e) => {
                        panic!("PROPERTY VIOLATED: a chunk of a split object was refused: {e}")
                    }
                }
            }
            prop!(
                asm.is_complete(),
                "every chunk was added but the object is not complete"
            );
            match asm.finish() {
                Ok((k, o)) => prop!(
                    k == kind && o == object,
                    "the chunks do not give the object back"
                ),
                Err(e) => {
                    panic!("PROPERTY VIOLATED: a complete set of chunks does not finish: {e}")
                }
            }
            // One damaged chunk is refused on its own (checksum).
            let which = usize::from(damage_at) % chunks.len();
            if let Some(c) = chunks.get(which) {
                let mut bad = c.clone();
                let at = usize::from(damage_at.rotate_left(5)) % bad.len();
                if let Some(b) = bad.get_mut(at) {
                    *b ^= 0x10;
                }
                let mut asm = ChunkAssembler::new();
                prop!(
                    asm.add(&bad).is_err(),
                    "a chunk with byte {at} changed was accepted"
                );
            }
            // The text form is the same chunks.
            if let Ok(texts) = split_text(kind, object, max_data) {
                prop!(
                    texts.len() == chunks.len()
                        && texts
                            .iter()
                            .zip(&chunks)
                            .all(|(t, c)| base64_decode(t).as_deref() == Ok(c.as_slice())),
                    "split_text and split disagree"
                );
            }
        }
        Err(_) => prop!(object.is_empty(), "a small object could not be split"),
    }
}

// ---- Recovery phrase ----

/// `RecoveryPhrase::parse` on arbitrary text, and phrases built from
/// entropy.
pub fn recovery_phrase(data: &[u8]) {
    let s = text(data);
    let (res, used) = alloc::measured(|| RecoveryPhrase::parse(&s));
    alloc::check("RecoveryPhrase::parse", s.len(), used, Bound::new(24, 4096));
    if let Ok(p) = res {
        let canonical = p.to_text();
        prop!(
            p.tokens().len() == PHRASE_WORDS,
            "a phrase without 24 tokens parsed"
        );
        match RecoveryPhrase::parse(&canonical) {
            Ok(q) => prop!(
                q.entropy() == p.entropy(),
                "the canonical text of a phrase is another phrase"
            ),
            Err(e) => {
                panic!("PROPERTY VIOLATED: the canonical text of a phrase does not parse: {e}")
            }
        }
        // Whatever form was accepted, it is the canonical text up to case,
        // white space and position markers.
        let words: Vec<String> = s
            .split(char::is_whitespace)
            .filter(|t| !t.is_empty())
            .filter_map(|t| {
                let t = t.rsplit_once('.').map_or(t, |(_, rest)| rest);
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_ascii_lowercase())
                }
            })
            .collect();
        prop!(
            words.join(" ") == *canonical,
            "RecoveryPhrase::parse read {s:?} as a phrase it does not spell"
        );
        prop!(
            format!("{p:?}") == "RecoveryPhrase(<redacted>)",
            "Debug prints the phrase"
        );
    }

    // From entropy: both written forms parse back to it, in any case.
    let mut entropy = [0u8; ENTROPY_LEN];
    for (d, s) in entropy
        .iter_mut()
        .zip(data.iter().chain(std::iter::repeat(&0x5a)))
    {
        *d = *s;
    }
    let p = RecoveryPhrase::from_entropy(&entropy);
    for written in [
        p.to_text().to_string(),
        p.to_numbered_text().to_string(),
        p.to_text().to_ascii_uppercase(),
        p.to_text().replace(' ', "\n\t "),
    ] {
        match RecoveryPhrase::parse(&written) {
            Ok(q) => prop!(
                q.entropy() == &entropy,
                "a written phrase parses to other entropy"
            ),
            Err(e) => panic!("PROPERTY VIOLATED: a written phrase does not parse: {e}"),
        }
    }
    // A phrase with a token removed, doubled or moved is not a phrase.
    let tokens: Vec<String> = p.tokens().iter().map(|t| t.to_string()).collect();
    let at = usize::from(data.first().copied().unwrap_or(0)) % PHRASE_WORDS;
    let mut fewer = tokens.clone();
    fewer.remove(at);
    prop!(
        RecoveryPhrase::parse(&fewer.join(" ")).is_err(),
        "a phrase of 23 words parsed"
    );
    let mut more = tokens.clone();
    more.insert(at, tokens.get(at).cloned().unwrap_or_default());
    prop!(
        RecoveryPhrase::parse(&more.join(" ")).is_err(),
        "a phrase of 25 words parsed"
    );
}

// ---- Signed messages ----

/// `SignedLogin::from_bytes` and `verify_login` on raw input.
pub fn signed_message(data: &[u8]) {
    let (res, used) = alloc::measured(|| SignedLogin::from_bytes(data));
    alloc::check(
        "SignedLogin::from_bytes",
        data.len(),
        used,
        Bound::new(4, 8192),
    );
    let signed = match res {
        Ok(s) => s,
        Err(WalletError::Message(_)) => {
            if let Ok(s) = std::str::from_utf8(data) {
                if let Ok(m) = SignedLogin::from_base64(s) {
                    prop!(
                        m.to_base64() == s.trim(),
                        "from_base64 accepted text that is not the Base64 form"
                    );
                }
            }
            return;
        }
        Err(e) => panic!("PROPERTY VIOLATED: SignedLogin::from_bytes failed with {e}"),
    };
    prop_eq!(
        signed.to_bytes().as_slice(),
        data,
        "SignedLogin::from_bytes accepted a non-canonical encoding"
    );
    let m: &LoginMessage = &signed.message;
    prop!(m.validate().is_ok(), "a decoded message fails validate()");
    prop!(
        SignedLogin::from_base64(&signed.to_base64()).as_ref() == Ok(&signed),
        "a signed message does not round-trip through Base64"
    );
    let _ = m.display_text();
    let _ = format!("{signed:?}");
    // The verifier a website runs. The expectation is taken from the
    // message itself, at a time inside its validity: only the key and the
    // signatures are left to decide.
    let expect = LoginExpectation {
        domain: &m.domain,
        network: m.network,
        nonce: &m.nonce,
        now: m.issued_at,
    };
    match verify_login(&signed, &expect) {
        Ok(address) => {
            prop!(
                address == m.address,
                "verify_login returned another address"
            );
            // A valid signature binds every field the verifier compares.
            let mut other = signed.clone();
            other.message.statement.push('x');
            if other.message.validate().is_ok() {
                prop!(
                    verify_login(&other, &expect).is_err(),
                    "the signature does not cover the statement"
                );
            }
            let mut other = signed.clone();
            other.message.expires_at = other.message.expires_at.wrapping_add(1);
            if other.message.validate().is_ok() {
                prop!(
                    verify_login(&other, &expect).is_err(),
                    "the signature does not cover the expiry"
                );
            }
        }
        Err(WalletError::Message(_) | WalletError::Consensus(_)) => {}
        Err(e) => panic!("PROPERTY VIOLATED: verify_login failed with {e}"),
    }
    // What the verifier expects is what it checks.
    let wrong = [
        LoginExpectation {
            domain: "other.example",
            ..expect
        },
        LoginExpectation {
            nonce: "00000000",
            ..expect
        },
        LoginExpectation {
            now: m.expires_at.saturating_add(1),
            ..expect
        },
        LoginExpectation {
            network: if m.network == Network::Devnet {
                Network::Testnet
            } else {
                Network::Devnet
            },
            ..expect
        },
    ];
    for (i, w) in wrong.iter().enumerate() {
        if i == 0 && m.domain == "other.example"
            || i == 1 && m.nonce == "00000000"
            || i == 2 && m.expires_at == u64::MAX
        {
            continue;
        }
        prop!(
            verify_login(&signed, w).is_err(),
            "verify_login accepted a message for another expectation ({i})"
        );
    }
}
