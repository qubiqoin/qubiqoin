//! Cross-network separation: a transaction or a block of one network is not
//! valid on another. The network magic is not part of blocks or
//! transactions; what separates the networks is the genesis (which commits
//! to the chain id and to every parameter), the proof-of-work seed derived
//! from it, and `DOMAIN` in every signature.

use crate::common::*;
use qubiqoin_core::consensus::{TxContext, TxOverlay, Utxo, check_tx, check_tx_full};
use qubiqoin_core::testutil::MemChain;
use qubiqoin_core::{CoreError, Network};

const BAD_AUTH: CoreError = CoreError::Invalid("invalid authorization");

/// A chain of `net` holding only its genesis, plus the one output the
/// fixture's single-owner payment spends, as if it existed there too.
fn with_the_same_coin(net: Network) -> MemChain {
    let f = fixture();
    let mut c = MemChain::new(net);
    let (o, out) = f.out("a_pay").clone();
    c.utxos.insert(
        o,
        Utxo {
            output: out,
            height: 41,
            reward: false,
        },
    );
    c
}

#[test]
fn h_domains_and_genesis_blocks_differ() {
    let nets = [Network::Mainnet, Network::Testnet, Network::Devnet];
    let chains: Vec<MemChain> = nets.iter().map(|n| MemChain::new(*n)).collect();
    for i in 0..3 {
        for j in 0..3 {
            if i != j {
                assert_ne!(chains[i].domain, chains[j].domain);
                assert_ne!(chains[i].tip().hash(), chains[j].tip().hash());
                assert_ne!(chains[i].pow.chain_seed(), chains[j].pow.chain_seed());
                assert_ne!(chains[i].params.magic, chains[j].params.magic);
            }
        }
    }
    assert_eq!(fixture().domain, chains[2].domain);
    // Mainnet is launched: its genesis is frozen.
    assert!(chains[0].params.is_launched());
}

#[test]
fn h_a_devnet_transaction_is_invalid_on_testnet_and_mainnet() {
    let f = fixture();
    for net in [Network::Testnet, Network::Mainnet] {
        let c = with_the_same_coin(net);
        let ctx = TxContext::new(&c.params, 50, 0);
        assert_eq!(ctx.domain, c.domain);
        assert_ne!(ctx.domain, f.domain);
        // Everything but the signatures is fine there: same output, same
        // policy, same key. The signatures bind the devnet DOMAIN.
        let pending = check_tx(&ctx, &c, &TxOverlay::new(), &f.s.single).unwrap();
        assert_eq!(pending.signature_count(), 1);
        assert_eq!(pending.verify_signatures(&f.s.single), Err(BAD_AUTH));
        assert_eq!(
            check_tx_full(&ctx, &c, &TxOverlay::new(), &f.s.single).map(|_| ()),
            Err(BAD_AUTH)
        );
    }
    // Control: on devnet, with the very same view, it verifies.
    let c = with_the_same_coin(Network::Devnet);
    let ctx = TxContext::new(&c.params, 50, 0);
    check_tx_full(&ctx, &c, &TxOverlay::new(), &f.s.single).unwrap();
}

#[test]
fn h_a_testnet_transaction_is_invalid_on_devnet_and_mainnet() {
    let f = fixture();
    // The same transaction signed under the testnet DOMAIN is valid on
    // testnet ...
    let c = with_the_same_coin(Network::Testnet);
    let ctx = TxContext::new(&c.params, 50, 0);
    let fx = check_tx_full(&ctx, &c, &TxOverlay::new(), &f.s.single_testnet).unwrap();
    assert_eq!(fx.txid, f.s.single.txid());
    // ... and nowhere else.
    for net in [Network::Devnet, Network::Mainnet] {
        let c = with_the_same_coin(net);
        let ctx = TxContext::new(&c.params, 50, 0);
        assert_eq!(
            check_tx_full(&ctx, &c, &TxOverlay::new(), &f.s.single_testnet).map(|_| ()),
            Err(BAD_AUTH),
            "{net:?}"
        );
    }
    // In a real devnet block (see also `d_signatures_under_the_domain_of_another_network`).
    reject(&f.chain, vec![f.s.single_testnet.clone()], BAD_AUTH);
}

#[test]
fn h_a_devnet_block_is_invalid_on_testnet_and_mainnet() {
    let dev = MemChain::new(Network::Devnet);
    let block = dev.mine_block([7; 32], vec![], vec![]);
    dev.check(&block).unwrap();
    for net in [Network::Testnet, Network::Mainnet] {
        let other = MemChain::new(net);
        // As it is: it does not extend the other network's genesis.
        assert_eq!(
            other.check(&block).map(|_| ()),
            inv("header does not extend its parent"),
            "{net:?}"
        );
        // Re-pointed to the other genesis (which voids the devnet proof of
        // work anyway): the difficulty is the wrong network's.
        let mut b = block.clone();
        b.header.prev = other.tip().hash();
        b.header.timestamp = b.header.timestamp.max(other.params.genesis_time + 1);
        assert_eq!(other.check(&b).map(|_| ()), inv("wrong difficulty"));
        // With the other network's difficulty: the MMR root commits to the
        // devnet genesis.
        b.header.difficulty = other.params.initial_difficulty;
        assert_eq!(other.check(&b).map(|_| ()), inv("wrong MMR root"));
        // With everything rewritten for the other network, what is left is a
        // header of that network without that network's proof of work
        // (another seed, another dataset size, a far higher difficulty).
        b.header.mmr_root = other.mmr.root();
        assert_eq!(
            other.check(&b).map(|_| ()),
            inv("insufficient proof of work")
        );
    }
}

#[test]
fn h_a_testnet_or_mainnet_block_is_invalid_on_devnet() {
    let dev = MemChain::new(Network::Devnet);
    for net in [Network::Testnet, Network::Mainnet] {
        let other = MemChain::new(net);
        // A block template of the other network (mining it would need the
        // real network's hash rate; validation fails long before).
        let b = other
            .template([7; 32], vec![], vec![], other.next_timestamp())
            .unwrap();
        assert_eq!(b.header.difficulty, other.params.initial_difficulty);
        assert_eq!(
            dev.check(&b).map(|_| ()),
            inv("header does not extend its parent"),
            "{net:?}"
        );
        let mut b2 = b.clone();
        b2.header.prev = dev.tip().hash();
        assert_eq!(dev.check(&b2).map(|_| ()), inv("wrong difficulty"));
        b2.header.difficulty = dev.params.initial_difficulty;
        assert_eq!(dev.check(&b2).map(|_| ()), inv("wrong MMR root"));
        // Fully rewritten and mined for devnet it is simply a devnet block.
        b2.header.mmr_root = dev.mmr.root();
        dev.mine(&mut b2.header);
        dev.check(&b2).unwrap();
        // And that devnet block is, again, not a block of the other network.
        assert_eq!(
            other.check(&b2).map(|_| ()),
            inv("header does not extend its parent")
        );
    }
}
