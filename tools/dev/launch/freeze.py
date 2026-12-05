"""Applies the mainnet freeze to a QUBIQOIN source tree (docs/operations/mainnet-launch.md,
steps B.3 and B.4, and the release version of section 10, question 2).

    python -B tools/dev/launch/freeze.py --root <tree> --height H --hash BTC --time T
                                         --genesis G --version 1.0.0

Every change is an exact text replacement that must match exactly once; if one does not,
nothing is written and the script names the file and the rule. It edits files of the tree
given with --root only (a launch worktree, never the engineers' working tree) and prints the
list of files it changed, one per line, after "changed:".

Standard library only. Line endings are kept as they are in each file.
"""
import argparse
import datetime
import pathlib
import re
import sys

MAINTAINER = "QUBIQOIN <364514518+qubiqoin@users.noreply.github.com>"


def rust_number(n):
    s = str(n)
    out = ""
    while len(s) > 3:
        out = "_" + s[-3:] + out
        s = s[:-3]
    return s + out


def comma_number(n):
    return f"{n:,}"


class Tree:
    def __init__(self, root):
        self.root = pathlib.Path(root)
        self.files = {}
        self.problems = []

    def text(self, rel):
        if rel not in self.files:
            p = self.root / rel
            if not p.is_file():
                self.problems.append(f"{rel}: file not found")
                self.files[rel] = None
            else:
                with open(p, "r", encoding="utf-8", newline="") as f:
                    self.files[rel] = f.read()
        return self.files[rel]

    def eol(self, rel):
        t = self.text(rel) or ""
        return "\r\n" if "\r\n" in t else "\n"

    def replace(self, rel, old, new, rule):
        t = self.text(rel)
        if t is None:
            return
        nl = self.eol(rel)
        old_n, new_n = old.replace("\n", nl), new.replace("\n", nl)
        n = t.count(old_n)
        if n != 1:
            self.problems.append(f"{rel}: rule '{rule}' matches {n} times, not once")
            return
        self.files[rel] = t.replace(old_n, new_n)

    def remove_test(self, rel, name, indent, rule):
        """Removes `#[test] fn name(...) { ... }` at the given indentation, and the blank line after it."""
        t = self.text(rel)
        if t is None:
            return
        nl = self.eol(rel)
        start_pat = f"{indent}#[test]{nl}{indent}fn {name}("
        n = t.count(start_pat)
        if n != 1:
            self.problems.append(f"{rel}: rule '{rule}' finds the test {name} {n} times, not once")
            return
        a = t.index(start_pat)
        end_pat = f"{nl}{indent}}}{nl}"
        b = t.find(end_pat, a)
        if b < 0:
            self.problems.append(f"{rel}: rule '{rule}' finds no end of the test {name}")
            return
        b += len(end_pat)
        if t[b:b + len(nl)] == nl:
            b += len(nl)
        self.files[rel] = t[:a] + t[b:]

    def set(self, rel, text):
        self.files[rel] = text

    def write(self):
        changed = []
        for rel, t in self.files.items():
            if t is None:
                continue
            p = self.root / rel
            with open(p, "r", encoding="utf-8", newline="") as f:
                before = f.read()
            if before != t:
                with open(p, "w", encoding="utf-8", newline="") as f:
                    f.write(t)
                changed.append(rel)
        return changed


def params_rs(tr, v):
    rel = "crates/qubiqoin-core/src/params.rs"
    tr.replace(rel, """//! # Mainnet is not frozen
//!
//! The mainnet genesis block does not exist yet. Until it is frozen, mainnet
//! has no launch anchor and carries [`MAINNET_PLACEHOLDER_GENESIS_TIME`] and
//! [`MAINNET_PLACEHOLDER_INITIAL_DIFFICULTY`], which are **not** the launch
//! values. [`ChainParams::is_launched`] returns `false` for it. **Node,
//! miner and wallet software must refuse to run on a network whose
//! `is_launched()` is false**: a chain built on the placeholder genesis is not
//! QUBIQOIN mainnet and will not be compatible with it.
""", f"""//! # Mainnet is frozen
//!
//! The mainnet genesis block was frozen on {v['freeze_date']} UTC. Its genesis time
//! [`MAINNET_GENESIS_TIME`], its initial difficulty
//! [`MAINNET_INITIAL_DIFFICULTY`] and its launch anchor
//! [`MAINNET_LAUNCH_ANCHOR`] are the launch values and never change: other
//! values are another chain. The genesis block hash is
//! [`MAINNET_GENESIS_HASH`]. **Node, miner and wallet software must refuse
//! to run on a network whose `is_launched()` is false** (a mainnet without
//! its anchor).
""", "module documentation")
    tr.replace(rel, """/// NOT the mainnet genesis time. A stand-in until the mainnet genesis is
/// frozen; see the module documentation.
pub const MAINNET_PLACEHOLDER_GENESIS_TIME: u64 = 1_796_342_400;
/// NOT the mainnet initial difficulty. A stand-in until the mainnet genesis
/// is frozen; see the module documentation.
pub const MAINNET_PLACEHOLDER_INITIAL_DIFFICULTY: u128 = 6_000_000_000;
""", f"""/// Mainnet genesis time: {v['t_utc']} UTC. Frozen.
pub const MAINNET_GENESIS_TIME: u64 = {rust_number(v['time'])};
/// Mainnet initial difficulty (decision 0004). Frozen.
pub const MAINNET_INITIAL_DIFFICULTY: u128 = {rust_number(v['difficulty'])};
/// The Bitcoin block the mainnet genesis commits to (specification section
/// 13). Frozen. Chosen and checked with tools/dev/bitcoin-anchor.ps1.
pub const MAINNET_LAUNCH_ANCHOR: LaunchAnchor = LaunchAnchor {{
    bitcoin_height: {rust_number(v['height'])},
    bitcoin_hash: "{v['hash']}",
}};
/// Hash of the mainnet genesis block, as the independent reference
/// implementation (tools/refimpl) computed it at the freeze.
pub const MAINNET_GENESIS_HASH: &str = "{v['genesis']}";
""", "constants")
    tr.replace(rel, """    /// Whether this network exists. False for mainnet until its genesis is
    /// frozen with a launch anchor. Software must refuse to run a network
    /// that is not launched (see the module documentation).
""", """    /// Whether this network exists: for mainnet, whether it carries its
    /// launch anchor. Software must refuse to run a network that is not
    /// launched (see the module documentation).
""", "is_launched documentation")
    tr.replace(rel, """            // NOT FROZEN: no launch anchor, placeholder genesis time and
            // initial difficulty. `is_launched()` is false.
            Self::Mainnet => ChainParams {
""", """            // FROZEN: see the module documentation.
            Self::Mainnet => ChainParams {
""", "mainnet arm comment")
    tr.replace(rel, """                genesis_time: MAINNET_PLACEHOLDER_GENESIS_TIME,
                genesis_message: GENESIS_MESSAGE,
                launch_anchor: None,
                initial_difficulty: MAINNET_PLACEHOLDER_INITIAL_DIFFICULTY,
""", """                genesis_time: MAINNET_GENESIS_TIME,
                genesis_message: GENESIS_MESSAGE,
                launch_anchor: Some(MAINNET_LAUNCH_ANCHOR),
                initial_difficulty: MAINNET_INITIAL_DIFFICULTY,
""", "mainnet arm values")
    tr.replace(rel, """    #[test]
    fn mainnet_is_not_launched() {
        let m = Network::Mainnet.params();
        assert!(m.launch_anchor.is_none());
        assert!(!m.is_launched());
        assert_eq!(m.genesis_time, MAINNET_PLACEHOLDER_GENESIS_TIME);
        assert_eq!(m.initial_difficulty, MAINNET_PLACEHOLDER_INITIAL_DIFFICULTY);
""", """    #[test]
    fn mainnet_is_frozen() {
        let m = Network::Mainnet.params();
        assert_eq!(m.launch_anchor, Some(MAINNET_LAUNCH_ANCHOR));
        assert!(m.is_launched());
        assert_eq!(m.genesis_time, MAINNET_GENESIS_TIME);
        assert_eq!(m.initial_difficulty, MAINNET_INITIAL_DIFFICULTY);
        assert_eq!(m.validate(), Ok(()));
""", "test head")
    tr.replace(rel, """        // With an anchor it would count as launched, and the anchor changes
        // the genesis commitment.
        let mut launched = m.clone();
        launched.launch_anchor = Some(LaunchAnchor {
            bitcoin_height: 900_000,
            bitcoin_hash: "000000000000000000010538edbfd2d5b809a33dd83f284aeea41c6d0d96968a",
        });
        assert!(launched.is_launched());
        assert_ne!(launched.genesis_prev(), m.genesis_prev());
        let mut anchor = 900_000u64.to_le_bytes().to_vec();
        anchor
            .extend_from_slice(b"000000000000000000010538edbfd2d5b809a33dd83f284aeea41c6d0d96968a");
        assert_eq!(launched.anchor_bytes(), anchor);
        assert_eq!(anchor.len(), 72);
        assert!(m.anchor_bytes().is_empty());
    }
""", """        // The anchor: a Bitcoin block hash in display order, lower-case hex.
        let a = MAINNET_LAUNCH_ANCHOR;
        assert_eq!(a.bitcoin_hash.len(), 64);
        assert!(a.bitcoin_hash.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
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
""", "test body")


def tests_that_assert_the_unlaunched_state(tr):
    # B.4, as the runbook lists them.
    tr.replace("crates/qubiqoin-light/src/headers.rs", """    /// Mainnet has no genesis yet: software must refuse to run it.
    #[test]
    fn a_network_that_has_not_launched_is_refused() {
        let p = Network::Mainnet.params();
        assert!(!p.is_launched(), "update this test when mainnet is frozen");
        let e = HeaderChain::new(p).unwrap_err();
""", """    /// A mainnet without its launch anchor has no genesis: software must
    /// refuse to run it.
    #[test]
    fn a_network_that_has_not_launched_is_refused() {
        let mut p = Network::Mainnet.params();
        p.launch_anchor = None;
        let e = HeaderChain::new(p).unwrap_err();
""", "light: refused network")
    tr.replace("crates/qubiqoin-core/tests/chain_parts/network.rs", """    // Mainnet is not launched: the software must refuse to run it.
    assert!(!chains[0].params.is_launched());
""", """    // Mainnet is launched: its genesis is frozen.
    assert!(chains[0].params.is_launched());
""", "core: network test")
    tr.replace("apps/qubiqoind/src/service.rs", """    fn mainnet_is_refused_while_it_is_not_launched() {
        let cfg = NodeConfig::new(Network::Mainnet);
        assert!(!Network::Mainnet.params().is_launched());
        let e = check_config(&cfg).unwrap_err();
        assert!(matches!(e, StartError::NotLaunched(_)));
        let text = e.to_string();
        assert!(text.contains("not been launched") && text.contains("refuses"));
    }
""", """    fn mainnet_passes_the_launch_check() {
        let cfg = NodeConfig::new(Network::Mainnet);
        assert!(Network::Mainnet.params().is_launched());
        assert!(!matches!(check_config(&cfg), Err(StartError::NotLaunched(_))));
    }
""", "qubiqoind: service test")
    tr.remove_test("apps/qubiqoind/tests/node/cli.rs", "the_binary_refuses_mainnet", "", "qubiqoind: binary refuses mainnet")
    tr.replace("apps/qubiqoin-miner/src/cli.rs", """        // Mainnet addresses decode, but mainnet does not exist yet.
        let mainnet = Address::new(Network::Mainnet, [1; 32]).encode();
        assert!(mainnet.starts_with("qbq1"));
        assert!(
            !Network::Mainnet.params().is_launched(),
            "update this test when the mainnet genesis is frozen"
        );
        assert_eq!(
            parse_payout(&mainnet),
            Err(AddressError::NotLaunched("mainnet"))
        );
""", """        // Mainnet is launched: its addresses are accepted.
        let mainnet = Address::new(Network::Mainnet, [1; 32]).encode();
        assert!(mainnet.starts_with("qbq1"));
        assert!(Network::Mainnet.params().is_launched());
        let m = parse_payout(&mainnet).unwrap();
        assert_eq!((m.network, m.commitment), (Network::Mainnet, [1; 32]));
""", "miner: payout address test")
    # Found by the dry run of tools/dev/launch.ps1: more tests that assert the unlaunched state.
    tr.replace("apps/qubiqoin-miner/tests/miner.rs", """    let mainnet = qubiqoin_core::address::Address::new(Network::Mainnet, PAYOUT).encode();
""", "", "miner: cli case, variable")
    tr.replace("apps/qubiqoin-miner/tests/miner.rs", """    let cases: [(&[&str], &str); 7] = [
""", """    let cases: [(&[&str], &str); 6] = [
""", "miner: cli case count")
    tr.replace("apps/qubiqoin-miner/tests/miner.rs", """        (&["--address", mainnet.as_str()], "has not launched"),
""", "", "miner: cli case")
    tr.replace("apps/qubiqoind/src/cli.rs", """    fn the_default_network_is_mainnet_and_mainnet_is_refused() {
        let a = args(&[]);
        assert_eq!(a.network, "mainnet");
        let e = config(&a).unwrap_err();
        assert!(e.to_string().contains("not been launched"), "{e}");
        let e = config(&args(&["--network", "mainnet"])).unwrap_err();
        assert!(matches!(e, ArgError::Refused(StartError::NotLaunched(_))));
    }
""", """    fn the_default_network_is_mainnet_and_mainnet_is_launched() {
        let a = args(&[]);
        assert_eq!(a.network, "mainnet");
        for a in [a, args(&["--network", "mainnet"])] {
            assert!(!matches!(
                config(&a),
                Err(ArgError::Refused(StartError::NotLaunched(_)))
            ));
        }
    }
""", "qubiqoind: cli unit test")
    tr.replace("apps/qubiqoin-wallet-cli/tests/cli.rs", """    let r = probe.raw(
        &["new", "--phrase-out", "x"],
        Some(PASSWORD),
        &["--network", "mainnet"],
    );
    s.check(
        "new",
        "mainnet is refused: it has no genesis block yet",
        !r.ok() && r.stderr.contains("not been launched"),
        r.brief(),
    );
""", "", "wallet-cli: mainnet refused")
    tr.replace("apps/qubiqoin-walletd/src/config.rs", """        assert!(
            resolve(&args(&["--wallet", "w"]), none()).is_err(),
            "mainnet is not launched"
        );
""", "", "walletd: mainnet refused")
    tr.remove_test("apps/qubiqoin-wallet/tests/server.rs", "mainnet_before_launch_shows_the_truth_and_offers_nothing", "",
                   "wallet: mainnet before launch")
    tr.remove_test("apps/qubiqoin-wallet/src/app.rs", "nothing_runs_on_a_network_that_has_not_launched", "    ",
                   "wallet: nothing runs before launch")
    tr.remove_test("apps/qubiqoin-wallet/src/vault.rs", "mainnet_has_no_wallets_before_launch", "    ",
                   "wallet: no mainnet wallets before launch")
    tr.replace("apps/qubiqoin-wallet/src/chain.rs", """        // Mainnet has no chain a source could be for.
        assert!(NodeSource::remote("http://127.0.0.1:42799", Network::Mainnet).is_err());
""", "", "wallet: no mainnet source")
    tr.replace("crates/qubiqoin-wallet-core/tests/wallet_parts/basics.rs", """#[test]
fn a_network_without_a_genesis_is_refused() {
    let err = Wallet::create(
        Network::Mainnet,
        &test_phrase(30),
        "",
        WalletOptions::default(),
    )
    .unwrap_err();
    assert!(matches!(err, WalletError::Refused(_)), "{err}");
    assert_eq!(WalletOptions::default().gap_limit, 20);
}
""", """#[test]
fn the_default_gap_limit_is_20() {
    assert_eq!(WalletOptions::default().gap_limit, 20);
}
""", "wallet-core: network without genesis")
    tr.replace("crates/qubiqoin-store/src/tests/upstream.rs", """    // Mainnet has no genesis yet.
    assert!(matches!(
        Chain::open(d.path(), Network::Mainnet),
        Err(StoreError::Config(_))
    ));
""", "", "store: mainnet has no genesis")
    tr.replace("crates/qubiqoin-store/src/tests/upstream.rs", "use crate::{Chain, StoreError};",
               "use crate::Chain;", "store: StoreError no longer used")
    tr.replace("crates/qubiqoin-client/src/source.rs", """        // Mainnet has no genesis block yet.
        assert!(NodeSource::remote(Network::Mainnet, &one("http://127.0.0.1:9")).is_err());
""", "", "client: mainnet has no genesis")
    # The frozen mainnet genesis is later than the devnet's: a devnet block
    # re-pointed to it must also be later, or the time rule refuses it first.
    tr.replace("crates/qubiqoin-core/tests/chain_parts/network.rs", """        let mut b = block.clone();
        b.header.prev = other.tip().hash();
        assert_eq!(other.check(&b).map(|_| ()), inv("wrong difficulty"));
""", """        let mut b = block.clone();
        b.header.prev = other.tip().hash();
        b.header.timestamp = b.header.timestamp.max(other.params.genesis_time + 1);
        assert_eq!(other.check(&b).map(|_| ()), inv("wrong difficulty"));
""", "core: devnet block on the frozen mainnet")


def tests_that_assume_a_build_without_release_keys(tr):
    # With release-keys/ in the tree every build carries the production trust
    # root, so the tests of a build without one have nothing to test there.
    skip = """{i}if qubiqoin_update::trust_root_kind() != {kind}::None {{
{i}    eprintln!("skipped: this build carries the release key (release-keys/)");
{i}    return;
{i}}}
"""
    tr.replace("apps/qubiqoin-wallet/src/update.rs", """        // The default build: `qubiqoin-update` compiles no key in.
        assert_eq!(
            qubiqoin_update::trust_root_kind(),
            TrustRootKind::None,
            "this test describes a build without a production key"
        );
""", """        // A build without release-keys/: `qubiqoin-update` compiles no key in.
""" + skip.format(i="        ", kind="TrustRootKind"), "wallet: update without a release key")
    tr.replace("apps/qubiqoin-wallet/src/install.rs", """        assert_eq!(qubiqoin_update::trust_root_kind(), TrustRootKind::None);
        assert_eq!(offer(), Err(Refusal::NoReleaseKey));
""", skip.format(i="        ", kind="TrustRootKind") + """        assert_eq!(offer(), Err(Refusal::NoReleaseKey));
""", "wallet: install without a release key")
    tr.replace("apps/qubiqoin-wallet/tests/server.rs", """fn updates_are_said_to_be_unavailable_in_a_build_without_a_release_key() {
    let w = Wallet::start(Network::Devnet, false);
""", """fn updates_are_said_to_be_unavailable_in_a_build_without_a_release_key() {
""" + skip.format(i="    ", kind="qubiqoin_update::TrustRootKind") + """    let w = Wallet::start(Network::Devnet, false);
""", "wallet: server without a release key")


def documentation(tr, v):
    rel = "docs/spec/consensus-v1.md"
    tr.replace(rel, "| initial difficulty | set at freeze | 20,000,000 | 200 |",
               f"| initial difficulty | {comma_number(v['difficulty'])} | 20,000,000 | 200 |", "spec: difficulty")
    tr.replace(rel, "| genesis time (Unix seconds) | set at freeze | 1,796,342,400 | 1,796,342,400 |",
               f"| genesis time (Unix seconds) | {comma_number(v['time'])} | 1,796,342,400 | 1,796,342,400 |", "spec: genesis time")
    tr.replace(rel, "| Bitcoin anchor | set at freeze | none | none |",
               f"| Bitcoin anchor | block {comma_number(v['height'])}, `{v['hash']}` | none | none |", "spec: anchor")
    tr.replace(rel, """Mainnet's initial difficulty, genesis time and Bitcoin anchor are set when
genesis is frozen; until then no mainnet genesis exists and software must
refuse to run mainnet. There is no checkpoint at launch.
""", f"""Mainnet's initial difficulty, genesis time and Bitcoin anchor were set when
genesis was frozen on {v['freeze_date']} UTC; its genesis block hash is
`{v['genesis']}`. There is no checkpoint at launch.
""", "spec: paragraph")


def version_and_packaging(tr, v):
    old = None
    m = re.search(r'(?ms)^\[workspace\.package\]\s*$.*?^version = "([^"]+)"', tr.text("Cargo.toml") or "")
    if not m:
        tr.problems.append("Cargo.toml: no version in [workspace.package]")
        return
    old = m.group(1)
    new = v["version"]
    if old != new:
        tr.replace("Cargo.toml", f'[workspace.package]\nversion = "{old}"', f'[workspace.package]\nversion = "{new}"',
                   "workspace version")
        lock = tr.text("Cargo.lock")
        if lock is not None:
            nl = tr.eol("Cargo.lock")
            blocks = lock.split(nl + nl)
            count = 0
            for i, b in enumerate(blocks):
                if b.startswith("[[package]]") and "source = " not in b and re.search(r'(?m)^name = "qubiqoin', b) \
                        and f'version = "{old}"' in b:
                    blocks[i] = b.replace(f'version = "{old}"', f'version = "{new}"', 1)
                    count += 1
            if count == 0:
                tr.problems.append("Cargo.lock: no workspace package carries the old version")
            tr.set("Cargo.lock", (nl + nl).join(blocks))
    date = datetime.datetime.fromtimestamp(v["time"], datetime.timezone.utc).strftime("%a, %d %b %Y %H:%M:%S +0000")
    changelog = tr.text("deploy/packaging/deb/changelog")
    if changelog is not None and not changelog.startswith(f"qubiqoin ({new})"):
        nl = tr.eol("deploy/packaging/deb/changelog")
        entry = (f"qubiqoin ({new}) unstable; urgency=medium\n\n"
                 f"  * Mainnet release. Genesis block {v['genesis']},\n"
                 f"    anchored to Bitcoin block {v['height']}.\n\n"
                 f" -- {MAINTAINER}  {date}\n\n").replace("\n", nl)
        tr.set("deploy/packaging/deb/changelog", entry + changelog)
    rel = "deploy/packaging/build-packages.sh"
    tr.replace(rel, "MAINTAINER=${QUBIQOIN_DEB_MAINTAINER:-QUBIQOIN contributors <qubiqoin@users.noreply.github.com>}",
               "MAINTAINER=${QUBIQOIN_DEB_MAINTAINER:-" + MAINTAINER + "}", "deb maintainer")
    tr.replace(rel, """ The network has not launched: until the mainnet genesis block is frozen
 the node refuses to run mainnet. The node and miner services are not
""", f""" The QUBIQOIN mainnet launched on {v['freeze_date'][:10]}; its genesis block is
 {v['genesis']}.
 The node and miner services are not
""", "deb description")
    tr.replace("deploy/packaging/tarball/README.txt", """THE NETWORK HAS NOT LAUNCHED. There is no mainnet yet, and qubiqoind refuses
to run mainnet until its genesis block is frozen:

  $ ./qubiqoind
  qubiqoind: QUBIQOIN has not been launched: its genesis block is not frozen
  yet, so this software refuses to run it. Use --network testnet or
  --network devnet.
  (exit status 2)
""", f"""The QUBIQOIN mainnet launched on {v['freeze_date'][:10]}. Its genesis block is
{v['genesis']}.

  $ ./qubiqoind             a mainnet full node (P2P 40333, API 127.0.0.1:40334)
""", "tarball readme")
    rel = "deploy/docker/Dockerfile"
    tr.replace(rel, """# Mainnet has not launched. The default command starts a mainnet node, and
# until the mainnet genesis block is frozen qubiqoind refuses to do that and
# exits with status 2. Until then use devnet; examples are at the end of this
# file and in docs/operations/running-a-dna.md.
""", f"""# The default command starts a mainnet node. Mainnet launched on
# {v['freeze_date'][:10]}; its genesis block is
# {v['genesis']}.
# Devnet examples are at the end of this file and in
# docs/operations/running-a-dna.md.
""", "dockerfile header")
    tr.replace(rel, 'org.opencontainers.image.description="qubiqoind and qubiqoin-miner. Pre-launch: mainnet does not exist yet and the node refuses to run it."',
               'org.opencontainers.image.description="qubiqoind and qubiqoin-miner, the QUBIQOIN mainnet node (DNA) and miner."',
               "dockerfile label")
    tr.replace(rel, """# A mainnet full node: P2P on 0.0.0.0:40333, the API on the container's
# loopback only. REFUSED UNTIL MAINNET LAUNCHES (exit status 2).
""", """# A mainnet full node: P2P on 0.0.0.0:40333, the API on the container's
# loopback only.
""", "dockerfile cmd comment")
    tr.replace("deploy/docker/compose.node.yml", """# MAINNET HAS NOT LAUNCHED. With the defaults below the node is told to run
# mainnet, refuses ("QUBIQOIN has not been launched", exit status 2), and
# Docker starts it again and again, each time with the same refusal. Until
# launch, run it only on a development network:
""", """# With the defaults below the node runs mainnet. A development network
# instead:
""", "compose comment")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--root", required=True)
    ap.add_argument("--height", type=int, required=True)
    ap.add_argument("--hash", required=True)
    ap.add_argument("--time", type=int, required=True)
    ap.add_argument("--genesis", required=True)
    ap.add_argument("--version", required=True)
    ap.add_argument("--difficulty", type=int, default=6_000_000_000)
    ap.add_argument("--check", action="store_true", help="apply nothing; report whether every rule matches")
    a = ap.parse_args(argv)
    for name, value in (("--hash", a.hash), ("--genesis", a.genesis)):
        if not re.fullmatch(r"[0-9a-f]{64}", value):
            raise SystemExit(f"freeze: {name} must be 64 lower-case hexadecimal characters")
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", a.version):
        raise SystemExit("freeze: --version must be MAJOR.MINOR.PATCH")
    if a.height < 1 or a.time < 1_700_000_000 or a.difficulty < 1_000_000:
        raise SystemExit("freeze: height, time or difficulty out of range")
    t = datetime.datetime.fromtimestamp(a.time, datetime.timezone.utc)
    v = {"height": a.height, "hash": a.hash, "time": a.time, "genesis": a.genesis, "version": a.version,
         "difficulty": a.difficulty, "freeze_date": t.strftime("%Y-%m-%d %H:%M"), "t_utc": t.strftime("%Y-%m-%d %H:%M:%S")}
    tr = Tree(a.root)
    params_rs(tr, v)
    tests_that_assert_the_unlaunched_state(tr)
    tests_that_assume_a_build_without_release_keys(tr)
    documentation(tr, v)
    version_and_packaging(tr, v)
    if tr.problems:
        for p in tr.problems:
            print("FAIL", p)
        print("freeze: nothing was written")
        return 1
    if a.check:
        print("freeze: every rule matches once (nothing written: --check)")
        return 0
    changed = tr.write()
    print("changed:")
    for rel in sorted(changed):
        print(rel)
    return 0


if __name__ == "__main__":
    sys.exit(main())
