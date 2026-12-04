# Glossary

The words these pages use with a fixed meaning. Numbers are the mainnet values of the draft consensus specification.

## Coin and units

| Term | Meaning |
|---|---|
| QBQ | The coin of the QUBIQOIN Network. |
| qubit | The smallest unit: 1 QBQ is {{spec:qubit_per_qbq}} qubit. Consensus counts only in qubit, as integers. |
| Subsidy | New coins a block adds to the reward pool: 5 QBQ at first, halving every {{spec:halving_interval}} blocks. |
| Nominal cap | 21,000,000 QBQ. The schedule issues {{spec:total_issuance_qbq}} QBQ in total. |

## Network

| Term | Meaning |
|---|---|
| DNA | What QUBIQOIN Network calls a node: the software that keeps the chain, checks the rules and relays blocks. |
| Full DNA | A DNA that verifies every block and every signature itself. |
| Light DNA | A DNA that verifies headers and proofs and asks others for the rest. |
| Archive, Pruned | Storage modes of a Full DNA: every block kept, or only recent ones. |
| DNA Map | The public picture of observed DNA: kind, state and a rounded location, never an address. |
| Mainnet, testnet, devnet | The three networks. Addresses start with `qbq1`, `tqbq1` and `dqbq1`. |

## Spending

| Term | Meaning |
|---|---|
| UTXO | An unspent transaction output: coins locked to a policy. |
| Policy | The conditions for spending an output, in QScript v1: up to {{spec:branches_per_policy}} branches. |
| Branch | One way to spend: a threshold of key bundles, with optional time and hash locks. |
| Commitment | The 32-byte hash of a policy. An address is its Bech32m form. |
| Key bundle | One participant's two public keys together: ML-DSA-87 and SLH-DSA-SHAKE-256s, {{spec:key_bundle_bytes}} bytes. |
| key_id | The hash of a key bundle. Policies name participants by it. |
| PQ-DUAL-v1 | The authorization rule: both signatures of a participant must verify. |
| Authorization | One participant's pair of signatures with its key bundle: {{spec:auth_bytes}} bytes. |
| Witness | The part of a transaction that proves the right to spend: the policy, the branch, the authorizations. |
| Sighash | The hash of the transaction parts a signature commits to. |
| PSQT | A partially signed QUBIQOIN transaction, passed between signers. |
| Descriptor | A contract's policy in a form a person can copy and back up. |

## Mining

| Term | Meaning |
|---|---|
| KryptoHash | The memory-hard proof of work, for CPUs and GPUs. |
| Epoch | {{spec:epoch_length}} blocks. The mining dataset changes with each epoch. |
| Share | A header that meets a target {{spec:share_ratio}} times easier than a block's. |
| Reward pool | Subsidy and fees held by consensus until shares are credited. |
| Credit | An account's unpaid claim on the pool. Not a coin yet. |
| Eligibility | {{spec:payout_interval.mainnet}} blocks after an account's first credit it may be paid. |
| Maturity | A reward output can be spent {{spec:maturity.mainnet}} blocks after the block that paid it. |

## Names

| Term | Meaning |
|---|---|
| Q-ID | A name such as `alex.q` that resolves to an address. A record in consensus. |
| Commit and reveal | The two steps of registering a name, so that nobody can take it mid-way. |
| Grace period | {{spec:qid_grace}} blocks after expiry in which only the owner can renew. |

## Project

| Term | Meaning |
|---|---|
| Reference software | The DNA, wallet and miner this project publishes. |
| Release manifest | The signed list of files of a release, with their checksums. |
| Draft | A specification that can still change. Frozen only when the genesis block is built. |
| Internally reviewed | Checked by the project itself. Not an independent audit. |
