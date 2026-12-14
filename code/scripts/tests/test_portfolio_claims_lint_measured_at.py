"""The optional ``measuredAt`` field of a product record (PF01 section 9) in the claims lint.

A product page prints "As of <commit>, <date>" above its evidence.  Before
this field existed every page printed the seed snapshot (2026-11-30), even a
page written two weeks later.  These tests pin each rule the lint applies to
the per-record stamp:

    input                                   finding
    --------------------------------------  ------------------------------
    field absent                            none (page uses the seed date)
    {"sha": "338e8379456", "date": ...}     none
    extra or missing key                    PC-02 exactly sha, date
    sha not 7..40 lowercase hex             PC-02 sha
    date not YYYY-MM-DD                     PC-02 date
    date before the seed snapshot           PC-02 earlier than the seed
"""

import json
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import portfolio_claims_lint as lint

FIXTURES = Path(__file__).resolve().parent / "fixtures" / "portfolio_claims"
BASE = json.loads((FIXTURES / "valid.product").read_text(encoding="utf-8"))
FILES = {*BASE["paths"], *(e["path"] for e in BASE["evidence"])}
GOOD = {"sha": "338e8379456", "date": "2026-12-14"}


def findings(stamp=None, *, present=True):
    product = dict(BASE)
    if present:
        product["measuredAt"] = stamp
    return [
        str(f)
        for f in lint.lint_product("t.product", product, FILES, lambda: set())
        if "measuredAt" in str(f) or "PC-01" in str(f)
    ]


class MeasuredAtFieldTests(unittest.TestCase):
    def test_absent_field_is_fine(self):
        self.assertEqual(findings(present=False), [])

    def test_accepts_a_commit_and_date(self):
        self.assertEqual(findings(GOOD), [])
        self.assertEqual(findings({"sha": "a" * 40, "date": "2026-11-30"}), [])

    def test_refuses_a_non_object_or_wrong_keys(self):
        for stamp in ("338e8379456", [], {"sha": GOOD["sha"]}, {**GOOD, "by": "me"}):
            with self.subTest(stamp=stamp):
                self.assertEqual(
                    findings(stamp), ["t.product: [PC-02] measuredAt must be an object with exactly sha, date"]
                )

    def test_refuses_a_malformed_sha(self):
        for sha in ("338e83", "338E8379456", "g38e8379456", "a" * 41, 338, "338e8379456\n"):
            with self.subTest(sha=sha):
                self.assertEqual(
                    findings({**GOOD, "sha": sha}),
                    ["t.product: [PC-02] measuredAt.sha must be 7 to 40 lowercase hex digits"],
                )

    def test_refuses_a_malformed_date(self):
        for date in ("2026-12-1", "14/12/2026", "", None, "2026-12-14\n", "２０２６-12-14"):
            with self.subTest(date=date):
                self.assertEqual(
                    findings({**GOOD, "date": date}), ["t.product: [PC-02] measuredAt.date must be YYYY-MM-DD"]
                )

    def test_refuses_a_date_before_the_seed_snapshot(self):
        self.assertEqual(
            findings({**GOOD, "date": "2026-11-29"}),
            ["t.product: [PC-02] measuredAt.date must not be earlier than the seed snapshot 2026-11-30"],
        )

    def test_the_seed_date_matches_the_site(self):
        model = (Path(__file__).resolve().parents[2] / "sites" / "products" / "model.ts").read_text(encoding="utf-8")
        self.assertIn(f'date: "{lint.SEED_SNAPSHOT_DATE}"', model)


if __name__ == "__main__":
    unittest.main()
