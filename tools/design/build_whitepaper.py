"""Build the six-page print edition directly from docs/whitepaper.md.

    python -m pip install reportlab "fonttools[woff]"
    python tools/design/build_whitepaper.py

No network access or system fonts are needed at build time. Keep copy, cited
links, fees and signature sizes in the Markdown source. If the document grows,
the layout checks stop before replacing a previously reviewed PDF.
"""
from __future__ import annotations

import re
from io import BytesIO
from pathlib import Path
from xml.sax.saxutils import escape

from fontTools.ttLib import TTFont as WebFont
from reportlab.lib.colors import HexColor
from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import ParagraphStyle
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont
from reportlab.pdfgen.canvas import Canvas
from reportlab.platypus import Paragraph

ROOT = Path(__file__).resolve().parents[2]
ASSETS = ROOT / "design/assets"
SOURCE = ROOT / "docs/whitepaper.md"
OUTPUT = ROOT / "docs/QCoin-Whitepaper.pdf"
EDITION, EDITION_YEAR = 1, 2026
WIDTH, HEIGHT = A4
M = 44
W = WIDTH - 2 * M
INK, MUTE, RED = "#101014", "#4d505a", "#c10b28"
RULE, PALE, BLUSH = "#d6d7dd", "#f4f4f6", "#fff0f2"
LINK = re.compile(r"\[([^]]+)\]\((https://[^)]+)\)")
FACES = {"Text": "inter-400", "Bold": "inter-600", "Title": "space-grotesk-700",
         "Mono": "jetbrains-mono-400"}


def register_faces():
    for alias, filename in FACES.items():
        font = WebFont(ASSETS / "fonts" / (filename + ".woff2"), recalcTimestamp=False)
        font.flavor = None
        buf = BytesIO()
        font.save(buf)
        buf.seek(0)
        pdfmetrics.registerFont(TTFont(alias, buf))


def read_source():
    source = SOURCE.read_text(encoding="utf-8").strip()
    parts = re.split(r"^## (\d+)\. (.+)\n", source, flags=re.M)
    intro = parts[0].strip().split("\n\n")
    sections = {}
    for i in range(1, len(parts), 3):
        title = parts[i + 1]
        items = []
        for part in parts[i + 2].strip().split("\n\n"):
            if part.startswith("|"):
                rows = [[v.strip() for v in line.strip("|").split("|")] for line in part.splitlines()]
                items.append([rows[0], *rows[2:]])
            else:
                items.append(part)
        sections[int(parts[i])] = (title, items)
    if len(intro) != 4 or [len(sections[k][1]) for k in range(1,9)] != [4,5,3,3,4,3,2,3] or len(sections) != 8:
        raise ValueError("The whitepaper structure changed. Review the print layout before rebuilding.")
    if not intro[1].strip("*").endswith(f"Edition {EDITION}"):
        raise ValueError("Review the print edition and year before issuing a new edition.")
    return intro, sections, dict(LINK.findall(source))


class Paper:
    def __init__(self):
        self.intro, self.sections, self.urls = read_source()
        self.data = BytesIO()
        self.c = Canvas(self.data, pagesize=A4, invariant=1, pageCompression=1, lang="en")
        # Use the edition year instead of the synthetic 2000 date from invariant mode.
        self.c.setDateFormatter(lambda *_: f"D:{EDITION_YEAR}")
        self.c.setTitle(self.intro[0].lstrip("# "))
        self.c.setAuthor("QUBIQOIN")
        self.c.setSubject(self.intro[1].strip("*"))
        self.c.setKeywords("QCoin, QBQ, QUBIQOIN, digital cash, post-quantum signatures")
        self.c.setCreator("QCoin whitepaper print edition")
        self.page = 0

    def rect(self, x, t, w, h, color):
        self.c.setFillColor(HexColor(color))
        self.c.rect(x, HEIGHT - t - h, w, h, fill=1, stroke=0)

    def label(self, x, y, text, size=10, face="Text", color=INK, align="left", limit=None):
        width = pdfmetrics.stringWidth(text, face, size)
        if limit is not None and width > limit + .1:
            raise ValueError(f"Page {self.page} / {text} exceeds width {limit:.1f} by {width-limit:.1f}")
        self.c.setFont(face, size)
        self.c.setFillColor(HexColor(color))
        draw = {"left": self.c.drawString, "right": self.c.drawRightString,
                "center": self.c.drawCentredString}[align]
        draw(x, HEIGHT-y, text)

    def paragraph(self, y, source, *, x=M, width=W, size=10.6, leading=15.5, color=INK):
        safe = LINK.sub(r'<link href="\2" color="'+RED+r'"><u>\1</u></link>', escape(source))
        p = Paragraph(safe, ParagraphStyle("Body", fontName="Text", fontSize=size, leading=leading,
                                           textColor=HexColor(color), splitLongWords=0))
        _, h = p.wrap(width, HEIGHT)
        if p.minWidth() > width + .1:
            raise ValueError(f"Page {self.page} contains an unbreakable line")
        p.drawOn(self.c, x, HEIGHT-y-h)
        return y+h

    def begin(self, name):
        self.page += 1
        page = self.page
        key = f"p{page}"
        self.c.bookmarkPage(key)
        self.c.addOutlineEntry(name, key)
        if page > 1:
            self.rect(M, 31, 6, 6, RED)
            self.label(M+13, 38, "QCoin", 11, "Title")
            self.label(M+51, 38, "/  QBQ", 9, "Mono", RED)
            self.label(WIDTH-M, 38, "QUBIQOIN    /    TECHNICAL WHITEPAPER", 8.5, "Mono", MUTE, "right")
            self.rect(M, 51, W, .6, RULE)
        self.rect(M, HEIGHT-50, W, .6, RULE)
        self.label(M, HEIGHT-31, f"QCOIN    /    EDITION {EDITION:02}", 8.1, "Mono", MUTE)
        self.label(WIDTH-M, HEIGHT-31, f"{page:02}   /   06", 9, "Mono", RED, "right")
        self.c.linkRect("", "p1", (M, 23, M+130, 48), relative=0, thickness=0)

    def end(self, y):
        if y > HEIGHT-63:
            raise ValueError(f"Page {self.page} overflows by {y-HEIGHT+63:.1f} points")
        print(f"Page {self.page}: {HEIGHT-y-50:.0f} points before the footer")
        self.c.showPage()

    def section(self, n, y, size=25):
        title, items = self.sections[n]
        self.label(M, y+size, f"{n:02}", size-5, "Title", RED)
        self.label(M+36, y+size, title, size, "Title", INK, limit=W-36)
        return items, y+size+17

    def table(self, y, rows, widths, *, numeric=(), size=9.4, total=False):
        if abs(sum(widths)-W) > 0.1:
            raise ValueError("Invalid column widths")
        pad = 8
        for r, row in enumerate(rows):
            if len(row) != len(widths):
                raise ValueError("Inconsistent table width")
            last = total and r == len(rows)-1
            cells = []
            for col, (value, width) in enumerate(zip(row, widths)):
                face = "Bold" if r == 0 or last else "Mono" if col in numeric else "Text"
                ink = "#ffffff" if not r else RED if last else INK
                p = Paragraph(escape(value), ParagraphStyle(
                    "Cell", fontName=face, fontSize=size, leading=size+3,
                    alignment=2 if col in numeric else 0, textColor=HexColor(ink)))
                _, h = p.wrap(width-2*pad, 300)
                if p.minWidth() > width-2*pad+.1:
                    raise ValueError(f"Column too narrow for {value}")
                cells.append((p,h))
            height = max(h for _, h in cells)+13
            self.rect(M, y, W, height, INK if not r else BLUSH if last else PALE if r%2 else "#ffffff")
            x = M
            for (p,h), width in zip(cells, widths):
                p.drawOn(self.c, x+pad, HEIGHT-y-(height+h)/2)
                x += width
            y += height
        self.rect(M, y, W, .5, RULE)
        return y

    def cover(self):
        self.begin("QCoin technical whitepaper")
        self.c.drawImage(str(ASSETS/"icons/readme-banner-dark.png"), 0, HEIGHT-WIDTH/4, WIDTH, WIDTH/4)
        self.label(M, 190, self.intro[1].strip("*").upper(), 10, "Mono", RED)
        self.label(M, 238, "How QCoin verifies a payment", 32, "Title", limit=W)
        y = self.paragraph(262, self.intro[2], size=11.6, leading=17.7)
        y = self.paragraph(y+12, self.intro[3], size=11.6, leading=17.7)
        y += 46
        self.label(M, y, "IN THIS PAPER", 9.5, "Mono", RED)
        self.label(WIDTH-M, y, "PAGE", 9.5, "Mono", RED, "right")
        y += 13
        for n, page in enumerate((2,3,4,4,5,5,6,6), 1):
            self.rect(M, y, W, .5, RULE)
            self.label(M, y+21, f"{n:02}", 9, "Mono", RED)
            self.label(M+36, y+21, self.sections[n][0], 11, "Bold")
            self.label(WIDTH-M, y+21, f"{page:02}", 10, "Mono", INK, "right")
            self.c.linkRect("", f"p{page}", (M,HEIGHT-y-33,WIDTH-M,HEIGHT-y), relative=0, thickness=0)
            y += 33
        self.rect(M, y, W, .5, RULE)
        self.end(y)

    def payment(self):
        self.begin("Following a payment")
        parts, y = self.section(1, 75, 28)
        y = self.paragraph(y, parts[0])
        rows = parts[1]
        y += 28
        self.label(M, y, "FIG. 01     /     WHERE THE INPUT GOES", 9, "Mono", RED)
        y += 15
        self.rect(M, y, W, 145, PALE)
        self.rect(M+14, y+42, 137, 61, INK)
        self.label(M+27, y+64, rows[1][0], 9.5, "Bold", "#ffffff")
        self.label(M+27, y+86, rows[1][2]+" QBQ", 17, "Title", "#ffffff")
        self.rect(M+151, y+72, 34, 1, RED)
        self.rect(M+184, y+30, 1, 85, RED)
        for i, row in enumerate(rows[2:]):
            top = y+13+42*i
            self.rect(M+184, top+17, 33, 1, RED)
            self.rect(M+217, top, W-231, 35, "#ffffff")
            self.rect(M+217, top, 2, 35, RED)
            self.label(M+230, top+21, row[0], 10, "Bold")
            self.label(WIDTH-M-27, top+21, row[2]+" QBQ", 10, "Mono", INK, "right")
        y = self.table(y+165, rows, [W-251,148,103], numeric=(1,2), size=10)
        for para in parts[2:]:
            y = self.paragraph(y+18, para)
        self.end(y)

    def signatures(self):
        self.begin("Two signatures for each participant")
        parts, y = self.section(2, 75, 25)
        for para in parts[:2]:
            y = self.paragraph(y, para)+13
        self.rect(M, y, W, 120, PALE)
        self.label(M+14, y+20, "FIG. 02    /    AUTHORIZATION FOR ONE SIGNER", 8.5, "Mono", RED)
        center = y+70
        self.rect(M+14, center-20, 113, 40, INK)
        self.label(M+70, center-3, "32-byte", 10, "Bold", "#ffffff", "center")
        self.label(M+70, center+11, "message", 10, "Bold", "#ffffff", "center")
        self.rect(M+127, center, 14, 1, RED)
        self.rect(M+140, center-21, 1, 43, RED)
        self.rect(M+327, center-21, 1, 43, RED)
        for i, row in enumerate(parts[2][1:3]):
            mid = center-21+i*42
            self.rect(M+140, mid, 188, 1, RED)
            self.rect(M+154, mid-16, 160, 33, "#ffffff")
            self.label(M+234, mid+4, row[0], 10, "Bold", INK, "center", limit=150)
        self.rect(M+327, center, 27, 1, RED)
        self.rect(M+354, center-20, W-368, 40, RED)
        self.label(M+354+(W-368)/2, center+4, "Both must pass", 10, "Bold", "#ffffff", "center")
        y = self.table(y+137, parts[2], [142,W-267,125], numeric=(2,), total=True)
        for para in parts[3:]:
            y = self.paragraph(y+16, para)
        self.end(y)

    def settlement(self):
        self.begin("Security and settlement")
        parts, y = self.section(3, 75)
        for para in parts:
            y = self.paragraph(y, para)+12
        parts, y = self.section(4, y+13)
        y = self.paragraph(y, parts[0])+17
        self.rect(M, y, W, 97, PALE)
        self.label(M+15, y+19, "FIG. 03    /    CONFIRMATION STAGES", 8.5, "Mono", RED)
        col = (W-30)/3
        for i, (title, sub) in enumerate([("Seen by a node","Local queue"),
                                          ("Included in a block","First confirmation"),
                                          ("More blocks follow","Confirmations increase")]):
            x = M+15+i*col
            if i<2:
                self.rect(x,y+39,col,1,RULE)
            self.rect(x,y+36,7,7,RED)
            self.label(x,y+62,title,10,"Bold",limit=col-3)
            self.label(x,y+79,sub,9,"Text",MUTE,limit=col-3)
        y += 113
        for para in parts[1:]:
            y = self.paragraph(y, para)+11
        self.end(y)

    def issuance(self):
        self.begin("Issuance and protocol changes")
        parts, y = self.section(5, 71, 23)
        y = self.paragraph(y, parts[0], size=10, leading=14)+15
        rows = parts[1]
        self.rect(M, y, W, 116, PALE)
        self.label(M+14, y+19, rows[0][0], 9,"Bold")
        self.label(WIDTH-M-14, y+19, rows[0][1], 9,"Bold",INK,"right")
        for i, row in enumerate(rows[1:]):
            baseline = y+40+i*21
            self.label(M+14,baseline,row[0],9.5,"Mono")
            self.rect(M+139,baseline-8,250*float(row[1])/float(rows[1][1]),8,RED)
            self.label(WIDTH-M-14,baseline,row[1],9.5,"Mono",INK,"right")
        y += 130
        for para in parts[2:]:
            y = self.paragraph(y, para, size=10, leading=14)+10
        parts, y = self.section(6, y+4, 19.5)
        y = self.paragraph(y, parts[0], size=10, leading=14)+10
        y = self.table(y, parts[1], [W*.54,W*.46], size=9)
        y = self.paragraph(y+12, parts[2], size=10, leading=14)
        self.end(y)

    def trust(self):
        self.begin("Updates, boundaries and reproducibility")
        parts, y = self.section(7, 75)
        y = self.paragraph(y, parts[0])
        y += 15
        self.rect(M,y,W,58,INK)
        for i, (tag, text) in enumerate([("01   TRUST","Verify metadata"),("02   PACKAGE","Match the digest"),
                                        ("03   INSTALL","Wait until safe")]):
            x = M+i*W/3+15
            self.label(x,y+21,tag,9,"Mono","#ff8390")
            self.label(x,y+41,text,11,"Bold","#ffffff")
        y = self.paragraph(y+74, parts[1])
        parts, y = self.section(8, y+25, 23)
        for para in parts:
            y = self.paragraph(y, para)+12
        y += 15
        self.label(M,y,"STANDARDS AND SOURCE MATERIAL",9,"Mono",RED)
        y += 10
        for i, (name, url) in enumerate(self.urls.items()):
            x, top = M+i%2*W/2, y+i//2*28
            self.rect(x,top,W/2-12,.5,RULE)
            self.label(x,top+18,name[0].upper()+name[1:],10,"Bold",INK,limit=W/2-37)
            self.label(x+W/2-13,top+18,">",10,"Mono",RED,"right")
            self.c.linkURL(url,(x,HEIGHT-top-28,x+W/2-12,HEIGHT-top),relative=0,thickness=0)
        self.end(y+28*((len(self.urls)+1)//2))

    def build(self):
        for draw in [self.cover, self.payment, self.signatures, self.settlement, self.issuance, self.trust]:
            draw()
        self.c.save()
        OUTPUT.write_bytes(self.data.getvalue())
        print(f"Wrote {OUTPUT.name} ({len(self.data.getvalue()):,} bytes)")


if __name__ == "__main__":
    register_faces()
    Paper().build()
