// Derived from Genoryn Krypton (the light wallet's remembered verified work,
// krypton-wallet-core, as fixed by audit finding L-3); see NOTICE.

//! The persisted state of a light client: its verified header chain and the
//! total work of that chain.
//!
//! The rule (upstream audit finding L-3): **only verified work is ever
//! remembered.** Upstream once stored the work a tip claimed before the
//! blocks up to it had been checked, so a tip that then failed kept the
//! wallet away from honest nodes for hours. Here that cannot be expressed:
//! the only thing [`encode`] accepts is a [`HeaderChain`], and a
//! `HeaderChain` holds nothing but headers that passed every check. A claim
//! (a server's tip, a sampled proof) has no encoding.
//!
//! The remembered work is what stops a later server from walking the client
//! back: after a restart the client still refuses any chain that does not
//! carry strictly more verified work than the stored one.
//!
//! File layout (all integers little-endian):
//!
//! ```text
//! "QBQLIGHT" || u32 version (= 1) || genesis_hash [32] || u128 work
//!   || u32 n_pre || Header[n_pre] || u64 n || Header[n] || checksum [32]
//! checksum = H("Qubiqoin/light/state/v1", everything before it)
//! ```
//!
//! `Header[n]` are the verified headers from the trusted starting point;
//! `Header[n_pre]` are the headers before a checkpoint start (none at
//! launch). The checksum detects a damaged file; it is not a signature. The
//! file is trusted like the wallet file beside it: by default loading checks
//! the checksum, the network, every link between the headers and that the
//! stored work is the work of the stored headers, and
//! [`decode`] with `verify_at` re-verifies every header in full.

use crate::error::{LightError, Result};
use crate::headers::HeaderChain;
use qubiqoin_core::ChainParams;
use qubiqoin_core::codec::{Reader, Writer};
use qubiqoin_core::types::{BlockHeader, HEADER_LEN};
use qubiqoin_crypto::hash::tagged;
use std::path::Path;

const MAGIC: &[u8; 8] = b"QBQLIGHT";
const VERSION: u32 = 1;
/// Tag of the state-file checksum. Not consensus.
pub const STATE_TAG: &str = "Qubiqoin/light/state/v1";

/// Serializes the verified chain.
pub fn encode(chain: &HeaderChain) -> Vec<u8> {
    let pre = chain.pre_headers();
    let headers = chain.headers();
    let mut w = Writer::with_capacity(104 + HEADER_LEN * (pre.len() + headers.len()));
    w.raw(MAGIC)
        .u32(VERSION)
        .raw(&chain.genesis_hash())
        .u128(chain.work())
        .u32(pre.len() as u32);
    for h in pre {
        w.raw(&h.to_bytes());
    }
    w.u64(headers.len() as u64);
    for h in headers {
        w.raw(&h.to_bytes());
    }
    let checksum = tagged(STATE_TAG, &w.0);
    w.raw(&checksum);
    w.0
}

/// Rebuilds the verified chain of `params` from bytes written by [`encode`].
///
/// With `verify_at = Some(now)` every stored header is verified again in
/// full (proof of work, difficulty, time); with `None` the links between
/// them are checked. Either way the stored work must equal the work of the
/// stored headers.
pub fn decode(params: ChainParams, bytes: &[u8], verify_at: Option<u64>) -> Result<HeaderChain> {
    let bad = |m: &str| LightError::Local(format!("state file: {m}"));
    let Some(body_len) = bytes.len().checked_sub(32) else {
        return Err(bad("too short"));
    };
    let (body, checksum) = bytes.split_at(body_len);
    if tagged(STATE_TAG, body) != checksum {
        return Err(bad("damaged (checksum mismatch)"));
    }
    let short = |_| bad("truncated");
    let mut r = Reader::new(body);
    if r.take(MAGIC.len()).map_err(short)? != MAGIC {
        return Err(bad("not a light-client state file"));
    }
    if r.u32().map_err(short)? != VERSION {
        return Err(bad("written by another version"));
    }
    let genesis: [u8; 32] = r.array().map_err(short)?;
    if genesis != params.genesis_hash() {
        return Err(bad("is for another network"));
    }
    let work = r.u128().map_err(short)?;
    fn read_headers(r: &mut Reader<'_>, n: usize) -> Result<Vec<BlockHeader>> {
        let bad = |m: &str| LightError::Local(format!("state file: {m}"));
        // Refuse a count the input cannot hold before allocating for it.
        if r.remaining() / HEADER_LEN < n {
            return Err(bad("truncated"));
        }
        (0..n)
            .map(|_| BlockHeader::from_reader(r).map_err(|_| bad("holds a malformed header")))
            .collect()
    }
    let n_pre = r.u32().map_err(short)? as usize;
    let pre = read_headers(&mut r, n_pre)?;
    let n = usize::try_from(r.u64().map_err(short)?).map_err(|_| bad("truncated"))?;
    let headers = read_headers(&mut r, n)?;
    r.finish().map_err(|_| bad("has trailing bytes"))?;
    let chain = HeaderChain::from_stored(params, &pre, &headers, verify_at)?;
    if chain.work() != work {
        return Err(bad("the stored work is not the work of the stored headers"));
    }
    Ok(chain)
}

/// Writes the verified chain to `path`: to a temporary file beside it first,
/// then renamed over it, so a crash leaves either the old state or the new
/// one.
pub fn save(path: &Path, chain: &HeaderChain) -> Result<()> {
    use std::io::Write as _;
    let err = |e: std::io::Error| LightError::Local(format!("{}: {e}", path.display()));
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    let mut f = std::fs::File::create(&tmp).map_err(err)?;
    f.write_all(&encode(chain)).map_err(err)?;
    f.sync_all().map_err(err)?;
    drop(f);
    std::fs::rename(&tmp, path).map_err(err)
}

/// Reads the chain stored at `path`, or `None` if there is no such file.
pub fn load(
    params: ChainParams,
    path: &Path,
    verify_at: Option<u64>,
) -> Result<Option<HeaderChain>> {
    match std::fs::read(path) {
        Ok(bytes) => decode(params, &bytes, verify_at).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(LightError::Local(format!("{}: {e}", path.display()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qubiqoin_core::Network;

    #[test]
    fn a_fresh_chain_round_trips() {
        let p = Network::Devnet.params();
        let chain = HeaderChain::new(p.clone()).unwrap();
        let bytes = encode(&chain);
        assert_eq!(bytes.len(), 8 + 4 + 32 + 16 + 4 + 8 + 300 + 32);
        for verify_at in [None, Some(p.genesis_time)] {
            let back = decode(p.clone(), &bytes, verify_at).unwrap();
            assert_eq!(back.tip_hash(), chain.tip_hash());
            assert_eq!(back.work(), chain.work());
            assert_eq!(back.headers(), chain.headers());
        }
    }

    #[test]
    fn damaged_and_foreign_files_are_refused() {
        let p = Network::Devnet.params();
        let bytes = encode(&HeaderChain::new(p.clone()).unwrap());
        // Truncation at every length, and any single flipped bit.
        for cut in 0..bytes.len() {
            assert!(decode(p.clone(), &bytes[..cut], None).is_err(), "{cut}");
        }
        for i in (0..bytes.len()).step_by(7) {
            let mut b = bytes.clone();
            b[i] ^= 0x10;
            let e = decode(p.clone(), &b, None).unwrap_err();
            assert!(matches!(e, LightError::Local(_)), "{e}");
        }
        let mut long = bytes.clone();
        long.push(0);
        assert!(decode(p.clone(), &long, None).is_err());
        // A devnet file is not a testnet state.
        let e = decode(Network::Testnet.params(), &bytes, None).unwrap_err();
        assert!(e.to_string().contains("another network"), "{e}");
        // A file whose stored work is not the work of its headers (checksum
        // recomputed, so only that rule can refuse it).
        let mut b = bytes[..bytes.len() - 32].to_vec();
        b[44] ^= 1;
        let sum = tagged(STATE_TAG, &b);
        b.extend_from_slice(&sum);
        let e = decode(p, &b, None).unwrap_err();
        assert!(e.to_string().contains("stored work"), "{e}");
    }
}
