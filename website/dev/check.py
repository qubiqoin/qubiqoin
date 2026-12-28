"""Static checks of the built sites (website/dist by default). Python standard library only.

    python website/build.py && python website/dev/check.py

Verifies, for both sites:
  * every internal link, every link to the other site and every #anchor resolves to a file
    or an element id that exists;
  * every page has exactly one H1, one non-empty <title>, one meta description, exactly one
    canonical URL equal to the one the page map gives it, and lang="en"; titles and
    descriptions are unique across both sites; every image has alt text;
  * no page references an external host: scripts, styles, images, fonts and manifests are
    same-origin, CSS and JavaScript contain no foreign URL, and ordinary links only go to the
    two sites and to a short list of real destinations (the repository, the upstream project,
    the two NIST standards and the two RustSec advisories cited in the security notes);
  * no inline script (JSON-LD data blocks excepted: they are not executable), no on*=
    attribute, no style= attribute and no <style> element, so the pages run under
    Content-Security-Policy "script-src 'self'; style-src 'self'";
  * every sitemap entry exists on disk, no stub and no 404 page is in a sitemap, every real
    page is; robots.txt points to the sitemap; llms.txt, site.webmanifest and
    .well-known/security.txt are present and well formed;
  * every icon a page uses exists in the one sprite file, /s/icons.svg;
  * the documentation portal: every documentation page has its sidebar entry, a breadcrumb,
    previous and next links that follow the reading order, a status banner, a link to its
    source and TechArticle + BreadcrumbList JSON-LD; the search index covers every page that
    is not a stub and nothing else; no page is shorter than a minimum useful length unless
    it is declared a stub; every stub is listed under "Published with the first release";
  * numbers: limits and schedule figures that a page quotes (halving interval, issuance,
    sizes, block and payout limits, name periods and fees, the share inclusion window) are
    parsed from docs/spec/consensus-v1.md and compared, and a rule that matches no sentence
    is an error; the measured reward-timing figures a page quotes are compared with the
    decision record docs/decisions/0002-share-window-is-4-blocks.md in the same way;
  * a sentence that calls mining rewards proportional or fair carries its condition (miners
    following the reference software) in the same sentence;
  * the guides to the programs (the DNA software, the miner, the wallet daemon, the command-line
    wallet): every option a guide or a recorded session uses is one the program's recorded
    --help lists, every wallet subcommand exists, the recorded --help texts equal what the
    built programs print today (when the programs are present), and no recorded file holds a
    cookie, a password or anything shaped like a recovery phrase;
  * the consensus constants the scripts use (/s/spec.js and the tracked website/shared/spec.js)
    are exactly what the specification gives; no page shows an unfilled {{placeholder}};
  * llms.txt and llms-full.txt exist, and llms-full.txt contains every real page and no stub;
  * the forbidden phrases do not appear, and no text of the upstream project leaked through;
  * a page that uses the word DNA in its content explains it once;
  * with no release manifest, the download page shows no file, no checksum and no version.
"""
import argparse
import datetime
import json
import os
import pathlib
import re
import subprocess
import sys
from html.parser import HTMLParser
from urllib.parse import urlparse

DEV = pathlib.Path(__file__).resolve().parent
WEBSITE = DEV.parent
sys.path.insert(0, str(WEBSITE))

import docsite          # noqa: E402
import htmltext         # noqa: E402
import pages as P       # noqa: E402
import specdata         # noqa: E402

HOSTS = {"qubiqoin.com": "com", "qubiqoin.org": "org"}
LINK_ALLOW = ("https://github.com/Blockstream/esplora/blob/master/API.md",
              "https://github.com/qubiqoin/qubiqoin", "https://github.com/genoryn/genoryn", "https://csrc.nist.gov/pubs/fips/204/final",
              "https://csrc.nist.gov/pubs/fips/205/final")
ADVISORY_LINKS = {
    "https://rustsec.org/advisories/RUSTSEC-2026-0682.html",
    "https://rustsec.org/advisories/RUSTSEC-2026-0707.html",
}
# URLs that may appear as identifiers inside JSON-LD or as XML namespaces: nothing is loaded from them.
ID_ALLOW = ("https://schema.org", "https://spdx.org/licenses/", "http://www.w3.org/")
FORBIDDEN = ["most secure", "number one", "#1 ", "unbreakable", "unhackable", "quantum-proof", "quantum proof", "profitable",
             "price prediction", "guaranteed", "will be listed", "listed on binance", "official partner",
             "audited by", "fully audited", "military-grade", "military grade", "bank-grade", "100% secure", "risk-free", "risk free",
             "mining is fair", "fair mining", "fair rewards", "rewards are fair", "fairly rewarded", "strategy-proof mining"]
# Exact wordings of repository specifications that are rendered word for word and use a forbidden word in a
# technical sense. Each is removed before the phrases are searched; anything else with the word is an error.
# docs/spec/store.md, crash behaviour: what the store guarantees, given that the file system honours flushes.
QUOTED_SPEC = ["guaranteed, given that the file system honours flushes", "not guaranteed:"]
# A sentence that says rewards (or mining, income, payouts) are proportional or fair must say under which condition.
CLAIM = re.compile(r"\b(?:is|are|stays?|remains?) (?:exactly |strictly |always )?(?:proportional|fair)\b", re.I)
SUBJECT = re.compile(r"\b(?:rewards?|mining|income|payouts?)\b", re.I)
CONDITION = re.compile(r"reference software|standard software|every miner|all miners|everybody|everyone|nobody attack|honest|only then|not (?:always )?(?:proportional|fair)|\bNo\b|\bif\b|\bwhen\b", re.I)
UPSTREAM_LEAKS = ["GNR", "zk-STARK", "zkSTARK", "genoryn.io", "krypton-miner", "kryptond", "shielded transfer", "private by default",
                  "private-by-default", "hidden amount"]
# Statements that were true of an earlier draft and are not any more. Each names the decision that ended it.
STALE = [
    ("cannot be replayed for someone else", "decision 0003: the pre-commitment binds owner, target and committer, not only the owner"),
    ("cannot be replayed for a different owner", "decision 0003"),
    ("a random salt and the owner's policy commitment", "decision 0003: the hash also binds the target and the committing policy"),
    ("binds your own key, so a revealed registration", "decision 0003"),
    ("hash(name, salt, owner commitment)", "decision 0003"),
    ("the lwma-1 difficulty rule", "decision 0004: LWMA-1 is replaced"),
    ("recomputed for every block from the last", "decision 0004: the difficulty follows from the parent alone"),
    ("measured, disclosed, and not yet decided", "decision 0002: the reward rule is decided"),
    ("the first valid completion wins", "audit finding QBQ-C-4: an open offer can be completed by anyone who sees it"),
    ("latency_ms is always null", "docs/spec/api.md: latency_ms is the round trip of the last ping"),
]
DNA_SENTENCE = "DNA is what QUBIQOIN Network calls a node"
VOID = {"area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"}


class Page(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.ids, self.links, self.resources, self.errors = set(), [], [], []
        self.icons = set()
        self.h1 = 0
        self.titles, self.descriptions, self.canonicals = [], [], []
        self.lang = None
        self.theme, self.meta = None, {}
        self.robots = ""
        self.text, self.main_text = [], []
        self.stack = []
        self.in_title = self.in_script = self.in_ld = False
        self.ld = []

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag not in VOID:
            self.stack.append(tag)
        if "id" in a:
            if a["id"] in self.ids:
                self.errors.append(f"duplicate id \"{a['id']}\"")
            self.ids.add(a["id"])
        for name, value in attrs:
            if name.startswith("on"):
                self.errors.append(f"inline event handler {name}= on <{tag}>")
            if name == "style":
                self.errors.append(f"style= attribute on <{tag}> (blocked by style-src 'self')")
        if tag == "html":
            self.lang = a.get("lang")
            self.theme = a.get("data-theme")
        elif tag == "h1":
            self.h1 += 1
        elif tag == "title" and "svg" not in self.stack:     # a <title> inside an SVG names a drawing, not the page
            self.in_title = True
            self.titles.append("")
        elif tag == "style":
            self.errors.append("<style> element (blocked by style-src 'self')")
        elif tag == "meta":
            self.meta[a.get("property") or a.get("name")] = a.get("content", "")
            if a.get("name") == "description":
                self.descriptions.append(a.get("content", ""))
            if a.get("name") == "robots":
                self.robots = a.get("content", "")
            if a.get("http-equiv", "").lower() == "refresh":
                self.errors.append("meta refresh")
            for key in ("og:image", "twitter:image", "og:url"):
                if a.get("property") == key or a.get("name") == key:
                    self.resources.append(("meta " + key, a.get("content", ""), True))
        elif tag == "link":
            rel = a.get("rel", "")
            if rel == "canonical":
                self.canonicals.append(a.get("href", ""))
            else:
                self.resources.append(("link rel=" + rel, a.get("href", ""), False))
        elif tag == "script":
            self.in_script = True
            if a.get("type") == "application/ld+json":
                self.in_ld = True
                self.ld.append("")
            elif "src" not in a:
                self.errors.append("inline <script>")
            if "src" in a:
                self.resources.append(("script", a["src"], False))
        elif tag in ("img", "source", "iframe", "video", "audio", "embed", "object"):
            if tag in ("iframe", "embed", "object"):
                self.errors.append(f"<{tag}> element")
            for key in ("src", "data"):
                if key in a:
                    self.resources.append((tag, a[key], False))
            for part in (a.get("srcset") or "").split(","):
                if part.strip():
                    self.resources.append((tag + " srcset", part.strip().split()[0], False))
            if tag == "img" and "alt" not in a:
                self.errors.append(f"image without alt: {a.get('src')}")
        elif tag == "use":
            # icons come from the one same-origin sprite file, or from the page itself
            ref = a.get("href") or a.get("xlink:href") or ""
            if ref.startswith("#"):
                self.links.append(ref)
            elif re.fullmatch(r"/s/icons\.svg(\?v=[0-9a-f]+)?#i-[a-z0-9-]+", ref):
                self.icons.add(ref.rsplit("#", 1)[1])
                self.resources.append(("icon sprite", ref.split("#")[0], False))
            else:
                self.errors.append(f"<use> references something other than the icon sprite: {ref}")
        elif tag == "a" and "href" in a:
            self.links.append(a["href"])
        elif tag == "form" and "action" in a:
            self.links.append(a["action"])

    def handle_endtag(self, tag):
        if tag == "title":
            self.in_title = False
        if tag == "script":
            self.in_script = self.in_ld = False
        for i in range(len(self.stack) - 1, -1, -1):
            if self.stack[i] == tag:
                del self.stack[i:]
                break

    def handle_data(self, data):
        if self.in_title:
            self.titles[-1] += data
        if self.in_ld:
            self.ld[-1] += data
        if self.in_script or "svg" in self.stack:
            return
        self.text.append(data)
        if "main" in self.stack and "nav" not in self.stack and "aside" not in self.stack:
            self.main_text.append(data)         # the page's own content, without navigation


class Checker:
    def __init__(self, dist):
        self.dist = dist
        self.errors = []
        self.parsed = {}
        self.counts = {"pages": 0, "links": 0, "anchors": 0, "resources": 0, "sitemap": 0, "docs": 0, "numbers": 0}
        self.sprites = {}
        self.doc_order = [p["path"] for p in P.docs(include_stubs=False)]
        self.rule_hits = {}
        self.notes = []
        try:
            self.spec = specdata.load()
            self.measured = specdata.reward_measurements()
            self.difficulty = specdata.difficulty_measurements()
        except (OSError, specdata.SpecError) as e:
            self.spec = None
            self.errors.append(f"docs/spec/consensus-v1.md, decision 0002, decision 0004 or the difficulty research could not be read for the number check: {e}")
        if self.spec is not None and self.spec["difficulty_source"] != "spec":
            self.notes.append(f"difficulty: docs/spec/consensus-v1.md section 8.4 still states LWMA-1 (window N = {self.spec['lwma_window']}); "
                              f"the pages quote the rule of {self.spec['difficulty_source']} (N = {self.spec['difficulty_n']}, T = {self.spec['difficulty_t']}) "
                              "and are compared with it until section 8.4 is rewritten")
        self.rules = self.number_rules() if self.spec is not None else []

    def err(self, where, message):
        self.errors.append(f"{where}: {message}")

    def file_for(self, site, path):
        """The file a URL path of a site is served from, or None."""
        root = self.dist / site
        rel = path.lstrip("/")
        target = (root / rel)
        if path.endswith("/") or rel == "":
            target = target / "index.html"
        elif target.is_dir():
            return None             # a directory without its trailing slash is not a canonical address
        return target if target.is_file() else None

    def page(self, file):
        if file not in self.parsed:
            p = Page()
            p.feed(file.read_text(encoding="utf-8"))
            self.parsed[file] = p
        return self.parsed[file]

    def check_link(self, where, site, here, href):
        if href.startswith(("mailto:", "tel:", "javascript:", "data:")):
            return self.err(where, f"link scheme not allowed: {href}")
        u = urlparse(href)
        if u.scheme or u.netloc:
            if u.scheme != "https":
                return self.err(where, f"link is not https: {href}")
            if u.netloc in HOSTS:
                target_site, path = HOSTS[u.netloc], u.path or "/"
            elif href.startswith(LINK_ALLOW) or href in ADVISORY_LINKS:
                return
            else:
                return self.err(where, f"link to a host that is not on the allow list: {href}")
        else:
            target_site = site
            path = u.path
            if not path:
                path = here
            elif not path.startswith("/"):
                return self.err(where, f"relative link (use a root-relative path): {href}")
        if target_site == "com" and path in ("/exchange/", "/echange/") and (site != "com" or here != path):
            return self.err(where, "link to a retired page, use the deposit recovery guide instead")
        self.counts["links"] += 1
        target = self.file_for(target_site, path)
        if target is None:
            return self.err(where, f"broken link: {href}")
        if u.fragment and not u.fragment.startswith("/") and target.suffix == ".html":
            self.counts["anchors"] += 1
            if u.fragment not in self.page(target).ids:
                self.err(where, f"anchor #{u.fragment} does not exist in {target.relative_to(self.dist).as_posix()} (link {href})")

    def check_resource(self, where, site, kind, ref, absolute_ok):
        self.counts["resources"] += 1
        u = urlparse(ref)
        if u.scheme or u.netloc:
            if absolute_ok and u.scheme == "https" and HOSTS.get(u.netloc) == site:
                if self.file_for(site, u.path) is None:
                    self.err(where, f"{kind} does not exist: {ref}")
                return
            return self.err(where, f"{kind} references an external host: {ref}")
        if not u.path.startswith("/"):
            return self.err(where, f"{kind} is not root-relative: {ref}")
        if self.file_for(site, u.path) is None:
            self.err(where, f"{kind} does not exist: {ref}")

    def check_page(self, site, page):
        path = page["path"]
        file = self.file_for(site, path)
        where = f"{site}{path}"
        if file is None:
            return self.err(where, "page was not built")
        self.counts["pages"] += 1
        raw = file.read_text(encoding="utf-8")
        p = self.page(file)
        for e in p.errors:
            self.err(where, e)
        if p.lang != "en":
            self.err(where, f"<html lang> is {p.lang!r}, not \"en\"")
        if p.h1 != 1:
            self.err(where, f"{p.h1} H1 elements, expected exactly 1")
        if len(p.titles) != 1 or not p.titles[0].strip():
            self.err(where, "needs exactly one non-empty <title>")
        elif p.titles[0].strip() != page["title"]:
            self.err(where, "title differs from the page map")
        if len(p.descriptions) != 1 or not p.descriptions[0].strip():
            self.err(where, "needs exactly one non-empty meta description")
        want = P.SITES[site]["url"] + P.canonical_path(page)
        if p.theme != "dark" or p.meta.get("color-scheme") != "dark" or p.meta.get("theme-color") != "#0b0b0d":
            self.err(where, "the page must render dark before scripts load")
        if p.meta.get("og:url") != want or any(p.meta.get(k + ":title") != page["title"]
                                               or p.meta.get(k + ":description") != page["desc"]
                                               or not p.meta.get(k + ":image:alt") for k in ("og", "twitter")):
            self.err(where, "social metadata must use the primary URL, title, description and a picture with alt text")
        if p.canonicals != [want]:
            self.err(where, f"canonical is {p.canonicals}, expected exactly [{want}]")
        if (page["stub"] or page["hidden"]) != ("noindex" in p.robots):
            self.err(where, f"robots is {p.robots!r}: stubs and hidden pages are noindex, real pages are not")
        if page["stub"] and P.STUB_NOTE not in " ".join(p.text):
            self.err(where, "a stub must say: " + P.STUB_NOTE)
        if "Content-Security-Policy" not in raw:
            self.err(where, "no Content-Security-Policy meta")
        for href in p.links:
            self.check_link(where, site, path, href)
        for kind, ref, absolute_ok in p.resources:
            self.check_resource(where, site, kind, ref, absolute_ok)
        if len(p.ld) != 1:
            self.err(where, "expected one connected JSON-LD graph")
        for block in p.ld:
            try:
                data = json.loads(block)
            except ValueError as e:
                self.err(where, f"JSON-LD is not valid JSON: {e}")
                continue
            nodes = {n.get("@id"): n for n in data.get("@graph", [])}
            record = nodes.get(want + "#page", {})
            image = nodes.get(record.get("primaryImageOfPage", {}).get("@id"), {})
            if record.get("url") != want or image.get("url") != p.meta.get("og:image"):
                self.err(where, "structured page and preview must match the canonical and social card")
            if not page["hidden"] and page["key"] != "home":
                crumbs = nodes.get(record.get("breadcrumb", {}).get("@id"), {}).get("itemListElement", [])
                if (len(crumbs) < 2 or crumbs[-1].get("item") != want or
                        any(i.get("position") != pos for pos, i in enumerate(crumbs, 1))):
                    self.err(where, "structured breadcrumbs must end at the current page in reading order")
            for url in re.findall(r"https?://[^\s\"'<>\\]+", json.dumps(data)):
                host = urlparse(url).netloc
                if host not in HOSTS and not url.startswith(LINK_ALLOW + ID_ALLOW):
                    self.err(where, f"JSON-LD names a foreign URL: {url}")
        text = re.sub(r"\s+", " ", " ".join(p.text))
        meta = " ".join(p.titles + p.descriptions)
        low = (text + " " + meta).lower()
        for quoted in QUOTED_SPEC:
            low = low.replace(quoted, " ")
        for phrase in FORBIDDEN:
            if phrase in low:
                self.err(where, f"forbidden phrase: \"{phrase.strip()}\"")
        for phrase, why in STALE:
            if phrase in low:
                self.err(where, f"outdated statement \"{phrase}\" ({why})")
        for leak in UPSTREAM_LEAKS:
            if re.search(r"(?<![A-Za-z])" + re.escape(leak) + r"(?![A-Za-z])", text + " " + meta):
                self.err(where, f"text of the upstream project: \"{leak}\"")
        main = re.sub(r"\s+", " ", " ".join(p.main_text))
        if re.search(r"\bDNA\b", main) and DNA_SENTENCE not in main and not page["hidden"]:
            self.err(where, "uses the word DNA without explaining it once: \"" + DNA_SENTENCE + ".\"")
        for icon in sorted(p.icons - self.sprite_ids(site)):
            self.err(where, f"icon {icon} is not in /s/icons.svg")
        for at in CLAIM.finditer(text):
            # the sentence around the claim (cheap: no pattern that could backtrack over a whole page)
            start = max(text.rfind(".", 0, at.start()), text.rfind("?", 0, at.start()), text.rfind("!", 0, at.start())) + 1
            ends = [i for i in (text.find(".", at.end()), text.find("?", at.end()), text.find("!", at.end())) if i >= 0]
            sentence = text[start:(min(ends) + 1) if ends else len(text)]
            if SUBJECT.search(sentence) and not CONDITION.search(sentence):
                self.err(where, f"says rewards or mining are proportional or fair without the condition (miners following the reference software): \"{sentence.strip()[:160]}\"")
        left = re.search(r"\{\{[#/]?[a-z_:0-9.-]+\}\}", text)
        if left and not re.search(r"<(?:code|pre)[^>]*>[^<]*" + re.escape(left.group(0)), raw):
            self.err(where, f"an unfilled placeholder is shown: {left.group(0)}")
        self.check_numbers(where, text)
        if page.get("doc"):
            self.check_doc_page(site, page, where, raw, p)
        return p

    def sprite_ids(self, site):
        if site not in self.sprites:
            f = self.dist / site / "s" / "icons.svg"
            self.sprites[site] = set(re.findall(r'<symbol id="([^"]+)"', f.read_text(encoding="utf-8"))) if f.is_file() else set()
            if not self.sprites[site]:
                self.err(site, "/s/icons.svg is missing or has no symbols")
        return self.sprites[site]

    # ---- numbers quoted from the consensus specification

    def number_rules(self):
        """(name, pattern, the value docs/spec/consensus-v1.md gives). Every number a page
        states in one of these phrasings must be the specification's."""
        c, m, d = self.spec, self.measured, self.difficulty
        n = lambda v: f"{v:,}"
        span = lambda lo, hi: str(lo) if lo == hi else f"{lo} to {hi}"
        return [
            ("halving interval", r"halv(?:es|ing|ed) every ([\d,]+) blocks", n(c["halving_interval"])),
            ("total issuance", r"schedule issues ([\d,.]+) QBQ", c["total_issuance_qbq"]),
            ("qubit per QBQ", r"1 QBQ is ([\d,]+) qubit", n(c["qubit_per_qbq"])),
            ("authorization size", r"authorization (?:is|of) ([\d,]+) bytes", n(c["auth_bytes"])),
            ("authorizations per block", r"at most ([\d,]+) (?:authorizations|of them|such inputs)", n(c["max_auths_per_block"])),
            ("block size", r"[Aa] block (?:of|is at most) ([\d,]+) bytes", n(c["block_bytes"])),
            ("transaction size", r"transaction (?:is|can be) (?:at most|up to) ([\d,]+) bytes", n(c["tx_bytes"])),
            ("shares per block", r"up to ([\d,]+) shares per block", n(c["shares_per_block"])),
            ("payouts per block", r"at most ([\d,]+) (?:accounts )?(?:per|in each) block", n(c["payouts_per_block"])),
            ("payout eligibility", r"eligible (?:for payout )?([\d,]+) blocks after", n(c["payout_interval"]["mainnet"])),
            ("reward maturity", r"spent ([\d,]+) blocks after the block that paid", n(c["maturity"]["mainnet"])),
            ("Q-ID grace", r"grace period of ([\d,]+) blocks", n(c["qid_grace"]["mainnet"])),
            ("Q-ID period", r"registration lasts ([\d,]+) blocks", n(c["qid_period"]["mainnet"])),
            ("Q-ID opening height", r"opens at block ([\d,]+)", n(c["qid_open"]["mainnet"])),
            ("last subsidy height", r"zero after block ([\d,]+)", n(c["last_subsidy_height"])),
            # table rows: the cell with the name, then the cell with the number
            ("ML-DSA-87 signature", r"ML-DSA-87 signature\s+([\d,]{4,})\b", n(c["ml_sig_bytes"])),
            ("SLH-DSA signature", r"SLH-DSA-SHAKE-256s signature\s+([\d,]{5,})\b", n(c["slh_sig_bytes"])),
            ("key bundle", r"Key bundle\s+([\d,]{4,})\b", n(c["key_bundle_bytes"])),
            ("block target", r"([\d,]+)-second target", n(c["target_spacing"])),
            ("name fee, 3 characters", r"3 characters\s+([\d,]+) QBQ", n(c["name_fee_qbq"][3])),
            # the share inclusion window (section 8.6) and what decision 0002 measured for it
            ("share inclusion window", r"inclusion window (?:of|is) ([\d,]+) blocks", n(c["share_window"])),
            ("upstream share window", r"upstream ([\d,]+)-block window", n(c["share_window_upstream"])),
            ("timing advantage, measured", r"earns about (\d+(?: to \d+)?) percent more", span(*m["advantage_pct"])),
            ("timing advantage under the upstream window", r"could earn about (\d+(?: to \d+)?) percent more", span(*m["upstream_pct"])),
            ("loss on a slow connection", r"lags by (\d+ seconds loses about \d+) percent", f"{m['slow_link_seconds']} seconds loses about {m['slow_link_loss_pct']}"),
            # the difficulty rule (section 8.4, decision 0004) and the simulated figures of its research report
            ("difficulty averaging constant", r"averaging constant `?N = (\d+)", str(c["difficulty_n"])),
            ("difficulty target spacing", r"target spacing `?T = (\d+)", str(c["difficulty_t"])),
            ("difficulty formula", r"D \* (\d+ / \(\d+) \+ s\)", f"{c['difficulty_num']} / ({c['difficulty_den']}"),
            ("backdating peak under LWMA, simulated", r"leaves the difficulty at about ([\d.]+) times the honest level", d["peak_now"]),
            ("recovery under LWMA, simulated", r"the next 90 blocks then take about ([\d.]+) hours", d["hours_now"]),
            ("recovery under the moving average, simulated", r"the next 90 blocks take about ([\d.]+) hours under the moving average", d["hours_a"]),
            ("90 percent peak, simulated", r"the difficulty peaks at ([\d.]+) times what the hashrate justifies", d["peak90_a"]),
            ("best timestamp gain, simulated", r"makes blocks come ([\d.]+) percent faster", d["gain_a"]),
            ("hashrate loss, simulated", r"needs about ([\d.]+) hours for the next 90 blocks under the moving average", d["drop_a"]),
        ]

    def check_numbers(self, where, text):
        if self.spec is None:
            return
        for name, pattern, want in self.rules:
            for m in re.finditer(pattern, text):
                got = m.group(1).rstrip(".,")
                self.rule_hits[name] = self.rule_hits.get(name, 0) + 1
                if got != want:
                    self.err(where, f"{name}: the page says {got}, docs/spec/consensus-v1.md says {want} (\"{m.group(0)[:70]}\")")

    # ---- the documentation portal

    def check_doc_page(self, site, page, where, raw, p):
        path = page["path"]
        side = re.search(r'<nav class="docs-nav".*?</nav>', raw, re.S)
        if not side:
            self.err(where, "documentation page without the sidebar")
        elif f'href="{path}" aria-current="page"' not in side.group(0):
            self.err(where, "the sidebar has no entry for this page marked as the current one")
        crumbs = re.search(r'<nav class="crumbs" aria-label="Breadcrumb">.*?</nav>', raw, re.S)
        if not crumbs or crumbs.group(0).count("<a ") < 3 or 'aria-current="page"' not in crumbs.group(0):
            self.err(where, "breadcrumb is missing or incomplete (Home, Documentation, collection, page)")
        types = set()
        for block in p.ld:
            try:
                for item in json.loads(block).get("@graph", []):
                    types.add(item.get("@type"))
            except ValueError:
                pass
        for need in ("TechArticle", "BreadcrumbList"):
            if need not in types:
                self.err(where, f"JSON-LD has no {need}")
        body = re.search(r"<article[^>]*data-docs-body[^>]*>(.*?)</article>", raw, re.S)
        size = len(htmltext.to_text(body.group(1))) if body else 0
        if page["stub"]:
            if 'rel="prev"' in raw or 'rel="next"' in raw:
                self.err(where, "a stub is not part of the reading order and has no previous or next link")
            return
        self.counts["docs"] += 1
        i = self.doc_order.index(path)
        for rel, has in (("prev", i > 0), ("next", i + 1 < len(self.doc_order))):
            target = self.doc_order[i - 1] if rel == "prev" else (self.doc_order[i + 1] if has else None)
            m = re.search(r'<a class="pn pn-' + rel + r'" rel="' + rel + r'" href="([^"]+)"', raw)
            if has and (not m or m.group(1) != target):
                self.err(where, f"{rel} link is {m.group(1) if m else 'missing'}, expected {target}")
            if not has and m:
                self.err(where, f"unexpected {rel} link on the {'first' if rel == 'prev' else 'last'} page")
        if size < docsite.MIN_TEXT:
            self.err(where, f"only {size} characters of text; a page shorter than {docsite.MIN_TEXT} must be declared a stub")
        if 'class="docs-status"' not in raw:
            self.err(where, "no version and status banner")
        if not re.search(r'class="docs-foot"><a href="https://github\.com/qubiqoin/qubiqoin/', raw):
            self.err(where, "no link to the page's source on GitHub")

    def check_docs_portal(self):
        root = self.dist / "org"
        real = [p["path"] for p in P.docs(include_stubs=False)]
        stubs = [p["path"] for p in P.docs() if p["stub"]]
        f = root / "docs" / "search-index.json"
        try:
            index = json.loads(f.read_text(encoding="utf-8"))["pages"]
        except (OSError, ValueError, KeyError) as e:
            return self.err("org/docs/search-index.json", f"missing or malformed: {e}")
        listed = [e.get("u") for e in index]
        for path in real:
            if path not in listed:
                self.err("org/docs/search-index.json", f"does not cover {path}")
        for path in listed:
            if path in stubs:
                self.err("org/docs/search-index.json", f"lists a stub: {path}")
            elif path not in real:
                self.err("org/docs/search-index.json", f"lists a page that is not a documentation page: {path}")
        if len(listed) != len(set(listed)):
            self.err("org/docs/search-index.json", "a page is listed twice")
        for e in index:
            if not e.get("t") or not e.get("d") or len(e.get("w", "")) < 200:
                self.err("org/docs/search-index.json", f"entry without a title, a description or words: {e.get('u')}")
        hub = self.file_for("org", "/docs/")
        if hub:
            text = hub.read_text(encoding="utf-8")
            for path in real + stubs:
                if f'href="{path}"' not in text:
                    self.err("org/docs/", f"the documentation index does not link {path}")
            at = text.find('id="with-first-release"')
            for path in stubs:
                if at < 0 or f'href="{path}"' not in text[at:]:
                    self.err("org/docs/", f"stub {path} is not listed under \"Published with the first release\"")
        for name, hits in sorted(self.rule_hits.items()):
            self.counts["numbers"] += hits
        if self.spec is not None:
            for name, _, _ in self.rules:
                if not self.rule_hits.get(name):
                    self.err("numbers", f"the rule \"{name}\" matched no sentence on either site; a rule that matches nothing checks nothing")

    def check_assets(self, site):
        root = self.dist / site
        for pattern in ("echange.*", "exchange-*", "market-*", "quote-*", "locked-book.*", "active-wallets.*",
                        "order-tools.*", "img/*-exchange*.png"):
            for f in (root / "s").glob(pattern):
                self.err(site, f"obsolete trading asset in public bundle: {f.name}")
        own = {"https://qubiqoin.com", "https://qubiqoin.org", "https://api.qubiqoin.com"}
        for f in list(root.rglob("*.css")) + list(root.rglob("*.js")):
            where = f"{site}/{f.relative_to(root).as_posix()}"
            text = f.read_text(encoding="utf-8")
            if f.suffix == ".css" and re.search(r"@import", text):
                self.err(where, "@import in CSS")
            for url in re.findall(r"""(?:https?:)?//[A-Za-z0-9.-]+\.[A-Za-z]{2,}[^\s"'`)<>]*""", text):
                if url.startswith("//"):
                    self.err(where, f"protocol-relative URL: {url}")
                    continue
                origin = re.match(r"https?://[^/]+", url).group(0)
                if origin in own or url.startswith(LINK_ALLOW + ID_ALLOW):
                    continue
                if f.name == "config.js" and re.match(r"http://(127\.0\.0\.1|localhost)(:\d+)?", url):
                    continue            # a local preview build
                self.err(where, f"foreign URL in {f.suffix[1:].upper()}: {url}")
            if f.suffix == ".css":
                for ref in re.findall(r"url\(\s*[\"']?([^\"')]+)", text):
                    if ref.startswith("data:"):
                        self.err(where, "data: URL in CSS (blocked by img-src/font-src 'self')")
                    else:
                        # Root-relative CSS URLs resolve within each generated site.
                        path = ref.split("?")[0].split("#")[0]
                        base = root if path.startswith("/") else f.parent
                        target = (base / path.lstrip("/")).resolve()
                        if not target.is_relative_to(root.resolve()) or not target.is_file():
                            self.err(where, f"CSS references a missing file: {ref}")
            if f.suffix == ".js":
                for m in re.finditer(r"""(?:\bfrom\s*|\bimport\s*\(\s*|\bimport\s+)["'](\.{1,2}/[^"']+)["']""", text):
                    if not (f.parent / m.group(1).split("?")[0]).resolve().is_file():
                        self.err(where, f"module imports a missing file: {m.group(1)}")
                if re.search(r"\beval\s*\(|new\s+Function\s*\(|document\.write\s*\(", text):
                    self.err(where, "eval, new Function or document.write")

    def check_spec_js(self, site):
        """The constants the scripts quote are the specification's: the built /s/spec.js and the tracked source file."""
        if self.spec is None:
            return
        keys = None
        for where, f in ((f"{site}/s/spec.js", self.dist / site / "s" / "spec.js"), ("website/shared/spec.js", WEBSITE / "shared" / "spec.js")):
            try:
                text = f.read_text(encoding="utf-8")
                data = json.loads(text[text.index("export default") + len("export default"):].rstrip().rstrip(";"))
            except (OSError, ValueError) as e:
                self.err(where, f"missing or not readable: {e}")
                continue
            for k, v in data.items():
                want = self.spec.get(k)
                want = {str(a): b for a, b in want.items()} if isinstance(want, dict) else want
                if want != v:
                    self.err(where, f"{k} is {v}, docs/spec/consensus-v1.md gives {want}")
            keys = keys or set(data)
            if set(data) != keys:
                self.err(where, "the built and the tracked spec.js name different constants")
        for name in ("ml_sig_bytes", "slh_sig_bytes", "auth_bytes", "share_window"):
            if keys is not None and name not in keys:
                self.err(f"{site}/s/spec.js", f"the constant {name} is missing")

    # ---- the guides to the programs: nothing typed by hand

    PROGRAMS = ("qubiqoind", "qubiqoin-miner", "qubiqoin-walletd", "qubiqoin-wallet-cli")
    GUIDES = {"dna/run-a-full-dna.md": ("qubiqoind",), "mining/run-the-miner.md": ("qubiqoin-miner",),
              "wallet/command-line-wallet.md": ("qubiqoin-wallet-cli",),
              "integrate/zero-to-deposits.md": ("qubiqoin-walletd", "qubiqoin-wallet-cli", "qubiqoind")}

    def check_guides(self):
        help_dir, rec_dir = WEBSITE / "data" / "help", WEBSITE / "data" / "recorded"
        option = re.compile(r"(?<![\w-])--[a-z][a-z0-9-]*")
        accepts, commands = {}, set()
        for prog in self.PROGRAMS:
            files = sorted(help_dir.glob(prog + "*.txt"))
            if not (help_dir / f"{prog}.txt").is_file():
                self.err("website/data/help", f"{prog}.txt is missing. Record it: python website/dev/record.py help")
                continue
            accepts[prog] = {"--help", "--version"} | {o for f in files for o in option.findall(f.read_text(encoding="utf-8"))}
        if "qubiqoin-wallet-cli" in accepts:
            main = (help_dir / "qubiqoin-wallet-cli.txt").read_text(encoding="utf-8")
            commands = set(re.findall(r"(?m)^  ([a-z][a-z-]*)\s{2,}\S", main.split("Options:")[0]))
        if len(accepts) != len(self.PROGRAMS):
            return

        def check_line(where, line):
            for m in re.finditer(r"\b(" + "|".join(self.PROGRAMS) + r")\b(?![-\w])([^\n`|]*)", line):
                prog, rest = m.group(1), m.group(2)
                for o in option.findall(rest):
                    if o not in accepts[prog]:
                        self.err(where, f"{prog} is shown with {o}, which its --help does not list")
                if prog == "qubiqoin-wallet-cli":
                    words = [w for w in re.sub(r"--(?:network|wallet|node)\s+\S+", " ", rest).split() if not w.startswith("-")]
                    if words and re.fullmatch(r"[a-z][a-z-]*", words[0]) and words[0] not in commands and where.startswith("website/data/recorded"):
                        self.err(where, f"qubiqoin-wallet-cli has no command \"{words[0]}\"")

        for f in sorted(rec_dir.glob("*.txt")):
            where = f"website/data/recorded/{f.name}"
            text = f.read_text(encoding="utf-8")
            self.counts["recorded"] = self.counts.get("recorded", 0) + 1
            for line in text.split("\n"):
                if line.startswith("$ "):
                    check_line(where, line)
            if "__cookie__:" in text or "Basic " in text or len(re.findall(r"(?m)^\s*\d{1,2}[.:)]?\s+[a-z]{3,8}\s*$", text)) >= 12:
                self.err(where, "holds a credential or something shaped like a recovery phrase")
            if re.search(r"[A-Za-z]:\\|\\Users\\|/Users/|/home/", text):
                self.err(where, "holds a path of the machine it was recorded on")
        for name, progs in self.GUIDES.items():
            f = WEBSITE / "docs" / name
            where = f"website/docs/{name}"
            if not f.is_file():
                self.err(where, "the guide is missing")
                continue
            text = f.read_text(encoding="utf-8")
            allowed = set().union(*(accepts[p] for p in progs))
            for o in sorted(set(option.findall(text))):
                if o not in allowed:
                    self.err(where, f"mentions {o}, which the --help of {', '.join(progs)} does not list")
            for line in text.split("\n"):
                check_line(where, line)
            for kind, ref in re.findall(r"(?m)^\{\{(recorded|help):([A-Za-z0-9_ -]+)\}\}\s*$", text):
                if not ((help_dir if kind == "help" else rec_dir) / (ref.strip().replace(" ", "_") + ".txt")).is_file():
                    self.err(where, f"includes {kind}:{ref}, which was not recorded")
            if "{{recorded:" not in text:
                self.err(where, "shows no recorded run")
        # the recorded --help texts are what the built programs print today (only where the programs are present)
        binaries = os.environ.get("QBQ_DOC_BIN_DIR")
        bin_dir = pathlib.Path(binaries) if binaries else WEBSITE.parent / ".local" / "wt-target" / "release"
        if binaries and not bin_dir.is_dir():
            self.err("QBQ_DOC_BIN_DIR", "directory of release programs does not exist")
        exe = ".exe" if sys.platform.startswith("win") else ""
        if binaries and any(not (bin_dir / (p + exe)).is_file() for p in self.PROGRAMS):
            self.err("QBQ_DOC_BIN_DIR", "missing one or more programs for --help verification")
        if all((bin_dir / (p + exe)).is_file() for p in self.PROGRAMS):
            for f in sorted(help_dir.glob("*.txt")):
                if f.name == "versions.txt":
                    continue
                parts = f.stem.split("_")
                try:
                    r = subprocess.run([str(bin_dir / (parts[0] + exe)), *parts[1:], "--help"], capture_output=True, text=True, timeout=30)
                except (OSError, subprocess.TimeoutExpired) as e:
                    self.err(f"website/data/help/{f.name}", f"the program could not be run: {e}")
                    continue
                now = (r.stdout + r.stderr).replace("\r\n", "\n")
                for p in self.PROGRAMS:
                    now = now.replace(p + ".exe", p)
                now = re.sub(r"[ \t]+$", "", now, flags=re.M)
                if now.strip("\n") != f.read_text(encoding="utf-8").strip("\n"):
                    self.err(f"website/data/help/{f.name}", "differs from what the program prints today. Record it again: python website/dev/record.py help")
                self.counts["help"] = self.counts.get("help", 0) + 1

    def check_site_files(self, site):
        root = self.dist / site
        base = P.SITES[site]["url"]
        sm = root / "sitemap.xml"
        locs = re.findall(r"<loc>([^<]+)</loc>", sm.read_text(encoding="utf-8")) if sm.is_file() else []
        if not sm.is_file():
            self.err(site, "sitemap.xml is missing")
        want = [base + p["path"] for p in P.public(site)]
        for loc in locs:
            self.counts["sitemap"] += 1
            if not loc.startswith(base + "/") or self.file_for(site, loc[len(base):]) is None:
                self.err(f"{site}/sitemap.xml", f"entry does not exist on disk: {loc}")
        for p in P.by_site(site):
            if (p["stub"] or p["hidden"]) and base + p["path"] in locs:
                self.err(f"{site}/sitemap.xml", f"a stub or hidden page is listed: {p['path']}")
        if sorted(locs) != sorted(want):
            self.err(f"{site}/sitemap.xml", "entries differ from the real pages of the page map")
        if sm.is_file():
            sources = re.findall(r"<image:loc>([^<]+)</image:loc>", sm.read_text(encoding="utf-8"))
            if not sources:
                self.err(site, "no walkthrough images in sitemap")
            for src in sources:
                if not src.startswith(base + "/s/img/") or self.file_for(site, src[len(base):]) is None:
                    self.err(f"{site}/sitemap.xml", f"missing walkthrough image: {src}")
        robots = (root / "robots.txt").read_text(encoding="utf-8") if (root / "robots.txt").is_file() else ""
        if f"Sitemap: {base}/sitemap.xml" not in robots or "Allow: /" not in robots:
            self.err(f"{site}/robots.txt", "must allow everything and point to the sitemap")
        if re.search(r"^Disallow: *\S", robots, re.M):
            self.err(f"{site}/robots.txt", "disallows something")
        llms = (root / "llms.txt").read_text(encoding="utf-8") if (root / "llms.txt").is_file() else ""
        if not llms.startswith("# "):
            self.err(f"{site}/llms.txt", "missing or malformed")
        full = (root / "llms-full.txt").read_text(encoding="utf-8") if (root / "llms-full.txt").is_file() else ""
        if not full.startswith("# "):
            self.err(f"{site}/llms-full.txt", "missing or malformed")
        for p in P.by_site(site):
            listed = f"URL: {base}{p['path']}\n" in full
            if (p["stub"] or p["hidden"]) and listed:
                self.err(f"{site}/llms-full.txt", f"contains a stub or hidden page: {p['path']}")
            if not (p["stub"] or p["hidden"]) and not listed:
                self.err(f"{site}/llms-full.txt", f"does not contain {p['path']}")
        full_low = full.lower()
        for quoted in QUOTED_SPEC:
            full_low = full_low.replace(quoted, " ")
        for phrase in FORBIDDEN:
            if phrase in full_low:
                self.err(f"{site}/llms-full.txt", f"forbidden phrase: \"{phrase.strip()}\"")
        for p in P.by_site(site):
            if (p["stub"] or p["hidden"]) and base + p["path"] in llms:
                self.err(f"{site}/llms.txt", f"lists a stub or hidden page: {p['path']}")
        for phrase in FORBIDDEN:
            if phrase in llms.lower():
                self.err(f"{site}/llms.txt", f"forbidden phrase: \"{phrase.strip()}\"")
        sec = root / ".well-known" / "security.txt"
        text = sec.read_text(encoding="utf-8") if sec.is_file() else ""
        if "Contact: https://github.com/qubiqoin/qubiqoin/security/advisories/new" not in text:
            self.err(f"{site}/.well-known/security.txt", "Contact is missing or wrong")
        m = re.search(r"^Expires: (\d{4}-\d{2}-\d{2})T", text, re.M)
        if not m:
            self.err(f"{site}/.well-known/security.txt", "Expires is missing")
        else:
            days = (datetime.date.fromisoformat(m.group(1)) - datetime.date.today()).days
            if not 300 <= days <= 366:
                self.err(f"{site}/.well-known/security.txt", f"Expires is {days} days away, expected about one year")
        man = root / "site.webmanifest"
        try:
            data = json.loads(man.read_text(encoding="utf-8"))
            for icon in data.get("icons", []):
                if self.file_for(site, icon["src"]) is None:
                    self.err(f"{site}/site.webmanifest", f"icon does not exist: {icon['src']}")
            if not data.get("icons"):
                self.err(f"{site}/site.webmanifest", "no icons")
        except (OSError, ValueError, KeyError) as e:
            self.err(f"{site}/site.webmanifest", f"missing or malformed: {e}")
        for name in ("favicon.ico", "config.js", "404.html", "data/devices.json"):
            if not (root / name).is_file():
                self.err(site, f"{name} is missing")
        try:
            devices = json.loads((root / "data" / "devices.json").read_text(encoding="utf-8"))
            for d in devices.get("devices", []):
                if not d.get("source") or not d.get("measured_on"):
                    self.err(f"{site}/data/devices.json", f"device without a source or a date: {d.get('name')}")
        except (OSError, ValueError) as e:
            self.err(f"{site}/data/devices.json", f"malformed: {e}")

    def check_download(self):
        file = self.file_for("org", "/download/")
        if file is None:
            return
        text = re.sub(r"\s+", " ", " ".join(self.page(file).text))
        html_text = file.read_text(encoding="utf-8")
        if "dl-file" in html_text:      # built from a release manifest
            if "Unverified preview" in text:
                self.err("org/download/", "the download page was built from an UNVERIFIED manifest: never publish this build")
            return
        if "No release has been published yet" not in text:
            self.err("org/download/", "with no release manifest the page must say: No release has been published yet")
        if re.search(r"\b[0-9a-f]{64}\b", html_text.split("<main", 1)[-1]):
            self.err("org/download/", "a checksum is shown although there is no release manifest")
        if re.search(r"\.(exe|msi|zip|tar\.gz|deb|AppImage|dmg|pkg)\b", html_text.split("<main", 1)[-1], re.I):
            self.err("org/download/", "a file is named although there is no release manifest")
        if re.search(r"\bv?\d+\.\d+\.\d+\b", text.split("Skip to content", 1)[-1].split("Use QBQ", 1)[0]):
            self.err("org/download/", "a version number is shown although there is no release manifest")
        for href in self.page(file).links:
            if "/releases/download/" in href or re.search(r"\.(dmg|pkg|ipa)$", href):
                self.err("org/download/", f"a download link is present: {href}")

    def run(self):
        titles, descriptions = {}, {}
        for site in P.SITES:
            if not (self.dist / site).is_dir():
                self.err(site, f"{self.dist / site} does not exist. Run python website/build.py first.")
                continue
            for page in P.by_site(site):
                p = self.check_page(site, page)
                if p and p.titles:
                    titles.setdefault(p.titles[0].strip(), []).append(site + page["path"])
                if p and p.descriptions:
                    descriptions.setdefault(p.descriptions[0].strip(), []).append(site + page["path"])
            built = {f.relative_to(self.dist / site).as_posix() for f in (self.dist / site).rglob("*.html") if "assets" not in f.relative_to(self.dist / site).parts}
            known = {(p["path"].lstrip("/") if p["path"].endswith(".html") else (p["path"].strip("/") + "/index.html").lstrip("/")) for p in P.by_site(site)}
            for extra in sorted(built - known):
                self.err(site, f"an HTML file that is not in the page map: {extra}")
            self.check_assets(site)
            self.check_spec_js(site)
            self.check_site_files(site)
        for kind, table in (("title", titles), ("description", descriptions)):
            for value, where in table.items():
                if len(where) > 1:
                    self.err(", ".join(where), f"the same {kind} on several pages: {value[:60]}")
        self.check_download()
        self.check_guides()
        if (self.dist / "org").is_dir():
            self.check_docs_portal()
        return self.errors


def main(argv=None):
    ap = argparse.ArgumentParser(description="Static checks of the built QUBIQOIN sites.")
    ap.add_argument("--dist", default=str(WEBSITE / "dist"))
    args = ap.parse_args(argv)
    c = Checker(pathlib.Path(args.dist).resolve())
    errors = c.run()
    for e in errors:
        print("FAIL", e)
    for note in c.notes:
        print("NOTE", note)
    n = c.counts
    print(f"checked {n['pages']} pages ({len(P.by_site('com'))} com, {len(P.by_site('org'))} org), {n['links']} links, {n['anchors']} anchors, "
          f"{n['resources']} resource references, {n['sitemap']} sitemap entries")
    print(f"documentation: {n['docs']} pages with sidebar, breadcrumb, previous and next, search index and minimum length; "
          f"{n['numbers']} quoted numbers compared with docs/spec/consensus-v1.md")
    print(f"guides: {n.get('recorded', 0)} recorded sessions checked against the programs' --help; "
          + (f"{n['help']} recorded --help texts equal what the programs print today" if n.get("help") else "the programs are not built here, so the recorded --help texts were not compared"))
    print("check.py: OK, 0 problems" if not errors else f"check.py: {len(errors)} problems")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
