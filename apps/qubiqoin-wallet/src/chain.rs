//! Where the wallet's chain data comes from.
//!
//! Two things live here.
//!
//! * [`NodeSource`]: the chain source wallet-core reads through. It is
//!   `qubiqoin-client`'s verifying `NodeSource` (a blocking client for the
//!   REST API of a DNA that implements wallet-core's `ChainSource`), held
//!   for as long as the wallet reads from the same node, so that verified
//!   headers are verified once. Every header is checked here from the
//!   genesis block the client computes itself (proof of work, the
//!   difficulty the rules set, linkage, the header MMR root); filters,
//!   blocks and payouts are checked against those headers. This holds in
//!   both modes:
//!
//!   - [`Mode::LocalFullNode`]: the node is the wallet's own DNA on
//!     loopback. What headers do not commit to (unspent outputs, name
//!     records) is the validated state of that node.
//!   - [`Mode::RemoteLight`]: the node is someone else's. It is trusted for
//!     availability only; what headers do not commit to is proven as far as
//!     it can be (an output by its inclusion in a verified block, a name by
//!     its record's block and every filter since) and is otherwise the
//!     node's word, which the page says.
//!
//! * [`NodeApi`] / [`HttpNode`]: a small client for the answers a wallet
//!   only *shows* as "the node says": network information, the node's own
//!   state, health, peers, the network map, a mining account. Nothing a
//!   payment depends on comes through it. Text from the node is bounded
//!   and stripped of control characters, and the page renders it as text.

use qubiqoin_core::consensus::Utxo;
use qubiqoin_core::reward::Payout;
use qubiqoin_core::tx::{OutPoint, Transaction};
use qubiqoin_core::types::{Block, BlockHeader};
use qubiqoin_core::{Hash32, Network};
use qubiqoin_wallet_core::chain::{SourceError, SourceResult};
use qubiqoin_wallet_core::{ChainSource, ChainTip, FeeEstimate, NameEvent, NameInfo};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

pub use qubiqoin_client::Mode;

/// Largest answer the wallet reads from a node for display.
pub const MAX_RESPONSE_BYTES: usize = 8 << 20;

/// One HTTP answer.
#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn json(&self) -> SourceResult<Value> {
        serde_json::from_slice(&self.body).map_err(|_| {
            SourceError::Unavailable("the node sent something that is not JSON".into())
        })
    }
    /// `code: message` of an error answer.
    fn error_text(&self) -> String {
        let v = serde_json::from_slice::<Value>(&self.body).unwrap_or(Value::Null);
        let code = v["error"]["code"].as_str().unwrap_or("");
        let message = v["error"]["message"].as_str().unwrap_or("");
        let text = match (code.is_empty(), message.is_empty()) {
            (false, false) => format!("{code}: {message}"),
            (false, true) => code.to_string(),
            (true, false) => message.to_string(),
            (true, true) => format!("HTTP {}", self.status),
        };
        clean_text(&text, 300)
    }
}

/// The transport for what the wallet shows about a node. The real one is
/// [`HttpNode`]; tests use an in-memory one.
pub trait NodeApi: Send + Sync {
    fn get(&self, path: &str) -> SourceResult<Reply>;
    /// The node's address, for display.
    fn label(&self) -> String;
}

/// Text that came from the network, made safe to show and to log: control
/// characters removed, length bounded. It is still rendered as text, never
/// as markup.
pub fn clean_text(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect()
}

/// A node reached over HTTP.
pub struct HttpNode {
    base: String,
    client: reqwest::blocking::Client,
}

impl HttpNode {
    /// `base` is `http://host:port` or `https://host`, without a path.
    /// Must not be called on a thread of the async runtime.
    pub fn new(base: &str) -> SourceResult<Self> {
        let base = base.trim().trim_end_matches('/').to_string();
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .user_agent(concat!("qubiqoin-wallet/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| SourceError::Unavailable(format!("cannot start the HTTP client: {e}")))?;
        Ok(Self { base, client })
    }
}

impl NodeApi for HttpNode {
    fn get(&self, path: &str) -> SourceResult<Reply> {
        use std::io::Read;
        let resp = self
            .client
            .get(format!("{}{}", self.base, path))
            .send()
            .map_err(|e| {
                SourceError::Unavailable(
                    if e.is_timeout() {
                        "the node did not answer in time"
                    } else if e.is_connect() {
                        "the node cannot be reached"
                    } else {
                        "the request to the node failed"
                    }
                    .into(),
                )
            })?;
        let status = resp.status().as_u16();
        let mut body = Vec::new();
        resp.take(MAX_RESPONSE_BYTES as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|e| SourceError::Unavailable(format!("the node's answer broke off: {e}")))?;
        if body.len() > MAX_RESPONSE_BYTES {
            return Err(SourceError::Unavailable(
                "the node's answer is larger than the wallet accepts".into(),
            ));
        }
        Ok(Reply { status, body })
    }
    fn label(&self) -> String {
        self.base.clone()
    }
}

pub fn parse_hash(s: &str) -> Option<Hash32> {
    if s.len() != 64 {
        return None;
    }
    hex::decode(s).ok()?.try_into().ok()
}

/// `txid:index`, as the node writes an outpoint.
pub fn parse_outpoint(s: &str) -> Option<OutPoint> {
    let (txid, index) = s.split_once(':')?;
    Some(OutPoint {
        txid: parse_hash(txid)?,
        index: index.parse().ok()?,
    })
}

pub fn format_outpoint(o: &OutPoint) -> String {
    format!("{}:{}", hex::encode(o.txid), o.index)
}

/// `GET /v1/info` of `api`, checked to be this network and this chain. Used
/// before anything else is asked of a node.
pub fn checked_info(api: &dyn NodeApi, network: Network) -> SourceResult<Value> {
    let r = api.get("/v1/info")?;
    if r.status != 200 {
        return Err(SourceError::Unavailable(r.error_text()));
    }
    let v = r.json()?;
    let params = network.params();
    if v["network"].as_str() != Some(network.as_str())
        || v["genesis"].as_str() != Some(hex::encode(params.genesis_hash()).as_str())
    {
        return Err(SourceError::Unavailable(
            "the node is on another network or another chain".into(),
        ));
    }
    Ok(v)
}

/// What a look at the node's headers found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refreshed {
    /// The tip of the chain this wallet verified itself.
    pub tip: ChainTip,
    /// Whether the verified chain moved in this look.
    pub changed: bool,
}

/// The wallet's view of one node: the verifying chain source, and the
/// plain client for what is only shown.
#[derive(Clone)]
pub struct NodeSource {
    api: Arc<dyn NodeApi>,
    network: Network,
    verified: Arc<qubiqoin_client::NodeSource>,
}

impl NodeSource {
    /// The wallet's own DNA at `url` (a loopback address).
    pub fn local(url: &str, network: Network) -> SourceResult<Self> {
        Ok(Self {
            api: Arc::new(HttpNode::new(url)?),
            network,
            verified: Arc::new(
                qubiqoin_client::NodeSource::local(network, url).map_err(SourceError::from)?,
            ),
        })
    }

    /// Someone else's node at `url`, trusted for availability only.
    pub fn remote(url: &str, network: Network) -> SourceResult<Self> {
        Self::remote_stored(url, network, None)
    }

    pub fn remote_stored(
        url: &str,
        network: Network,
        header_file: Option<std::path::PathBuf>,
    ) -> SourceResult<Self> {
        let options = qubiqoin_client::NodeSourceOptions {
            header_file,
            ..Default::default()
        };
        Ok(Self {
            api: Arc::new(HttpNode::new(url)?),
            network,
            verified: Arc::new(
                qubiqoin_client::NodeSource::new(
                    network,
                    &[url.to_string()],
                    Mode::RemoteLight,
                    options,
                )
                .map_err(SourceError::from)?,
            ),
        })
    }

    pub fn mode(&self) -> Mode {
        self.verified.mode()
    }

    /// Use the same currently agreeing source as the wallet sync. A
    /// disconnected Light node must not authorise a pending ancestor.
    pub(crate) fn change_client(&self) -> Option<qubiqoin_client::NodeClient> {
        self.verified.clients().ok()?.into_iter().next()
    }

    pub fn label(&self) -> String {
        self.api.label()
    }

    /// A GET that must answer 200 with JSON. For display only.
    pub fn get_json(&self, path: &str) -> SourceResult<Value> {
        let r = self.api.get(path)?;
        if r.status != 200 {
            return Err(SourceError::Unavailable(r.error_text()));
        }
        r.json()
    }

    /// `GET /v1/info`, checked to be this wallet's network and chain.
    pub fn info(&self) -> SourceResult<Value> {
        checked_info(&*self.api, self.network)
    }

    /// Downloads and verifies the headers that are new and moves to the
    /// chain with the most verified work. The verified chain moves only
    /// here: between two calls every answer is for the same chain.
    ///
    /// Fails when the node did not answer, or when it served headers that
    /// fail verification (it is then not asked again by this source; the
    /// caller makes a new one).
    pub fn refresh(&self) -> SourceResult<Refreshed> {
        let mut status = self.verified.refresh().map_err(SourceError::from)?;
        for _ in 0..2 {
            if self.mode() != Mode::RemoteLight
                || status.agreeing > 0
                || !status.changed
                || status.usable == 0
            {
                break;
            }
            status = self.verified.refresh().map_err(SourceError::from)?;
        }
        if let Some(node) = status.nodes.first() {
            if let Some(why) = &node.dropped {
                return Err(SourceError::Unavailable(format!(
                    "the node served data that failed verification and is not used: {}",
                    clean_text(why, 300)
                )));
            }
            if let qubiqoin_client::NodeOutcome::Unavailable(why) = &node.last {
                return Err(SourceError::Unavailable(clean_text(why, 300)));
            }
        }
        if self.mode() == Mode::RemoteLight && status.agreeing == 0 {
            return Err(SourceError::Unavailable(
                "the light node does not agree with the verified chain tip".into(),
            ));
        }
        Ok(Refreshed {
            tip: status.tip,
            changed: status.changed,
        })
    }

    /// A locally valid but stale prefix cannot authorize a mainnet light payment.
    pub fn refresh_for_spend(&self) -> SourceResult<()> {
        let refreshed = self.refresh()?;
        if self.mode() == Mode::RemoteLight && self.network == Network::Mainnet {
            let info = self.verified.node_info().map_err(SourceError::from)?;
            if !info.synced || info.tip != refreshed.tip.hash || info.height != refreshed.tip.height
            {
                return Err(SourceError::Unavailable(
                    "mainnet is still syncing or a new block arrived. Refresh and review the payment again".into(),
                ));
            }
            let header = self
                .header(refreshed.tip.height)?
                .ok_or_else(|| SourceError::Unavailable("missing verified header".into()))?;
            if refreshed.tip.height == 0 || !recent_block(header.timestamp, qubiqoin_core::now()) {
                return Err(SourceError::Unavailable(
                    "the verified mainnet tip is stale or the device clock is incorrect".into(),
                ));
            }
        }
        Ok(())
    }

    /// Whether the node served data that failed verification. Such a source
    /// never asks its node again.
    pub fn dropped(&self) -> bool {
        self.verified
            .status()
            .is_ok_and(|s| s.usable == 0 && !s.nodes.is_empty())
    }

    /// Height of the chain this wallet verified itself, as of the last
    /// [`NodeSource::refresh`].
    pub fn verified_height(&self) -> Option<u64> {
        self.verified.verified_tip().ok().map(|t| t.height)
    }
}

fn recent_block(timestamp: u64, now: u64) -> bool {
    now.saturating_sub(timestamp) <= 30 * qubiqoin_core::difficulty::TARGET_SPACING
        && timestamp <= now.saturating_add(qubiqoin_core::params::MAX_FUTURE_DRIFT)
}

impl ChainSource for NodeSource {
    fn tip(&self) -> SourceResult<ChainTip> {
        self.verified.tip()
    }
    fn header(&self, height: u64) -> SourceResult<Option<BlockHeader>> {
        self.verified.header(height)
    }
    fn headers(&self, from: u64, count: u32) -> SourceResult<Vec<BlockHeader>> {
        self.verified.headers(from, count)
    }
    fn filter(&self, height: u64) -> SourceResult<Option<Vec<u8>>> {
        self.verified.filter(height)
    }
    fn block(&self, height: u64) -> SourceResult<Option<Block>> {
        self.verified.block(height)
    }
    fn payouts(&self, height: u64) -> SourceResult<Option<Vec<Payout>>> {
        self.verified.payouts(height)
    }
    fn utxo(&self, outpoint: &OutPoint) -> SourceResult<Option<Utxo>> {
        self.verified.utxo(outpoint)
    }
    fn submit_tx(&self, tx: &Transaction) -> SourceResult<Hash32> {
        self.verified.submit_tx(tx)
    }
    fn fee_estimate(&self) -> SourceResult<FeeEstimate> {
        self.verified.fee_estimate()
    }
    fn name_record(&self, name: &[u8]) -> SourceResult<Option<NameInfo>> {
        self.verified.name_record(name)
    }
    fn name_history(&self, name: &[u8], limit: usize) -> SourceResult<Option<Vec<NameEvent>>> {
        self.verified.name_history(name, limit)
    }
}

#[cfg(test)]
pub mod testing {
    //! An in-memory node for tests.
    use super::*;
    use parking_lot::Mutex;
    use std::collections::HashMap;

    #[derive(Default)]
    pub struct FakeNode {
        pub routes: Mutex<HashMap<String, (u16, Vec<u8>)>>,
        pub down: Mutex<bool>,
    }

    impl FakeNode {
        pub fn set(&self, path: &str, status: u16, body: Value) {
            self.routes
                .lock()
                .insert(path.to_string(), (status, body.to_string().into_bytes()));
        }
    }

    impl NodeApi for FakeNode {
        fn get(&self, path: &str) -> SourceResult<Reply> {
            if *self.down.lock() {
                return Err(SourceError::Unavailable(
                    "the node cannot be reached".into(),
                ));
            }
            Ok(match self.routes.lock().get(path) {
                Some((status, body)) => Reply {
                    status: *status,
                    body: body.clone(),
                },
                None => Reply {
                    status: 404,
                    body: br#"{"error":{"code":"not_found","message":"no such endpoint"}}"#
                        .to_vec(),
                },
            })
        }
        fn label(&self) -> String {
            "fake".into()
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn light_payments_require_a_recent_header() {
        let now = 1_800_000_000;
        assert!(super::recent_block(now, now));
        assert!(!super::recent_block(0, now));
        assert!(!super::recent_block(
            now + qubiqoin_core::params::MAX_FUTURE_DRIFT + 1,
            now
        ));
        assert!(!super::recent_block(
            now - 30 * qubiqoin_core::difficulty::TARGET_SPACING - 1,
            now
        ));
    }

    use super::testing::FakeNode;
    use super::*;
    use serde_json::json;

    const NET: Network = Network::Devnet;

    #[test]
    fn a_node_of_another_network_is_refused_before_anything_else() {
        let node = FakeNode::default();
        node.set(
            "/v1/info",
            200,
            json!({"network": "testnet", "genesis": "00", "height": 5, "tip": "00"}),
        );
        let e = checked_info(&node, NET).unwrap_err();
        assert!(e.to_string().contains("another network"), "{e}");
        // The right network name with another genesis is another chain.
        node.set(
            "/v1/info",
            200,
            json!({"network": "devnet", "genesis": "ab".repeat(32), "height": 5, "tip": "00"}),
        );
        assert!(checked_info(&node, NET).is_err());
        // This network and this chain.
        let p = NET.params();
        node.set(
            "/v1/info",
            200,
            json!({"network": "devnet", "genesis": hex::encode(p.genesis_hash()), "height": 7}),
        );
        assert_eq!(checked_info(&node, NET).unwrap()["height"], 7);
        // A node that does not answer, or answers with an error.
        node.set(
            "/v1/info",
            503,
            json!({"error": {"code": "busy", "message": "try again"}}),
        );
        let e = checked_info(&node, NET).unwrap_err();
        assert_eq!(e, SourceError::Unavailable("busy: try again".into()));
        *node.down.lock() = true;
        assert!(checked_info(&node, NET).is_err());
    }

    #[test]
    fn the_own_dna_must_be_on_this_computer() {
        // qubiqoin-client refuses the local mode for anything but loopback.
        assert!(NodeSource::local("http://node.example.org", NET).is_err());
        assert!(NodeSource::local("https://203.0.113.7", NET).is_err());
        let own = NodeSource::local("http://127.0.0.1:42799", NET).unwrap();
        assert_eq!(own.mode(), Mode::LocalFullNode);
        let light = NodeSource::remote("http://127.0.0.1:42799", NET).unwrap();
        assert_eq!(light.mode(), Mode::RemoteLight);
    }

    #[test]
    fn a_new_source_knows_the_genesis_block_and_nothing_a_node_did_not_prove() {
        // Nothing listens on this port: the source starts from the genesis
        // block it computes itself and learns nothing.
        let s = NodeSource::remote("http://127.0.0.1:42799", NET).unwrap();
        let p = NET.params();
        assert_eq!(s.verified_height(), Some(0));
        let tip = s.tip().unwrap();
        assert_eq!((tip.height, tip.hash), (0, p.genesis_hash()));
        assert!(s.header(0).unwrap().is_some());
        assert!(s.header(1).unwrap().is_none());
        // A look at a node that is not there is an error, and the verified
        // chain stays where it was.
        assert!(s.refresh().is_err());
        assert_eq!(s.verified_height(), Some(0));
        assert!(!s.dropped(), "not answering is not lying");
        assert!(s.info().is_err());
    }

    #[test]
    fn text_from_the_network_is_bounded_and_has_no_control_characters() {
        assert_eq!(clean_text("qubiqoind/0.1.0", 40), "qubiqoind/0.1.0");
        assert_eq!(clean_text("a\u{0}b\nc\u{1b}[31m", 40), "abc[31m");
        assert_eq!(clean_text(&"x".repeat(500), 40).len(), 40);
        // Markup is kept as text; the page never renders it as HTML.
        assert_eq!(clean_text("<img src=x>", 40), "<img src=x>");
    }

    #[test]
    fn outpoints_are_written_as_the_node_writes_them() {
        let o = OutPoint {
            txid: [7; 32],
            index: 3,
        };
        assert_eq!(parse_outpoint(&format_outpoint(&o)), Some(o));
        assert_eq!(parse_outpoint("zz:1"), None);
        assert_eq!(parse_outpoint(&"07".repeat(32)), None);
    }
}
