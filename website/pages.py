"""The page map of both QUBIQOIN sites. ONE place defines, for every page: the site it
belongs to (com or org), its path, title, meta description, sitemap priority and JSON-LD type.

build.py renders the pages, seo.py writes their metadata, check.py verifies them. The pages
of the documentation portal are declared in docsmap.py (by collection, in reading order) and
are turned into entries of this same map below.

Fields
  site      "com" (https://qubiqoin.com) or "org" (https://qubiqoin.org)
  key       unique within the site; also <body data-page="...">
  path      clean URL with a trailing slash ("/mining/" is written as mining/index.html)
  src       source file under website/pages/ (HTML body), or a documentation source (docsmap.py)
  title     <title>, unique across both sites
  desc      meta description, unique across both sites
  priority  sitemap priority
  freq      sitemap changefreq
  ld        JSON-LD type of the page itself (Organization, WebSite and BreadcrumbList are
            added to every page by seo.py)
  crumb     breadcrumb name (and the name used in menus and indexes)
  nav       which header entry is marked current
  scripts   ES modules from website/shared/ the page loads besides site.js
  h1        only for documentation pages: the page's single H1
  stub      True for a guide that cannot be accurate before the first release. A stub says so,
            is marked noindex and is left out of sitemap.xml, the search index and llms.txt.
  hidden    True for the 404 page: no sitemap entry, noindex.
  doc       True for a page of the documentation portal; collection is its collection id.
"""
import docsmap

SLOGAN = "Built for today. Aiming for 1,000 years."

SITES = {
    "com": {"url": "https://qubiqoin.com", "name": "QBQ", "tagline": SLOGAN},
    "org": {"url": "https://qubiqoin.org", "name": "QBQ Wallet", "tagline": "Wallet, miner, DNA and documentation."},
}

REPO = "https://github.com/qubiqoin/qubiqoin"
UPSTREAM = "https://github.com/genoryn/genoryn"
FOUNDER = "Zarazi Sokani"
STUB_NOTE = docsmap.STUB_NOTE


def canonical_path(page):
    # Historical wallet links still open /echange/ with the request fragment.
    # Search engines and link unfurlers should identify the single public book.
    return "/exchange/" if page["key"] == "legacy-market" else page["path"]


def P(site, key, path, src, title, desc, priority="0.5", freq="monthly", ld="WebPage", crumb=None, nav=None,
      scripts=(), h1=None, stub=False, hidden=False, lead=None, doc=False, collection=None):
    return {"site": site, "key": key, "path": path, "src": src, "title": title, "desc": desc, "priority": priority,
            "freq": freq, "ld": ld, "crumb": crumb or title, "nav": nav, "scripts": list(scripts), "h1": h1,
            "stub": stub, "hidden": hidden, "lead": lead, "doc": doc, "collection": collection}


PAGES = [
    # ------------------------------------------------------------------ qubiqoin.com
    P("com", "home", "/", "com/home.html",
      "QBQ (QUBIQOIN) | Post-Quantum Cryptocurrency and Explorer",
      "Discover QBQ, an open-source cryptocurrency with two post-quantum signatures per signer. "
      "Explore the blockchain, get a wallet and learn about its 1,000-year goal.",
      "1.0", "daily", "WebPage", "Home", None, ["home.js", "medallion.js", "emission3d.js"]),
    P("com", "explorer", "/explorer/", "com/explorer.html",
      "QBQ Block Explorer | Transactions, Addresses and Top Miners",
      "Look up a QBQ transaction, block, address or Q-ID name on the QUBIQOIN blockchain. "
      "Check confirmations, mining rewards and the top mining addresses.",
      "0.8", "always", "WebPage", "Explorer", "explorer", ["explorer.js"]),
    P("com", "network", "/network/", "com/network.html",
      "QBQ Network Status | Hashrate, Block Time and Node Map",
      "Track QBQ hashrate, block times and software versions. See the nodes one QUBIQOIN observer "
      "can reach by country on a map or in a table.",
      "0.8", "always", "WebPage", "Network", "network", ["network.js"]),
    P("com", "mining", "/mining/", "com/mining.html",
      "How to Mine QBQ | CPU and GPU Mining Calculator",
      "Learn how KryptoHash mining works on a CPU or GPU. Estimate QBQ rewards and electricity costs, "
      "then follow a payout from eligibility to maturity.",
      "0.9", "weekly", "WebPage", "Mining", "mining", ["calc-ui.js", "emission3d.js"]),
    P("com", "post-quantum", "/post-quantum/", "com/post-quantum.html",
      "QBQ Security | ML-DSA and SLH-DSA on Every Spend",
      "PQ-DUAL-v1 requires two NIST-standardised signatures on every QUBIQOIN spend: ML-DSA-87 (FIPS 204) and "
      "SLH-DSA-SHAKE-256s (FIPS 205). What that protects, what it costs, what it does not cover.",
      "0.9", "monthly", "Article", "Post-quantum security", "post-quantum", ["coin3d.js"], h1="Two signatures for every payment"),
    P("com", "why", "/why-qubiqoin/", "com/why-qubiqoin.html",
      "Why QBQ | Post-Quantum Signatures and Their Trade-Offs",
      "Learn how QBQ combines two mandatory post-quantum signatures with a "
      "transparent ledger. Explore its fair launch, transaction sizes and throughput limits.",
      "0.8", "monthly", "Article", "Why QUBIQOIN", "why", h1="How QBQ works"),
    P("com", "q-id", "/q-id/", "com/q-id.html",
      "QBQ Q-ID | Readable Names for QBQ Addresses",
      "Q-ID gives a QUBIQOIN address a readable name such as alex.q. Names are consensus records owned by a "
      "key: registered by commit and reveal, renewed, transferred or sold atomically. Look a name up.",
      "0.7", "weekly", "WebPage", "Q-ID", "q-id", ["qid.js"]),
    P("com", "echange", "/exchange/", "com/echange.html",
      "QBQ Exchanger | QBQ/BTC Quotes and Request Archive",
      "Check time-locked QBQ/BTC quotes, funding details and chain status. Find earlier requests in the archive. Mainnet matching and settlement remain closed.",
      "0.8", "weekly", "WebPage", "Exchanger", "echange", ["echange.js"]),
    # Old wallets share links with the original spelling. Preserve their
    # fragments and full functionality while indexing one public location.
    P("com", "legacy-market", "/echange/", "com/echange.html",
      "QBQ Exchanger | QBQ/BTC Quotes and Earlier Requests",
      "Inspect read-only QBQ/BTC quotes or find an earlier request by ID. Only original participants can cancel an archived request.",
      "0.1", "weekly", "WebPage", "Exchanger", "echange", ["echange.js"], hidden=True),
    P("com", "news", "/news/", "com/news.html",
      "QBQ News | Releases and Network Updates",
      "Read about the QBQ 1.3.14 Exchanger time locks and returns, security changes and wallet updates for Windows and Chrome.",
      "0.7", "weekly", "CollectionPage", "News", "news"),
    P("com", "talks", "/talks/", "com/talks.html",
      "QBQ Talks | Public Community Chat",
      "Join one public QBQ conversation. Sign in to see online members, reply, mention someone or react to a message.",
      "0.7", "daily", "WebPage", "Talks", "talks", ["talks.js"]),
    P("com", "about", "/about/", "com/about.html",
      "About QBQ | The QUBIQOIN Network, Founder and Licences",
      "Who started QUBIQOIN, what it is derived from, how it is licensed and what nobody controls. Founder: "
      "Zarazi Sokani. Derived from Genoryn Krypton. MIT OR Apache-2.0.",
      "0.6", "monthly", "AboutPage", "About", "about"),
    P("com", "faq", "/faq/", "com/faq.html",
      "QBQ FAQ | Signatures, Mining, Supply and Q-ID",
      "Find answers about QBQ, the QUBIQOIN network, two post-quantum signatures, public data on "
      "chain, how to mine QBQ, supply and halving, Q-ID names and review status.",
      "0.8", "weekly", "FAQPage", "FAQ", "faq"),
    P("com", "brand", "/brand/", "com/brand.html",
      "QBQ Brand: Logo Downloads and Usage Rules",
      "Download the QUBIQOIN mark, wordmark and lockups as SVG and PNG, and read the short rules for using "
      "them: colours, clear space, and what the logo must not imply.",
      "0.4", "monthly", "WebPage", "Brand", "brand"),
    P("com", "404", "/404.html", "com/404.html",
      "Page Not Found on qubiqoin.com",
      "This address does not exist on qubiqoin.com. Start again from the home page, the explorer or the documentation.",
      hidden=True, crumb="Not found"),

    # ------------------------------------------------------------------ qubiqoin.org
    P("org", "home", "/", "org/home.html",
      "QBQ Wallet | Windows, Android and Chrome Downloads",
      "Get the official QBQ wallet for Windows, Android or Chrome. Verify your download, back up your keys "
      "and read the QUBIQOIN network documentation.",
      "1.0", "daily", "WebPage", "Home", None, ["home.js"]),
    P("org", "wallet", "/wallet/", "org/wallet.html",
      "QBQ Wallet | Windows and Android",
      "Explore QBQ for Windows 1.3.14 and Android 1.3.5. Review QBQ payments, compare fees, use Q-Split and choose which address to pay from.",
      "0.9", "weekly", "SoftwareApplication", "Wallet", "wallet"),
    P("org", "download", "/download/", "org/download.html",
      "Download QBQ | Windows, Android, Chrome and Linux",
      "Download QBQ 1.3.14 for Windows, Linux and Hive OS. Verify the separate Chrome 1.3.14 ZIP and Android 1.3.5 APK before installing.",
      "0.9", "weekly", "SoftwareApplication", "Download", "download"),
    P("org", "start", "/start/", "org/start.html",
      "Get Started With QBQ | Wallet, Backup and Mining",
      "A guided start in three steps: download the wallet, create and back up your wallet, start mining. "
      "What each step involves and what to check before you trust it with value.",
      "0.8", "weekly", "WebPage", "Get started", "start"),
    P("org", "docs", "/docs/", "org/docs.html",
      "QBQ Documentation | Whitepaper, Wallet Guides and API",
      "Read the QBQ whitepaper, learn to use the wallet or build on QUBIQOIN. "
      "Explore signing rules, mining, Q-ID, contracts and the API reference.",
      "0.9", "weekly", "CollectionPage", "Documentation", "docs", ["docs.js"]),
    P("org", "community", "/community/", "org/community.html",
      "QBQ Community | Talks, Issues and Security Reports",
      "Join the public discussion in Talks, read project news, find the source code or report a problem privately.",
      "0.5", "monthly", "WebPage", "Community", "community"),
    P("org", "developers", "/developers/", "org/developers.html",
      "QBQ Developer Center | Explore the API and Build",
      "Try public API requests in a read-only console, build the software and explore the QBQ integration guides, protocol and test vectors.",
      "0.8", "weekly", "WebPage", "Developer Center", "developers", ["developer.js"]),
    P("org", "chrome", "/chrome/", "org/chrome.html",
      "QBQ for Chrome | Create, Receive and Send QBQ",
      "Verify the QBQ 1.3.14 Chrome ZIP, create or restore a wallet, sign QBQ payments locally and check locked QBQ/BTC quotes.",
      "0.7", "weekly", "WebPage", "Chrome wallet", "chrome"),
    P("org", "security", "/security/", "org/security.html",
      "QBQ Security | Exchanger Cancellations and Private Reports",
      "Learn why QBQ 1.3.14 checks locked outputs before listing quotes, review earlier ML-DSA fixes and report security concerns privately.",
      "0.6", "monthly", "WebPage", "Security", "security"),
    P("org", "privacy", "/privacy/", "org/privacy.html",
      "QBQ Privacy | Android Wallet, Websites and Public Ledger",
      "Learn how the Android wallet stores keys, uses biometrics and contacts nodes. Review app permissions, data deletion and public payments.",
      "0.4", "monthly", "WebPage", "Privacy", "privacy"),
    P("org", "404", "/404.html", "org/404.html",
      "Page Not Found on qubiqoin.org",
      "This address does not exist on qubiqoin.org. Start again from the home page, the downloads or the documentation.",
      hidden=True, crumb="Not found"),
]

# The documentation portal: every page of docsmap.py, in reading order.
DOC_SCRIPTS = {"doc-money-schedule": ["emission3d.js"]}
for _c, _d in docsmap.all_pages():
    PAGES.insert(len(PAGES) - 1, P(
        "org", _d["key"], _d["path"], _d["src"], _d["title"], _d["desc"],
        priority="0.6" if not _d["stub"] else "0.1", freq="monthly", ld="TechArticle", crumb=_d["nav"], nav="docs",
        scripts=["docs.js"] + DOC_SCRIPTS.get(_d["key"], []), h1=_d["h1"], stub=_d["stub"], lead=_d["lead"] or _d["desc"],
        doc=True, collection=_c["id"]))

# Navigation: four groups, the same on both domains, in the header, the mobile menu and the
# footer. Each entry: (name, site, path, nav key, icon, one-line description).
NAV_GROUPS = [
    {"id": "use", "title": "Use", "icon": "wallet", "home": ("org", "/wallet/"), "items": [
        ("Wallet", "org", "/wallet/", "wallet", "wallet", "Desktop wallet with a built-in miner"),
        ("Chrome wallet", "org", "/chrome/", "chrome", "globe", "Create, receive and send QBQ in your browser"),
        ("Exchanger", "com", "/exchange/", "echange", "swap", "QBQ/BTC quotes and request archive"),
        ("Download", "org", "/download/", "download", "download", "Signed releases for Windows, Linux, Hive OS"),
        ("Start", "org", "/start/", "start", "flag", "Three steps: download, back up, mine"),
    ]},
    {"id": "network", "title": "Network", "icon": "nodes", "home": ("com", "/network/"), "items": [
        ("Explorer", "com", "/explorer/", "explorer", "blocks", "Blocks, transactions, addresses, names"),
        ("Network and DNA Map", "com", "/network/", "network", "nodes", "Health indicators and the map of DNA"),
        ("Mining", "com", "/mining/", "mining", "chip", "How to mine QBQ, and the calculator"),
        ("Q-ID", "com", "/q-id/", "q-id", "at", "Readable names such as alex.q"),
    ]},
    {"id": "learn", "title": "Learn", "icon": "book", "home": ("org", "/docs/"), "items": [
        ("Whitepaper", "org", "/docs/whitepaper/", "doc-whitepaper", "doc", "How QBQ payments and upgrades work"),
        ("Docs", "org", "/docs/", "docs", "book", "The full documentation portal"),
        ("Developer Center", "org", "/developers/", "developers", "terminal", "API console, guides and test vectors"),
        ("Post-quantum security", "com", "/post-quantum/", "post-quantum", "shield", "Two signatures on every spend"),
        ("Why QUBIQOIN", "com", "/why-qubiqoin/", "why", "scale", "The choices and their costs"),
        ("FAQ", "com", "/faq/", "faq", "help", "Short, direct answers"),
    ]},
    {"id": "project", "title": "Project", "icon": "landmark", "home": ("com", "/about/"), "items": [
        ("Talks", "com", "/talks/", "talks", "people", "Join the public discussion"),
        ("News", "com", "/news/", "news", "doc", "Network and software updates"),
        ("About", "com", "/about/", "about", "info", "Founder, derivation, licences"),
        ("Brand", "com", "/brand/", "brand", "image", "Logo downloads and usage rules"),
        ("Community", "org", "/community/", "community", "people", "Repository, issues, advisories"),
        ("Security", "org", "/security/", "security", "lock", "Model, review status, reporting"),
    ]},
]

# Further destinations listed in the footer under the group they belong to.
FOOTER_EXTRA = {
    "learn": [("API reference", "org", "/docs/api/", "code"), ("Protocol reference", "org", "/docs/protocol/", "layers")],
    "project": [("Privacy", "org", "/privacy/", "eye")],
}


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


def docs(include_stubs=True):
    return [p for p in PAGES if p["doc"] and (include_stubs or not p["stub"])]


def nav_group_of(page):
    """The id of the navigation group a page belongs to, or None."""
    for g in NAV_GROUPS:
        for _, site, path, key, _, _ in g["items"]:
            if page["nav"] == key or (page["site"] == site and page["path"] == path):
                return g["id"]
    if page["key"] == "privacy":
        return "project"
    return None
