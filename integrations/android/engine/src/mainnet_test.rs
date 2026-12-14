//! An isolated signing fixture. The fake funding output cannot exist on
//! the public chain. Nothing in this module is compiled into the Android app.

use super::*;
use crate::{Engine, test_chain};
use qubiqoin_core::{
    filter::{build_filter, filter_hash},
    tx::TxOut,
    types::{genesis_block, tx_root, witness_root},
};
use qubiqoin_crypto::kdf::Argon2Params;
use std::cell::RefCell;

// Two blocks for Wallet::sync. The genesis, network signature domain,
// compact filter, body roots and signatures are real. Mining is omitted.
struct Offline {
    blocks: [Block; 2],
    filters: [Vec<u8>; 2],
    captured: RefCell<Option<Transaction>>,
}

impl Offline {
    fn new(commitment: Hash32) -> Self {
        let genesis = genesis_block(&Network::Mainnet.params());
        let mut block = genesis.clone();
        block.txs.push(Transaction {
            version: 1,
            inputs: vec![],
            outputs: vec![TxOut::Pay {
                commitment,
                value: 100_000_000,
            }],
            witnesses: vec![],
        });
        let filters = [
            build_filter(&[0; 32], 0, &[]),
            build_filter(&genesis.header.hash(), 1, &[commitment]),
        ];
        block.header.prev = genesis.header.hash();
        block.header.height = 1;
        block.header.timestamp = qubiqoin_core::now();
        block.header.filter_hash = filter_hash(&filters[1]);
        block.header.tx_root = tx_root(&block.txs);
        block.header.witness_root = witness_root(&block.txs);
        Self {
            blocks: [genesis, block],
            filters,
            captured: RefCell::default(),
        }
    }
}

impl ChainSource for Offline {
    fn tip(&self) -> SourceResult<ChainTip> {
        Ok(ChainTip {
            height: 1,
            hash: self.blocks[1].header.hash(),
        })
    }
    fn header(&self, height: u64) -> SourceResult<Option<BlockHeader>> {
        Ok(self.blocks.get(height as usize).map(|b| b.header.clone()))
    }
    fn filter(&self, height: u64) -> SourceResult<Option<Vec<u8>>> {
        Ok(self.filters.get(height as usize).cloned())
    }
    fn block(&self, height: u64) -> SourceResult<Option<Block>> {
        Ok(self.blocks.get(height as usize).cloned())
    }
    fn payouts(&self, _: u64) -> SourceResult<Option<Vec<Payout>>> {
        Ok(Some(vec![]))
    }
    fn utxo(&self, point: &OutPoint) -> SourceResult<Option<Utxo>> {
        let funding = &self.blocks[1].txs[0];
        Ok(
            (point.txid == funding.txid() && point.index == 0).then(|| Utxo {
                output: funding.outputs[0].clone(),
                height: 1,
                reward: false,
            }),
        )
    }
    fn submit_tx(&self, tx: &Transaction) -> SourceResult<Hash32> {
        assert!(self.captured.replace(Some(tx.clone())).is_none());
        Ok(tx.txid())
    }
    fn name_record(&self, _: &[u8]) -> SourceResult<Option<NameInfo>> {
        Ok(None)
    }
    fn fee_estimate(&self) -> SourceResult<FeeEstimate> {
        unreachable!()
    }
}

#[test]
fn mainnet_signs_locally_and_rejects_changed_chain_or_offline_node() {
    let engine = Engine::default();
    let lease = Lease {
        engine: &engine,
        epoch: 0,
    };
    let mut wallet = Wallet::create(
        Network::Mainnet,
        &test_chain::test_phrase(44),
        "",
        test_chain::options(1),
    )
    .unwrap();
    let node = Offline::new(wallet.new_address(None).unwrap().commitment);
    wallet.sync(&node).unwrap();
    let work = tempfile::tempdir().unwrap();
    let path = work.path().join("disposable.wallet");
    wallet
        .save_as(&path, "TEST-only", Argon2Params::TEST)
        .unwrap();
    let verifier = Wallet::open(&path, "TEST-only", None).unwrap();
    let make = |wallet: &mut Wallet, net| {
        review(
            wallet,
            &[Recipient {
                address: Address::new(net, [43; 32]).encode(),
                amount: "0.25".into(),
            }],
            MAINNET,
            1_000,
            false,
            "",
            |_| unreachable!(),
        )
    };
    assert!(make(&mut wallet, Network::Devnet).is_err());
    let (mut reorg, _) = make(&mut wallet, Network::Mainnet).unwrap();
    reorg.anchor.hash[0] ^= 1;
    let id = reorg.id.clone();
    assert!(submit(&mut wallet, reorg, &id, &node, lease, |_, _| Ok(())).is_err());
    let (offline, _) = make(&mut wallet, Network::Mainnet).unwrap();
    let id = offline.id.clone();
    assert!(
        submit(&mut wallet, offline, &id, &node, lease, |_, _| Err(
            NODE.into()
        ))
        .is_err()
    );
    assert!(node.captured.borrow().is_none());
    let (plan, summary) = make(&mut wallet, Network::Mainnet).unwrap();
    let id = plan.id.clone();
    let response = submit(&mut wallet, plan, &id, &node, lease, |_, _| Ok(())).unwrap();
    let mut signed = node.captured.take().unwrap();
    let checked = verifier.dry_run(&signed, &Offline::new([0; 32]), None);
    assert!(checked.is_err());
    assert_eq!(hex::encode(signed.txid()), response["txid"]);
    assert_eq!(signed.encoded_len(), summary["bytes"]);
    assert_eq!(signed.outputs[0].value(), 25_000_000);
    assert_eq!(signed.outputs[0].commitment(), Some(&[43; 32]));
    assert!(!signed.witnesses.is_empty());
    let verified = verifier.dry_run(&signed, &node, None).unwrap();
    assert_eq!(format_qbq(verified.fee()), summary["fee"]);
    signed.outputs[0] = TxOut::Pay {
        commitment: [42; 32],
        value: 25_000_000,
    };
    assert!(verifier.dry_run(&signed, &node, None).is_err());
}
