"""The optional ``docs`` field of a product record (PF-021) in the claims lint."""

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import portfolio_claims_lint as lint

# A valid product from this script's own fixtures, so the test does not depend
# on any site's data being present in the checkout.
FIXTURES = Path(__file__).resolve().parent / "fixtures" / "portfolio_claims"
BASE = json.loads((FIXTURES / "valid.product").read_text(encoding="utf-8"))
FILES = {"code/specs/a.md", "code/specs/b.txt", *BASE["paths"], *(e["path"] for e in BASE["evidence"])}


def findings(docs):
    product = dict(BASE)
    if docs is not None:
        product["docs"] = docs
    stats = lambda: set()
    return [str(f) for f in lint.lint_product("t.product", product, FILES, stats)]


class DocsFieldTests(unittest.TestCase):
    def test_absent_docs_is_fine(self):
        self.assertEqual([f for f in findings(None) if "docs" in f], [])

    def test_accepts_a_file_a_list_of_parts_and_a_generator(self):
        docs = [
            {"slug": "one", "title": "One", "source": "code/specs/a.md", "sections": ["## A"], "description": "d"},
            {"slug": "two", "title": "Two", "source": [{"path": "code/specs/a.md", "heading": "H", "sections": ["## A"]}]},
            {"slug": "three", "title": "Three", "source": {"generated": "cli-builder-usage"}},
        ]
        self.assertEqual([f for f in findings(docs) if "docs" in f or "PC-01" in f], [])

    def test_refuses_the_same_things_the_site_refuses(self):
        cases = {
            "must be a non-empty list": [],
            "must be an object with slug, title, source": [{"slug": "x", "title": "X"}],
            "not 'index'": [{"slug": "index", "title": "X", "source": "code/specs/a.md"}],
            "used twice": [{"slug": "x", "title": "X", "source": "code/specs/a.md"}] * 2,
            "must be a .md file": [{"slug": "x", "title": "X", "source": "code/specs/b.txt"}],
            "does not exist in the repository": [{"slug": "x", "title": "X", "source": "code/specs/missing.md"}],
            "contains '..'": [{"slug": "x", "title": "X", "source": "code/../a.md"}],
            "must be a .md path, a non-empty list of parts": [{"slug": "x", "title": "X", "source": 3}],
        }
        for expected, docs in cases.items():
            self.assertTrue(any(expected in f for f in findings(docs)), (expected, findings(docs)))


if __name__ == "__main__":
    unittest.main()


class ShowcaseFieldTests(unittest.TestCase):
    def test_closed_bounded_plain_text_contract(self):
        import copy

        valid = {
            "eyebrow": "Publisher", "headline": "Complete pages", "summary": "Static content",
            "benefits": [{"title": "One", "body": "A benefit"}] * 2,
            "workflow": [{"title": "Build", "body": "A step"}] * 2,
        }

        def errors(value):
            product = dict(BASE, showcase=value)
            return [str(f) for f in lint.lint_product(
                BASE["slug"] + ".product", product, FILES, lambda: set()
            ) if "showcase" in str(f)]

        self.assertEqual(errors(valid), [])
        invalid = [None, {}, dict(valid, extra="typo"), dict(valid, headline=" "),
                   dict(valid, summary="{{stat:counts.packages}}"),
                   dict(valid, benefits=[]), dict(valid, workflow=valid["workflow"] * 4)]
        bad_card = copy.deepcopy(valid)
        bad_card["benefits"][0]["html"] = "<b>not a field</b>"
        invalid.append(bad_card)
        for value in invalid:
            with self.subTest(value=value):
                self.assertTrue(errors(value))
