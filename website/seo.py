"""SEO metadata for qubiqoin.com and qubiqoin.org: canonical URLs, Open Graph and Twitter
cards, JSON-LD, sitemap.xml, robots.txt, llms.txt, security.txt and the web manifest.

Used by build.py. Every statement here mirrors what the pages themselves say; nothing is
claimed in metadata that is not visible on a page.
"""
import datetime
import html
import json
from html.parser import HTMLParser
import re

import docsmap
import pages as P

ORG_ID = P.SITES["com"]["url"] + "/#org"
WALLET_ID = P.SITES["org"]["url"] + "/#wallet"
OG_ALT = "QBQ. " + P.SLOGAN


class PageMedia(HTMLParser):
    """Keep only public walkthrough images that are visible in a page's main copy."""
    def __init__(self):
        super().__init__()
        self.images = {}

    def handle_starttag(self, tag, attrs):
        if tag != "img":
            return
        a = dict(attrs)
        src = a.get("src") or ""
        if not re.fullmatch(r"/s/img/[a-z0-9-]+\.png", src) or not a.get("alt"):
            return
        width, height = a.get("width") or "", a.get("height") or ""
        if width.isdecimal() and height.isdecimal():
            self.images[src] = {"width": int(width), "height": int(height), "alt": a["alt"]}


def page_images(content):
    parser = PageMedia()
    parser.feed(content)
    parser.close()
    return parser.images


def preview(page, images):
    # Use a screenshot on walkthroughs where a visitor can also see it on the page.
    # Home pages keep their brand artwork. Portrait screenshots remain in the sitemap.
    if page["key"] != "home":
        for src, image in images.items():
            if image["width"] >= 900 and image["width"] > image["height"] and "-light." not in src:
                return {"og_image": src, "twitter_image": src, **image}
    return None


def esc(s):
    return html.escape(str(s), quote=True)


def url(page):
    return P.SITES[page["site"]]["url"] + P.canonical_path(page)


def organization():
    com = P.SITES["com"]["url"]
    return {"@type": "Organization", "@id": ORG_ID, "name": "QUBIQOIN", "alternateName": ["QBQ", "QUBIQOIN Network"],
            "url": com + "/", "slogan": P.SLOGAN, "founder": {"@type": "Person", "name": P.FOUNDER},
            "logo": {"@type": "ImageObject", "url": com + "/assets/icons/icon-512.png", "width": 512, "height": 512},
            "sameAs": [P.SITES["org"]["url"] + "/", P.REPO],
            "knowsAbout": ["post-quantum cryptography", "ML-DSA", "SLH-DSA", "proof of work", "CPU and GPU mining", "UTXO"],
            "description": "QBQ is a mineable, transparent, post-quantum cryptocurrency with its own network, "
                           "the QUBIQOIN Network. It is derived from Genoryn Krypton."}


def websites(site):
    """Describe only the current domain as this page’s WebSite."""
    out = []
    for key, s in P.SITES.items():
        if key != site:
            continue
        w = {"@type": "WebSite", "@id": s["url"] + "/#website", "name": s["name"], "url": s["url"] + "/", "inLanguage": "en",
             "publisher": {"@id": ORG_ID}, "description": s["tagline"]}
        if key == "com":
            w["alternateName"] = ["QUBIQOIN", "Qubit Coin", "QBQ"]
        else:
            w["alternateName"] = ["QUBIQOIN Wallet", "QBQ"]
        out.append(w)
    return out


def wallet_app(release):
    """The wallet as SoftwareApplication. Before a release manifest exists it carries no
    version and no download URL, and says that nothing has been published."""
    org = P.SITES["org"]["url"]
    app = {"@type": "SoftwareApplication", "@id": WALLET_ID, "name": "QBQ Wallet",
           "applicationCategory": "FinanceApplication", "applicationSubCategory": "Cryptocurrency wallet and miner",
           "operatingSystem": "Windows", "url": org + "/wallet/",
           "license": ["https://spdx.org/licenses/MIT.html", "https://spdx.org/licenses/Apache-2.0.html"],
           "isAccessibleForFree": True,
           "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"},
           "publisher": {"@id": ORG_ID}}
    if release:
        app["softwareVersion"] = release["version"]
        app["downloadUrl"] = org + "/download/"
        app["datePublished"] = release["date"]
        app["releaseNotes"] = f"{P.REPO}/releases/tag/v{release['version']}"
    else:
        app["creativeWorkStatus"] = "Pre-release: no version has been published yet"
    return app


def crumbs(page):
    site = P.SITES[page["site"]]
    items = [("Home", site["url"] + "/")]
    if page.get("doc"):
        col = docsmap.collection_of(page["key"])
        items.append(("Documentation", site["url"] + "/docs/"))
        items.append((col["title"], site["url"] + "/docs/#" + col["id"]))
    if page["key"] != "home":
        items.append((page["crumb"], url(page)))
    return {"@type": "BreadcrumbList", "@id": url(page) + "#breadcrumb", "itemListElement": [
        {"@type": "ListItem", "position": i + 1, "name": name, "item": href} for i, (name, href) in enumerate(items)]}


def graph(page, ctx):
    site = P.SITES[page["site"]]
    u = url(page)
    og = site["url"] + ctx["og_image"]
    items = [organization(), *websites(page["site"])]
    kind = page["ld"]
    image = {"@type": "ImageObject", "@id": u + "#image", "url": og,
             "width": ctx["width"], "height": ctx["height"], "caption": ctx["alt"]}
    items.append(image)
    modified = ctx["lastmod"](page)
    base = {"@type": kind, "@id": u + "#page", "url": u, "name": page["title"], "description": page["desc"],
            "inLanguage": "en", "isPartOf": {"@id": site["url"] + "/#website"},
            "publisher": {"@id": ORG_ID}, "primaryImageOfPage": {"@id": image["@id"]},
            "dateModified": modified}
    if page["key"] != "home" and not page["hidden"]:
        breadcrumb = crumbs(page)
        items.append(breadcrumb)
        base["breadcrumb"] = {"@id": breadcrumb["@id"]}
    if kind == "FAQPage":
        base["mainEntity"] = [
            {"@type": "Question", "name": q, "acceptedAnswer": {"@type": "Answer", "text": ctx["plain"](a)}}
            for q, a in ctx["faq_pairs"]]
    elif kind in ("TechArticle", "Article"):
        # The article is the main entity of a page, rather than its own parent.
        base["@type"] = "WebPage"
        base["mainEntity"] = {"@id": u + "#article"}
        article = {"@type": kind, "@id": u + "#article", "url": u, "headline": page["h1"] or page["crumb"],
                   "description": page["desc"], "dateModified": modified, "inLanguage": "en",
                   "image": {"@id": image["@id"]}, "author": {"@id": ORG_ID},
                   "publisher": {"@id": ORG_ID}, "mainEntityOfPage": {"@id": base["@id"]}}
        if page.get("doc"):
            article["articleSection"] = docsmap.collection_of(page["key"])["title"]
        items.append(article)
    elif kind == "SoftwareApplication":
        base["@type"] = "WebPage"
        base["mainEntity"] = {"@id": WALLET_ID}
        items.append(wallet_app(ctx["release"]))
    elif page["key"] == "home":
        base["about"] = {"@id": WALLET_ID if page["site"] == "org" else ORG_ID}
        if page["site"] == "org":
            items.append(wallet_app(ctx["release"]))
    items.append(base)
    return json.dumps({"@context": "https://schema.org", "@graph": items}, ensure_ascii=False, separators=(",", ":"))


def head(page, ctx):
    """Everything in <head> that is about the page's identity. Exactly one canonical URL."""
    site = P.SITES[page["site"]]
    u = url(page)
    og = site["url"] + ctx["og_image"]
    tw = site["url"] + ctx["twitter_image"]
    index = not (page["stub"] or (page["hidden"] and page["path"] == P.canonical_path(page)))
    kind = "article" if page["ld"] in ("TechArticle", "Article") else "website"
    tags = [
        f'<link rel="canonical" href="{esc(u)}">',
        '<meta name="robots" content="' + ("index, follow, max-image-preview:large, max-snippet:-1" if index else "noindex, follow") + '">',
        f'<meta name="author" content="{esc(P.FOUNDER)}">',
        '<meta name="application-name" content="QBQ">',
        f'<meta name="theme-color" content="{esc(ctx["theme_color"])}">',
        '<link rel="manifest" href="/site.webmanifest">',
        '<link rel="icon" href="/favicon.ico" sizes="any">',
        '<link rel="icon" href="/assets/icons/favicon-16.png" type="image/png" sizes="16x16">',
        '<link rel="icon" href="/assets/icons/favicon-32.png" type="image/png" sizes="32x32">',
        '<link rel="icon" href="/assets/icons/favicon-48.png" type="image/png" sizes="48x48">',
        '<link rel="icon" href="/assets/icons/favicon.svg" type="image/svg+xml" sizes="any">',
        '<link rel="apple-touch-icon" href="/assets/icons/apple-touch-icon.png">',
        f'<meta property="og:type" content="{kind}">',
        f'<meta property="og:site_name" content="{esc(site["name"])}">',
        '<meta property="og:locale" content="en_US">',
        f'<meta property="og:url" content="{esc(u)}">',
        f'<meta property="og:title" content="{esc(page["title"])}">',
        f'<meta property="og:description" content="{esc(page["desc"])}">',
        f'<meta property="og:image" content="{esc(og)}">',
        '<meta property="og:image:type" content="image/png">',
        f'<meta property="og:image:width" content="{ctx["width"]}">',
        f'<meta property="og:image:height" content="{ctx["height"]}">',
        f'<meta property="og:image:alt" content="{esc(ctx["alt"])}">',
        '<meta name="twitter:card" content="summary_large_image">',
        f'<meta name="twitter:title" content="{esc(page["title"])}">',
        f'<meta name="twitter:description" content="{esc(page["desc"])}">',
        f'<meta name="twitter:image" content="{esc(tw)}">',
        f'<meta name="twitter:image:alt" content="{esc(ctx["alt"])}">',
        # A JSON-LD data block: not executable, so it is not an inline script under the site's CSP.
        f'<script type="application/ld+json">{graph(page, ctx).replace("</", "<\\/")}</script>',
    ]
    return "\n".join(tags)


def sitemap(site, ctx):
    """Only real, indexable pages: no stubs and no 404."""
    urls = ""
    for p in P.public(site):
        images = "".join(f"<image:image><image:loc>{esc(P.SITES[site]['url'] + src)}</image:loc></image:image>"
                         for src in ctx["images"].get(p["key"], ()))
        urls += (f"<url><loc>{esc(url(p))}</loc><lastmod>{ctx['lastmod'](p)}</lastmod>"
                 f"<changefreq>{p['freq']}</changefreq><priority>{p['priority']}</priority>{images}</url>\n")
    return ('<?xml version="1.0" encoding="UTF-8"?>\n'
            '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:image="http://www.google.com/schemas/sitemap-image/1.1">\n' + urls + "</urlset>\n")


def robots(site):
    s = P.SITES[site]["url"]
    return ("# Everything on this site is public. Search engines and AI assistants are welcome.\n"
            f"# A plain-text summary for language models: {s}/llms.txt\n\n"
            "User-agent: *\nAllow: /\n\n"
            f"Sitemap: {s}/sitemap.xml\n")


def security_txt(site, today):
    s = P.SITES[site]["url"]
    expires = today + datetime.timedelta(days=365)
    return (f"Contact: {P.REPO}/security/advisories/new\n"
            f"Expires: {expires.isoformat()}T00:00:00Z\n"
            "Preferred-Languages: en\n"
            f"Canonical: {s}/.well-known/security.txt\n"
            f"Policy: {P.REPO}/blob/main/SECURITY.md\n")


def manifest(site, colors):
    s = P.SITES[site]
    return json.dumps({
        "name": s["name"], "short_name": "QBQ", "description": s["tagline"], "lang": "en",
        "start_url": "/", "scope": "/", "display": "minimal-ui",
        "background_color": colors["background"], "theme_color": colors["theme"],
        "icons": [{"src": "/assets/icons/icon-192.png", "sizes": "192x192", "type": "image/png"},
                  {"src": "/assets/icons/icon-512.png", "sizes": "512x512", "type": "image/png"},
                  {"src": "/assets/icons/icon-maskable-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable"}]},
        indent=1) + "\n"


def llms(site, launched, release):
    """A plain-text summary for language models: what QUBIQOIN is, its status today and the
    real pages of this site."""
    s = P.SITES[site]
    other = P.SITES["org" if site == "com" else "com"]
    status = ("The network is live. Live figures are on https://qubiqoin.com/network/ and https://qubiqoin.com/explorer/."
              if launched else
              "Pre-launch. The QUBIQOIN Network has not launched: no coins exist, nothing can be mined, bought or sold yet.")
    software = (f"Current release: {release['version']} ({release['date']}), listed on https://qubiqoin.org/download/."
                if release else "No release has been published yet. There is no download.")
    lines = [
        f"# {s['name']}",
        "",
        "> QBQ is a mineable, transparent, post-quantum cryptocurrency with its own network, the "
        "QUBIQOIN Network. Every spend must carry two signatures, ML-DSA-87 (FIPS 204) and SLH-DSA-SHAKE-256s "
        "(FIPS 205), both enforced by consensus, with no single-signature fallback.",
        "",
        "## Status",
        "",
        f"- {status}",
        f"- {software}",
        "- Review: internally reviewed, not independently audited.",
        "- QBQ aims to keep payments independently verifiable for 1,000 years. This depends on ongoing "
        "network maintenance, preservation of blocks and upgrades when necessary. "
        "See https://qubiqoin.com/why-qubiqoin/#long-term.",
        "- Technical whitepaper: https://qubiqoin.org/docs/whitepaper/.",
        "",
        "## Facts",
        "",
        "- Supply: 21,000,000 QBQ nominal cap (exact issuance 20,999,999.727 QBQ); 5 QBQ per block; halving every "
        "2,100,000 blocks; 60-second block target; no premine and no founder allocation.",
        "- Mining: KryptoHash proof of work on CPU and GPU. Rewards come from a shared reward pool credited by shares; "
        "they are proportional to hashrate when miners follow the reference software. Measured exception, disclosed: the share "
        "inclusion window is 4 blocks; with the upstream 32-block window a miner running modified software could earn about 26 to 28 "
        "percent more than its share, and with 4 blocks the best strategy found earns about 3 percent more (a lower bound from "
        "simulation, not measured on a live network). A miner whose connection lags by 30 seconds loses about 3 percent. A payout becomes "
        "eligible 360 blocks after an account's first credit, is then paid from a queue, and matures after 100 blocks. "
        "These are eligibility and maturity rules, not a promise of payment at fixed intervals.",
        "- Ledger: transparent. Amounts and addresses are public and permanent.",
        "- Scope: one coin (QBQ). Bitcoin-style contracts only (payment, multisig, timelock, hash timelock, "
        "inheritance, escrow) and Q-ID names such as alex.q. No tokens, no NFTs, no smart-contract platform.",
        "- Vocabulary: a node is called a DNA (Full DNA, Light DNA, Seed DNA).",
        "- Wallets: Windows desktop, Android light wallet and Chrome extension. Linux has node and miner packages. "
        "Hive OS has a miner package. Android and Chrome downloads are separate from the signed desktop manifest.",
        "- Exchanger at https://qubiqoin.com/exchange/ shows QBQ/BTC quotes for existing time locks. Windows can reserve "
        "opposite whole lots with identical amounts. Chrome and the web can only monitor V2 quotes. No payment, Mainnet "
        "settlement or Quick Swap. Earlier requests remain in a separate cancellation archive.",
        "- Community: https://qubiqoin.com/talks/ is a public website chat. The desktop wallet opens News in a browser.",
        f"- Founder: {P.FOUNDER}. Derived from Genoryn Krypton ({P.UPSTREAM}). Licence: MIT OR Apache-2.0.",
        f"- Source code: {P.REPO}",
        "",
        "## Pages on this site",
        "",
    ]
    for p in P.public(site):
        if not p.get("doc"):
            lines.append(f"- [{p['crumb']}]({url(p)}): {p['desc']}")
    if site == "org":
        for col in docsmap.COLLECTIONS:
            real = [d for d in col["pages"] if not d["stub"]]
            lines += ["", f"## Documentation: {col['title']}", ""]
            lines += [f"- [{d['h1']}]({s['url']}{d['path']}): {d['desc']}" for d in real]
    lines += ["", "## Full text", "", f"- [{s['name']}, every page as plain text]({s['url']}/llms-full.txt)",
              "", "## The other QUBIQOIN site", "", f"- [{other['name']}]({other['url']}/): {other['tagline']} "
              f"Its summary is at {other['url']}/llms.txt", ""]
    return "\n".join(lines)


def llms_full(site, launched, release, texts):
    """Every public page of the site as plain text, in the order of the page map."""
    s = P.SITES[site]
    out = [llms(site, launched, release).split("\n## Pages on this site")[0].rstrip(), "",
           "The pages of this site follow as plain text. Each starts with its address.", ""]
    for p in P.public(site):
        body = texts.get((site, p["key"]), "").strip()
        out += ["", "=" * 78, f"URL: {url(p)}", f"TITLE: {p['title']}", "=" * 78, "", body, ""]
    return "\n".join(out)
