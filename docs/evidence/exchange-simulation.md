# Evidence: exchange simulation against a real devnet

Date: 2026-12-04 (16:33 to 17:05 local time).

What ran: `tools/exchange-sim/exchange_sim.py`, an exchange backend in
miniature (Python standard library only), against two `qubiqoind` nodes,
the real miner (`qubiqoin-miner`, CPU backend), `qubiqoin-walletd` as the
exchange's hot wallet and `qubiqoin-wallet-cli` as the customer. Everything
on one machine, development network, loopback, `--no-seeds
--allow-private-peers`, ports 42680 to 42685. Wallets use test passwords;
no phrase and no password is printed, and the last check greps every log
for the wallet password.

Result: **51 checks passed, 0 failed, exit status 0, 1891 seconds.**

## Commands

```
cargo build --release -p qubiqoind -p qubiqoin-miner -p qubiqoin-walletd -p qubiqoin-wallet-cli
python tools/exchange-sim/exchange_sim.py
```

Defaults used: 5 users, 2 confirmations before a deposit is credited, 3 CPU
threads per miner process. The script exits with a non-zero status if any
check fails.

Environment: Windows 10.0.26300, 13th Gen Intel Core i9-13900K, rustc
1.98.0, Python 3.13.5, release build. `qubiqoind.exe` and
`qubiqoin-miner.exe` were built at 16:31 to 16:33 the same day, after the
change of `SHARE_WINDOW` to 4, from a working tree in which
`apps/qubiqoind`, `crates/qubiqoin-p2p` and `crates/qubiqoin-store` carried
another engineer's uncommitted changes (base commit `d63c342`).

## What the simulation does

1. Credentials and lock: a request without credentials and one with wrong
   credentials are refused, the cookie is accepted; a wallet that was never
   unlocked refuses to send; a wrong passphrase is refused.
2. Five users get deposit addresses from `getnewaddress`. The exchange
   keeps its own ledger and compares it with `getbalance` after every step.
3. The customer registers a Q-ID name (commit, register, update) with the
   command-line wallet. A withdrawal to the name before it is registered is
   refused.
4. Deposits: two single payments and one transaction with seven outputs
   (several outputs to the same user). The exchange polls
   `listsinceblock`, credits each `(txid, vout)` once, only at 2
   confirmations.
5. Withdrawals with 1, 2 and 5 inputs (`sendtoaddress`, `sendmany`,
   `sendtoaddress`), then a withdrawal to the Q-ID name.
6. A locked wallet refuses to send and still hands out addresses.
7. Reorganization with a double spend: the nodes are separated at height
   22. On node 1 two deposits are mined and credited (branch of 3 blocks).
   On node 2 a second device with the same customer wallet spends the coin
   of one of the two deposits back to the customer, and a branch with more
   work is mined (4 blocks). Node 1 is started again with node 2 as its
   peer and moves to the heavier branch. The exchange must see both
   deposits in `removed`, reverse both credits, credit again the one that
   is mined again, and leave the double-spent one reversed.
8. The chain is mined to the name's expiry (height 74); a withdrawal to the
   name in its grace period is refused.
9. Final comparison, three ways: the exchange's ledger, the daemon
   (`getbalance`, `getbalances`, `listunspent`), and a recomputation from
   the node's block data.

## Output

Complete and unedited (standard output of the run):

```
[PASS] two nodes answer on devnet
[PASS] a request without credentials is refused: HTTP 401
[PASS] a request with wrong credentials is refused: HTTP 401
[PASS] the cookie of the data directory is accepted: HTTP 200
[PASS] a wallet that was never unlocked refuses to send: -13: Error: Please enter the wallet passphrase with walletpassphrase first.
[PASS] a wrong passphrase is refused: -14: Error: The wallet passphrase entered was incorrect.
[PASS] after walletpassphrase the wallet is unlocked and has a key pool: keypoolsize 20
[PASS] 5 deposit addresses from getnewaddress
[PASS] ledger equals getbalance before any deposit: ledger 0.00000000, getbalance 0.00000000
[PASS] a withdrawal to a name that is not registered is refused: -5: Invalid address: the name simshop.q does not resolve: it is not registered
[PASS] ledger equals getbalance after two deposits in a block: ledger 1.50000000, getbalance 1.50000000
[PASS] both deposits are detected; each is credited only once it has the required confirmations: credited 0.00000000, waiting 1.50000000, confirmations [1, 1]
[PASS] ledger equals getbalance after every deposit has 2 confirmations: ledger 3.20000000, getbalance 3.20000000
[PASS] each deposit of the two single transactions is credited once: user1 1.00000000, user2 0.50000000
[PASS] one transaction with seven outputs is seven deposits: 9 deposits, user5 1.00000000
[PASS] polling again credits nothing twice: 3.20000000
[PASS] withdrawals used 1, 2 and 5 inputs: [1, 2, 5]
[PASS] ledger equals getbalance right after three withdrawals (unconfirmed): ledger 0.49702447, getbalance 0.49702447
[PASS] ledger equals getbalance after the withdrawals confirmed: ledger 0.49702447, getbalance 0.49702447
[PASS] the exchange sees its withdrawals confirm: [3, 3, 3]
[PASS] the customer received the three withdrawals
[PASS] a withdrawal to a name returns the address the name resolves to: {"txid": "43e704147c20dc183432bdbb9e3e3eda89493d29992988bf8146a53dd4b2ff19", "name": "simshop.q", "address": "dqbq1qwzmj89f3smyeseu8aypj2mslqe5x5s85j5zqzmmjm6utud8enthqvqqfgn"}
[PASS] the node shows that payment going to the name's target address
[PASS] ledger equals getbalance after the withdrawal to a name: ledger 0.29628047, getbalance 0.29628047
[PASS] a locked wallet refuses to send: -13: Error: Please enter the wallet passphrase with walletpassphrase first.
[PASS] a locked wallet still hands out addresses and answers getbalance
[PASS] ledger equals getbalance after the refused send (nothing left the wallet): ledger 0.29628047, getbalance 0.29628047
[PASS] ledger equals getbalance after two deposits on the first branch: ledger 1.59628047, getbalance 1.59628047
[PASS] both deposits are credited on the first branch: user2 +0.70000000, user4 +0.60000000
[PASS] the second node is still at the fork point: height 22
[PASS] the second device spends the coin of one deposit and not of the other: conflicts with 7745cf56b093
[PASS] the second branch carries more work than the first: 4 blocks against 3, work 11327638 against 9064830
[PASS] the first node moves to the longer branch: node1 26, node2 26
[PASS] listsinceblock with a block of the abandoned branch lists both deposits in removed: 2 removed, cursor was 14cdf2719abe
[PASS] the exchange reversed both credits: user2 0.00000000, user4 0.30000000
[PASS] ledger equals getbalance after the reorganization: ledger 0.29628047, getbalance 0.29628047
[PASS] the abandoned tip is not on the chain any more
[PASS] ledger equals getbalance after the surviving deposit was mined again: ledger 0.89628047, getbalance 0.89628047
[PASS] the deposit that was mined again is credited again, once: user4 0.90000000
[PASS] the double-spent deposit stays reversed: user2 0.00000000
[PASS] the node has the double spend in a block
[PASS] before its expiry the name is active: expiry 74
mining to height 74 so that the name expires ...
[PASS] after its expiry the name is in its grace period and resolves to nothing: {"address": null, "as_of_height": 74, "expiry": 74, "name": "simshop.q", "owner": "dqbq1q6rydlk9307mzk4mdwv8zvjkdhs8yhgfc6n9c75s3amnuxx3kdrtqdg7fsz", "registered": 14, "state": "grace", "verification": "validated by your own full node"}
[PASS] a withdrawal to a name in its grace period is refused: -5: Invalid address: the name simshop.q does not resolve: it has expired and is in its grace period
[PASS] ledger equals getbalance after the refused withdrawal to an expired name: ledger 0.89628047, getbalance 0.89628047
[PASS] the exchange ledger, getbalance, getbalances and listunspent agree: ledger 0.89628047, getbalance 0.89628047, trusted 0.89628047, coins 0.89628047
[PASS] a recomputation from the node's block data gives the same balance: 0.89628047 from 12 transactions in 74 blocks
[PASS] users' balances are the wallet's balance plus the network fees the exchange paid: users 0.90000000, wallet 0.89628047, fees 0.00371953
exchange events: credited c2cf37bb37f5 to user1; credited 4fd01bc14f2d to user2; credited 4765a0541503 to user3; credited 4765a0541503 to user4; credited 4765a0541503 to user5; credited 4765a0541503 to user5; credited 4765a0541503 to user5; credited 4765a0541503 to user5; credited 4765a0541503 to user5; credited 7745cf56b093 to user2; credited c4942922da24 to user4; reversed 7745cf56b093 for user2; reversed c4942922da24 for user4; credited c4942922da24 to user4
[PASS] every process stopped with exit status 0: {'miner': [0, 0], 'walletd': 0, 'node1': 0, 'node2': 0}
[PASS] no test port is left open
a send with 1 input(s) took 3.45 s (fee 0.00037244 QBQ)
a send with 2 input(s) took 3.23 s (fee 0.00074441 QBQ)
a send with 5 input(s) took 3.45 s (fee 0.00185868 QBQ)
[PASS] no log holds a wallet password

51 passed, 0 failed in 1891 s
```

## Results that matter

- **Reorganization: passed.** Node 1 moved from its 3-block branch (work
  9064830) to node 2's 4-block branch (work 11327638) after it was started
  again; both nodes at height 26. `listsinceblock` with the cursor of the
  abandoned branch listed both deposits in `removed`; both credits were
  reversed; the surviving deposit was credited again exactly once after it
  was mined again.
- **Double spend: passed.** The deposit whose coin was spent on the winning
  branch stayed reversed (user2 0.00000000), and the node has the
  conflicting transaction in a block.
- **Final comparison: passed.** Ledger, `getbalance`, `getbalances.trusted`
  and the sum of `listunspent` are 0.89628047 QBQ; the recomputation from
  12 transactions in 74 blocks of the node gives the same; users' balances
  (0.90000000) equal the wallet's balance plus the network fees the
  exchange paid (0.00371953).
- **Send latency**, from the request to the response of the JSON-RPC call,
  one measurement each, while the miner was using 3 cores:

  | Inputs | Time | Fee |
  |---:|---:|---:|
  | 1 | 3.45 s | 0.00037244 QBQ |
  | 2 | 3.23 s | 0.00074441 QBQ |
  | 5 | 3.45 s | 0.00185868 QBQ |

  The daemon signs the inputs of one transaction in parallel, which is why
  five inputs did not take five times as long on this 24-core machine.

## Where the time went

Everything up to and including the reorganization took about two and a half
minutes (the line "mining to height 74" was written at 16:36). The
remaining 29 minutes were mining about 45 blocks for the name to expire:
the difficulty adjustment targets 60 seconds per block and one miner
process ran on 3 threads.

## What was not tested

- More than two nodes, nodes on different machines, real network latency.
- A reorganization deeper than 3 blocks, or one that removes a withdrawal
  of the exchange or a mining reward of the exchange's wallet.
- Deposits arriving while the daemon is stopped for long, and a daemon
  restart in the middle of the scenario (a restart is covered by the
  daemon's own tests, not here).
- Concurrent withdrawals from several clients at once.
- Fee pressure: the mempool was never full, so every transaction paid the
  minimum relay rate.
- Testnet and mainnet parameters (maturity 20 or 100 blocks, name period in
  days): the development network's short periods were used.
- An attacker with more hash rate than the honest branch for longer than a
  few blocks; the confirmation count of 2 is a test setting, not advice
  (`docs/integration/exchanges.md` section 6).
