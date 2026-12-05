//! `qubiqoin-core`: QScript v1 policies (specification section 4) and key
//! bundles (section 3.1).

use super::common::Gen;
use crate::alloc::{self, Bound};
use crate::{prop, prop_eq};
use qubiqoin_core::params::{MAX_BRANCHES, MAX_KEYS_PER_BRANCH, MAX_POLICY_BYTES};
use qubiqoin_core::policy::{Branch, POLICY_VERSION, Policy, policy_commitment};
use qubiqoin_core::{CoreError, Hash32, Network};
use qubiqoin_crypto::domains;
use qubiqoin_crypto::hash::tagged;
use qubiqoin_crypto::pqdual::{KEY_BUNDLE_LEN, KeyBundle};
use qubiqoin_wallet_core::descriptor::{self, Descriptor};

/// A branch on the wire is at least 35 bytes and decodes to a `Branch`
/// value with one vector of keys.
pub const POLICY_ALLOC: Bound = Bound::new(8, 4096);

/// Everything that must hold for a policy the strict decoder returned for
/// `bytes`.
pub fn check_decoded_policy(p: &Policy, bytes: &[u8]) {
    prop_eq!(
        p.encode().as_slice(),
        bytes,
        "Policy::decode accepted a non-canonical encoding (consensus split)"
    );
    prop!(p.encoded_len() == bytes.len(), "Policy::encoded_len");
    prop!(
        bytes.len() <= MAX_POLICY_BYTES,
        "a policy above the limit decoded"
    );
    prop_eq!(
        p.commitment(),
        policy_commitment(bytes),
        "commitment of a decoded policy"
    );
    let n = p.branches().len();
    prop!((1..=MAX_BRANCHES).contains(&n), "{n} branches decoded");
    let mut encodings: Vec<Vec<u8>> = Vec::with_capacity(n);
    for (i, b) in p.branches().iter().enumerate() {
        prop!(
            b.check().is_ok(),
            "decoded branch breaks a rule: {:?}",
            b.check()
        );
        prop!(
            b.k >= 1 && (b.k as usize) <= b.keys.len() && b.keys.len() <= MAX_KEYS_PER_BRANCH,
            "a branch without a threshold decoded"
        );
        prop!(
            b.keys.windows(2).all(|w| w[0] < w[1]),
            "branch keys are not strictly ascending"
        );
        let enc = b.to_bytes();
        prop!(enc.len() == b.encoded_len(), "Branch::encoded_len");
        prop!(p.branch(i as u8) == Some(b), "Policy::branch");
        prop!(p.branch_index(b) == Some(i as u8), "Policy::branch_index");
        for (j, key) in b.keys.iter().enumerate() {
            prop!(b.key_index(key) == Some(j as u8), "Branch::key_index");
        }
        encodings.push(enc);
    }
    prop!(
        encodings.windows(2).all(|w| w[0] < w[1]),
        "branches are not strictly ascending by their encoding"
    );
    // The other way to make a policy gives the same policy.
    let rebuilt = Policy::new(p.branches().to_vec());
    prop!(
        rebuilt.as_ref() == Ok(p),
        "Policy::new of the decoded branches is not the decoded policy: {:?}",
        rebuilt.as_ref().err()
    );
    let mut reversed = p.branches().to_vec();
    reversed.reverse();
    prop!(
        Policy::new(reversed).as_ref() == Ok(p),
        "Policy::new depends on the order of the branches"
    );
    // The wallet's descriptor of the policy stands for the same policy.
    let d = Descriptor::from_policy(p);
    match d.policy() {
        Ok(q) => prop_eq!(
            &q,
            p,
            "Descriptor::from_policy(p).policy() != p ({})",
            d.template()
        ),
        Err(e) => {
            panic!("PROPERTY VIOLATED: the descriptor of a canonical policy is not a policy: {e}")
        }
    }
    for network in Network::ALL {
        let text = d.encode(network);
        match descriptor::parse(&text) {
            Ok((n2, d2)) => {
                prop!(
                    n2 == network && d2 == d,
                    "descriptor text does not round-trip"
                );
            }
            Err(e) => {
                panic!("PROPERTY VIOLATED: the canonical text of a descriptor does not parse: {e}")
            }
        }
    }
    let _ = d.roles();
}

/// `Policy::decode` on raw bytes.
pub fn policy_decode(data: &[u8]) {
    let (res, used) = alloc::measured(|| Policy::decode(data));
    alloc::check("Policy::decode", data.len(), used, POLICY_ALLOC);
    match res {
        Ok(p) => check_decoded_policy(&p, data),
        Err(CoreError::Decode(_)) => {}
        Err(e) => panic!("PROPERTY VIOLATED: Policy::decode failed with a non-decode error: {e}"),
    }
}

// ---- Structured policies ----

pub fn gen_branch(g: &mut Gen) -> Branch {
    let n = match g.range(0, 31) {
        0 => 0,
        1 => MAX_KEYS_PER_BRANCH + 1,
        2 => MAX_KEYS_PER_BRANCH,
        _ => g.range(1, 4),
    };
    let mut keys: Vec<Hash32> = (0..n)
        .map(|_| {
            // Few distinct first bytes, so that equal and out-of-order keys happen.
            let mut k = [0u8; 32];
            k[0] = g.u8() % 6;
            if g.chance(1, 4) {
                k[31] = g.u8();
            }
            k
        })
        .collect();
    if g.chance(7, 8) {
        keys.sort_unstable();
        if g.chance(7, 8) {
            keys.dedup();
        }
    }
    let k = match g.range(0, 15) {
        0 => 0,
        1 => (keys.len() as u8).wrapping_add(1),
        _ => (g.range(1, keys.len().max(1))) as u8,
    };
    let small = |g: &mut Gen| -> u64 {
        match g.range(0, 7) {
            0 => 0,
            1 => u64::MAX,
            _ => u64::from(g.u8()) + 1,
        }
    };
    Branch {
        k,
        keys,
        hashlock: if g.chance(1, 4) {
            Some([g.u8() % 3; 32])
        } else {
            None
        },
        after_height: if g.chance(1, 4) { Some(small(g)) } else { None },
        after_time: if g.chance(1, 4) { Some(small(g)) } else { None },
        older: if g.chance(1, 4) {
            Some(small(g) as u32)
        } else {
            None
        },
    }
}

/// The bytes of a policy with these branches in this order, checked or not.
pub fn raw_policy(version: u8, branches: &[Branch]) -> Vec<u8> {
    let mut v = vec![version, branches.len() as u8];
    for b in branches {
        v.extend_from_slice(&b.to_bytes());
    }
    v
}

/// The encoding of a generated policy (usually a valid one).
pub fn gen_policy_bytes(g: &mut Gen) -> Vec<u8> {
    let n = g.range(1, 3);
    let branches: Vec<Branch> = (0..n).map(|_| gen_branch(g)).collect();
    match Policy::new(branches.clone()) {
        Ok(p) => p.encode(),
        Err(_) => raw_policy(POLICY_VERSION, &branches),
    }
}

/// Branches built in memory: `Policy::new` and `Policy::decode` must agree
/// about which policies exist.
pub fn policy_structured(data: &[u8]) {
    let mut g = Gen::new(data);
    let n = match g.range(0, 31) {
        0 => 0,
        1 => MAX_BRANCHES + 1,
        2 => MAX_BRANCHES,
        _ => g.range(1, 4),
    };
    let mut branches: Vec<Branch> = (0..n).map(|_| gen_branch(&mut g)).collect();
    if n >= 2 && g.chance(1, 8) {
        // Two equal branches.
        if let Some(first) = branches.first().cloned()
            && let Some(last) = branches.last_mut()
        {
            *last = first;
        }
    }
    let version = if g.chance(15, 16) {
        POLICY_VERSION
    } else {
        g.u8()
    };
    let raw = raw_policy(version, &branches);
    let built = Policy::new(branches.clone());
    let decoded = Policy::decode(&raw);
    match (&built, &decoded) {
        (Ok(p), _) => {
            let enc = p.encode();
            match Policy::decode(&enc) {
                Ok(d) => {
                    prop_eq!(&d, p, "decode(encode(p)) != p");
                    check_decoded_policy(&d, &enc);
                }
                Err(e) => panic!(
                    "PROPERTY VIOLATED: Policy::new built a policy that Policy::decode refuses: {e}"
                ),
            }
            // The raw bytes decode exactly when they are the canonical ones.
            let canonical = version == POLICY_VERSION && raw == enc;
            prop!(
                decoded.is_ok() == canonical,
                "Policy::decode {} a {} encoding of a valid policy",
                if decoded.is_ok() {
                    "accepted"
                } else {
                    "refused"
                },
                if canonical {
                    "canonical"
                } else {
                    "non-canonical"
                }
            );
        }
        (Err(_), Ok(d)) => panic!(
            "PROPERTY VIOLATED: Policy::decode accepted branches that Policy::new refuses: {d:?}"
        ),
        (Err(CoreError::Invalid(_)), Err(_)) => {}
        (Err(e), Err(_)) => panic!("PROPERTY VIOLATED: Policy::new failed with {e}"),
    }
}

/// `KeyBundle::from_bytes` and the hybrid KEM public key on raw bytes.
pub fn keybundle_decode(data: &[u8]) {
    let (res, used) = alloc::measured(|| KeyBundle::from_bytes(data));
    alloc::check(
        "KeyBundle::from_bytes",
        data.len(),
        used,
        Bound::new(2, 64 * 1024),
    );
    match res {
        Ok(b) => {
            prop!(
                data.len() == KEY_BUNDLE_LEN,
                "a key bundle of another length decoded"
            );
            prop_eq!(b.to_bytes().as_slice(), data, "KeyBundle is not canonical");
            prop_eq!(
                b.key_id(),
                tagged(domains::KEY_BUNDLE, data),
                "key_id of a decoded bundle"
            );
            prop!(
                KeyBundle::from_bytes(&b.to_bytes()).ok().as_ref() == Some(&b),
                "KeyBundle does not round-trip"
            );
            // The release tooling reads the same bundle from hexadecimal text.
            let text = qubiqoin_update::public_key_text(&b);
            prop!(
                qubiqoin_update::parse_public_key_text(&text).as_ref() == Ok(&b),
                "public key text does not round-trip"
            );
            prop!(
                qubiqoin_update::fingerprint(&b).len() == 64,
                "fingerprint is not 64 characters"
            );
        }
        Err(_) => {
            // What the text reader accepts, the binary reader accepts.
            prop!(
                qubiqoin_update::parse_public_key_text(&hex::encode(data)).is_err(),
                "parse_public_key_text accepted bytes KeyBundle::from_bytes refuses"
            );
        }
    }
    if let Ok(pk) = qubiqoin_crypto::kem::PublicKey::from_bytes(data) {
        prop_eq!(
            pk.to_bytes().as_slice(),
            data,
            "KEM public key is not canonical"
        );
    }
    // The text form: any text.
    let _ = qubiqoin_update::parse_public_key_text(&String::from_utf8_lossy(data));
}
