"""Tests for `portfolio_claims_lint.py`.

Every rule has a fixture file that breaks exactly that rule, plus a valid
fixture that must pass.  A rule with only a passing test would stay green if the
rule were deleted, so each failure fixture asserts the *specific* rule id.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from io import StringIO
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

import portfolio_claims_lint as pcl

FIXTURES = HERE / "fixtures" / "portfolio_claims"
FILES = {
    "code/packages/python/example/src/a.py",
    "code/packages/python/example/tests/test_a.py",
    "code/specs/data/example/claim.pif",
}
STATS = {"counts.packages", "counts.specs", "commit"}


def lint(name: str, files=FILES, stats=STATS):
    return pcl.lint_file(FIXTURES / f"{name}.product", set(files), set(stats))


def rules(findings) -> set[str]:
    return {f.rule for f in findings}


class FixtureTests(unittest.TestCase):
    def test_valid_passes(self):
        self.assertEqual(lint("valid"), [])

    def test_each_failure_fixture_trips_its_rule(self):
        expected = {
            "unknown-badge": "PC-05",
            "unknown-status": "PC-04",
            "unknown-line": "PC-03",
            "missing-path": "PC-10",
            "missing-evidence-path": "PC-10",
            "traversal-path": "PC-09",
            "absolute-path": "PC-09",
            "no-limitations": "PC-06",
            "kernel-not-pif": "PC-07",
            "unknown-stat": "PC-08",
            "missing-field": "PC-01",
            "unknown-field": "PC-01",
            "bad-timeline": "PC-02",
            "bad-demo": "PC-02",
            "wrong-slug": "PC-02",
            "not-json": "PC-00",
        }
        for name, rule in expected.items():
            with self.subTest(name):
                self.assertIn(rule, rules(lint(name)))

    def test_failure_fixtures_trip_only_their_own_rule(self):
        # Guards against fixtures that fail for an accidental second reason.
        for name in ("unknown-badge", "unknown-status", "no-limitations", "unknown-stat"):
            with self.subTest(name):
                self.assertEqual(len(lint(name)), 1)

    def test_every_fixture_is_covered(self):
        names = {p.stem for p in FIXTURES.glob("*.product")}
        self.assertEqual(len(names), 17)

    def test_unreadable_file(self):
        out = pcl.lint_file(FIXTURES / "does-not-exist.product", set(), set())
        self.assertEqual(rules(out), {"PC-00"})
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / "bin.product"
            p.write_bytes(b"\xff\xfe")
            self.assertEqual(rules(pcl.lint_file(p, set(), set())), {"PC-00"})


class ProductShapeTests(unittest.TestCase):
    def good(self) -> dict:
        return json.loads((FIXTURES / "valid.product").read_text())

    def run_lint(self, product):
        return pcl.lint_product("p", product, set(FILES), set(STATS))

    def test_top_level_not_object(self):
        self.assertEqual(rules(self.run_lint([])), {"PC-01"})

    def test_live_needs_no_limitations(self):
        p = self.good()
        p.update(status="Live", limitations=[])
        self.assertEqual(self.run_lint(p), [])

    def test_every_nonlive_status_needs_a_limitation(self):
        for status in ("Ready", "Prototype", "Research", "Spec"):
            p = self.good()
            p.update(status=status, limitations=[])
            self.assertEqual(rules(self.run_lint(p)), {"PC-06"}, status)

    def test_all_closed_set_members_accepted(self):
        for line in pcl.LINES:
            p = self.good()
            p["line"] = line
            self.assertEqual(self.run_lint(p), [], line)
        for badge in pcl.BADGES:
            p = self.good()
            path = "code/specs/data/example/claim.pif" if badge == "Kernel-checked" else "code/packages/python/example"
            p["evidence"] = [{"badge": badge, "path": path, "note": "n"}]
            self.assertEqual(self.run_lint(p), [], badge)

    def test_scalar_and_list_type_errors(self):
        p = self.good()
        p.update(slug="Bad Slug", name="", pitch=3, how="x", posts=[1], builtFrom=["Not A Slug"],
                 usedBy="x", limitations="x", paths=[], commands=[{"cmd": ""}], timeline="x",
                 evidence="x", demo="x")
        out = self.run_lint(p)
        self.assertEqual(rules(out), {"PC-02"})
        self.assertGreaterEqual(len(out), 11)

    def test_evidence_item_shape(self):
        p = self.good()
        p["evidence"] = [
            {"badge": "Tested"},
            {"badge": "Tested", "path": 5, "note": "n"},
            {"badge": "Tested", "path": "code/packages/python/example", "note": ""},
        ]
        self.assertEqual(len(self.run_lint(p)), 3)

    def test_paths_item_types_and_whitespace(self):
        p = self.good()
        p["paths"] = [3, " code/specs/data/example/claim.pif", "code\\x", "C:/Users/x", ""]
        out = self.run_lint(p)
        self.assertEqual(rules(out), {"PC-02", "PC-09"})

    def test_directory_paths_and_trailing_slash(self):
        p = self.good()
        p["paths"] = ["code/packages/python/example/", "code/packages"]
        self.assertEqual(self.run_lint(p), [])

    def test_demo_variants(self):
        p = self.good()
        p["demo"] = {"kind": "page", "href": "https://example.com", "label": "Open"}
        self.assertEqual(self.run_lint(p), [])
        p["demo"] = {"kind": "bogus", "href": "x", "label": "y"}
        self.assertEqual(rules(self.run_lint(p)), {"PC-02"})
        p["demo"] = {"kind": "app", "href": 1, "label": 2}
        self.assertEqual(rules(self.run_lint(p)), {"PC-02"})

    def test_stat_tokens_found_in_nested_strings_and_spaced(self):
        p = self.good()
        p["how"] = ["{{ stat:counts.specs }} and {{stat:commit}}"]
        p["timeline"][0]["note"] = "{{stat:nope}}"
        self.assertEqual(rules(self.run_lint(p)), {"PC-08"})
        self.assertEqual(len(self.run_lint(p)), 1)

    def test_timeline_rejects_bool_pr_and_bad_date(self):
        p = self.good()
        p["timeline"] = [{"pr": True, "date": "2026-11-30", "note": "n"}]
        self.assertEqual(rules(self.run_lint(p)), {"PC-02"})
        p["timeline"] = [{"pr": 1, "date": "30/11/2026", "note": "n"}]
        self.assertEqual(rules(self.run_lint(p)), {"PC-02"})

    def test_finding_str(self):
        f = pcl.Finding("a.product", "PC-04", "bad")
        self.assertEqual(str(f), "a.product: [PC-04] bad")


class HelperTests(unittest.TestCase):
    def test_stat_keys_flattens_scalars_only(self):
        keys = pcl.stat_keys({"a": {"b": 1, "c": [1, 2]}, "d": "x", "e": True, "f": 1.5})
        self.assertEqual(keys, {"a.b", "d", "f"})

    def test_safe_repo_path(self):
        self.assertIsNone(pcl.safe_repo_path("code/a/b"))
        for bad in ("", " x", "a\\b", "/abs", "C:\\x", "a/../b", "a\0b"):
            self.assertIsNotNone(pcl.safe_repo_path(bad), repr(bad))

    def test_directories_of(self):
        self.assertEqual(pcl.directories_of({"a/b/c.txt", "a/d.txt", "top.txt"}), {"a", "a/b"})


def git(repo: Path, *args: str) -> None:
    env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull,
           "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.com",
           "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.com"}
    subprocess.run(["git", "-C", str(repo), *args], check=True, capture_output=True, env=env)


class MainTests(unittest.TestCase):
    """End to end against a throwaway git repository."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.repo = Path(self._tmp.name)
        git(self.repo, "init", "-q", "-b", "main")
        for rel in FILES:
            (self.repo / rel).parent.mkdir(parents=True, exist_ok=True)
            (self.repo / rel).write_text("x")
        stats = self.repo / pcl.STATS_REL
        stats.parent.mkdir(parents=True)
        stats.write_text(json.dumps({"counts": {"packages": 1, "specs": 2}, "commit": "x"}))
        # Published product data lives at code/sites/<site>/data/<slug>.product,
        # the only place the default run looks.
        site_data = self.repo / "code/sites/products/data"
        site_data.mkdir(parents=True)
        (site_data / "valid.product").write_text((FIXTURES / "valid.product").read_text())
        git(self.repo, "add", "-A")
        git(self.repo, "commit", "-q", "-m", "c")

    def run_main(self, argv):
        with mock.patch("sys.stdout", new=StringIO()) as out, mock.patch("sys.stderr", new=StringIO()) as err:
            code = pcl.main(argv, repo=self.repo)
        return code, out.getvalue(), err.getvalue()

    def test_default_discovers_tracked_products(self):
        code, out, _ = self.run_main([])
        self.assertEqual((code, "1 product file" in out), (0, True))

    def test_sparse_checkout_still_sees_paths(self):
        git(self.repo, "sparse-checkout", "set", "--no-cone", "/*", "!/code/packages/")
        self.assertFalse((self.repo / "code/packages/python/example/src/a.py").exists())
        code, _, _ = self.run_main([])
        self.assertEqual(code, 0)

    def test_reports_findings_and_exit_1(self):
        bad = self.repo / "code/sites/products/data/no-limitations.product"
        bad.write_text((FIXTURES / "no-limitations.product").read_text())
        code, _, err = self.run_main([str(bad)])
        self.assertEqual(code, 1)
        self.assertIn("PC-06", err)

    def test_token_with_missing_stats_fails_closed(self):
        code, _, err = self.run_main(["--stats", str(self.repo / "nope.json")])
        self.assertEqual(code, 1)
        self.assertIn("PC-11", err)

    def test_token_with_invalid_stats_json_fails_closed(self):
        bad = self.repo / "bad.json"
        bad.write_text("{ nope")
        code, _, err = self.run_main(["--stats", str(bad)])
        self.assertEqual((code, "PC-11" in err), (1, True))

    def test_no_tokens_and_no_stats_file_passes(self):
        product = json.loads((FIXTURES / "valid.product").read_text())
        product["pitch"] = "No tokens here."
        path = self.repo / "code/sites/products/data/valid.product"
        path.write_text(json.dumps(product))
        (self.repo / pcl.STATS_REL).unlink()
        code, out, _ = self.run_main([str(path)])
        self.assertEqual((code, "ok (1 product" in out), (0, True))

    def test_stats_loaded_once_for_many_products(self):
        with mock.patch.object(pcl, "load_stats_keys", return_value=STATS) as load:
            self.run_main([str(self.repo / "code/sites/products/data/valid.product")] * 2)
        self.assertEqual(load.call_count, 1)

    def test_not_a_git_repo_is_usage_error(self):
        with tempfile.TemporaryDirectory() as d, mock.patch("sys.stderr", new=StringIO()):
            self.assertEqual(pcl.main([], repo=Path(d)), 2)

    def test_no_products_needs_no_stats(self):
        git(self.repo, "rm", "-q", "code/sites/products/data/valid.product")
        (self.repo / pcl.STATS_REL).unlink()
        code, out, _ = self.run_main([])
        self.assertEqual((code, "no product files" in out), (0, True))

    def test_explicit_stats_path(self):
        alt = self.repo / "alt.json"
        alt.write_text(json.dumps({"counts": {"packages": 1}}))
        code, _, _ = self.run_main(["--stats", str(alt), str(self.repo / "code/sites/products/data/valid.product")])
        self.assertEqual(code, 0)


if __name__ == "__main__":
    unittest.main()


class SiteProductSelectionTests(unittest.TestCase):
    """The default run lints published site data, never the test fixtures."""

    def test_site_data_files_are_selected(self) -> None:
        self.assertTrue(pcl.is_site_product("code/sites/products/data/kiln.product"))

    def test_fixtures_and_other_locations_are_not(self) -> None:
        for path in (
            "code/scripts/tests/fixtures/portfolio_claims/valid.product",
            "code/sites/products/kiln.product",
            "code/sites/products/data/pages/factory.page",
            "code/sites/products/data/nested/kiln.product",
            "kiln.product",
        ):
            with self.subTest(path=path):
                self.assertFalse(pcl.is_site_product(path))
