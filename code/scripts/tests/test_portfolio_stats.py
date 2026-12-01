"""Tests for `portfolio_stats.py`.

The counting functions are pure (they take a list of paths), so most tests feed
them literal path lists.  The integration tests build a real throwaway git
repository with commits at fixed dates, because the properties that matter --
"the same commit always gives the same bytes", "a sparse checkout does not
change the numbers", "a hand edit is detected" -- are properties of the whole
pipeline, not of one function.
"""

from __future__ import annotations

import datetime as dt
import json
import os
import subprocess
import sys
import tempfile
import unittest
from io import StringIO
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import portfolio_stats as ps

PATHS = [
    "code/packages/python/alpha/BUILD",
    "code/packages/python/alpha/src/a.py",
    "code/packages/python/beta/BUILD",
    "code/packages/python/beta/required_capabilities.json",
    "code/packages/python/stray.txt",  # a file in a lane dir is not a package
    "code/packages/rust/gamma/Cargo.toml",
    "code/programs/go/prog/BUILD",
    "code/specs/A00-one.md",
    "code/specs/B00-two.md",
    "code/specs/data/not-a-spec.md",
    "code/specs/notes.txt",
    "code/grammars/json/json.grammar",
    "code/grammars/json/json.tokens",
    "code/grammars/kiln/kiln.grammar",
    "code/grammars/README.md",
    "lessons.d/_meta.md",
    "lessons.d/one.md",
    "lessons.d/two.md",
    "lessons.d/sub/three.md",
]


class CountPathsTests(unittest.TestCase):
    def test_counts(self):
        c = ps.count_paths(PATHS)
        self.assertEqual(c["packages"], 3)
        self.assertEqual(c["programs"], 1)
        self.assertEqual(c["buildFiles"], 3)
        self.assertEqual(c["specs"], 2)
        self.assertEqual(c["grammarFamilies"], 2)
        self.assertEqual(c["grammarFiles"], 2)
        self.assertEqual(c["tokenFiles"], 1)
        self.assertEqual(c["lessonShards"], 2)
        self.assertEqual(c["requiredCapabilitiesFiles"], 1)
        self.assertEqual(c["languageLanes"], 2)

    def test_lanes_and_per_lane(self):
        self.assertEqual(ps.language_lanes(PATHS), ["python", "rust"])
        self.assertEqual(ps.packages_per_lane(PATHS), {"python": 2, "rust": 1})

    def test_empty(self):
        self.assertEqual(ps.count_paths([])["packages"], 0)


class LaneClassificationTests(unittest.TestCase):
    def test_split(self):
        out = ps.classify_lanes(
            ["code/packages/python/a/x", "code/packages/twig/b/x", "code/packages/wasm/c/x"]
        )
        self.assertEqual(out["hostLanguageLanes"], {"count": 1, "lanes": ["python"]})
        self.assertEqual(out["projectLanguageDirs"], ["twig", "wasm"])

    def test_unclassified_directory_fails_closed(self):
        with self.assertRaises(ps.StatsError) as cm:
            ps.classify_lanes(["code/packages/brandnew/a/x"])
        self.assertIn("brandnew", str(cm.exception))

    def test_lists_are_disjoint_and_sized(self):
        self.assertFalse(set(ps.HOST_LANGUAGES) & set(ps.PROJECT_LANGUAGE_DIRS))
        self.assertEqual(len(ps.HOST_LANGUAGES), 18)

    def test_real_repository_has_no_unclassified_directory(self):
        try:
            out = subprocess.run(
                ["git", "-C", str(ps.REPO_ROOT), "ls-files", "-z", "code/packages"],
                capture_output=True, check=True,
            ).stdout
        except (OSError, subprocess.CalledProcessError):
            self.skipTest("not a git checkout")
        paths = [p.decode() for p in out.split(b"\0") if p]
        ps.classify_lanes(paths)  # raises StatsError on drift


class RustLadderTests(unittest.TestCase):
    def test_registry_deps_classification(self):
        m = {
            "dependencies": {
                "local": {"path": "../local", "version": "0.1"},
                "serde": "1",
                "ws": {"workspace": True},
                "wslocal": {"workspace": True},
                "gitdep": {"git": "https://example.com/x"},
            },
            "dev-dependencies": {"proptest": {"version": "1"}},
            "target": {"cfg(unix)": {"dependencies": {"libc": "0.2"}}, "bad": 3},
        }
        ws = {"wslocal": {"path": "../x"}}
        out = ps.registry_deps(m, ws)
        self.assertEqual(out["normal"], ["gitdep", "libc", "serde", "ws"])
        self.assertEqual(out["dev"], ["proptest"])

    def test_ladder(self):
        blobs = {
            "code/packages/rust/Cargo.toml": b'[workspace.dependencies]\nw = {path = "x"}\n',
            "code/packages/rust/pure/Cargo.toml": b'[dependencies]\nw = {workspace = true}\n',
            "code/packages/rust/devonly/Cargo.toml": b'[dev-dependencies]\nrand = "1"\n',
            "code/programs/rust/ext/Cargo.toml": b'[dependencies]\nserde = "1"\n',
            "code/packages/rust/broken/Cargo.toml": b"[[[",
            "code/packages/rust/binary/Cargo.toml": b"\xff\xfe",
        }
        paths = [p for p in blobs if p != "code/packages/rust/Cargo.toml"]
        out = ps.rust_ladder(paths, blobs.get)
        self.assertEqual(out["crates"], 5)
        self.assertEqual(out["unparsableManifests"], 2)
        self.assertEqual(out["withoutRegistryRuntimeDeps"], 2)
        self.assertEqual(out["withoutRegistryDepsAnyKind"], 1)
        self.assertEqual(out["withRegistryRuntimeDeps"], 1)

    def test_bad_workspace_manifest_is_ignored(self):
        blobs = {"code/packages/rust/Cargo.toml": b"[[[",
                 "code/packages/rust/a/Cargo.toml": b""}
        out = ps.rust_ladder(["code/packages/rust/a/Cargo.toml"], blobs.get)
        self.assertEqual(out["withoutRegistryRuntimeDeps"], 1)


class SeriesHelpersTests(unittest.TestCase):
    def test_month_ends(self):
        self.assertEqual(
            ps.month_ends((2026, 11), (2027, 1)),
            [("2026-11", "2026-12-01T00:00:00+0000"),
             ("2026-12", "2027-01-01T00:00:00+0000")],
        )
        self.assertEqual(ps.month_ends((2026, 3), (2026, 3)), [])

    def test_percentile(self):
        vals = list(range(1, 11))
        self.assertEqual(ps.percentile(vals, 50), 5)
        self.assertEqual(ps.percentile(vals, 90), 9)
        self.assertEqual(ps.percentile([7], 90), 7)


def git(repo: Path, *args: str, date: str | None = None) -> None:
    env = {
        **os.environ,
        "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.com",
        "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.com",
        "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull,
    }
    if date:
        env["GIT_AUTHOR_DATE"] = env["GIT_COMMITTER_DATE"] = date
    subprocess.run(["git", "-C", str(repo), *args], check=True, capture_output=True, env=env)


def commit(repo: Path, files: dict[str, str], date: str) -> None:
    for name, body in files.items():
        p = repo / name
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(body, encoding="utf-8")
    git(repo, "add", "-A")
    git(repo, "commit", "-q", "-m", "c", date=date)


class RepoTestCase(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.repo = Path(self._tmp.name)
        git(self.repo, "init", "-q", "-b", "main")
        commit(self.repo, {
            "code/packages/python/alpha/BUILD": "x",
            "code/specs/A.md": "a",
            "code/packages/rust/pure/Cargo.toml": "[package]\nname='pure'\n",
        }, "2026-03-20T12:00:00+0000")
        commit(self.repo, {
            "code/packages/python/beta/BUILD": "x",
            "lessons.d/_meta.md": "m",
            "lessons.d/one.md": "l",
            "code/sites/data/.keep": "",
        }, "2026-04-10T12:00:00+0000")
        commit(self.repo, {"code/specs/B.md": "b"}, "2026-05-02T08:00:00+0000")


class ComputeTests(RepoTestCase):
    def test_compute_values(self):
        doc = ps.compute(self.repo, "HEAD")
        self.assertEqual(doc["commitsOnMain"], 3)
        self.assertEqual(doc["commitDate"], "2026-05-02")
        self.assertEqual(doc["counts"]["packages"], 3)
        self.assertEqual(doc["counts"]["specs"], 2)
        self.assertEqual([r["month"] for r in doc["growth"]], ["2026-03", "2026-04"])
        self.assertEqual(doc["growth"][0]["specs"], 1)
        self.assertIsNone(doc["growth"][0]["lessonShards"])
        self.assertEqual(doc["growth"][1]["lessonShards"], 1)
        self.assertEqual(doc["rustDependencyLadder"]["crates"], 1)

    def test_deterministic(self):
        a = ps.render(ps.compute(self.repo, "HEAD"))
        b = ps.render(ps.compute(self.repo, "HEAD"))
        self.assertEqual(a, b)
        self.assertTrue(a.endswith("}\n"))

    def test_sparse_checkout_does_not_change_numbers(self):
        before = ps.render(ps.compute(self.repo, "HEAD"))
        git(self.repo, "sparse-checkout", "set", "--no-cone", "/*", "!/code/packages/")
        after = ps.render(ps.compute(self.repo, "HEAD"))
        self.assertEqual(before, after)

    def test_months_before_first_commit_skipped(self):
        with mock.patch.object(ps, "SERIES_START", (2026, 1)):
            doc = ps.compute(self.repo, "HEAD")
        self.assertEqual([r["month"] for r in doc["growth"]], ["2026-03", "2026-04"])

    def test_bad_revisions(self):
        for bad in ("--output=x", "", "no space", "nonexistent-branch"):
            with self.assertRaises(ps.StatsError):
                ps.compute(self.repo, bad)

    def test_batch_reader_missing_blob(self):
        sha = ps.resolve(ps.make_git(self.repo), "HEAD")
        read = ps.batch_blob_reader(self.repo, sha, ["code/specs/A.md", "nope"])
        self.assertEqual(read("code/specs/A.md"), b"a")
        self.assertIsNone(read("nope"))

    def test_batch_reader_git_failure(self):
        with self.assertRaises(ps.StatsError):
            ps.batch_blob_reader(self.repo / "missing", "x", ["a"])

    def test_resolve_rejects_non_sha(self):
        with mock.patch.object(ps, "_SHA_RE") as rx:
            rx.match.return_value = None
            with self.assertRaises(ps.StatsError):
                ps.resolve(ps.make_git(self.repo), "HEAD")


class CheckAndMainTests(RepoTestCase):
    def write_stats(self) -> Path:
        out = self.repo / ps.STATS_REL
        self.assertEqual(ps.main(["--out", ps.STATS_REL], repo=self.repo), 0)
        return out

    def test_check_passes_then_detects_edit(self):
        out = self.write_stats()
        with mock.patch("sys.stdout", new=StringIO()):
            self.assertEqual(ps.main(["--check"], repo=self.repo), 0)
        # new commits after the recorded one must not break the check
        commit(self.repo, {"code/specs/C.md": "c"}, "2026-05-03T08:00:00+0000")
        with mock.patch("sys.stdout", new=StringIO()):
            self.assertEqual(ps.main(["--check"], repo=self.repo), 0)
        out.write_text(out.read_text().replace('"specs": 2', '"specs": 99'), encoding="utf-8")
        with mock.patch("sys.stderr", new=StringIO()) as err:
            self.assertEqual(ps.main(["--check"], repo=self.repo), 1)
        self.assertIn("differs", err.getvalue())

    def test_check_problems(self):
        self.assertIn("cannot read", ps.check_file(self.repo, self.repo / "missing.json"))
        bad = self.repo / "bad.json"
        bad.write_text('{"commit": "zzz"}', encoding="utf-8")
        self.assertIn("no valid", ps.check_file(self.repo, bad))
        bad.write_text('{"commit": "%s"}' % ("0" * 40), encoding="utf-8")
        self.assertIn("cannot recompute", ps.check_file(self.repo, bad))

    def test_stdout_mode_and_out_escape(self):
        with mock.patch("sys.stdout", new=StringIO()) as out:
            self.assertEqual(ps.main([], repo=self.repo), 0)
        self.assertEqual(json.loads(out.getvalue())["commitsOnMain"], 3)
        with mock.patch("sys.stderr", new=StringIO()) as err:
            self.assertEqual(ps.main(["--out", "../escape.json"], repo=self.repo), 1)
        self.assertIn("inside the repository", err.getvalue())

    def test_bad_rev_exit_code(self):
        with mock.patch("sys.stderr", new=StringIO()):
            self.assertEqual(ps.main(["--rev=--bad"], repo=self.repo), 1)

    def test_seed_ci(self):
        (self.repo / "code/sites/data").mkdir(parents=True, exist_ok=True)
        self.assertEqual(ps.main(["--seed-ci"], repo=self.repo), 0)
        doc = json.loads((self.repo / ps.CI_REL).read_text())
        self.assertEqual(len(doc["series"]), 7)
        self.assertEqual(doc["series"][0], {
            "date": "2026-05-15", "p50Minutes": 5, "p90Minutes": 7, "n": 54,
            "source": "seed-2026-11-30",
        })


def run_obj(created: str, updated: str, attempt: int = 1, conclusion: str = "success") -> dict:
    return {"created_at": created, "updated_at": updated,
            "run_attempt": attempt, "conclusion": conclusion}


class CiSeriesTests(unittest.TestCase):
    def test_ci_row_filters_and_percentiles(self):
        runs = [run_obj("2026-12-01T00:00:00Z", f"2026-12-01T00:{m:02d}:00Z") for m in range(1, 11)]
        runs.append(run_obj("2026-12-01T00:00:00Z", "2026-12-01T05:00:00Z", attempt=2))
        runs.append(run_obj("2026-12-01T00:00:00Z", "2026-12-01T05:00:00Z", conclusion="failure"))
        row = ps.ci_row("2026-12-01", runs)
        self.assertEqual((row["p50Minutes"], row["p90Minutes"], row["n"]), (5, 9, 10))

    def test_ci_row_empty(self):
        with self.assertRaises(ps.StatsError):
            ps.ci_row("2026-12-01", [])

    def test_fetch_paginates_and_caps(self):
        calls = []

        def fake_gh(args):
            calls.append(args)
            return json.dumps({"workflow_runs": [run_obj("2026-12-01T00:00:00Z", "2026-12-01T00:10:00Z")] * 100}).encode()

        runs = ps.fetch_runs("2026-12-01", fake_gh)
        self.assertEqual(len(calls), 5)
        self.assertEqual(len(runs), 500)
        self.assertIn("created=2026-11-24..2026-12-01", calls[0])

    def test_fetch_stops_on_short_page(self):
        gh = lambda args: json.dumps({"workflow_runs": []}).encode()
        self.assertEqual(ps.fetch_runs("2026-12-01", gh), [])

    def test_refresh_replaces_same_date_and_sorts(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "ci.json"
            gh = lambda args: json.dumps({"workflow_runs": [
                run_obj("2026-12-01T00:00:00Z", "2026-12-01T00:30:00Z")]}).encode()
            doc = ps.refresh_ci(path, "2026-11-25", gh)  # no file yet: seeds
            self.assertEqual(len(doc["series"]), 7)
            self.assertEqual(doc["series"][-1]["source"], "gh-api")
            path.write_text(ps.render(doc), encoding="utf-8")
            doc = ps.refresh_ci(path, "2026-12-15", gh)
            self.assertEqual([r["date"] for r in doc["series"]][-2:], ["2026-11-25", "2026-12-15"])

    def test_main_refresh_ci(self):
        with tempfile.TemporaryDirectory() as d:
            repo = Path(d)
            (repo / "code/sites/data").mkdir(parents=True)
            gh = lambda args: json.dumps({"workflow_runs": [
                run_obj("2026-12-01T00:00:00Z", "2026-12-01T00:30:00Z")]}).encode()
            self.assertEqual(ps.main(["--refresh-ci", "--date", "2026-12-01"], repo=repo, gh=gh), 0)
            doc = json.loads((repo / ps.CI_REL).read_text())
            self.assertEqual(doc["series"][-1]["date"], "2026-12-01")
            self.assertEqual(ps.main(["--refresh-ci"], repo=repo, gh=gh), 0)

    def test_main_refresh_failure(self):
        with tempfile.TemporaryDirectory() as d:
            repo = Path(d)
            (repo / "code/sites/data").mkdir(parents=True)
            gh = lambda args: json.dumps({"workflow_runs": []}).encode()
            with mock.patch("sys.stderr", new=StringIO()):
                self.assertEqual(ps.main(["--refresh-ci", "--date", "2026-12-01"], repo=repo, gh=gh), 1)


class CommittedFilesTests(unittest.TestCase):
    """The committed JSON must be well-formed and consistent with itself."""

    def test_committed_ci_series_is_the_seed_or_extension(self):
        path = ps.REPO_ROOT / ps.CI_REL
        if not path.exists():
            self.skipTest("sparse checkout without code/sites/data")
        doc = json.loads(path.read_text(encoding="utf-8"))
        seeded = [r for r in doc["series"] if r["source"] == "seed-2026-11-30"]
        self.assertEqual([(r["date"], r["p50Minutes"], r["p90Minutes"], r["n"]) for r in seeded],
                         [(d, a, b, n) for d, a, b, n in ps.CI_SEED])
        self.assertTrue(all(r["p50Minutes"] <= r["p90Minutes"] for r in doc["series"]))
        self.assertEqual(sorted(r["date"] for r in doc["series"]), [r["date"] for r in doc["series"]])

    def test_committed_stats_shape(self):
        path = ps.REPO_ROOT / ps.STATS_REL
        if not path.exists():
            self.skipTest("sparse checkout without code/sites/data")
        doc = json.loads(path.read_text(encoding="utf-8"))
        self.assertRegex(doc["commit"], r"^[0-9a-f]{40}$")
        dt.date.fromisoformat(doc["commitDate"])
        self.assertGreater(doc["counts"]["packages"], 0)


if __name__ == "__main__":
    unittest.main()
