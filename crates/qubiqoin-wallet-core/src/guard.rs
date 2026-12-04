//! Transaction Guard v1: checks a wallet runs on a payment before the user
//! confirms it.
//!
//! Everything here is a pure function of its arguments and returns
//! structured [`Warning`]s. Nothing is shown, logged or decided here: a user
//! interface chooses how to present a warning and whether to require a
//! second confirmation. [`Warning::severity`] is advice for that choice.
//!
//! The functions always return the fully resolved address, so that the
//! interface can show it in full and never an abbreviation.

use crate::chain::{NameEvent, NameInfo};
use crate::error::{Result, WalletError};
use qubiqoin_core::address::Address;
use qubiqoin_core::tx::TxOut;
use qubiqoin_core::{Hash32, Network};
use serde::{Deserialize, Serialize};

/// Thresholds of the guard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardSettings {
    /// Warn when the fee exceeds this many parts per million of the amount.
    pub fee_share_ppm: u64,
    /// A change of a name's owner or target within this many blocks counts
    /// as recent.
    pub recent_name_change_blocks: u64,
    /// A name that expires within this many blocks counts as expiring soon.
    pub expiring_soon_blocks: u64,
    /// An address that shares at least this many leading and
    /// `poison_suffix` trailing characters with a known address, without
    /// being it, is reported as possible address poisoning.
    pub poison_prefix: usize,
    pub poison_suffix: usize,
}

impl Default for GuardSettings {
    fn default() -> Self {
        Self {
            // One percent.
            fee_share_ppm: 10_000,
            // About a day of blocks.
            recent_name_change_blocks: 1_440,
            // About a week of blocks.
            expiring_soon_blocks: 10_080,
            poison_prefix: 4,
            poison_suffix: 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum Severity {
    /// Worth showing.
    Info,
    /// Ask the user to look again.
    Caution,
    /// The payment is probably a mistake or an attack.
    Danger,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Warning {
    /// The address belongs to another network.
    NetworkMismatch { expected: Network, found: Network },
    /// The recipient is one of the wallet's own addresses.
    OwnAddress,
    /// The wallet never paid this address and it is not in the address book.
    NeverSeenBefore,
    /// The address looks like `resembles` (same beginning and end) but is a
    /// different address.
    AddressPoisoning {
        resembles: String,
        common_prefix: usize,
        common_suffix: usize,
    },
    /// The payment and its fee use the whole available balance.
    WholeBalance,
    /// The fee is a large share of the amount.
    HighFee {
        fee: u64,
        amount: u64,
        share_ppm: u64,
    },
    /// The name has no live record: it resolves to nothing.
    NameNotActive,
    /// The name expired and is in its grace period.
    NameInGrace { expiry: u64 },
    /// The name expires soon.
    NameExpiringSoon { expiry: u64, blocks_left: u64 },
    /// The name went to a new owner recently.
    NameOwnerChangedRecently { height: u64 },
    /// The address the name resolves to was changed recently.
    NameTargetChangedRecently { height: u64 },
    /// The name is easily confused with a name the wallet paid before.
    NameConfusable { with: String },
    /// The chain source keeps no name history, so recent changes of owner
    /// or target could not be checked.
    NameHistoryUnknown,
}

impl Warning {
    pub fn severity(&self) -> Severity {
        match self {
            Self::NetworkMismatch { .. }
            | Self::AddressPoisoning { .. }
            | Self::NameNotActive
            | Self::NameConfusable { .. } => Severity::Danger,
            Self::NameInGrace { .. }
            | Self::NameOwnerChangedRecently { .. }
            | Self::NameTargetChangedRecently { .. }
            | Self::WholeBalance
            | Self::HighFee { .. }
            | Self::OwnAddress => Severity::Caution,
            Self::NeverSeenBefore | Self::NameExpiringSoon { .. } | Self::NameHistoryUnknown => {
                Severity::Info
            }
        }
    }
}

/// What the guard found about a recipient given as an address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AddressReport {
    /// The address in its canonical lower-case form, complete.
    pub address: String,
    #[serde(with = "hex::serde")]
    pub commitment: Hash32,
    pub warnings: Vec<Warning>,
}

/// Length of the common beginning and of the common end of two strings.
fn common_ends(a: &str, b: &str) -> (usize, usize) {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let max_suffix = a.len().min(b.len()).saturating_sub(prefix);
    let suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count()
        .min(max_suffix);
    (prefix, suffix)
}

/// The part of an address that differs between addresses: everything after
/// the human-readable part, the separator and the program character.
fn variable_part(address: &str) -> Option<(&str, &str)> {
    let sep = address.rfind('1')?;
    let hrp = address.get(..sep)?;
    let rest = address.get(sep + 2..)?;
    Some((hrp, rest))
}

/// Checks a recipient given as an address.
///
/// * `own` says whether a commitment is the wallet's.
/// * `paid` are addresses the wallet paid before; `book` are the addresses
///   of the address book. Both in canonical form.
///
/// Fails only when `address` is not an address of any QUBIQOIN network.
pub fn check_address(
    address: &str,
    network: Network,
    own: &dyn Fn(&Hash32) -> bool,
    paid: &[&str],
    book: &[&str],
    settings: &GuardSettings,
) -> Result<AddressReport> {
    let decoded = Address::decode(address)
        .map_err(|e| WalletError::Invalid(format!("not a QUBIQOIN address: {e}")))?;
    let canonical = decoded.encode();
    let mut warnings = Vec::new();
    if decoded.network != network {
        warnings.push(Warning::NetworkMismatch {
            expected: network,
            found: decoded.network,
        });
    }
    if own(&decoded.commitment) {
        warnings.push(Warning::OwnAddress);
    }
    let known = |a: &str| paid.contains(&a) || book.contains(&a);
    if !known(&canonical) {
        if !own(&decoded.commitment) {
            warnings.push(Warning::NeverSeenBefore);
        }
        // Look-alikes of addresses the user knows.
        let mut seen: Vec<&str> = Vec::new();
        for reference in book.iter().chain(paid.iter()) {
            if *reference == canonical || seen.contains(reference) {
                continue;
            }
            seen.push(reference);
            let (Some((hrp_a, a)), Some((hrp_b, b))) =
                (variable_part(&canonical), variable_part(reference))
            else {
                continue;
            };
            if hrp_a != hrp_b {
                continue;
            }
            let (prefix, suffix) = common_ends(a, b);
            if prefix >= settings.poison_prefix && suffix >= settings.poison_suffix {
                warnings.push(Warning::AddressPoisoning {
                    resembles: (*reference).to_string(),
                    common_prefix: prefix,
                    common_suffix: suffix,
                });
            }
        }
    }
    Ok(AddressReport {
        address: canonical,
        commitment: decoded.commitment,
        warnings,
    })
}

/// Checks the amount and fee of a payment against the available balance.
pub fn check_amount(
    amount: u64,
    fee: u64,
    available: u64,
    settings: &GuardSettings,
) -> Vec<Warning> {
    let mut warnings = Vec::new();
    if available > 0 && amount.saturating_add(fee) >= available {
        warnings.push(Warning::WholeBalance);
    }
    let share_ppm = if amount == 0 {
        u64::MAX
    } else {
        u64::try_from(u128::from(fee) * 1_000_000 / u128::from(amount)).unwrap_or(u64::MAX)
    };
    if fee > 0 && share_ppm > settings.fee_share_ppm {
        warnings.push(Warning::HighFee {
            fee,
            amount,
            share_ppm,
        });
    }
    warnings
}

/// What the guard found about a recipient given as a Q-ID name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NameReport {
    pub name: String,
    /// The commitment the name resolves to, when it has a live record.
    pub target: Option<Hash32>,
    /// The owner of the name.
    pub owner: Option<Hash32>,
    pub warnings: Vec<Warning>,
}

/// The form of a name under which look-alikes collapse: `0` reads as `o`,
/// `1` and `i` as `l`, `rn` as `m`, `vv` as `w`, and hyphens are dropped.
pub fn confusable_skeleton(name: &str) -> String {
    let mapped: String = name
        .chars()
        .filter(|c| *c != '-')
        .map(|c| match c {
            '0' => 'o',
            '1' | 'i' => 'l',
            other => other,
        })
        .collect();
    mapped.replace("rn", "m").replace("vv", "w")
}

/// Whether two different names are easily taken for one another.
pub fn names_confusable(a: &str, b: &str) -> bool {
    a != b && confusable_skeleton(a) == confusable_skeleton(b)
}

/// Checks a recipient given as a Q-ID name.
///
/// * `info` is the record of the name, if it has one.
/// * `history` is the name's history, newest first, if the source has it.
/// * `tip_height` is the height of the wallet's view; a payment made now is
///   in block `tip_height + 1` at the earliest.
/// * `grace` is the network's grace period.
/// * `paid_names` are names the wallet paid before.
pub fn check_name(
    name: &str,
    info: Option<&NameInfo>,
    history: Option<&[NameEvent]>,
    tip_height: u64,
    grace: u64,
    paid_names: &[&str],
    settings: &GuardSettings,
) -> NameReport {
    let mut report = NameReport {
        name: name.to_string(),
        target: None,
        owner: None,
        warnings: Vec::new(),
    };
    for other in paid_names {
        if names_confusable(name, other) {
            report.warnings.push(Warning::NameConfusable {
                with: (*other).to_string(),
            });
        }
    }
    let next = tip_height.saturating_add(1);
    let live = info.and_then(|i| match &i.output {
        TxOut::Name {
            name: n,
            commitment,
            target,
            ..
        } if n.as_slice() == name.as_bytes() && i.record.is_live(next, grace) => {
            Some((i.record, *commitment, *target))
        }
        _ => None,
    });
    let Some((record, owner, target)) = live else {
        report.warnings.push(Warning::NameNotActive);
        return report;
    };
    report.target = Some(target);
    report.owner = Some(owner);
    if !record.is_active(next) {
        report.warnings.push(Warning::NameInGrace {
            expiry: record.expiry,
        });
    } else {
        let blocks_left = record.expiry - next;
        if blocks_left < settings.expiring_soon_blocks {
            report.warnings.push(Warning::NameExpiringSoon {
                expiry: record.expiry,
                blocks_left,
            });
        }
    }
    match history {
        None => report.warnings.push(Warning::NameHistoryUnknown),
        Some(events) => {
            let recent = |height: u64| {
                tip_height.saturating_sub(height) < settings.recent_name_change_blocks
            };
            // Newest first: compare each event with the one before it.
            let mut owner_change = None;
            let mut target_change = None;
            for pair in events.windows(2) {
                let [newer, older] = pair else { continue };
                if owner_change.is_none() && newer.owner != older.owner {
                    owner_change = Some(newer.height);
                }
                if target_change.is_none() && newer.target != older.target {
                    target_change = Some(newer.height);
                }
            }
            if let Some(height) = owner_change.filter(|h| recent(*h)) {
                report
                    .warnings
                    .push(Warning::NameOwnerChangedRecently { height });
            }
            if let Some(height) = target_change.filter(|h| recent(*h)) {
                report
                    .warnings
                    .push(Warning::NameTargetChangedRecently { height });
            }
        }
    }
    report
}

/// The guard's findings for one payment of a wallet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PaymentCheck {
    /// The address the payment goes to, complete, in canonical form.
    pub address: String,
    #[serde(with = "hex::serde")]
    pub commitment: Hash32,
    /// The Q-ID name the recipient was given as, without `.q`.
    pub name: Option<String>,
    pub warnings: Vec<Warning>,
}

impl PaymentCheck {
    /// The most serious warning, if there is any.
    pub fn worst(&self) -> Option<Severity> {
        self.warnings.iter().map(Warning::severity).max()
    }
}

impl crate::wallet::Wallet {
    /// Runs the guard on a payment of `amount` (with `fee`) to `recipient`,
    /// an address or a Q-ID name written `name.q`. This only gathers the
    /// arguments of the pure functions of this module from the wallet and
    /// the chain source.
    ///
    /// A name without a live record resolves to nothing and is an error.
    pub fn check_payment(
        &self,
        recipient: &str,
        amount: u64,
        fee: u64,
        source: &dyn crate::chain::ChainSource,
    ) -> Result<PaymentCheck> {
        let state = self.state();
        let settings = &state.settings.guard;
        let paid: Vec<&str> = state.paid_addresses.iter().map(String::as_str).collect();
        let book: Vec<&str> = state
            .address_book
            .iter()
            .map(|c| c.address.as_str())
            .collect();
        let own = |c: &Hash32| self.owner_of(c).is_some();
        let mut warnings = Vec::new();
        let (address, name) = match recipient.strip_suffix(".q") {
            Some(name) => {
                if !qubiqoin_core::names::is_valid_name(name.as_bytes()) {
                    return Err(WalletError::Name("not a valid name".into()));
                }
                let info = source.name_record(name.as_bytes())?;
                let history = source.name_history(name.as_bytes(), 32)?;
                let paid_names: Vec<&str> = state.paid_names.iter().map(String::as_str).collect();
                let report = check_name(
                    name,
                    info.as_ref(),
                    history.as_deref(),
                    self.next_height().saturating_sub(1),
                    self.params().qid_grace,
                    &paid_names,
                    settings,
                );
                let Some(target) = report.target else {
                    return Err(WalletError::Name(
                        "the name has no live record: it resolves to no address".into(),
                    ));
                };
                warnings.extend(report.warnings);
                (
                    Address::new(self.network(), target).encode(),
                    Some(name.to_string()),
                )
            }
            None => (recipient.to_string(), None),
        };
        let report = check_address(&address, self.network(), &own, &paid, &book, settings)?;
        warnings.extend(report.warnings);
        warnings.extend(check_amount(
            amount,
            fee,
            self.balance().available,
            settings,
        ));
        Ok(PaymentCheck {
            address: report.address,
            commitment: report.commitment,
            name,
            warnings,
        })
    }

    /// Remembers that the wallet paid `name` (given without `.q`), so that
    /// look-alikes of it are reported later.
    pub fn note_paid_name(&mut self, name: &str) {
        self.state.paid_names.insert(name.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_core::names::NameRecord;
    use qubiqoin_core::tx::{NameOp, OutPoint};

    const NET: Network = Network::Devnet;

    fn addr(seed: u8) -> String {
        Address::new(NET, [seed; 32]).encode()
    }

    fn settings() -> GuardSettings {
        GuardSettings::default()
    }

    fn not_own(_: &Hash32) -> bool {
        false
    }

    #[test]
    fn benign_address_has_no_warning() {
        let a = addr(1);
        let r = check_address(&a, NET, &not_own, &[&a], &[], &settings()).unwrap();
        assert_eq!(r.address, a);
        assert_eq!(r.commitment, [1; 32]);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        // Known from the address book instead; upper case input is the same
        // address and the report shows the canonical form in full.
        let r = check_address(&a.to_uppercase(), NET, &not_own, &[], &[&a], &settings()).unwrap();
        assert_eq!(r.address, a);
        assert!(r.warnings.is_empty());
        assert!(check_address("not an address", NET, &not_own, &[], &[], &settings()).is_err());
        assert!(check_address("alice.q", NET, &not_own, &[], &[], &settings()).is_err());
    }

    #[test]
    fn network_mismatch_own_address_and_never_seen() {
        let a = addr(1);
        let other = Address::new(Network::Testnet, [1; 32]).encode();
        let r = check_address(&other, NET, &not_own, &[&a], &[], &settings()).unwrap();
        assert!(r.warnings.contains(&Warning::NetworkMismatch {
            expected: NET,
            found: Network::Testnet
        }));
        assert_eq!(r.address, other);
        let r = check_address(&a, NET, &not_own, &[&a], &[], &settings()).unwrap();
        assert!(
            !r.warnings
                .iter()
                .any(|w| matches!(w, Warning::NetworkMismatch { .. }))
        );

        let own = |c: &Hash32| *c == [1; 32];
        let r = check_address(&a, NET, &own, &[], &[], &settings()).unwrap();
        assert_eq!(r.warnings, vec![Warning::OwnAddress]);
        let r = check_address(&addr(2), NET, &own, &[], &[], &settings()).unwrap();
        assert_eq!(r.warnings, vec![Warning::NeverSeenBefore]);
        let b = addr(2);
        let r = check_address(&b, NET, &own, &[&b], &[], &settings()).unwrap();
        assert!(r.warnings.is_empty());
    }

    /// An address whose variable part starts like `target`'s and ends like
    /// it (the last characters are the checksum, so they must be searched).
    fn look_alike(target: &str, prefix: usize, suffix: usize) -> String {
        let (_, t) = variable_part(target).unwrap();
        let want_suffix = &t[t.len() - suffix..];
        let base = Address::decode(target).unwrap().commitment;
        let mut n = 0u64;
        loop {
            n += 1;
            // Keep the first bytes (they decide the leading characters) and
            // vary the rest.
            let mut c = base;
            c[8..16].copy_from_slice(&n.to_le_bytes());
            c[31] ^= 0x55;
            let candidate = Address::new(NET, c).encode();
            let (_, v) = variable_part(&candidate).unwrap();
            if v.ends_with(want_suffix) && v[..prefix] == t[..prefix] {
                assert_ne!(candidate, target);
                return candidate;
            }
        }
    }

    #[test]
    fn address_poisoning_is_detected() {
        let mut commitment = [0u8; 32];
        for (i, b) in commitment.iter_mut().enumerate() {
            *b = (i * 37 + 11) as u8;
        }
        let real = Address::new(NET, commitment).encode();
        let fake = look_alike(&real, 4, 4);
        let (_, a) = variable_part(&real).unwrap();
        let (_, b) = variable_part(&fake).unwrap();
        assert_eq!(a[..4], b[..4]);
        assert_eq!(a[a.len() - 4..], b[b.len() - 4..]);
        // The look-alike, with the real address in the address book.
        let r = check_address(&fake, NET, &not_own, &[], &[&real], &settings()).unwrap();
        let poisoning: Vec<_> = r
            .warnings
            .iter()
            .filter(|w| matches!(w, Warning::AddressPoisoning { .. }))
            .collect();
        assert_eq!(poisoning.len(), 1);
        match poisoning[0] {
            Warning::AddressPoisoning {
                resembles,
                common_prefix,
                common_suffix,
            } => {
                assert_eq!(resembles, &real);
                assert!(*common_prefix >= 4 && *common_suffix >= 4);
            }
            _ => unreachable!(),
        }
        assert_eq!(poisoning[0].severity(), Severity::Danger);
        assert_eq!(r.address, fake, "the full address is returned");
        // The same with the real address in the payment history.
        let r = check_address(&fake, NET, &not_own, &[&real], &[], &settings()).unwrap();
        assert!(
            r.warnings
                .iter()
                .any(|w| matches!(w, Warning::AddressPoisoning { .. }))
        );
        // The real address itself is not a look-alike of itself.
        let r = check_address(&real, NET, &not_own, &[&real], &[&real], &settings()).unwrap();
        assert!(r.warnings.is_empty());
        // An unrelated address is new, but not poisoning.
        let r = check_address(&addr(9), NET, &not_own, &[&real], &[], &settings()).unwrap();
        assert_eq!(r.warnings, vec![Warning::NeverSeenBefore]);
        // An address that shares only the beginning is not reported.
        let mut near = commitment;
        near[31] ^= 1;
        let near = Address::new(NET, near).encode();
        let r = check_address(&near, NET, &not_own, &[&real], &[], &settings()).unwrap();
        assert!(
            !r.warnings
                .iter()
                .any(|w| matches!(w, Warning::AddressPoisoning { .. }))
                || {
                    let (_, n) = variable_part(&near).unwrap();
                    n[n.len() - 4..] == a[a.len() - 4..]
                }
        );
    }

    #[test]
    fn amount_warnings() {
        let s = settings();
        assert!(check_amount(1_000_000, 5_000, 10_000_000, &s).is_empty());
        // The whole balance.
        assert_eq!(
            check_amount(9_995_000, 5_000, 10_000_000, &s),
            vec![Warning::WholeBalance]
        );
        assert_eq!(
            check_amount(10_000_000, 5_000, 10_000_000, &s),
            vec![Warning::WholeBalance]
        );
        assert!(check_amount(9_994_999, 5_000, 10_000_000, &s).is_empty());
        // Fee above one percent of the amount.
        assert_eq!(
            check_amount(100_000, 1_001, 10_000_000, &s),
            vec![Warning::HighFee {
                fee: 1_001,
                amount: 100_000,
                share_ppm: 10_010
            }]
        );
        assert!(check_amount(100_000, 1_000, 10_000_000, &s).is_empty());
        assert!(matches!(
            check_amount(0, 1, 10, &s).as_slice(),
            [Warning::HighFee { .. }]
        ));
        assert!(check_amount(5, 0, 0, &s).is_empty());
    }

    fn info(name: &str, owner: u8, target: u8, expiry: u64) -> NameInfo {
        NameInfo {
            record: NameRecord {
                outpoint: OutPoint {
                    txid: [3; 32],
                    index: 0,
                },
                expiry,
                registered: 10,
            },
            output: TxOut::Name {
                value: 1,
                commitment: [owner; 32],
                op: NameOp::Update,
                name: name.as_bytes().to_vec(),
                target: [target; 32],
            },
            height: 10,
        }
    }

    fn event(height: u64, op: u8, owner: u8, target: u8) -> NameEvent {
        NameEvent {
            height,
            op,
            owner: [owner; 32],
            target: [target; 32],
        }
    }

    #[test]
    fn name_state_warnings() {
        let s = GuardSettings {
            expiring_soon_blocks: 100,
            recent_name_change_blocks: 50,
            ..GuardSettings::default()
        };
        let grace = 20;
        let quiet = [event(10, 0, 1, 2)];
        // Active, far from expiry, history without changes: nothing.
        let i = info("alice", 1, 2, 5_000);
        let r = check_name("alice", Some(&i), Some(&quiet), 1_000, grace, &[], &s);
        assert_eq!(r.target, Some([2; 32]));
        assert_eq!(r.owner, Some([1; 32]));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        // No record, or a record of another name.
        let r = check_name("alice", None, None, 1_000, grace, &[], &s);
        assert_eq!(r.warnings, vec![Warning::NameNotActive]);
        assert_eq!(r.target, None);
        let wrong = info("alicf", 1, 2, 5_000);
        let r = check_name("alice", Some(&wrong), Some(&quiet), 1_000, grace, &[], &s);
        assert_eq!(r.warnings, vec![Warning::NameNotActive]);
        // Expiring soon: 99 blocks left at the next height.
        let i = info("alice", 1, 2, 1_100);
        let r = check_name("alice", Some(&i), Some(&quiet), 1_000, grace, &[], &s);
        assert_eq!(
            r.warnings,
            vec![Warning::NameExpiringSoon {
                expiry: 1_100,
                blocks_left: 99
            }]
        );
        let i = info("alice", 1, 2, 1_101);
        assert!(
            check_name("alice", Some(&i), Some(&quiet), 1_000, grace, &[], &s)
                .warnings
                .is_empty()
        );
        // The last active height, the first grace height, the last live
        // height and the first dead height.
        let i = info("alice", 1, 2, 1_001);
        let r = check_name("alice", Some(&i), Some(&quiet), 1_000, grace, &[], &s);
        assert!(matches!(
            r.warnings.as_slice(),
            [Warning::NameExpiringSoon { .. }]
        ));
        let i = info("alice", 1, 2, 1_000);
        let r = check_name("alice", Some(&i), Some(&quiet), 1_000, grace, &[], &s);
        assert_eq!(r.warnings, vec![Warning::NameInGrace { expiry: 1_000 }]);
        assert_eq!(r.target, Some([2; 32]));
        let i = info("alice", 1, 2, 981);
        let r = check_name("alice", Some(&i), Some(&quiet), 1_000, grace, &[], &s);
        assert_eq!(r.warnings, vec![Warning::NameInGrace { expiry: 981 }]);
        let i = info("alice", 1, 2, 980);
        let r = check_name("alice", Some(&i), Some(&quiet), 1_000, grace, &[], &s);
        assert_eq!(r.warnings, vec![Warning::NameNotActive]);
        assert_eq!(r.target, None);
        // History unknown.
        let i = info("alice", 1, 2, 5_000);
        let r = check_name("alice", Some(&i), None, 1_000, grace, &[], &s);
        assert_eq!(r.warnings, vec![Warning::NameHistoryUnknown]);
    }

    #[test]
    fn name_change_warnings() {
        let s = GuardSettings {
            expiring_soon_blocks: 100,
            recent_name_change_blocks: 50,
            ..GuardSettings::default()
        };
        let i = info("alice", 7, 8, 5_000);
        let check = |events: &[NameEvent]| {
            check_name("alice", Some(&i), Some(events), 1_000, 20, &[], &s).warnings
        };
        // Transferred to a new owner 10 blocks ago (the target followed).
        let transferred = [event(990, 1, 7, 8), event(500, 1, 1, 2), event(10, 0, 1, 2)];
        assert_eq!(
            check(&transferred),
            vec![
                Warning::NameOwnerChangedRecently { height: 990 },
                Warning::NameTargetChangedRecently { height: 990 }
            ]
        );
        // The same transfer 50 blocks ago is no longer recent.
        let old = [event(950, 1, 7, 8), event(10, 0, 1, 2)];
        assert!(check(&old).is_empty());
        let edge = [event(951, 1, 7, 8), event(10, 0, 1, 2)];
        assert_eq!(check(&edge).len(), 2);
        // Only the target changed recently.
        let retargeted = [event(999, 1, 7, 8), event(10, 0, 7, 2)];
        assert_eq!(
            check(&retargeted),
            vec![Warning::NameTargetChangedRecently { height: 999 }]
        );
        // A renewal that changes nothing.
        let renewed = [event(999, 2, 7, 8), event(10, 0, 7, 8)];
        assert!(check(&renewed).is_empty());
        // The latest change counts, not an older one.
        let twice = [event(999, 2, 7, 8), event(400, 1, 7, 8), event(10, 0, 1, 2)];
        assert!(check(&twice).is_empty());
    }

    #[test]
    fn confusable_names() {
        for (a, b) in [
            ("paypal", "paypa1"),
            ("paypal", "paypai"),
            ("google", "g00gle"),
            ("modern", "modem"),
            ("vvallet", "wallet"),
            ("my-shop", "myshop"),
            ("my-shop", "mys-hop"),
            ("li1", "iil"),
            ("burn0ut", "bumout"),
        ] {
            assert!(names_confusable(a, b), "{a} / {b}");
            assert!(names_confusable(b, a), "{b} / {a}");
        }
        for (a, b) in [
            ("alice", "alice"),
            ("alice", "bob"),
            ("shop", "shops"),
            ("abc", "abd"),
            ("wallet", "vallet"),
        ] {
            assert!(!names_confusable(a, b), "{a} / {b}");
        }
        let s = settings();
        let i = info("paypa1", 1, 2, 1_000_000);
        let quiet = [event(10, 0, 1, 2)];
        let r = check_name(
            "paypa1",
            Some(&i),
            Some(&quiet),
            100,
            20,
            &["paypal", "bob"],
            &s,
        );
        assert_eq!(
            r.warnings,
            vec![Warning::NameConfusable {
                with: "paypal".into()
            }]
        );
        assert_eq!(r.warnings[0].severity(), Severity::Danger);
        // The very name paid before is not confusable with itself.
        let i = info("paypal", 1, 2, 1_000_000);
        let r = check_name("paypal", Some(&i), Some(&quiet), 100, 20, &["paypal"], &s);
        assert!(r.warnings.is_empty());
    }
}
