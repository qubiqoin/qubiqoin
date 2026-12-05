//! Shared fixtures of the store tests.
//!
//! Signing takes about two seconds per authorization, so the nine signed
//! transactions every scenario needs are made once per test process (in
//! parallel) and reused. Blocks are mined on devnet with core's reference
//! in-memory chain, which also provides the reference state digests.

use crate::chain::Chain;
use crate::tables::{BytesDef, U64Def};
use crate::types::*;
use qubiqoin_core::names::registration_commit_hash;
use qubiqoin_core::testutil::{MemChain, SpendInput, build_signed_tx, pay, unsigned_tx, wallet};
use qubiqoin_core::tx::NameOp;
use qubiqoin_core::{Block, BlockHeader, Hash32, Network, OutPoint, Transaction, TxOut};
use rayon::prelude::*;
use redb::{ReadableTable, StorageBackend};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

/// A wall clock far in the future of every test block.
pub const NOW: u64 = u64::MAX / 4;
pub const COIN: u64 = 100_000_000;
pub const FEE: u64 = COIN / 100;
/// Height of the last block the two branches of the scenario share.
pub const FORK: u64 = 20;
pub const NAME: &[u8] = b"qubiq";

/// Test databases do not need to survive a power failure.
pub fn opts() -> StoreOptions {
    StoreOptions {
        durability: Durability::Eventual,
        ..StoreOptions::default()
    }
}

pub fn opts_mode(mode: NodeMode) -> StoreOptions {
    StoreOptions {
        mode: Some(mode),
        ..opts()
    }
}

pub fn open(dir: &Path) -> Chain {
    Chain::open_with(dir, Network::Devnet, opts()).unwrap()
}

pub fn open_mode(dir: &Path, mode: NodeMode) -> Chain {
    Chain::open_with(dir, Network::Devnet, opts_mode(mode)).unwrap()
}

/// Feeds blocks that must each extend the tip.
pub fn feed(c: &Chain, blocks: &[Block]) {
    for b in blocks {
        assert_eq!(
            c.process_block(b, NOW).unwrap(),
            Outcome::Connected { reorg_depth: 0 },
            "block {}",
            b.header.height
        );
    }
}

/// Feeds blocks and returns what became of each.
pub fn offer(c: &Chain, blocks: &[Block]) -> Vec<Outcome> {
    blocks
        .iter()
        .map(|b| c.process_block(b, NOW).unwrap())
        .collect()
}

/// A devnet chain used only to search nonces.
pub fn miner() -> &'static MemChain {
    static M: OnceLock<MemChain> = OnceLock::new();
    M.get_or_init(|| MemChain::new(Network::Devnet))
}

pub fn owner(seed: u8) -> Hash32 {
    [seed; 32]
}

/// A mined block on `c`'s tip from `c`'s own template.
pub fn mine_with(
    c: &Chain,
    miner_owner: Hash32,
    shares: Vec<BlockHeader>,
    txs: Vec<Transaction>,
    ts_offset: u64,
) -> Block {
    let mut b = c
        .template(
            miner_owner,
            shares,
            txs,
            c.tip().header.timestamp + 60 + ts_offset,
        )
        .unwrap();
    miner().mine(&mut b.header);
    b
}

pub fn mine_next(c: &Chain, ts_offset: u64) -> Block {
    mine_with(c, owner(1), vec![], vec![], ts_offset)
}

/// Mines `n` blocks on `c` with `spacing` seconds between them (3,660 s halves the
/// difficulty with every block, section 8.4).
pub fn mine_run(c: &Chain, n: usize, spacing: u64) -> Vec<Block> {
    (0..n)
        .map(|_| {
            let b = mine_next(c, spacing - 60);
            assert_eq!(
                c.process_block(&b, NOW).unwrap(),
                Outcome::Connected { reorg_depth: 0 }
            );
            b
        })
        .collect()
}

/// A header from `c`'s next template that meets the share target only.
pub fn mine_share(c: &Chain, miner_owner: Hash32, salt: u64) -> BlockHeader {
    let mut h = c
        .template(miner_owner, vec![], vec![], c.tip().header.timestamp + 30)
        .unwrap()
        .header;
    h.nonce = salt << 32;
    miner().mine_share(&mut h);
    h
}

// ---- the scenario ----------------------------------------------------------

/// The signed transactions of the scenario. All spend reward outputs of the
/// common prefix, so each is valid on either branch until a conflicting one
/// is mined there.
pub struct Txs {
    /// miner: reward of height 5 -> 0.1 QBQ to alice, change to the miner.
    pub t1: Transaction,
    /// alice: output 0 of `t1` -> dave (mined in the same block as `t1`).
    pub t3: Transaction,
    /// miner: reward of height 5 -> bob (conflicts with `t1`).
    pub t1b: Transaction,
    /// miner: reward of height 15 -> NAME_COMMIT for alice's registration.
    pub tca: Transaction,
    /// REGISTER `qubiq` for alice (spends `tca`).
    pub tra: Transaction,
    /// UPDATE `qubiq`: alice hands it to carol, target dave.
    pub tua: Transaction,
    /// miner: reward of height 20 -> NAME_COMMIT for bob's registration.
    pub tcb: Transaction,
    /// REGISTER `qubiq` for bob (spends `tcb`).
    pub trb: Transaction,
    /// miner: reward of height 10 -> carol.
    pub t5: Transaction,
}

pub struct Scenario {
    pub m: Hash32,
    pub alice: Hash32,
    pub bob: Hash32,
    pub carol: Hash32,
    pub dave: Hash32,
    /// Miner of the first block of branch B.
    pub n: Hash32,
    /// Reward outputs of the prefix by creation height (5, 10, 15, 20).
    pub rewards: HashMap<u64, (OutPoint, TxOut)>,
    pub txs: Txs,
    /// Blocks 1..=20.
    pub prefix: Vec<Block>,
    /// Branch A, blocks 21..=60: `t1`, `t3`, `tca` at 21, `tra` at 24, `tua` at 26.
    pub a: Vec<Block>,
    /// Branch B, blocks 21..=61: `t1b` at 21, `tcb`, `t5` at 22, `trb` at 25.
    pub b: Vec<Block>,
    /// Reference digests by height: genesis, the prefix, then each branch.
    pub digests_a: Vec<Hash32>,
    pub digests_b: Vec<Hash32>,
    pub mem_prefix: MemChain,
    pub mem_a: MemChain,
    pub mem_b: MemChain,
}

impl Scenario {
    pub fn genesis_digest(&self) -> Hash32 {
        self.digests_a[0]
    }
    pub fn reward(&self, height: u64) -> OutPoint {
        self.rewards[&height].0
    }
}

pub fn scenario() -> &'static Scenario {
    static S: OnceLock<Scenario> = OnceLock::new();
    S.get_or_init(build_scenario)
}

fn build_scenario() -> Scenario {
    (0..5u32).into_par_iter().for_each(|i| {
        wallet(i);
    });
    let (wm, wa, wb, wc, wd) = (wallet(0), wallet(1), wallet(2), wallet(3), wallet(4));
    let (m, alice, bob, carol, dave) = (
        wm.commitment(),
        wa.commitment(),
        wb.commitment(),
        wc.commitment(),
        wd.commitment(),
    );
    let n: Hash32 = [0xB0; 32];

    let mut mem = MemChain::new(Network::Devnet);
    let mut digests = vec![mem.state_digest()];
    let mut prefix = Vec::new();
    for _ in 0..FORK {
        prefix.push(mem.extend(m, vec![]));
        digests.push(mem.state_digest());
    }
    let rewards: HashMap<u64, (OutPoint, TxOut)> = mem
        .outputs_of(&m)
        .into_iter()
        .map(|(o, u)| {
            assert!(u.reward);
            (u.height, (o, u.output))
        })
        .collect();
    let r = |h: u64| rewards.get(&h).cloned().expect("reward of the prefix");
    let (r5, r10, r15, r20) = (r(5), r(10), r(15), r(20));
    let v = |x: &(OutPoint, TxOut)| x.1.value();
    assert!(
        v(&r15) > COIN + 20 * FEE && v(&r20) > COIN + 20 * FEE && v(&r5) > 20 * FEE,
        "prefix rewards too small: {} {} {} {}",
        v(&r5),
        v(&r10),
        v(&r15),
        v(&r20)
    );

    // Shapes first: a transaction id does not depend on the witnesses.
    let gift = 10 * FEE;
    let (salt_a, salt_b) = ([0xA5u8; 32], [0xB5u8; 32]);
    let t1_out = vec![pay(gift, alice), pay(v(&r5) - gift - FEE, m)];
    let t1_id = unsigned_tx(&[r5.0], t1_out.clone()).txid();
    let t3_out = vec![pay(gift - FEE, dave)];
    let t1b_out = vec![pay(v(&r5) - FEE, bob)];
    let commit = |value: u64, salt: &[u8; 32], who: &Hash32| TxOut::NameCommit {
        value,
        commitment: m,
        commit_hash: registration_commit_hash(NAME, salt, who, who, &m),
    };
    let register = |value_in: u64, salt: [u8; 32], who: Hash32| {
        vec![
            TxOut::Name {
                value: gift,
                commitment: who,
                op: NameOp::Register { salt },
                name: NAME.to_vec(),
                target: who,
            },
            pay(value_in - gift - COIN - FEE, m),
        ]
    };
    let tca_out = vec![commit(v(&r15) - FEE, &salt_a, &alice)];
    let tca_id = unsigned_tx(&[r15.0], tca_out.clone()).txid();
    let tra_in = OutPoint {
        txid: tca_id,
        index: 0,
    };
    let tra_out = register(v(&r15) - FEE, salt_a, alice);
    let tra_id = unsigned_tx(&[tra_in], tra_out.clone()).txid();
    let tua_out = vec![TxOut::Name {
        value: gift - FEE,
        commitment: carol,
        op: NameOp::Update,
        name: NAME.to_vec(),
        target: dave,
    }];
    let tcb_out = vec![commit(v(&r20) - FEE, &salt_b, &bob)];
    let tcb_id = unsigned_tx(&[r20.0], tcb_out.clone()).txid();
    let trb_in = OutPoint {
        txid: tcb_id,
        index: 0,
    };
    let trb_out = register(v(&r20) - FEE, salt_b, bob);
    let t5_out = vec![pay(v(&r10) - FEE, carol)];

    let (pm, pa) = (wm.policy(), wa.policy());
    let by_miner = |o: &(OutPoint, TxOut)| SpendInput::simple(o.0, o.1.clone(), &pm, &[wm]);
    let jobs: Vec<(SpendInput, Vec<TxOut>)> = vec![
        (by_miner(&r5), t1_out.clone()),
        (
            SpendInput::simple(
                OutPoint {
                    txid: t1_id,
                    index: 0,
                },
                t1_out[0].clone(),
                &pa,
                &[wa],
            ),
            t3_out,
        ),
        (by_miner(&r5), t1b_out),
        (by_miner(&r15), tca_out.clone()),
        (by_miner(&(tra_in, tca_out[0].clone())), tra_out.clone()),
        (
            SpendInput::simple(
                OutPoint {
                    txid: tra_id,
                    index: 0,
                },
                tra_out[0].clone(),
                &pa,
                &[wa],
            ),
            tua_out,
        ),
        (by_miner(&r20), tcb_out.clone()),
        (by_miner(&(trb_in, tcb_out[0].clone())), trb_out),
        (by_miner(&r10), t5_out),
    ];
    let domain = mem.domain;
    let mut signed: Vec<Transaction> = jobs
        .par_iter()
        .map(|(input, outputs)| {
            build_signed_tx(&domain, std::slice::from_ref(input), outputs.clone())
        })
        .collect();
    let mut next = || signed.remove(0);
    let txs = Txs {
        t1: next(),
        t3: next(),
        t1b: next(),
        tca: next(),
        tra: next(),
        tua: next(),
        tcb: next(),
        trb: next(),
        t5: next(),
    };

    let mem_prefix = mem.clone();
    let mut mem_a = mem_prefix.clone();
    let mut a = Vec::new();
    let mut digests_a = digests.clone();
    while mem_a.height() < 60 {
        let block_txs = match mem_a.height() + 1 {
            21 => vec![txs.t1.clone(), txs.t3.clone(), txs.tca.clone()],
            24 => vec![txs.tra.clone()],
            26 => vec![txs.tua.clone()],
            _ => vec![],
        };
        a.push(mem_a.extend(m, block_txs));
        mem_a.check_supply().unwrap();
        digests_a.push(mem_a.state_digest());
    }
    let mut mem_b = mem_prefix.clone();
    let mut b = Vec::new();
    let mut digests_b = digests;
    while mem_b.height() < 61 {
        let h = mem_b.height() + 1;
        let block_txs = match h {
            21 => vec![txs.t1b.clone()],
            22 => vec![txs.tcb.clone(), txs.t5.clone()],
            25 => vec![txs.trb.clone()],
            _ => vec![],
        };
        // Another miner finds the first block; the usual miner the rest, so
        // it is paid on both branches (at different outpoints).
        b.push(mem_b.extend(if h == 21 { n } else { m }, block_txs));
        mem_b.check_supply().unwrap();
        digests_b.push(mem_b.state_digest());
    }
    Scenario {
        m,
        alice,
        bob,
        carol,
        dave,
        n,
        rewards,
        txs,
        prefix,
        a,
        b,
        digests_a,
        digests_b,
        mem_prefix,
        mem_a,
        mem_b,
    }
}

/// The long branches of the partition test: A to height 1,100, B to 1,150,
/// and an extension of A to 1,200.
pub struct Long {
    /// Blocks 21..=1100.
    pub a: Vec<Block>,
    /// Blocks 21..=1150.
    pub b: Vec<Block>,
    /// Blocks 1101..=1200 on top of `a`.
    pub a2: Vec<Block>,
    pub digest_a: Hash32,
    pub digest_b: Hash32,
    pub digest_a2: Hash32,
}

pub fn long() -> &'static Long {
    static L: OnceLock<Long> = OnceLock::new();
    L.get_or_init(|| {
        let s = scenario();
        let grow = |mem: &mut MemChain, to: u64| -> Vec<Block> {
            let mut v = Vec::new();
            while mem.height() < to {
                v.push(mem.extend(s.m, vec![]));
            }
            v
        };
        let mut mem_a = s.mem_a.clone();
        let mut a = s.a.clone();
        a.extend(grow(&mut mem_a, 1_100));
        let digest_a = mem_a.state_digest();
        let mut mem_b = s.mem_b.clone();
        let mut b = s.b.clone();
        b.extend(grow(&mut mem_b, 1_150));
        let digest_b = mem_b.state_digest();
        let a2 = grow(&mut mem_a, 1_200);
        mem_a.check_supply().unwrap();
        mem_b.check_supply().unwrap();
        Long {
            a,
            b,
            a2,
            digest_a,
            digest_b,
            digest_a2: mem_a.state_digest(),
        }
    })
}

// ---- raw access to the database (corruption tests) -------------------------

impl Chain {
    pub(crate) fn raw_get(&self, def: BytesDef, key: &[u8]) -> Option<Vec<u8>> {
        let r = self.db.begin_read().unwrap();
        let t = r.open_table(def).unwrap();
        t.get(key).unwrap().map(|g| g.value().to_vec())
    }
    /// Writes (or removes) one entry behind the store's back.
    pub(crate) fn raw_put(&self, def: BytesDef, key: &[u8], value: Option<&[u8]>) {
        let w = self.db.begin_write().unwrap();
        {
            let mut t = w.open_table(def).unwrap();
            match value {
                Some(v) => {
                    t.insert(key, v).unwrap();
                }
                None => {
                    t.remove(key).unwrap();
                }
            }
        }
        w.commit().unwrap();
    }
    pub(crate) fn raw_remove_u64(&self, def: U64Def, key: u64) {
        let w = self.db.begin_write().unwrap();
        w.open_table(def).unwrap().remove(key).unwrap();
        w.commit().unwrap();
    }
    /// Every entry of a table (an absent table is empty).
    pub(crate) fn raw_dump(&self, def: BytesDef) -> Vec<(Vec<u8>, Vec<u8>)> {
        let r = self.db.begin_read().unwrap();
        let Ok(t) = r.open_table(def) else {
            return Vec::new();
        };
        t.iter()
            .unwrap()
            .map(|e| {
                let (k, v) = e.unwrap();
                (k.value().to_vec(), v.value().to_vec())
            })
            .collect()
    }
    /// Flips one bit of a stored value.
    pub(crate) fn raw_flip(&self, def: BytesDef, key: &[u8], at: usize) {
        let mut v = self.raw_get(def, key).expect("entry to damage");
        let i = at % v.len();
        v[i] ^= 0x10;
        self.raw_put(def, key, Some(&v));
    }
}

// ---- a storage backend that can be photographed ----------------------------

#[derive(Debug, Default)]
struct MemFile {
    /// Everything written so far: what a killed process leaves in the file.
    written: Mutex<Vec<u8>>,
    /// The content at the last flush: what a power failure leaves.
    synced: Mutex<Vec<u8>>,
}

/// An in-memory database file. Clones share the file.
#[derive(Clone, Debug, Default)]
pub struct MemBackend(Arc<MemFile>);

impl MemBackend {
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self(Arc::new(MemFile {
            written: Mutex::new(bytes.clone()),
            synced: Mutex::new(bytes),
        }))
    }
    pub fn written(&self) -> Vec<u8> {
        self.0.written.lock().unwrap().clone()
    }
    pub fn synced(&self) -> Vec<u8> {
        self.0.synced.lock().unwrap().clone()
    }
    pub fn open(&self, options: StoreOptions) -> crate::Result<Chain> {
        let db = redb::Database::builder()
            .create_with_backend(self.clone())
            .map_err(crate::StoreError::from)?;
        Chain::from_database(db, Network::Devnet.params(), options)
    }
}

impl StorageBackend for MemBackend {
    fn len(&self) -> Result<u64, std::io::Error> {
        Ok(self.0.written.lock().unwrap().len() as u64)
    }
    fn read(&self, offset: u64, len: usize) -> Result<Vec<u8>, std::io::Error> {
        let data = self.0.written.lock().unwrap();
        let start = offset as usize;
        data.get(start..start + len)
            .map(<[u8]>::to_vec)
            .ok_or_else(|| std::io::Error::other("read beyond the end of the file"))
    }
    fn set_len(&self, len: u64) -> Result<(), std::io::Error> {
        self.0.written.lock().unwrap().resize(len as usize, 0);
        Ok(())
    }
    fn sync_data(&self, _eventual: bool) -> Result<(), std::io::Error> {
        let data = self.0.written.lock().unwrap().clone();
        *self.0.synced.lock().unwrap() = data;
        Ok(())
    }
    fn write(&self, offset: u64, data: &[u8]) -> Result<(), std::io::Error> {
        let mut file = self.0.written.lock().unwrap();
        let end = offset as usize + data.len();
        if file.len() < end {
            file.resize(end, 0);
        }
        file[offset as usize..end].copy_from_slice(data);
        Ok(())
    }
}
