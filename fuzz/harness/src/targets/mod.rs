//! The targets. `ALL` is the list; `fuzz/Cargo.toml` and
//! `fuzz/fuzz_targets/*.rs` are generated from it by
//! `scripts/gen-targets.py`.

use crate::Target;

pub mod client;
pub mod common;
pub mod core_block;
pub mod core_misc;
pub mod core_policy;
pub mod core_tx;
pub mod crypto;
pub mod light;
pub mod node;
pub mod node_net;
pub mod p2p;
pub mod p2p_net;
pub mod store;
pub mod update;
pub mod wallet;
pub mod walletd;

const fn t(
    name: &'static str,
    krate: &'static str,
    entry: &'static str,
    properties: &'static str,
    run: fn(&[u8]),
    critical: bool,
    max_len: usize,
) -> Target {
    Target {
        name,
        krate,
        entry,
        properties,
        run,
        critical,
        needs_net: false,
        max_len,
        timeout_secs: 20,
        smoke_div: 1,
    }
}

const fn net(mut target: Target) -> Target {
    target.needs_net = true;
    target
}

const fn slow(mut target: Target, timeout_secs: u32) -> Target {
    target.timeout_secs = timeout_secs;
    target
}

/// See `Target::smoke_div`.
const fn div(mut target: Target, smoke_div: usize) -> Target {
    target.smoke_div = smoke_div;
    target
}

pub static ALL: &[Target] = &[
    // ---- qubiqoin-core: consensus encodings ----
    div(
        t(
            "tx_decode",
            "qubiqoin-core",
            "Transaction::from_bytes",
            "canonical (re-encoding equals the input); encoded_len; check_bounds agrees; txid/wtxid by three code paths; parts round-trip; sighash never panics and separates flags; check_tx refuses missing inputs; allocation <= 96*len + 16 KiB",
            core_tx::tx_decode,
            true,
            4096,
        ),
        8,
    ),
    t(
        "tx_structured",
        "qubiqoin-core",
        "Transaction::to_bytes / from_bytes / check_bounds on transactions built with `arbitrary`",
        "decode(encode(x)) == x exactly when check_bounds accepts x; every property of tx_decode on the result",
        core_tx::tx_structured,
        true,
        512,
    ),
    t(
        "witness_decode",
        "qubiqoin-core",
        "Witness::decode, Auth::decode, TxOut::from_bytes, OutPoint::from_bytes",
        "canonical; encoded_len; authorizations never exceed the input; allocation bounds",
        core_tx::witness_decode,
        true,
        2048,
    ),
    t(
        "block_decode",
        "qubiqoin-core",
        "Block::from_bytes",
        "canonical; encoded_len and block_len; shares strictly ascending; tx_root/witness_root by consensus, by ids and by the light client's tree; check_body_commitments and light verify_block agree with the roots; allocation <= 96*len + 64 KiB",
        core_block::block_decode,
        true,
        4096,
    ),
    t(
        "block_structured",
        "qubiqoin-core",
        "Block::to_bytes / from_bytes on blocks built with `arbitrary`",
        "a block decodes exactly when it obeys the decoder's rules; decode(encode(x)) == x",
        core_block::block_structured,
        true,
        1024,
    ),
    div(
        t(
            "chain_submit",
            "qubiqoin-core",
            "testutil::MemChain::submit_bytes (decode, check_block, apply) on a devnet chain of 6 mined blocks",
            "a rejected block leaves the state digest unchanged; an accepted block keeps the supply invariant and undo restores the digest",
            core_block::chain_submit,
            true,
            4096,
        ),
        4,
    ),
    t(
        "header_decode",
        "qubiqoin-core",
        "BlockHeader::from_bytes, BlockHeader from JSON, consensus::check_header, check_share_context",
        "canonical 300 bytes; hash is the hash of the bytes; pow_hash excludes exactly the nonce; JSON round trip; binary and JSON forms agree; an accepted header extends its parent; zero allocation for the binary decoder",
        core_block::header_decode,
        true,
        600,
    ),
    t(
        "policy_decode",
        "qubiqoin-core",
        "Policy::decode",
        "canonical; commitment is the hash of the input; Policy::new of the decoded branches (in any order) is the same policy; wallet descriptor of the policy is the same contract and its text round-trips; allocation <= 8*len + 4 KiB",
        core_policy::policy_decode,
        true,
        1024,
    ),
    t(
        "policy_structured",
        "qubiqoin-core",
        "Policy::new against Policy::decode on branches built with `arbitrary`",
        "decode accepts exactly the canonical encoding of what new accepts; decode(encode(p)) == p",
        core_policy::policy_structured,
        true,
        512,
    ),
    div(
        t(
            "keybundle_decode",
            "qubiqoin-crypto",
            "pqdual::KeyBundle::from_bytes, kem::PublicKey::from_bytes, update::parse_public_key_text",
            "canonical; key_id is the hash of the input; binary and text readers agree",
            core_policy::keybundle_decode,
            false,
            3000,
        ),
        4,
    ),
    t(
        "address_parse",
        "qubiqoin-core",
        "Address::decode, decode_for, bech32m_decode, convert_bits",
        "accepted text is the canonical text in one case; round trip; network binding; any 1 to 4 changed characters are refused",
        core_misc::address_parse,
        false,
        120,
    ),
    t(
        "qid_names",
        "qubiqoin-core",
        "names::is_valid_name, address::qid_parse / qid_display, qubiqoind rest::parse_name, NameRecord::from_bytes",
        "is_valid_name equals section 9.1 written again; the core, the node and the output decoder agree about every name; round trips",
        core_misc::qid_names,
        false,
        80,
    ),
    t(
        "filter_decode",
        "qubiqoin-core",
        "filter::Filter::decode, filter_matches, build_filter",
        "canonical (values re-encode to the input with an independent encoder); values ascending and in range; a built filter decodes, is the specified encoding and matches every element; allocation <= 4*len + 1 KiB",
        core_misc::filter_decode,
        false,
        600,
    ),
    t(
        "mmr_proof",
        "qubiqoin-core",
        "mmr::verify, verify_work, prove, MmrProof from JSON",
        "a built proof verifies and states the work of the leaves before it and in total; any one change makes it fail; arbitrary proofs never panic",
        core_misc::mmr_proof,
        false,
        2048,
    ),
    div(
        t(
            "share_payout",
            "qubiqoin-core",
            "reward::Account, payout_digest, share_root, mul_div, share_difficulty, light verify_payouts, check_share_context",
            "canonical accounts; mul_div exact for small operands; the digest binds count, order and every field; shares only inside their window",
            core_misc::share_payout,
            false,
            2048,
        ),
        2,
    ),
    t(
        "difficulty",
        "qubiqoin-core",
        "difficulty::next_difficulty, checked_next_difficulty, consensus::median_time_past",
        "never panics or overflows on any history; the two forms agree; result at least the minimum; \
         the initial difficulty for blocks 1 and 2, then exactly the rule of section 8.4",
        core_block::difficulty,
        false,
        2048,
    ),
    // ---- qubiqoin-crypto ----
    div(
        slow(
            t(
                "sig_verify",
                "qubiqoin-crypto",
                "pqdual::verify_auth, verify_release, verify_node_identity; kem decapsulate; aead::open",
                "garbage is refused without a panic; wrong lengths refused; a valid signature covers message, key and both components and is bound to its context",
                crypto::sig_verify,
                false,
                256,
            ),
            60,
        ),
        64,
    ),
    // ---- qubiqoin-p2p ----
    t(
        "p2p_message",
        "qubiqoin-p2p",
        "message::Message::decode (18 message types, GetHeaders and Headers included) under three sets of payload limits",
        "canonical (Hello: up to the sanitised user agent); decode(encode(m)) == m; every count and length within its maximum; no message longer than max_message_len(); allocation <= 8*len + 16 KiB",
        p2p::p2p_message,
        true,
        2048,
    ),
    t(
        "p2p_message_structured",
        "qubiqoin-p2p",
        "Message::encode / decode on messages built with `arbitrary`",
        "a message decodes exactly when it is within the limits; decode(encode(m)) == m up to the documented normalisation; one byte more or less never decodes",
        p2p::p2p_message_structured,
        true,
        512,
    ),
    div(
        net(slow(
            t(
                "p2p_frame",
                "qubiqoin-p2p",
                "session: SendHalf::send / RecvHalf::recv between two real sessions with a proxy in the path (loopback TCP)",
                "untouched frames arrive unchanged in both directions; a flipped bit, a cut, a replay, a reordering and injected bytes are all refused; a failed session stays closed; frames above the limit are not sent",
                p2p_net::p2p_frame,
                true,
                512,
            ),
            30,
        )),
        32,
    ),
    div(
        net(slow(
            t(
                "p2p_handshake",
                "qubiqoin-p2p",
                "session::respond and session::initiate with attacker-chosen handshake bytes (loopback TCP)",
                "a wrong prefix costs no key-encapsulation work and gets no answer; no handshake completes on a short or foreign hello; nothing after the hello is accepted as a frame; never waits on a closed connection",
                p2p_net::p2p_handshake,
                false,
                1400,
            ),
            30,
        )),
        32,
    ),
    div(
        t(
            "p2p_record",
            "qubiqoin-p2p",
            "record::NodeRecord::from_bytes, check, verify_signature, verify",
            "canonical; endpoint rules; check() implies the node id is the hash of the key; a valid signature covers every field and the network",
            p2p::p2p_record,
            false,
            8000,
        ),
        16,
    ),
    t(
        "p2p_peerbook",
        "qubiqoin-p2p",
        "book::PeerBook::decode (the peer-book file), with and without the file checksum fixed up",
        "limits hold whatever the file says; nothing dated in the future or refused by the address policy is loaded; save(load(x)) loads to the same book; another network's file is refused; allocation <= 16*len + 256 KiB",
        p2p::p2p_peerbook,
        false,
        2048,
    ),
    // ---- qubiqoin-wallet-core ----
    div(
        slow(
            t(
                "psqt_decode",
                "qubiqoin-wallet-core",
                "psqt::Psqt::from_bytes, from_base64, check, inspect, finalize, extract, combine with itself",
                "canonical; round trip in binary and Base64; txid by three code paths; one signature component is never complete; the summary's totals and fee; extract works exactly when finalize did; allocation <= 96*len + 64 KiB",
                wallet::psqt_decode,
                true,
                4096,
            ),
            60,
        ),
        32,
    ),
    div(
        slow(
            t(
                "psqt_structured",
                "qubiqoin-wallet-core",
                "Psqt::create, to_bytes / from_bytes, combine in both orders, finalize, on PSQTs built with `arbitrary` and on parts of the signed seed PSQTs",
                "decode(encode(x)) == x; combine is commutative, idempotent, loses nothing and changes nothing when it refuses; the result is well formed",
                wallet::psqt_structured,
                true,
                512,
            ),
            60,
        ),
        64,
    ),
    t(
        "descriptor_parse",
        "qubiqoin-wallet-core",
        "descriptor::parse (with the checksum as given and fixed up), Descriptor::policy, from_policy",
        "accepted text is the canonical text; the descriptor is a canonical policy; from_policy keeps the contract",
        wallet::descriptor_parse,
        false,
        600,
    ),
    div(
        t(
            "wallet_file",
            "qubiqoin-wallet-core",
            "file::FileKey::needs_password / open_with_seed / open_with_password (header parsing), wallet::WatchOnlyExport::from_bytes",
            "a refused header costs no key derivation and no allocation; no container opens without its key; a sealed container opens and stops opening after any change; watch-only lists are canonical",
            wallet::wallet_file,
            false,
            600,
        ),
        2,
    ),
    t(
        "wallet_transfer",
        "qubiqoin-wallet-core",
        "transfer::base64_decode, ChunkAssembler::add / add_text / finish, split",
        "Base64 is canonical; chunks of an object reassemble in any order; a damaged chunk is refused; allocation of the assembler <= 8*len + 64 KiB",
        wallet::wallet_transfer,
        false,
        2048,
    ),
    div(
        t(
            "recovery_phrase",
            "qubiqoin-wallet-core",
            "keys::RecoveryPhrase::parse",
            "an accepted text spells the canonical phrase up to case, white space and positions; both written forms parse back; 23 and 25 words are refused; Debug prints nothing",
            wallet::recovery_phrase,
            false,
            600,
        ),
        2,
    ),
    div(
        slow(
            t(
                "signed_message",
                "qubiqoin-wallet-core",
                "message::SignedLogin::from_bytes / from_base64, verify_login",
                "canonical; verify_login returns the address of the key or fails; a valid signature covers every field; domain, nonce, network and expiry are enforced",
                wallet::signed_message,
                false,
                1024,
            ),
            60,
        ),
        16,
    ),
    // ---- qubiqoin-client ----
    t(
        "amount_parse",
        "qubiqoin-client",
        "amount::parse_qbq, walletd json::amount_from_raw, core emission::parse_amount, http::outpoint_from_text",
        "the amount is the one the text states by the definition, to the qubit; the three readers agree; every amount has one text",
        client::amount_parse,
        false,
        64,
    ),
    div(
        net(t(
            "client_json",
            "qubiqoin-client",
            "http::NodeClient: every reader of a node's answer (23 request kinds), against a mock node on loopback",
            "no answer makes the client panic; what is returned is what was asked for (heights, hashes, counts); node text is cleaned",
            client::client_json,
            false,
            2048,
        )),
        8,
    ),
    // ---- qubiqoin-light ----
    div(
        t(
            "merkle_proof",
            "qubiqoin-light",
            "merkle::InclusionProof::from_bytes / from JSON / root_for / verify, merkle::root, prove",
            "canonical; the light client's root is the consensus root; a built proof verifies for its leaf only, in its tree only; any one change makes it fail",
            light::merkle_proof,
            false,
            1024,
        ),
        2,
    ),
    div(
        slow(
            t(
                "light_proofs",
                "qubiqoin-light",
                "verify::verify_filter, verify_block, verify_tx_inclusion, verify_payouts; flyclient::verify_flyclient on a FlyProof from JSON; state::decode (the state file, checksum as given and fixed up)",
                "only the committed filter, block and payouts are accepted; a work claim is for the proven tip; a state file that loads re-encodes to itself and re-verifies in full",
                light::light_proofs,
                false,
                4096,
            ),
            60,
        ),
        128,
    ),
    div(
        slow(
            t(
                "light_sync",
                "qubiqoin-light",
                "client::LightClient::sync_with, filters, block, payouts, scan, resolve_name against a server that changes its answers as the input says",
                "the chain the client holds re-verifies in full after every run; work never goes down and never exceeds the honest chain's; with an honest source present the client reaches the honest tip; blocks and payouts returned are committed by a verified header",
                light::light_sync,
                false,
                256,
            ),
            120,
        ),
        512,
    ),
    // ---- qubiqoin-update ----
    t(
        "update_manifest",
        "qubiqoin-update",
        "manifest::Manifest::parse, validate_asset_name, version::Version::parse / parse_tag, url::HttpsUrl::parse / resolve",
        "canonical manifest bytes; every rule of validate() holds for what parses; asset names are plain file names; versions print as they were written and are totally ordered; URLs re-parse to themselves",
        update::update_manifest,
        false,
        1024,
    ),
    div(
        slow(
            t(
                "update_check",
                "qubiqoin-update",
                "Updater::check_detailed with every URL answered from the input (release list JSON, manifest, signature envelope); trust::verify_detached",
                "nothing is accepted unless the release key signed exactly the manifest bytes; an unsigned manifest never raises the stored sequence; rollback protection; bounded reads",
                update::update_check,
                false,
                2048,
            ),
            60,
        ),
        32,
    ),
    // ---- qubiqoind, qubiqoin-walletd ----
    slow(
        t(
            "node_rpc",
            "qubiqoind",
            "POST /rpc through api::router (JSON-RPC: hex, heights, ids, batches)",
            "the answer is always valid JSON of the right shape; batch answers match the batch; ids come back unchanged; no internal error; the chain does not change; allocation <= 256*len + 8 MiB",
            node::node_rpc,
            false,
            1024,
        ),
        30,
    ),
    div(
        slow(
            t(
                "node_rest",
                "qubiqoind",
                "GET /v1/* (path and query from the input) and POST /v1/tx, /v1/names/market, /v1/mining/* (body from the input) through api::router",
                "no 500; every error is JSON with code and message; success answers are valid JSON; a block by height and by hash is the same; POST /v1/tx accepts nothing made of fuzz input",
                node::node_rest,
                false,
                512,
            ),
            30,
        ),
        4,
    ),
    div(
        net(slow(
            t(
                "node_headers",
                "qubiqoind",
                "headersync: Node::on_headers / verify_headers, reached as a peer over loopback TCP (handshake, Hello, a declined block, then a Headers answer made from the input)",
                "the node's tip never changes; a lighter branch is never admitted as heavier; nothing of a declined branch is stored; the true headers are verified once and judged not heavier without a penalty; an undecodable header counts as invalid; the node always answers or closes",
                node_net::node_headers,
                false,
                64,
            ),
            60,
        )),
        128,
    ),
    div(
        slow(
            t(
                "store_open",
                "qubiqoin-store",
                "Chain::open_with on a database file with edited bytes (bursts, zeroed and swapped pages, cuts, appended bytes), with and without the engine check",
                "an error or one whole committed state of the chain; a panic only inside the store's own panic boundary, ending as ResyncRequired; with the engine check: supply and integrity verify",
                store::store_open,
                false,
                64,
            ),
            60,
        ),
        1024,
    ),
    t(
        "walletd_request",
        "qubiqoin-walletd",
        "json::RawRequest, Param (str, bool, u64, i64, amount, array, object), rpc::Args, parse_hash, auth::Auth::accepts / check, host_is_local",
        "every typed reader agrees with the JSON value; amounts agree with the client's parser; only the exact credentials are accepted; allocation <= 4*len + 4 KiB",
        walletd::walletd_request,
        false,
        512,
    ),
];
