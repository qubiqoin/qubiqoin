//! Read-only collateral checks for a **matched V3 agreement** on devnet/regtest.
//! A signed public request, a balance and an online maker prove no collateral.
//! A seller prelock or an unmatched buyer deposit alone cannot pass this check.
//! Nothing here signs, submits, opens the mainnet gate or moves coins.

use crate::{
    Deposits, Error, Leg, Result,
    v3::{Agreement, BuyerClaim, NetworkPair, Schedule, Trade, View},
};
use serde::Serialize;

mod journal;
pub use journal::{Reservation, ReservationJournal};

/// From the caller's authenticated order journal. Cancellation never modifies
/// the contract's deadlines or proves that either output has been returned.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrderStatus {
    Active { expires_at: u64 },
    Cancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Missing,
    Confirming,
    ClaimRequired,
    /// Both exact outputs are confirmed and locked, with a verified buyer
    /// recovery packet, an active order and time left in the reveal window.
    BothLocked,
    Cancelled,
    Expired,
    Spending,
    /// A claim or inconsistent spend needs attention even after cancellation.
    RecoveryRequired,
    BitcoinRefundWindow,
    QbqRefundWindow,
    RefundPending,
    Refunded,
    Settled,
}

/// A point-in-time observation for display. Never deserialize it as evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Report {
    pub qbq: Leg,
    pub btc: Leg,
    pub state: State,
}

/// Check **after agreement** against one fresh, locally validated snapshot of
/// both chains and complete Bitcoin deposit history, including mempool spends.
/// The caller must bind the terms and expiry to the authenticated order and
/// supply every other reservation on this pair, including cancelled tickets
/// awaiting recovery. A standalone inspection with no other tickets cannot
/// establish global exclusivity. Use a serializable journal transaction to
/// check and reserve both outpoints together, with unique indexes per chain.
///
/// Before a fill, repeat this check using new observations and the current
/// journal. Only [State::BothLocked] indicates two-sided collateral. Recheck
/// the original V3 authorization and timing gates before every signing and
/// relay step. Never use a report as spend authority or a guarantee of
/// settlement. Continue monitoring both legs through expiry and cancellation.
/// Errors invalidate cached results. Independent recovery (including the
/// Bitcoin-only refund path) must remain available even if this check fails.
pub fn assess(
    view: &impl View,
    pair: NetworkPair,
    agreement: &Agreement,
    ids: &Deposits,
    claim: Option<&BuyerClaim>,
    status: OrderStatus,
    other_reservations: &[Deposits],
) -> Result<Report> {
    let trade = Trade::for_pair(pair, agreement)?;
    let qbq_point = ids.qbq_point()?;
    let btc_point = ids.btc_point()?;
    // This reconstructs the agreement-bound script and requires the exact
    // rollover. V3 observation_output also rejects mainnet.
    let expected = trade.observation_output(qbq_point)?;
    for other in other_reservations {
        if other.qbq_point()? == qbq_point || other.btc_point()? == btc_point {
            return Err(Error::Funding("deposit already reserved"));
        }
    }
    let (qbq, btc) = trade.legs(view, ids)?;
    let history = view.bitcoin_deposits(&expected)?;
    match history.as_slice() {
        [] if btc == Leg::Missing => (),
        [point] if *point == btc_point && btc != Leg::Missing => (),
        _ => return Err(Error::Funding("inconsistent or ambiguous Bitcoin history")),
    }
    let schedule = trade.schedule();
    let q = view.qbq_mtp()?;
    let b = view.btc_mtp()?;
    let state = if let Some(state) = recovery(qbq, btc, schedule, q, b) {
        state
    } else if let OrderStatus::Active { expires_at } = status {
        let deadline = expires_at.min(schedule.reveal_before);
        if view.now().max(q).max(b) >= deadline {
            State::Expired
        } else {
            // Reuse the native V3 skew, start, prelock depth and age checks.
            trade.window(view, deadline)?;
            if let Some(proof) = claim {
                trade.verify_claim(qbq_point, proof)?;
                // Discard a result if verification ran through the deadline
                // or the local chain snapshot expired during verification.
                trade.window(view, deadline)?;
                State::BothLocked
            } else {
                State::ClaimRequired
            }
        }
    } else {
        State::Cancelled
    };
    Ok(Report { qbq, btc, state })
}

/// Only the Locked/Locked case can be considered for active collateral.
/// A refund window indicates timing, never a broadcast or a completed refund.
fn recovery(qbq: Leg, btc: Leg, schedule: Schedule, q: u64, b: u64) -> Option<State> {
    Some(match (qbq, btc) {
        (Leg::Claimed, Leg::Claimed) => State::Settled,
        (Leg::Refunded, Leg::Refunded) => State::Refunded,
        (Leg::Claimed, _) | (_, Leg::Claimed) => State::RecoveryRequired,
        (Leg::Spending, _) | (_, Leg::Spending) => State::Spending,
        (Leg::Locked, Leg::Refunded) if q >= schedule.qbq_refund => State::QbqRefundWindow,
        (Leg::Locked, Leg::Refunded) => State::RefundPending,
        (_, Leg::Locked) if b > schedule.btc_refund => State::BitcoinRefundWindow,
        (Leg::Refunded, _) | (_, Leg::Refunded) => State::RecoveryRequired,
        (Leg::Missing, _) | (_, Leg::Missing) => State::Missing,
        (Leg::Confirming, _) | (_, Leg::Confirming) => State::Confirming,
        (Leg::Locked, Leg::Locked) => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ChainView, HOLD, Observation, Terms, v3::Listing};
    use bitcoin::{BlockHash, OutPoint as BPoint, Transaction as BTx, TxOut as BOutput};
    use qubiqoin_core::{
        Hash32, OutPoint, Transaction, TxOut,
        policy::Policy,
        tx::{TX_VERSION, Witness},
    };

    const PAIR: NetworkPair = NetworkPair::DevnetRegtest;
    const START: u64 = 1_800_000_000;
    const OPEN: u64 = START + HOLD;
    const ACTIVE: OrderStatus = OrderStatus::Active {
        expires_at: OPEN + 600,
    };
    type Q = Observation<TxOut, Transaction>;
    type B = Observation<BOutput, BTx>;

    // Static ledger observations only. No signing, mining, wallet or RPC.
    struct Snapshot {
        prelock: (OutPoint, Q),
        ids: Deposits,
        sale: Q,
        bitcoin: B,
        history: Option<Vec<BPoint>>,
        sixth: u64,
        time: u64,
        btc_time: u64,
        network: NetworkPair,
    }

    impl ChainView for Snapshot {
        fn now(&self) -> u64 {
            self.time
        }
        fn qbq_mtp(&self) -> Result<u64> {
            Ok(self.time)
        }
        fn btc_mtp(&self) -> Result<u64> {
            Ok(self.btc_time)
        }
        fn qbq(&self, point: OutPoint) -> Result<Q> {
            if point == self.prelock.0 {
                Ok(self.prelock.1.clone())
            } else if point == self.ids.qbq_point()? {
                Ok(self.sale.clone())
            } else {
                Err(Error::State("unknown QBQ output"))
            }
        }
        fn btc(&self, point: BPoint) -> Result<B> {
            assert_eq!(point, self.ids.btc_point()?);
            Ok(self.bitcoin.clone())
        }
    }

    impl View for Snapshot {
        fn qbq_genesis(&self) -> Result<Hash32> {
            Ok(self.network.qbq_genesis())
        }
        fn btc_genesis(&self) -> Result<BlockHash> {
            Ok(self.network.btc_genesis())
        }
        fn prelock_sixth_mtp(&self, point: OutPoint) -> Result<u64> {
            assert_eq!(point, self.prelock.0);
            Ok(self.sixth)
        }
        fn bitcoin_deposits(&self, _: &BOutput) -> Result<Vec<BPoint>> {
            self.history
                .clone()
                .ok_or(Error::State("incomplete history"))
        }
    }

    fn fixture() -> (Agreement, Snapshot) {
        let agreement = Agreement {
            listing: Listing::devnet([1; 32], START, 2_000_000),
            prelock_txid: "bc".repeat(32),
            prelock_index: 0,
            swap: Terms {
                listed_at: OPEN,
                qbq_qubits: 1_950_000,
                btc_sats: 100_000,
                seller_qbq: "ab".repeat(32),
                buyer_qbq: "cd".repeat(32),
                hashlock: "ef".repeat(32),
                seller_btc: "0279be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798"
                    .into(),
                buyer_btc: "02c6047f9441ed7d6d3045406e95c07cd85c778e4b8cef3ca7abac09b95c709ee5"
                    .into(),
            },
        };
        let trade = Trade::for_pair(PAIR, &agreement).unwrap();
        let point = trade.expected_rollover();
        let ids = Deposits {
            qbq_txid: hex::encode(point.txid),
            qbq_index: point.index,
            btc_txid: "cc".repeat(32),
            btc_index: 1,
        };
        let policy = Policy::timelock_time(1, &[[1; 32]], OPEN).unwrap();
        let pre = OutPoint {
            txid: [0xbc; 32],
            index: 0,
        };
        let output = trade.claim_plan(point, 1_000).unwrap().inputs[0]
            .spent
            .clone();
        let hold = Observation::Spent {
            output: TxOut::Pay {
                value: agreement.listing.gross_qubits,
                commitment: policy.commitment(),
            },
            spend: Transaction {
                version: TX_VERSION,
                inputs: vec![pre],
                outputs: vec![output.clone()],
                witnesses: vec![Witness {
                    policy: policy.encode(),
                    branch: 0,
                    preimage: None,
                    auths: vec![],
                }],
            },
            confirmations: 6,
        };
        let snapshot = Snapshot {
            prelock: (pre, hold),
            sale: Observation::Unspent {
                output,
                confirmations: 6,
            },
            bitcoin: Observation::Unspent {
                output: trade.observation_output(point).unwrap(),
                confirmations: 6,
            },
            history: Some(vec![ids.btc_point().unwrap()]),
            ids,
            sixth: START,
            time: OPEN + 10,
            btc_time: OPEN + 10,
            network: PAIR,
        };
        (agreement, snapshot)
    }

    impl Snapshot {
        fn state(&self, a: &Agreement, status: OrderStatus) -> Result<State> {
            Ok(assess(self, PAIR, a, &self.ids, None, status, &[])?.state)
        }
    }

    #[test]
    fn two_deposits_still_require_exact_buyer_recovery_packet() {
        let (a, v) = fixture();
        assert_eq!(v.state(&a, ACTIVE).unwrap(), State::ClaimRequired);
        let invalid = serde_json::from_value(serde_json::json!({
            "version": 1, "fee_rate": 1000, "psqt": "bad"
        }))
        .unwrap();
        assert!(assess(&v, PAIR, &a, &v.ids, Some(&invalid), ACTIVE, &[]).is_err());
        let mut repriced = a.clone();
        repriced.swap.btc_sats += 1;
        assert!(v.state(&repriced, ACTIVE).is_err());
        repriced = a;
        repriced.swap.qbq_qubits -= 1;
        assert!(v.state(&repriced, ACTIVE).is_err());
    }

    #[test]
    fn journal_rejects_cancelled_expired_and_unverified_deposits() {
        let dir = tempfile::tempdir().unwrap();
        let journal = ReservationJournal::create(dir.path()).unwrap();
        let invalid = serde_json::from_value(serde_json::json!({
            "version": 1, "fee_rate": 1000, "psqt": "bad"
        }))
        .unwrap();
        for status in [
            OrderStatus::Cancelled,
            OrderStatus::Active { expires_at: OPEN },
            ACTIVE,
        ] {
            let (a, v) = fixture();
            let ids = v.ids.clone();
            assert!(
                journal
                    .reserve([7; 32], &a, &ids, &invalid, || Ok((status, v)))
                    .is_err()
            );
            assert!(journal.reservations().unwrap().is_empty());
        }
    }

    #[test]
    fn duplicate_reservations_or_ambiguous_bitcoin_history_stop_admission() {
        let (a, mut v) = fixture();
        let mut other = v.ids.clone();
        other.btc_index += 1;
        assert!(assess(&v, PAIR, &a, &v.ids, None, ACTIVE, &[other]).is_err());
        other = v.ids.clone();
        other.qbq_txid = "11".repeat(32);
        assert!(assess(&v, PAIR, &a, &v.ids, None, ACTIVE, &[other]).is_err());
        let p = v.ids.btc_point().unwrap();
        for history in [None, Some(vec![]), Some(vec![p, BPoint::new(p.txid, 2)])] {
            v.history = history;
            assert!(v.state(&a, ACTIVE).is_err());
        }
    }

    #[test]
    fn reorg_and_one_sided_payments_clear_collateral() {
        let (a, mut v) = fixture();
        if let Observation::Unspent { confirmations, .. } = &mut v.bitcoin {
            *confirmations = 5;
        }
        assert_eq!(v.state(&a, ACTIVE).unwrap(), State::Confirming);
        v.bitcoin = Observation::Missing;
        v.history = Some(vec![]);
        assert_eq!(v.state(&a, ACTIVE).unwrap(), State::Missing);
        let (_, mut v) = fixture();
        if let Observation::Unspent { confirmations, .. } = &mut v.sale {
            *confirmations = 5;
        }
        assert_eq!(v.state(&a, ACTIVE).unwrap(), State::Confirming);
        v.sale = Observation::Missing;
        assert_eq!(v.state(&a, ACTIVE).unwrap(), State::Missing);
        v.prelock.1 = Observation::Missing;
        assert!(v.state(&a, ACTIVE).is_err());
    }

    #[test]
    fn enforce_network_age_and_clock_gates() {
        let (mut a, mut v) = fixture();
        v.sixth += 1;
        assert!(v.state(&a, ACTIVE).is_err());
        v.sixth = START;
        v.btc_time = OPEN;
        assert!(v.state(&a, ACTIVE).is_err());
        v.btc_time = OPEN + 1;
        v.time = OPEN + 7_202;
        assert!(
            v.state(
                &a,
                OrderStatus::Active {
                    expires_at: u64::MAX
                }
            )
            .is_err()
        );
        v.time = OPEN + 10;
        v.network = NetworkPair::MainnetBitcoin;
        assert!(v.state(&a, ACTIVE).is_err());
        a.listing = Listing::for_pair(v.network, [1; 32], START, 2_000_000);
        assert!(assess(&v, v.network, &a, &v.ids, None, ACTIVE, &[]).is_err());
    }

    #[test]
    fn expiry_and_cancellation_preserve_pending_refund_deadlines() {
        let (a, mut v) = fixture();
        let schedule = Trade::for_pair(PAIR, &a).unwrap().schedule();
        let cancelled = OrderStatus::Cancelled;
        assert_eq!(v.state(&a, cancelled).unwrap(), State::Cancelled);
        v.btc_time = OPEN + 600;
        assert_eq!(v.state(&a, ACTIVE).unwrap(), State::Expired);
        v.btc_time = schedule.reveal_before;
        let later = OrderStatus::Active {
            expires_at: u64::MAX,
        };
        assert_eq!(v.state(&a, later).unwrap(), State::Expired);
        v.btc_time = schedule.btc_refund;
        assert_eq!(v.state(&a, cancelled).unwrap(), State::Cancelled);
        v.btc_time += 1;
        assert_eq!(v.state(&a, cancelled).unwrap(), State::BitcoinRefundWindow);
        let refund = |q, b, time| recovery(q, b, schedule, time, v.btc_time);
        let end = schedule.qbq_refund;
        assert_eq!(
            refund(Leg::Locked, Leg::Refunded, end - 1),
            Some(State::RefundPending)
        );
        assert_eq!(
            refund(Leg::Locked, Leg::Refunded, end),
            Some(State::QbqRefundWindow)
        );
        assert_eq!(
            refund(Leg::Locked, Leg::Claimed, end),
            Some(State::RecoveryRequired)
        );
        assert_eq!(
            refund(Leg::Refunded, Leg::Spending, end),
            Some(State::Spending)
        );
        assert_eq!(
            refund(Leg::Refunded, Leg::Refunded, end),
            Some(State::Refunded)
        );
    }

    #[test]
    fn no_other_pair_of_legs_can_reach_funding_or_settlement() {
        use Leg::*;
        let (a, _) = fixture();
        let schedule = Trade::for_pair(PAIR, &a).unwrap().schedule();
        let legs = [Missing, Confirming, Locked, Spending, Claimed, Refunded];
        for q in legs {
            for b in legs {
                let state = recovery(q, b, schedule, OPEN + 1, OPEN + 1);
                assert_eq!(state.is_none(), q == Locked && b == Locked);
                assert_eq!(state == Some(State::Settled), q == Claimed && b == Claimed);
                assert_eq!(
                    state == Some(State::Refunded),
                    q == Refunded && b == Refunded
                );
            }
        }
    }
}
