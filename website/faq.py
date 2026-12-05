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
        ("Is QBQ listed on an exchange?",
         "No. QBQ is not listed on any exchange, and these sites announce no listing and show no price. New QBQ comes only from mining. "
         "There is no market and no swap service, on these sites or in the wallet."),
        ("Has QUBIQOIN been audited?",
         "No independent audit has been done. The status is: internally reviewed, not independently audited. "
         "Read the <a href=\"{{org}}/security/\">security page</a> before you trust the software with value."),
        ("Where do I download the wallet?",
         "Only from the <a href=\"{{org}}/download/\">download page</a>, which lists files from the release manifest with their checksums. "
         "When no release has been published, that page says so and offers no file."),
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
         "No. The protocol has a hash time-locked contract that could take part in an atomic swap with bitcoin, but no released program "
         "carries out a swap. In any such swap the bitcoin would be protected by Bitcoin's own rules and signatures; PQ-DUAL-v1 protects "
         "the QBQ side only."),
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
         "The desktop wallet runs on Windows. Linux gets the DNA and the miner, and Hive OS a miner package for mining rigs. Desktop "
         "wallets for Linux and macOS are planned, with no date. iOS: coming soon. There is no download for any of them today."),
    ]),
    ("trust", "Trust and safety", [
        ("Is QBQ an investment?",
         "Nothing on these sites is investment advice, and nothing here predicts a price. Mining or holding QBQ is not a promise of value."),
        ("How do I report a security problem?",
         "Privately, through a <a href=\"https://github.com/qubiqoin/qubiqoin/security/advisories/new\">GitHub security advisory</a>. "
         "No maintainer will ever ask for your recovery phrase, password or wallet file."),
        ("Do these websites track me?",
         "No. They set no cookies and use no analytics. See <a href=\"{{org}}/privacy/\">Privacy</a>, which also explains that the "
         "blockchain itself is public."),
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
