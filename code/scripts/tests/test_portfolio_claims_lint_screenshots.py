"""The optional ``screenshots`` field of a product record (PF01 section 7) in the claims lint."""

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import portfolio_claims_lint as lint

FIXTURES = Path(__file__).resolve().parent / "fixtures" / "portfolio_claims"
BASE = json.loads((FIXTURES / "valid.product").read_text(encoding="utf-8"))
SLUG = BASE["slug"]
DIRECTORY = f"code/sites/products/data/screenshots/{SLUG}/"
GOOD_SRC = f"{DIRECTORY}shot.png"
FILES = {GOOD_SRC, *BASE["paths"], *(e["path"] for e in BASE["evidence"])}


def shot(**changes):
    entry = {
        "src": GOOD_SRC,
        "alt": "A grid of coloured boxes",
        "caption": "Grid areas, drawn with a synthetic font.",
        "width": 240,
        "height": 120,
        "commit": "e56e63df548",
        "command": "cargo run -p example",
    }
    entry.update(changes)
    return entry


def findings(shots):
    product = dict(BASE)
    if shots is not None:
        product["screenshots"] = shots
    return [str(f) for f in lint.lint_product("t.product", product, FILES, lambda: set()) if "screenshots" in str(f) or "PC-01" in str(f)]


class ScreenshotsFieldTests(unittest.TestCase):
    def test_absent_field_is_fine(self):
        self.assertEqual(findings(None), [])

    def test_accepts_a_reproducible_screenshot(self):
        self.assertEqual(findings([shot()]), [])

    def test_refuses_each_rule(self):
        cases = {
            "must be a non-empty list": [],
            "exactly": [{"src": GOOD_SRC}],
            "alt must be": [shot(alt="")],
            "caption must be": [shot(caption=" ")],
            "command must be": [shot(command="")],
            "commit must be": [shot(commit="HEAD")],
            "width must be": [shot(width=0)],
            "[PC-09]": [shot(src="/etc/passwd")],
            "[PC-09] ": [shot(src=f"{DIRECTORY}../x.png")],
            "directly inside": [shot(src="code/specs/x.png")],
            "must end in": [shot(src=f"{DIRECTORY}x.gif")],
            "[PC-10]": [shot(src=f"{DIRECTORY}missing.png")],
            "listed twice": [shot(), shot()],
        }
        for needle, shots in cases.items():
            with self.subTest(needle=needle):
                self.assertTrue(any(needle in f for f in findings(shots)), findings(shots))


if __name__ == "__main__":
    unittest.main()
