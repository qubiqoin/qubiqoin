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
    the two NIST standards);
  * no inline script (JSON-LD data blocks excepted: they are not executable), no on*=
    attribute, no style= attribute and no <style> element, so the pages run under
    Content-Security-Policy "script-src 'self'; style-src 'self'";
  * every sitemap entry exists on disk, no stub and no 404 page is in a sitemap, every real
    page is; robots.txt points to the sitemap; llms.txt, site.webmanifest and
    .well-known/security.txt are present and well formed;
  * the forbidden phrases do not appear, and no text of the upstream project leaked through;
  * a page that uses the word DNA in its content explains it once;
  * with no release manifest, the download page shows no file, no checksum and no version.
"""
import argparse
import datetime
import json
import pathlib
import re
import sys
from html.parser import HTMLParser
from urllib.parse import urlparse

DEV = pathlib.Path(__file__).resolve().parent
WEBSITE = DEV.parent
sys.path.insert(0, str(WEBSITE))

import pages as P       # noqa: E402

HOSTS = {"qubiqoin.com": "com", "qubiqoin.org": "org"}
LINK_ALLOW = ("https://github.com/qubiqoin/qubiqoin", "https://github.com/genoryn/genoryn", "https://csrc.nist.gov/pubs/fips/204/final",
              "https://csrc.nist.gov/pubs/fips/205/final")
# URLs that may appear as identifiers inside JSON-LD or as XML namespaces: nothing is loaded from them.
ID_ALLOW = ("https://schema.org", "https://spdx.org/licenses/", "http://www.w3.org/")
FORBIDDEN = ["most secure", "number one", "#1 ", "unbreakable", "quantum-proof forever", "quantum proof forever", "mining is profitable",
             "price prediction", "guaranteed profit", "guaranteed return", "will be listed", "listed on binance", "official partner",
             "audited by", "fully audited", "military-grade", "military grade", "bank-grade", "100% secure", "risk-free", "risk free"]
UPSTREAM_LEAKS = ["GNR", "zk-STARK", "zkSTARK", "genoryn.io", "krypton-miner", "kryptond", "Zarazi", "shielded transfer", "private by default",
                  "private-by-default", "hidden amount"]
DNA_SENTENCE = "DNA is what QUBIQOIN Network calls a node"
VOID = {"area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"}


class Page(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.ids, self.links, self.resources, self.errors = set(), [], [], []
        self.h1 = 0
        self.titles, self.descriptions, self.canonicals = [], [], []
        self.lang = None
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
        elif tag == "h1":
            self.h1 += 1
        elif tag == "title":
            self.in_title = True
            self.titles.append("")
        elif tag == "style":
            self.errors.append("<style> element (blocked by style-src 'self')")
        elif tag == "meta":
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
            ref = a.get("href") or a.get("xlink:href") or ""
            if not ref.startswith("#"):
                self.errors.append(f"<use> references another document: {ref}")
            else:
                self.links.append(ref)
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
        self.counts = {"pages": 0, "links": 0, "anchors": 0, "resources": 0, "sitemap": 0}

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
            elif href.startswith(LINK_ALLOW):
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
        want = P.SITES[site]["url"] + path
        if p.canonicals != [want]:
            self.err(where, f"canonical is {p.canonicals}, expected exactly [{want}]")
        if (page["stub"] or page["hidden"]) != ("noindex" in p.robots):
            self.err(where, f"robots is {p.robots!r}: stubs and the 404 page are noindex, real pages are not")
        if page["stub"] and P.STUB_NOTE not in " ".join(p.text):
            self.err(where, "a stub must say: " + P.STUB_NOTE)
        if "Content-Security-Policy" not in raw:
            self.err(where, "no Content-Security-Policy meta")
        for href in p.links:
            self.check_link(where, site, path, href)
        for kind, ref, absolute_ok in p.resources:
            self.check_resource(where, site, kind, ref, absolute_ok)
        for block in p.ld:
            try:
                data = json.loads(block)
            except ValueError as e:
                self.err(where, f"JSON-LD is not valid JSON: {e}")
                continue
            for url in re.findall(r"https?://[^\s\"'<>\\]+", json.dumps(data)):
                host = urlparse(url).netloc
                if host not in HOSTS and not url.startswith(LINK_ALLOW + ID_ALLOW):
                    self.err(where, f"JSON-LD names a foreign URL: {url}")
        text = re.sub(r"\s+", " ", " ".join(p.text))
        meta = " ".join(p.titles + p.descriptions)
        low = (text + " " + meta).lower()
        for phrase in FORBIDDEN:
            if phrase in low:
                self.err(where, f"forbidden phrase: \"{phrase.strip()}\"")
        for leak in UPSTREAM_LEAKS:
            if re.search(r"(?<![A-Za-z])" + re.escape(leak) + r"(?![A-Za-z])", text + " " + meta):
                self.err(where, f"text of the upstream project: \"{leak}\"")
        main = re.sub(r"\s+", " ", " ".join(p.main_text))
        if re.search(r"\bDNA\b", main) and DNA_SENTENCE not in main and not page["hidden"]:
            self.err(where, "uses the word DNA without explaining it once: \"" + DNA_SENTENCE + ".\"")
        return p

    def check_assets(self, site):
        root = self.dist / site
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
                    elif not (f.parent / ref.split("?")[0].split("#")[0]).resolve().is_file():
                        self.err(where, f"CSS references a missing file: {ref}")
            if f.suffix == ".js":
                for m in re.finditer(r"""(?:\bfrom\s*|\bimport\s*\(\s*|\bimport\s+)["'](\.{1,2}/[^"']+)["']""", text):
                    if not (f.parent / m.group(1).split("?")[0]).resolve().is_file():
                        self.err(where, f"module imports a missing file: {m.group(1)}")
                if re.search(r"\beval\s*\(|new\s+Function\s*\(|document\.write\s*\(", text):
                    self.err(where, "eval, new Function or document.write")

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
        robots = (root / "robots.txt").read_text(encoding="utf-8") if (root / "robots.txt").is_file() else ""
        if f"Sitemap: {base}/sitemap.xml" not in robots or "Allow: /" not in robots:
            self.err(f"{site}/robots.txt", "must allow everything and point to the sitemap")
        if re.search(r"^Disallow: *\S", robots, re.M):
            self.err(f"{site}/robots.txt", "disallows something")
        llms = (root / "llms.txt").read_text(encoding="utf-8") if (root / "llms.txt").is_file() else ""
        if not llms.startswith("# "):
            self.err(f"{site}/llms.txt", "missing or malformed")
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
            self.check_site_files(site)
        for kind, table in (("title", titles), ("description", descriptions)):
            for value, where in table.items():
                if len(where) > 1:
                    self.err(", ".join(where), f"the same {kind} on several pages: {value[:60]}")
        self.check_download()
        return self.errors


def main(argv=None):
    ap = argparse.ArgumentParser(description="Static checks of the built QUBIQOIN sites.")
    ap.add_argument("--dist", default=str(WEBSITE / "dist"))
    args = ap.parse_args(argv)
    c = Checker(pathlib.Path(args.dist).resolve())
    errors = c.run()
    for e in errors:
        print("FAIL", e)
    n = c.counts
    print(f"checked {n['pages']} pages ({len(P.by_site('com'))} com, {len(P.by_site('org'))} org), {n['links']} links, {n['anchors']} anchors, "
          f"{n['resources']} resource references, {n['sitemap']} sitemap entries")
    print("check.py: OK, 0 problems" if not errors else f"check.py: {len(errors)} problems")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
