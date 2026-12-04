# Evidence: wallet programs against a real node, end to end

Date: 2026-12-04 (17:05 to 17:09 local time).

What ran: the tests of `crates/qubiqoin-client` (the HTTP node client and
the verifying chain source), `apps/qubiqoin-wallet-cli` (the command-line
wallet) and `apps/qubiqoin-walletd` (the wallet daemon). The integration
tests start real `qubiqoind` nodes and real `qubiqoin-miner` processes on
the development network (loopback, `--no-seeds --allow-private-peers`,
ports 42600 to 42672) and drive the real binaries. Test wallets use fixed
test seeds and test passwords; no phrase and no password is printed, and
both the CLI and the daemon tests check their own output and logs for them.

Result: **every test passed.** 260 named checks inside the CLI and daemon
tests, 0 failed.

## Commands

```
cargo build --release -p qubiqoind -p qubiqoin-miner
$env:QUBIQOIN_WRITE_WALLETD_EXAMPLES = "1"     # also regenerates docs/integration/walletd-rpc-examples.md
cargo test --release -p qubiqoin-client -p qubiqoin-walletd -p qubiqoin-wallet-cli -- --nocapture
cargo fmt -p qubiqoin-client -p qubiqoin-walletd -p qubiqoin-wallet-cli -- --check
cargo clippy --release -p qubiqoin-client -p qubiqoin-walletd -p qubiqoin-wallet-cli --all-targets -- -D warnings
```

The whole `cargo test` command took 237 seconds including 50 seconds of
compilation. `cargo fmt --check` and `cargo clippy -D warnings` reported
nothing.

Environment: Windows 10.0.26300, 13th Gen Intel Core i9-13900K (24 cores),
rustc 1.98.0, release build. `qubiqoind.exe` and `qubiqoin-miner.exe` were
built at 16:31 to 16:33 the same day, after the change of `SHARE_WINDOW` to
4, from a working tree in which `apps/qubiqoind`, `crates/qubiqoin-p2p` and
`crates/qubiqoin-store` carried another engineer's uncommitted changes (base
commit `d63c342`). No genesis hash is written into any test.

## Summary lines, as cargo printed them

| Test binary | Line |
|---|---|
| `qubiqoin-client`, unit tests | `test result: ok. 16 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.04s` |
| `qubiqoin-client`, `tests/node.rs` | `test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 18.67s` |
| `qubiqoin-client`, doc tests | `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s` |
| `qubiqoin-wallet-cli`, unit tests | `test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s` |
| `qubiqoin-wallet-cli`, `tests/cli.rs` | `test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 115.45s` |
| `qubiqoin-walletd`, unit tests (library) | `test result: ok. 15 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.11s` |
| `qubiqoin-walletd`, unit tests (binary) | `test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s` |
| `qubiqoin-walletd`, `tests/daemon.rs` | `test result: ok. 18 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 43.64s` |
| `qubiqoin-walletd`, doc tests | `test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s` |

Each integration test binary builds its chains once and shares them between
its tests: one chain for the client, three short chains in parallel for the
CLI (71 s / 11 blocks, 115 s / 23 blocks, 60 s / 14 blocks) and three for
the daemon (31 s / 13 blocks, 41 s / 20 blocks, 44 s / 19 blocks).

## Timings measured in this run

One measurement each; the machine was mining on several cores for several
chains at the same time, so these are upper bounds for this machine rather
than a benchmark.

| What | Time |
|---|---:|
| Library: signing a payment with 1 input (`qubiqoin-client` test) | 3.34 s |
| Daemon: `sendtoaddress`, 1 input, request to response | 3.40 s, 3.44 s |
| Daemon: slowest `getbalance` answered while a send was being signed | 0.013 s |
| CLI: `send` with 1 input, the whole command (open the wallet, synchronise, sign, broadcast, save) | 4.28 s |
| CLI: `psqt sign`, one signature of a 2-of-3, the whole command | 7.66 s |

In a run of the CLI tests alone earlier the same day the last two were
2.92 s and 2.90 s; the difference is the load of the other test chains.
Sends with 2 and 5 inputs were measured by the exchange simulator: 3.23 s
and 3.45 s (`docs/evidence/exchange-simulation.md`).

## qubiqoin-client: `tests/node.rs`

Two nodes (one of them in archive mode), a miner pair, a test proxy that
alters one kind of answer of a node.

```
test two_nodes_agree_and_every_header_is_verified ... ok
test a_wallet_syncs_from_genesis_through_mined_blocks ... ok
test the_local_mode_gives_the_same_wallet ... ok
test typed_routes_answer_as_documented ... ok
test the_light_client_runs_over_the_http_source ... ok
test a_payment_is_signed_checked_broadcast_and_seen ... ok
test a_tampered_header_is_rejected_and_the_node_dropped ... ok
test a_tampered_filter_is_rejected_and_the_node_dropped ... ok
test a_tampered_block_is_rejected_and_the_node_dropped ... ok
test a_tampered_payout_list_is_rejected_and_the_node_dropped ... ok
test every_process_stops_cleanly ... ok
test a_wallet_error_names_the_rejection ... ok
```

Why each tampering node was dropped, as the source reported it:

```
Header: dropped because: invalid: the source's chain does not contain the client's trusted starting block
Filter: dropped because: invalid: filter of block 0 does not match the header's filter_hash
Block: dropped because: invalid: block 5: decode: unexpected end of input
Payouts: dropped because: invalid: payouts of block 5 do not match the header's payout_digest
```

In each of the four cases the wallet was also synchronised through the
tampering node together with an honest one, and ended with the same balance
and outputs as through the honest node alone.

## qubiqoin-wallet-cli: `tests/cli.rs`

Tests: `new_wallet_and_its_phrase`,
`mining_to_the_wallet_with_the_real_miner`, `node_modes_and_several_nodes`,
`send_to_a_second_wallet`, `bump_the_fee_of_an_unconfirmed_send`,
`utxos_backup_and_signed_messages`,
`restore_from_the_phrase_finds_everything`,
`name_commit_register_resolve_and_pay`,
`two_of_three_multisig_across_three_wallet_files`,
`psqt_of_the_wallets_own_coins`, `every_process_stops`,
`no_output_contains_a_phrase_or_the_password`.

The checks inside them (sorted; in the raw log they are interleaved because
the tests run in parallel):

```
[PASS] bump: a replacement that does not pay more is refused
[PASS] bump: after a block the replacement is confirmed and the original is not
[PASS] bump: bump-fee needs a fee rate
[PASS] bump: bump-fee sends a replacement with a higher fee
[PASS] bump: the node's mempool holds the replacement and not the original
[PASS] mining: rewards mined by the real miner arrive and mature
[PASS] mining: the history shows mined rewards
[PASS] multisig: a descriptor that was changed is refused (its checksum no longer fits)
[PASS] multisig: a PSQT with one of two signatures is not broadcast
[PASS] multisig: a threshold above the number of keys is refused
[PASS] multisig: after the broadcast the contract is empty and the destination has the coins less the fee
[PASS] multisig: each of two participants adds one signature; one of them offline
[PASS] multisig: every participant sees the contract's coins after a scan
[PASS] multisig: export returns the descriptor that was imported
[PASS] multisig: import finds the wallet's own key in the descriptor
[PASS] multisig: psqt combine merges the two signatures: complete
[PASS] multisig: psqt create builds an unsigned spend of the contract output
[PASS] multisig: psqt finalize validates the transaction with the consensus code
[PASS] multisig: psqt inspect shows one of two signatures and what the wallet would do
[PASS] multisig: the same transaction cannot be sent twice
[PASS] multisig: the wallet does not pay into a contract whose descriptor is not backed up
[PASS] multisig: three key ids make one descriptor and one address, whatever their order
[PASS] multisig: without a terminal signing needs --yes
[PASS] names: a name nobody registered resolves to nothing
[PASS] names: a payment to a name that is not registered is refused
[PASS] names: a payment to the name shows the address it resolved to
[PASS] names: a renewal moves the expiry one period (60 blocks on devnet) further
[PASS] names: after a transfer the other wallet owns the name
[PASS] names: after an update the name resolves to the new address
[PASS] names: an invalid name is refused
[PASS] names: an offer above the agreed price is refused
[PASS] names: an offer is a PSQT with the owner's signature
[PASS] names: another wallet resolves the name to the owner's address
[PASS] names: as a light client the name is verified through the committed filters
[PASS] names: registering before the pre-commitment is old enough is refused
[PASS] names: registering without a pre-commitment is refused
[PASS] names: the open pre-commitment is listed with the height the registration can start
[PASS] names: the owner of the name received the payment
[PASS] names: the registration pays the name fee of 1 QBQ
[PASS] names: the sale moved the name to the buyer and the price to the seller, in one transaction
[PASS] names: the wallet owns the name and it is active
[PASS] new: a command for a wallet file that does not exist says so
[PASS] new: a wrong password is refused
[PASS] new: an existing wallet file is never overwritten
[PASS] new: mainnet is refused: it has no genesis block yet
[PASS] new: the phrase file holds 24 numbered words and only its owner can read it
[PASS] new: without a terminal and without --phrase-out nothing is created
[PASS] new: without a terminal and without the password variable a command stops
[PASS] new: without a terminal and without the password variable nothing is created
[PASS] node: a node that does not answer is an error, not an empty wallet
[PASS] node: --light verifies the same node as a light client does
[PASS] node: one node on this computer is the local full node mode
[PASS] node: two nodes: light-client verification, and both agree on the tip
[PASS] processes: every process stopped with exit code 0 and no port is left open
[PASS] psqt: a file that is not a PSQT is refused
[PASS] psqt: a payment made as a PSQT arrives
[PASS] psqt: psqt create needs --amount or --spend
[PASS] restore: a phrase that is not one is refused without repeating it
[PASS] restore: a wallet restored from the phrase finds its name and its balance on the node
[PASS] restore: restore makes a wallet with the same identity
[PASS] restore: the restored wallet finds the same balance and the same outputs on the node
[PASS] send: a fee above --max-fee is refused
[PASS] send: an amount with a comma is refused
[PASS] send: an amount with an exponent is refused
[PASS] send: an amount with more than the supply is refused
[PASS] send: an amount with nine fractional digits is refused
[PASS] send: an amount with zero is refused
[PASS] send: an invalid address is refused
[PASS] send: more than the wallet has is refused
[PASS] send: send shows the complete address, the fee and the txid
[PASS] send: send-many pays every address in one transaction
[PASS] send: send-many refuses a payment that is not address=amount
[PASS] send: the payment is in the history as unconfirmed
[PASS] send: the second wallet sees exactly the payment
[PASS] send: the sender paid the amount and the fee of the replacement (and earned rewards meanwhile)
[PASS] send: without a terminal a payment needs --yes
[PASS] wallet: a backup never overwrites a file
[PASS] wallet: a backup opens with the wallet's password and holds the same wallet
[PASS] wallet: a signed message does not verify for another domain or another nonce
[PASS] wallet: a signed message verifies for its domain and nonce, without a wallet
[PASS] wallet: utxos lists outputs with outpoint, amount, address and whether they can be spent
```

## qubiqoin-walletd: `tests/daemon.rs`

Tests: `authentication_and_the_http_surface`,
`the_wallet_is_locked_from_the_start`, `addresses`,
`deposits_appear_in_the_lists`, `balances_and_coins`,
`amounts_are_exact_decimals`, `fees`, `sending`,
`locking_and_the_key_pool`, `partially_signed_transactions`,
`hot_and_cold_with_a_two_of_three_multisignature`,
`mining_rewards_appear_as_immature_then_generate`,
`backup_restart_and_restore`,
`credentials_from_the_configuration_file_and_the_bind_address`,
`qid_names`, `help_describes_every_method`, `every_process_stops`, and
`docjson::numbers_keep_their_digits` (the example writer keeps every digit
of a number).

The checks inside them (sorted):

```
[PASS] addresses: a label that is not a string: -3
[PASS] addresses: a missing address: -3
[PASS] addresses: an address of another network: -5
[PASS] addresses: an invalid address: -5
[PASS] addresses: getaddressinfo of a foreign address
[PASS] addresses: getaddressinfo of an own address
[PASS] addresses: getnewaddress gives distinct devnet addresses
[PASS] amounts: an amount of 1.00000001 arrives exactly
[PASS] amounts: an amount of zero: -3
[PASS] amounts: an empty balance is written 0.00000000
[PASS] amounts: one qubit is read exactly (and is then dust for the network): -8
[PASS] amounts: sendtoaddress refuses a boolean: -3
[PASS] amounts: sendtoaddress refuses a negative amount: -3
[PASS] amounts: sendtoaddress refuses an empty string: -3
[PASS] amounts: sendtoaddress refuses an exponent (1e-8): -3
[PASS] amounts: sendtoaddress refuses an exponent as a string: -3
[PASS] amounts: sendtoaddress refuses more than the supply: -3
[PASS] amounts: sendtoaddress refuses nine fractional digits: -3
[PASS] amounts: ten fractional digits as a number: -3
[PASS] auth: a batch is answered in order
[PASS] auth: a bind address that is not this computer is refused without the explicit flag
[PASS] auth: a body above the limit is refused (413, or the connection is closed)
[PASS] auth: a body that is not JSON: 400, code -32700
[PASS] auth: a Host that is not this computer: 403
[PASS] auth: a missing wallet file is an error at start
[PASS] auth: a request with an Origin header: 403
[PASS] auth: a user and password are not accepted in cookie mode
[PASS] auth: an unknown method: 404, code -32601
[PASS] auth: GET is not a way in
[PASS] auth: named parameters: code -32602
[PASS] auth: no CORS header in an answer
[PASS] auth: no credentials: 401 with WWW-Authenticate, after a pause
[PASS] auth: rpcuser and rpcpassword from walletd.conf: accepted, wrong ones refused, no cookie file
[PASS] auth: the cookie file is readable by its owner only
[PASS] auth: the cookie is accepted, without a pause
[PASS] auth: the daemon with a configuration file stops in order, and its log holds no password
[PASS] auth: wrong cookie: 401 with an empty body
[PASS] backup: a daemon started from the backup alone finds the same balance and history
[PASS] backup: after a restart the daemon is locked and knows its history without a passphrase
[PASS] backup: an empty destination: -8
[PASS] backup: backupwallet never overwrites: -4
[PASS] backup: backupwallet writes a file that opens with the wallet's passphrase
[PASS] backup: the daemon stops in order: exit 0, cookie removed, port closed
[PASS] backup: the data directory holds the documented files
[PASS] backup: the restarted daemon stops in order
[PASS] backup: the stop method stops the daemon
[PASS] balances: a dummy that is not *: -32
[PASS] balances: a negative minconf: -3
[PASS] balances: addresses that are not an array: -3
[PASS] balances: getbalance * 1
[PASS] balances: getbalance is the sum of the deposits, exactly
[PASS] balances: getbalance with a minconf nothing has: 0
[PASS] balances: getbalances: trusted, untrusted_pending, immature
[PASS] balances: listunspent for one address
[PASS] balances: listunspent with a duplicated address: -8
[PASS] balances: listunspent with a minconf nothing has
[PASS] balances: listunspent with an invalid address: -5
[PASS] balances: listunspent: three coins with every documented field
[PASS] cold: an unconfirmed payment funded by others is not in the balance
[PASS] cold: finalizepsqt with broadcast sends the fully signed cold spend
[PASS] cold: the daemon combines and decodes the key holders' PSQT: two of three signatures, complete
[PASS] cold: the daemon holds no key of the cold policy: it adds no signature
[PASS] cold: the daemon pays a multisignature address like any other, and the key holders see the coins
[PASS] cold: the refill arrives in the hot wallet as an ordinary deposit
[PASS] deposits: a block hash of the wrong length: -8
[PASS] deposits: a count that is not a number: -3
[PASS] deposits: a txid of the wrong length: -8
[PASS] deposits: an unknown block: -5
[PASS] deposits: an unknown transaction: -5
[PASS] deposits: gettransaction of a deposit
[PASS] deposits: lastblock is the tip for one confirmation, and removed is empty
[PASS] deposits: listsinceblock <lastblock> lists only what came after
[PASS] deposits: listsinceblock lists a deposit with every documented field
[PASS] deposits: listtransactions by label
[PASS] deposits: listtransactions count and skip
[PASS] deposits: listtransactions: three receive entries, oldest first
[PASS] deposits: nothing after the tip
[PASS] deposits: one transaction to two addresses is two entries with their own vout
[PASS] deposits: target_confirmations 0: -8
[PASS] deposits: target_confirmations 3: lastblock is two below the tip
[PASS] fees: a rate above the maximum fee: -8
[PASS] fees: a rate below the relay minimum: -8
[PASS] fees: a rate that is not an amount: -3
[PASS] fees: paytxfee shows the rate
[PASS] fees: settxfee 0 goes back to the estimate
[PASS] fees: settxfee returns true
[PASS] help: help for an unknown command: -1
[PASS] help: help lists the methods and describes one
[PASS] help: too many parameters: -8
[PASS] locked: a malformed PSQT: -22
[PASS] locked: a missing timeout: -3
[PASS] locked: a negative timeout: -8
[PASS] locked: a wrong passphrase: -14
[PASS] locked: an empty passphrase: -8
[PASS] locked: getnewaddress without a key list: -12
[PASS] locked: getwalletinfo after the unlock: fields and values
[PASS] locked: getwalletinfo before the first unlock
[PASS] locked: sendtoaddress while locked: -13, HTTP 500
[PASS] locked: the right passphrase unlocks
[PASS] locking: a locked wallet refuses keypoolrefill: -13
[PASS] locking: a locked wallet refuses name_register: -13
[PASS] locking: a locked wallet refuses sendmany: -13
[PASS] locking: a locked wallet refuses to send: -13
[PASS] locking: a locked wallet still answers getbalance
[PASS] locking: a locked wallet still hands out addresses
[PASS] locking: an unlock fills the key pool again
[PASS] locking: keypoolrefill 12 makes the pool twelve addresses large
[PASS] locking: the daemon's log does not contain the passphrase
[PASS] locking: the wallet locks itself when the time is over: -13
[PASS] locking: unlock again
[PASS] locking: unlock for one second
[PASS] locking: unlocked_until is 0 after walletlock
[PASS] locking: walletlock returns null
[PASS] locking: while locked the key pool runs out after keypoolsize addresses: -12
[PASS] mining: a matured reward is a coin in listunspent, marked generated
[PASS] mining: a reward first appears as immature, with the payout outpoint as its id
[PASS] mining: after the maturity the reward is generate and spendable
[PASS] mining: an immature reward is in immature, not in trusted
[PASS] mining: gettransaction of a reward: generated, no hex
[PASS] mining: listsinceblock lists the reward too
[PASS] names: a payment to a name returns the address it resolved to
[PASS] names: a payment to the name now goes to the new owner's address
[PASS] names: a second name_register of the same name reports the first
[PASS] names: after name_renew the expiry is one period later
[PASS] names: after name_transfer the name belongs to the other wallet
[PASS] names: after name_update the name resolves to the new address
[PASS] names: an invalid name: -8
[PASS] names: getaddressinfo resolves a name and says so
[PASS] names: name_list of a wallet without names is empty
[PASS] names: name_list shows the name with every documented field
[PASS] names: name_register broadcasts the pre-commitment and reports progress
[PASS] names: name_renew returns a txid
[PASS] names: name_transfer returns a txid
[PASS] names: name_transfer to an invalid address: -5
[PASS] names: name_update returns a txid
[PASS] names: registering a name that is registered: -8
[PASS] names: renewing a name that was given away: -8
[PASS] names: the node has the name as active, owned by the wallet
[PASS] names: the payment to the name went to that address (here: back to the wallet)
[PASS] names: the registration follows by itself when the pre-commitment has matured
[PASS] names: updating a name the wallet does not own: -8
[PASS] processes: every process stopped with exit code 0 and no port is left open
[PASS] psqt: a lock time: -8
[PASS] psqt: a signature hash type other than ALL: -8
[PASS] psqt: an input that is not a coin of the wallet: -8
[PASS] psqt: an option the daemon does not know: -8
[PASS] psqt: combinepsqt keeps the signatures
[PASS] psqt: combinepsqt of nothing: -8
[PASS] psqt: combinepsqt of something that is not an array: -3
[PASS] psqt: decodepsqt of an unsigned transaction
[PASS] psqt: decodepsqt of garbage: -22
[PASS] psqt: finalizepsqt of an unsigned transaction: complete false
[PASS] psqt: finalizepsqt with broadcast: sent and recorded
[PASS] psqt: finalizepsqt without extract: a finalized PSQT
[PASS] psqt: finalizepsqt: the transaction as hex, complete true
[PASS] psqt: lockUnspents keeps the coins until lockunspent true frees them
[PASS] psqt: no output: -8
[PASS] psqt: walletcreatefundedpsqt: psqt, fee, changepos
[PASS] psqt: walletprocesspsqt signs: complete true
[PASS] psqt: walletprocesspsqt with sign false changes nothing
[PASS] sending: a balance query is answered while a send is being signed
[PASS] sending: a failed send leaves no coin reserved
[PASS] sending: a name that is not registered: -5
[PASS] sending: an address of another network: -5
[PASS] sending: an invalid address: -5
[PASS] sending: gettransaction of an unconfirmed send
[PASS] sending: listtransactions shows four send entries (change is not listed)
[PASS] sending: more than the wallet has, as a string: -6
[PASS] sending: sendmany pays two addresses in one transaction
[PASS] sending: sendmany with a dummy that is not empty: -8
[PASS] sending: sendmany with a duplicated address: -8
[PASS] sending: sendmany with amounts that are not an object: -3
[PASS] sending: sendmany without a destination: -8
[PASS] sending: sendtoaddress returns a transaction id
[PASS] sending: subtractfeefrom with an address that is not paid: -8
[PASS] sending: subtractfeefromamount: amount and fee together are what was asked
[PASS] sending: the balance fell by the amount and the fee at once
[PASS] sending: the three sends are confirmed
[PASS] sending: the unconfirmed change is listed with minconf 0
```

## A defect found by these tests on the day

The first run of the new hot-and-cold test failed one check: after the
daemon had broadcast a cold-storage refill with `finalizepsqt`, `getbalance`
already included the unconfirmed incoming amount, although the transaction
was funded by keys that are not the daemon's. The daemon now counts the
outputs of an unconfirmed transaction only when every input is a coin of
its own wallet; the test gained the check "an unconfirmed payment funded by
others is not in the balance". The test was not changed to make it pass.

## What was not tested

- Testnet and mainnet; the standard proof-of-work parameters; chains longer
  than a few dozen blocks (74 in the simulator).
- Nodes on other machines, HTTPS, slow or lossy connections, a node that
  answers slowly on purpose (only timeouts and size limits in unit tests).
- A tampering node that is cleverer than altering one answer (for example
  one that withholds a block or serves a valid but lighter chain for long).
- The daemon in `light` mode against a tampering node (the dropping is
  tested in the client crate; the daemon's tests use its own node).
- Reorganizations in these three test binaries: they are in the exchange
  simulator. None deeper than 3 blocks was run anywhere, and none beyond
  the wallet's 288-block window.
- The daemon serving on a public address (`--i-understand-the-risk-bind`);
  only the refusal without the flag.
- Unix: the owner-only file mode (0600) path. On Windows the access list is
  set with `icacls` and checked by the tests.
- Publishing or accepting Q-ID market listings through a node
  (`name offer` and `name accept` work on files; the node's market routes
  are not used by the CLI).
- Entering the password and the phrase on a real terminal: the tests give
  the password in the environment and the phrase in a private file.
- Transactions with more than 5 inputs; a full mempool; fee estimation
  under load.
