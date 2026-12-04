"""HTML to plain text, for the search index and for llms-full.txt. Python standard library only.

to_text(html) keeps the structure a reader needs: headings as "#" lines, list items as "- ",
table rows with " | " between cells, code blocks as they are. Decorative and interactive parts
(SVG drawings, canvases, forms, navigation, buttons) are left out; the text version that every
diagram carries is kept.
"""
import re
from html.parser import HTMLParser

SKIP = {"svg", "canvas", "script", "style", "nav", "form", "button", "summary", "select"}
BLOCK = {"p", "div", "section", "article", "ul", "ol", "dl", "table", "figure", "figcaption", "blockquote", "details", "header", "aside"}
HEAD = {"h1": "# ", "h2": "## ", "h3": "### ", "h4": "#### ", "h5": "##### ", "h6": "###### "}


class _Text(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.out, self.skip, self.pre, self.cell = [], 0, 0, False

    def handle_starttag(self, tag, attrs):
        if tag in SKIP:
            self.skip += 1
            return
        if self.skip:
            return
        if tag in HEAD:
            self.out.append("\n\n" + HEAD[tag])
        elif tag == "li":
            self.out.append("\n- ")
        elif tag == "tr":
            self.out.append("\n")
            self.cell = False
        elif tag in ("td", "th"):
            self.out.append(" | " if self.cell else "")
            self.cell = True
        elif tag == "br":
            self.out.append("\n")
        elif tag == "pre":
            self.pre += 1
            self.out.append("\n\n")
        elif tag == "dt":
            self.out.append("\n")
        elif tag == "dd":
            self.out.append(": ")
        elif tag in BLOCK:
            self.out.append("\n\n")

    def handle_endtag(self, tag):
        if tag in SKIP:
            self.skip = max(0, self.skip - 1)
            return
        if self.skip:
            return
        if tag == "pre":
            self.pre = max(0, self.pre - 1)
            self.out.append("\n\n")
        elif tag in HEAD or tag in BLOCK:
            self.out.append("\n\n")

    def handle_data(self, data):
        if self.skip:
            return
        self.out.append(data if self.pre else re.sub(r"\s+", " ", data))


def to_text(html):
    p = _Text()
    p.feed(html)
    text = "".join(p.out)
    text = re.sub(r"[ \t]+\n", "\n", text)
    text = re.sub(r"\n[ \t]+(?=\S)", "\n", text)
    text = re.sub(r"\n{3,}", "\n\n", text)
    return text.strip()


def words(text):
    """The distinct words of a text, lower case, in order of first appearance."""
    seen, out = set(), []
    for w in re.findall(r"[a-z0-9][a-z0-9_.\-/]*[a-z0-9]|[a-z0-9]", text.lower()):
        for part in {w, *re.split(r"[_.\-/]", w)}:
            if 2 <= len(part) <= 32 and part not in seen and not re.fullmatch(r"[0-9a-f]{12,}|\d{7,}", part):
                seen.add(part)
                out.append(part)
    return out
