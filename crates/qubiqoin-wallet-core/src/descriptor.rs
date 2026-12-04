//! Contract descriptors (`docs/spec/descriptors-and-recovery.md`).
//!
//! A descriptor is a short text that names a contract completely: the
//! network, the template, the key ids of the participants and the lock
//! values. From it anyone computes the same policy bytes and so the same
//! address. It ends in a checksum.
//!
//! ```text
//! dqbq:multi(2,<key>,<key>,<key>)#1a2b3c4d
//! ```
//!
//! A key is a key id (`H("Qubiqoin/keybundle/v1", KeyBundle)`) as 64
//! lower-case hexadecimal characters. A descriptor holds no secret, but it
//! is the only way to find and spend a contract's outputs: the recovery
//! phrase alone does not bring a contract back.
//!
//! There is exactly one text for every descriptor: [`parse`] accepts only
//! what [`Descriptor::encode`] produces.

use crate::domains;
use crate::error::{Result, WalletError};
use qubiqoin_core::policy::{Branch, Policy};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_crypto::hash::tagged;

fn err<T>(m: impl Into<String>) -> Result<T> {
    Err(WalletError::Descriptor(m.into()))
}

/// When a time-locked branch opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// From this block height.
    Height(u64),
    /// Once the median time past reaches this Unix time.
    Time(u64),
}

/// When the heir of an inheritance can spend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delay {
    /// This many blocks after the output was created.
    Older(u32),
    /// From this block height.
    Height(u64),
}

/// A contract in terms of its standard template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Descriptor {
    /// One owner.
    Single { key: Hash32 },
    /// `k` of the keys (two or more keys, ascending).
    Multi { k: u8, keys: Vec<Hash32> },
    /// `k` of the keys (ascending), after a height or a time.
    Timelock {
        lock: Lock,
        k: u8,
        keys: Vec<Hash32>,
    },
    /// The owner at any time; the heir after a delay.
    Inherit {
        owner: Hash32,
        heir: Hash32,
        delay: Delay,
    },
    /// Two of buyer, seller and arbiter.
    Escrow {
        buyer: Hash32,
        seller: Hash32,
        arbiter: Hash32,
    },
    /// The recipient with the preimage of the hash lock; the owner from the
    /// refund height.
    Htlc {
        recipient: Hash32,
        owner: Hash32,
        hashlock: Hash32,
        refund_height: u64,
    },
    /// Any other canonical policy, as its bytes.
    Raw { policy: Vec<u8> },
}

fn hex32(s: &str) -> Result<Hash32> {
    if s.len() != 64
        || !s
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return err("a key is 64 lower-case hexadecimal characters");
    }
    hex::decode(s)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| WalletError::Descriptor("malformed key".into()))
}

/// A decimal number without sign, spaces or leading zeros.
fn number<T: core::str::FromStr + ToString>(s: &str) -> Result<T> {
    match s.parse::<T>() {
        Ok(v) if v.to_string() == s => Ok(v),
        _ => err("malformed number"),
    }
}

fn keys_text(keys: &[Hash32]) -> String {
    keys.iter().map(hex::encode).collect::<Vec<_>>().join(",")
}

fn ascending(keys: &[Hash32]) -> bool {
    keys.windows(2).all(|w| match w {
        [a, b] => a < b,
        _ => false,
    })
}

impl Descriptor {
    /// The name of the template.
    pub fn template(&self) -> &'static str {
        match self {
            Self::Single { .. } => "single",
            Self::Multi { .. } => "multi",
            Self::Timelock { .. } => "timelock",
            Self::Inherit { .. } => "inherit",
            Self::Escrow { .. } => "escrow",
            Self::Htlc { .. } => "htlc",
            Self::Raw { .. } => "raw",
        }
    }

    /// The text between the network prefix and the checksum.
    fn body(&self) -> String {
        match self {
            Self::Single { key } => format!("single({})", hex::encode(key)),
            Self::Multi { k, keys } => format!("multi({k},{})", keys_text(keys)),
            Self::Timelock { lock, k, keys } => {
                let lock = match lock {
                    Lock::Height(h) => format!("height={h}"),
                    Lock::Time(t) => format!("time={t}"),
                };
                format!("timelock({lock},{k},{})", keys_text(keys))
            }
            Self::Inherit { owner, heir, delay } => {
                let delay = match delay {
                    Delay::Older(n) => format!("older={n}"),
                    Delay::Height(h) => format!("height={h}"),
                };
                format!(
                    "inherit({},{},{delay})",
                    hex::encode(owner),
                    hex::encode(heir)
                )
            }
            Self::Escrow {
                buyer,
                seller,
                arbiter,
            } => format!(
                "escrow({},{},{})",
                hex::encode(buyer),
                hex::encode(seller),
                hex::encode(arbiter)
            ),
            Self::Htlc {
                recipient,
                owner,
                hashlock,
                refund_height,
            } => format!(
                "htlc({},{},{},{refund_height})",
                hex::encode(recipient),
                hex::encode(owner),
                hex::encode(hashlock)
            ),
            Self::Raw { policy } => format!("raw({})", hex::encode(policy)),
        }
    }

    /// The canonical text for `network`, with its checksum.
    pub fn encode(&self, network: Network) -> String {
        let text = format!("{}:{}", network.params().address_hrp, self.body());
        let sum = checksum(&text);
        format!("{text}#{sum}")
    }

    /// The policy this descriptor stands for. Fails when the values do not
    /// make a valid policy or are not in canonical form (for example keys
    /// of `multi` that are not ascending).
    pub fn policy(&self) -> Result<Policy> {
        let core = |r: qubiqoin_core::Result<Policy>| {
            r.map_err(|e| WalletError::Descriptor(format!("not a valid policy: {e}")))
        };
        match self {
            Self::Single { key } => core(Policy::single(*key)),
            Self::Multi { k, keys } => {
                if keys.len() < 2 {
                    return err("multi needs two or more keys; one key is single");
                }
                if !ascending(keys) {
                    return err("the keys of multi must be ascending and distinct");
                }
                core(Policy::multisig(*k, keys))
            }
            Self::Timelock { lock, k, keys } => {
                if !ascending(keys) {
                    return err("the keys of timelock must be ascending and distinct");
                }
                core(match lock {
                    Lock::Height(h) => Policy::timelock_height(*k, keys, *h),
                    Lock::Time(t) => Policy::timelock_time(*k, keys, *t),
                })
            }
            Self::Inherit { owner, heir, delay } => core(
                match delay {
                    Delay::Older(n) => Policy::inheritance(*owner, *heir, *n),
                    Delay::Height(h) => Policy::inheritance_at_height(*owner, *heir, *h),
                }
                .map(|i| i.policy),
            ),
            Self::Escrow {
                buyer,
                seller,
                arbiter,
            } => core(Policy::escrow(*buyer, *seller, *arbiter)),
            Self::Htlc {
                recipient,
                owner,
                hashlock,
                refund_height,
            } => {
                core(Policy::htlc(*recipient, *owner, *hashlock, *refund_height).map(|h| h.policy))
            }
            Self::Raw { policy } => core(Policy::decode(policy)),
        }
    }

    /// The descriptor of `policy`: the template it matches, or `raw`.
    /// (A 2-of-3 is reported as `multi`; `escrow` adds roles that a policy
    /// does not record.)
    pub fn from_policy(policy: &Policy) -> Self {
        let plain = |b: &Branch| {
            b.hashlock.is_none()
                && b.after_height.is_none()
                && b.after_time.is_none()
                && b.older.is_none()
        };
        let one = |b: &Branch| -> Option<Hash32> {
            (b.k == 1 && b.keys.len() == 1)
                .then(|| b.keys.first().copied())
                .flatten()
        };
        let raw = || Self::Raw {
            policy: policy.encode(),
        };
        match policy.branches() {
            [b] if plain(b) => match one(b) {
                Some(key) => Self::Single { key },
                None => Self::Multi {
                    k: b.k,
                    keys: b.keys.clone(),
                },
            },
            [b] if b.hashlock.is_none() && b.older.is_none() => {
                match (b.after_height, b.after_time) {
                    (Some(h), None) => Self::Timelock {
                        lock: Lock::Height(h),
                        k: b.k,
                        keys: b.keys.clone(),
                    },
                    (None, Some(t)) => Self::Timelock {
                        lock: Lock::Time(t),
                        k: b.k,
                        keys: b.keys.clone(),
                    },
                    _ => raw(),
                }
            }
            [x, y] => {
                let (Some(kx), Some(ky)) = (one(x), one(y)) else {
                    return raw();
                };
                // Which of the two is the unconditional branch, if any.
                let pair = if plain(x) {
                    Some((kx, ky, y))
                } else if plain(y) {
                    Some((ky, kx, x))
                } else {
                    None
                };
                if let Some((owner, heir, cond)) = pair {
                    if cond.hashlock.is_none() && cond.after_time.is_none() {
                        match (cond.older, cond.after_height) {
                            (Some(n), None) => {
                                return Self::Inherit {
                                    owner,
                                    heir,
                                    delay: Delay::Older(n),
                                };
                            }
                            (None, Some(h)) => {
                                return Self::Inherit {
                                    owner,
                                    heir,
                                    delay: Delay::Height(h),
                                };
                            }
                            _ => {}
                        }
                    }
                    return raw();
                }
                let claim_refund = |c: &Branch, r: &Branch| {
                    c.after_height.is_none()
                        && c.after_time.is_none()
                        && c.older.is_none()
                        && r.hashlock.is_none()
                        && r.after_time.is_none()
                        && r.older.is_none()
                };
                for (c, r, kc, kr) in [(x, y, kx, ky), (y, x, ky, kx)] {
                    if let (Some(hashlock), Some(refund_height)) = (c.hashlock, r.after_height)
                        && claim_refund(c, r)
                    {
                        return Self::Htlc {
                            recipient: kc,
                            owner: kr,
                            hashlock,
                            refund_height,
                        };
                    }
                }
                raw()
            }
            _ => raw(),
        }
    }

    /// The participants by role, for display.
    pub fn roles(&self) -> Vec<(&'static str, Hash32)> {
        match self {
            Self::Single { key } => vec![("owner", *key)],
            Self::Multi { keys, .. } | Self::Timelock { keys, .. } => {
                keys.iter().map(|k| ("signer", *k)).collect()
            }
            Self::Inherit { owner, heir, .. } => vec![("owner", *owner), ("heir", *heir)],
            Self::Escrow {
                buyer,
                seller,
                arbiter,
            } => vec![
                ("buyer", *buyer),
                ("seller", *seller),
                ("arbiter", *arbiter),
            ],
            Self::Htlc {
                recipient, owner, ..
            } => vec![("recipient", *recipient), ("owner", *owner)],
            Self::Raw { policy } => Policy::decode(policy)
                .map(|p| {
                    let mut keys: Vec<Hash32> =
                        p.branches().iter().flat_map(|b| b.keys.clone()).collect();
                    keys.sort_unstable();
                    keys.dedup();
                    keys.into_iter().map(|k| ("signer", k)).collect()
                })
                .unwrap_or_default(),
        }
    }
}

/// Eight lower-case hexadecimal characters: the first four bytes of
/// `H("Qubiqoin/descriptor/v1/checksum", text)`.
fn checksum(text: &str) -> String {
    hex::encode(&tagged(domains::DESCRIPTOR_CHECKSUM, text.as_bytes())[..4])
}

/// Parses a descriptor. Strict: the network prefix must be known, the
/// checksum must match, and the text must be exactly the canonical text of
/// the descriptor it describes (no spaces, no upper case, no leading
/// zeros, keys in order).
pub fn parse(text: &str) -> Result<(Network, Descriptor)> {
    let Some((head, sum)) = text.rsplit_once('#') else {
        return err("the checksum is missing");
    };
    if checksum(head) != sum {
        return err("checksum mismatch: the descriptor was mistyped or damaged");
    }
    let Some((hrp, body)) = head.split_once(':') else {
        return err("the network prefix is missing");
    };
    let Some(network) = Network::ALL
        .into_iter()
        .find(|n| n.params().address_hrp == hrp)
    else {
        return err("unknown network prefix");
    };
    let Some((template, args)) = body.strip_suffix(')').and_then(|b| b.split_once('(')) else {
        return err("malformed descriptor");
    };
    let a: Vec<&str> = args.split(',').collect();
    let keys = |parts: &[&str]| -> Result<Vec<Hash32>> { parts.iter().map(|p| hex32(p)).collect() };
    let d = match (template, a.as_slice()) {
        ("single", [key]) => Descriptor::Single { key: hex32(key)? },
        ("multi", [k, rest @ ..]) => Descriptor::Multi {
            k: number(k)?,
            keys: keys(rest)?,
        },
        ("timelock", [lock, k, rest @ ..]) => {
            let lock = match lock.split_once('=') {
                Some(("height", v)) => Lock::Height(number(v)?),
                Some(("time", v)) => Lock::Time(number(v)?),
                _ => return err("a timelock starts with height=N or time=N"),
            };
            Descriptor::Timelock {
                lock,
                k: number(k)?,
                keys: keys(rest)?,
            }
        }
        ("inherit", [owner, heir, delay]) => {
            let delay = match delay.split_once('=') {
                Some(("older", v)) => Delay::Older(number(v)?),
                Some(("height", v)) => Delay::Height(number(v)?),
                _ => return err("an inheritance ends with older=N or height=N"),
            };
            Descriptor::Inherit {
                owner: hex32(owner)?,
                heir: hex32(heir)?,
                delay,
            }
        }
        ("escrow", [buyer, seller, arbiter]) => Descriptor::Escrow {
            buyer: hex32(buyer)?,
            seller: hex32(seller)?,
            arbiter: hex32(arbiter)?,
        },
        ("htlc", [recipient, owner, hashlock, refund]) => Descriptor::Htlc {
            recipient: hex32(recipient)?,
            owner: hex32(owner)?,
            hashlock: hex32(hashlock)?,
            refund_height: number(refund)?,
        },
        ("raw", [policy]) => {
            if policy.bytes().any(|b| b.is_ascii_uppercase()) {
                return err("policy bytes are lower-case hexadecimal");
            }
            Descriptor::Raw {
                policy: hex::decode(policy)
                    .map_err(|_| WalletError::Descriptor("malformed policy bytes".into()))?,
            }
        }
        _ => return err("unknown template or wrong number of arguments"),
    };
    // The values must make a valid policy, and the text must be the one
    // canonical text of this descriptor.
    d.policy()?;
    if d.encode(network) != text {
        return err("the descriptor is not in canonical form");
    }
    Ok((network, d))
}

/// What stands in the way of spending through a branch right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocker {
    /// None of the branch's keys is this wallet's.
    NoOwnKey,
    /// This many more participants must sign.
    NeedCosigners { missing: u8 },
    /// The preimage of the hash lock is not known to this wallet.
    PreimageUnknown,
    /// Not before this block height.
    LockedUntilHeight(u64),
    /// Not before the median time past reaches this Unix time.
    LockedUntilTime(u64),
    /// The output must first reach this height (its relative lock).
    TooYoung { spendable_at: u64 },
}

/// One branch of a policy as a way to spend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpendPath {
    pub branch: u8,
    /// Authorizations needed (`k`) of this many keys (`n`).
    pub required: u8,
    pub keys: u8,
    /// Indexes of the branch's keys that are this wallet's.
    pub own_keys: Vec<u8>,
    pub needs_preimage: bool,
    pub after_height: Option<u64>,
    pub after_time: Option<u64>,
    pub older: Option<u32>,
    /// What is missing. Empty: this wallet can spend through the branch in
    /// the next block on its own.
    pub blockers: Vec<Blocker>,
}

impl SpendPath {
    /// The wallet can spend through this branch in the next block without
    /// anyone else.
    pub fn spendable_now(&self) -> bool {
        self.blockers.is_empty()
    }
    /// The wallet can give a signature for this branch (others may still be
    /// needed and a lock may still be closed).
    pub fn can_sign(&self) -> bool {
        !self.own_keys.is_empty()
    }
}

/// The chain position a spend is judged at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpendContext {
    /// Height of the block that would include the spend.
    pub height: u64,
    /// Median time past of that block's parent.
    pub mtp: u64,
    /// Height at which the output to spend was created, if it exists.
    pub created_height: Option<u64>,
}

/// Every branch of `policy` as a way to spend: which can be used now and
/// what is missing for the others.
pub fn spend_paths(
    policy: &Policy,
    is_own: &dyn Fn(&Hash32) -> bool,
    knows_preimage: &dyn Fn(&Hash32) -> bool,
    ctx: &SpendContext,
) -> Vec<SpendPath> {
    policy
        .branches()
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let own_keys: Vec<u8> = b
                .keys
                .iter()
                .enumerate()
                .filter(|(_, k)| is_own(k))
                .filter_map(|(j, _)| u8::try_from(j).ok())
                .collect();
            let mut blockers = Vec::new();
            if own_keys.is_empty() {
                blockers.push(Blocker::NoOwnKey);
            } else if own_keys.len() < b.k as usize {
                blockers.push(Blocker::NeedCosigners {
                    missing: b.k - own_keys.len() as u8,
                });
            }
            if let Some(lock) = &b.hashlock
                && !knows_preimage(lock)
            {
                blockers.push(Blocker::PreimageUnknown);
            }
            if let Some(h) = b.after_height
                && ctx.height < h
            {
                blockers.push(Blocker::LockedUntilHeight(h));
            }
            if let Some(t) = b.after_time
                && ctx.mtp < t
            {
                blockers.push(Blocker::LockedUntilTime(t));
            }
            if let (Some(older), Some(created)) = (b.older, ctx.created_height) {
                let spendable_at = created.saturating_add(u64::from(older));
                if ctx.height < spendable_at {
                    blockers.push(Blocker::TooYoung { spendable_at });
                }
            }
            SpendPath {
                branch: i as u8,
                required: b.k,
                keys: b.keys.len() as u8,
                own_keys,
                needs_preimage: b.hashlock.is_some(),
                after_height: b.after_height,
                after_time: b.after_time,
                older: b.older,
                blockers,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NET: Network = Network::Devnet;

    fn key(i: u8) -> Hash32 {
        [i; 32]
    }

    fn all_templates() -> Vec<Descriptor> {
        vec![
            Descriptor::Single { key: key(1) },
            Descriptor::Multi {
                k: 2,
                keys: vec![key(1), key(2), key(3)],
            },
            Descriptor::Timelock {
                lock: Lock::Height(500),
                k: 1,
                keys: vec![key(1)],
            },
            Descriptor::Timelock {
                lock: Lock::Time(1_800_000_000),
                k: 2,
                keys: vec![key(1), key(2)],
            },
            Descriptor::Inherit {
                owner: key(1),
                heir: key(2),
                delay: Delay::Older(1000),
            },
            Descriptor::Inherit {
                owner: key(2),
                heir: key(1),
                delay: Delay::Height(77),
            },
            Descriptor::Escrow {
                buyer: key(3),
                seller: key(1),
                arbiter: key(2),
            },
            Descriptor::Htlc {
                recipient: key(1),
                owner: key(2),
                hashlock: [0x55; 32],
                refund_height: 900,
            },
            Descriptor::Raw {
                policy: Policy::new(vec![
                    Branch::threshold(2, &[key(1), key(2)]),
                    Branch::threshold(1, &[key(3)])
                        .with_older(5)
                        .with_after_time(9),
                ])
                .unwrap()
                .encode(),
            },
        ]
    }

    #[test]
    fn every_template_round_trips_and_matches_core() {
        for d in all_templates() {
            let text = d.encode(NET);
            assert!(text.starts_with("dqbq:"), "{text}");
            assert!(text.starts_with(&format!("dqbq:{}(", d.template())));
            let (net, back) = parse(&text).unwrap();
            assert_eq!(net, NET);
            assert_eq!(back, d);
            assert_eq!(back.encode(NET), text);
            // The policy round-trips through its bytes.
            let policy = d.policy().unwrap();
            assert_eq!(Policy::decode(&policy.encode()).unwrap(), policy);
            assert!(!d.roles().is_empty());
        }
        // The policies are exactly core's standard templates.
        let t = all_templates();
        assert_eq!(t[0].policy().unwrap(), Policy::single(key(1)).unwrap());
        assert_eq!(
            t[1].policy().unwrap(),
            Policy::multisig(2, &[key(1), key(2), key(3)]).unwrap()
        );
        assert_eq!(
            t[2].policy().unwrap(),
            Policy::timelock_height(1, &[key(1)], 500).unwrap()
        );
        assert_eq!(
            t[3].policy().unwrap(),
            Policy::timelock_time(2, &[key(1), key(2)], 1_800_000_000).unwrap()
        );
        assert_eq!(
            t[4].policy().unwrap(),
            Policy::inheritance(key(1), key(2), 1000).unwrap().policy
        );
        assert_eq!(
            t[5].policy().unwrap(),
            Policy::inheritance_at_height(key(2), key(1), 77)
                .unwrap()
                .policy
        );
        assert_eq!(
            t[6].policy().unwrap(),
            Policy::escrow(key(3), key(1), key(2)).unwrap()
        );
        assert_eq!(
            t[7].policy().unwrap(),
            Policy::htlc(key(1), key(2), [0x55; 32], 900)
                .unwrap()
                .policy
        );
        // Escrow is a 2-of-3: the same address as the multisig of its keys.
        assert_eq!(
            t[6].policy().unwrap().commitment(),
            t[1].policy().unwrap().commitment()
        );
        // The exact text of one descriptor, so the format cannot drift.
        let k1 = "01".repeat(32);
        let single = Descriptor::Single { key: key(1) }.encode(NET);
        let (head, sum) = single.rsplit_once('#').unwrap();
        assert_eq!(head, format!("dqbq:single({k1})"));
        assert_eq!(sum.len(), 8);
        assert_eq!(
            sum,
            hex::encode(&tagged("Qubiqoin/descriptor/v1/checksum", head.as_bytes())[..4])
        );
        let htlc = t[7].encode(Network::Testnet);
        assert!(htlc.starts_with(&format!(
            "tqbq:htlc({k1},{},{},900)#",
            "02".repeat(32),
            "55".repeat(32)
        )));
    }

    #[test]
    fn from_policy_recognises_the_templates() {
        for d in all_templates() {
            let back = Descriptor::from_policy(&d.policy().unwrap());
            match &d {
                // Roles are not part of a policy.
                Descriptor::Escrow { .. } => assert_eq!(
                    back,
                    Descriptor::Multi {
                        k: 2,
                        keys: vec![key(1), key(2), key(3)]
                    }
                ),
                _ => assert_eq!(back, d),
            }
            assert_eq!(
                back.policy().unwrap().commitment(),
                d.policy().unwrap().commitment()
            );
        }
        // Anything else is raw.
        let odd = Policy::new(vec![
            Branch::threshold(1, &[key(1)]).with_hashlock([7; 32]),
            Branch::threshold(1, &[key(2)]).with_older(3),
        ])
        .unwrap();
        assert!(matches!(
            Descriptor::from_policy(&odd),
            Descriptor::Raw { .. }
        ));
    }

    #[test]
    fn parsing_is_strict() {
        let good = Descriptor::Multi {
            k: 2,
            keys: vec![key(1), key(2), key(3)],
        }
        .encode(NET);
        parse(&good).unwrap();
        let (head, _) = good.rsplit_once('#').unwrap();
        let resum = |head: &str| format!("{head}#{}", checksum(head));
        // Every single-character change is caught by the checksum.
        for at in 0..good.len() {
            let mut bytes = good.clone().into_bytes();
            bytes[at] = if bytes[at] == b'0' { b'1' } else { b'0' };
            let changed = String::from_utf8(bytes).unwrap();
            assert!(parse(&changed).is_err(), "position {at}");
        }
        assert!(parse(head).is_err(), "no checksum");
        assert!(parse(&format!(" {good}")).is_err());
        assert!(parse(&format!("{good} ")).is_err());
        assert!(parse(&good.to_uppercase()).is_err());
        // With a correct checksum, non-canonical or invalid texts are still
        // refused.
        let k = |i: u8| hex::encode(key(i));
        for bad in [
            // Keys out of order, repeated, upper case.
            format!("dqbq:multi(2,{},{},{})", k(2), k(1), k(3)),
            format!("dqbq:multi(2,{},{},{})", k(1), k(1), k(3)),
            format!("dqbq:multi(2,{},{})", k(1), k(0xab).to_uppercase()),
            // One key is single, not multi.
            format!("dqbq:multi(1,{})", k(1)),
            // Thresholds.
            format!("dqbq:multi(0,{},{})", k(1), k(2)),
            format!("dqbq:multi(3,{},{})", k(1), k(2)),
            format!("dqbq:multi(02,{},{})", k(1), k(2)),
            format!("dqbq:multi(+2,{},{})", k(1), k(2)),
            format!("dqbq:multi(2, {},{})", k(1), k(2)),
            // Locks of zero, unknown lock words, leading zeros.
            format!("dqbq:timelock(height=0,1,{})", k(1)),
            format!("dqbq:timelock(height=0500,1,{})", k(1)),
            format!("dqbq:timelock(depth=5,1,{})", k(1)),
            format!("dqbq:inherit({},{},older=0)", k(1), k(2)),
            format!("dqbq:inherit({},{},older=4294967296)", k(1), k(2)),
            format!("dqbq:inherit({},{})", k(1), k(2)),
            // Unknown template, wrong argument counts, unknown network.
            format!("dqbq:vault({})", k(1)),
            format!("dqbq:single({},{})", k(1), k(2)),
            format!("dqbq:escrow({},{})", k(1), k(2)),
            format!("xqbq:single({})", k(1)),
            format!("single({})", k(1)),
            format!("dqbq:single({}", k(1)),
            format!("dqbq:single{})", k(1)),
            // Short key.
            format!("dqbq:single({})", &k(1)[..62]),
            // Raw bytes that are not a canonical policy.
            "dqbq:raw(0100)".to_string(),
            "dqbq:raw(zz)".to_string(),
            "dqbq:raw()".to_string(),
        ] {
            let text = resum(&bad);
            assert!(parse(&text).is_err(), "{text}");
        }
        // The same descriptor on another network is another text.
        let other = Descriptor::Single { key: key(1) };
        let dev = other.encode(Network::Devnet);
        let test = other.encode(Network::Testnet);
        assert_ne!(dev, test);
        assert_eq!(parse(&test).unwrap().0, Network::Testnet);
        let swapped = dev.replacen("dqbq:", "tqbq:", 1);
        assert!(parse(&swapped).is_err(), "the checksum covers the network");
    }

    #[test]
    fn spend_paths_say_what_is_missing() {
        let own = |k: &Hash32| *k == key(1);
        let none = |_: &Hash32| false;
        let knows = |h: &Hash32| *h == [0x55; 32];
        let at = |height, mtp, created| SpendContext {
            height,
            mtp,
            created_height: created,
        };
        // Single owner.
        let p = Policy::single(key(1)).unwrap();
        let paths = spend_paths(&p, &own, &none, &at(10, 0, Some(5)));
        assert_eq!(paths.len(), 1);
        assert!(paths[0].spendable_now() && paths[0].can_sign());
        assert_eq!(paths[0].own_keys, vec![0]);
        let paths = spend_paths(&p, &none, &none, &at(10, 0, Some(5)));
        assert_eq!(paths[0].blockers, vec![Blocker::NoOwnKey]);
        assert!(!paths[0].can_sign());
        // 2-of-3 with one key of ours.
        let p = Policy::multisig(2, &[key(1), key(2), key(3)]).unwrap();
        let paths = spend_paths(&p, &own, &none, &at(10, 0, None));
        assert_eq!(
            paths[0].blockers,
            vec![Blocker::NeedCosigners { missing: 1 }]
        );
        assert!(paths[0].can_sign() && !paths[0].spendable_now());
        assert_eq!((paths[0].required, paths[0].keys), (2, 3));
        // Height lock, exactly at the boundary.
        let p = Policy::timelock_height(1, &[key(1)], 500).unwrap();
        assert_eq!(
            spend_paths(&p, &own, &none, &at(499, 0, None))[0].blockers,
            vec![Blocker::LockedUntilHeight(500)]
        );
        assert!(spend_paths(&p, &own, &none, &at(500, 0, None))[0].spendable_now());
        // Time lock against the median time past.
        let p = Policy::timelock_time(1, &[key(1)], 1_000).unwrap();
        assert_eq!(
            spend_paths(&p, &own, &none, &at(9, 999, None))[0].blockers,
            vec![Blocker::LockedUntilTime(1_000)]
        );
        assert!(spend_paths(&p, &own, &none, &at(9, 1_000, None))[0].spendable_now());
        // Inheritance: we are the heir; the output was created at 100.
        let inh = Policy::inheritance(key(2), key(1), 50).unwrap();
        let paths = spend_paths(&inh.policy, &own, &none, &at(149, 0, Some(100)));
        assert_eq!(
            paths[inh.owner_branch as usize].blockers,
            vec![Blocker::NoOwnKey]
        );
        assert_eq!(
            paths[inh.heir_branch as usize].blockers,
            vec![Blocker::TooYoung { spendable_at: 150 }]
        );
        let paths = spend_paths(&inh.policy, &own, &none, &at(150, 0, Some(100)));
        assert!(paths[inh.heir_branch as usize].spendable_now());
        assert_eq!(paths[inh.heir_branch as usize].older, Some(50));
        // HTLC: we are the recipient.
        let h = Policy::htlc(key(1), key(2), [0x55; 32], 900).unwrap();
        let paths = spend_paths(&h.policy, &own, &none, &at(10, 0, Some(5)));
        assert_eq!(
            paths[h.claim_branch as usize].blockers,
            vec![Blocker::PreimageUnknown]
        );
        assert!(paths[h.claim_branch as usize].needs_preimage);
        let paths = spend_paths(&h.policy, &own, &knows, &at(10, 0, Some(5)));
        assert!(paths[h.claim_branch as usize].spendable_now());
        assert_eq!(
            paths[h.refund_branch as usize].blockers,
            vec![Blocker::NoOwnKey, Blocker::LockedUntilHeight(900)]
        );
    }
}
