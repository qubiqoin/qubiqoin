"""Regression checks for the illustrated guides, datasets and GitHub diagrams."""
from html.parser import HTMLParser
import json
from pathlib import Path
import sys
import unittest
from xml.etree import ElementTree

SITE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SITE))
import specdata
import visual_guides as guides


class Sliders(HTMLParser):
    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if "data-viz-steps" in attrs:
            self.steps = json.loads(attrs["data-viz-steps"])
        if tag == "input":
            self.maximum = int(attrs["max"])


class GuideTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.c = specdata.load()

    def test_illustrated_sources(self):
        slugs = {item[0] for item in guides.PAGES}
        self.assertEqual(len(slugs), len(guides.PAGES))
        for slug in slugs:
            with self.subTest(slug=slug):
                md = (SITE / "docs" / "visual" / (slug+".md")).read_text(encoding="utf-8")
                self.assertEqual(md.count("{{visual:"+slug+"}}"), 1)
                svg = ElementTree.fromstring(guides.plate(slug, self.c))
                self.assertEqual(svg.attrib["role"], "img")
                self.assertTrue(svg.attrib["aria-label"])
                self.assertTrue(svg.find("{http://www.w3.org/2000/svg}desc").text)

    def test_embedded_steps(self):
        for slug, count, last in [("issuance", 29, "0.00000001 QBQ per block"),
                                  ("signatures", 10, "370,780 bytes"),
                                  ("confirmations", 12, "Tip 8,421"),
                                  ("mining", 100, "Mature at 10,560")]:
            with self.subTest(slug=slug):
                panel = Sliders()
                panel.feed(guides.render(slug, self.c))
                self.assertEqual(panel.maximum, count)
                self.assertEqual(len(panel.steps), count)
                self.assertIn(last, panel.steps[-1])

    def test_readme_plates_match_the_website(self):
        for slug in ("map", "confirmations", "signatures", "issuance"):
            target = SITE.parent / "docs" / "images" / ("visual-"+slug+".svg")
            self.assertEqual(target.read_text(encoding="utf-8").strip(), guides.plate(slug, self.c))


if __name__ == "__main__":
    unittest.main()
