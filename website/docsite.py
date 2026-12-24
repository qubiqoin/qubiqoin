"""The documentation portal of qubiqoin.org/docs/: rendering of every documentation page.

A page's body comes from one of the sources named in docsmap.py. Around it this module puts
the portal: a sidebar grouped by collection, breadcrumbs, a status banner, an on-page table
of contents with permanent anchors, previous and next links and a link to the page's source
on GitHub. It also builds the static search index that docs.js searches in the browser.

Directives in hand-written Markdown (each on a line of its own unless noted)
  {{include:PATH#HEADING}}           the section of a repository document under that heading, word for word
  {{include:PATH#HEADING|table:N}}   only its N-th table
  {{diagram:NAME}}                   a diagram of diagrams.py
  {{eras_table}} {{limits_table}} {{network_table}} {{tags_consensus}} {{emission}}   generated from the specification
  {{spec:KEY}}                       (inline) one constant of the specification, formatted
"""
import html
import json
import pathlib
import re

import diagrams
import docsmap
import visual_guides
import htmltext
import md
import pages as P
import specdata
from icons import ic

ROOT = pathlib.Path(__file__).resolve().parent
REPO_ROOT = ROOT.parent
SPEC_MD = REPO_ROOT / "docs" / "spec" / "consensus-v1.md"
API_MD = REPO_ROOT / "docs" / "spec" / "api.md"
DNA_SENTENCE = "DNA is what QUBIQOIN Network calls a node"
MIN_TEXT = 900          # characters of body text below which a page is not worth publishing (check.py enforces it)

# Passages of repository documents that are changed when rendered. The page says so, in the words of "note".
REPO_EDITS = {
    "docs/mining/README.md": {
        "note": "with one sentence that names an upstream program reworded",
        "edits": [("It is derived from Genoryn Krypton's `krypton-miner`.", "It is derived from the miner of Genoryn Krypton.")]},
    # The file still calls the two reward findings open. Decision 0002 (the 4-block share window) has settled them since.
    "docs/integration/exchanges.md": {
        "note": "with one passage brought up to date: the file still calls the two reward findings open, and decision 0002 has since reduced them with a share inclusion window of 4 blocks",
        "edits": [("3. **Known open findings.** Two economic findings inherited from the\n   upstream reward design (share withholding, and a block finder's excess\n   share weight) are open and listed in `docs/known-reference-findings.md`.",
                   "3. **Known findings.** Two economic findings inherited from the\n   upstream reward design (share withholding, and a block finder's excess\n   share weight) were measured and reduced by one rule change, a share\n   inclusion window of 4 blocks. They are listed in `docs/known-reference-findings.md`.")]},
}

# The node's API contract and its recorded examples still describe a relay of name-market messages
# (/v1/names/market) and the mount point of a swap board (/v1/swap/*, answering 501). Neither is a
# service of QUBIQOIN, so these documents are rendered without those passages, and the page says so.
WITHOUT_MARKET = {"docs/spec/api.md", "docs/integration/rpc-examples.md"}
WITHOUT_MARKET_NOTE = "without the passages about a name-market relay and a swap board, which are not services of QUBIQOIN"
_MARKET = re.compile(r"/v1/names/market|/v1/swap\b|name-market|[Ss]wap board|^\|\s*market\s*\|")


def without_market(text):
    """`text` (Markdown) without every heading section, paragraph and table row that is about the
    name market or the swap board."""
    out, para, skip, fence = [], [], None, False

    def flush():
        if not any(_MARKET.search(line) for line in para):
            out.extend(para)
        para.clear()

    for line in text.replace("\r\n", "\n").split("\n"):
        heading = None if fence else re.match(r"^(#{1,6})\s", line)
        if line.startswith("```"):
            fence = not fence
        if heading:
            flush()
            level = len(heading.group(1))
            if skip is not None and level > skip:
                continue
            skip = level if _MARKET.search(line) else None
            if skip is None:
                out.append(line)
            continue
        if skip is not None:
            continue
        if fence or line.startswith("```"):
            flush()
            out.append(line)
        elif line.lstrip().startswith("|"):
            flush()
            if not _MARKET.search(line):
                out.append(line.replace("`swap/*`, ", ""))
        elif line.strip():
            para.append(line)
        else:
            flush()
            out.append(line)
    flush()
    return "\n".join(out)


SPEC_RELATED = {
    "doc-spec-conventions": ["doc-tags", "doc-vectors"],
    "doc-spec-networks": ["doc-dna-ports", "doc-tx-addresses"],
    "doc-spec-pqdual": ["doc-pq", "doc-pq-algorithms", "doc-pq-costs"],
    "doc-spec-policies": ["doc-contracts", "doc-c-limits"],
    "doc-spec-transactions": ["doc-tx", "doc-tx-outputs", "doc-tx-witness"],
    "doc-spec-sighash": ["doc-pq-signed", "doc-tx-sighash"],
    "doc-spec-addresses": ["doc-tx-addresses", "doc-pq-commitments"],
    "doc-spec-blocks": ["doc-light", "doc-dna-storage"],
    "doc-spec-pow": ["doc-mining-kryptohash", "doc-mining-hardware"],
    "doc-spec-difficulty": ["doc-mining-difficulty", "doc-mining-kryptohash", "doc-mining-calculator"],
    "doc-spec-shares": ["doc-mining-shares", "doc-mining-economics"],
    "doc-spec-qid": ["doc-qid", "doc-qid-commit", "doc-qid-expiry"],
    "doc-spec-rewards": ["doc-rewards", "doc-mining-shares", "doc-money-invariant", "doc-money-schedule"],
    "doc-spec-filters": ["doc-light-filters"],
    "doc-spec-upgrades": ["doc-pq-migration"],
    "doc-spec-genesis": ["doc-money-fair"],
    "doc-spec-limits": ["doc-tx", "doc-c-multisig"],
}


def e(s):
    return html.escape(str(s), quote=True)


class Docs:
    def __init__(self, build):
        self.b = build
        self.c = specdata.load()
        # measured figures of decision 0002 (the share inclusion window), quoted with {{spec:measured_...}}
        m = specdata.reward_measurements()
        span = lambda lo, hi: str(lo) if lo == hi else f"{lo} to {hi}"      # noqa: E731
        self.c.update({"measured_timing_pct": span(*m["advantage_pct"]), "measured_timing_upstream_pct": span(*m["upstream_pct"]),
                       "measured_slow_link_seconds": m["slow_link_seconds"], "measured_slow_link_loss_pct": m["slow_link_loss_pct"],
                       "measured_very_slow_link_seconds": m["very_slow_link_seconds"], "measured_very_slow_link_loss_pct": m["very_slow_link_loss_pct"]})
        self.eras = specdata.eras(self.c)
        self.spec = SPEC_MD.read_text(encoding="utf-8")
        self.api = without_market(API_MD.read_text(encoding="utf-8"))
        self.by_key = {p["key"]: p for p in P.docs()}
        self.order = [self.by_key[d["key"]] for d in docsmap.reading_order()]
        self.index = {}             # key -> search entry
        self.text = {}              # key -> plain text of the body
        self.cache = {}             # (site, key) -> (body html, toc)

    # ------------------------------------------------------------------ small helpers

    def href(self, site, key):
        return self.b.site_base(site, "org") + self.by_key[key]["path"]

    def raw(self, markup):
        """Markup for a Markdown source: passes through md.render untouched."""
        return "\n\n<!--html-->\n" + markup + "\n<!--/html-->\n\n"

    def fmt(self, key):
        """One constant of the specification, formatted for text."""
        net = None
        if "." in key:
            key, net = key.split(".", 1)
        if key not in self.c:
            if key.endswith("_qbq") and key[:-4] in self.c:
                return specdata.qbq(self.c[key[:-4]], self.c)       # a qubit amount written in QBQ
            self.b.fail(f"{{{{spec:{key}}}}}: the specification data has no such constant")
        v = self.c[key]
        if isinstance(v, dict):
            net = net or "mainnet"
            if net not in v and net.isdigit() and int(net) in v:
                net = int(net)
            if net not in v:
                self.b.fail(f"{{{{spec:{key}.{net}}}}}: no such entry")
            v = v[net]
        return f"{v:,}" if isinstance(v, int) else str(v)

    # ------------------------------------------------------------------ generated blocks

    def eras_table(self):
        c = self.c
        rows = ["| Era | First block | Last block | Subsidy per block (QBQ) | Issued in the era (QBQ) | Issued by its end (QBQ) |",
                "|---:|---:|---:|---:|---:|---:|"]
        for r in self.eras:
            rows.append(f"| {r['era']} | {r['first']:,} | {r['last']:,} | {specdata.qbq(r['subsidy'], c)} | "
                        f"{specdata.qbq(r['issued'], c)} | {specdata.qbq(r['total'], c)} |")
        last = self.eras[-1]
        rows.append(f"| {last['era'] + 1} and later | {last['last'] + 1:,} | | 0 | 0 | {specdata.qbq(last['total'], c)} |")
        return "\n".join(rows)

    def limits_table(self):
        c = self.c
        rows = [("Block", f"{c['block_bytes']:,} bytes (4 MiB), every byte counted"),
                ("Transaction", f"{c['tx_bytes']:,} bytes"),
                ("Policy", f"{c['policy_bytes']:,} bytes"),
                ("Branches per policy", c["branches_per_policy"]),
                ("Keys per branch", c["keys_per_branch"]),
                ("Shares per block", c["shares_per_block"]),
                ("Payouts per block", c["payouts_per_block"]),
                ("DATA payload", f"{c['data_bytes']} bytes"),
                ("Name length", f"{c['name_min']} to {c['name_max']} bytes"),
                ("One participant authorization", f"{c['auth_bytes']:,} bytes"),
                ("Authorizations in one transaction, at most", c["tx_bytes"] // c["auth_bytes"]),
                ("Authorizations in one block, at most", c["max_auths_per_block"])]
        return "| Limit | Value |\n|---|---:|\n" + "\n".join(f"| {a} | {b} |" for a, b in rows)

    def network_table(self):
        c = self.c
        nets = ("mainnet", "testnet", "devnet")
        rows = [("Address prefix", [f"`{c['hrp'][n]}1`" for n in nets]),
                ("Peer-to-peer port", [c["p2p_port"][n] for n in nets]),
                ("API port (REST and JSON-RPC)", [c["api_port"][n] for n in nets]),
                ("Wallet daemon port", [c["api_port"][n] + 1 for n in nets]),
                ("Payout eligibility (blocks)", [c["payout_interval"][n] for n in nets]),
                ("Reward maturity (blocks)", [c["maturity"][n] for n in nets]),
                ("Q-ID opens at height", [f"{c['qid_open'][n]:,}" for n in nets]),
                ("Q-ID period (blocks)", [f"{c['qid_period'][n]:,}" for n in nets]),
                ("Q-ID grace (blocks)", [f"{c['qid_grace'][n]:,}" for n in nets])]
        return ("| | Mainnet | Testnet | Devnet |\n|---|---:|---:|---:|\n"
                + "\n".join(f"| {label} | " + " | ".join(str(v) for v in vals) + " |" for label, vals in rows))

    def tags_consensus(self):
        """Every Qubiqoin/... tag written in the consensus specification, with the section of its first use."""
        section, found = "", {}
        for line in self.spec.split("\n"):
            m = re.match(r"^#{2,4} ((\d+)(\.\d+)*)\.? ", line)
            if m:
                section = m.group(1)
            for tag in re.findall(r"Qubiqoin/[A-Za-z0-9/_-]+", line):
                found.setdefault(tag.rstrip("/"), section)
            if "KryptoHash/v1/epoch-seed" in line:
                found.setdefault("KryptoHash/v1/epoch-seed", section)
        if "Qubiqoin/mmr/leaf|node|bag|root" in self.spec:
            raise specdata.SpecError("the MMR tags are composed in the specification again; update tags_consensus")
        for base in ("Qubiqoin/txroot", "Qubiqoin/witnessroot"):
            if base in found:
                found[base + "/empty"] = found[base]
                found[base + "/node"] = found[base]
        rows = sorted(found.items(), key=lambda kv: ([int(x) for x in kv[1].split(".")], kv[0]))
        return "| Tag | Section |\n|---|---:|\n" + "\n".join(f"| `{t}` | {s} |" for t, s in rows)

    def emission(self):
        svg = diagrams.emission_svg(self.c, self.eras)
        shown = self.eras[:8]
        data = (f' data-interval="{self.c["halving_interval"]}" data-cap="{self.c["max_supply"]}"'
                f' data-subsidy="{",".join(str(r["subsidy"]) for r in shown)}" data-total="{",".join(str(r["total"]) for r in shown)}"'
                f' data-unit="{self.c["qubit_per_qbq"]}"')
        return (f'<figure class="emission" data-emission{data}>'
                '<div class="em-stage">' + svg + '<canvas class="em-canvas" aria-hidden="true" hidden></canvas>'
                '<div class="em-labels" aria-hidden="true"></div></div>'
                '<figcaption><span class="em-state" data-em-state>Schedule only: the bars are the consensus formula, and no current height is marked.</span> '
                'The exact figure for every era is in the supply schedule table.</figcaption></figure>')

    # ------------------------------------------------------------------ directives of hand-written Markdown

    def include(self, m):
        path, heading, mod = m.group(1), m.group(2), m.group(3)
        f = (REPO_ROOT / path).resolve()
        if REPO_ROOT not in f.parents or not f.is_file():
            self.b.fail(f"include: {path} is not a document of this repository")
        source = f.read_text(encoding="utf-8")
        body = md.section(without_market(source) if path in WITHOUT_MARKET else source, heading)
        if body is None:
            self.b.fail(f"include: {path} has no heading '{heading}'")
        if mod:
            n = int(mod.split(":")[1])
            found = md.tables(body)
            if len(found) < n:
                self.b.fail(f"include: '{heading}' of {path} has no table {n}")
            return "\n\n" + found[n - 1] + "\n\n"
        return "\n\n" + md.shift(body, 1) + "\n\n"

    def prepare(self, text, site):
        text = re.sub(r"^\{\{include:([^#}]+)#([^}|]+?)(\|table:\d+)?\}\}\s*$", self.include, text, flags=re.M)
        blocks = {"eras_table": self.eras_table, "limits_table": self.limits_table, "network_table": self.network_table,
                  "tags_consensus": self.tags_consensus}
        for name, fn in blocks.items():
            if "{{" + name + "}}" in text:
                text = text.replace("{{" + name + "}}", "\n\n" + fn() + "\n\n")
        text = text.replace("{{emission}}", self.raw(self.emission()))
        text = re.sub(r"\{\{visual:([a-z-]+)\}\}", lambda m: self.raw(visual_guides.render(m.group(1), self.c)), text)
        text = re.sub(r"\{\{diagram:([a-z-]+)\}\}", lambda m: self.raw(diagrams.render(m.group(1), self.c)), text)
        text = re.sub(r"\{\{spec:([a-z_.]+)\}\}", lambda m: self.fmt(m.group(1)), text)
        text = re.sub(r"\{\{doc:([a-z0-9-]+)\}\}", lambda m: self.href(site, "doc-" + m.group(1)), text)
        text = re.sub(r"^\{\{(recorded|help):([A-Za-z0-9_ -]+)\}\}\s*$", self.recorded, text, flags=re.M)
        return self.b.fill(text, site, markdown=True)

    def recorded(self, m):
        """A file written by website/dev/record.py from a real run (data/recorded) or from a program's own --help
        (data/help), as a code block. The guides show nothing of this kind that was typed by hand."""
        folder = ROOT / "data" / ("help" if m.group(1) == "help" else "recorded")
        f = folder / (m.group(2).strip().replace(" ", "_") + ".txt")
        if not f.is_file():
            self.b.fail(f"{{{{{m.group(1)}:{m.group(2)}}}}}: {f.relative_to(ROOT)} does not exist. Record it: python website/dev/record.py")
        body = f.read_text(encoding="utf-8").rstrip("\n")
        if "```" in body or "{{" in body:
            self.b.fail(f"{f.relative_to(ROOT)} holds text that cannot be shown as a code block")
        return "\n\n```recorded\n" + body + "\n```\n\n"

    # ------------------------------------------------------------------ sources

    def spec_part(self, number):
        """(heading text, level, body) of a numbered section of the specification."""
        pat = (r"^(## " + re.escape(number) + r"\. .*)$") if "." not in number else (r"^(### " + re.escape(number) + r" .*)$")
        m = re.search(pat, self.spec, re.M)
        if not m:
            self.b.fail(f"consensus-v1.md has no section {number}")
        line = m.group(1)
        level = len(line) - len(line.lstrip("#"))
        title = line.lstrip("#").strip()
        return title, level, md.section(self.spec, md.plain(title))

    def render_spec(self, site, page, toc, ids):
        numbers = page["src"][6:].split(",")
        out = []
        for number in numbers:
            title, level, body = self.spec_part(number)
            if len(numbers) > 1:
                out.append(md.render("## " + title + "\n\n" + md.shift(body, 2 - level), base_level=1, skip_title=False, toc=toc, anchors=True, ids=ids))
            else:
                out.append(md.render(md.shift(body, 1 - level), base_level=1, skip_title=False, toc=toc, anchors=True, ids=ids))
        where = "section " + numbers[0] if len(numbers) == 1 else "sections " + ", ".join(numbers[:-1]) + " and " + numbers[-1]
        related = "".join(f'<li><a href="{self.href(site, k)}">{e(self.by_key[k]["h1"])}</a></li>' for k in SPEC_RELATED.get(page["key"], []))
        notice = ('<div class="notice" role="note">' + ic("info") + f'<div><b>Normative text, {e(self.c["status"])}.</b> '
                  f'This page is {where} of <code>docs/spec/consensus-v1.md</code>, rendered word for word. Where this text and the '
                  'implementation disagree, that is a bug to be reported. Numbers become immutable when the genesis block is built.</div></div>')
        if "8.4" in numbers and self.c.get("difficulty_source") != "spec":
            # the specification has not caught up with decision 0004 yet: the page says so instead of presenting the old rule as current
            notice += ('<div class="notice warn" role="note">' + ic("info") + '<div><b>This section is being replaced.</b> '
                       'The LWMA-1 rule below is replaced by the per-block moving average of decision 0004 (audit finding QBQ-C-2), '
                       f'and section 8.4 is being rewritten to it. See <a href="{self.href(site, "doc-mining-difficulty")}">difficulty and block times</a>.</div></div>')
        tail = (f'<h2 id="explained">Explained elsewhere</h2><ul>{related}</ul>' if related else "")
        if related:
            toc.append((2, "explained", "Explained elsewhere"))
        return notice + "\n".join(out) + tail

    def rows_to_sections(self, text, empty_note):
        """Replaces every two-column table of an API section by one sub-section per row."""
        out, buf = [], []

        def flush():
            if not buf:
                return
            rows = [md._cells(r) for r in buf[2:]]
            for cells in rows:
                name = cells[0]
                note = cells[1] if len(cells) > 1 and cells[1].strip() else empty_note
                out.append("#### " + name)
                out.append("")
                out.append(note)
                out.append("")
            buf.clear()

        for line in text.split("\n"):
            if line.lstrip().startswith("|"):
                buf.append(line)
            else:
                flush()
                out.append(line)
        flush()
        return "\n".join(out)

    def render_api(self, site, page, toc, ids):
        part = page["src"][5:]
        org = self.b.site_base(site, "org")

        def sec(title):
            body = md.section(self.api, title)
            if body is None:
                self.b.fail(f"api.md has no section '{title}'")
            return body

        if part == "overview":
            text = ("## Conventions\n\n" + sec("1. Conventions") + "\n\n## Desktop wallet local API\n\n" + sec("5. Desktop wallet local API")
                    + "\n\n## Limits, caching and the public mode of the node API\n\n" + sec("7. Limits, caching and the public mode of the node API")
                    + "\n\n## Countries on the network map: `--geo-db`\n\n" + sec("8. Countries on the network map: `--geo-db`"))
            more = (f'<h2 id="references">The references</h2><ul><li><a href="{org}/docs/api/rest/">REST reference</a>: every <code>/v1</code> endpoint of the DNA (full node).</li>'
                    f'<li><a href="{org}/docs/api/json-rpc/">JSON-RPC reference</a>: the methods of <code>POST /rpc</code> and of the wallet daemon.</li>'
                    f'<li><a href="{org}/docs/integration/exchanges/">Exchange integration</a>: deposits, withdrawals and confirmations.</li></ul>')
            toc_extra = [(2, "references", "The references")]
        elif part == "rest":
            # the routes are bold paragraphs with tables of fields, which render as they stand
            text = md.shift(sec("2. Node REST API"), -1)
            more, toc_extra = "", []
        else:
            node = self.rows_to_sections(sec("3. Node JSON-RPC (`POST /rpc`)"), "No note in the contract: name, parameters and result follow Bitcoin Core.")
            wallet = self.rows_to_sections(sec("4. Wallet daemon JSON-RPC (`qubiqoin-walletd`)"), "No note in the contract: name, parameters and result follow Bitcoin Core.")
            text = "## DNA (full node): `POST /rpc`\n\n" + md.shift(node, -1) + "\n\n## Wallet daemon: `qubiqoin-walletd`\n\n" + md.shift(wallet, -1)
            more, toc_extra = "", []
        body = md.render(text, base_level=1, skip_title=False, toc=toc, anchors=True, ids=ids)
        body = body.replace("<code>docs/integration/exchanges.md</code>", f'<a href="{org}/docs/integration/exchanges/">the exchange integration guide</a>')
        toc.extend(toc_extra)
        released = "" if self.b.release else "No release of the node software has been published yet. "
        notice = ('<div class="notice" role="note">' + ic("info") + f'<div><b>Draft contract.</b> Rendered from <code>docs/spec/api.md</code>, {WITHOUT_MARKET_NOTE}. '
                  'In this reference a &ldquo;node&rdquo; is a DNA (full node): DNA is what QUBIQOIN Network calls a node. '
                  f'{released}Request and response pairs recorded from a development network are on the '
                  f'<a href="{org}/docs/integration/rest-examples/">REST examples</a> and <a href="{org}/docs/integration/rpc-examples/">JSON-RPC examples</a> pages.</div></div>')
        return notice + body + more

    def render_repo(self, site, page, toc, ids):
        path, _, part = page["src"][6:].partition("#")
        f = REPO_ROOT / path
        if not f.is_file():
            self.b.fail(f"{path} is missing; {page['path']} is rendered from it")
        text = f.read_text(encoding="utf-8")
        edited = REPO_EDITS.get(path)
        for old, new in (edited or {}).get("edits", []):
            if old not in text.replace("\r\n", "\n"):
                self.b.fail(f"{path} no longer contains the passage this build replaces: {old[:50]}")
            text = text.replace("\r\n", "\n").replace(old, new)
        if path in WITHOUT_MARKET:
            text = without_market(text)
            edited = {"note": "; ".join(x for x in ((edited or {}).get("note"), WITHOUT_MARKET_NOTE) if x)}
        if part:
            body = md.section(text, part)
            if body is None:
                self.b.fail(f"{path} has no section '{part}'")
            preamble = text.split("\n## ", 1)[0].split("\n", 1)[-1]
            text = preamble.strip() + "\n\n" + md.shift(body, -1)
            out = md.render(text, base_level=1, skip_title=False, toc=toc, anchors=True, ids=ids)
            how = (f'<b>The section &ldquo;{e(part)}&rdquo;</b> of <code>{e(path)}</code> in the repository, after that document\'s own introduction, '
                   + (f'{e(edited["note"])}.' if edited else 'word for word.'))
        else:
            out = md.render(text, base_level=1, skip_title=True, toc=toc, anchors=True, ids=ids)
            how = (f'<b>Rendered from</b> <code>{e(path)}</code> in the repository, {e(edited["note"])}.' if edited
                   else f'<b>Rendered word for word</b> from <code>{e(path)}</code> in the repository.')
        notice = ('<div class="notice" role="note">' + ic("info") + f'<div>{how} '
                  'In this text a &ldquo;node&rdquo; is a DNA: DNA is what QUBIQOIN Network calls a node.</div></div>')
        if path == "docs/whitepaper.md":
            figure = ('<figure class="paper-figure"><img src="/s/img/qcoin-signatures.svg" '
                      'width="960" height="364" alt="Both signatures over the same message must verify. '
                      'Failure of either check invalidates the authorization."></figure>')
            return out.replace("<p><strong>Technical whitepaper · Edition 1</strong></p>", "").replace(
                "<h2 ", figure + "<h2 ", 1)
        return notice + out

    def render_protocol_index(self, site, page, toc, ids):
        rows = ""
        for d in docsmap.COLLECTIONS:
            if d["id"] != "protocol":
                continue
            for p in d["pages"][1:]:
                rows += f'<tr><td data-label="Page"><a href="{self.href(site, p["key"])}">{e(p["nav"])}</a></td><td data-label="Contents">{e(p["lead"] or p["desc"])}</td></tr>'
        c = self.c
        toc.extend([(2, "status", "Status"), (2, "pages", "Pages"), (2, "reading", "How to read it")])
        return (f'<h2 id="status">Status</h2><p>The consensus specification, version 1, is <b>{e(c["status"])}</b>. It is the normative description of what a valid '
                'QUBIQOIN block is: where the text and the implementation disagree, that is a bug to be reported, not something to resolve by convenience. '
                'Numbers marked as frozen at genesis become immutable when the genesis block is built; until then no mainnet genesis exists.</p>'
                '<p>DNA is what QUBIQOIN Network calls a node. Everything in the specification is consensus: every DNA must agree on it. Relay policy, wallet defaults '
                'and interface suggestions are specified elsewhere and never affect whether a block is valid.</p>'
                f'<h2 id="pages">Pages</h2><div class="table-wrap"><table class="data"><thead><tr><th scope="col">Page</th><th scope="col">Contents</th></tr></thead><tbody>{rows}</tbody></table></div>'
                '<h2 id="reading">How to read it</h2><ul>'
                '<li>Each numbered page is one part of <code>docs/spec/consensus-v1.md</code>, rendered word for word, with a permanent anchor on every heading.</li>'
                '<li>All integers are unsigned, fixed width and little-endian. There is exactly one valid encoding of every object, and no floating point anywhere.</li>'
                f'<li>The two tagged hash functions <code>H</code> and <code>HP</code> are SHA3-256 with a tag; every tag is listed in the <a href="{self.href(site, "doc-tags")}">domain tag registry</a>.</li>'
                f'<li>An independent implementation written from this text alone reproduces the same bytes: see <a href="{self.href(site, "doc-vectors")}">test vectors</a>.</li>'
                '<li>The parts that explain instead of specify are in the other collections of this documentation; each specification page links to them.</li></ul>')

    def render_stub(self, site, page, toc, ids):
        related = docsmap.STUB_RELATED[page["key"]]
        links = "".join(f'<li><a href="{self.b.site_base(site, s)}{p}">{e(t)}</a></li>' for t, s, p in related)
        extra = ""
        if page["key"] == "doc-miner-reference":
            src = REPO_ROOT / "docs" / "mining" / "README.md"
            if src.is_file() and len(src.read_text(encoding="utf-8")) > 1500:
                return ('<div class="notice" role="note">' + ic("info") + '<div>Rendered from <code>docs/mining/README.md</code>.</div></div>'
                        + md.render(src.read_text(encoding="utf-8"), toc=toc, anchors=True, ids=ids))
            if src.is_file():
                states = re.findall(r"`([a-z_]+)`", src.read_text(encoding="utf-8"))
                if states:
                    extra = ('<h2 id="known">What is fixed so far</h2><p>The miner is being written. Its source document in the repository, '
                             '<code>docs/mining/README.md</code>, is still a placeholder and names only the states the miner reports: '
                             + ", ".join(f"<code>{e(s)}</code>" for s in states) + ". No flag, default or figure is published before the miner is.</p>")
        dna = "<p>DNA is what QUBIQOIN Network calls a node.</p>" if "DNA" in page["h1"] + (page["lead"] or "") + " ".join(t for t, _, _ in related) else ""
        return ('<div class="notice warn" role="note">' + ic("info") + f'<div><b>{e(P.STUB_NOTE)}</b> '
                'It is not written yet, on purpose: its content has to match the released software exactly. '
                'Until then this page is not listed in the sitemap or in the search.</div></div>'
                f'{dna}{extra}<h2 id="today">What you can read today</h2><ul>{links}</ul>')

    def body(self, site, page):
        """(body html, table of contents) of a documentation page."""
        key = (site, page["key"])
        if key in self.cache:
            return self.cache[key]
        toc, ids, src = [], {}, page["src"]
        if src.startswith("@spec:"):
            out = self.render_spec(site, page, toc, ids)
        elif src.startswith("@api:"):
            out = self.render_api(site, page, toc, ids)
        elif src.startswith("@repo:"):
            out = self.render_repo(site, page, toc, ids)
        elif src == "@protocol-index":
            out = self.render_protocol_index(site, page, toc, ids)
        elif src == "@stub":
            out = self.render_stub(site, page, toc, ids)
        else:
            f = ROOT / "docs" / src
            if not f.is_file():
                self.b.fail(f"documentation source missing: website/docs/{src}")
            out = md.render(self.prepare(f.read_text(encoding="utf-8"), site), base_level=1, toc=toc, anchors=True, ids=ids)
        # the project's word for a node is explained once on every page that uses it
        text = htmltext.to_text(out)
        if re.search(r"\bDNA\b", text + " " + page["h1"] + " " + (page["lead"] or "")) and DNA_SENTENCE not in text:
            out = f'<p class="docs-term">{ic("info")}<span>{DNA_SENTENCE}.</span></p>' + out
        self.cache[key] = (out, toc)
        return out, toc

    # ------------------------------------------------------------------ the portal around a page

    def sidebar(self, site, page):
        groups = ""
        for c in docsmap.COLLECTIONS:
            current = c["id"] == page.get("collection")
            items = ""
            for d in c["pages"]:
                cur = ' aria-current="page"' if d["key"] == page["key"] else ""
                soon = '<span class="soon">with first release</span>' if d["stub"] else ""
                items += f'<li><a href="{self.href(site, d["key"])}"{cur}>{e(d["nav"])}{soon}</a></li>'
            groups += (f'<details class="dn-group"{" open" if current else ""}><summary>{ic(c["icon"])}<span>{e(c["title"])}</span>{ic("caret", "ic dn-caret")}</summary>'
                       f'<ul>{items}</ul></details>')
        org = self.b.site_base(site, "org")
        return (f'<nav class="docs-nav" aria-label="Documentation"><a class="docs-nav-home" href="{org}/docs/">{ic("book")}Documentation</a>'
                f'<button class="btn btn-sm docs-search-btn" type="button" data-docs-search>{ic("search")}<span>Search the docs</span><span class="kbd" data-docs-key aria-hidden="true">Ctrl K</span></button>'
                f'{groups}</nav>')

    def status_banner(self):
        c = self.c
        net = ("" if self.b.launched else '<span class="ds-item" data-prelaunch><b>Network</b> pre-launch</span>')
        return ('<div class="docs-status" role="note" aria-label="Documentation status">'
                f'<span class="ds-item"><b>Documentation</b> draft</span>'
                f'<span class="ds-item"><b>Consensus specification v1</b> {e(c["status"])}</span>{net}'
                f'<span class="ds-item"><b>Review</b> internal only, not independently audited</span>'
                f'<span class="ds-item"><b>Built</b> {self.b.today.isoformat()}</span></div>')

    def layout(self, site, page):
        body, toc = self.body(site, page)
        org = self.b.site_base(site, "org")
        col = docsmap.collection_of(page["key"])
        crumbs = (f'<nav class="crumbs" aria-label="Breadcrumb"><a href="/">Home</a><span aria-hidden="true">/</span><a href="{org}/docs/">Documentation</a>'
                  f'<span aria-hidden="true">/</span><a href="{org}/docs/#{col["id"]}">{e(col["title"])}</a>'
                  f'<span aria-hidden="true">/</span><span aria-current="page">{e(page["crumb"])}</span></nav>')
        entries = [(lv, hid, t) for lv, hid, t in toc if lv in (2, 3)]
        if len(entries) >= 2:
            items = "".join(f'<li class="toc-{lv}"><a href="#{hid}">{e(t)}</a></li>' for lv, hid, t in entries)
            toc_html = f'<aside class="docs-toc" aria-label="On this page"><h2 class="t-label">On this page</h2><ol>{items}</ol></aside>'
        else:
            toc_html = '<aside class="docs-toc" aria-hidden="true"></aside>'
        pn = ""
        if not page["stub"]:
            i = self.order.index(page)
            prev = self.order[i - 1] if i > 0 else None
            nxt = self.order[i + 1] if i + 1 < len(self.order) else None
            a = (f'<a class="pn pn-prev" rel="prev" href="{self.href(site, prev["key"])}">{ic("arrow-left")}<span><em>Previous</em><b>{e(prev["crumb"])}</b></span></a>' if prev else "<span></span>")
            z = (f'<a class="pn pn-next" rel="next" href="{self.href(site, nxt["key"])}"><span><em>Next</em><b>{e(nxt["crumb"])}</b></span>{ic("arrow")}</a>' if nxt else "<span></span>")
            pn = f'<nav class="docs-pn" aria-label="Previous and next page">{a}{z}</nav>'
        label, url = docsmap.source_url(self.by_key_map(page))
        foot = (f'<p class="docs-foot"><a href="{e(url)}" rel="noopener">{ic("edit")}{e(label)}</a>'
                f'<span>Found a mistake? <a href="{P.REPO}/issues" rel="noopener">Open an issue</a>.</span></p>')
        status = self.status_banner()
        if page["key"] == "doc-whitepaper":
            status = ('<div class="docs-status" role="note" aria-label="Whitepaper edition">'
                      '<a href="/s/QCoin-Whitepaper.pdf" download>Download PDF</a>'
                      f'<a href="{P.REPO}/blob/main/docs/whitepaper.md">Read on GitHub</a>'
                      '<span>Internal review only</span></div>')
        return f"""<div class="wrap docs-layout">
  <a class="btn docs-menu-link" href="#docs-side">{ic("list")}Documentation menu</a>
  <aside class="docs-side" id="docs-side">{self.sidebar(site, page)}</aside>
  <article class="prose docs-body" data-docs-body>
    {crumbs}
    <h1 class="t-h1">{e(page['h1'])}</h1>
    <p class="t-lead">{e(page['lead'] or '')}</p>
    {status}
    {body}
    {pn}
    {foot}
  </article>
  {toc_html}
</div>"""

    def by_key_map(self, page):
        for _, d in docsmap.all_pages():
            if d["key"] == page["key"]:
                return d
        raise KeyError(page["key"])

    # ------------------------------------------------------------------ the hub

    def hub(self, site):
        cards, stubs = "", ""
        for c in docsmap.COLLECTIONS:
            real = [d for d in c["pages"] if not d["stub"]]
            items = "".join(f'<li><a href="{self.href(site, d["key"])}">{e(d["nav"])}</a></li>' for d in real)
            cards += (f'<section class="glass hub-card" id="{c["id"]}" aria-labelledby="hub-{c["id"]}"><div class="hub-head"><span class="tile">{ic(c["icon"])}</span>'
                      f'<div><h3 class="t-h3" id="hub-{c["id"]}">{e(c["title"])}</h3><p>{e(c["blurb"])}</p></div><span class="tag">{len(real)} pages</span></div>'
                      f'<ul class="hub-list">{items}</ul></section>')
            for d in c["pages"]:
                if d["stub"]:
                    stubs += f'<li><a href="{self.href(site, d["key"])}">{e(d["nav"])}</a><span class="muted">{e(d["lead"])}</span></li>'
        total = len(self.order)
        plates = "".join(f'<a href="{self.href(site, "doc-visual-"+key)}">{visual_guides.plate(key, self.c)}<span>{title} →</span></a>'
                         for key, title in (("map","Read the network map"), ("issuance","Explore the supply curve"), ("confirmations","Count confirmations")))
        return (f'<div class="guide-gallery">{plates}</div>'
                f'<p class="hub-count"><b class="tnum">{total}</b> pages in <b class="tnum">{len(docsmap.COLLECTIONS)}</b> collections. '
                'Your browser searches these pages locally.</p>'
                f'<div class="hub-grid">{cards}</div>'
                + ('<h2 class="t-h2" id="with-first-release">Upcoming guides</h2>'
                   f'<ul class="stub-list glass">{stubs}</ul>' if stubs else ''))

    # ------------------------------------------------------------------ search index and text

    def collect(self, page):
        """Records the search entry of a rendered page (canonical links, so it is the same on any build)."""
        body, toc = self.body("org", page)
        text = htmltext.to_text(body)
        self.text[page["key"]] = text
        if page["stub"]:
            return
        col = docsmap.collection_of(page["key"])
        self.index[page["key"]] = {
            "u": page["path"], "t": page["h1"], "n": page["crumb"], "c": col["title"], "d": page["desc"],
            "h": [[hid, t] for lv, hid, t in toc if lv in (2, 3)][:60],
            "w": " ".join(htmltext.words(text)),
        }

    def search_index(self):
        entries = [self.index[p["key"]] for p in self.order if p["key"] in self.index]
        return json.dumps({"version": 1, "built": self.b.today.isoformat(), "pages": entries}, ensure_ascii=False, separators=(",", ":"))
