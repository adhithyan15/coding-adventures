"""Tests for benchmark_content_guard.py (synthetic text only, no real items)."""

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import benchmark_content_guard as g

SYNTHETIC = (
    "The quick brown fox jumps over the lazy dog while seven purple "
    "elephants quietly compose a sonnet about distant frozen lighthouses "
    "and the rivers that never reach the sea at all."
)


def banned_for(text, item_id="test:1"):
    out = {}
    for h in g.sampled_shingles(text):
        out.setdefault(h, set()).add(item_id)
    return out


class GuardTests(unittest.TestCase):
    def test_exact_text_is_flagged(self):
        self.assertTrue(g.scan_text(SYNTHETIC, banned_for(SYNTHETIC)))

    def test_reflowed_and_json_escaped_text_is_flagged(self):
        mangled = SYNTHETIC.upper().replace(" ", "\\n  ").replace(",", ";")
        self.assertTrue(g.scan_text('{"q": "' + mangled + '"}', banned_for(SYNTHETIC)))

    def test_unrelated_text_is_clean(self):
        self.assertEqual(g.scan_text("nothing to see here " * 50, banned_for(SYNTHETIC)), [])

    def test_item_shape_flagged(self):
        rec = '{"id": "672597fcf6", "question": "x", "answer": "y", "category": "Math"}'
        self.assertTrue(g.scan_text(rec, {}))

    def test_canary_marker(self):
        old = g.HLE_MARKERS
        g.HLE_MARKERS = ("0000-canary",)
        try:
            self.assertTrue(g.scan_text("xx 0000-canary yy", {}))
        finally:
            g.HLE_MARKERS = old

    def test_generate_has_no_words(self):
        out = g.generate([{"id": "t:1", "text": SYNTHETIC}])
        self.assertNotIn("lighthouses", out)
        self.assertIn("t:1 ", out)

    def test_forbidden_path(self):
        p = Path("code/specs/data/adj99-hle100-run/batches/batch_00.json")
        self.assertTrue(g.check_paths([p]))
        self.assertFalse(g.check_paths([Path("code/specs/data/adj99-hle100-run/aggregate.json")]))

    def test_scan_root_end_to_end(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "bad.md").write_text(SYNTHETIC)
            (Path(d) / "ok.md").write_text("fine")
            problems = g.scan(Path(d), banned_for(SYNTHETIC))
            self.assertEqual(len(problems), 1)
            self.assertIn("bad.md", problems[0])

    def test_repo_is_clean(self):
        self.assertEqual(g.scan(None, g.load_banned()), [])


class ItemIdTests(unittest.TestCase):
    """Item IDs inside benchmark data directories (synthetic IDs only)."""

    BENCH = "code/specs/data/adj99-hle100-run/FINDINGS.md"
    OID24 = "6612ab34cd56ef7801a2b3c4"
    PFX10 = "66e1a2b3c4"

    def test_planted_24_hex_id_is_caught(self):
        # Sabotage case: an ObjectId planted in a findings file must fail.
        text = f"Some prose about a result for {self.OID24} and more."
        self.assertTrue(g.scan_text(text, {}, self.BENCH))

    def test_prefix_in_item_context_is_caught(self):
        text = f"- `{self.PFX10}`: the gold value is wrong"
        self.assertTrue(g.scan_text(text, {}, self.BENCH))

    def test_prefix_as_json_key_is_caught(self):
        text = f'{{"grid": {{"{self.PFX10}": {{"arm": "C"}}}}}}'
        self.assertTrue(g.scan_text(text, {}, "code/specs/data/e2-correctability/x.json"))

    def test_prefix_without_item_context_is_ignored(self):
        self.assertEqual(g.scan_text(f"checksum {self.PFX10} ok", {}, self.BENCH), [])

    def test_commit_hash_line_is_ignored(self):
        text = f"Fixed in commit {self.PFX10} after the item review."
        self.assertEqual(g.scan_text(text, {}, self.BENCH), [])

    def test_non_benchmark_paths_are_not_scoped(self):
        text = f"item {self.OID24}"
        self.assertEqual(g.scan_text(text, {}, "code/specs/fixtures/hash-v1/cases.json"), [])
        self.assertEqual(g.scan_text(text, {}, "code/specs/data/adj-facts-stdlib/x.md"), [])
        self.assertEqual(g.scan_text(text, {}), [])

    def test_allow_marker_opts_out(self):
        text = f"# benchmark-guard: allow-ids\nitem {self.OID24}"
        self.assertEqual(g.scan_text(text, {}, self.BENCH), [])

    def test_hashed_and_lettered_references_are_clean(self):
        text = "item E, hash 3f9a1c0d2b7e, 64-hex " + "ab12" * 16
        self.assertEqual(g.scan_text(text, {}, self.BENCH), [])

    def test_scan_root_catches_planted_id_in_tree(self):
        with tempfile.TemporaryDirectory() as d:
            sub = Path(d) / "specs" / "data" / "adj77-demo"
            sub.mkdir(parents=True)
            (sub / "FINDINGS.md").write_text(f"gold for {self.OID24} was wrong")
            problems = g.scan(Path(d), {})
            self.assertEqual(len(problems), 1)
            self.assertIn("FINDINGS.md", problems[0])
            self.assertNotIn(self.OID24, problems[0])


if __name__ == "__main__":
    unittest.main()
