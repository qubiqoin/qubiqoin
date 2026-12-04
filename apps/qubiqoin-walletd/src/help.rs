//! The text of `help` and `help <method>`.

use crate::error::{RPC_MISC_ERROR, RpcError, Rr};
use crate::json::Jv;

/// Every method: its synopsis and what it does.
pub const METHODS: &[(&str, &str, &str)] = &[
    (
        "backupwallet",
        "backupwallet \"destination\"",
        "Writes a copy of the encrypted wallet file to destination, which must not exist. The copy opens with the wallet's passphrase and holds the recovery phrase; with it and the chain the whole wallet can be rebuilt. Works while the wallet is locked.",
    ),
    (
        "combinepsqt",
        "combinepsqt [\"psqt\",...]",
        "Merges the signatures of several copies of the same partially signed transaction. Returns the combined PSQT (Base64).",
    ),
    (
        "decodepsqt",
        "decodepsqt \"psqt\"",
        "Shows what a partially signed transaction does: inputs, outputs, fee, locks and who has signed. Every complete signature pair is verified.",
    ),
    (
        "finalizepsqt",
        "finalizepsqt \"psqt\" ( extract broadcast )",
        "If every input is signed: validates the transaction with the consensus code and returns it as hex (extract, default true) or as a finalized PSQT. With broadcast true it is handed to the node and recorded, and txid is returned. Returns {psqt|hex|txid, complete}.",
    ),
    (
        "getaddressinfo",
        "getaddressinfo \"address\"",
        "Returns {address, scriptPubKey, ismine, iswatchonly, solvable, ischange, label, labels, hdkeypath}. A Q-ID name (name.q) is resolved first and returned as name.",
    ),
    (
        "getbalance",
        "getbalance ( \"*\" minconf )",
        "The spendable balance in QBQ. With minconf 0 (the default) it includes the change of the wallet's own unconfirmed transactions; with minconf n only outputs with at least n confirmations. Rewards count once they are mature.",
    ),
    (
        "getbalances",
        "getbalances",
        "Returns {mine: {trusted, untrusted_pending, immature, names}, lastprocessedblock}. untrusted_pending is always 0: the daemon learns of incoming transactions from blocks.",
    ),
    (
        "getnewaddress",
        "getnewaddress ( \"label\" )",
        "A fresh receiving address. Works while the wallet is locked, as long as the key pool lasts.",
    ),
    (
        "gettransaction",
        "gettransaction \"txid\"",
        "Returns {amount, fee, confirmations, blockhash, blockheight, blocktime, txid, time, timereceived, details, size, inputs, hex}. For a mining reward txid is the id of the payout outpoint and generated is true.",
    ),
    (
        "getwalletinfo",
        "getwalletinfo",
        "Returns {walletname, txcount, keypoolsize, unlocked_until, paytxfee, scanning, lastprocessedblock, mode, nodes, ...}.",
    ),
    (
        "help",
        "help ( \"command\" )",
        "Lists the methods, or describes one.",
    ),
    (
        "keypoolrefill",
        "keypoolrefill ( newsize )",
        "Fills the key pool. Needs the wallet unlocked.",
    ),
    (
        "listsinceblock",
        "listsinceblock ( \"blockhash\" target_confirmations include_watchonly include_removed )",
        "Returns {transactions, removed, lastblock}: every wallet transaction in blocks after blockhash and the unconfirmed ones; after a reorganisation, removed lists the transactions of the abandoned branch. Pass lastblock as blockhash next time.",
    ),
    (
        "listtransactions",
        "listtransactions ( \"label\" count skip )",
        "The most recent count wallet transactions, oldest first, one entry per output. Categories: send, receive, generate, immature.",
    ),
    (
        "listunspent",
        "listunspent ( minconf maxconf [\"address\",...] )",
        "The wallet's coins: [{txid, vout, address, label, scriptPubKey, amount, confirmations, spendable, solvable, safe}].",
    ),
    (
        "lockunspent",
        "lockunspent true",
        "Frees the coins kept by walletcreatefundedpsqt with lockUnspents.",
    ),
    (
        "name_list",
        "name_list",
        "The Q-ID names the wallet owns: [{name, address, target, amount, txid, vout, registered, expiry, state}].",
    ),
    (
        "name_pending",
        "name_pending",
        "The progress of every name_register: [{name, stage, commit_txid, commit_height, register_from_height, blocks_left, register_txid, waiting, error}].",
    ),
    (
        "name_register",
        "name_register \"name\" ( \"target\" )",
        "Registers a Q-ID name: broadcasts the pre-commitment now and the registration by itself once the pre-commitment is old enough. Returns the progress; name_pending shows it later. The wallet must be unlocked at both moments.",
    ),
    (
        "name_renew",
        "name_renew \"name\"",
        "Extends a name of the wallet by one period. Returns the txid.",
    ),
    (
        "name_transfer",
        "name_transfer \"name\" \"address\"",
        "Hands a name of the wallet to the owner of address. Returns the txid.",
    ),
    (
        "name_update",
        "name_update \"name\" \"target\"",
        "Changes the address a name of the wallet resolves to. Returns the txid.",
    ),
    (
        "sendmany",
        "sendmany \"\" {\"address\":amount,...} ( minconf \"comment\" [\"address\",...] )",
        "One transaction to several addresses. The fifth parameter lists the addresses the fee is taken from. Returns the txid.",
    ),
    (
        "sendtoaddress",
        "sendtoaddress \"address\" amount ( \"comment\" \"comment_to\" subtractfeefromamount )",
        "Sends amount QBQ to an address or a Q-ID name. Returns the txid once a node has taken the fully signed and verified transaction; if the destination was a name, returns {txid, name, address}. Signing takes about two seconds per input.",
    ),
    (
        "settxfee",
        "settxfee amount",
        "Sets the fee rate in QBQ per 1000 bytes until the daemon stops; 0 goes back to the node's estimate.",
    ),
    ("stop", "stop", "Stops the daemon in order."),
    (
        "walletcreatefundedpsqt",
        "walletcreatefundedpsqt [{\"txid\":\"hex\",\"vout\":n},...] [{\"address\":amount},...] ( locktime options )",
        "Builds an unsigned transaction from the wallet's coins. options: feeRate (QBQ per 1000 bytes), changeAddress, lockUnspents. Returns {psqt, fee, changepos}.",
    ),
    (
        "walletlock",
        "walletlock",
        "Forgets the keys: the daemon holds no key material until the next walletpassphrase.",
    ),
    (
        "walletpassphrase",
        "walletpassphrase \"passphrase\" timeout",
        "Opens the encrypted wallet file with its passphrase and keeps the keys in memory for timeout seconds.",
    ),
    (
        "walletprocesspsqt",
        "walletprocesspsqt \"psqt\" ( sign \"sighashtype\" )",
        "Signs every input of the PSQT the wallet holds a needed key for. Returns {psqt, complete}.",
    ),
];

pub fn help(command: Option<&str>) -> Rr<Jv> {
    match command {
        None => Ok(METHODS
            .iter()
            .map(|(_, synopsis, _)| *synopsis)
            .collect::<Vec<_>>()
            .join("\n")
            .into()),
        Some(name) => METHODS
            .iter()
            .find(|(n, _, _)| *n == name)
            .map(|(_, synopsis, text)| Jv::from(format!("{synopsis}\n\n{text}")))
            .ok_or_else(|| RpcError::new(RPC_MISC_ERROR, format!("help: unknown command: {name}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_method_of_the_specification_is_described() {
        for m in [
            "getnewaddress",
            "getaddressinfo",
            "getbalance",
            "getbalances",
            "listunspent",
            "listtransactions",
            "listsinceblock",
            "gettransaction",
            "sendtoaddress",
            "sendmany",
            "settxfee",
            "walletpassphrase",
            "walletlock",
            "backupwallet",
            "getwalletinfo",
            "walletcreatefundedpsqt",
            "walletprocesspsqt",
            "finalizepsqt",
            "combinepsqt",
            "decodepsqt",
            "name_register",
            "name_update",
            "name_transfer",
            "name_renew",
            "name_list",
            "help",
        ] {
            assert!(help(Some(m)).is_ok(), "{m}");
        }
        assert!(help(Some("nosuch")).is_err());
        let all = help(None).unwrap().to_json_string();
        assert!(all.contains("sendtoaddress") && all.contains("listsinceblock"));
        // The list is sorted, as Bitcoin Core's is.
        let names: Vec<&str> = METHODS.iter().map(|(n, _, _)| *n).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
    }
}
