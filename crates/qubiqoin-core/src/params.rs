// Derived from Genoryn Krypton (krypton-core/src/params.rs); see NOTICE.

//! Network parameters and consensus limits (specification sections 2, 13, 14).
//!
//! # Mainnet is frozen
//!
//! The mainnet genesis block was frozen on 2026-12-05 16:42 UTC. Its genesis time
//! [`MAINNET_GENESIS_TIME`], its initial difficulty
//! [`MAINNET_INITIAL_DIFFICULTY`] and its launch anchor
//! [`MAINNET_LAUNCH_ANCHOR`] are the launch values and never change: other
//! values are another chain. The genesis block hash is
//! [`MAINNET_GENESIS_HASH`]. **Node, miner and wallet software must refuse
//! to run on a network whose `is_launched()` is false** (a mainnet without
//! its anchor).

use crate::Hash32;
use crate::emission::COIN;
use qubiqoin_crypto::domains;
use qubiqoin_pow::PowParams;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Network {
    Mainnet,
    Testnet,
    Devnet,
}

/// The fair-launch anchor: a Bitcoin block mined *after* the launch was announced.
/// Its hash is part of the genesis, which proves nobody mined before that moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaunchAnchor {
    pub bitcoin_height: u64,
    /// Bitcoin block hash as 64 lower-case hex characters.
    pub bitcoin_hash: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainParams {
    pub network: Network,
    pub name: &'static str,
    pub chain_id: &'static str,
    pub magic: [u8; 4],
    pub p2p_port: u16,
    pub api_port: u16,
    /// Human-readable part of addresses (specification section 7).
    pub address_hrp: &'static str,
    pub genesis_time: u64,
    pub genesis_message: &'static str,
    pub launch_anchor: Option<LaunchAnchor>,
    pub initial_difficulty: u128,
    pub pow: PowParams,
    /// Name of the proof-of-work parameter set as the genesis commitment
    /// spells it: "STANDARD" or "DEVNET".
    pub pow_name: &'static str,
    /// Blocks before a reward output becomes spendable.
    pub reward_maturity: u64,
    /// Credits accrue per miner and are paid as one output this many blocks
    /// after the first credit.
    pub payout_interval: u64,
    /// First height at which a Q-ID name can be registered.
    pub qid_open_height: u64,
    /// Minimum age in blocks of the NAME_COMMIT output a registration spends.
    pub qid_commit_min: u64,
    /// Maximum age in blocks of the NAME_COMMIT output a registration spends.
    pub qid_commit_max: u64,
    /// Blocks a registration or renewal adds to a name's expiry.
    pub qid_period: u64,
    /// Blocks after expiry during which only the owner can renew the name.
    pub qid_grace: u64,
    pub seeds: &'static [&'static str],
    /// A main-chain block this release vouches for. Light clients require it in the chain
    /// they are shown and refuse headers above it with far less difficulty, so a server
    /// cannot present a cheap low-difficulty chain. Full nodes refuse chains without it,
    /// and keep every side branch until their chain carries its work. Not a consensus
    /// rule: block validity does not change, only which of two valid chains a node keeps.
    /// There is no checkpoint at launch.
    pub checkpoint: Option<Checkpoint>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub height: u64,
    /// Block hash (hex).
    pub hash: &'static str,
    pub difficulty: u128,
    /// Total work of the chain up to and including this block: no chain a node follows
    /// can honestly carry less (the minimum chain work).
    pub work: u128,
}

impl Checkpoint {
    /// Lowest difficulty a light client accepts above the checkpoint (a 16-fold drop in
    /// hashrate after the release would need a new one).
    pub fn min_difficulty(&self) -> u128 {
        (self.difficulty / 16).max(1)
    }
}

/// Message committed by the mainnet genesis block.
pub const GENESIS_MESSAGE: &str =
    "QUBIQOIN: open money, built to endure. Two post-quantum signatures on every spend.";
pub const TESTNET_GENESIS_MESSAGE: &str = "QUBIQOIN testnet";
pub const DEVNET_GENESIS_MESSAGE: &str = "QUBIQOIN devnet";

/// Mainnet genesis time: 2026-12-05 16:42:00 UTC. Frozen.
pub const MAINNET_GENESIS_TIME: u64 = 1_796_488_920;
/// Mainnet initial difficulty (decision 0004). Frozen.
pub const MAINNET_INITIAL_DIFFICULTY: u128 = 6_000_000_000;
/// The Bitcoin block the mainnet genesis commits to (specification section
/// 13). Frozen. Chosen and checked with tools/dev/bitcoin-anchor.ps1.
pub const MAINNET_LAUNCH_ANCHOR: LaunchAnchor = LaunchAnchor {
    bitcoin_height: 978_903,
    bitcoin_hash: "00000000000000000000f64a8cb7cd7e138008a84e5fcaa2dfbbe04d28d3526c",
};
/// Hash of the mainnet genesis block, as the independent reference
/// implementation (tools/refimpl) computed it at the freeze.
pub const MAINNET_GENESIS_HASH: &str =
    "35c24199af6d1cb24224ef879f74d78bd8e28cbbc908db5694a7d89c57fd413d";

/// Genesis time of the test networks: 2026-12-04 00:00:00 UTC.
pub const TEST_NETWORKS_GENESIS_TIME: u64 = 1_796_342_400;

/// The last part of the genesis commitment: the algorithms of this chain.
pub const GENESIS_ALGORITHMS: &str = "KryptoHash-v1|PQ-DUAL-v1:ML-DSA-87+SLH-DSA-SHAKE-256s|Policy-v1|Sighash-v1|EMA-60|Shares-v1|QID-v1|Filter-v1";

impl Network {
    pub const ALL: [Network; 3] = [Network::Mainnet, Network::Testnet, Network::Devnet];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "mainnet" => Some(Self::Mainnet),
            "testnet" => Some(Self::Testnet),
            "devnet" => Some(Self::Devnet),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mainnet => "mainnet",
            Self::Testnet => "testnet",
            Self::Devnet => "devnet",
        }
    }
    pub fn id(self) -> u8 {
        match self {
            Self::Mainnet => 1,
            Self::Testnet => 2,
            Self::Devnet => 3,
        }
    }
    pub fn from_id(id: u8) -> Option<Self> {
        match id {
            1 => Some(Self::Mainnet),
            2 => Some(Self::Testnet),
            3 => Some(Self::Devnet),
            _ => None,
        }
    }

    pub fn params(self) -> ChainParams {
        match self {
            // FROZEN: see the module documentation.
            Self::Mainnet => ChainParams {
                network: self,
                name: "QUBIQOIN",
                chain_id: "qubiqoin-mainnet-1",
                magic: *b"QBQ1",
                p2p_port: 40333,
                api_port: 40334,
                address_hrp: "qbq",
                genesis_time: MAINNET_GENESIS_TIME,
                genesis_message: GENESIS_MESSAGE,
                launch_anchor: Some(MAINNET_LAUNCH_ANCHOR),
                initial_difficulty: MAINNET_INITIAL_DIFFICULTY,
                pow: PowParams::STANDARD,
                pow_name: "STANDARD",
                reward_maturity: 100,
                payout_interval: 360,
                qid_open_height: 1_440,
                qid_commit_min: 6,
                qid_commit_max: 4_320,
                qid_period: 525_600,
                qid_grace: 43_200,
                seeds: &["seed1.qubiqoin.com:40333"],
                checkpoint: None,
            },
            Self::Testnet => ChainParams {
                network: self,
                name: "QUBIQOIN Testnet",
                chain_id: "qubiqoin-testnet-1",
                magic: *b"QBT1",
                p2p_port: 41333,
                api_port: 41334,
                address_hrp: "tqbq",
                genesis_time: TEST_NETWORKS_GENESIS_TIME,
                genesis_message: TESTNET_GENESIS_MESSAGE,
                launch_anchor: None,
                initial_difficulty: 20_000_000,
                pow: PowParams::STANDARD,
                pow_name: "STANDARD",
                reward_maturity: 20,
                payout_interval: 360,
                qid_open_height: 20,
                qid_commit_min: 2,
                qid_commit_max: 4_320,
                qid_period: 2_000,
                qid_grace: 200,
                seeds: &[],
                checkpoint: None,
            },
            Self::Devnet => ChainParams {
                network: self,
                name: "QUBIQOIN Devnet",
                chain_id: "qubiqoin-devnet-1",
                magic: *b"QBD1",
                p2p_port: 42333,
                api_port: 42334,
                address_hrp: "dqbq",
                genesis_time: TEST_NETWORKS_GENESIS_TIME,
                genesis_message: DEVNET_GENESIS_MESSAGE,
                launch_anchor: None,
                initial_difficulty: 200,
                pow: PowParams::DEVNET,
                pow_name: "DEVNET",
                reward_maturity: 2,
                payout_interval: 4,
                qid_open_height: 5,
                qid_commit_min: 2,
                qid_commit_max: 4_320,
                qid_period: 60,
                qid_grace: 20,
                seeds: &[],
                checkpoint: None,
            },
        }
    }
}

impl ChainParams {
    /// Whether this network exists: for mainnet, whether it carries its
    /// launch anchor. Software must refuse to run a network that is not
    /// launched (see the module documentation).
    pub fn is_launched(&self) -> bool {
        self.network != Network::Mainnet || self.launch_anchor.is_some()
    }
    /// Whether these parameters describe a network the rules allow
    /// (specification section 2): the initial difficulty is at least
    /// [`MIN_INITIAL_DIFFICULTY`], or at least 1 on devnet.
    ///
    /// Below a block difficulty of 64 the share target is 1, which every
    /// header meets, so shares cost no work and one block can take the whole
    /// reward pool (audit finding QBQ-C-6). A network with value must start
    /// far above that. Header validation refuses parameters that fail this
    /// check ([`crate::consensus::check_header`]); node, miner and wallet
    /// software should call it at start, next to [`Self::is_launched`], to
    /// report the reason before any block is looked at.
    pub fn validate(&self) -> crate::Result<()> {
        let min = match self.network {
            Network::Devnet => 1,
            Network::Mainnet | Network::Testnet => MIN_INITIAL_DIFFICULTY,
        };
        if self.initial_difficulty < min {
            return Err(crate::CoreError::Invalid(
                "network parameters: the initial difficulty is below the minimum",
            ));
        }
        Ok(())
    }
    /// `u64(bitcoin_height) || bitcoin_block_hash_hex_ascii`, or empty on
    /// networks without an anchor.
    pub fn anchor_bytes(&self) -> Vec<u8> {
        match self.launch_anchor {
            Some(a) => {
                let mut v = a.bitcoin_height.to_le_bytes().to_vec();
                v.extend_from_slice(a.bitcoin_hash.as_bytes());
                v
            }
            None => Vec::new(),
        }
    }
    /// The 38 parts of the genesis commitment, in the order of specification
    /// section 13.
    pub fn genesis_parts(&self) -> Vec<Vec<u8>> {
        let u64le = |v: u64| v.to_le_bytes().to_vec();
        let u128le = |v: u128| v.to_le_bytes().to_vec();
        vec![
            self.chain_id.as_bytes().to_vec(),
            self.genesis_message.as_bytes().to_vec(),
            self.anchor_bytes(),
            vec![self.network.id()],
            self.pow_name.as_bytes().to_vec(),
            u128le(self.initial_difficulty),
            u64le(crate::emission::INITIAL_SUBSIDY),
            u64le(crate::emission::HALVING_INTERVAL),
            u64le(crate::emission::MAX_SUPPLY),
            u64le(self.reward_maturity),
            u64le(self.payout_interval),
            u128le(SHARE_RATIO),
            u64le(SHARE_WINDOW),
            u128le(POOL_SPREAD),
            u128le(MAX_SHARE_WEIGHT),
            u64le(MAX_SHARES_PER_BLOCK as u64),
            u64le(MAX_PAYOUTS_PER_BLOCK as u64),
            u64le(crate::difficulty::TARGET_SPACING),
            u64le(crate::difficulty::AVERAGING_BLOCKS),
            u128le(MIN_INITIAL_DIFFICULTY),
            u64le(MEDIAN_TIME_WINDOW as u64),
            u64le(MAX_FUTURE_DRIFT),
            u64le(MAX_BLOCK_BYTES as u64),
            u64le(MAX_TX_BYTES as u64),
            u64le(MAX_BRANCHES as u64),
            u64le(MAX_KEYS_PER_BRANCH as u64),
            u64le(MAX_DATA_BYTES as u64),
            u64le(self.qid_open_height),
            u64le(self.qid_commit_min),
            u64le(self.qid_commit_max),
            u64le(self.qid_period),
            u64le(self.qid_grace),
            u64le(NAME_MIN_LEN as u64),
            u64le(NAME_MAX_LEN as u64),
            u64le(NAME_FEE_LEN_3),
            u64le(NAME_FEE_LEN_4),
            u64le(NAME_FEE_LEN_5_PLUS),
            GENESIS_ALGORITHMS.as_bytes().to_vec(),
        ]
    }
    /// Commitment to every consensus parameter; changes produce a different
    /// chain (specification section 13).
    pub fn genesis_prev(&self) -> Hash32 {
        let parts = self.genesis_parts();
        let refs: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
        qubiqoin_crypto::hash::tagged_parts(domains::GENESIS, &refs)
    }
    /// Hash of this network's genesis block (the proof-of-work chain seed).
    pub fn genesis_hash(&self) -> Hash32 {
        crate::types::genesis_block(self).hash()
    }
    /// `DOMAIN = HP("Qubiqoin/domain/v1", chain_id, genesis_hash)`: binds
    /// signatures to one network and one genesis (specification section 2).
    pub fn domain(&self) -> Hash32 {
        crate::sighash::domain(self.chain_id, &self.genesis_hash())
    }
}

// Consensus limits shared by all networks (specification section 14).
pub const MAX_BLOCK_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_TX_BYTES: usize = 1024 * 1024;
pub const MAX_POLICY_BYTES: usize = 4_538;
pub const MAX_BRANCHES: usize = 8;
pub const MAX_KEYS_PER_BRANCH: usize = 16;
pub const MAX_SHARES_PER_BLOCK: usize = 256;
pub const MAX_PAYOUTS_PER_BLOCK: usize = 64;
pub const MAX_DATA_BYTES: usize = 80;
pub const NAME_MIN_LEN: usize = 3;
pub const NAME_MAX_LEN: usize = 32;

pub const MEDIAN_TIME_WINDOW: usize = 11;
/// Maximum seconds a block timestamp may lie in the future.
pub const MAX_FUTURE_DRIFT: u64 = 300;

// Proportional mining rewards (shares). Unchanged from upstream except
// SHARE_WINDOW, see below.
/// A share needs 1/SHARE_RATIO of the block work: the network finds about this many
/// shares per block, so every miner earns in proportion to its hashrate.
pub const SHARE_RATIO: u128 = 32;
/// A share may be credited by a block at height `h` only if
/// `share.height + SHARE_WINDOW > h`.
///
/// Upstream uses 32. QUBIQOIN uses 4 (decision 0002): with a long window a
/// miner can hold its shares back and publish them when the public reward
/// pool is full, which was measured to pay 26 to 28 percent more than its
/// hashrate share, and a large miner can fill one block with hoarded shares
/// and take the whole pool. At 4 the measured residual is about 3 percent and
/// stuffing no longer works; shorter windows let a large miner expire other
/// miners' shares by leaving them out. See docs/research/reward-economics.md.
pub const SHARE_WINDOW: u64 = 4;
/// Each share is credited `pool * weight / (POOL_SPREAD * SHARE_RATIO * difficulty)`:
/// the reward pool drains over about POOL_SPREAD blocks, independent of who mines.
pub const POOL_SPREAD: u128 = 8;
/// A share weighs at most this many block difficulties (bounds old high-difficulty shares).
pub const MAX_SHARE_WEIGHT: u128 = 4;
/// The least initial difficulty of a network other than devnet
/// (specification section 2, audit finding QBQ-C-6).
///
/// The share target is `max(1, difficulty / SHARE_RATIO)` in whole numbers.
/// Below a difficulty of `2 * SHARE_RATIO = 64` it is 1 and shares are
/// free; close above, the ratio between a block and a share is far from
/// [`SHARE_RATIO`]. At this bound the ratio is within 0.004 percent of 32
/// and the difficulty is more than 15,000 times the range of free shares.
/// See [`ChainParams::validate`]. It also bounds the floor of the difficulty
/// rule (section 8.4, [`crate::difficulty::floor`]), so the genesis commits
/// to it (section 13).
pub const MIN_INITIAL_DIFFICULTY: u128 = 1_000_000;

// Q-ID fees for REGISTER and RENEW, by name length (specification section 9.4).
pub const NAME_FEE_LEN_3: u64 = 50 * COIN;
pub const NAME_FEE_LEN_4: u64 = 10 * COIN;
pub const NAME_FEE_LEN_5_PLUS: u64 = COIN;

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_crypto::hash::tagged_parts;

    #[test]
    fn network_table() {
        // Specification section 2, row by row: network, chain id, magic,
        // network id, P2P port, API port, HRP, maturity, payout interval,
        // proof-of-work parameters.
        type Row = (
            Network,
            &'static str,
            &'static [u8; 4],
            u8,
            u16,
            u16,
            &'static str,
            u64,
            u64,
            PowParams,
        );
        let rows: [Row; 3] = [
            (
                Network::Mainnet,
                "qubiqoin-mainnet-1",
                b"QBQ1",
                1,
                40333,
                40334,
                "qbq",
                100,
                360,
                PowParams::STANDARD,
            ),
            (
                Network::Testnet,
                "qubiqoin-testnet-1",
                b"QBT1",
                2,
                41333,
                41334,
                "tqbq",
                20,
                360,
                PowParams::STANDARD,
            ),
            (
                Network::Devnet,
                "qubiqoin-devnet-1",
                b"QBD1",
                3,
                42333,
                42334,
                "dqbq",
                2,
                4,
                PowParams::DEVNET,
            ),
        ];
        for (net, chain_id, magic, id, p2p, api, hrp, maturity, interval, pow) in rows {
            let p = net.params();
            assert_eq!(p.network, net);
            assert_eq!(p.chain_id, chain_id);
            assert_eq!(&p.magic, magic);
            assert_eq!(net.id(), id);
            assert_eq!(Network::from_id(id), Some(net));
            assert_eq!(Network::parse(net.as_str()), Some(net));
            assert_eq!(p.p2p_port, p2p);
            assert_eq!(p.api_port, api);
            assert_eq!(p.address_hrp, hrp);
            assert_eq!(p.reward_maturity, maturity);
            assert_eq!(p.payout_interval, interval);
            assert_eq!(p.pow, pow);
            assert!(p.checkpoint.is_none(), "no checkpoint at launch");
        }
        let qid: [(Network, u64, u64, u64, u64, u64); 3] = [
            (Network::Mainnet, 1_440, 6, 4_320, 525_600, 43_200),
            (Network::Testnet, 20, 2, 4_320, 2_000, 200),
            (Network::Devnet, 5, 2, 4_320, 60, 20),
        ];
        for (net, open, min, max, period, grace) in qid {
            let p = net.params();
            assert_eq!(p.qid_open_height, open);
            assert_eq!(p.qid_commit_min, min);
            assert_eq!(p.qid_commit_max, max);
            assert_eq!(p.qid_period, period);
            assert_eq!(p.qid_grace, grace);
        }
        assert_eq!(Network::from_id(0), None);
        assert_eq!(Network::from_id(4), None);
        assert_eq!(Network::parse("Mainnet"), None);
        assert_eq!(
            Network::Mainnet.params().seeds,
            ["seed1.qubiqoin.com:40333"]
        );
        assert!(Network::Testnet.params().seeds.is_empty());
        assert!(Network::Devnet.params().seeds.is_empty());
    }

    #[test]
    fn standard_and_devnet_pow_parameters() {
        // Specification section 8.3.
        let s = PowParams::STANDARD;
        assert_eq!(s.cache_items, 1 << 18);
        assert_eq!(s.dataset_init_bytes, 2 << 30);
        assert_eq!(s.dataset_growth_bytes, 4 << 20);
        assert_eq!(s.dataset_max_bytes, 12 << 30);
        let d = PowParams::DEVNET;
        assert_eq!(d.cache_items, 1 << 12);
        assert_eq!(d.dataset_init_bytes, 8 << 20);
        assert_eq!(d.dataset_growth_bytes, 1 << 20);
        assert_eq!(d.dataset_max_bytes, 32 << 20);
        assert_eq!(qubiqoin_pow::EPOCH_LENGTH, 16_384);
    }

    #[test]
    fn limits() {
        // Specification section 14.
        assert_eq!(MAX_BLOCK_BYTES, 4_194_304);
        assert_eq!(MAX_TX_BYTES, 1_048_576);
        assert_eq!(MAX_POLICY_BYTES, 4_538);
        assert_eq!(MAX_BRANCHES, 8);
        assert_eq!(MAX_KEYS_PER_BRANCH, 16);
        assert_eq!(MAX_SHARES_PER_BLOCK, 256);
        assert_eq!(MAX_PAYOUTS_PER_BLOCK, 64);
        assert_eq!(MAX_DATA_BYTES, 80);
        assert_eq!((NAME_MIN_LEN, NAME_MAX_LEN), (3, 32));
        // The largest policy: 8 branches of 16 keys with every condition.
        assert_eq!(2 + 8 * (3 + 16 * 32 + 32 + 8 + 8 + 4), MAX_POLICY_BYTES);
        assert_eq!(NAME_FEE_LEN_3, 5_000_000_000);
        assert_eq!(NAME_FEE_LEN_4, 1_000_000_000);
        assert_eq!(NAME_FEE_LEN_5_PLUS, 100_000_000);
    }

    #[test]
    fn mainnet_is_frozen() {
        let m = Network::Mainnet.params();
        assert_eq!(m.launch_anchor, Some(MAINNET_LAUNCH_ANCHOR));
        assert!(m.is_launched());
        assert_eq!(m.genesis_time, MAINNET_GENESIS_TIME);
        assert_eq!(m.initial_difficulty, MAINNET_INITIAL_DIFFICULTY);
        assert_eq!(m.validate(), Ok(()));
        assert_eq!(
            m.genesis_message,
            "QUBIQOIN: open money, built to endure. Two post-quantum signatures on every spend."
        );
        assert!(Network::Testnet.params().is_launched());
        assert!(Network::Devnet.params().is_launched());
        // The anchor: a Bitcoin block hash in display order, lower-case hex.
        let a = MAINNET_LAUNCH_ANCHOR;
        assert_eq!(a.bitcoin_hash.len(), 64);
        assert!(
            a.bitcoin_hash
                .bytes()
                .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        );
        let mut anchor = a.bitcoin_height.to_le_bytes().to_vec();
        anchor.extend_from_slice(a.bitcoin_hash.as_bytes());
        assert_eq!(m.anchor_bytes(), anchor);
        assert_eq!(anchor.len(), 72);
        // The genesis block hash the reference implementation computed.
        assert_eq!(hex::encode(m.genesis_hash()), MAINNET_GENESIS_HASH);
        // Without its anchor mainnet is not launched, and the anchor is part
        // of the genesis commitment.
        let mut unanchored = m.clone();
        unanchored.launch_anchor = None;
        assert!(!unanchored.is_launched());
        assert!(unanchored.anchor_bytes().is_empty());
        assert_ne!(unanchored.genesis_prev(), m.genesis_prev());
    }

    /// Specification section 2, minimum initial difficulty (QBQ-C-6).
    #[test]
    fn initial_difficulty_has_a_minimum_except_on_devnet() {
        assert_eq!(MIN_INITIAL_DIFFICULTY, 1_000_000);
        // The share target is 1 below 64: the range the bound keeps a
        // network with value away from.
        assert_eq!(2 * SHARE_RATIO, 64);
        const { assert!(MIN_INITIAL_DIFFICULTY > 15_000 * 2 * SHARE_RATIO) };
        // The three networks as they are defined, the mainnet placeholder
        // included: whoever freezes mainnet below the bound fails here.
        for net in Network::ALL {
            assert_eq!(net.params().validate(), Ok(()), "{net:?}");
        }
        assert!(Network::Mainnet.params().initial_difficulty >= MIN_INITIAL_DIFFICULTY);
        assert!(Network::Testnet.params().initial_difficulty >= MIN_INITIAL_DIFFICULTY);
        let refused = Err(crate::CoreError::Invalid(
            "network parameters: the initial difficulty is below the minimum",
        ));
        for net in [Network::Mainnet, Network::Testnet] {
            for (d, ok) in [
                (0u128, false),
                (1, false),
                (40, false),
                (63, false),
                (64, false),
                (200, false),
                (MIN_INITIAL_DIFFICULTY - 1, false),
                (MIN_INITIAL_DIFFICULTY, true),
                (MIN_INITIAL_DIFFICULTY + 1, true),
                (u128::MAX, true),
            ] {
                let mut p = net.params();
                p.initial_difficulty = d;
                assert_eq!(
                    p.validate(),
                    if ok { Ok(()) } else { refused.clone() },
                    "{net:?} {d}"
                );
            }
        }
        // Devnet is the development network: any difficulty of at least 1.
        for (d, ok) in [(0u128, false), (1, true), (40, true), (200, true)] {
            let mut p = Network::Devnet.params();
            p.initial_difficulty = d;
            assert_eq!(p.validate().is_ok(), ok, "devnet {d}");
        }
    }

    #[test]
    fn test_network_values() {
        let d = Network::Devnet.params();
        assert_eq!(d.initial_difficulty, 200);
        assert_eq!(d.genesis_message, "QUBIQOIN devnet");
        assert_eq!(d.genesis_time, 1_796_342_400);
        let t = Network::Testnet.params();
        assert_eq!(t.initial_difficulty, 20_000_000);
        assert_eq!(t.genesis_message, "QUBIQOIN testnet");
        assert_eq!(t.genesis_time, 1_796_342_400);
    }

    /// Specification section 13, written out with literal numbers.
    #[test]
    fn genesis_prev_matches_the_specification() {
        let p = Network::Devnet.params();
        let want = tagged_parts(
            "Qubiqoin/genesis/v1",
            &[
                b"qubiqoin-devnet-1",
                b"QUBIQOIN devnet",
                b"",
                &[3u8],
                b"DEVNET",
                &200u128.to_le_bytes(),
                &500_000_000u64.to_le_bytes(),
                &2_100_000u64.to_le_bytes(),
                &2_100_000_000_000_000u64.to_le_bytes(),
                &2u64.to_le_bytes(),
                &4u64.to_le_bytes(),
                &32u128.to_le_bytes(),
                &4u64.to_le_bytes(), // share window (decision 0002)
                &8u128.to_le_bytes(),
                &4u128.to_le_bytes(),
                &256u64.to_le_bytes(),
                &64u64.to_le_bytes(),
                &60u64.to_le_bytes(),
                &60u64.to_le_bytes(),        // averaging constant N (decision 0004)
                &1_000_000u128.to_le_bytes(), // minimum difficulty bound
                &11u64.to_le_bytes(),
                &300u64.to_le_bytes(),
                &4_194_304u64.to_le_bytes(),
                &1_048_576u64.to_le_bytes(),
                &8u64.to_le_bytes(),
                &16u64.to_le_bytes(),
                &80u64.to_le_bytes(),
                &5u64.to_le_bytes(),
                &2u64.to_le_bytes(),
                &4_320u64.to_le_bytes(),
                &60u64.to_le_bytes(),
                &20u64.to_le_bytes(),
                &3u64.to_le_bytes(),
                &32u64.to_le_bytes(),
                &5_000_000_000u64.to_le_bytes(),
                &1_000_000_000u64.to_le_bytes(),
                &100_000_000u64.to_le_bytes(),
                b"KryptoHash-v1|PQ-DUAL-v1:ML-DSA-87+SLH-DSA-SHAKE-256s|Policy-v1|Sighash-v1|EMA-60|Shares-v1|QID-v1|Filter-v1",
            ],
        );
        assert_eq!(p.genesis_parts().len(), 38);
        assert_eq!(p.genesis_prev(), want);
        // Every network, and every parameter, gives another commitment.
        let all: Vec<Hash32> = Network::ALL
            .iter()
            .map(|n| n.params().genesis_prev())
            .collect();
        assert_ne!(all[0], all[1]);
        assert_ne!(all[0], all[2]);
        assert_ne!(all[1], all[2]);
        let base = p.genesis_prev();
        let changes: [fn(&mut ChainParams); 12] = [
            |p| p.network = Network::Testnet,
            |p| p.pow_name = "STANDARD",
            |p| p.initial_difficulty += 1,
            |p| p.chain_id = "qubiqoin-devnet-2",
            |p| p.genesis_message = "another",
            |p| p.reward_maturity += 1,
            |p| p.payout_interval += 1,
            |p| p.qid_open_height += 1,
            |p| p.qid_commit_min += 1,
            |p| p.qid_commit_max += 1,
            |p| p.qid_period += 1,
            |p| p.qid_grace += 1,
        ];
        for change in changes {
            let mut q = p.clone();
            change(&mut q);
            assert_ne!(q.genesis_prev(), base);
        }
    }

    #[test]
    fn domains_differ_per_network() {
        let d: Vec<Hash32> = Network::ALL.iter().map(|n| n.params().domain()).collect();
        assert_ne!(d[0], d[1]);
        assert_ne!(d[0], d[2]);
        assert_ne!(d[1], d[2]);
        let p = Network::Devnet.params();
        assert_eq!(
            p.domain(),
            tagged_parts(
                "Qubiqoin/domain/v1",
                &[b"qubiqoin-devnet-1", &p.genesis_hash()]
            )
        );
    }
}
