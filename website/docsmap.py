"""The documentation portal of qubiqoin.org/docs/: collections, their order and every page.

pages.py turns each entry into a page of the one page map, so titles, descriptions, canonical
URLs, the sitemap and JSON-LD come from the same place as for every other page.

Entry fields: key, path, src, nav label, H1, <title>, meta description, lead (optional), stub.
src is one of
  "<collection>/<file>.md"   hand-written Markdown under website/docs/
  "@spec:<sections>"         sections of docs/spec/consensus-v1.md, rendered word for word
  "@api:<part>"              a part of docs/spec/api.md, one section per endpoint or method
  "@repo:<path>"             a whole document of the repository, rendered word for word
  "@repo:<path>#<heading>"   one second-level section of such a document, after its preamble
  "@protocol-index"          the generated index of the protocol reference
  "@stub"                    a guide that cannot be accurate before the first release
Hand-written guides to the programs include recorded files of website/data/recorded and website/data/help
(written by website/dev/record.py from real runs) with {{recorded:NAME}} and {{help:NAME}}.
A stub is noindex, is left out of the sitemap, the search index and llms.txt, and is listed
on the hub under "Published with the first release".
"""

REPO_BLOB = "https://github.com/qubiqoin/qubiqoin/blob/main/"
REPO_EDIT = "https://github.com/qubiqoin/qubiqoin/edit/main/"
STUB_NOTE = "This guide is published with the first release."


def D(key, path, src, nav, h1, title, desc, lead=None, stub=False):
    return {"key": "doc-" + key, "path": path, "src": src, "nav": nav, "h1": h1, "title": title, "desc": desc,
            "lead": lead, "stub": stub}


COLLECTIONS = [
    {"id": "start", "title": "Start here", "icon": "flag",
     "blurb": "What QUBIQOIN is, what it is not, and where the project stands.",
     "pages": [
         D("start-here", "/docs/start-here/", "start/start-here.md", "What QUBIQOIN is", "Start here: what QUBIQOIN is",
           "Start Here: What QUBIQOIN Is and How It Works",
           "A short technical introduction to QUBIQOIN: a transparent UTXO chain, two post-quantum signatures on every spend, "
           "proof-of-work mining with a shared reward pool, and Q-ID names.",
           "The coin, the ledger, the signatures, mining, names and the software, in the order you need them."),
         D("not", "/docs/start-here/what-qubiqoin-is-not/", "start/what-it-is-not.md", "What it is not", "What QUBIQOIN is not",
           "What QUBIQOIN Is Not: No Tokens, No NFTs, No Privacy Layer",
           "The things QUBIQOIN deliberately leaves out: tokens, NFTs, a smart-contract platform, hidden amounts, an admin key, "
           "and why each one is absent.",
           "A design is defined as much by what it refuses as by what it does."),
         D("public-ledger", "/docs/start-here/public-ledger/", "start/public-ledger.md", "The public ledger", "The public ledger",
           "QUBIQOIN Public Ledger: What Everyone Can See On Chain",
           "QUBIQOIN is a transparent chain. What a block, a transaction, an address and a name reveal to everyone, what stays "
           "off chain, and what that means for how you use it.",
           "Everything on chain is public and permanent. This page says exactly what that covers."),
         D("glossary", "/docs/start-here/glossary/", "start/glossary.md", "Glossary", "Glossary",
           "QUBIQOIN Glossary: qubit, DNA, PQ-DUAL-v1, Share, Q-ID, PSQT",
           "Definitions of the words QUBIQOIN uses: qubit, QBQ, DNA, PQ-DUAL-v1, policy, branch, share, reward pool, "
           "eligibility, maturity, Q-ID, commit and reveal, PSQT.",
           "Each term is defined once, with a link to the page that explains it."),
         D("status", "/docs/start-here/status/", "start/status.md", "Project status", "Project status: what is and is not done",
           "QUBIQOIN Project Status: What Exists and What Was Tested",
           "Where the QUBIQOIN project stands: which crates are implemented and tested, which checks were not run, what is in "
           "progress, and that nothing has been independently audited.",
           "A status page is only useful if it also lists what was not done."),
         D("roadmap", "/docs/start-here/roadmap/", "start/roadmap.md", "Roadmap", "Roadmap: implemented and planned",
           "QUBIQOIN Roadmap: Implemented, In Progress and Planned",
           "Every part of QUBIQOIN with one of three labels, implemented, in progress or planned, and the conditions that must "
           "be met before the mainnet genesis is frozen.",
           "No dates. Each item carries a label and the evidence or the missing step."),
     ]},
    {"id": "pq", "title": "Post-quantum security", "icon": "shield",
     "blurb": "PQ-DUAL-v1: two signatures on every spend, what they cost and what they do not cover.",
     "pages": [
         D("pq", "/docs/post-quantum-security/", "pq/post-quantum-security.md", "PQ-DUAL-v1 overview", "Post-quantum security: PQ-DUAL-v1",
           "PQ-DUAL-v1: The Post-Quantum Security Model of QUBIQOIN",
           "PQ-DUAL-v1 exactly: ML-DSA-87 and SLH-DSA-SHAKE-256s over one message, both required by consensus. Sizes, measured "
           "costs, what is protected, what is not, and the Bitcoin-swap boundary.",
           "The authorization rule for every QUBIQOIN spend, stated exactly, with what it protects and what it does not."),
         D("pq-why", "/docs/post-quantum-security/why-two-signatures/", "pq/why-two-signatures.md", "Why two signatures", "Why two signatures",
           "Why QUBIQOIN Requires Two Post-Quantum Signatures",
           "Why a quantum-resistant coin signs every spend twice: two unrelated hardness assumptions, lattices and hashes, and "
           "why the rule is in consensus instead of in the wallet.",
           "One assumption can fail. The rule is built so that one failure is not enough."),
         D("pq-algorithms", "/docs/post-quantum-security/algorithms/", "pq/algorithms.md", "ML-DSA and SLH-DSA", "ML-DSA-87 and SLH-DSA-SHAKE-256s",
           "ML-DSA-87 and SLH-DSA-SHAKE-256s Explained for QUBIQOIN",
           "The two NIST signature standards QUBIQOIN uses, FIPS 204 ML-DSA-87 and FIPS 205 SLH-DSA-SHAKE-256s: what each "
           "rests on, key and signature sizes, and how they are called.",
           "What the two algorithms are, in terms a non-cryptographer can check against the standards."),
         D("pq-signed", "/docs/post-quantum-security/what-is-signed/", "pq/what-is-signed.md", "What is signed", "What is signed, step by step",
           "What a QUBIQOIN Signature Commits To: Sighash Step by Step",
           "From transaction bytes to the 32-byte message both signatures cover: the network domain, the preimage P, the "
           "signature hash M and the component message A, in order.",
           "A signature is only as meaningful as the message under it. This is that message, built up in order."),
         D("pq-costs", "/docs/post-quantum-security/sizes-and-costs/", "pq/sizes-and-costs.md", "Sizes and measured costs", "Sizes and measured costs",
           "PQ-DUAL-v1 Signature Sizes and Measured Signing Costs",
           "The benchmark tables of the PQ-DUAL-v1 signature pair from both measured hosts: sizes, signing and verification "
           "time, rejection cost, throughput per core, and the limits of the measurement.",
           "Measured numbers from two machines, with the method and the limitations that belong to them."),
         D("pq-limits", "/docs/post-quantum-security/limits/", "pq/limits.md", "What it does not protect", "What PQ-DUAL does not protect",
           "What Post-Quantum Signatures Do Not Protect in QUBIQOIN",
           "The boundaries of PQ-DUAL-v1: a compromised device, one seed behind both keys, implementation bugs, a proof-of-work "
           "majority, unauthenticated network links and the Bitcoin side of a swap.",
           "Two signatures decide who may spend. They decide nothing else."),
         D("pq-commitments", "/docs/post-quantum-security/commitments/", "pq/commitments.md", "Commitments and 32-byte hashes", "Address commitments and 32-byte hashes",
           "QUBIQOIN Address Commitments and 256-Bit Hash Security",
           "An address is a 32-byte SHA3-256 commitment to a policy. What that hides until the first spend, and the margins a "
           "256-bit hash keeps against collision and preimage search, classical and quantum.",
           "Addresses commit to keys by hash. This page looks at what 32 bytes buy."),
         D("pq-migration", "/docs/post-quantum-security/migration/", "pq/migration.md", "Algorithm migration", "Algorithm migration and upgrades",
           "Changing Signature Algorithms: Upgrades by Miner Signalling",
           "How QUBIQOIN could adopt another signature profile: reserved profile bytes, activation only by miner signalling in "
           "block headers, no key that can force it, and what existing outputs keep.",
           "No algorithm is forever. The upgrade path is specified before it is needed."),
         D("pq-claims", "/docs/post-quantum-security/honest-claims/", "pq/honest-claims.md", "Honest claims", "Honest claims: what we say and what we refuse to say",
           "Honest Claims: What QUBIQOIN Says About Quantum Security",
           "The exact security statements the QUBIQOIN project makes, the statements it refuses to make, and the reason for "
           "each refusal.",
           "A list of sentences you will find on these sites, and a list you will not."),
     ]},
    {"id": "money", "title": "Monetary policy", "icon": "coins",
     "blurb": "Issuance, the era table, fees and the supply invariant.",
     "pages": [
         D("monetary", "/docs/monetary-policy/", "money/monetary-policy.md", "Overview", "Monetary policy",
           "QBQ Monetary Policy: 21,000,000 Cap, Halving, No Premine",
           "The QBQ emission schedule: 5 QBQ per block, halving every 2,100,000 blocks, a 60-second target, exact issuance of "
           "20,999,999.727 QBQ, fair launch with no premine and no founder allocation.",
           "How QBQ is issued, how much will ever exist, and the invariant every DNA checks after every block."),
         D("money-schedule", "/docs/monetary-policy/supply-schedule/", "money/supply-schedule.md", "Supply schedule", "Supply schedule: every era",
           "QBQ Supply Schedule: Full Halving Era Table and Totals",
           "Every halving era of QBQ computed from the consensus formula: heights, subsidy per block, coins issued per era and "
           "the running total, and why the sum is not exactly 21 million.",
           "All 29 eras, computed at build time from the formula in the consensus specification."),
         D("money-fair", "/docs/monetary-policy/fair-launch-and-fees/", "money/fair-launch-and-fees.md", "Fair launch and fee flow", "Fair launch and the flow of fees",
           "QBQ Fair Launch No Premine: Where Subsidy and Fees Go",
           "QBQ has no premine, no founder allocation and no developer tax. How the genesis block proves it, and how block "
           "subsidy, transaction fees and Q-ID name fees all flow to miners through the reward pool.",
           "Who receives coins, in which order, and what nobody receives."),
         D("money-invariant", "/docs/monetary-policy/supply-invariant/", "money/supply-invariant.md", "Supply invariant", "The supply invariant",
           "The QBQ Supply Invariant: An Audit Anyone Can Repeat",
           "After every block, issued coins equal the reward pool plus unpaid mining credits plus all unspent outputs. What "
           "the invariant covers, how a DNA enforces it and how to check it yourself.",
           "One equation, checked after every block, that makes hidden inflation visible."),
         D("money-longterm", "/docs/monetary-policy/long-term-security/", "money/long-term-security.md", "Long-term security", "Long-term security when the subsidy shrinks",
           "Fee-Only Security: QBQ After the Block Subsidy Shrinks",
           "The block subsidy halves until it reaches zero after block 60,900,000. What then pays for proof of work, what the "
           "small block capacity implies for fees, and what nobody can promise.",
           "An open question every capped proof-of-work coin shares, discussed without a conclusion that is not known."),
     ]},
    {"id": "tx", "title": "Transactions and contracts", "icon": "key",
     "blurb": "Transaction anatomy, the typed policy language and one page per contract template.",
     "pages": [
         D("tx", "/docs/transactions/", "tx/transactions.md", "Transaction anatomy", "Transaction anatomy",
           "QUBIQOIN Transaction Anatomy: Base, Inputs, Outputs, Witness",
           "How a QUBIQOIN transaction is built: the base that the txid covers, inputs that name earlier outputs, four kinds "
           "of output, one witness per input, sizes and the fee.",
           "A transaction byte by byte, and why it is three orders of magnitude larger than a Bitcoin one."),
         D("tx-outputs", "/docs/transactions/outputs/", "tx/outputs.md", "Output kinds", "Output kinds: PAY, DATA, NAME_COMMIT, NAME",
           "QUBIQOIN Output Kinds: PAY, DATA, NAME_COMMIT and NAME",
           "The four kinds of transaction output in QUBIQOIN, their exact encodings and sizes, which ones hold value, which "
           "can be spent, and how mining reward outputs differ.",
           "Four output kinds exist. Anything else is invalid until an upgrade defines it."),
         D("tx-witness", "/docs/transactions/witness/", "tx/witness.md", "The witness", "The witness: proving the right to spend",
           "The QUBIQOIN Witness: Policy, Branch and Authorizations",
           "What the witness of an input contains: the revealed policy, the chosen branch, an optional hash-lock preimage and "
           "exactly k authorizations of 37,078 bytes each, with the eight validation steps.",
           "The witness reveals the policy behind an address and carries the signatures that satisfy it."),
         D("tx-sighash", "/docs/transactions/sighash-flags/", "tx/sighash-flags.md", "Sighash flags", "Sighash flags and when to use each",
           "QUBIQOIN Sighash Flags: ALL, NONE, SINGLE, ANYONECANPAY",
           "The six signature-hash flags of QUBIQOIN, what each commits to, when a wallet should use anything other than ALL, "
           "and the risks of NONE and ANYONECANPAY.",
           "A flag chooses how much of the transaction a signature covers. Almost always the answer is: all of it."),
         D("tx-addresses", "/docs/transactions/addresses/", "tx/addresses.md", "Addresses and Bech32m", "Addresses and Bech32m",
           "QUBIQOIN Addresses: Bech32m Encoding of a Policy Commitment",
           "A QUBIQOIN address is the Bech32m encoding of a 32-byte policy commitment with the prefix qbq. Structure, length, "
           "checksum, network prefixes, decoding rules and common mistakes.",
           "What the characters of an address mean, and what a decoder must refuse."),
         D("contracts", "/docs/contracts/", "tx/contracts.md", "Policies (QScript v1)", "Contracts: policies in QScript v1",
           "QUBIQOIN Contracts: Six Bitcoin-Style Policy Templates",
           "QScript v1 is a typed policy, not a smart-contract platform. Branches, thresholds and conditions, and the six "
           "standard templates: single owner, multisig, timelocked savings, inheritance, escrow and HTLC.",
           "QUBIQOIN has one coin and a small, typed policy language. Every branch of every policy needs signatures."),
         D("c-single", "/docs/contracts/single-owner/", "tx/single-owner.md", "Single owner", "Template: single owner",
           "Single-Owner Policy: The Ordinary QUBIQOIN Payment Address",
           "The single-owner template: one branch, 1-of-1. Its 37-byte policy, the 37,120-byte witness of a spend, fee "
           "implications, what to back up and how a spend can fail.",
           "One key bundle, one branch. This is what an ordinary address is."),
         D("c-multisig", "/docs/contracts/multisig/", "tx/multisig.md", "Multisig", "Template: multisig (k-of-n)",
           "QUBIQOIN Multisig Policy: k-of-n Post-Quantum Signatures",
           "The multisig template: one branch, k of n key bundles, up to 16 keys. Policy and witness sizes for common "
           "thresholds, what every participant must back up, and failure cases.",
           "Shared control of funds: k participants out of n must each sign twice."),
         D("c-timelock", "/docs/contracts/timelocked-savings/", "tx/timelocked-savings.md", "Timelocked savings", "Template: timelocked savings",
           "Timelocked Savings Policy: Coins Locked Until a Height or Time",
           "The timelocked-savings template: a signature threshold plus after_height or after_time. How the lock is measured, "
           "sizes, what to back up, and why a lock cannot be undone.",
           "Funds that cannot move before a block height or a time, not even by their owner."),
         D("c-inheritance", "/docs/contracts/inheritance/", "tx/inheritance.md", "Inheritance", "Template: inheritance",
           "QUBIQOIN Inheritance Policy: Owner Branch and Delayed Heir",
           "The inheritance template: the owner can always spend, an heir can spend after a delay. The timer caveat: the delay "
           "runs per output from its creation and restarts only when the owner moves the coins.",
           "The owner keeps full control; an heir gains access only if the coins have not moved for a set number of blocks."),
         D("c-escrow", "/docs/contracts/escrow/", "tx/escrow.md", "Escrow (2-of-3)", "Template: escrow (2-of-3)",
           "QUBIQOIN Escrow Policy: 2-of-3 With Buyer, Seller and Arbiter",
           "The escrow template: one branch, 2 of 3 key bundles held by buyer, seller and an arbiter. Spend paths, sizes, "
           "what the arbiter can and cannot do, and failure cases.",
           "Any two of three parties decide where the coins go."),
         D("c-htlc", "/docs/contracts/htlc/", "tx/htlc.md", "Hash timelock (HTLC)", "Template: hash time-locked contract",
           "QUBIQOIN HTLC Policy: Hash Lock Claim and Timed Refund",
           "The HTLC template used for BTC/QBQ atomic swaps: a claim branch with a SHA-256 hash lock and a refund branch after "
           "a height. Structure, sizes, the public preimage and the race after the timeout.",
           "Claim with a secret, or refund after a timeout. The building block of atomic swaps with bitcoin."),
         D("c-limits", "/docs/contracts/limits/", "tx/qscript-limits.md", "What QScript cannot do", "What QScript v1 deliberately cannot do",
           "What QScript v1 Cannot Do: No Loops, State or Covenants",
           "The limits of QUBIQOIN's policy language by design: no opcodes, no loops, no state, no arithmetic, no covenants, "
           "no oracles, no tokens, and the decision record that explains why.",
           "The list of things that cannot be written is the security argument."),
     ]},
    {"id": "qid", "title": "Q-ID names", "icon": "at",
     "blurb": "Readable names in consensus: rules, registration, fees, expiry, sales.",
     "pages": [
         D("qid", "/docs/q-id/", "qid/q-id.md", "What a name is", "Q-ID names",
           "Q-ID Reference: Name Rules, Fees, Registration, Transfer",
           "The consensus rules of Q-ID names: allowed characters, commit and reveal registration, update, renewal, expiry "
           "and grace, fees by name length, and atomic sale.",
           "A Q-ID is a consensus record that maps a name such as alex.q to an address. These are its rules."),
         D("qid-rules", "/docs/q-id/name-rules/", "qid/name-rules.md", "Name rules and look-alikes", "Name rules and look-alike names",
           "Q-ID Name Rules: Allowed Characters and Confusable Names",
           "Which strings are Q-ID names: 3 to 32 bytes of a-z, 0-9 and single hyphens. Why Unicode and upper case are "
           "excluded, and which look-alike names remain possible inside ASCII.",
           "The alphabet is small on purpose. It removes most look-alike attacks, not all of them."),
         D("qid-commit", "/docs/q-id/commit-and-reveal/", "qid/commit-and-reveal.md", "Commit and reveal", "Registering a name: commit, wait, reveal",
           "Q-ID Registration Walkthrough: Commit, Wait, Then Reveal",
           "Registering a Q-ID name step by step: the commitment hash, the 6-block minimum wait, the reveal within 4,320 "
           "blocks, what the commitment binds, and every way a registration can fail.",
           "Two transactions, a few blocks apart, so that nobody watching the network can take the name first."),
         D("qid-fees", "/docs/q-id/fees/", "qid/fees.md", "Fees and why", "Name fees and why they exist",
           "Q-ID Fees: 50, 10 or 1 QBQ by Name Length, Paid to Miners",
           "Registering or renewing a Q-ID costs 50 QBQ for 3 characters, 10 for 4 and 1 for 5 or more. Why short names cost "
           "more, where the fee goes, and what is free.",
           "A fee prices scarcity. It goes to the reward pool, and Q-ID creates no coins."),
         D("qid-expiry", "/docs/q-id/expiry-and-renewal/", "qid/expiry-and-renewal.md", "Expiry, grace and renewal", "Expiry, grace and renewal",
           "Q-ID Expiry, Grace Period and Renewal Rules",
           "A Q-ID lasts 525,600 blocks and is followed by a 43,200-block grace period. Active, grace and available states, "
           "how renewal extends the expiry, the two-period cap and what happens when a name lapses.",
           "A name is rented from the chain by the period. This is the calendar."),
         D("qid-sales", "/docs/q-id/transfers-and-sales/", "qid/transfers-and-sales.md", "Transfers and atomic sales", "Transfers and atomic sales",
           "Q-ID Transfers and Atomic Sales in One Transaction",
           "Transferring a Q-ID is an UPDATE that names a new owner. A sale puts the payment and the transfer in one "
           "transaction with SINGLE and ANYONECANPAY, so neither side can cheat the other.",
           "Ownership moves by spending the record. A sale adds a payment to the same transaction."),
         D("qid-send", "/docs/q-id/sending-to-a-name/", "qid/sending-to-a-name.md", "Sending to a name safely", "Sending to a name safely",
           "Paying a Q-ID Name Safely: What the Wallet Must Check",
           "What must be true before coins are sent to a Q-ID: the record is active on a verified chain, the resolved "
           "address is shown and stored, and a name is never resolved through an unverified server.",
           "A name is a pointer that its owner can move. Resolve it at the moment of payment, against a chain you verified."),
         D("qid-market", "/docs/q-id/market/", "qid/market.md", "Name market and its limits", "The name market and its limits",
           "Q-ID Name Market: Relay Between DNA and What Is Not Enforced",
           "How Q-ID listings and offers travel between DNA as partially signed transactions, the relay limits, and what "
           "consensus does not provide: no auction, no order book, no guarantee a listing is seen.",
           "Listings are relayed, not recorded. Only a completed sale is on chain."),
         D("qid-rpc", "/docs/q-id/rpc/", "qid/rpc.md", "RPC for names", "RPC and REST for names",
           "Q-ID RPC and REST Methods: Resolve, Register, Update, Renew",
           "The name interfaces of the DNA and the wallet daemon: REST lookups, name_resolve, name_info, name_history, "
           "name_list, name_register, name_update, name_transfer and name_renew.",
           "Every method that reads or changes a name, and which program answers it."),
     ]},
    {"id": "wallet", "title": "Wallets", "icon": "wallet",
     "blurb": "The command-line wallet today; the desktop wallet handbook with its first release.",
     "pages": [
         D("cli-wallet", "/docs/wallets/command-line-wallet/", "wallet/command-line-wallet.md", "Command-line wallet", "The command-line wallet: qubiqoin-wallet-cli",
           "qubiqoin-wallet-cli: Create, Receive, Send, Names, Backup",
           "The QUBIQOIN command-line wallet from its own help text and a recorded development-network session: create and restore, "
           "addresses, balance, sending, Q-ID names, backup, contracts by descriptor, PSQT and signed messages.",
           "Every command on this page was run; the outputs are what the program printed."),
         D("wallet-handbook", "/docs/wallet-handbook/", "@stub", "Desktop wallet handbook", "Desktop wallet handbook",
           "QUBIQOIN Wallet Handbook",
           "Every screen of the QUBIQOIN desktop wallet, explained. " + STUB_NOTE,
           "A handbook describes screens and buttons, so it is written against the released wallet.", stub=True),
     ]},
    {"id": "mining", "title": "Mining", "icon": "chip",
     "blurb": "KryptoHash, shares and the reward pool, payout timing and the measured economics.",
     "pages": [
         D("rewards", "/docs/mining/how-rewards-work/", "mining/how-rewards-work.md", "How rewards work", "How mining rewards work",
           "How QBQ Mining Rewards Work: Shares, Eligibility, Maturity",
           "Mining rewards on QUBIQOIN come from a shared reward pool credited by shares, without a mandatory pool. How "
           "credits accrue, when a payout becomes eligible (360 blocks), the queue, and maturity (100 blocks).",
           "Shares, the reward pool, eligibility, the payout queue and maturity: what the rules are, and what they do not promise."),
         D("mining-kryptohash", "/docs/mining/kryptohash/", "mining/kryptohash.md", "KryptoHash", "KryptoHash and its memory requirements",
           "KryptoHash Proof of Work: Epochs, Dataset Size and Memory",
           "KryptoHash at a high level: a memory-hard proof of work with a per-epoch dataset that starts at 2 GiB and grows to "
           "12 GiB, 64 dataset reads per hash, light verification, CPU and GPU backends.",
           "The proof of work is unchanged from the upstream project. This is what a miner and a verifier each need."),
         D("mining-difficulty", "/docs/mining/difficulty/", "mining/difficulty.md", "Difficulty and block times", "Difficulty and block times: a moving average over one hour",
           "QBQ Difficulty Rule: Per-Block Moving Average, 60 s Target",
           "How QUBIQOIN sets the difficulty of every block: a relative exponential moving average of the parent's solve time "
           "with N = 60 and T = 60, timestamps never below the parent's, no window and no clamp. Why LWMA was replaced, with simulated figures.",
           "Two headers, one multiplication, one division. Why it replaced LWMA-1, and what the simulations do and do not show."),
         D("mining-shares", "/docs/mining/shares-and-reward-pool/", "mining/shares-and-reward-pool.md", "Shares and the reward pool", "Shares and the reward pool, with worked numbers",
           "QBQ Shares and Reward Pool: Worked Numeric Examples",
           "Worked examples of the QUBIQOIN reward rule: what one share is credited, how the pool settles near eight "
           "subsidies, a block with 32 credits, a block at the 256-share limit, and the 4 blocks a share has to be recorded.",
           "The credit formula applied to real numbers, one block at a time."),
         D("mining-timeline", "/docs/mining/payout-timeline/", "mining/payout-timeline.md", "Payout timeline", "Eligibility, payout queue and maturity",
           "QBQ Payout Timeline: Eligibility, Queue and Maturity",
           "From first credit to spendable coins on a timeline: 360 blocks to eligibility, at most 64 accounts paid per "
           "block, 100 blocks to maturity, with a worked example by block height.",
           "Three stages measured in blocks. None of them is a promise of payment at a fixed hour."),
         D("mining-calculator", "/docs/mining/calculator-model/", "mining/calculator-model.md", "The calculator's model", "The calculator's model and its limits",
           "QBQ Mining Calculator Model: Poisson Shares and Its Limits",
           "How the QBQ mining calculator computes an expected amount and a 90 percent range from a Poisson model of shares, "
           "which inputs are live, and everything the model leaves out.",
           "An estimate is arithmetic plus assumptions. These are both."),
         D("mining-economics", "/docs/mining/reward-economics/", "mining/reward-economics.md", "Measured reward economics", "Measured reward economics: what share timing earns with a 4-block window",
           "QBQ Reward Economics: Share Timing With a 4-Block Window",
           "Simulation of QUBIQOIN's reward rules: rewards are proportional when all miners follow the reference software. With the "
           "4-block share window the best timing strategy found earns about 3 percent more; the upstream 32 blocks allowed 26 to 28.",
           "The reward rule is proportional between miners that follow the reference software. It is not strategy-proof. Both are measured."),
         D("mining-hardware", "/docs/mining/hardware/", "mining/hardware.md", "Hardware and drivers", "Hardware and drivers",
           "QBQ Mining Hardware: CPU, CUDA and OpenCL, What Is Measured",
           "What is specified and measured about QBQ mining hardware: CPU, CUDA and OpenCL backends, the memory a miner "
           "needs per epoch, and the single-machine measurements published so far with their limits.",
           "Only what has been specified or measured. The measurements are single runs on one machine, not a prediction for yours."),
         D("mining-run", "/docs/mining/run-the-miner/", "mining/run-the-miner.md", "Run the miner", "Run the miner: qubiqoin-miner against your own DNA",
           "Run qubiqoin-miner: Devices, Payout Address, Events, Stop",
           "Starting qubiqoin-miner against your own DNA (full node): listing devices, the payout address, the JSON events of a "
           "recorded development-network run, stopping cleanly, and what the 4-block share window means for a miner.",
           "The miner needs a DNA and a payout address, never a key. This is a recorded run, step by step."),
         D("miner-reference", "/docs/mining/miner-reference/", "@repo:docs/mining/README.md", "Miner reference", "Miner reference: qubiqoin-miner",
           "QUBIQOIN Miner Reference: Command Line, Devices, States",
           "The reference of qubiqoin-miner rendered from the repository: every command-line option, device listing, backend "
           "selection, the checks on a node's work, states and JSON events, stopping, and the measurements.",
           "Every flag and event of the miner, as its own help output and test runs print them. It never needs a key."),
     ]},
    {"id": "dna", "title": "DNA and network", "icon": "nodes",
     "blurb": "Node types, how DNA find each other, reconnection, reputation and the map.",
     "pages": [
         D("dna", "/docs/dna/", "dna/dna.md", "DNA types", "DNA (full node) types",
           "DNA (Full Node) Types on the QUBIQOIN Network",
           "The kinds of DNA (node) on the QUBIQOIN Network: Full, Light, Archive, Pruned, Mining, Bootstrap and Relay. What "
           "each one stores, verifies and serves. Tor support is planned.",
           "DNA is what QUBIQOIN Network calls a node. These are the kinds of DNA and what each one does."),
         D("dna-peers", "/docs/dna/finding-peers/", "dna/finding-peers.md", "How peers find each other", "How DNA find each other",
           "How QUBIQOIN DNA (Nodes) Find Peers: Book, Exchange, DHT",
           "The four ways a DNA (node) learns addresses: the peer book on disk, address exchange with peers, a Kademlia-style "
           "DHT of signed node records, and seeds as a last resort, with the limits on each.",
           "Four sources of addresses, ordered by how much a DNA trusts its own experience."),
         D("dna-bootstrap", "/docs/dna/bootstrap/", "dna/bootstrap.md", "Bootstrap without the founder", "Bootstrap order and running without the founder's servers",
           "DNA Bootstrap Order: Running Without the Founder's Servers",
           "The order in which a DNA (node) tries peers: anchors, tried peers, manual peers, DNS seeds, built-in addresses, "
           "DHT. What a brand-new DNA needs, and why the network survives if every founder server is off.",
           "The design requirement: the network keeps working when every server run by the founder is switched off."),
         D("dna-reconnect", "/docs/dna/reconnection/", "dna/reconnection.md", "Reconnection and backoff", "Reconnection and backoff",
           "DNA Reconnection: Randomized Exponential Backoff and Slots",
           "How a DNA (node) keeps its connections: 8 outbound slots spread over network groups, heartbeat, unresponsive "
           "peers, randomized exponential backoff from 5 seconds to one hour, anchors and feelers.",
           "Losing a peer is routine. This is what happens next, with the numbers."),
         D("dna-partitions", "/docs/dna/partitions/", "dna/partitions.md", "Partition detection and healing", "Partition detection and healing",
           "DNA Partition Detection and Healing on the QUBIQOIN Network",
           "How a DNA (node) notices that its view of the chain has stalled, runs a discovery round through every independent "
           "source, opens extra connections and moves to the chain with the most verified work.",
           "A stalled tip may be a quiet network or a cut-off one. The DNA assumes neither and goes looking."),
         D("dna-reputation", "/docs/dna/reputation/", "dna/reputation.md", "Local-only reputation", "Local-only reputation: nobody can ban a DNA network-wide",
           "Local-Only Peer Reputation: No Network-Wide Ban on QUBIQOIN",
           "A DNA (node) scores and bans peers only for itself, from what they did on its own connections. The point table, "
           "the 24-hour ceiling, and why no message can make other DNA ban a peer or shut down.",
           "Every score and every ban is local, temporary and never transmitted."),
         D("dna-map", "/docs/dna/dna-map/", "dna/dna-map.md", "The DNA Map and the no-IP rule", "What the DNA Map shows and the no-IP rule",
           "The DNA Map: What It Shows and the No-IP-Address Rule",
           "What the public network map of QUBIQOIN contains: keyed identifiers, kind, software version, state and an "
           "hour-rounded time. Never an IP address, a port or a host name, and how that is enforced.",
           "The map is built so that publishing it reveals nothing an address could be computed from."),
         D("dna-privacy", "/docs/dna/what-peers-see/", "dna/what-peers-see.md", "What peers can still see", "What peers can still see, and Tor (planned)",
           "What QUBIQOIN Peers Can See: IP Addresses and Tor (Planned)",
           "Honest notes on network privacy: directly connected peers see your IP address, a listening DNA publishes its "
           "endpoint in a signed record, the transport is not authenticated, and Tor support is planned, not built.",
           "The map hides addresses from readers of the map. It does not hide them from the network."),
         D("dna-ports", "/docs/dna/ports-and-firewall/", "dna/ports-and-firewall.md", "Ports and firewall", "Ports and firewall",
           "QUBIQOIN DNA Ports and Firewall: 40333 P2P, 40334 API",
           "The ports of a DNA (full node) on each network: 40333 for peers, 40334 for the API bound to loopback, 40335 for "
           "the wallet daemon. Which to open, which never to expose, and connection limits.",
           "One port for peers. Everything else stays on the local machine unless you decide otherwise."),
         D("dna-storage", "/docs/dna/storage/", "dna/storage.md", "Chain storage and node modes", "How a DNA stores the chain",
           "How a QUBIQOIN DNA Stores the Chain: Modes, Reorgs, Crashes",
           "The chain store of a DNA (full node): full, archive and pruned modes, one atomic transaction per block or "
           "reorganization, the supply check before every commit, corruption handling and crash behaviour.",
           "What is on disk, what survives a crash, and what a pruned DNA can no longer do."),
         D("run-dna", "/docs/dna/run-a-full-dna/", "dna/run-a-full-dna.md", "Run a Full DNA", "Run a Full DNA (full node): qubiqoind",
           "Run a Full DNA (Full Node): qubiqoind Options and a Real Run",
           "Running qubiqoind, the QUBIQOIN DNA (full node): every command-line option from its own help text, a recorded start, "
           "synchronization and clean stop on a development network, modes, ports, the API and a reverse proxy.",
           "Every option below is copied from the program's own help text, and every output from a run on a development network."),
     ]},
    {"id": "light", "title": "Light clients", "icon": "feather",
     "blurb": "What a Light DNA verifies itself, compact filters and verification levels.",
     "pages": [
         D("light", "/docs/light-clients/", "light/light-dna.md", "What a Light DNA verifies", "What a Light DNA verifies, and what it does not",
           "QUBIQOIN Light Client: What a Light DNA Verifies Itself",
           "A Light DNA (light client) checks every header for linkage, proof of work, difficulty and time, and follows the "
           "chain with the most work. What it cannot check without full blocks, stated plainly.",
           "A light wallet trusts no server for the state of the chain. It also does not verify everything."),
         D("light-filters", "/docs/light-clients/compact-filters/", "light/compact-filters.md", "Compact block filters", "Compact block filters",
           "QUBIQOIN Compact Block Filters: Finding Outputs Privately",
           "One Golomb-coded filter per block, committed in the header, lets a light wallet find its outputs without telling "
           "a server its addresses. Elements, parameters, false-positive rate and limits.",
           "The wallet downloads a small filter, tests it locally and fetches only the blocks that may matter."),
         D("light-levels", "/docs/light-clients/verification-levels/", "light/verification-levels.md", "Verification levels", "Verification levels compared",
           "QUBIQOIN Verification Levels: Full, Pruned, Light, Explorer",
           "What each way of using QUBIQOIN verifies: a Full DNA, a Pruned DNA, a Light DNA and a web explorer, compared by "
           "what they check themselves and what they take on trust.",
           "A table of who checks what, from everything to nothing."),
     ]},
    {"id": "protocol", "title": "Protocol reference", "icon": "layers",
     "blurb": "The consensus specification in full, test vectors and the tag registry.",
     "pages": [
         D("protocol", "/docs/protocol/", "@protocol-index", "Specification index", "Protocol reference",
           "QUBIQOIN Protocol Reference: Consensus Specification v1",
           "Index of the QUBIQOIN consensus specification, version 1 (draft): every section rendered in full with permanent "
           "anchors, plus test vectors, the reference implementation and the domain tag registry.",
           "The normative description of a valid QUBIQOIN block, split into readable pages."),
         D("spec-conventions", "/docs/protocol/conventions/", "@spec:1", "1. Conventions", "Consensus specification: conventions",
           "Consensus Spec Section 1: Conventions, Hash Functions, Units",
           "Section 1 of the QUBIQOIN consensus specification: integer encoding, strict decoding, the tagged hash functions "
           "H and HP over SHA3-256, and the unit qubit.",
           "Integers, decoding rules, the two tagged hash functions and the unit."),
         D("spec-networks", "/docs/protocol/networks/", "@spec:2", "2. Networks", "Consensus specification: networks",
           "Consensus Spec Section 2: Mainnet, Testnet, Devnet Parameters",
           "Section 2 of the QUBIQOIN consensus specification: chain ids, magic bytes, ports, address prefixes, maturity, "
           "payout interval and Q-ID parameters of mainnet, testnet and devnet.",
           "The parameter table of the three networks and the domain that binds signatures to one of them."),
         D("spec-pqdual", "/docs/protocol/pq-dual/", "@spec:3", "3. PQ-DUAL-v1", "Consensus specification: PQ-DUAL-v1 authorization",
           "Consensus Spec Section 3: PQ-DUAL-v1 Key Bundle and Signatures",
           "Section 3 of the QUBIQOIN consensus specification: the 2,657-byte key bundle, key_id, the two signatures with "
           "their context strings, and the rule that both must verify.",
           "The key bundle and the paired authorization, as consensus defines them."),
         D("spec-policies", "/docs/protocol/policies/", "@spec:4", "4. Policies", "Consensus specification: policies (QScript v1)",
           "Consensus Spec Section 4: Policy Encoding and Branch Conditions",
           "Section 4 of the QUBIQOIN consensus specification: the policy and branch encodings, ordering rules, the "
           "commitment, the five branch conditions and the standard templates.",
           "The encoding of a policy and the conditions under which a branch is satisfied."),
         D("spec-transactions", "/docs/protocol/transactions/", "@spec:5", "5. Transactions", "Consensus specification: transactions",
           "Consensus Spec Section 5: Transaction Encoding and Validation",
           "Section 5 of the QUBIQOIN consensus specification: the transaction, input, output and witness encodings, txid and "
           "wtxid, the eight input validation steps and the fee rule.",
           "Encodings, identifiers, input validation and value."),
         D("spec-sighash", "/docs/protocol/sighash/", "@spec:6", "6. Signature hash", "Consensus specification: signature hash",
           "Consensus Spec Section 6: Sighash Flags, Preimage and Message",
           "Section 6 of the QUBIQOIN consensus specification: the six sighash flags, the preimage P, the signature hash M "
           "and the component message A that both signatures cover.",
           "The exact bytes that a participant signs."),
         D("spec-addresses", "/docs/protocol/addresses/", "@spec:7", "7. Addresses", "Consensus specification: addresses",
           "Consensus Spec Section 7: Bech32m Address Encoding Rule",
           "Section 7 of the QUBIQOIN consensus specification: an address is the Bech32m encoding of a 32-byte policy "
           "commitment with program type 0, and what a decoder requires.",
           "The interoperability rule for addresses, kept with consensus so that there is one definition."),
         D("spec-blocks", "/docs/protocol/blocks/", "@spec:8.1,8.2,8.5", "8. Blocks and header", "Consensus specification: blocks and header",
           "Consensus Spec Section 8: Header, Header Validity, Block Body",
           "Sections 8.1, 8.2 and 8.5 of the QUBIQOIN consensus specification: the 300-byte header, the six header validity "
           "rules, the work-weighted header MMR and the block body with its commitments.",
           "The header, the rules a header must satisfy, the header MMR and the body."),
         D("spec-pow", "/docs/protocol/proof-of-work/", "@spec:8.3", "8.3 Proof of work", "Consensus specification: proof of work",
           "Consensus Spec Section 8.3: KryptoHash Parameters and Target",
           "Section 8.3 of the QUBIQOIN consensus specification: KryptoHash v1 parameters, the epoch seed, the input to the "
           "hash and the validity condition hash times difficulty below 2 to the 256.",
           "KryptoHash parameters, the epoch seed and the target comparison."),
         D("spec-difficulty", "/docs/protocol/difficulty/", "@spec:8.4", "8.4 Difficulty", "Consensus specification: difficulty",
           "Consensus Spec Section 8.4: Difficulty of Every Block",
           "Section 8.4 of the QUBIQOIN consensus specification, rendered from the repository: how the difficulty of every "
           "block is computed, in integer arithmetic, steering towards one block every 60 seconds.",
           "The difficulty of every block, exactly as the specification states it today."),
         D("spec-shares", "/docs/protocol/shares/", "@spec:8.6", "8.6 Shares", "Consensus specification: shares",
           "Consensus Spec Section 8.6: Share Validity and Weight",
           "Section 8.6 of the QUBIQOIN consensus specification: when a block may credit a share, the 4-block inclusion window, the "
           "share target of one thirty-second of the difficulty, and the weight of a share.",
           "Which headers count as shares and in which blocks."),
         D("spec-qid", "/docs/protocol/q-id/", "@spec:9", "9. Q-ID names", "Consensus specification: Q-ID names",
           "Consensus Spec Section 9: Q-ID Name State and Operations",
           "Section 9 of the QUBIQOIN consensus specification: name syntax, the record state, REGISTER, UPDATE and RENEW, "
           "the rule for spending a record, fees and the atomic sale.",
           "Names as consensus state: syntax, record, operations, fees."),
         D("spec-rewards", "/docs/protocol/rewards/", "@spec:10", "10. Rewards and supply", "Consensus specification: rewards and supply",
           "Consensus Spec Section 10: Subsidy, Reward Pool, Payouts, Supply",
           "Section 10 of the QUBIQOIN consensus specification: the subsidy formula, the per-block reward procedure with "
           "mul_div, payout selection, reward outputs and the supply invariant.",
           "The subsidy, the reward procedure of every block, reward outputs and the invariant."),
         D("spec-filters", "/docs/protocol/filters/", "@spec:11", "11. Compact block filter", "Consensus specification: compact block filter",
           "Consensus Spec Section 11: Compact Block Filter Construction",
           "Section 11 of the QUBIQOIN consensus specification: the elements of the per-block filter and its Golomb-coded "
           "construction with SipHash-2-4, P = 19 and M = 784,931.",
           "The filter each header commits to, element by element and bit by bit."),
         D("spec-upgrades", "/docs/protocol/upgrades/", "@spec:12", "12. Upgrades", "Consensus specification: upgrades",
           "Consensus Spec Section 12: Upgrades and Signal Bits",
           "Section 12 of the QUBIQOIN consensus specification: signal bits in the header version, activation only by miner "
           "signalling, reserved values that never pass by default, and what existing outputs keep.",
           "How rules can change, and what can never activate a change."),
         D("spec-genesis", "/docs/protocol/genesis/", "@spec:13", "13. Genesis", "Consensus specification: genesis",
           "Consensus Spec Section 13: The 37-Part Genesis Commitment",
           "Section 13 of the QUBIQOIN consensus specification: genesis.prev commits to 37 parts, every numeric consensus "
           "parameter by value and every algorithm by versioned name, and the genesis header.",
           "The genesis block commits to the rules, so a chain with a different rule has a different genesis."),
         D("spec-limits", "/docs/protocol/limits/", "@spec:14", "14. Limits", "Consensus specification: limits summary",
           "Consensus Spec Section 14: Block, Transaction and Policy Limits",
           "Section 14 of the QUBIQOIN consensus specification: the limits frozen at genesis, from the 4 MiB block to the "
           "80-byte DATA payload, and why no signature-operation budget is needed.",
           "Every limit in one table."),
         D("vectors", "/docs/protocol/test-vectors/", "protocol/test-vectors.md", "Test vectors and reference implementation", "Test vectors and the independent reference implementation",
           "QUBIQOIN Test Vectors and Python Reference Implementation",
           "How to use the 16 consensus vector files and the independent Python reference implementation written from the "
           "specification text: layout, format, how to run it and what it does not cover.",
           "A second implementation, written from the text alone, and the vectors both must reproduce."),
         D("tags", "/docs/protocol/domain-tags/", "protocol/domain-tags.md", "Domain tag registry", "Domain tag registry",
           "QUBIQOIN Domain Tag Registry: Every Hash and Signature Tag",
           "Every domain-separation tag of QUBIQOIN in one list: the consensus tags with the section that defines each, the "
           "release and node-identity contexts, and the networking tags.",
           "A tag separates one use of a hash or a signature from every other. Each exists in exactly one place."),
         D("p2p-spec", "/docs/protocol/network-protocol/", "@repo:docs/spec/p2p.md", "Peer-to-peer wire protocol", "Peer-to-peer wire protocol",
           "QUBIQOIN Peer-to-Peer Wire Protocol Specification",
           "The peer-to-peer protocol of QUBIQOIN rendered in full: the hybrid X25519 and ML-KEM-768 handshake, frames, "
           "rekeying, every message type with its bounds, rate limits and the no-remote-control rule.",
           "The bytes on the wire between two DNA. Not consensus, and normative where it defines bytes."),
         D("spec-discovery", "/docs/protocol/peer-discovery/", "@repo:docs/spec/peer-discovery-and-reconnection.md", "Peer discovery and reconnection", "Peer discovery and reconnection",
           "QUBIQOIN Peer Discovery and Reconnection Specification",
           "The peer discovery specification of QUBIQOIN rendered in full: sources of addresses, the peer book with its tried "
           "and new tables, bootstrap order, the connection manager, backoff, local reputation and partition detection.",
           "How a DNA finds and keeps peers without depending on any server the founder runs."),
         D("spec-node-records", "/docs/protocol/node-records/", "@repo:docs/spec/node-records-and-network-map.md", "Node records and network map", "Node records and the network map",
           "QUBIQOIN Node Records and Network Map Specification",
           "The node record specification of QUBIQOIN rendered in full: node identity, signed records, the routing table, "
           "FindNode lookups, verification cost, and the network map that never publishes an address.",
           "Signed records, the lookup that spreads them, and the rule that no address is ever published."),
         D("spec-sync", "/docs/protocol/chain-synchronization/", "@repo:docs/spec/sync.md", "Chain synchronization", "Chain synchronization and branch switching",
           "QUBIQOIN Chain Synchronization: Proof by Headers, Reorgs",
           "The synchronization specification of the QUBIQOIN DNA rendered in full: hash-first download, the side-branch storage "
           "rule, proof of a heavier branch by headers, how a partition heals, the bounds and the scoring of peers.",
           "How a DNA follows the chain of its peers and moves from one branch to another, without believing a peer's claim about work."),
         D("spec-store", "/docs/protocol/store/", "@repo:docs/spec/store.md", "Chain store", "Chain store",
           "QUBIQOIN Chain Store Specification: Tables, Atomicity, Modes",
           "The storage specification of the QUBIQOIN DNA rendered in full: files and tables, one transaction per block, "
           "undo records, fork choice, supply accounting, node modes, corruption handling and crash behaviour.",
           "What a DNA writes to disk, in what order, and what it does when the disk lies."),
         D("spec-mempool", "/docs/protocol/mempool-policy/", "@repo:docs/spec/mempool-policy.md", "Mempool and relay policy", "Mempool and relay policy",
           "QUBIQOIN Mempool and Relay Policy: Fees, Dust, Replacement",
           "The mempool policy of QUBIQOIN rendered in full: the order of checks, minimum relay fee, dust threshold, pool "
           "size and expiry, unconfirmed chains, replacement by fee, relay and fee estimates. Policy, not consensus.",
           "What a DNA relays and keeps before a block decides. None of it changes what a valid block is."),
         D("spec-light", "/docs/protocol/light-client/", "@repo:docs/spec/light-client.md", "Light-client protocol", "Light-client protocol",
           "QUBIQOIN Light-Client Protocol Specification, Version 1",
           "The light-client protocol of QUBIQOIN rendered in full: header verification, checkpoints, the header MMR, sampled "
           "proofs of a tip, compact filters, inclusion proofs, several sources, verification levels and bounds.",
           "What a Light DNA checks itself, what it takes from others, and what is not specified yet."),
         D("spec-wallet-keys", "/docs/protocol/wallet-keys/", "@repo:docs/spec/wallet-keys.md", "Wallet keys", "Wallet keys",
           "QUBIQOIN Wallet Keys: Recovery Phrase, Derivation, Wallet File",
           "The wallet key specification of QUBIQOIN rendered in full: the recovery phrase, hardened-only derivation of both "
           "key components, the gap limit, the wallet file and signed messages that can never be a spend.",
           "From a recovery phrase to key bundles, and why a signed message cannot move coins."),
         D("spec-psqt", "/docs/protocol/psqt/", "@repo:docs/spec/psqt.md", "PSQT", "PSQT: partially signed transactions",
           "PSQT: Partially Signed QUBIQOIN Transaction Format, Version 1",
           "The PSQT specification rendered in full: what a partially signed QUBIQOIN transaction holds, its encoding and "
           "chunks, and the operations create, inspect, sign, combine, finalize and extract.",
           "How several signers, or an offline device, complete one transaction without sharing keys."),
         D("spec-descriptors", "/docs/protocol/descriptors-and-recovery/", "@repo:docs/spec/descriptors-and-recovery.md", "Descriptors and recovery bundle", "Contract descriptors and the recovery bundle",
           "QUBIQOIN Contract Descriptors and the Recovery Bundle",
           "The descriptor specification rendered in full: one text per contract, spend paths, the rules for funding a "
           "contract, and the recovery bundle that must be backed up before coins are sent to a policy.",
           "A recovery phrase does not restore a contract. The descriptor does, and this is its format."),
         D("spec-releases", "/docs/protocol/releases-and-upgrades/", "@repo:docs/spec/releases-and-upgrades.md", "Releases and upgrades", "Releases and upgrades specification",
           "QUBIQOIN Releases and Upgrades Specification",
           "The release specification of QUBIQOIN rendered in full: the release key, the canonical manifest byte by byte, "
           "asset names, verification order, rollback protection, mandatory releases and key rotation.",
           "The normative text behind the Releases and updates collection."),
     ]},
    {"id": "api", "title": "API and integration", "icon": "code",
     "blurb": "REST and JSON-RPC references of the DNA (full node), with recorded examples.",
     "pages": [
         D("api", "/docs/api/", "@api:overview", "API overview", "API reference: DNA (full node) and wallet daemon",
           "QUBIQOIN API Reference: DNA (Full Node) REST and JSON-RPC",
           "The version 1 API contract of the QUBIQOIN DNA (full node) and wallet daemon: conventions, units, errors, "
           "pagination, capabilities, default binds and the relay of name-market messages.",
           "Conventions that hold for every endpoint, rendered from docs/spec/api.md. The specification is a draft."),
         D("api-rest", "/docs/api/rest/", "@api:rest", "REST reference", "REST reference of the DNA (full node)",
           "QUBIQOIN REST API: Every /v1 Endpoint of the DNA (Full Node)",
           "One section per REST endpoint of the QUBIQOIN DNA (full node): chain, addresses, Q-ID names, mining, network and "
           "the swap board routes, with the fields each one returns.",
           "Every /v1 endpoint with its result, grouped as in the API contract."),
         D("api-rpc", "/docs/api/json-rpc/", "@api:rpc", "JSON-RPC reference", "JSON-RPC reference: DNA (full node) and wallet daemon",
           "QUBIQOIN JSON-RPC: Bitcoin-Core-Style DNA and Wallet Methods",
           "One section per JSON-RPC method of the QUBIQOIN DNA (full node) and of the wallet daemon, following Bitcoin Core "
           "names and parameters wherever the meaning is the same.",
           "Every method of POST /rpc and of the loopback-only wallet daemon."),
         D("rest-examples", "/docs/integration/rest-examples/", "@repo:docs/integration/rpc-examples.md#REST", "REST examples", "REST examples: recorded requests and responses",
           "QUBIQOIN REST API Examples Recorded From a Devnet DNA",
           "Requests and responses of every REST endpoint, recorded by a test from a running development-network DNA (full "
           "node): nothing typed by hand, long hex strings and arrays shortened where marked.",
           "Every response on this page is what a development-network DNA (full node) returned to the test that wrote the file."),
         D("rpc-examples", "/docs/integration/rpc-examples/", "@repo:docs/integration/rpc-examples.md#JSON-RPC", "JSON-RPC examples", "JSON-RPC examples: recorded requests and responses",
           "QUBIQOIN JSON-RPC Examples Recorded From a Devnet DNA",
           "Requests and responses of the JSON-RPC methods, recorded by a test from a running development-network DNA (full "
           "node): amounts with exactly eight fractional digits, nothing typed by hand.",
           "Every response on this page is what a development-network DNA (full node) returned to the test that wrote the file."),
     ]},
    {"id": "integrate", "title": "Exchanges and integrators", "icon": "swap",
     "blurb": "From an empty machine to a working deposit and withdrawal loop, with the wallet daemon.",
     "pages": [
         D("int-start", "/docs/integration/", "integrate/zero-to-deposits.md", "From zero to deposits and withdrawals", "Exchanges and integrators: from zero to a deposit and withdrawal loop",
           "Integrate QBQ: Deposits and Withdrawals From Zero, Step by Step",
           "A recorded walk from nothing to a working QBQ deposit and withdrawal loop: a DNA (full node), the wallet daemon, deposit "
           "addresses, confirmations, reorganizations, mining payouts that are not transactions, and signing time.",
           "Every request and response on this page was recorded from the real programs on a development network."),
         D("exchanges", "/docs/integration/exchanges/", "@repo:docs/integration/exchanges.md", "Exchange integration", "Exchange integration: DNA (full node) and wallet daemon RPC",
           "Exchange Integration: DNA (Full Node) RPC for QBQ",
           "The integration guide for exchanges, custodians and payment processors, rendered from the repository: running a "
           "DNA (full node), deposits, reorganizations, withdrawals, fees, cold storage and what is not available yet.",
           "For engineers adding QBQ to an exchange, a payment processor or a custody system."),
         D("int-differences", "/docs/integration/differences-from-bitcoin/", "api/differences-from-bitcoin.md", "Three differences from Bitcoin", "The three differences from Bitcoin an integrator must know",
           "QBQ vs Bitcoin Integration: Three Differences That Matter",
           "For engineers who have integrated a Bitcoin-style coin: QBQ transactions are about 37 kB per input, there is no "
           "coinbase transaction, and signing takes about two seconds per input. What each breaks.",
           "An existing UTXO integration needs few changes. These three are the ones that break assumptions."),
         D("int-amounts", "/docs/integration/amounts-and-confirmations/", "api/amounts-and-confirmations.md", "Amounts and confirmations", "Amounts, precision and confirmations",
           "QBQ Amounts, Precision and Confirmation Guidance",
           "Handling QBQ amounts without loss: integers in qubit on REST, 8-digit decimals on JSON-RPC, never binary floats. "
           "Plus confirmation guidance, marked as guidance, and the one maturity rule consensus fixes.",
           "Money arithmetic and how long to wait. The first is exact; the second is a judgment."),
         D("walletd", "/docs/integration/wallet-daemon/", "@repo:docs/integration/walletd.md", "Wallet daemon", "The wallet daemon: qubiqoin-walletd",
           "qubiqoin-walletd: Wallet Daemon Setup, Methods, Error Codes",
           "The wallet daemon for exchanges rendered from the repository: setup, configuration, cookie authentication, amounts, every "
           "JSON-RPC method, error codes, latency, deposits and reorganizations, locking, backup, hot and cold storage.",
           "One daemon, one wallet, Bitcoin Core's method names. Locked by default, loopback only."),
         D("walletd-examples", "/docs/integration/wallet-daemon-examples/", "@repo:docs/integration/walletd-rpc-examples.md", "Wallet daemon examples", "Wallet daemon examples: recorded requests and responses",
           "qubiqoin-walletd JSON-RPC Examples Recorded on a Devnet",
           "Request and response pairs of every wallet daemon method, recorded by its test suite from a running daemon on a "
           "development network: unlock, addresses, deposits, balances, fees, sending, locking, PSQT, names, errors.",
           "Written by the daemon's tests while they ran. Amounts keep their eight fractional digits."),
         D("exchange-sim", "/docs/integration/exchange-simulation/", "@repo:docs/evidence/exchange-simulation.md", "Exchange simulation", "Evidence: an exchange simulated against a real devnet",
           "QBQ Exchange Simulation: Deposits, Withdrawals, a Reorg",
           "The record of the exchange simulator run against real programs on a development network: five users, deposits credited at "
           "two confirmations, withdrawals with 1, 2 and 5 inputs, and a reorganization with a double spend that is reversed.",
           "A scripted exchange, its own ledger, and a reorganization that takes two credited deposits away again."),
     ]},
    {"id": "releases", "title": "Releases and updates", "icon": "download",
     "blurb": "How a release is signed, verified and protected against rollback.",
     "pages": [
         D("rel", "/docs/releases/", "releases/how-updates-are-verified.md", "How updates are verified", "How updates are verified",
           "How QUBIQOIN Updates Are Verified: Signature First, Then Parse",
           "The seven verification steps of a QUBIQOIN release: both signature components over the exact manifest bytes "
           "before anything is interpreted, then network, version, sequence and platform, plus rollback protection.",
           "The updater believes nothing a server says until two signatures have verified against a key compiled into it."),
         D("rel-manifest", "/docs/releases/manifest/", "releases/manifest.md", "Manifest format", "The release manifest format",
           "QUBIQOIN Release Manifest Format: Canonical Binary Encoding",
           "The canonical binary release manifest of QUBIQOIN field by field: magic, network, version, sequence, assets with "
           "SHA-256 and SHA3-256, the rules a manifest must satisfy and a 185-byte example.",
           "One valid byte string per release. The parser accepts only that string."),
         D("rel-key", "/docs/releases/release-key/", "releases/release-key.md", "The release key", "What the release key can and cannot do",
           "The QUBIQOIN Release Key: What It Can and Cannot Do",
           "The release signing key is the one privileged key in the project. It can ship code to wallets with automatic "
           "updates on. It cannot change consensus, create coins or move anyone's coins.",
           "There is no admin key in consensus. There is one key outside it, and this page describes it without softening."),
         D("rel-verify", "/docs/releases/verify-a-download/", "releases/verify-a-download.md", "Verify a download by hand", "Verifying a download by hand",
           "Verify a QUBIQOIN Download by Hand: Signature and Checksums",
           "Checking a QUBIQOIN release yourself: compare the key fingerprint, verify the manifest signature with "
           "qubiqoin-release, then check each file's length, SHA-256 and SHA3-256.",
           "Three checks, in this order: the key, the manifest, the file."),
         D("rel-rotation", "/docs/releases/key-rotation/", "releases/key-rotation.md", "Key rotation design", "Key rotation: the design, and a lost or stolen key",
           "QUBIQOIN Release Key Rotation Design and Key Loss",
           "Key records signed by the offline root key replace or revoke the release key: what that covers, what it cannot "
           "do for a wallet that never sees the record, and what happens if the root key is lost or stolen.",
           "A stolen release key can be retired. A stolen root key cannot be recovered by any record."),
     ]},
    {"id": "security", "title": "Security and audits", "icon": "lock",
     "blurb": "Threat model, review status, inherited findings and reporting.",
     "pages": [
         D("sec-threat", "/docs/security/threat-model/", "security/threat-model.md", "Threat model", "Threat model summary",
           "QUBIQOIN Threat Model: Attackers, Assets and Defences",
           "A summary of who can attack QUBIQOIN and what stops them: forged spends, hidden inflation, chain rewrites, eclipse "
           "attempts, malicious updates and stolen keys, with the defences that exist and the gaps.",
           "For each kind of attacker: what they want, what stands in the way, and what does not."),
         D("sec-review", "/docs/security/review-status/", "security/review-status.md", "Review status", "Review status: internally reviewed, not independently audited",
           "QUBIQOIN Review Status: Internal Tests, No Independent Audit",
           "What has been checked in QUBIQOIN and by whom: two implementations that agree on 16 vector files, negative tests "
           "through mined blocks, CI on two systems. And what has not: no independent audit.",
           "Internally reviewed, not independently audited. This page says what the first half of that sentence contains."),
         D("sec-findings", "/docs/security/inherited-findings/", "security/inherited-findings.md", "Inherited findings", "Known findings inherited from the reference",
           "Known Findings Inherited From Genoryn Krypton and Their Status",
           "Every finding observed in the upstream project at the pinned baseline, with QUBIQOIN's decision: the two reward "
           "findings that remain open, the protocol weaknesses that were fixed, and arithmetic kept exactly.",
           "What was found in the code QUBIQOIN is derived from, and what was decided about each item."),
         D("sec-internal", "/docs/security/internal-findings/", "@repo:docs/audit/2026-12-04-internal-findings.md", "Internal findings, 2026-12-04", "Internal findings of 2026-12-04: QBQ-N-1 and QBQ-N-2",
           "QUBIQOIN Internal Findings QBQ-N-1 and QBQ-N-2, With Fixes",
           "Two defects the project found in its own DNA software by testing, rendered from the repository: a partition that did not "
           "heal (critical, fixed) and an advertised address that kept changing (low, fixed), with causes, fixes and tests.",
           "Found by the project's own long test run, not by an outside audit. What was wrong, why, what changed and what the tests measure."),
         D("sec-report", "/docs/security/reporting/", "security/reporting.md", "Reporting and safety", "How to report, and never share your phrase",
           "Report a QUBIQOIN Vulnerability; Never Share Your Phrase",
           "How to report a security problem in QUBIQOIN privately through a GitHub advisory, what to include, what is "
           "critical, and the rule that no maintainer ever asks for a recovery phrase or wallet file.",
           "Report privately. And treat anyone who asks for your recovery phrase as a thief."),
     ]},
    {"id": "dev", "title": "Developers", "icon": "terminal",
     "blurb": "Repository layout, building, testing, contributing and licences.",
     "pages": [
         D("dev-repo", "/docs/developers/repository/", "dev/repository.md", "Repository layout", "Repository layout",
           "QUBIQOIN Repository Layout: Crates, Apps, Tools and Docs",
           "A map of the QUBIQOIN repository: the Rust crates for cryptography, proof of work, consensus, storage and "
           "networking, the applications, the tools and the documents, with what each contains.",
           "Where everything is, and which parts are still being added."),
         D("dev-build", "/docs/developers/build-and-test/", "dev/build-and-test.md", "Build and test", "Building from source and running the tests",
           "Build QUBIQOIN From Source and Run the Tests (Rust 1.98.0)",
           "Building QUBIQOIN with the pinned Rust toolchain 1.98.0 and running exactly what CI runs: cargo test in release "
           "mode on Windows and Linux, the Python reference implementation and the vector check.",
           "The commands below are the ones continuous integration runs. Nothing else is claimed to pass."),
         D("dev-contrib", "/docs/developers/contributing/", "dev/contributing.md", "Contribution rules", "Contribution rules",
           "Contributing to QUBIQOIN: Rules for Code, Specs and Secrets",
           "The rules for contributing to QUBIQOIN: specification before code, tests that can fail, no secrets in the "
           "repository, status words that mean something, and how consensus changes are decided.",
           "A small set of rules that keep the repository honest."),
         D("dev-licence", "/docs/developers/licensing/", "dev/licensing.md", "Licensing", "Licensing and third-party code",
           "QUBIQOIN Licensing: MIT OR Apache-2.0 and Third-Party Code",
           "QUBIQOIN is licensed under MIT OR Apache-2.0 with the upstream copyright retained. What that permits, the font "
           "licences, the third-party crates and what the names and logos are not covered by.",
           "Two licences, at your option, and the notices that must travel with the code."),
     ]},
    {"id": "project", "title": "Project", "icon": "landmark",
     "blurb": "Who started QUBIQOIN, what it is derived from, brand and community.",
     "pages": [
         D("proj-about", "/docs/project/about/", "project/about.md", "About and founder", "About the project and its founder",
           "About the QUBIQOIN Project and Its Founder Zarazi Sokani",
           "QUBIQOIN was founded by Zarazi Sokani. What a founder does and does not control in a protocol with no admin key, no "
           "premine and no founder allocation, and how decisions are recorded.",
           "A founder is not an owner. This page separates the two."),
         D("proj-derivation", "/docs/project/derivation/", "project/derivation.md", "Derivation from Genoryn Krypton", "Derivation from Genoryn Krypton",
           "QUBIQOIN Derivation Map: What Came From Genoryn Krypton",
           "QUBIQOIN is derived from Genoryn Krypton at a pinned commit. Part by part: what was kept, adapted, replaced, "
           "removed and added, and what the upstream project never had.",
           "Kept, adapted, replaced, removed, new: one verdict for every part of the upstream project."),
         D("proj-brand", "/docs/project/brand-and-community/", "project/brand-and-community.md", "Brand and community", "Brand and community",
           "QUBIQOIN Brand Assets, Design System and Official Channels",
           "The QUBIQOIN mark and its construction, the shared design tokens with measured contrast, where to download the "
           "brand kit, and the only official channels: the repository, issues and security advisories.",
           "The mark, the design system behind these pages, and where the project can really be reached."),
         D("install", "/docs/install/", "@stub", "Install", "Install QUBIQOIN",
           "Install QUBIQOIN on Windows, Linux and Hive OS",
           "Step-by-step installation of the QUBIQOIN wallet, miner and DNA. " + STUB_NOTE,
           "Installation steps depend on the exact files of a release, so they are written against one.", stub=True),
         D("linux-docker", "/docs/install/linux-packages-and-docker/", "@stub", "Linux packages and Docker", "Linux packages and Docker",
           "QUBIQOIN on Linux: Packages and Docker Image",
           "The .deb package, the archive, the Hive OS package and the Docker image of QUBIQOIN for Linux. " + STUB_NOTE,
           "Packages and an image are being built and checked; a guide is published with files that exist and are signed.", stub=True),
     ]},
]

# Where a stub sends its readers today: (label, site, path).
STUB_RELATED = {
    "doc-install": [("Download", "org", "/download/"), ("Building from source", "org", "/docs/developers/build-and-test/"), ("Run a Full DNA (full node)", "org", "/docs/dna/run-a-full-dna/"), ("Verifying a download by hand", "org", "/docs/releases/verify-a-download/")],
    "doc-wallet-handbook": [("Wallet", "org", "/wallet/"), ("The command-line wallet", "org", "/docs/wallets/command-line-wallet/"), ("Sending to a name safely", "org", "/docs/q-id/sending-to-a-name/")],
    "doc-linux-docker": [("Run a Full DNA (full node)", "org", "/docs/dna/run-a-full-dna/"), ("Run the miner", "org", "/docs/mining/run-the-miner/"), ("Building from source", "org", "/docs/developers/build-and-test/")],
}


def all_pages():
    return [(c, p) for c in COLLECTIONS for p in c["pages"]]


def collection_of(key):
    for c in COLLECTIONS:
        if any(p["key"] == key for p in c["pages"]):
            return c
    return None


def reading_order():
    """Real pages in sidebar order: the sequence that previous and next follow."""
    return [p for _, p in all_pages() if not p["stub"]]


def source_url(page):
    """Where the page's text lives in the repository: (label, url)."""
    src = page["src"]
    if src.startswith("@spec:") or src == "@protocol-index":
        return "Source on GitHub", REPO_BLOB + "docs/spec/consensus-v1.md"
    if src.startswith("@api:"):
        return "Source on GitHub", REPO_BLOB + "docs/spec/api.md"
    if src.startswith("@repo:"):
        return "Source on GitHub", REPO_BLOB + src[6:].split("#")[0]
    if src == "@stub":
        return "Page map on GitHub", REPO_BLOB + "website/docsmap.py"
    return "Edit this page on GitHub", REPO_EDIT + "website/docs/" + src
