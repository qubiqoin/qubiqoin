# Start here

## The coin

QUBIQOIN's coin is **QBQ**. The smallest unit is the **qubit**: 1 QBQ = 100,000,000 qubit. Every amount on chain is a whole number of qubit.

QBQ is a mineable post-quantum coin. It is issued only by mining: 5 QBQ per block at the start, halving every 2,100,000 blocks, towards a nominal cap of 21,000,000 QBQ. There is no premine and no founder allocation. See [Monetary policy]({{org}}/docs/monetary-policy/).

## The ledger

QUBIQOIN is a transparent UTXO chain, like Bitcoin in structure. A transaction spends earlier outputs and creates new ones. Amounts and addresses are public, so anyone can verify the supply and follow any payment in the [explorer]({{com}}/explorer/).

That also means QUBIQOIN gives no financial privacy. It is a property of the design, not a setting.

## Two signatures on every spend

This is what makes QUBIQOIN a post-quantum cryptocurrency. An input is valid only when it carries two signatures over the same message:

- **ML-DSA-87** (FIPS 204), a lattice-based signature;
- **SLH-DSA-SHAKE-256s** (FIPS 205), a hash-based signature.

Consensus requires both. There is no single-signature fallback and no elliptic-curve signature. The pair is called **PQ-DUAL-v1**. The price is size and time: a single-signer input is about 37 kB, and signing it takes about 2 seconds. See [Post-quantum security]({{org}}/docs/post-quantum-security/).

## Addresses and policies

An output is locked to a **policy**: a short, typed description of who may spend it and when. An address is the Bech32m encoding of the policy's 32-byte commitment and starts with `qbq1` on mainnet.

The simplest policy is one owner with one key bundle. Others are multisig, timelocks, inheritance, escrow and hash time-locked contracts. Every branch of every policy needs at least one paired signature. See [Contracts]({{org}}/docs/contracts/).

## Mining

Blocks are found by proof of work with KryptoHash, on CPUs and GPUs, with a target of one block every 60 seconds. The difficulty is adjusted every block, from the parent block's solve time. See [difficulty and block times]({{doc:mining-difficulty}}).

Rewards are proportional when miners follow the reference software; see the [measured exceptions]({{doc:mining-economics}}). A share is a header that meets a target 32 times easier than a block's. Each block adds its subsidy and fees to a reward pool, and every share credits its miner a slice of the pool. Credits are paid out by consensus: no pool operator is involved, and there is no coinbase transaction.

A payout becomes eligible 360 blocks after an account's first credit, is paid from a queue of at most 64 accounts per block, and can be spent 100 blocks later. Those are eligibility and maturity rules, not a promise of payment every six hours. See [How mining rewards work]({{org}}/docs/mining/how-rewards-work/).

## Names

A **Q-ID** is a name such as `alex.q` that resolves to an address. Names are records in consensus, owned by a key. See [Q-ID]({{org}}/docs/q-id/).

## What it leaves out

- No hidden amounts and no shielded transactions.
- No tokens, no NFTs, no smart-contract platform. One coin.
- No admin key: nobody can mint, freeze, confiscate or reverse, and rule changes activate only when miners signal for them.

## The software

- **Windows:** the [desktop wallet]({{org}}/wallet/) holds keys, signs transactions and can mine. Windows packages also include a command-line wallet and wallet daemon.
- **Android:** the [light wallet]({{org}}/wallet/#android) signs QBQ payments on your phone. It connects to a node to check balances.
- **Chrome:** the [extension]({{org}}/chrome/) signs QBQ payments locally. Inspect locked QBQ/BTC quotes or cancel an earlier request. Only Windows can reserve whole lots. A reservation moves no coins.
- **Miner:** for CPUs and GPUs, on Windows, Linux and Hive OS.
- **DNA:** DNA is what QUBIQOIN Network calls a node. A Full DNA verifies every rule itself; a Light DNA verifies headers and proofs. On Linux, the release carries the DNA and the miner. See [DNA types]({{org}}/docs/dna/).

There is no iOS, macOS or Linux desktop wallet download.

## Status

{{#prelaunch}}
<!--html-->
<p data-prelaunch>The network has not launched and no release has been published.</p>
<!--/html-->
{{/prelaunch}}

The consensus and API specifications are drafts until the genesis block is built. QUBIQOIN is internally reviewed, not independently audited.

QUBIQOIN is derived from Genoryn Krypton ([{{upstream}}]({{upstream}})) and is licensed under MIT OR Apache-2.0.

## Where to go next

- To understand the security claim: [Post-quantum security]({{org}}/docs/post-quantum-security/).
- To mine: [How mining rewards work]({{org}}/docs/mining/how-rewards-work/) and the [calculator]({{com}}/mining/#calculator).
- To integrate: [Exchange integration]({{org}}/docs/integration/exchanges/) and the [API reference]({{org}}/docs/api/).
