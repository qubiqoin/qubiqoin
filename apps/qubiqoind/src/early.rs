//! Blocks that are valid except that they are dated too far ahead of this
//! node's clock (audit finding QBQ-A2-3).
//!
//! Consensus rule 3 refuses a block whose timestamp is more than
//! `MAX_FUTURE_DRIFT` (300) seconds after the node's clock, and rule 2a obliges
//! every child to carry its parent's timestamp or a later one. A miner that
//! dates a block at the edge of the limit by its own clock therefore makes
//! the block, and every child of it, "too early" for nodes whose clocks are a
//! few seconds behind. Such a block is not invalid (`CoreError::Future` is
//! checked last, after the proof of work): the specification says it is
//! reconsidered later. This node keeps it here and offers it again at the
//! first moment its clock admits it, instead of dropping it and waiting for a
//! peer to send it again. Nothing in consensus changes.
//!
//! Bounded against abuse: a block is kept only if it becomes acceptable
//! within [`EARLY_WINDOW`]; at most [`MAX_EARLY_BLOCKS`] blocks and
//! [`MAX_EARLY_BYTES`] bytes in all, and [`MAX_EARLY_PER_PEER`] from one
//! peer. When full, a block that is due sooner displaces the one due last.
//! Every kept block has passed the proof of work at its height, so filling
//! the set costs real work.

use qubiqoin_core::params::MAX_FUTURE_DRIFT;
use qubiqoin_core::{Block, Hash32};
use qubiqoin_p2p::PeerId;

/// How far beyond the consensus limit a block may be dated and still be
/// kept: 10 minutes, more than a desktop clock is plausibly off.
pub const EARLY_WINDOW: u64 = 600;
/// Most blocks kept.
pub const MAX_EARLY_BLOCKS: usize = 32;
/// Most blocks kept from one peer.
pub const MAX_EARLY_PER_PEER: usize = 4;
/// Most bytes kept, in encoded block size.
pub const MAX_EARLY_BYTES: usize = 16 << 20;

struct Entry {
    hash: Hash32,
    block: Block,
    from: PeerId,
    size: usize,
    /// The first moment (Unix seconds) the block is not too early:
    /// `timestamp - MAX_FUTURE_DRIFT`.
    due: u64,
}

/// The kept blocks.
#[derive(Default)]
pub struct EarlyBlocks {
    entries: Vec<Entry>,
    bytes: usize,
}

impl EarlyBlocks {
    /// Keeps `block` (from `from`, `size` bytes encoded), which this node
    /// found too early at `now`. Whether it is kept.
    pub fn add(&mut self, block: Block, from: PeerId, size: usize, now: u64) -> bool {
        let due = block.header.timestamp.saturating_sub(MAX_FUTURE_DRIFT);
        if due > now.saturating_add(EARLY_WINDOW) || size > MAX_EARLY_BYTES {
            return false;
        }
        let hash = block.hash();
        if self.entries.iter().any(|e| e.hash == hash) {
            return true;
        }
        if self.entries.iter().filter(|e| e.from == from).count() >= MAX_EARLY_PER_PEER {
            return false;
        }
        while self.entries.len() >= MAX_EARLY_BLOCKS || self.bytes + size > MAX_EARLY_BYTES {
            let (last, last_due) = match self.entries.iter().enumerate().max_by_key(|(_, e)| e.due)
            {
                Some((i, e)) => (i, e.due),
                None => return false,
            };
            if last_due <= due {
                return false;
            }
            let gone = self.entries.swap_remove(last);
            self.bytes -= gone.size;
        }
        self.bytes += size;
        self.entries.push(Entry {
            hash,
            block,
            from,
            size,
            due,
        });
        true
    }

    /// Takes every block that is due at `now`, the earliest first.
    pub fn take_due(&mut self, now: u64) -> Vec<(Block, PeerId, usize)> {
        let mut due: Vec<Entry> = Vec::new();
        let mut i = 0;
        while i < self.entries.len() {
            if self.entries[i].due <= now {
                let e = self.entries.swap_remove(i);
                self.bytes -= e.size;
                due.push(e);
            } else {
                i += 1;
            }
        }
        due.sort_by_key(|e| (e.due, e.block.header.height));
        due.into_iter().map(|e| (e.block, e.from, e.size)).collect()
    }

    /// When the next kept block is due.
    pub fn next_due(&self) -> Option<u64> {
        self.entries.iter().map(|e| e.due).min()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(nonce: u64, timestamp: u64) -> Block {
        let params = qubiqoin_core::Network::Devnet.params();
        let mut b = qubiqoin_core::types::genesis_block(&params);
        b.header.nonce = nonce;
        b.header.timestamp = timestamp;
        b
    }

    #[test]
    fn early_blocks_are_kept_until_due_and_bounded() {
        let now = 1_800_000_000;
        let mut e = EarlyBlocks::default();
        // Due in 10 s (dated 310 s ahead): kept; beyond the window: not.
        assert!(e.add(block(1, now + 310), 1, 400, now));
        assert!(!e.add(
            block(2, now + MAX_FUTURE_DRIFT + EARLY_WINDOW + 1),
            1,
            400,
            now
        ));
        assert!(e.add(block(3, now + MAX_FUTURE_DRIFT + EARLY_WINDOW), 1, 400, now));
        // The same block twice is kept once.
        assert!(e.add(block(1, now + 310), 2, 400, now));
        assert_eq!(e.len(), 2);
        assert_eq!(e.next_due(), Some(now + 10));
        assert!(e.take_due(now + 9).is_empty());
        let due = e.take_due(now + 10);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].0.header.nonce, 1);
        assert_eq!((due[0].1, due[0].2), (1, 400));
        assert_eq!((e.len(), e.bytes()), (1, 400));
        // At most four from one peer.
        let mut e = EarlyBlocks::default();
        for i in 0..MAX_EARLY_PER_PEER as u64 {
            assert!(e.add(block(i, now + 400), 7, 100, now));
        }
        assert!(!e.add(block(99, now + 400), 7, 100, now));
        assert!(e.add(block(99, now + 400), 8, 100, now));
        // Full: one due sooner displaces the one due last; one due later
        // does not get in.
        let mut e = EarlyBlocks::default();
        for i in 0..MAX_EARLY_BLOCKS as u64 {
            assert!(e.add(block(i, now + 400 + i), i, 100, now));
        }
        assert!(!e.add(block(1000, now + 900), 1000, 100, now));
        assert!(e.add(block(1001, now + 301), 1001, 100, now));
        assert_eq!(e.len(), MAX_EARLY_BLOCKS);
        let all = e.take_due(u64::MAX);
        assert_eq!(all.len(), MAX_EARLY_BLOCKS);
        assert_eq!(all[0].0.header.nonce, 1001, "the earliest first");
        assert!(
            !all.iter()
                .any(|b| b.0.header.nonce == MAX_EARLY_BLOCKS as u64 - 1),
            "the one due last was displaced"
        );
        assert_eq!(e.bytes(), 0);
        // Bytes are bounded too.
        let mut e = EarlyBlocks::default();
        assert!(!e.add(block(1, now + 310), 1, MAX_EARLY_BYTES + 1, now));
        assert!(e.add(block(1, now + 320), 1, MAX_EARLY_BYTES / 2, now));
        assert!(e.add(block(2, now + 310), 2, MAX_EARLY_BYTES / 2, now));
        assert!(e.add(block(3, now + 305), 3, MAX_EARLY_BYTES / 2, now));
        assert_eq!(e.bytes(), MAX_EARLY_BYTES);
        assert_eq!(e.take_due(u64::MAX).len(), 2);
    }
}
