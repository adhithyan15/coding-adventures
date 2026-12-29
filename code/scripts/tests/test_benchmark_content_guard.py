"""Tests for benchmark_content_guard.py (synthetic text only, no real items)."""

import json
import sys
import tempfile
import time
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

    def test_portfolio_registry_runs_one_full_scan(self):
        # The registered command is the live-tree check. Keep this test on the
        # registration so the unit suite does not sweep the repository again.
        registry = g.REPO / "code/scripts/portfolio_checks.d/benchmark-content-guard.json"
        commands = json.loads(registry.read_text(encoding="utf-8"))["commands"]
        self.assertEqual(commands.count(["code/scripts/benchmark_content_guard.py"]), 1)


class ItemIdTests(unittest.TestCase):
    """Item IDs (synthetic IDs only)."""

    BENCH = "code/specs/data/adj99-hle100-run/FINDINGS.md"
    OID24 = "6612ab34cd56ef7801a2b3c4"
    PFX10 = "66e1a2b3c4"

    def flagged(self, text, path=None, **kw):
        return bool(g.scan_text(text, {}, path or self.BENCH, **kw))

    def test_planted_24_hex_id_is_caught(self):
        self.assertTrue(self.flagged(f"prose about {self.OID24} and more."))

    def test_any_24_hex_in_scoped_dir_is_caught(self):
        for path in ("code/specs/data/adj12-x/a.json", "code/specs/DATA/E2-x/a.md",
                     "code/specs/data/humanity-run/a.md"):
            self.assertTrue(g.scan_text(f"value {self.OID24}", {}, path), path)

    def test_24_hex_outside_data_dirs_needs_item_context(self):
        other = "code/packages/go/aes/gcm_test.go"
        self.assertEqual(g.scan_text(f'nonce := "{self.OID24}" // 96-bit IV', {}, other), [])
        pbx = f"\t\t{self.OID24.upper()} /* Sources */ = {{isa = PBXGroup;}};"
        self.assertEqual(g.scan_text(pbx, {}, "code/programs/swift/x/x.pbxproj"), [])
        self.assertTrue(g.scan_text(f"gold answer {self.OID24}", {}, other))
        self.assertTrue(g.scan_text(f"HLE item_id={self.OID24}", {}, other))
        self.assertTrue(g.scan_text(f"answer {self.OID24} see git", {}, other))
        # The item word must be on the SAME line.
        self.assertEqual(g.scan_text(f"gold\n{self.OID24}\nanswer", {}, other), [])
        # Word match is a word start: "shape"/"examine" style accidents are limited to prefixes.
        self.assertEqual(g.scan_text(f"nonce {self.OID24} prefixgold", {}, other), [])

    def test_uppercase_and_underscore_forms(self):
        self.assertTrue(self.flagged(f"item {self.OID24.upper()}"))
        self.assertTrue(self.flagged(f"item_{self.PFX10}"))
        self.assertTrue(self.flagged(f"item_{self.PFX10.upper()}"))
        self.assertTrue(self.flagged(f"x_{self.OID24}"))

    def test_prefix_flagged_without_any_context_word(self):
        self.assertTrue(self.flagged(f"| {self.PFX10} | C |"))
        self.assertTrue(self.flagged(f"{self.PFX10}"))
        self.assertTrue(self.flagged('{"' + self.PFX10 + '": 1}'))

    def test_11_to_23_hex_runs_flagged_in_scope(self):
        self.assertTrue(self.flagged("66e1a2b3c4d5e6"))
        self.assertTrue(self.flagged("66e1a2b3c4d5e6f7a8b9c0"))

    def test_prefix_not_flagged_outside_scope(self):
        self.assertEqual(g.scan_text(f"item {self.PFX10}", {}, "code/specs/other/x.md"), [])

    def test_scope_is_case_insensitive_and_covers_humanity(self):
        for path in ("code/specs/DATA/ADJ12-x/a.md", "code/specs/data/Humanity-run/a.md",
                     "code/specs/data/last-exam-x/a.md", "code/specs/data/e2-x/a.md"):
            self.assertTrue(self.flagged(f"{self.PFX10}", path), path)

    def test_commit_cue_exempts_only_10_hex_directly_after_cue(self):
        for cue in ("commit ", "sha ", "@", "/commit/", "merge "):
            self.assertFalse(self.flagged(f"fixed in {cue}{self.PFX10}"), cue)
        # A keyword elsewhere on the line does not exempt.
        self.assertTrue(self.flagged(f"the shape of {self.PFX10} after commit"))
        self.assertTrue(self.flagged(f"share {self.PFX10}"))

    def test_plain_words_and_digits_are_clean(self):
        self.assertEqual(g.scan_text("6200000000 and 66666666666", {}, self.BENCH), [])

    def test_in_file_marker_no_longer_exempts(self):
        text = f"# benchmark-guard: allow-ids\nitem {self.OID24} {self.PFX10}"
        self.assertTrue(self.flagged(text))

    def test_allow_ids_comes_only_from_the_allowlist(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "fx").mkdir()
            (root / "fx" / "a.json").write_text(f'{{"gold": "{self.OID24}"}}')
            self.assertEqual(len(g.scan(root, {})), 1)
            self.assertEqual(g.scan(root, {}, {"fx/a.json"}), [])
            self.assertEqual(len(g.scan(root, {}, {"fx/other.json"})), 1)

    def test_allowlist_refuses_missing_files_and_missing_reasons(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "real.txt").write_text("x")
            al = root / "al.txt"
            al.write_text("# c\nreal.txt :: fixture\nghost.txt :: why\nreal.txt\n")
            allowed, errors = g.load_allowlist(al, root)
            self.assertEqual(allowed, {"real.txt"})
            self.assertEqual(len(errors), 2)

    def test_repo_allowlist_is_valid(self):
        _, errors = g.load_allowlist()
        self.assertEqual(errors, [])

    def test_self_files_are_exact_paths(self):
        self.assertTrue(all("/" in f for f in g.SELF_FILES))
        with tempfile.TemporaryDirectory() as d:
            sub = Path(d) / "elsewhere"
            sub.mkdir()
            (sub / "benchmark_content_guard.py").write_text(f"gold {self.OID24}")
            self.assertEqual(len(g.scan(Path(d), {})), 1)

    def test_oversize_and_unreadable_files_fail_the_run(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "big.txt").write_text("x" * 100)
            old = g.MAX_FILE_BYTES
            g.MAX_FILE_BYTES = 10
            try:
                problems = g.scan(root, {})
            finally:
                g.MAX_FILE_BYTES = old
            self.assertEqual(len(problems), 1)
            self.assertIn("not scanned", problems[0])

    def test_invalid_utf8_is_decoded_with_replacement(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "a.bin.txt").write_bytes(b"\xff\xfe gold " + self.OID24.encode())
            self.assertEqual(len(g.scan(Path(d), {})), 1)

    def test_long_single_line_is_fast(self):
        text = " ".join([self.PFX10] * 2000) + " item"
        t = time.perf_counter()
        n = g.item_id_count(text, True)
        self.assertEqual(n, 2000)
        self.assertLess(time.perf_counter() - t, 0.5)
        t = time.perf_counter()
        g.scan_text("item " * 40000 + self.OID24, {}, self.BENCH)
        self.assertLess(time.perf_counter() - t, 1.0)
        t = time.perf_counter()
        line = " ".join([self.OID24] * 2000) + " exam"
        self.assertEqual(g.item_id_count(line, False), 2000)
        self.assertEqual(g.item_id_count(" ".join([self.OID24] * 2000), False), 0)
        self.assertLess(time.perf_counter() - t, 1.0)

    def test_exam_is_a_word_not_a_prefix(self):
        other = "code/packages/x/y.py"
        self.assertEqual(g.scan_text(f"example nonce {self.OID24}", {}, other), [])
        self.assertTrue(g.scan_text(f"exam {self.OID24}", {}, other))

    def test_scan_root_catches_planted_id_in_tree(self):
        with tempfile.TemporaryDirectory() as d:
            sub = Path(d) / "specs" / "data" / "adj77-demo"
            sub.mkdir(parents=True)
            (sub / "FINDINGS.md").write_text(f"gold for {self.OID24} was wrong")
            problems = g.scan(Path(d), {})
            self.assertEqual(len(problems), 1)
            self.assertNotIn(self.OID24, problems[0])


if __name__ == "__main__":
    unittest.main()
