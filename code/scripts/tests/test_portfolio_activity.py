"""Tests for code/scripts/portfolio_activity.py, run against a fixture repository.

The fixture is a real git repository built in a temporary directory with fixed
commit dates, so every assertion is about the same bytes on every machine:

    day 0   initial tree: specs, a backlog table, a product file, old lesson
    day 10  (outside the 14-day window) an old change
    day 30  KILN04 work touching the Kiln product path        (#101)
    day 31  a lesson plus its fix in one commit               (#102)
    day 32  a docs-only lesson                                (#103)
    day 33  a commit that cites the day-31 lesson by file     (#104)
    day 33  a dependabot commit                               (#105)
    day 34  a title that leaks a home path                    (#106)
    day 34  a commit naming an unknown KILN99 and an SHA-256   (#107)
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import portfolio_activity as pa

DAY = 86400
BASE = 1_700_000_000  # 2023-11-14, an arbitrary fixed epoch


def run(repo: Path, *args: str, when: int | None = None, email: str = "dev@example.com") -> str:
    env = {
        **os.environ,
        "GIT_AUTHOR_NAME": "A Person", "GIT_AUTHOR_EMAIL": email,
        "GIT_COMMITTER_NAME": "A Person", "GIT_COMMITTER_EMAIL": email,
        "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull,
    }
    if when is not None:
        env["GIT_AUTHOR_DATE"] = env["GIT_COMMITTER_DATE"] = f"{when} +0000"
    done = subprocess.run(["git", "-C", str(repo), *args], check=True, capture_output=True, text=True, env=env)
    return done.stdout


def write(repo: Path, rel: str, text: str) -> None:
    path = repo / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def commit(repo: Path, day: int, subject: str, files: dict[str, str], body: str = "", email: str = "dev@example.com") -> None:
    for rel, text in files.items():
        write(repo, rel, text)
    run(repo, "add", "-A")
    message = subject + (f"\n\n{body}" if body else "")
    run(repo, "commit", "-q", "-m", message, when=BASE + day * DAY, email=email)


BACKLOG = """# Backlog

| ID | Priority / status | Work |
|---|---|---|
| `N1` | P0 · Done | Finish the planner. |
| S0 | P0 · In progress | Adaptive sharding for [big](x.md) PRs. |
| T9 | P1 · Planned | Something later. |
"""

PRODUCT = {
    "slug": "kiln", "name": "Kiln", "line": "Developer Infrastructure",
    "paths": ["code/programs/go/kiln", "code/specs/KILN00-kiln-build-system.md"],
    "evidence": [{"badge": "Tested", "path": "code/specs/fixtures/kiln/key-vectors-v1.json", "note": "x"}],
}
OTHER_PRODUCT = {
    "slug": "lattice", "name": "Lattice", "line": "Languages & Compilers",
    "paths": ["code/packages/rust/lattice"], "evidence": [],
}
LESSON = "---\ncategory: CI & GitHub Actions\n---\n\n# A bare '! grep' never fails a set -e bash step\n\nbody\n"
DOC_LESSON = "---\ncategory: Repo policy / workflow reminders\n---\n\n# Write the claim as the title of the lesson file\n"
BARE_LESSON = "# A lesson with no frontmatter at all\n"


def build_fixture(repo: Path) -> None:
    run(repo, "init", "-q", "-b", "main")
    commit(repo, 0, "initial tree", {
        "code/specs/KILN00-kiln-build-system.md": "# KILN00\n",
        "code/specs/KILN04-traced-read-sets.md": "# KILN04\n",
        "code/specs/PF00-portfolio-refresh.md": "# PF00\n",
        "code/specs/12-build-system.md": "# numeric spec\n",
        "code/specs/KILN-BACKLOG.md": BACKLOG,
        "code/specs/VER-BACKLOG.d/one.md": "| ID | Status |\n|---|---|\n| VP1 | open PR |\n| N1 | In progress |\n",
        "code/sites/products/data/kiln.product": json.dumps(PRODUCT),
        "code/sites/products/data/lattice.product": json.dumps(OTHER_PRODUCT),
        "code/sites/products/data/sub/ignored.product": "{}",
        "lessons.d/_meta.md": "# meta\n",
        "lessons.d/old-lesson.md": LESSON,
        "README.md": "hello\n",
    })
    commit(repo, 10, "chore: an old change (#100)", {"README.md": "older\n"})
    commit(repo, 30, "feat(kiln): trace reads (KILN04, S0) (#101)", {"code/programs/go/kiln/main.go": "package main\n"},
           body="Implements the planner row N1 and PF-046 plus KILN99.")
    commit(repo, 31, "fix(ci): a bare grep gate (#102)", {
        "lessons.d/a-bare-grep.md": LESSON,
        ".github/workflows/ci.yml": "name: ci\n",
        "code/scripts/tests/test_gate.py": "pass\n",
        "code/programs/go/kiln/gate.go": "package main\n",
        "CHANGELOG.d/x.md": "### x\n",
    })
    commit(repo, 32, "docs(lessons): a doc lesson (#103)", {
        "lessons.d/a-doc-lesson.md": DOC_LESSON,
        "lessons.d/a-bare-lesson.md": BARE_LESSON,
        "code/specs/KILN04-notes.md": "notes\n",
    })
    commit(repo, 33, "ci: apply lessons.d/a-bare-grep.md to the deploy step (#104)", {"code/programs/go/kiln/more.go": "package main\n"})
    commit(repo, 33, "Bump left-pad from 1 to 2 (#105)", {"package-lock.json": "{}\n"}, email="49699333+dependabot[bot]@users.noreply.github.com")
    commit(repo, 34, "fix: read /Users/someone/secret (#106)", {"code/packages/rust/lattice/lib.rs": "//\n"})
    commit(repo, 34, "docs: SHA-256 and KILN99 notes (#107)", {"docs/x.md": "x\n"})


class FixtureCase(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.tmp = tempfile.TemporaryDirectory()
        cls.repo = Path(cls.tmp.name)
        build_fixture(cls.repo)
        cls.feed = pa.build(cls.repo, "HEAD", 14, [])

    @classmethod
    def tearDownClass(cls) -> None:
        cls.tmp.cleanup()

    def item(self, pr: int) -> dict:
        return next(i for i in self.feed["items"] if i["pr"] == pr)


class WindowAndIds(FixtureCase):
    def test_window_is_measured_from_the_as_of_commit_not_a_clock(self) -> None:
        prs = [i["pr"] for i in self.feed["items"]]
        self.assertEqual(prs, [107, 106, 104, 103, 102, 101])  # newest first; #100 is outside; #105 is a bot
        self.assertEqual(self.feed["asOfDate"], pa.day(BASE + 34 * DAY))
        self.assertEqual(self.feed["windowDays"], 14)

    def test_deterministic_for_a_fixed_commit(self) -> None:
        sha = self.feed["asOf"]
        again = pa.render_json(pa.build(self.repo, sha, 14, []))
        self.assertEqual(again, pa.render_json(self.feed))

    def test_resolves_only_ids_that_exist(self) -> None:
        ids = {i["id"]: i["path"] for i in self.item(101)["ids"]}
        self.assertEqual(ids["KILN04"], "code/specs/KILN04-notes.md")  # two specs share KILN04: first by name
        self.assertEqual(ids["S0"], "code/specs/KILN-BACKLOG.md")
        self.assertEqual(ids["PF-046"], None)  # known family PF, no such number: plain text
        self.assertEqual(ids["KILN99"], None)
        self.assertNotIn("N1", ids)  # N1 is in two backlogs (ambiguous) and a one-letter prefix is too common to keep
        self.assertEqual(self.item(107)["ids"], [{"id": "KILN99", "path": None}])  # SHA-256 is dropped

    def test_id_spelling_with_or_without_a_hyphen_is_the_same_id(self) -> None:
        index = pa.build_index(self.repo, "HEAD")
        self.assertEqual(pa.extract_ids("see PF00 and PF-00", index)[0]["path"], "code/specs/PF00-portfolio-refresh.md")
        self.assertEqual(len(pa.extract_ids("see PF00 and PF-00", index)), 1)

    def test_a_token_inside_a_longer_name_is_not_an_id(self) -> None:
        index = pa.build_index(self.repo, "HEAD")
        ids = lambda text: [i["id"] for i in pa.extract_ids(text, index)]
        self.assertEqual(ids("PAR-W15-A parity and N1-planned and ab-KILN04"), [])
        self.assertEqual(ids("see (KILN04-notes) only"), [])
        self.assertEqual(ids("DAW01-DAW06 range"), [])  # neither exists in this fixture, and neither is a known family
        self.assertEqual(ids("PF-00 then KILN04, KILN99."), ["PF-00", "KILN04", "KILN99"])
        self.assertEqual(ids("range KILN04-KILN99 here"), ["KILN04", "KILN99"])

    def test_backlog_rows_and_in_progress(self) -> None:
        rows = {(r["file"], r["id"]) for r in self.feed["inProgress"]}
        self.assertEqual(rows, {
            ("code/specs/KILN-BACKLOG.md", "S0"), ("code/specs/VER-BACKLOG.d/one.md", "N1"),
            ("code/specs/VER-BACKLOG.d/one.md", "VP1"),
        })
        s0 = next(r for r in self.feed["inProgress"] if r["id"] == "S0")
        self.assertEqual(s0["text"], "Adaptive sharding for big PRs.")
        self.assertIn("In progress", s0["status"])
        self.assertEqual(pa.parse_backlog("not a table\n| only |\n| --- | --- |", "x"), [])
        long_row = pa.parse_backlog(f"| Z1 | P0 · In progress {'x' * 500} | {'y' * 500} |", "f.md")[0]
        self.assertEqual((len(long_row["status"]), len(long_row["text"])), (pa.MAX_STATUS_TEXT, pa.MAX_STATUS_TEXT))

    def test_numeric_only_spec_names_are_not_ids(self) -> None:
        self.assertNotIn("12", pa.build_index(self.repo, "HEAD").specs)


class Products(FixtureCase):
    def test_maps_by_touched_path_and_by_spec_letters(self) -> None:
        self.assertEqual(self.item(101)["products"], ["kiln"])
        self.assertEqual(self.item(101)["line"], "Developer Infrastructure")
        self.assertIsNone(self.item(103)["line"])
        self.assertEqual(self.item(104)["products"], ["kiln"])  # touched code/programs/go/kiln
        self.assertEqual(self.item(103)["products"], [])  # touches only a spec the product does not list
        self.assertEqual(self.item(107)["products"], ["kiln"])  # names KILN99: family letters match
        self.assertEqual(self.item(106)["products"], ["lattice"])

    def test_unmapped_commit_has_no_line(self) -> None:
        index = pa.build_index(self.repo, "HEAD")
        commit_ = pa.Commit("a" * 40, BASE, False, "docs: nothing (#1)", "", ["docs/x.md"])
        self.assertEqual(pa.match_products(commit_, pa.extract_ids(commit_.text, index), pa.load_products(self.repo, "HEAD")), [])

    def test_products_ignore_nested_data_files(self) -> None:
        self.assertEqual([p["slug"] for p in pa.load_products(self.repo, "HEAD")], ["kiln", "lattice"])
        kiln = pa.load_products(self.repo, "HEAD")[0]
        self.assertEqual(kiln["letters"], ["KILN"])


class Privacy(FixtureCase):
    def test_a_title_with_a_home_path_is_withheld(self) -> None:
        self.assertEqual(self.item(106)["title"], pa.PLACEHOLDER)
        self.assertEqual(self.item(106)["ids"], [])
        self.assertEqual(self.feed["summary"]["withheldTitles"], 1)

    def test_no_author_names_or_emails_anywhere_in_the_output(self) -> None:
        text = pa.render_json(self.feed)
        for needle in ("A Person", "dev@example.com", "dependabot[bot]", "@users.noreply"):
            self.assertNotIn(needle, text)

    def test_bots_are_grouped_not_listed(self) -> None:
        self.assertEqual(self.feed["bots"], {"label": "dependabot", "count": 1, "prs": [105]})
        self.assertNotIn(105, [i["pr"] for i in self.feed["items"]])
        self.assertEqual(self.feed["summary"]["botPullRequests"], 1)

    def test_wordlist_withholds_and_unreadable_wordlist_fails_closed(self) -> None:
        feed = pa.build(self.repo, "HEAD", 14, ["trace reads"])
        self.assertEqual(next(i for i in feed["items"] if i["pr"] == 101)["title"], pa.PLACEHOLDER)
        with tempfile.TemporaryDirectory() as tmp:
            words = Path(tmp) / "words.txt"
            words.write_text("# comment\nSecret Thing\n\n", encoding="utf-8")
            self.assertEqual(pa.load_wordlist({pa.WORDLIST_ENV: str(words)}), ["secret thing"])
        self.assertEqual(pa.load_wordlist({}), [])
        with self.assertRaises(pa.ActivityError):
            pa.load_wordlist({pa.WORDLIST_ENV: "/nonexistent/words.txt"})

    def test_is_clean(self) -> None:
        self.assertTrue(pa.is_clean("fine text", ["zzz"]))
        for bad in ("/Users/a/b", "C:\\Users\\a", "~/x", "me@host.org"):
            self.assertFalse(pa.is_clean(bad, []))


class Lessons(FixtureCase):
    def lesson(self, file: str) -> dict:
        return next(i for i in self.feed["lessons"]["items"] if i["file"] == file)

    def test_only_lessons_added_in_the_window_newest_first(self) -> None:
        files = [i["file"] for i in self.feed["lessons"]["items"]]
        self.assertEqual(files, ["a-bare-lesson", "a-doc-lesson", "a-bare-grep"])  # same-commit ties by file name
        self.assertNotIn("old-lesson", files)

    def test_title_category_date_and_pr_come_from_the_add_commit_and_file(self) -> None:
        item = self.lesson("a-bare-grep")
        self.assertEqual(item["title"], "A bare '! grep' never fails a set -e bash step")
        self.assertEqual(item["category"], "CI & GitHub Actions")
        self.assertEqual(item["pr"], 102)
        self.assertEqual(item["date"], pa.day(BASE + 31 * DAY))
        self.assertEqual(self.lesson("a-bare-lesson")["category"], "Uncategorised")

    def test_fixed_in_the_same_change_summarises_the_other_files(self) -> None:
        change = self.lesson("a-bare-grep")["change"]
        self.assertEqual(change["kinds"], ["CI workflow", "tests", "code"])
        self.assertEqual(change["files"], 3)  # CHANGELOG.d and lessons.d are ignored
        self.assertEqual(change["text"], "+ CI workflow, + tests, + code, 3 files")
        self.assertTrue(change["withChange"])

    def test_docs_only_lesson_is_not_counted_as_a_fix(self) -> None:
        change = self.lesson("a-doc-lesson")["change"]
        self.assertFalse(change["withChange"])
        self.assertEqual(change["kinds"], ["spec"])
        self.assertEqual(change["text"], "+ spec, 1 file")

    def test_applied_later_lists_only_real_citations(self) -> None:
        self.assertEqual(self.lesson("a-bare-grep")["appliedLater"], [104])
        self.assertEqual(self.lesson("a-doc-lesson")["appliedLater"], [])

    def test_a_citation_by_exact_title_counts_too(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            commit(repo, 0, "init (#1)", {"README.md": "x\n"})
            commit(repo, 1, "docs: add lesson (#2)", {"lessons.d/a.md": LESSON})
            commit(repo, 2, "fix: A bare '! grep' never fails a set -e bash step (#3)", {"x.txt": "x\n"})
            feed = pa.build(repo, "HEAD", 14, [])
            self.assertEqual(feed["lessons"]["items"][0]["appliedLater"], [3])
            self.assertEqual(feed["lessons"]["laterCitations"], 1)

    def test_headline_numbers(self) -> None:
        lessons = self.feed["lessons"]
        self.assertEqual(lessons["added"], 3)
        self.assertEqual(lessons["withChange"], 1)
        self.assertEqual(lessons["sharePercent"], 33)
        self.assertEqual(lessons["laterCitations"], 1)

    def test_empty_window_has_zero_share(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            commit(repo, 0, "init (#1)", {"README.md": "x\n"})
            feed = pa.build(repo, "HEAD", 14, [])
            self.assertEqual((feed["lessons"]["added"], feed["lessons"]["sharePercent"]), (0, 0))
            self.assertEqual(feed["items"][0]["pr"], 1)

    def test_a_lesson_added_and_removed_in_the_window_is_skipped(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            commit(repo, 0, "init (#1)", {"lessons.d/gone.md": LESSON})
            run(repo, "rm", "-q", "lessons.d/gone.md")
            run(repo, "commit", "-q", "-m", "remove (#2)", when=BASE + 2 * DAY)
            self.assertEqual(pa.build(repo, "HEAD", 14, [])["lessons"]["items"], [])

    def test_classify(self) -> None:
        cases = {
            "lessons.d/x.md": None, "CHANGELOG.d/a.md": None, "pkg/CHANGELOG.md": None,
            ".github/workflows/ci.yml": "CI workflow", "code/x/BUILD": "BUILD file", "x/BUILD_windows": "BUILD file",
            "a/tests/b.py": "tests", "a/b_test.go": "tests", "a/b.test.ts": "tests",
            "code/scripts/x.py": "script", "run.sh": "script", "code/specs/X.md": "spec",
            "docs/a.md": "docs", "a/b.rs": "code", "a/b.json": "config", "a/b.bin": "other",
        }
        for path, want in cases.items():
            self.assertEqual(pa.classify(path), want, path)
        self.assertEqual(pa.summarise_change([]), {"files": 0, "kinds": [], "text": "", "withChange": False})


class Cli(FixtureCase):
    def test_writes_then_checks_in_sync_and_detects_a_stale_file(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "feed.json"
            args = ["--repo", str(self.repo), "--as-of", "HEAD", "--out", str(out)]
            self.assertEqual(pa.main(args), 0)
            self.assertEqual(json.loads(out.read_text(encoding="utf-8"))["schemaVersion"], 1)
            self.assertEqual(pa.main([*args, "--check"]), 0)
            out.write_text("{}\n", encoding="utf-8")
            self.assertEqual(pa.main([*args, "--check"]), 1)
            out.unlink()
            self.assertEqual(pa.main([*args, "--check"]), 1)

    def test_default_output_path_is_under_the_repo(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            commit(repo, 0, "init (#1)", {"README.md": "x\n"})
            self.assertEqual(pa.main(["--repo", str(repo)]), 0)
            self.assertTrue((repo / pa.OUT_REL).exists())

    def test_errors_exit_two(self) -> None:
        self.assertEqual(pa.main(["--repo", str(self.repo), "--as-of", "no-such-commit"]), 2)
        self.assertEqual(pa.main(["--repo", str(self.repo), "--days", "0"]), 2)
        self.assertEqual(pa.main(["--repo", "/nonexistent-repo-dir"]), 2)

    def test_malformed_git_log_record_is_skipped_not_fatal(self) -> None:
        original = pa.git
        try:
            pa.git = lambda *_a: "\x00only-one-field\x00\n"  # type: ignore[assignment]
            self.assertEqual(pa.read_commits(self.repo, "HEAD", 0), [])
        finally:
            pa.git = original  # type: ignore[assignment]

    def test_commit_message_with_separator_bytes_does_not_break_the_feed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            run(repo, "init", "-q", "-b", "main")
            commit(repo, 0, "init (#1)", {"README.md": "x\n"})
            commit(repo, 1, "hostile body (#2)", {"a.txt": "a\n"}, body="has \x01 and \x1e and \x1f inside")
            commit(repo, 2, "after (#3)", {"b.txt": "b\n"})
            commits = pa.read_commits(repo, "HEAD", 0)
            self.assertEqual([c.pr for c in commits], [3, 2, 1])
            self.assertIn("\x1f", commits[1].body)
            self.assertEqual(commits[1].files, ["a.txt"])

    def test_rev_cannot_be_an_option_and_days_are_bounded(self) -> None:
        self.assertEqual(pa.main(["--repo", str(self.repo), "--as-of=--output=/tmp/x"]), 2)
        self.assertEqual(pa.main(["--repo", str(self.repo), "--days=99999999"]), 2)
        self.assertEqual(pa.main(["--repo", str(self.repo), "--days=-5"]), 2)


class ScrubTests(unittest.TestCase):
    """Invisible control and format characters never reach the published feed.

    Regression: a squash subject on main began with U+FEFF (a byte-order mark),
    and the products renderer, which rejects \\p{Cf}, failed the deploy build.
    """

    def test_scrub_drops_format_and_control_characters(self) -> None:
        dirty = "\ufeffchore(ts):\u200b migrate\u202e x\u0007"
        self.assertEqual(pa.scrub(dirty), "chore(ts): migrate x")

    def test_scrub_keeps_visible_text_unchanged(self) -> None:
        text = "feat(products): café — naïve ✓ (#1)"
        self.assertEqual(pa.scrub(text), text)

    def test_commit_title_is_scrubbed(self) -> None:
        commit = pa.Commit("a" * 40, 0, False, "\ufeffchore(ts): wave 26 (#20800)", "", [])
        self.assertEqual(commit.title, "chore(ts): wave 26")
        self.assertEqual(commit.pr, 20800)


if __name__ == "__main__":
    unittest.main()
