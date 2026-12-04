"""The page map of both QUBIQOIN sites. ONE place defines, for every page: the site it
belongs to (com or org), its path, title, meta description, sitemap priority and JSON-LD type.

build.py renders the pages, seo.py writes their metadata, check.py verifies them.

Fields
  site      "com" (https://qubiqoin.com) or "org" (https://qubiqoin.org)
  key       unique within the site; also <body data-page="...">
  path      clean URL with a trailing slash ("/mining/" is written as mining/index.html)
  src       source file under website/pages/ (HTML body) or website/docs/ (Markdown)
  title     <title>, unique across both sites
  desc      meta description, unique across both sites
  priority  sitemap priority
  freq      sitemap changefreq
  ld        JSON-LD type of the page itself (Organization, WebSite and BreadcrumbList are
            added to every page by seo.py)
  crumb     breadcrumb name (and the name used in menus and indexes)
  nav       which header item is marked current
  scripts   ES modules from website/shared/ the page loads besides site.js
  h1        only for Markdown and stub pages: the page's single H1
  stub      True for a guide that cannot be accurate before the first release. A stub says so,
            is marked noindex and is left out of sitemap.xml and llms.txt.
  hidden    True for the 404 page: no sitemap entry, noindex.
"""

SITES = {
    "com": {"url": "https://qubiqoin.com", "name": "QUBIQOIN", "tagline": "Open money. Built to endure."},
    "org": {"url": "https://qubiqoin.org", "name": "QUBIQOIN Software", "tagline": "Wallet, miner, DNA and documentation."},
}

REPO = "https://github.com/qubiqoin/qubiqoin"
UPSTREAM = "https://github.com/genoryn/genoryn"
FOUNDER = "Zarazi Sokani"


def P(site, key, path, src, title, desc, priority="0.5", freq="monthly", ld="WebPage", crumb=None, nav=None,
      scripts=(), h1=None, stub=False, hidden=False, lead=None):
    return {"site": site, "key": key, "path": path, "src": src, "title": title, "desc": desc, "priority": priority,
            "freq": freq, "ld": ld, "crumb": crumb or title, "nav": nav, "scripts": list(scripts), "h1": h1,
            "stub": stub, "hidden": hidden, "lead": lead}


STUB_NOTE = "This guide is published with the first release."

PAGES = [
    # ------------------------------------------------------------------ qubiqoin.com
    P("com", "home", "/", "com/home.html",
      "QUBIQOIN (QBQ): Mineable Post-Quantum Cryptocurrency",
      "QUBIQOIN (QBQ) is a transparent, quantum-resistant coin with its own network. Two post-quantum signatures "
      "on every spend, CPU and GPU mining, fair launch, no premine.",
      "1.0", "daily", "WebPage", "Home", None, ["price.js"]),
    P("com", "explorer", "/explorer/", "com/explorer.html",
      "QUBIQOIN Explorer: Blocks, Transactions, Addresses, Q-ID",
      "Search the QUBIQOIN Network by block height, hash, transaction id, address or name.q. Public amounts, "
      "mining payouts, rich list, distribution and network security status.",
      "0.8", "always", "WebPage", "Explorer", "explorer", ["explorer.js"]),
    P("com", "market", "/market/", "com/market.html",
      "QBQ Market: BTC/QBQ Reference Price and Q-ID Names",
      "The internal QUBIQOIN market: a BTC/QBQ reference price built only from verified atomic swaps, best bid "
      "and ask labelled as such, and the Q-ID name market. No custody.",
      "0.8", "always", "WebPage", "Market", "market", ["price.js", "market.js"]),
    P("com", "swap", "/swap/", "com/swap.html",
      "Swap Bitcoin and QBQ: Atomic Swaps From Your Own Wallet",
      "How BTC/QBQ atomic swaps work: hash time-locked contracts on both chains, no custodian, signed in the "
      "QUBIQOIN wallet. What post-quantum signatures cover, and where Bitcoin's own rules apply.",
      "0.7", "monthly", "WebPage", "Swap", "market"),
    P("com", "network", "/network/", "com/network.html",
      "QUBIQOIN Network Status and DNA Map (Node Map)",
      "Health of the QUBIQOIN Network as one observer sees it: hashrate, block time, concentration of work, "
      "reorganisations, software versions and a map of DNA (nodes). No IP addresses.",
      "0.8", "always", "WebPage", "Network", "network", ["network.js"]),
    P("com", "mining", "/mining/", "com/mining.html",
      "How to Mine QBQ: CPU and GPU Mining Calculator",
      "How to mine QBQ on a CPU or GPU with KryptoHash, without a mandatory pool. A calculator with a stated "
      "uncertainty range, electricity cost and the payout stages: eligibility, queue, maturity.",
      "0.9", "weekly", "WebPage", "Mining", "mining", ["price.js", "calc-ui.js"]),
    P("com", "post-quantum", "/post-quantum/", "com/post-quantum.html",
      "Post-Quantum Security: ML-DSA and SLH-DSA on Every Spend",
      "PQ-DUAL-v1 requires two NIST-standardised signatures on every QUBIQOIN spend: ML-DSA-87 (FIPS 204) and "
      "SLH-DSA-SHAKE-256s (FIPS 205). What that protects, what it costs, what it does not cover.",
      "0.9", "monthly", "Article", "Post-quantum security"),
    P("com", "why", "/why-qubiqoin/", "com/why-qubiqoin.html",
      "Why QUBIQOIN: A Quantum-Resistant Coin and Its Trade-Offs",
      "What QUBIQOIN chooses and what it gives up: quantum-safe crypto signatures as a consensus rule, a "
      "transparent ledger, a fair launch with no premine, large transactions and modest throughput.",
      "0.8", "monthly", "Article", "Why QUBIQOIN"),
    P("com", "q-id", "/q-id/", "com/q-id.html",
      "Q-ID: Readable Names Like alex.q for QUBIQOIN Addresses",
      "Q-ID gives a QUBIQOIN address a readable name such as alex.q. Names are consensus records owned by a "
      "key: registered by commit and reveal, renewed, transferred or sold atomically. Look a name up.",
      "0.7", "weekly", "WebPage", "Q-ID", None, ["qid.js"]),
    P("com", "about", "/about/", "com/about.html",
      "About QUBIQOIN: Founder, Derivation and Licences",
      "Who started QUBIQOIN, what it is derived from, how it is licensed and what nobody controls. Founder: "
      "Zarazi Sokani. Derived from Genoryn Krypton. MIT OR Apache-2.0.",
      "0.6", "monthly", "AboutPage", "About"),
    P("com", "faq", "/faq/", "com/faq.html",
      "QUBIQOIN FAQ: Signatures, Mining, Supply, Q-ID, Status",
      "Direct answers about QUBIQOIN (QBQ): launch status, the two post-quantum signatures, what is public on "
      "chain, how to mine QBQ, supply and halving, Q-ID names, swaps and review status.",
      "0.8", "weekly", "FAQPage", "FAQ"),
    P("com", "brand", "/brand/", "com/brand.html",
      "QUBIQOIN Brand: Logo Downloads and Usage Rules",
      "Download the QUBIQOIN mark, wordmark and lockups as SVG and PNG, and read the short rules for using "
      "them: colours, clear space, and what the logo must not imply.",
      "0.4", "monthly", "WebPage", "Brand"),
    P("com", "404", "/404.html", "com/404.html",
      "Page Not Found on qubiqoin.com",
      "This address does not exist on qubiqoin.com. Start again from the home page, the explorer or the documentation.",
      hidden=True, crumb="Not found"),

    # ------------------------------------------------------------------ qubiqoin.org
    P("org", "home", "/", "org/home.html",
      "QUBIQOIN Wallet and Software: Download, Mine, Run a DNA",
      "Software for the QUBIQOIN Network: the desktop wallet with a built-in CPU and GPU miner, the DNA (full "
      "node) and the documentation. Open source under MIT OR Apache-2.0.",
      "1.0", "daily", "WebPage", "Home", None, ["price.js"]),
    P("org", "wallet", "/wallet/", "org/wallet.html",
      "QUBIQOIN Wallet: Post-Quantum Desktop Wallet With a Miner",
      "The QUBIQOIN desktop wallet: your keys on your device, two post-quantum signatures on every spend, a "
      "built-in miner, Q-ID names and an optional DNA. Windows and Linux.",
      "0.9", "weekly", "SoftwareApplication", "Wallet", "wallet"),
    P("org", "download", "/download/", "org/download.html",
      "Download QUBIQOIN for Windows, Linux and Hive OS",
      "Official QUBIQOIN downloads for Windows, Linux and Hive OS, listed only from the release manifest with "
      "a SHA-256 checksum for every file. macOS and iOS: coming soon.",
      "0.9", "weekly", "SoftwareApplication", "Download", "download"),
    P("org", "start", "/start/", "org/start.html",
      "Get Started With QUBIQOIN: Wallet, Backup, Mining",
      "A guided start in three steps: download the wallet, create and back up your wallet, start mining. "
      "What each step involves and what to check before you trust it with value.",
      "0.8", "weekly", "WebPage", "Get started", "wallet"),
    P("org", "docs", "/docs/", "org/docs.html",
      "QUBIQOIN Documentation: Protocol, Mining, Q-ID, API",
      "Documentation of the QUBIQOIN Network: post-quantum security, monetary policy, mining rewards, Q-ID, "
      "contracts, DNA types, exchange integration and the API reference.",
      "0.8", "weekly", "CollectionPage", "Documentation", "docs"),
    P("org", "doc-start-here", "/docs/start-here/", "start-here.md",
      "Start Here: What QUBIQOIN Is and How It Works",
      "A short technical introduction to QUBIQOIN: a transparent UTXO chain, two post-quantum signatures on "
      "every spend, proof-of-work mining with proportional rewards, and Q-ID names.",
      "0.8", "monthly", "TechArticle", "Start here", "docs", h1="Start here",
      lead="What QUBIQOIN is, in the order you need it: the coin, the ledger, the signatures, mining, names and the software."),
    P("org", "doc-pq", "/docs/post-quantum-security/", "post-quantum-security.md",
      "PQ-DUAL-v1: The Post-Quantum Security Model of QUBIQOIN",
      "PQ-DUAL-v1 exactly: ML-DSA-87 and SLH-DSA-SHAKE-256s over one message, both required by consensus. "
      "Sizes, measured costs, what is protected, what is not, and the Bitcoin-swap boundary.",
      "0.8", "monthly", "TechArticle", "Post-quantum security", "docs", h1="Post-quantum security: PQ-DUAL-v1",
      lead="The authorization rule for every QUBIQOIN spend, stated exactly, with what it protects and what it does not."),
    P("org", "doc-monetary", "/docs/monetary-policy/", "monetary-policy.md",
      "QBQ Monetary Policy: 21,000,000 Cap, Halving, No Premine",
      "The QBQ emission schedule: 5 QBQ per block, halving every 2,100,000 blocks, a 60-second target, exact "
      "issuance of 20,999,999.727 QBQ, fair launch with no premine and no founder allocation.",
      "0.7", "monthly", "TechArticle", "Monetary policy", "docs", h1="Monetary policy",
      lead="How QBQ is issued, how much will ever exist, and the invariant every DNA checks after every block."),
    P("org", "doc-rewards", "/docs/mining/how-rewards-work/", "how-rewards-work.md",
      "How QBQ Mining Rewards Work: Shares, Eligibility, Maturity",
      "Mining rewards on QUBIQOIN are proportional by shares, without a mandatory pool. How credits accrue, "
      "when a payout becomes eligible (360 blocks), the queue, and maturity (100 blocks).",
      "0.8", "monthly", "TechArticle", "How mining rewards work", "docs", h1="How mining rewards work",
      lead="Shares, the reward pool, eligibility, the payout queue and maturity: what the rules are, and what they do not promise."),
    P("org", "doc-qid", "/docs/q-id/", "q-id.md",
      "Q-ID Reference: Name Rules, Fees, Registration, Transfer",
      "The consensus rules of Q-ID names: allowed characters, commit and reveal registration, update, renewal, "
      "expiry and grace, fees by name length, and atomic sale.",
      "0.6", "monthly", "TechArticle", "Q-ID", "docs", h1="Q-ID names",
      lead="A Q-ID is a consensus record that maps a name such as alex.q to an address. These are its rules."),
    P("org", "doc-contracts", "/docs/contracts/", "contracts.md",
      "QUBIQOIN Contracts: Six Bitcoin-Style Policy Templates",
      "QScript v1 is a typed policy, not a smart-contract platform. The six standard templates: single owner, "
      "multisig, timelocked savings, inheritance, escrow and hash time-locked contract.",
      "0.6", "monthly", "TechArticle", "Contracts", "docs", h1="Contracts: the six policy templates",
      lead="QUBIQOIN has one coin and a small, typed policy language. Every branch of every policy needs signatures."),
    P("org", "doc-dna", "/docs/dna/", "dna.md",
      "DNA (Full Node) Types on the QUBIQOIN Network",
      "The kinds of DNA (node) on the QUBIQOIN Network: Full, Light, Archive, Pruned, Mining, Bootstrap and "
      "Relay. What each one stores, verifies and serves. Tor support is planned.",
      "0.6", "monthly", "TechArticle", "DNA types", "docs", h1="DNA (full node) types",
      lead="DNA is what QUBIQOIN Network calls a node. These are the kinds of DNA and what each one does."),
    P("org", "doc-exchanges", "/docs/integration/exchanges/", "exchanges.md",
      "Exchange Integration: DNA (Full Node) RPC for QBQ",
      "Integrating QBQ deposits and withdrawals: Bitcoin-Core-style JSON-RPC on the DNA (full node) and the "
      "wallet daemon, the three differences an integrator must know, and confirmation guidance.",
      "0.6", "monthly", "TechArticle", "Exchange integration", "docs", h1="Exchange integration: DNA (full node) and wallet daemon RPC",
      lead="For engineers adding QBQ to an exchange, a payment processor or a custody system."),
    P("org", "doc-api", "/docs/api/", "@api",
      "QUBIQOIN API Reference: DNA (Full Node) REST and JSON-RPC",
      "The version 1 API contract of the QUBIQOIN DNA (full node) and wallet daemon: REST endpoints, "
      "Bitcoin-Core-style JSON-RPC methods, units, errors, pagination and capabilities.",
      "0.6", "weekly", "TechArticle", "API reference", "docs", h1="API reference: DNA (full node) and wallet daemon",
      lead="Rendered from docs/spec/api.md in the repository. The specification is a draft."),
    P("org", "doc-install", "/docs/install/", "@stub",
      "Install QUBIQOIN on Windows, Linux and Hive OS",
      "Step-by-step installation of the QUBIQOIN wallet, miner and DNA. " + STUB_NOTE,
      crumb="Install", nav="docs", h1="Install QUBIQOIN", stub=True,
      lead="Installation steps depend on the exact files of a release, so they are written against one."),
    P("org", "doc-wallet-handbook", "/docs/wallet-handbook/", "@stub",
      "QUBIQOIN Wallet Handbook",
      "Every screen of the QUBIQOIN desktop wallet, explained. " + STUB_NOTE,
      crumb="Wallet handbook", nav="docs", h1="Wallet handbook", stub=True,
      lead="A handbook describes screens and buttons, so it is written against the released wallet."),
    P("org", "doc-miner-reference", "/docs/mining/miner-reference/", "@stub",
      "QUBIQOIN Miner Reference: Command-Line Flags",
      "Flags, backends and tuning of the QUBIQOIN miner. " + STUB_NOTE,
      crumb="Miner reference", nav="docs", h1="Miner reference", stub=True,
      lead="Flag names and defaults are fixed by the released miner, so they are documented from it."),
    P("org", "doc-run-dna", "/docs/dna/run-a-full-dna/", "@stub",
      "Run a Full DNA (Full Node): Setup Guide",
      "Setting up a Full DNA (full node) for the QUBIQOIN Network. " + STUB_NOTE,
      crumb="Run a Full DNA", nav="docs", h1="Run a Full DNA (full node)", stub=True,
      lead="Ports, storage figures and commands are taken from the released software, not estimated in advance."),
    P("org", "community", "/community/", "org/community.html",
      "QUBIQOIN Community: Source Code, Issues, Security Reports",
      "Where QUBIQOIN is developed in the open: the GitHub repository, the issue tracker and private security "
      "reporting. These are the only official channels today.",
      "0.5", "monthly", "WebPage", "Community"),
    P("org", "security", "/security/", "org/security.html",
      "QUBIQOIN Security: Model, Review Status, How to Report",
      "The security model of QUBIQOIN, what has and has not been reviewed (internally reviewed, not "
      "independently audited), and how to report a vulnerability privately.",
      "0.6", "monthly", "WebPage", "Security"),
    P("org", "privacy", "/privacy/", "org/privacy.html",
      "Privacy: No Cookies, No Analytics, and a Public Blockchain",
      "qubiqoin.com and qubiqoin.org set no cookies and use no analytics. Separately: the QUBIQOIN blockchain "
      "is public and permanent, and amounts and addresses are visible to everyone.",
      "0.4", "monthly", "WebPage", "Privacy"),
    P("org", "404", "/404.html", "org/404.html",
      "Page Not Found on qubiqoin.org",
      "This address does not exist on qubiqoin.org. Start again from the home page, the downloads or the documentation.",
      hidden=True, crumb="Not found"),
]

# Order of the documentation sidebar and of the hub page.
DOCS_ORDER = ["doc-start-here", "doc-pq", "doc-monetary", "doc-rewards", "doc-qid", "doc-contracts", "doc-dna",
              "doc-exchanges", "doc-api", "doc-install", "doc-wallet-handbook", "doc-miner-reference", "doc-run-dna"]

# The navigation vocabulary shared by both domains: (label, site, path, nav key).
NAV = [
    ("Wallet", "org", "/wallet/", "wallet"),
    ("Download", "org", "/download/", "download"),
    ("Mining", "com", "/mining/", "mining"),
    ("Explorer", "com", "/explorer/", "explorer"),
    ("Market", "com", "/market/", "market"),
    ("Network", "com", "/network/", "network"),
    ("Docs", "org", "/docs/", "docs"),
]

FOOTER = [
    ("Use QBQ", [("Wallet", "org", "/wallet/"), ("Download", "org", "/download/"), ("Get started", "org", "/start/"),
                 ("Mining and calculator", "com", "/mining/"), ("Swap with bitcoin", "com", "/swap/")]),
    ("Network", [("Explorer", "com", "/explorer/"), ("Market", "com", "/market/"), ("Network status and DNA Map", "com", "/network/"),
                 ("Q-ID names", "com", "/q-id/")]),
    ("Learn", [("Why QUBIQOIN", "com", "/why-qubiqoin/"), ("Post-quantum security", "com", "/post-quantum/"),
               ("Documentation", "org", "/docs/"), ("API reference", "org", "/docs/api/"), ("FAQ", "com", "/faq/")]),
    ("Project", [("About", "com", "/about/"), ("Community", "org", "/community/"), ("Security", "org", "/security/"),
                 ("Privacy", "org", "/privacy/"), ("Brand", "com", "/brand/")]),
]


def by_site(site):
    return [p for p in PAGES if p["site"] == site]


def get(site, key):
    for p in PAGES:
        if p["site"] == site and p["key"] == key:
            return p
    raise KeyError((site, key))


def public(site):
    """Pages that belong in sitemap.xml and llms.txt: real pages, not stubs, not the 404."""
    return [p for p in by_site(site) if not p["stub"] and not p["hidden"]]
