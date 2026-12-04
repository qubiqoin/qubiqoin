"""A small Markdown renderer (Python standard library only) for the documentation pages.

It renders the subset the project's documents use: ATX headings, paragraphs, unordered and
ordered lists (with wrapped lines), pipe tables, fenced and indented code, block quotes,
inline code, bold, links and <autolinks>. Everything else is escaped: no raw HTML passes
through, except whole lines the caller wrote between <!--html--> and <!--/html--> markers
(used by this site's own documents for notices; never by text from outside the repository).
"""
import html
import re

_SLUG = re.compile(r"[^a-z0-9]+")


def slug(text):
    return _SLUG.sub("-", re.sub(r"<[^>]+>", "", text).lower()).strip("-") or "section"


def _inline(text, link=None):
    """Inline markup of one run of text. Code spans are taken out first, so nothing inside
    them is interpreted."""
    out = []
    for i, part in enumerate(re.split(r"(`[^`]*`)", text)):
        if i % 2 == 1:
            out.append("<code>" + html.escape(part[1:-1].replace("\\|", "|"), quote=False) + "</code>")
            continue
        s = html.escape(part.replace("\\|", "|"), quote=False)
        s = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", s)
        s = re.sub(r"(?<![\w*])\*([^*\s][^*]*)\*(?![\w*])", r"<em>\1</em>", s)

        def a(m):
            href = m.group(2)
            if link:
                href = link(href)
            if not re.match(r"^(https?://|/|#)", href):
                return m.group(1)
            return '<a href="' + html.escape(href, quote=True) + '">' + m.group(1) + "</a>"

        s = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", a, s)
        s = re.sub(r"&lt;(https://[^&\s]+)&gt;", lambda m: '<a href="' + m.group(1) + '">' + m.group(1) + "</a>", s)
        out.append(s)
    return "".join(out)


def _cells(line):
    line = line.strip()
    if line.startswith("|"):
        line = line[1:]
    if line.endswith("|") and not line.endswith("\\|"):
        line = line[:-1]
    return [c.strip() for c in re.split(r"(?<!\\)\|", line)]


def plain(text):
    """Inline Markdown as plain text (for tables of contents and search)."""
    t = re.sub(r"`([^`]*)`", r"\1", text)
    t = re.sub(r"\*\*([^*]+)\*\*", r"\1", t)
    t = re.sub(r"\[([^\]]+)\]\([^)\s]+\)", r"\1", t)
    return t.replace("\\|", "|").strip()


def section(text, heading, drop_heading=True):
    """The part of a Markdown document under the heading with exactly this text: from that
    heading to the next heading of the same or a higher level. None if there is no such heading."""
    lines = text.replace("\r\n", "\n").split("\n")
    start = level = None
    fence = False
    for i, line in enumerate(lines):
        if line.startswith("```"):
            fence = not fence
        if fence:
            continue
        m = re.match(r"^(#{1,6})\s+(.*?)\s*$", line)
        if not m:
            continue
        if start is None:
            if plain(m.group(2)) == plain(heading):
                start, level = i, len(m.group(1))
        elif len(m.group(1)) <= level:
            return "\n".join(lines[start + (1 if drop_heading else 0):i]).strip("\n")
    if start is None:
        return None
    return "\n".join(lines[start + (1 if drop_heading else 0):]).strip("\n")


def tables(text):
    """The pipe tables of a Markdown text, each as its source lines."""
    out, cur = [], []
    for line in text.split("\n"):
        if line.lstrip().startswith("|"):
            cur.append(line)
        elif cur:
            out.append("\n".join(cur))
            cur = []
    if cur:
        out.append("\n".join(cur))
    return out


def shift(text, by):
    """The same Markdown with every heading `by` levels deeper (never beyond level 6)."""
    out, fence = [], False
    for line in text.split("\n"):
        if line.startswith("```"):
            fence = not fence
        m = None if fence else re.match(r"^(#{1,6})(\s+.*)$", line)
        out.append("#" * max(1, min(6, len(m.group(1)) + by)) + m.group(2) if m else line)
    return "\n".join(out)


def render(text, link=None, base_level=1, skip_title=True, toc=None, anchors=False, ids=None):
    """Markdown to HTML. `link` maps a link target to the one to write. Headings are shifted
    so that "#" becomes <h{base_level}>; with skip_title the first "# " line is dropped (the
    page template writes the page's single H1). With `toc` (a list), every heading is appended
    to it as (level, id, plain text). With `anchors`, every heading carries a permanent link
    to itself. `ids` may hold ids that are already taken on the page."""
    lines = text.replace("\r\n", "\n").split("\n")
    out, i, n, seen, title_done = [], 0, len(lines), (ids if ids is not None else {}), not skip_title

    def heading_id(t):
        s = slug(plain(t))
        seen[s] = seen.get(s, 0) + 1
        return s if seen[s] == 1 else f"{s}-{seen[s]}"

    while i < n:
        line = lines[i]
        if not line.strip():
            i += 1
            continue
        if line.strip() == "<!--html-->":
            i += 1
            raw = []
            while i < n and lines[i].strip() != "<!--/html-->":
                raw.append(lines[i])
                i += 1
            i += 1
            out.append("\n".join(raw))
            continue
        if line.startswith("```"):
            # "```recorded": a recorded session or help text. Its long lines wrap instead of scrolling out of sight.
            cls = "code-block wrap" if line[3:].strip() == "recorded" else "code-block"
            i += 1
            code = []
            while i < n and not lines[i].startswith("```"):
                code.append(lines[i])
                i += 1
            i += 1
            out.append(f'<pre class="{cls}"><code>' + html.escape("\n".join(code), quote=False) + "</code></pre>")
            continue
        if line.startswith("    ") and (i == 0 or not lines[i - 1].strip()):
            code = []
            while i < n and (lines[i].startswith("    ") or not lines[i].strip()):
                code.append(lines[i][4:])
                i += 1
            while code and not code[-1].strip():
                code.pop()
            out.append('<pre class="code-block"><code>' + html.escape("\n".join(code), quote=False) + "</code></pre>")
            continue
        m = re.match(r"^(#{1,5})\s+(.*)$", line)
        if m:
            i += 1
            level = len(m.group(1))
            if level == 1 and not title_done:
                title_done = True
                continue
            level = min(6, level + base_level - 1)
            body = _inline(m.group(2).strip(), link)
            hid = heading_id(m.group(2))
            if toc is not None:
                toc.append((level, hid, plain(m.group(2))))
            mark = (f'<a class="anchor" href="#{hid}" aria-label="Permanent link to this section">#</a>' if anchors else "")
            out.append(f'<h{level} id="{hid}">{body}{mark}</h{level}>')
            continue
        if line.lstrip().startswith("|") and i + 1 < n and re.match(r"^\s*\|?\s*:?-{2,}", lines[i + 1]):
            head = _cells(line)
            aligns = ["num" if c.strip().endswith(":") else "" for c in _cells(lines[i + 1])]
            i += 2
            rows = []
            while i < n and lines[i].lstrip().startswith("|"):
                rows.append(_cells(lines[i]))
                i += 1
            num = ' class="num"'
            th = "".join(f'<th scope="col"{num if a else ""}>{_inline(c, link)}</th>' for c, a in zip(head, aligns + [""] * len(head)))
            trs = []
            for r in rows:
                tds = []
                for k, c in enumerate(r[:len(head)] + [""] * max(0, len(head) - len(r))):
                    label = html.escape(re.sub(r"[`*]", "", head[k]), quote=True)
                    cls = ' class="num"' if k < len(aligns) and aligns[k] else ""
                    tds.append(f'<td data-label="{label}"{cls}>{_inline(c, link)}</td>')
                trs.append("<tr>" + "".join(tds) + "</tr>")
            out.append('<div class="table-wrap"><table class="data"><thead><tr>' + th + "</tr></thead><tbody>" + "".join(trs) + "</tbody></table></div>")
            continue
        m = re.match(r"^(\s*)([-*]|\d+\.)\s+(.*)$", line)
        if m:
            ordered = m.group(2)[0].isdigit()
            items = []
            while i < n:
                m2 = re.match(r"^(\s*)([-*]|\d+\.)\s+(.*)$", lines[i])
                if m2 and len(m2.group(1)) <= 1 and (m2.group(2)[0].isdigit() == ordered):
                    items.append([m2.group(3)])
                    i += 1
                elif lines[i].strip() and lines[i].startswith("  ") and items:
                    sub = re.match(r"^\s{2,}([-*])\s+(.*)$", lines[i])
                    if sub:
                        items[-1].append(("sub", sub.group(2)))
                    elif isinstance(items[-1][-1], tuple):
                        items[-1][-1] = ("sub", items[-1][-1][1] + " " + lines[i].strip())
                    else:
                        items[-1][-1] += " " + lines[i].strip()
                    i += 1
                elif not lines[i].strip() and i + 1 < n and re.match(r"^(\s*)([-*]|\d+\.)\s+", lines[i + 1]) and \
                        (re.match(r"^(\s*)([-*]|\d+\.)\s+", lines[i + 1]).group(2)[0].isdigit() == ordered):
                    i += 1
                else:
                    break
            tag = "ol" if ordered else "ul"
            lis = []
            for it in items:
                subs = [x[1] for x in it if isinstance(x, tuple)]
                main = " ".join(x for x in it if isinstance(x, str))
                sub_html = "<ul>" + "".join(f"<li>{_inline(s, link)}</li>" for s in subs) + "</ul>" if subs else ""
                lis.append(f"<li>{_inline(main, link)}{sub_html}</li>")
            out.append(f"<{tag}>" + "".join(lis) + f"</{tag}>")
            continue
        if line.startswith(">"):
            quote = []
            while i < n and lines[i].startswith(">"):
                quote.append(lines[i][1:].strip())
                i += 1
            out.append("<blockquote><p>" + _inline(" ".join(quote), link) + "</p></blockquote>")
            continue
        para = []
        while i < n and lines[i].strip() and not re.match(r"^(#{1,5}\s|```|>|\s*\||\s*([-*]|\d+\.)\s)", lines[i]) \
                and lines[i].strip() != "<!--html-->":
            para.append(lines[i].strip())
            i += 1
        if not para:      # a line that looked like a block start but was not one
            para.append(lines[i].strip())
            i += 1
        out.append("<p>" + _inline(" ".join(para), link) + "</p>")
    return "\n".join(out)
