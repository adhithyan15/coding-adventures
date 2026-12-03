"""Tests for `readme_stats.py`: the README table must equal the stats JSON."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from io import StringIO
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import readme_stats as rs

DOC = {
    "commit": "43904daec380bb3229c38e5bd6ff109f51150974",
    "commitDate": "2026-12-01",
    "commitsOnMain": 18561,
    "counts": {
        "packages": 6019,
        "programs": 228,
        "specs": 2578,
        "lessonShards": 2393,
        "requiredCapabilitiesFiles": 4029,
        "grammarFamilies": 63,
    },
    "hostLanguageLanes": {"count": 18},
}


def readme_for(doc: dict) -> str:
    return f"# T\n\ntext\n\n{rs.BEGIN}\n{rs.render_table(doc)}\n{rs.END}\n\nmore\n"


class RenderTests(unittest.TestCase):
    def test_numbers_come_from_the_json(self):
        table = rs.render_table(DOC)
        self.assertIn("| Packages | 6,019 |", table)
        self.assertIn("| Host language lanes | 18 |", table)
        self.assertIn("As of `43904daec380` (2026-12-01).", table)

    def test_missing_fields_are_errors(self):
        for bad in ({}, {**DOC, "counts": {}}, {**DOC, "commit": "abc"}):
            with self.assertRaises(rs.ReadmeStatsError):
                rs.render_table(bad)

    def test_non_integer_count_is_an_error(self):
        bad = {**DOC, "counts": {**DOC["counts"], "packages": "6019"}}
        with self.assertRaises(rs.ReadmeStatsError):
            rs.render_table(bad)


class CheckTests(unittest.TestCase):
    def test_in_sync_passes(self):
        self.assertIsNone(rs.check(readme_for(DOC), DOC))

    def test_hand_edited_number_fails(self):
        edited = readme_for(DOC).replace("6,019", "7,000")
        self.assertIn("differs", rs.check(edited, DOC))

    def test_json_moving_on_fails(self):
        newer = {**DOC, "counts": {**DOC["counts"], "packages": 6100}}
        self.assertIsNotNone(rs.check(readme_for(DOC), newer))

    def test_markers_required_exactly_once(self):
        for text in ("no markers", readme_for(DOC) + rs.BEGIN):
            with self.assertRaises(rs.ReadmeStatsError):
                rs.check(text, DOC)

    def test_rewrite_repairs_and_keeps_surroundings(self):
        stale = readme_for(DOC).replace("6,019", "1")
        fixed = rs.rewrite(stale, DOC)
        self.assertIsNone(rs.check(fixed, DOC))
        self.assertTrue(fixed.startswith("# T\n\ntext"))
        self.assertTrue(fixed.endswith("more\n"))


class MainTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = Path(self.tmp.name)
        (self.repo / "code/sites/data").mkdir(parents=True)
        (self.repo / rs.STATS_REL).write_text(json.dumps(DOC), encoding="utf-8")

    def tearDown(self):
        self.tmp.cleanup()

    def run_main(self, flag):
        with mock.patch("sys.stderr", StringIO()) as err, mock.patch("sys.stdout", StringIO()):
            code = rs.main([flag], self.repo)
        return code, err.getvalue()

    def test_check_write_roundtrip(self):
        (self.repo / rs.README_REL).write_text(readme_for(DOC).replace("6,019", "1"), encoding="utf-8")
        self.assertEqual(self.run_main("--check")[0], 1)
        self.assertEqual(self.run_main("--write")[0], 0)
        self.assertEqual(self.run_main("--check")[0], 0)

    def test_missing_readme_is_a_failure(self):
        code, err = self.run_main("--check")
        self.assertEqual(code, 1)
        self.assertIn("readme_stats:", err)


class RealRepoTests(unittest.TestCase):
    def test_committed_readme_matches_committed_json(self):
        root = rs.REPO_ROOT
        readme = root / rs.README_REL
        stats = root / rs.STATS_REL
        if not (readme.is_file() and stats.is_file()):
            self.skipTest("README or stats JSON not checked out")
        self.assertIsNone(rs.check(readme.read_text(encoding="utf-8"), json.loads(stats.read_text(encoding="utf-8"))))


if __name__ == "__main__":
    unittest.main()
