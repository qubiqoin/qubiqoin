"""Questions and answers of /faq/ on qubiqoin.com. build.py renders them and seo.py mirrors the
same text in the FAQPage JSON-LD, so the page and its metadata never differ.

Answers may contain links. {{com}} and {{org}} are replaced by build.py. An answer given as a
dict has one text for before launch and one for after it.
"""

GROUPS = [
    ("status", "Status today", [
        ("Has the QUBIQOIN Network launched?", {
            "prelaunch": "Not yet. The QUBIQOIN Network has not launched: no QBQ exists, and nothing can be mined, bought or sold. "
                         "Until a DNA answers, every live figure on these sites reads &ldquo;Network data unavailable&rdquo; instead of a number.",
            "launched": "Yes. Live figures are on the <a href=\"{{com}}/network/\">network page</a> and in the <a href=\"{{com}}/explorer/\">explorer</a>."}),
        ("Can I trade QBQ for Bitcoin here?",
         "No. Quick Swap on the web and Windows only finds whole quotes for inspection. The <a href=\"{{com}}/exchange/\">Exchanger</a> "
         "shows QBQ/BTC quotes backed by existing time locks. Windows can reserve two opposite quotes with "
         "identical totals. This closes the listings without a payment. Chrome and the web can only inspect the quotes."),
        ("Why can an earlier price candle change?",
         "Exchanger groups currently open offers by the time each was placed. When a quote closes or its checks "
         "expire, it leaves the chart. The dollar view uses today’s conversion across all candles. These are proposed prices. "
         "No completed trades contribute to the chart."),
        ("Why does my wallet balance not appear as a quote?",
         "A quote requires a specific unspent, time-locked output with six confirmations. A seller needs QBQ locked "
         "for at least 49 days from listing. A buyer needs a Bitcoin lock that outlasts the quote. On Windows, use Review lock to see the fees and earliest return. "
         "Confirm funding only after saving the return file. There is no cross-chain settlement. See the <a href=\"{{org}}/docs/wallet-handbook/\">wallet guide</a>."),
        ("Why did a quote disappear?",
         "It may have expired, been cancelled or been reserved with another quote. The public relay also hides "
         "quotes when checks are stale or unavailable. It uses a local QBQ node and compares Bitcoin data from "
         "Blockstream and mempool.space. A missing quote does not prove a payment or an unlock."),
        ("Does closing a listing refund my money?",
         "No. Closing a V2 quote leaves its original lock unchanged. Earlier V1 requests and matches never locked "
         "funds. The original participants can still cancel those requests in Windows or Chrome before expiry. "
         "Never send money to complete a match or obtain a refund."),
        ("What does QBQ’s 1,000-year goal mean?",
         "The goal is for future generations to be able to verify a payment made today. "
         "Developers can use the public specification and test cases to check new implementations. "
         "Continuity depends on people maintaining the network, preserving blocks and coordinating upgrades. "
         'Read about <a href="{{com}}/why-qubiqoin/#long-term">the long-term plan and its limits</a>.'),
        ("Has QUBIQOIN been audited?",
         "No independent audit has been done. The status is: internally reviewed, not independently audited. "
         "Read the <a href=\"{{org}}/security/\">security page</a> before you trust the software with value."),
        ("Where do I download the wallet?",
         "Use the <a href=\"{{org}}/download/\">download page</a> to check the signed Windows and Linux packages. "
         "Android and Chrome have separate downloads and verification steps."),
    ]),
    ("basics", "The basics", [
        ("What is QUBIQOIN?",
         "QUBIQOIN, ticker QBQ, is a mineable, transparent, post-quantum cryptocurrency with its own network, the QUBIQOIN Network. "
         "Every spend must carry two post-quantum signatures, and both are checked by consensus."),
        ("What is a qubit?",
         "The smallest unit of QBQ. 1 QBQ = 100,000,000 qubit. Every amount on chain is a whole number of qubit."),
        ("Is QUBIQOIN a fork of Bitcoin, or a token on another chain?",
         "Neither. It is its own chain with its own network. Its monetary pattern (a cap and halvings) follows Bitcoin's, and its code is "
         "derived from the open-source project Genoryn Krypton; see <a href=\"{{com}}/about/\">About</a>."),
        ("Who started QUBIQOIN, and who controls it?",
         "QUBIQOIN was founded by Zarazi Sokani. The protocol has no admin key: no key can mint, freeze, confiscate or reverse, and no key "
         "can activate a rule change. A change activates only when miners signal for it."),
        ("Is it open source?",
         "Yes, under MIT OR Apache-2.0. The source is at <a href=\"https://github.com/qubiqoin/qubiqoin\">github.com/qubiqoin/qubiqoin</a>."),
        ("Does QUBIQOIN have tokens, NFTs or smart contracts?",
         "No. There is one coin, QBQ. Contracts are Bitcoin-style only: payment, multisig, timelock, hash timelock, inheritance and escrow. "
         "Q-ID names are records in consensus, not tokens. See <a href=\"{{org}}/docs/contracts/\">Contracts</a>."),
    ]),
    ("post-quantum", "Post-quantum signatures", [
        ("What makes QUBIQOIN a post-quantum cryptocurrency?",
         "Spending is authorised by PQ-DUAL-v1: an ML-DSA-87 signature (FIPS 204) and an SLH-DSA-SHAKE-256s signature (FIPS 205) over the "
         "same message. Consensus requires both on every spend. There is no single-signature fallback and no elliptic-curve signature."),
        ("Why two signatures instead of one?",
         "They rest on different mathematics: ML-DSA on lattices, SLH-DSA on hash functions. Because a spend needs both, a break of one "
         "family alone does not unlock funds."),
        ("Does that make QBQ safe from quantum computers for good?",
         "Nobody can promise that. Both algorithms are NIST standards designed to resist the known quantum attacks, but neither is proven "
         "secure, implementations can contain mistakes, and QUBIQOIN is internally reviewed, not independently audited."),
        ("What do two post-quantum signatures cost?",
         "Size and time. A single-signer input is about 37 kB, so at most 113 such inputs fit in a 4 MiB block. Signing one input takes "
         "about 2 seconds; verifying one takes about 2.3 to 4 milliseconds. These are measurements on two machines, "
         "described in <a href=\"{{org}}/docs/post-quantum-security/\">the security model</a>."),
        ("Would the signatures protect bitcoin in an atomic swap?",
         "No. Bitcoin uses its own rules and signatures. PQ-DUAL-v1 protects the QBQ side only. "
         "Swap contracts are restricted to QBQ devnet and Bitcoin regtest."),
        ("Does mining depend on these signatures?",
         "No. Mining is proof of work with KryptoHash. There is no coinbase transaction and no miner signature; rewards are outputs "
         "created by consensus, and spending them later needs both signatures like any other spend."),
    ]),
    ("ledger", "A public ledger", [
        ("Is QUBIQOIN private?",
         "No. QUBIQOIN is a transparent chain: amounts, addresses and the links between transactions are public and permanent. "
         "Anyone can read them in the <a href=\"{{com}}/explorer/\">explorer</a>. Do not use it expecting hidden amounts."),
        ("What can someone see about an address?",
         "Its balance, every payment in and out, its mining credits and payouts, and any Q-ID name it owns. An address is not a "
         "person: one person can use many addresses."),
    ]),
    ("mining", "Mining", [
        ("How do I mine QBQ?", {
            "prelaunch": "You cannot yet: the network has not launched. The plan is three steps: download the wallet, create and back up "
                         "your wallet, start mining on your CPU or GPU from the wallet. The exact steps are published with the first release. "
                         "See <a href=\"{{com}}/mining/\">Mining</a>.",
            "launched": "Download the wallet, create and back up your wallet, then start mining on your CPU or GPU from the wallet. "
                        "See <a href=\"{{com}}/mining/\">Mining</a> and <a href=\"{{org}}/start/\">Get started</a>."}),
        ("Do I need a mining pool?",
         "The protocol does not require one. Each block adds its subsidy and fees to a reward pool held by consensus, and miners are "
         "credited for the shares they submit. Rewards are proportional when miners follow the reference software; see the "
         "<a href=\"{{org}}/docs/mining/reward-economics/\">measured exceptions</a>."),
        ("Are mining rewards always proportional to hashrate?",
         "No. They are proportional when every miner runs the reference software. The project measured its reward rules by simulation "
         "and changed one constant because of the result: the share inclusion window is {{spec:share_window}} blocks. With the upstream {{spec:share_window_upstream}}-block window "
         "a miner running modified software could earn about {{spec:measured_timing_upstream_pct}} percent more than its share; with {{spec:share_window}} blocks the best "
         "strategy found earns about {{spec:measured_timing_pct}} percent more. That figure is a lower bound from simulation, not measured on a live "
         "network. The short window has a price: a miner whose connection lags by {{spec:measured_slow_link_seconds}} seconds loses about {{spec:measured_slow_link_loss_pct}} "
         "percent. See "
         "<a href=\"{{org}}/docs/mining/reward-economics/\">measured reward economics</a>."),
        ("When are mining rewards paid?",
         "A payout becomes eligible 360 blocks after an account's first credit. Eligible accounts are paid oldest first, at most 64 per "
         "block, and a paid reward can be spent after 100 more blocks. Those are eligibility and maturity rules, not a promise of a "
         "payment every six hours. See <a href=\"{{org}}/docs/mining/how-rewards-work/\">how rewards work</a>."),
        ("How much QBQ will I mine?",
         "Nobody can tell you in advance. The <a href=\"{{com}}/mining/#calculator\">calculator</a> shows an expected amount and a range "
         "from a Poisson model of shares. Mining is probabilistic, electricity costs money, and nothing here says mining pays."),
        ("Which hardware can mine?",
         "CPUs and GPUs. No table of device hashrates is published until figures have been measured and their source can be named."),
    ]),
    ("supply", "Supply", [
        ("How many QBQ will ever exist?",
         "The nominal cap is 21,000,000 QBQ. The exact total the schedule issues is 20,999,999.727 QBQ: 5 QBQ per block, halving every "
         "2,100,000 blocks, with a 60-second block target. See <a href=\"{{org}}/docs/monetary-policy/\">Monetary policy</a>."),
        ("Is there a premine or a founder allocation?",
         "No. The genesis block creates no coins, and there is no premine, no founder allocation and no developer tax. "
         "Every QBQ is issued by the block schedule to miners."),
    ]),
    ("q-id", "Q-ID names", [
        ("What is a Q-ID?",
         "A readable name such as <code>alex.q</code> that resolves to an address. Names are records in consensus, owned by a key and "
         "changed only with that key's two signatures. See <a href=\"{{com}}/q-id/\">Q-ID</a>."),
        ("What does a name cost?",
         "Registering or renewing costs 50 QBQ for a 3-character name, 10 QBQ for 4 characters and 1 QBQ for 5 or more. The fee goes to "
         "the mining reward pool; Q-ID creates no coins. On mainnet, names open at block 1,440."),
    ]),
    ("dna", "DNA and software", [
        ("What is a DNA?",
         "DNA is what QUBIQOIN Network calls a node. A Full DNA verifies every block, a Light DNA verifies headers and proofs, and a "
         "Seed DNA helps new DNA find peers. See <a href=\"{{org}}/docs/dna/\">DNA types</a>."),
        ("Which systems are supported?",
         "QBQ has a Windows desktop wallet, an Android light wallet and a Chrome extension. Linux packages provide the DNA "
         "and the miner. Hive OS has a separate miner package. There is no macOS, iOS or Linux desktop wallet download."),
    ]),
    ("trust", "Trust and safety", [
        ("Is QBQ an investment?",
         "Nothing on these sites is investment advice, and nothing here predicts a price. Mining or holding QBQ is not a promise of value."),
        ("How do I report a security problem?",
         "Privately, through a <a href=\"https://github.com/qubiqoin/qubiqoin/security/advisories/new\">GitHub security advisory</a>. "
         "No maintainer will ever ask for your recovery phrase, password or wallet file."),
        ("Do these websites track me?",
         "The sites use no analytics. Signing in to Talks sets a session cookie. Posts in Talks and blockchain records are public. "
         "See <a href=\"{{org}}/privacy/\">Privacy</a>."),
    ]),
]


def groups(launched, both=False):
    """GROUPS with each answer resolved for the build's launch state. With both=True an answer
    that depends on the launch state carries both texts, the launched one hidden until the API
    answers (see Build.fill in build.py)."""
    def answer(a):
        if not isinstance(a, dict):
            return a
        if both:
            return f'<span class="when-pre">{a["prelaunch"]}</span><span class="when-live">{a["launched"]}</span>'
        return a["launched" if launched else "prelaunch"]

    return [(gid, title, [(q, answer(a)) for q, a in pairs]) for gid, title, pairs in GROUPS]
