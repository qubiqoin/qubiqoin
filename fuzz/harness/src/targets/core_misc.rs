//! `qubiqoin-core`: addresses (section 7), Q-ID names (section 9), compact
//! filters (section 11), the header MMR, and share and payout structures.

use super::common::{EmptyView, Gen, text};
use crate::alloc::{self, Bound};
use crate::{prop, prop_eq};
use qubiqoin_core::address::{
    Address, bech32m_decode, bech32m_encode, convert_bits, qid_display, qid_parse,
};
use qubiqoin_core::codec::Reader;
use qubiqoin_core::consensus::{ShareContext, check_share_context};
use qubiqoin_core::filter::{
    FILTER_M, FILTER_P, Filter, build_filter, filter_hash, filter_key, filter_matches,
    name_element, siphash24,
};
use qubiqoin_core::mmr::{self, MemMmr, MmrNode, MmrProof};
use qubiqoin_core::names::{NameRecord, is_valid_name, name_fee_for_len, registration_commit_hash};
use qubiqoin_core::params::{MAX_PAYOUTS_PER_BLOCK, NAME_MAX_LEN, NAME_MIN_LEN};
use qubiqoin_core::reward::{
    Account, Payout, mul_div, payout_digest, payout_outpoint, share_difficulty, share_root,
};
use qubiqoin_core::tx::{NameOp, TxOut};
use qubiqoin_core::types::{BlockHeader, HEADER_LEN};
use qubiqoin_core::{Hash32, Network};

// ---- Addresses ----

/// `Address::decode`, Bech32m and bit regrouping on arbitrary text.
pub fn address_parse(data: &[u8]) {
    let s = text(data);
    let (res, used) = alloc::measured(|| Address::decode(&s));
    alloc::check("Address::decode", s.len(), used, Bound::new(8, 1024));
    if let Ok(a) = res {
        // Bech32m allows one case throughout; the canonical text is lower case.
        let canonical = a.encode();
        prop!(
            canonical == s.to_ascii_lowercase(),
            "Address::decode accepted {s:?} but the address encodes as {canonical:?}"
        );
        prop!(
            s == canonical || s == canonical.to_ascii_uppercase(),
            "an address in mixed case decoded"
        );
        prop!(
            Address::decode(&canonical) == Ok(a),
            "address does not round-trip"
        );
        prop!(s.parse::<Address>() == Ok(a), "FromStr and decode disagree");
        prop!(a.to_string() == canonical, "Display and encode disagree");
        for n in Network::ALL {
            prop!(
                Address::decode_for(n, &s).is_ok() == (n == a.network),
                "decode_for accepted an address of another network"
            );
        }
    } else {
        for n in Network::ALL {
            prop!(
                Address::decode_for(n, &s).is_err(),
                "decode_for accepted what decode refuses"
            );
        }
    }
    if let Ok((hrp, values)) = bech32m_decode(&s) {
        prop!(
            values.iter().all(|v| *v < 32),
            "bech32m data value out of range"
        );
        match bech32m_encode(&hrp, &values) {
            Ok(again) => prop!(
                again == s.to_ascii_lowercase(),
                "bech32m does not round-trip: {s:?} -> {again:?}"
            ),
            Err(e) => panic!(
                "PROPERTY VIOLATED: bech32m_decode accepted what bech32m_encode refuses: {e}"
            ),
        }
        if let Ok(bytes) = convert_bits(&values, 5, 8, false) {
            prop!(
                convert_bits(&bytes, 8, 5, true).ok().as_deref() == Some(values.as_slice()),
                "convert_bits does not round-trip"
            );
        }
    }
    // Bit regrouping on raw bytes, every group size.
    let from = u32::from(data.first().copied().unwrap_or(8) % 10);
    let to = u32::from(data.get(1).copied().unwrap_or(5) % 10);
    let body = data.get(2..).unwrap_or(&[]);
    for pad in [false, true] {
        let _ = convert_bits(body, from, to, pad);
    }

    // Structured: every commitment has one address per network, and the
    // checksum detects every change of up to four characters.
    let mut g = Gen::new(data);
    let network = Network::ALL
        .get(g.range(0, 2))
        .copied()
        .unwrap_or(Network::Devnet);
    let a = Address::new(network, g.hash());
    let enc = a.encode();
    prop!(
        Address::decode(&enc) == Ok(a),
        "decode(encode(address)) != address"
    );
    prop!(
        Address::decode(&enc.to_ascii_uppercase()) == Ok(a),
        "the upper-case form of an address does not decode"
    );
    let hrp_len = network.params().address_hrp.len();
    let mut chars: Vec<u8> = enc.clone().into_bytes();
    const CHARSET: &[u8; 32] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";
    let changes = g.range(1, 4);
    let mut touched: Vec<usize> = Vec::new();
    for _ in 0..changes {
        let pos = g.range(hrp_len + 1, chars.len() - 1);
        if touched.contains(&pos) {
            continue;
        }
        touched.push(pos);
        let old = chars.get(pos).copied().unwrap_or(b'q');
        let mut new = CHARSET.get(g.range(0, 31)).copied().unwrap_or(b'q');
        if new == old {
            new = if old == b'q' { b'p' } else { b'q' };
        }
        if let Some(c) = chars.get_mut(pos) {
            *c = new;
        }
    }
    let damaged = String::from_utf8(chars).unwrap_or_default();
    prop!(
        Address::decode(&damaged).is_err(),
        "an address with {} changed characters decoded: {enc} -> {damaged}",
        touched.len()
    );
}

// ---- Names ----

/// Section 9.1, written again: 3 to 32 bytes of `a-z`, `0-9`, `-`; no `-`
/// at either end; no `--`.
fn name_rule(name: &[u8]) -> bool {
    if name.len() < 3 || name.len() > 32 {
        return false;
    }
    let mut prev_hyphen = true; // a hyphen may not start the name
    for (i, c) in name.iter().enumerate() {
        let hyphen = *c == b'-';
        let ok = matches!(*c, b'a'..=b'z' | b'0'..=b'9') || hyphen;
        if !ok || (hyphen && (prev_hyphen || i + 1 == name.len())) {
            return false;
        }
        prev_hyphen = hyphen;
    }
    true
}

/// Q-ID name parsing in every place a name is read.
pub fn qid_names(data: &[u8]) {
    let valid = is_valid_name(data);
    prop!(
        valid == name_rule(data),
        "is_valid_name({:?}) = {valid} disagrees with section 9.1",
        String::from_utf8_lossy(data)
    );
    prop!(
        !valid || (NAME_MIN_LEN..=NAME_MAX_LEN).contains(&data.len()),
        "a name outside the length bounds is valid"
    );
    let s = text(data);
    let parsed = qid_parse(&s);
    match &parsed {
        Ok(name) => {
            prop!(is_valid_name(name), "qid_parse returned a malformed name");
            prop!(
                qid_display(name).as_deref() == Ok(s.as_str()),
                "qid_parse accepted {s:?}, which is not the displayed form of its name"
            );
        }
        Err(_) => {
            if let Some(bare) = s.strip_suffix(".q") {
                prop!(
                    !is_valid_name(bare.as_bytes()),
                    "qid_parse refused a valid name"
                );
            }
        }
    }
    // The node's REST path form: `name` or `name.q`.
    let rest = qubiqoind::rest::parse_name(&s);
    if let Ok(name) = &parsed {
        prop!(
            rest.as_ref().ok() == Some(name),
            "the node and the core parse {s:?} differently"
        );
    }
    if let Ok(name) = &rest {
        prop!(is_valid_name(name), "the node accepted a malformed name");
        prop!(
            s.as_bytes() == name.as_slice() || s.as_bytes() == [name.as_slice(), b".q"].concat(),
            "the node read {s:?} as another name"
        );
    }
    match qid_display(data) {
        Ok(shown) => {
            prop!(valid, "qid_display accepted a malformed name");
            prop!(
                qid_parse(&shown).as_deref() == Ok(data),
                "qid_display does not round-trip"
            );
        }
        Err(_) => prop!(!valid, "qid_display refused a valid name"),
    }
    // A NAME output with this name decodes exactly when the name is valid.
    let out = TxOut::Name {
        value: 1,
        commitment: [1; 32],
        op: NameOp::Update,
        name: data.to_vec(),
        target: [2; 32],
    };
    if data.len() <= 255 {
        let decoded = TxOut::from_bytes(&out.to_bytes());
        prop!(
            decoded.is_ok() == valid,
            "the output decoder and is_valid_name disagree about {:?}",
            String::from_utf8_lossy(data)
        );
    }
    let _ = name_fee_for_len(data.len());
    let _ = name_element(data);
    let _ = registration_commit_hash(data, &[3; 32], &[4; 32], &[5; 32], &[6; 32]);
    // The stored record of a name.
    if let Some(rec) = NameRecord::from_bytes(data) {
        prop_eq!(
            rec.to_bytes().as_slice(),
            data,
            "NameRecord is not canonical"
        );
        prop!(
            rec.is_live(rec.expiry, 0) && rec.is_active(rec.expiry),
            "a record is active at its expiry"
        );
        let _ = rec.is_live(u64::MAX, u64::MAX);
    } else {
        prop!(data.len() != 52, "a 52-byte name record did not decode");
    }
}

// ---- Compact filters ----

struct BitWriter {
    out: Vec<u8>,
    used: u32,
}

impl BitWriter {
    fn bit(&mut self, b: bool) {
        if self.used == 0 {
            self.out.push(0);
        }
        if b && let Some(last) = self.out.last_mut() {
            *last |= 0x80 >> self.used;
        }
        self.used = (self.used + 1) % 8;
    }
}

/// The filter encoding of section 11, written again from the specification.
fn encode_filter(values: &[u64]) -> Vec<u8> {
    let mut bw = BitWriter {
        out: (values.len() as u32).to_le_bytes().to_vec(),
        used: 0,
    };
    let mut last = 0u64;
    for v in values {
        let delta = v - last;
        last = *v;
        for _ in 0..(delta >> FILTER_P) {
            bw.bit(true);
        }
        bw.bit(false);
        for i in (0..FILTER_P).rev() {
            bw.bit((delta >> i) & 1 == 1);
        }
    }
    bw.out
}

/// A decoded filter holds one `u64` per element; an element takes at least
/// 20 bits on the wire.
pub const FILTER_ALLOC: Bound = Bound::new(4, 1024);

/// `Filter::decode` and matching on raw bytes, and filters built from
/// elements.
pub fn filter_decode(data: &[u8]) {
    let (res, used) = alloc::measured(|| Filter::decode(data));
    alloc::check("Filter::decode", data.len(), used, FILTER_ALLOC);
    let prev = [0x5a; 32];
    let probe = [0xa5; 32];
    match &res {
        Ok(f) => {
            let values = f.values();
            prop!(
                f.len() as usize == values.len(),
                "Filter::len is not the number of values"
            );
            prop!(f.is_empty() == values.is_empty(), "Filter::is_empty");
            prop!(
                values.windows(2).all(|w| w[0] <= w[1]),
                "filter values are not ascending"
            );
            let range = u64::from(f.len()) * FILTER_M;
            prop!(
                values.iter().all(|v| *v < range),
                "a filter value outside 0..N*M decoded"
            );
            prop_eq!(
                encode_filter(values).as_slice(),
                data,
                "Filter::decode accepted a non-canonical encoding of its values"
            );
            let m = filter_matches(data, &prev, 7, &probe);
            prop!(
                m == Ok(f.matches(&prev, 7, &probe)),
                "filter_matches and Filter::matches disagree"
            );
            prop!(
                f.matches_any(&prev, 7, &[probe, probe]) == f.matches(&prev, 7, &probe),
                "matches_any and matches disagree"
            );
            prop!(!f.matches_any(&prev, 7, &[]), "an empty watch list matched");
        }
        Err(_) => {
            prop!(
                filter_matches(data, &prev, 7, &probe).is_err(),
                "filter_matches accepted what Filter::decode refuses"
            );
        }
    }
    let _ = filter_hash(data);

    // Structured: a filter built from elements decodes, is canonical, and
    // matches every one of its elements.
    let mut g = Gen::new(data);
    let height = g.u64();
    let prev = g.hash();
    let n = g.range(0, 48);
    let mut elements: Vec<Hash32> = (0..n)
        .map(|_| {
            let mut e = [0u8; 32];
            e[0] = g.u8();
            e[1] = g.u8() % 4;
            e
        })
        .collect();
    if n >= 2 && g.bool() {
        // A duplicate: it must not be counted twice.
        elements.push(elements[0]);
    }
    let built = build_filter(&prev, height, &elements);
    let mut unique = elements.clone();
    unique.sort_unstable();
    unique.dedup();
    match Filter::decode(&built) {
        Ok(f) => {
            prop!(
                f.len() as usize == unique.len(),
                "a built filter counts {} of {} elements",
                f.len(),
                unique.len()
            );
            prop_eq!(
                encode_filter(f.values()),
                built,
                "build_filter is not the specified encoding"
            );
            for e in &elements {
                prop!(
                    f.matches(&prev, height, e),
                    "a built filter does not match its own element"
                );
            }
            // The values are the specified hash of the elements.
            let key = filter_key(&prev, height);
            let range = unique.len() as u64 * FILTER_M;
            let mut want: Vec<u64> = unique
                .iter()
                .map(|e| ((u128::from(siphash24(&key, e)) * u128::from(range)) >> 64) as u64)
                .collect();
            want.sort_unstable();
            prop_eq!(
                f.values(),
                want.as_slice(),
                "filter values are not the hashed elements"
            );
        }
        Err(e) => panic!("PROPERTY VIOLATED: build_filter made a filter that does not decode: {e}"),
    }
}

// ---- MMR ----

fn node_from(g: &mut Gen) -> MmrNode {
    MmrNode {
        hash: g.hash(),
        work: match g.range(0, 3) {
            0 => u128::MAX,
            1 => 0,
            _ => u128::from(g.u64()),
        },
    }
}

/// MMR inclusion proofs: built ones verify and say the right work, changed
/// ones do not verify, arbitrary ones never panic.
pub fn mmr_proof(data: &[u8]) {
    let mut g = Gen::new(data);
    // An MMR of 1..=40 leaves with chosen difficulties.
    let n = g.range(1, 40) as u64;
    let mut m = MemMmr::default();
    let mut leaves: Vec<MmrNode> = Vec::with_capacity(n as usize);
    for i in 0..n {
        let mut h = [0u8; 32];
        h[..8].copy_from_slice(&i.to_le_bytes());
        h[8] = g.u8();
        let difficulty = match g.range(0, 7) {
            0 => u128::MAX / 2,
            1 => 0,
            _ => u128::from(g.u32()) + 1,
        };
        let leaf = MmrNode::leaf(&h, difficulty);
        m.push(leaf);
        leaves.push(leaf);
    }
    let root = m.root();
    prop!(m.nodes.len() as u64 == mmr::node_count(n), "node_count");
    let peaks: Vec<MmrNode> = mmr::peaks(n)
        .iter()
        .filter_map(|(pos, _, _)| m.nodes.get(*pos as usize).copied())
        .collect();
    prop_eq!(
        mmr::root_from_peaks(&peaks, n),
        root,
        "root_from_peaks != root"
    );
    let index = g.range(0, n as usize - 1) as u64;
    let leaf = leaves.get(index as usize).copied().unwrap_or(MmrNode {
        hash: [0; 32],
        work: 0,
    });
    let proof = match mmr::prove(&m, n, index) {
        Some(p) => p,
        None => panic!("PROPERTY VIOLATED: no proof for leaf {index} of {n}"),
    };
    prop!(
        mmr::prove(&m, n, n).is_none(),
        "a proof for a leaf beyond the end"
    );
    let before: u128 = leaves
        .iter()
        .take(index as usize)
        .fold(0u128, |a, l| a.saturating_add(l.work));
    let total: u128 = leaves.iter().fold(0u128, |a, l| a.saturating_add(l.work));
    match mmr::verify_work(&root, &leaf, &proof) {
        Some((b, t)) => {
            // Saturating sums are not associative at the limit; compare
            // only when nothing saturated.
            if total < u128::MAX {
                prop!(
                    b == before && t == total,
                    "verify_work returned ({b}, {t}), the leaves sum to ({before}, {total})"
                );
            }
        }
        None => {
            panic!("PROPERTY VIOLATED: a built MMR proof does not verify (leaf {index} of {n})")
        }
    }
    prop!(
        mmr::verify(&root, &leaf, &proof),
        "verify and verify_work disagree"
    );
    // The JSON form.
    let json = serde_json::to_string(&proof).expect("proof to JSON");
    let back: Result<MmrProof, _> = serde_json::from_str(&json);
    prop!(
        back.ok().as_ref() == Some(&proof),
        "MmrProof does not round-trip through JSON"
    );

    // One change anywhere: the proof no longer verifies for this leaf.
    let mut changed = proof.clone();
    let mut other_leaf = leaf;
    let what = g.range(0, 6);
    let mut is_change = true;
    match what {
        0 => changed.leaves = changed.leaves.wrapping_add(1 + u64::from(g.u8())),
        1 => changed.leaf_index = changed.leaf_index.wrapping_add(1 + u64::from(g.u8() % 8)),
        2 => changed.peak_index = changed.peak_index.wrapping_add(1 + u32::from(g.u8() % 4)),
        3 => {
            let i = g.range(0, changed.siblings.len().max(1) - 1);
            match changed.siblings.get_mut(i) {
                Some(s) => s.hash[0] ^= 1,
                None => is_change = false,
            }
        }
        4 => {
            // A peak other than the leaf's own (that one is a placeholder).
            let pi = changed.peak_index as usize;
            let i = g.range(0, changed.peaks.len().max(1) - 1);
            match changed.peaks.get_mut(i) {
                Some(p) if i != pi => p.work = p.work.wrapping_add(1),
                _ => is_change = false,
            }
        }
        5 => other_leaf.work = other_leaf.work.wrapping_add(1),
        _ => other_leaf.hash[31] ^= 0x80,
    }
    // Sums of work saturate at 2^128 - 1 (`MmrNode::parent`); a root over
    // saturated work no longer tells two work values apart. No chain can
    // hold that much work, so the property is asserted below it.
    if is_change && total < u128::MAX / 4 {
        prop!(
            !mmr::verify(&root, &other_leaf, &changed),
            "a changed MMR proof still verifies (change {what}, leaf {index} of {n})"
        );
    }

    // An arbitrary proof against an arbitrary root: never a panic.
    let arbitrary = MmrProof {
        leaves: match g.range(0, 3) {
            0 => u64::MAX,
            1 => 0,
            _ => g.u64(),
        },
        leaf_index: g.u64(),
        siblings: (0..g.range(0, 70)).map(|_| node_from(&mut g)).collect(),
        peaks: (0..g.range(0, 70)).map(|_| node_from(&mut g)).collect(),
        peak_index: g.u32() % 80,
    };
    let any_root = g.hash();
    let any_leaf = node_from(&mut g);
    if let Some((b, t)) = mmr::verify_work(&any_root, &any_leaf, &arbitrary) {
        prop!(b <= t, "work before the leaf exceeds the total work");
    }
    let _ = mmr::peaks(arbitrary.leaves);
    let _ = mmr::node_count(arbitrary.leaves);
    let _ = mmr::leaf_pos(arbitrary.leaf_index);

    // Proofs as JSON from a server, and nodes as bytes.
    let (res, used) = alloc::measured(|| serde_json::from_slice::<MmrProof>(data));
    alloc::check("MmrProof from JSON", data.len(), used, Bound::new(8, 4096));
    if let Ok(p) = res {
        let _ = mmr::verify_work(&any_root, &any_leaf, &p);
        let _ = mmr::verify_work(&root, &leaf, &p);
    }
    if let Some(node) = MmrNode::from_bytes(data) {
        prop_eq!(node.to_bytes().as_slice(), data, "MmrNode is not canonical");
    }
}

// ---- Shares and payouts ----

/// Share and payout structures: accounts, payout lists, share lists, the
/// reward arithmetic.
pub fn share_payout(data: &[u8]) {
    if let Some(a) = Account::from_bytes(data) {
        prop_eq!(a.to_bytes().as_slice(), data, "Account is not canonical");
        prop!(
            a.due_height(u64::MAX) == u64::MAX || a.since == 0,
            "due_height wrapped"
        );
    } else {
        prop!(data.len() != 16, "a 16-byte account did not decode");
    }
    let mut g = Gen::new(data);
    // Reward arithmetic.
    let a = g.u64();
    let b = g.u128() >> g.range(0, 127);
    let c = g.u128() >> g.range(0, 127);
    let q = mul_div(a, b, c);
    if c == 0 {
        prop!(q == 0, "mul_div by zero is not zero");
    } else if b < (1 << 63) && c < (1 << 63) {
        prop!(
            q == u128::from(a) * b / c,
            "mul_div is not exact for small operands"
        );
    } else if b <= c {
        prop!(q <= u128::from(a), "mul_div(a, b, c) > a although b <= c");
    }
    let d = g.u128();
    let sd = share_difficulty(d);
    prop!(sd >= 1 && sd <= d.max(1), "share_difficulty out of range");

    // Payout lists: the digest binds every field and the count.
    let n = g.range(0, MAX_PAYOUTS_PER_BLOCK + 2);
    let payouts: Vec<Payout> = (0..n)
        .map(|_| Payout {
            owner: g.hash(),
            value: g.u64(),
        })
        .collect();
    let digest = payout_digest(&payouts);
    let mut header = super::core_block::gen_header(&mut g);
    header.payout_digest = digest;
    let verified = qubiqoin_light::verify::verify_payouts(&header, &payouts);
    match &verified {
        Ok(list) => {
            prop!(
                payouts.len() <= MAX_PAYOUTS_PER_BLOCK,
                "more payouts than a block can make verified"
            );
            prop!(
                list.len() == payouts.len(),
                "verify_payouts dropped a payout"
            );
            for (j, (outpoint, p)) in list.iter().enumerate() {
                prop!(
                    payouts.get(j) == Some(p),
                    "verify_payouts reordered the payouts"
                );
                prop!(
                    *outpoint == payout_outpoint(&header.prev, header.height, j as u32),
                    "payout outpoint"
                );
            }
        }
        Err(_) => prop!(
            payouts.len() > MAX_PAYOUTS_PER_BLOCK,
            "the committed payouts do not verify"
        ),
    }
    if let Some(first) = payouts.first() {
        let mut other = payouts.clone();
        match g.range(0, 2) {
            0 => {
                other.pop();
            }
            1 => {
                if let Some(p) = other.first_mut() {
                    p.value = first.value.wrapping_add(1);
                }
            }
            _ => {
                if let Some(p) = other.first_mut() {
                    p.owner[0] ^= 1;
                }
            }
        }
        prop!(
            qubiqoin_light::verify::verify_payouts(&header, &other).is_err(),
            "changed payouts verify against the same digest"
        );
    }
    let json = serde_json::to_string(&payouts).expect("payouts to JSON");
    let back: Result<Vec<Payout>, _> = serde_json::from_str(&json);
    prop!(
        back.ok().as_ref() == Some(&payouts),
        "payouts do not round-trip through JSON"
    );
    let _ = serde_json::from_slice::<Vec<Payout>>(data);
    let _ = serde_json::from_slice::<Account>(data);

    // Share lists: the root binds the order and every header.
    let shares: Vec<BlockHeader> = (0..g.range(0, 4))
        .map(|_| super::core_block::gen_header(&mut g))
        .collect();
    let root = share_root(&shares);
    if shares.len() >= 2 {
        let mut swapped = shares.clone();
        swapped.swap(0, 1);
        if swapped != shares {
            prop!(
                share_root(&swapped) != root,
                "share_root does not bind the order"
            );
        }
    }
    // Shares as raw headers: as many as the input holds.
    let mut r = Reader::new(data);
    let mut parsed = Vec::new();
    while r.remaining() >= HEADER_LEN && parsed.len() < 8 {
        match BlockHeader::from_reader(&mut r) {
            Ok(h) => parsed.push(h),
            Err(_) => break,
        }
    }
    let history = [(1u64, 1u128)];
    for s in &parsed {
        let sc = ShareContext {
            height: s.height,
            prev: s.prev,
            difficulty: s.difficulty,
            block_hash: None,
            history: &history,
        };
        match check_share_context(&EmptyView, &sc, s) {
            Ok(weight) => prop!(weight == s.difficulty && s.height >= 1, "share weight"),
            Err(_) => prop!(
                s.height == 0 || !s.version_is_valid(),
                "a share on its own parent was refused"
            ),
        }
        let far = ShareContext {
            height: s.height.saturating_add(qubiqoin_core::params::SHARE_WINDOW),
            ..sc
        };
        if far.height > s.height {
            prop!(
                check_share_context(&EmptyView, &far, s).is_err(),
                "a share outside the inclusion window was accepted"
            );
        }
    }
    let _ = share_root(&parsed);
}
