//! Internal admission tests use a private Devnet chain. No listeners,
//! addresses, keys or configuration from a running wallet are used here.

use super::*;
use crate::chain::{Outcome, StoreMode};
use crate::memstore::MemStore;
use crate::rest::fee_quote;
use qubiqoin_core::Network;
use qubiqoin_core::sighash::SighashFlag;
use qubiqoin_core::testutil::{MemChain, SpendInput, build_signed_tx, pay, wallet};

const SIZE: usize = 37_244;
const FRAME: usize = SIZE + 4;

fn pool(max_pool_bytes: usize) -> Mempool {
    Mempool::new(Policy {
        adaptive: true,
        max_pool_bytes,
        ..Policy::default()
    })
}

#[test]
fn advertised_capacity_includes_the_candidate_and_its_length_prefix() {
    let legacy = fee_quote(&Mempool::default());
    assert!(legacy.get("adaptive").is_none());
    let mp = pool(MAX_POOL_BYTES);
    let quote = fee_quote(&mp);
    assert_eq!(quote["min_relay"], 1_000);
    assert_eq!(quote["estimates"], legacy["estimates"]);
    assert_eq!(quote["dust_threshold"], 37_156);
    let mut window = mp.adaptive().unwrap();
    let half = window.economy_limit_bytes();
    let full = window.standard_limit_bytes;
    assert_eq!((half, full), (2_058_598, 4_117_196));
    assert_eq!(quote["adaptive"]["economy_limit_bytes"], half);
    assert_eq!(quote["adaptive"]["standard_limit_bytes"], full);
    for (boundary, before, after) in [(half, 1, 10), (full, 10, 1_000)] {
        for size in [37_203, SIZE, 78_203, qubiqoin_core::params::MAX_TX_BYTES] {
            window.used_bytes = boundary - size - FRAME_BYTES;
            assert_eq!(window.rate_for(size), before);
            assert_eq!(window.rate_for(size + 1), after);
            window.used_bytes += 1;
            assert_eq!(window.rate_for(size), after);
            if size == 37_203 {
                assert_eq!(window.min_relay(), after);
            }
        }
    }
    window.used_bytes = usize::MAX;
    assert_eq!(window.rate_for(usize::MAX), 1_000);
    assert_eq!(fee_at(SIZE, ECONOMY_RATE), 38);
    assert_eq!(fee_at(SIZE, STANDARD_RATE), 373);
}

/// Signed spends of mature rewards on a shared Devnet chain.
fn spends<const N: usize>(requests: [(usize, u64); N]) -> (MemStore, [Transaction; N]) {
    let mut chain = MemChain::new(Network::Devnet);
    let store = MemStore::new(Network::Devnet.params(), StoreMode::Full);
    let sender = wallet(0);
    let recipient = wallet(1).commitment();
    for _ in 0..20 {
        let block = chain.extend(sender.commitment(), vec![]);
        let result = store.process_block(&block, block.header.timestamp).unwrap();
        assert!(matches!(result, Outcome::Connected { .. }));
    }
    let rewards = chain.spendable_of(&sender.commitment());
    let policy = sender.policy();
    let sign = |i: usize, fee: u64| {
        let (input, coin) = &rewards[i];
        let tx = build_signed_tx(
            &chain.domain,
            &[SpendInput::simple(
                *input,
                coin.output.clone(),
                &policy,
                &[sender],
            )],
            vec![
                pay(40_000, recipient),
                pay(coin.output.value() - 40_000 - fee, sender.commitment()),
            ],
        );
        assert_eq!(tx.size(), SIZE);
        tx
    };
    (store, requests.map(|(i, fee)| sign(i, fee)))
}

fn verified(mp: &Mempool, chain: &MemStore, tx: &Transaction) -> Admission {
    let adm = mp.check(chain, tx).unwrap();
    adm.pending.clone().verify_signatures(tx).unwrap();
    adm
}

#[test]
fn concurrent_admissions_and_reorgs_cannot_reopen_cheap_capacity() {
    let (chain, [first, racing, standard, full_price]) =
        spends([(0, 38), (1, 38), (1, 373), (2, 37_244)]);
    let mut mp = pool(2 * FRAME);
    let pending = verified(&mp, &chain, &racing);
    let adm = verified(&mp, &chain, &first);
    mp.insert(&chain, Arc::new(first.clone()), adm, 100)
        .unwrap();
    let id = first.txid();
    let current = fee_quote(&mp);
    assert_eq!(current["adaptive"]["used_bytes"], FRAME);
    assert_eq!(current["adaptive"]["tier"], "standard");
    assert_eq!(current["adaptive"]["estimates"]["six"], 10);
    // Both signatures were checked against the original, empty pool.
    let err = mp
        .insert(&chain, Arc::new(racing.clone()), pending, 101)
        .unwrap_err();
    assert_eq!(err.rule_name(), "fee_too_low");
    assert_eq!(mp.rebuild(&chain, vec![racing.clone()], 102), (1, 1));
    assert_eq!(mp.get(&id).unwrap().added, 100);

    // A returned legacy transaction prices the next admission at 1,000,
    // but must not reprice or evict a payment we already admitted.
    verified(&mp, &chain, &full_price);
    assert_eq!(mp.rebuild(&chain, vec![full_price.clone()], 103), (2, 0));
    assert_eq!(mp.rebuild(&chain, vec![racing], 104), (2, 1));
    assert_eq!(mp.get(&id).unwrap().added, 100);
    assert_eq!(mp.select(FRAME), vec![full_price.clone()]);
    assert_eq!(mp.total_fee(), 37_244 + 38);
    assert_eq!(mp.legacy_estimates([0, 1, 2], FRAME), [1_001, 1_000, 1_000]);
    assert_eq!(fee_quote(&mp)["adaptive"]["min_relay"], 1_000);
    assert!(matches!(
        mp.check(&chain, &standard),
        Err(TxReject::Rejected {
            rule: "fee_too_low",
            ..
        })
    ));
    assert_eq!(mp.remove(&full_price.txid()), vec![full_price.txid()]);
    let adm = verified(&mp, &chain, &standard);
    mp.insert(&chain, Arc::new(standard), adm, 105).unwrap();
    assert_eq!(mp.rebuild(&chain, vec![], 106), (2, 0));
    assert_eq!(mp.expire(106 + EXPIRY_SECS).len(), 2);
    assert_eq!(fee_quote(&mp)["adaptive"]["used_bytes"], 0);
    assert_eq!(fee_quote(&mp)["adaptive"]["tier"], "economy");
}

#[test]
fn disconnected_discounted_conflict_cannot_displace_a_full_fee_payment() {
    let (chain, [legacy, cheap]) = spends([(0, 37_244), (0, 38)]);
    let mut mp = pool(MAX_POOL_BYTES);
    verified(&mp, &chain, &cheap);
    let adm = verified(&mp, &chain, &legacy);
    mp.insert(&chain, Arc::new(legacy.clone()), adm, 42)
        .unwrap();
    assert_eq!(mp.rebuild(&chain, vec![cheap], 43), (1, 1));
    assert_eq!(mp.get(&legacy.txid()).unwrap().added, 42);
}

#[test]
fn non_payment_shapes_require_legacy_fees_before_verification() {
    let (chain, [base]) = spends([(0, 38)]);
    let mp = pool(MAX_POOL_BYTES);
    let adm = verified(&mp, &chain, &base);
    let low = |tx: &Transaction| {
        assert!(matches!(mp.check(&chain, tx),
            Err(TxReject::Rejected { rule: "fee_too_low", message }) if message.contains("legacy")));
    };
    // These edits exercise the pre-signature stage only. Never insert
    // modified witnesses or outputs into a pool.
    let mut distinct_flags = base.clone();
    distinct_flags.witnesses[0].auths[0].sighash_flag = SighashFlag::AllAnyoneCanPay.to_u8();
    low(&distinct_flags);
    let mut data = base.clone();
    data.outputs.push(TxOut::Data { payload: vec![1] });
    low(&data);
    let mut name_input = adm.effects.clone();
    name_input.spent[0].1.output = TxOut::NameCommit {
        value: 40_000,
        commitment: wallet(0).commitment(),
        commit_hash: [1; 32],
    };
    assert!(!ordinary_payment(&base, &name_input));
    let mut locked = base.clone();
    let key = locked.witnesses[0].auths[0].key_id();
    locked.witnesses[0].policy = qubiqoin_core::policy::Policy::timelock_height(1, &[key], 5)
        .unwrap()
        .encode();
    assert!(!ordinary_payment(&locked, &adm.effects));
}
