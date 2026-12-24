# QCoin (QBQ) on the QUBIQOIN network

**Technical whitepaper · Edition 1**

QCoin is digital cash on a public proof-of-work ledger. Its ticker is QBQ. One QBQ contains 100,000,000 qubits. Here a qubit is an integer unit of money. The name is a reference to quantum computing. A wallet runs on ordinary hardware.

Every signer must produce two signatures for each input they authorize. A full node checks both. The two schemes use different mathematical constructions and protect the same payment. This paper explains what those checks establish, the cost in transaction space and where users must still exercise judgment.

## 1. Following a payment

Imagine Alice has a single output worth 10 QBQ and wants to send Bob 5 QBQ. Her wallet chooses the output as an input, creates an output for Bob and sends change to a key Alice controls. If the fee in this example is 0.0004 QBQ, the accounts balance exactly.

| Entry | Qubits | QBQ |
| --- | ---: | ---: |
| Input owned by Alice | 1,000,000,000 | 10 |
| Output for Bob | 500,000,000 | 5 |
| Change for Alice | 499,960,000 | 4.9996 |
| Fee | 40,000 | 0.0004 |

The fee above illustrates conservation of value. The wallet calculates its actual quote from the signed size and the selected rate. Alice should review the destination, amount and fee on the device that will sign. The old output is consumed as a whole. Her change is a new output and can have a different confirmation status.

Nodes check the referenced outputs, spending conditions and amounts. A node may admit a valid payment to its local queue. Other nodes can have different queues. A block in the active chain gives Bob the first confirmation. A receipt, notification or screenshot by itself provides no such evidence.

## 2. Two signatures for each participant

An output commits to a spending policy. When spending the output, the wallet reveals the policy and satisfies a permitted branch. Each branch requires at least one signer. A threshold branch requires a specified number of distinct participants. Each participant supplies a pair of signatures.

Both signatures cover the same 32-byte authorization message with separate domain contexts. The message binds the payment to the network and the input being spent. The two verification steps are an AND condition. Consensus rejects an authorization if either check fails.

| Component | Role | Bytes per participant per input |
| --- | --- | ---: |
| ML-DSA-87 | Module-lattice signature | 4,627 |
| SLH-DSA-SHAKE-256s | Stateless hash-based signature | 29,792 |
| Public key bundle | Verification keys and suite identifier | 2,657 |
| Framing | Key index and signature hash flag | 2 |
| Total | One participant authorization | 37,078 |

The two signature standards are [NIST FIPS 204](https://csrc.nist.gov/pubs/fips/204/final) and [NIST FIPS 205](https://csrc.nist.gov/pubs/fips/205/final). Those standards describe the signature algorithms. The QUBIQOIN policy, wallet and software distribution process are separate engineering work.

The principal trade-off is space. A transaction with two inputs and one participant per input already needs 74,156 bytes for authorizations alone. Adding another recipient to a payment can cost less space than authorizing another input. This is why batching, coin selection and an accurate review of change matter even when the intended amount is small.

## 3. What post-quantum security means

The design aims to keep both signature checks in force even as computing capabilities change. A verifier applies exactly the same checks to transactions constructed by people, ordinary software and AI systems. A model's confidence, a chat message or a picture of a receipt carries no authority on the ledger.

This property has limits. Both private keys can depend on the same recovery phrase. Anyone with that phrase can restore the wallet and sign. A compromised device can show a false destination, and a convincing AI-generated message can persuade a person to authorize a real payment. Two valid signatures prove authorization by the required keys. They cannot prove a merchant's identity, honest intent or delivery.

Keep recovery words offline. Never give them to support. Check the address on a trusted device and verify receipts against the amount and output in the active chain. Public amounts and addresses can reveal relationships between payments. A Q-ID is a readable pointer to an address and has its own ownership and expiry rules.

## 4. Agreement and settlement

QUBIQOIN uses a transparent unspent transaction output ledger and KryptoHash proof of work. Full nodes independently validate candidate blocks and select the valid chain with the greatest cumulative work. A miner proposes an ordering. Every validating node independently checks the spending rules, proof of work and reward accounting.

The target spacing is 60 seconds. Actual intervals vary. A higher fee may affect the order in which a miner considers payments. It cannot schedule the next block. A quick notification means that an observer saw a transaction. A chain reorganization can still replace recent blocks. Recipients should choose a confirmation policy appropriate to the value and reversal risk.

A full node, called a DNA in the software, checks the chain locally. A light wallet reduces storage and bandwidth by asking peers for data. Peers can be late or omit information, and a public lookup can reveal which address interests the user. For consequential payments, check an independently synchronized full node.

## 5. Issuance and mining credits

The initial block subsidy is 5 QBQ. It halves every 2,100,000 blocks, with integer rounding in qubits. The nominal limit is 21 million QBQ. Fees move existing value. They do not increase issuance.

| First block of era | Subsidy in QBQ |
| ---: | ---: |
| 1 | 5 |
| 2,100,001 | 2.5 |
| 4,200,001 | 1.25 |
| 6,300,001 | 0.625 |

The reward pool receives the subsidy and fees. The protocol credits recorded work to miners, then creates payouts according to its deterministic rules. Mainnet mining payouts mature after 100 blocks. A miner's unpaid credit and an immature output both differ from an available balance.

At a given height, the sum of the reward pool, outstanding mining credits and unspent outputs must equal all subsidies issued so far. Immature payouts already count among unspent outputs. The [Explorer distribution view](https://qubiqoin.com/explorer/#/distribution) displays this accounting from a public observer.

## 6. What can change without a consensus upgrade

The test is whether existing full nodes agree about which blocks are valid. Software can improve while every node continues to apply the same validity rules.

| Proposed change | Coordination required |
| --- | --- |
| Wallet design, transaction review, accessibility and notifications | An application update |
| Better coin selection or batching using existing transaction formats | Compatible wallet implementation and tests |
| Queue limits, fee estimates and local relay policy | Node and miner adoption for reliable propagation |
| Faster verification that accepts exactly the same inputs | Conformance tests across old and new implementations |
| Different mandatory signature suite, threshold semantics, issuance or block validity rules | Protocol specification, review and coordinated consensus deployment |

If one signature family becomes a concern, validators still require both under the current rules. Replacing that family in consensus requires explicit migration planning. Installing a new wallet alone cannot make an old node accept a new transaction format.

## 7. Updates and trust

The Windows wallet checks release metadata against a built-in trust root. Signed metadata identifies the package, release sequence, expiry and expected file digest. The client checks the download before installation, remembers accepted release state and defers installation during sensitive work such as signing. Rollout policy can delay a valid release.

Signing establishes who authorized a particular package. It cannot establish that the code is free of defects. Protecting the release keys, reviewing source changes, testing upgrades and preserving recoverable backups remain essential. The Chrome and Android packages have separate distribution and signing paths.

## 8. Boundaries and reproducibility

QCoin's security depends on the signature implementations, wallet entropy and storage, validation code, update process and network conditions. The project reports internal testing. It has no independent end-to-end security certification. A market request expresses interest. It proves neither funding nor settlement on a second blockchain.

To reproduce the protocol checks, start with the [consensus specification](https://github.com/qubiqoin/qubiqoin/blob/main/docs/spec/consensus-v1.md), especially sections 3 and 4 on authorization, section 6 on transactions and the reward accounting rules. Read the [update implementation](https://github.com/qubiqoin/qubiqoin/tree/main/crates/qubiqoin-update) alongside the [security policy](https://github.com/qubiqoin/qubiqoin/blob/main/SECURITY.md).

The repository records its derivation from Genoryn Krypton in [NOTICE](https://github.com/qubiqoin/qubiqoin/blob/main/NOTICE). The project maintains the QUBIQOIN network identifiers, addresses and protocol independently. QCoin is the public name of its currency.
