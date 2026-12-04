// Derived from Genoryn Krypton (krypton-store/examples/partition_fixture.rs); see NOTICE.

//! Builds the chain databases of two devnet nodes that were cut apart and mined on their
//! own: `common` blocks they share, then `a` blocks on one side and `b` on the other, one
//! block a minute from the genesis time on, so every timestamp is in the past and a real
//! node accepts them. For the end-to-end test of a long partition healing between nodes.
//!
//!   cargo run --release -p qubiqoin-store --example partition_fixture -- <dir a> <dir b> <common> <a> <b>
use qubiqoin_core::Network;
use qubiqoin_store::{Chain, Outcome};

fn mine(c: &Chain, miner: u8, now: u64) -> qubiqoin_core::Block {
    let mut b = c
        .template([miner; 32], vec![], vec![], c.tip().header.timestamp + 60)
        .expect("template");
    while !c.pow.verify(
        b.header.height,
        &b.header.pow_hash(),
        b.header.nonce,
        b.header.difficulty,
    ) {
        b.header.nonce += 1;
    }
    assert_eq!(
        c.process_block(&b, now).expect("block"),
        Outcome::Connected { reorg_depth: 0 }
    );
    b
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    assert_eq!(a.len(), 5, "usage: <dir a> <dir b> <common> <a> <b>");
    let (common, na, nb): (usize, usize, usize) = (
        a[2].parse().expect("common"),
        a[3].parse().expect("a"),
        a[4].parse().expect("b"),
    );
    let now = qubiqoin_core::now();
    let ca = Chain::open(std::path::Path::new(&a[0]), Network::Devnet).expect("open a");
    let cb = Chain::open(std::path::Path::new(&a[1]), Network::Devnet).expect("open b");
    for _ in 0..common {
        let blk = mine(&ca, 1, now);
        cb.process_block(&blk, now).expect("common block");
    }
    // Each side pays its own miner, so the two branches differ from their first block.
    for _ in 0..na {
        mine(&ca, 2, now);
    }
    for _ in 0..nb {
        mine(&cb, 3, now);
    }
    for (name, c) in [("a", &ca), ("b", &cb)] {
        let t = c.tip();
        println!(
            "{name}: height {} work {} tip {} last timestamp {}",
            t.height(),
            t.work,
            hex::encode(t.hash),
            t.header.timestamp
        );
    }
}
