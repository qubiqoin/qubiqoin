//! Additional relay checks for spending a wallet's own unconfirmed change.
//!
//! A mempool is not committed by the chain. Its contents are the node's
//! claim, even when the parent bytes match. The wallet's verified scan and
//! local transaction graph decide which coins may be considered at all.
//! A relay can only narrow that set. Never apply this to outside payments.

use crate::{ClientError, NodeClient, Result, TxInfo, TxStatus};
use qubiqoin_core::{
    Hash32, Network, OutPoint, TxOut, address::Address, difficulty::TARGET_SPACING,
    params::MAX_FUTURE_DRIFT,
};
use qubiqoin_wallet_core::{Wallet, state::PendingTx, wallet::MAX_UNCONFIRMED_CHAIN};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

const WINDOW: Duration = Duration::from_secs(20);
const TIP: &str = "sync the wallet to the node's current verified tip before using change";

fn same_tip(wallet: &Wallet, client: &NodeClient) -> Result<()> {
    let scan = &wallet.state().scan;
    let block = scan
        .recent
        .last()
        .ok_or_else(|| ClientError::unavailable(TIP))?;
    let network = wallet.network();
    let params = network.params();
    let info = client.info()?;
    let now = qubiqoin_core::now();
    if !scan.first_scan_done
        || !scan.genesis_checked
        || info.network != network
        || info.genesis != params.genesis_hash()
        || info.chain_id != params.chain_id
        || info.height != block.height
        || info.tip != block.hash
        || (network == Network::Mainnet
            && (!info.synced
                || now.saturating_sub(block.time) > 30 * TARGET_SPACING
                || block.time > now.saturating_add(MAX_FUTURE_DRIFT)))
    {
        return Err(ClientError::unavailable(TIP));
    }
    Ok(())
}

fn matches_parent(p: &PendingTx, info: &TxInfo) -> bool {
    info.status == TxStatus::Mempool
        && info.confirmations == 0
        && info.block.is_none()
        && info.height.is_none()
        && info.txid == p.txid
        && p.tx.txid() == p.txid
        && info.wtxid == p.tx.wtxid()
        && info.size == p.tx.size() as u64
        && info.fee == Some(p.fee)
        && info
            .inputs
            .iter()
            .map(|input| input.outpoint)
            .eq(p.tx.inputs.iter().copied())
        && info.outputs.len() == p.tx.outputs.len()
}

// The entry for a parent's output must point to the exact local child,
// or to no spender at all if this is a coin we still want to offer.
fn links(
    network: Network,
    parent: &PendingTx,
    info: &TxInfo,
    index: u32,
    child: Option<Hash32>,
) -> bool {
    let Some(TxOut::Pay { commitment, value }) = parent.tx.outputs.get(index as usize) else {
        return false;
    };
    info.outputs.get(index as usize).is_some_and(|output| {
        output.index == index
            && output.kind == "pay"
            && output.value == *value
            && output.spent_by == child
            && output.address.as_deref().is_some_and(|address| {
                Address::decode_for(network, address).is_ok_and(|a| a.commitment == *commitment)
            })
    })
}

/// A fresh, per-outpoint allowlist. An unobserved, missing or conflicting
/// parent disqualifies its descendants, not independent change. Errors mean
/// the caller must discard any previous result. Recheck before signing and
/// before committing the approved plan. This never broadcasts a transaction.
pub fn eligible(wallet: &Wallet, client: &NodeClient) -> Result<BTreeSet<OutPoint>> {
    let candidates: BTreeSet<_> = wallet
        .unconfirmed_change()
        .into_iter()
        .filter(|c| c.depth < MAX_UNCONFIRMED_CHAIN)
        .map(|c| c.coin.outpoint)
        .collect();
    if candidates.is_empty() {
        return Ok(candidates);
    }
    let started = Instant::now();
    same_tip(wallet, client)?;
    let allowed = check_graph(
        wallet.network(),
        &wallet.pending_in_order(),
        candidates,
        |p| {
            if started.elapsed() >= WINDOW {
                return None;
            }
            // The txid alone does not commit to the witness. Require the actual
            // serialized transaction from the relay, not a list of identifiers.
            let bytes = client.raw_tx(&p.txid).ok()??;
            if bytes != p.tx.to_bytes() {
                return None;
            }
            client.tx_with_spenders(&p.txid).ok()?
        },
    );
    same_tip(wallet, client)?;
    if started.elapsed() >= WINDOW {
        return Err(ClientError::unavailable("the change check expired"));
    }
    Ok(allowed)
}

fn check_graph(
    network: Network,
    ordered: &[&PendingTx],
    candidates: BTreeSet<OutPoint>,
    mut lookup: impl FnMut(&PendingTx) -> Option<TxInfo>,
) -> BTreeSet<OutPoint> {
    let live: BTreeSet<_> = ordered.iter().map(|p| p.txid).collect();
    let mut needed: BTreeSet<_> = candidates.iter().map(|p| p.txid).collect();
    let mut spent = BTreeSet::new();
    let mut conflicts = BTreeSet::new();
    for p in ordered.iter().rev() {
        for input in &p.tx.inputs {
            if !spent.insert(*input) {
                conflicts.insert(*input);
            }
            if needed.contains(&p.txid) && live.contains(&input.txid) {
                needed.insert(input.txid);
            }
        }
    }
    let mut verified: BTreeMap<Hash32, (&PendingTx, TxInfo)> = BTreeMap::new();
    for &p in ordered {
        if !needed.contains(&p.txid)
            || p.tx.inputs.iter().any(|input| {
                conflicts.contains(input)
                    || (live.contains(&input.txid)
                        && !verified.get(&input.txid).is_some_and(|(parent, info)| {
                            links(network, parent, info, input.index, Some(p.txid))
                        }))
            })
        {
            continue;
        }
        if let Some(info) = lookup(p).filter(|info| matches_parent(p, info)) {
            verified.insert(p.txid, (p, info));
        }
    }
    candidates
        .into_iter()
        .filter(|point| {
            !spent.contains(point)
                && verified
                    .get(&point.txid)
                    .is_some_and(|(parent, info)| links(network, parent, info, point.index, None))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TxInputInfo, TxOutputInfo};
    use qubiqoin_core::tx::{TX_VERSION, Transaction, Witness};
    use qubiqoin_wallet_core::state::PendingStatus;

    const NETWORK: Network = Network::Devnet;

    fn coin(txid: Hash32) -> OutPoint {
        OutPoint { txid, index: 0 }
    }

    fn payment(input: OutPoint, tag: u8) -> PendingTx {
        let tx = Transaction {
            version: TX_VERSION,
            inputs: vec![input],
            outputs: vec![TxOut::Pay {
                value: 80_000,
                commitment: [tag; 32],
            }],
            witnesses: vec![Witness {
                policy: vec![],
                branch: 0,
                preimage: None,
                auths: vec![],
            }],
        };
        PendingTx {
            txid: tx.txid(),
            tx,
            fee: 40_000,
            submitted_height: 8,
            status: PendingStatus::Broadcast,
            replaces: None,
        }
    }

    fn report(p: &PendingTx, spent_by: Option<Hash32>) -> TxInfo {
        let output = &p.tx.outputs[0];
        TxInfo {
            txid: p.txid,
            wtxid: p.tx.wtxid(),
            size: p.tx.size() as u64,
            fee: Some(p.fee),
            status: TxStatus::Mempool,
            height: None,
            block: None,
            confirmations: 0,
            inputs: vec![TxInputInfo {
                outpoint: p.tx.inputs[0],
                value: None,
                address: None,
                kind: None,
                reward: None,
                branch: 0,
                signers: 0,
            }],
            outputs: vec![TxOutputInfo {
                index: 0,
                kind: "pay".into(),
                value: output.value(),
                address: Some(Address::new(NETWORK, *output.commitment().unwrap()).encode()),
                spent_by,
                name: None,
                op: None,
                target: None,
                data: None,
            }],
        }
    }

    #[test]
    fn missing_or_inconsistent_ancestors_only_block_their_descendants() {
        let first = payment(coin([1; 32]), 11);
        let independent = payment(coin([2; 32]), 12);
        let child = payment(coin(first.txid), 13);
        let ordered = [&first, &independent, &child];
        let wanted = BTreeSet::from([coin(independent.txid), coin(child.txid)]);
        let check = |parent: Option<TxInfo>| {
            check_graph(NETWORK, &ordered, wanted.clone(), |p| {
                if p.txid == first.txid {
                    parent.clone()
                } else {
                    Some(report(p, None))
                }
            })
        };
        let good = report(&first, Some(child.txid));
        assert_eq!(check(Some(good.clone())), wanted);
        let partial = BTreeSet::from([coin(independent.txid)]);
        assert_eq!(check(None), partial);
        assert_eq!(check(Some(report(&first, None))), partial);
        assert_eq!(check(Some(report(&first, Some([8; 32])))), partial);
        for i in 0..11 {
            let mut bad = good.clone();
            match i {
                0 => bad.fee = None,
                1 => bad.txid[0] ^= 1,
                2 => bad.wtxid[0] ^= 1,
                3 => bad.status = TxStatus::Confirmed,
                4 => bad.inputs[0].outpoint.index += 1,
                5 => bad.outputs[0].value += 1,
                6 => bad.outputs[0].address = None,
                7 => bad.outputs[0].kind = "data".into(),
                8 => bad.outputs.clear(),
                9 => bad.size += 1,
                _ => bad.outputs[0].index += 1,
            }
            assert_eq!(check(Some(bad)), partial);
        }
    }

    #[test]
    fn rejects_unknown_remote_spender_and_conflicting_local_inputs() {
        let first = payment(coin([1; 32]), 3);
        let other = payment(coin([1; 32]), 4);
        let wanted = BTreeSet::from([coin(first.txid)]);
        assert!(
            check_graph(NETWORK, &[&first], wanted.clone(), |p| {
                Some(report(p, Some([99; 32])))
            })
            .is_empty()
        );
        assert!(
            check_graph(NETWORK, &[&first, &other], wanted, |_| {
                panic!("conflicting local graph must never query a relay")
            })
            .is_empty()
        );
    }
}
