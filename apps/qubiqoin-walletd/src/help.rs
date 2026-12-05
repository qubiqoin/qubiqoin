//! The text of `help` and `help <method>`.

use crate::error::{RPC_MISC_ERROR, RpcError, Rr};
use crate::json::Jv;

/// Every method: its synopsis and what it does.
pub const METHODS: &[(&str, &str, &str)] = &[
    (
        "abandontransaction",
        "abandontransaction \"txid\"",
        "Forgets an unconfirmed transaction of the wallet and frees its coins. Only when every node the daemon uses answers that it does not know the transaction: one that a node has in its pool or in a block is refused (-5), and so is one whose nodes cannot all be asked (-1). A transaction that was given to the network earlier can still be confirmed through other nodes; a later send with the same request id spends one of its coins, so that the two cannot both be confirmed. Abandon a withdrawal only together with its request id.",
    ),
    (
        "backupwallet",
        "backupwallet \"destination\"",
        "Writes a copy of the encrypted wallet file to destination, a new file: the call fails (-4) if anything is there, and no other file is created, changed or removed. With backupdir configured, destination is a file name inside that directory (a path is refused, -8). The copy opens with the wallet's passphrase and holds the recovery phrase and every address made so far; with it and the chain the whole wallet can be rebuilt. Works while the wallet is locked.",
    ),
    (
        "bumpfee",
        "bumpfee \"txid\" ( {\"fee_rate\":rate} )",
        "Replaces an unconfirmed transaction of the wallet by one with the same inputs and payments and a higher fee (taken from its change). fee_rate is in QBQ per 1000 bytes; without it, the rate the daemon would pay now and at least the old rate plus the relay minimum; never above maxfeerate. Returns {txid, origfee, fee, errors}. Needs the wallet unlocked.",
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
        "getrequest",
        "getrequest \"request_id\"",
        "Where the payment of a request id stands, without starting anything: {request_id, state, txid, txids, broadcast, confirmations, error, created}. state is in_progress (reserved and being signed or sent; txid is the transaction being made), sent (txid is in a block, or a node has it), unknown (txid was recorded and no node is known to have it: the daemon keeps handing it to the nodes, or it was refused or abandoned; never pay again under a new id) or failed (it ended before its transaction was recorded, so no node was handed one; error is the error a send with the id answers, for good). An id no send was started with, or one that was forgotten, is -5.",
    ),
    (
        "gettransaction",
        "gettransaction \"txid\"",
        "Returns {amount, fee, confirmations, broadcast, blockhash, blockheight, blocktime, txid, time, timereceived, details, size, inputs, hex}. broadcast is there while a transaction of the wallet is unconfirmed: accepted (a node has it), unknown (no node has said so; the daemon keeps handing it to the nodes; broadcast_detail says what happened) or rejected (a node refused it when it was handed over again; abandon or replace it). For a mining reward txid is the id of the payout outpoint and generated is true.",
    ),
    (
        "getwalletinfo",
        "getwalletinfo",
        "Returns {walletname, txcount, keypoolsize, unlocked_until, paytxfee, scanning, lastprocessedblock, mode, nodes, lookahead, addresses: {handed_out, paid_up_to, longest_unpaid_run}, first_scan: {active, waiting_for_keys}, unbroadcast, maxfeerate, warnings, ...}. longest_unpaid_run is the longest run of addresses in a row that were handed out and never paid: a restore from the recovery phrase finds everything only with a lookahead above it.",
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
        "Registers a Q-ID name: broadcasts the pre-commitment now and the registration by itself once the pre-commitment is old enough. target is the address the name will resolve to (the wallet's own owner address by default). The pre-commitment binds it: the registration that follows can only be made for this target, and it can be changed with name_update once the name is registered. Returns the progress; name_pending shows it later (a pre-commitment made by an earlier version, under the rule that did not bind the target, is reported as failed: register again). The wallet must be unlocked at both moments.",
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
        "rescanblockchain",
        "rescanblockchain ( start_height )",
        "Scans the chain again from start_height (the wallet's birthday by default), as the first scan after a restore does: until a whole scan ends with a full lookahead of unpaid addresses. Use it after raising lookahead, or after putting back an old copy of the data directory. Returns {start_height, stop_height} at once; getwalletinfo shows the progress, and the lists are incomplete until scanning is false. Nothing is reported as removed because of it.",
    ),
    (
        "sendmany",
        "sendmany \"\" {\"address\":amount,...} ( minconf \"comment\" [\"address\",...] \"request_id\" )",
        "One transaction to several addresses. The fifth parameter lists the addresses the fee is taken from; the sixth is a request id, as for sendtoaddress. Returns the txid, with the same meaning as for sendtoaddress.",
    ),
    (
        "sendtoaddress",
        "sendtoaddress \"address\" amount ( \"comment\" \"comment_to\" subtractfeefromamount \"request_id\" )",
        "Sends amount QBQ to an address or a Q-ID name. A txid as the answer means: the transaction is recorded on disk with its coins reserved, and the payment is made as far as the daemon can tell. Usually a node has it; if no node said what it did with it (gettransaction shows broadcast: unknown), the daemon keeps asking the nodes by its id and hands it to them again. Never send the payment again after a txid. An error means that nothing is recorded and no node holds a transaction: the coins are free. If the destination was a name, the answer is {txid, name, address}. request_id (1 to 64 printable characters, in the place of Bitcoin Core's replaceable, which is ignored) makes the send safe to repeat, also after your client timed out, from another connection at the same moment, or after the daemon stopped: the id is reserved on disk before anything is signed and is bound to one outcome. While it is being worked on, a send with it is answered -4 and starts nothing. Once its transaction is recorded, a send with it returns that transaction and builds nothing (if that one was refused by every node or abandoned, the new one spends one of its coins, so that the two can never both be confirmed). If it failed before its transaction was recorded (so no node was handed one), a send with it returns the same error for good: make the payment under a new id. The same id with other destinations or amounts is refused (-8). getrequest shows the outcome without starting anything. An id is remembered until its transaction has 10080 confirmations. Without a request id a repeated send is a second payment, as in Bitcoin Core (require-request-id makes the id mandatory). Signing takes about two seconds per input.",
    ),
    (
        "settxfee",
        "settxfee amount",
        "Sets the fee rate in QBQ per 1000 bytes until the daemon stops; 0 goes back to the nodes' estimate. The rate set is the rate paid, whatever a node claims its minimum is (a node that wants more refuses the transaction, -26). It must be between the relay minimum (0.00001000) and maxfeerate. Without it the daemon pays the nodes' estimate (the median of their answers) and fails a send (-4) rather than pay more than maxfeerate.",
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
            "abandontransaction",
            "bumpfee",
            "rescanblockchain",
            "getwalletinfo",
            "getrequest",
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
