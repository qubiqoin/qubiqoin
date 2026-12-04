// Derived from Genoryn Krypton (apps/krypton-miner/src/main.rs, `Work`,
// `verify_work`); see NOTICE.

//! Turning a node's template into work, trusting nothing but the job id.
//!
//! The miner is told one thing by its user: the payout address. From the
//! address alone it derives the network, that network's genesis block (the
//! proof-of-work chain seed) and the policy commitment that must be paid.
//! A template (`POST /v1/mining/template`, `docs/spec/api.md`) is accepted
//! only if:
//!
//! * `header` is the hex of exactly 300 bytes that decode as a block header;
//! * the header's `miner` field **is the commitment of the configured
//!   address**: a node cannot make this miner work for someone else, and
//!   since `miner` is inside the proof-of-work input, work found for this
//!   header can never be credited to anyone else;
//! * the header is unmined work for a real block: height at least 1, nonce
//!   zero, difficulty at least 1, and a height the network can have reached;
//! * the `height`, `difficulty`, `share_difficulty`, `epoch` and `seed`
//!   fields beside the header agree with what the miner derives from the
//!   header and from its own genesis block. In particular the epoch seed
//!   must be the one of this network: a node on another chain is refused.
//!
//! Everything that is then mined (the hash to grind, the share target, the
//! epoch) comes from the header and the address, not from the fields beside
//! it.

use qubiqoin_core::address::Address;
use qubiqoin_core::params::ChainParams;
use qubiqoin_core::types::{BlockHeader, HEADER_LEN};
use qubiqoin_core::{Hash32, Network};
use serde_json::Value;

/// The longest job id the miner echoes back to a node.
pub const MAX_JOB_ID_LEN: usize = 128;

/// What the miner derives from the payout address, once, at start.
#[derive(Clone, Debug)]
pub struct Chain {
    pub network: Network,
    pub params: ChainParams,
    /// Hash of the network's genesis block: the proof-of-work chain seed.
    pub genesis_hash: Hash32,
    /// The policy commitment the address encodes: what every header this
    /// miner works on must carry in its `miner` field.
    pub commitment: Hash32,
    /// The canonical (lower-case) address string sent to the node.
    pub address: String,
}

impl Chain {
    pub fn of(address: &Address) -> Self {
        let params = address.network.params();
        Self {
            network: address.network,
            genesis_hash: params.genesis_hash(),
            params,
            commitment: address.commitment,
            address: address.encode(),
        }
    }
}

/// A verified mining job.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    /// The node's job id, echoed back unchanged with a solution. A string
    /// or an unsigned integer.
    pub job_id: Value,
    /// The header to mine, nonce zero.
    pub header: BlockHeader,
    pub height: u64,
    /// The KryptoHash input: `H("Qubiqoin/header/pow", header without nonce)`.
    pub pow_hash: Hash32,
    pub difficulty: u128,
    /// The difficulty a share must meet: what the miner searches against.
    pub share_difficulty: u128,
    pub epoch: u64,
}

/// Why a template is not mined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The header pays another commitment than the configured address.
    NotOurs,
    /// The template is not what `docs/spec/api.md` describes.
    Malformed(&'static str),
    /// A field beside the header contradicts the header or this network.
    Inconsistent(&'static str),
    /// The node says it is on another network than the address.
    WrongNetwork(String),
    /// The height is one the network cannot have reached.
    Implausible,
}

impl Refusal {
    /// A short machine-readable code for JSON events.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotOurs => "work_pays_another_address",
            Self::Malformed(_) => "malformed_template",
            Self::Inconsistent(_) => "inconsistent_template",
            Self::WrongNetwork(_) => "wrong_network",
            Self::Implausible => "implausible_height",
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotOurs => {
                f.write_str("the node's work pays another address: refusing to mine it")
            }
            Self::Malformed(m) => write!(f, "the node sent a malformed template: {m}"),
            Self::Inconsistent(m) => write!(f, "the node's template contradicts itself: {m}"),
            Self::WrongNetwork(n) => {
                write!(
                    f,
                    "the node is on {n}, but the payout address is for another network"
                )
            }
            Self::Implausible => {
                f.write_str("the node's work is for a height the network cannot have reached yet")
            }
        }
    }
}

impl std::error::Error for Refusal {}

/// A u128 as the API writes it: a decimal string (it does not fit a JSON
/// number), or a JSON integer when it is small.
fn u128_field(v: &Value) -> Option<u128> {
    match v {
        Value::String(s)
            if !s.is_empty() && s.len() <= 39 && s.bytes().all(|b| b.is_ascii_digit()) =>
        {
            s.parse().ok()
        }
        Value::Number(n) => n.as_u64().map(u128::from),
        _ => None,
    }
}

fn job_id_field(v: &Value) -> Option<Value> {
    match v {
        Value::String(s)
            if !s.is_empty()
                && s.len() <= MAX_JOB_ID_LEN
                && s.chars().all(|c| c.is_ascii_graphic()) =>
        {
            Some(v.clone())
        }
        Value::Number(n) if n.is_u64() => Some(v.clone()),
        _ => None,
    }
}

/// Verifies a template against the configured payout address. `now` is this
/// computer's clock in Unix seconds.
pub fn verify_template(v: &Value, chain: &Chain, now: u64) -> Result<Work, Refusal> {
    use Refusal::{Inconsistent, Malformed};
    let Some(hex_header) = v.get("header").and_then(Value::as_str) else {
        return Err(Malformed(
            "no header: the node does not show whom its work pays",
        ));
    };
    if hex_header.len() != 2 * HEADER_LEN {
        return Err(Malformed("the header is not 300 bytes"));
    }
    let raw = hex::decode(hex_header).map_err(|_| Malformed("the header is not hexadecimal"))?;
    let header =
        BlockHeader::from_bytes(&raw).map_err(|_| Malformed("the header does not decode"))?;
    // First of all: whom does this work pay?
    if header.miner != chain.commitment {
        return Err(Refusal::NotOurs);
    }
    if header.height == 0 {
        return Err(Malformed("work for the genesis block"));
    }
    if header.nonce != 0 {
        return Err(Malformed("the header's nonce is not zero"));
    }
    if header.difficulty == 0 {
        return Err(Malformed("the header's difficulty is zero"));
    }
    // A height the network cannot have reached (blocks every 60 s on average;
    // twice as fast is already implausible): its epoch would make this miner
    // build a huge dataset for nothing.
    let elapsed = now.saturating_sub(chain.params.genesis_time);
    let plausible = elapsed / (qubiqoin_core::difficulty::TARGET_SPACING / 2) + 1_000;
    if header.height > plausible {
        return Err(Refusal::Implausible);
    }
    if let Some(n) = v.get("network").and_then(Value::as_str)
        && n != chain.network.as_str()
    {
        return Err(Refusal::WrongNetwork(crate::node::clean(n)));
    }
    let job_id = v
        .get("job_id")
        .and_then(job_id_field)
        .ok_or(Malformed("no usable job_id"))?;

    // The fields beside the header must say what the header says.
    let share_difficulty = qubiqoin_core::reward::share_difficulty(header.difficulty);
    let epoch = qubiqoin_pow::epoch_of(header.height);
    if v.get("height").and_then(Value::as_u64) != Some(header.height) {
        return Err(Inconsistent("height is not the header's height"));
    }
    if v.get("difficulty").and_then(u128_field) != Some(header.difficulty) {
        return Err(Inconsistent("difficulty is not the header's difficulty"));
    }
    if v.get("share_difficulty").and_then(u128_field) != Some(share_difficulty) {
        return Err(Inconsistent(
            "share_difficulty is not the share difficulty of the header's difficulty",
        ));
    }
    if v.get("epoch").and_then(Value::as_u64) != Some(epoch) {
        return Err(Inconsistent(
            "epoch is not the epoch of the header's height",
        ));
    }
    // The seed the miner derives from its own genesis block. A node on
    // another chain (another network, a private fork with another genesis)
    // has another seed.
    let seed = qubiqoin_pow::epoch_seed(&chain.genesis_hash, epoch);
    let served: Option<Hash32> = v
        .get("seed")
        .and_then(Value::as_str)
        .filter(|s| s.len() == 64)
        .and_then(|s| hex::decode(s).ok())
        .and_then(|b| b.try_into().ok());
    if served != Some(seed) {
        return Err(Inconsistent(
            "seed is not this network's epoch seed (the node is on another chain)",
        ));
    }
    Ok(Work {
        job_id,
        height: header.height,
        pow_hash: header.pow_hash(),
        difficulty: header.difficulty,
        share_difficulty,
        epoch,
        header,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_core::types::genesis_block;
    use serde_json::json;

    const ME: Hash32 = [0x4d; 32];
    const THIEF: Hash32 = [0x54; 32];

    fn chain() -> Chain {
        Chain::of(&Address::new(Network::Devnet, ME))
    }

    fn now() -> u64 {
        Network::Devnet.params().genesis_time + 3_600
    }

    fn header(height: u64, miner: Hash32) -> BlockHeader {
        let mut h = genesis_block(&Network::Devnet.params()).header;
        h.height = height;
        h.prev = [0x11; 32];
        h.miner = miner;
        h.difficulty = 6_400;
        h
    }

    /// A template exactly as `docs/spec/api.md` describes it.
    fn template(h: &BlockHeader) -> Value {
        let epoch = qubiqoin_pow::epoch_of(h.height);
        json!({
            "job_id": "job-7",
            "header": hex::encode(h.to_bytes()),
            "height": h.height,
            "difficulty": h.difficulty.to_string(),
            "share_difficulty": qubiqoin_core::reward::share_difficulty(h.difficulty).to_string(),
            "epoch": epoch,
            "seed": hex::encode(qubiqoin_pow::epoch_seed(&chain().genesis_hash, epoch)),
        })
    }

    fn refusal(v: &Value) -> Refusal {
        verify_template(v, &chain(), now()).expect_err("must be refused")
    }

    // Ported from upstream `work_must_pay_the_miner`.
    #[test]
    fn work_is_derived_from_the_header_and_the_address() {
        let h = header(40, ME);
        let w = verify_template(&template(&h), &chain(), now()).expect("pays us");
        assert_eq!(w.job_id, json!("job-7"));
        assert_eq!(w.height, 40);
        assert_eq!(w.header, h);
        assert_eq!(w.pow_hash, h.pow_hash(), "the hash comes from the header");
        assert_eq!(w.difficulty, 6_400);
        assert_eq!(w.share_difficulty, 200, "difficulty / 32");
        assert_eq!(w.epoch, 0, "the epoch comes from the height");
        // A numeric job id and numeric difficulties are accepted too.
        let mut v = template(&h);
        v["job_id"] = json!(7);
        v["difficulty"] = json!(6_400);
        v["share_difficulty"] = json!(200);
        let w = verify_template(&v, &chain(), now()).unwrap();
        assert_eq!(w.job_id, json!(7));
        // A matching network name is fine.
        v["network"] = json!("devnet");
        assert!(verify_template(&v, &chain(), now()).is_ok());
        // The chain is the address's: its genesis is the devnet genesis.
        assert_eq!(
            chain().genesis_hash,
            Network::Devnet.params().genesis_hash()
        );
        assert_eq!(chain().commitment, ME);
        assert!(chain().address.starts_with("dqbq1"));
    }

    #[test]
    fn work_that_pays_someone_else_is_refused() {
        let stolen = header(40, THIEF);
        assert_eq!(refusal(&template(&stolen)), Refusal::NotOurs);
        // One flipped bit of the commitment is someone else too.
        let mut near = ME;
        near[31] ^= 1;
        assert_eq!(refusal(&template(&header(40, near))), Refusal::NotOurs);
        // The all-zero miner of a genesis-like header.
        assert_eq!(refusal(&template(&header(40, [0; 32]))), Refusal::NotOurs);
        // Fields beside the header cannot claim it for us: only the header counts.
        let mut v = template(&stolen);
        v["miner"] = json!(hex::encode(ME));
        v["address"] = json!(chain().address);
        assert_eq!(refusal(&v), Refusal::NotOurs);
        assert_eq!(Refusal::NotOurs.code(), "work_pays_another_address");
    }

    #[test]
    fn an_address_of_another_network_does_not_match_the_nodes_chain() {
        let h = header(40, ME);
        // The node says it is on another network.
        let mut v = template(&h);
        v["network"] = json!("testnet");
        assert!(matches!(refusal(&v), Refusal::WrongNetwork(n) if n == "testnet"));
        // The same commitment as a testnet address: the miner derives the
        // testnet genesis, and a devnet node's seed is not that chain's.
        let testnet = Chain::of(&Address::new(Network::Testnet, ME));
        assert_ne!(testnet.genesis_hash, chain().genesis_hash);
        let e = verify_template(&template(&h), &testnet, now()).unwrap_err();
        assert!(
            matches!(e, Refusal::Inconsistent(m) if m.contains("another chain")),
            "{e}"
        );
        // And a testnet node serving a devnet miner.
        let mut v = template(&h);
        v["seed"] = json!(hex::encode(qubiqoin_pow::epoch_seed(
            &testnet.genesis_hash,
            0
        )));
        assert!(matches!(refusal(&v), Refusal::Inconsistent(_)));
    }

    #[test]
    fn malformed_headers_are_refused() {
        let h = header(40, ME);
        let good = template(&h);
        let with_header = |hex: String| {
            let mut v = good.clone();
            v["header"] = json!(hex);
            v
        };
        let hex_header = hex::encode(h.to_bytes());
        // Missing, not a string, wrong lengths, not hex.
        let mut v = good.clone();
        v.as_object_mut().unwrap().remove("header");
        assert!(matches!(refusal(&v), Refusal::Malformed(_)));
        let mut v = good.clone();
        v["header"] = json!(12);
        assert!(matches!(refusal(&v), Refusal::Malformed(_)));
        for bad in [
            String::new(),
            hex_header[..598].to_string(),
            format!("{hex_header}00"),
            "zz".repeat(300),
            format!("g{}", &hex_header[1..]),
        ] {
            assert!(
                matches!(refusal(&with_header(bad.clone())), Refusal::Malformed(_)),
                "{}",
                bad.len()
            );
        }
        // An unsupported header version does not decode.
        let mut other = h.clone();
        other.version = 2;
        assert!(matches!(
            refusal(&template(&other)),
            Refusal::Malformed("the header does not decode")
        ));
        // Already mined, the genesis height, zero difficulty.
        let mut mined = h.clone();
        mined.nonce = 5;
        assert!(matches!(refusal(&template(&mined)), Refusal::Malformed(_)));
        assert!(matches!(
            refusal(&template(&header(0, ME))),
            Refusal::Malformed(_)
        ));
        let mut zero = h.clone();
        zero.difficulty = 0;
        assert!(matches!(refusal(&template(&zero)), Refusal::Malformed(_)));
        // No job id, or one that is not a plain id.
        for bad in [
            json!(null),
            json!(""),
            json!(-1),
            json!(1.5),
            json!("a b"),
            json!("line\nbreak"),
            json!("x".repeat(MAX_JOB_ID_LEN + 1)),
            json!({"id": 1}),
        ] {
            let mut v = good.clone();
            v["job_id"] = bad.clone();
            assert!(matches!(refusal(&v), Refusal::Malformed(_)), "{bad}");
        }
        // A height the network cannot have reached (its epoch would be huge).
        assert_eq!(
            refusal(&template(&header(1_000_000_000, ME))),
            Refusal::Implausible
        );
    }

    #[test]
    fn fields_that_contradict_the_header_are_refused() {
        let h = header(40, ME);
        let good = template(&h);
        assert!(verify_template(&good, &chain(), now()).is_ok());
        for (field, bad) in [
            ("height", json!(41)),
            ("height", json!("40")),
            ("difficulty", json!("6401")),
            ("difficulty", json!(1)),
            ("difficulty", json!("0x1900")),
            ("share_difficulty", json!("1")),
            ("share_difficulty", json!("6400")),
            ("share_difficulty", json!(201)),
            ("epoch", json!(1)),
            ("epoch", json!(999)),
            ("seed", json!("00".repeat(32))),
            ("seed", json!("11".repeat(31))),
            ("seed", json!(7)),
        ] {
            let mut v = good.clone();
            v[field] = bad.clone();
            assert!(
                matches!(refusal(&v), Refusal::Inconsistent(_)),
                "{field} = {bad}"
            );
            // A missing field is a contradiction as well: the miner does not
            // guess what the node meant.
            let mut v = good.clone();
            v.as_object_mut().unwrap().remove(field);
            assert!(matches!(refusal(&v), Refusal::Inconsistent(_)), "{field}");
        }
        // The share difficulty of a very low block difficulty is 1, never 0.
        let mut low = h.clone();
        low.difficulty = 3;
        let w = verify_template(&template(&low), &chain(), now()).unwrap();
        assert_eq!(w.share_difficulty, 1);
    }
}
