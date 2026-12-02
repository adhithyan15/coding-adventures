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


if __name__ == "__main__":
    unittest.main()
