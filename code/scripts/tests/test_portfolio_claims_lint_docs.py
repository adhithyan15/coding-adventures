"""The optional ``docs`` field of a product record (PF-021) in the claims lint."""

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import portfolio_claims_lint as lint

REPO = Path(__file__).resolve().parents[3]
BASE = json.loads((REPO / "code/sites/products/data/kiln.product").read_text(encoding="utf-8"))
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

    def test_real_products_with_docs_pass(self):
        files = lint.tracked_files(REPO)
        for name in ("cli-builder", "forme"):
            path = REPO / f"code/sites/products/data/{name}.product"
            product = json.loads(path.read_text(encoding="utf-8"))
            self.assertIn("docs", product)
            out = lint.lint_product(str(path), product, files, lambda: set())
            self.assertEqual([str(f) for f in out], [])


if __name__ == "__main__":
    unittest.main()
