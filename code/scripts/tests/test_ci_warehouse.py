"""Tests for code/scripts/ci_warehouse.py (spec CI-S19 section 9).

Nothing here touches the network or a git repository, and nothing is patched.
The decisions are tested against three in-memory fakes (GitHub, git, a clock).
The two adapters that would start `gh` and `git` take their process runner as
a parameter, so they are tested against a scripted one.
"""

from __future__ import annotations

import contextlib
import dataclasses
import io
import json
import sys
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import ci_warehouse as cw

NOW = datetime(2026, 12, 26, 12, 0, tzinfo=timezone.utc)
MAIN_TIP = "m" * 40


def sha(letter: str) -> str:
    return letter * 40


def commit(
    letter: str,
    message: str = "feat: work",
    *trailers: str,
    time: int = 100,
    merge: bool = False,
) -> cw.Commit:
    """A commit whose trailers are written where git would find them."""
    block = "\n".join(trailers)
    full = f"{message}\n\n{block}\n" if block else f"{message}\n"
    return cw.Commit(sha(letter), time, time, full, block, merge)


def pull(
    number: int,
    head: str = "claude/x",
    *,
    merged: bool = False,
    state: str = "open",
    base: str = "main",
    at: str = "f",
) -> cw.PullRequest:
    """``at`` is the letter of the commit the PR's head was on."""
    return cw.PullRequest(number, state, merged, base, head, sha(at))


def titled(letter: str, message: str = "feat: work", *trailers: str, **kw):
    """A commit that opts its branch in to the warehouse."""
    return commit(letter, message, f"Warehouse-Title: {letter}", *trailers, **kw)


class FakeClock:
    def now(self) -> datetime:
        return NOW


class FakeGitHub:
    def __init__(self) -> None:
        self.queued_ages: list[float] = []  # minutes
        self.queued_total: int | None = None
        self.running = 3
        self.unfinished: dict[str, int] = {}
        self.pulls: dict[int, cw.PullRequest] = {}
        self.containing: dict[str, list[int]] = {}
        self.writes: list[tuple] = []
        self.auto_merge_error: Exception | None = None
        self.opened_at: str | None = None  # None: the branch did not move
        self.git: FakeGit | None = None

    def add(self, *pulls: cw.PullRequest) -> None:
        self.pulls.update({p.number: p for p in pulls})

    def queued_runs(self):
        created = [NOW - timedelta(minutes=m) for m in self.queued_ages]
        total = len(created) if self.queued_total is None else self.queued_total
        return total, created

    def running_count(self):
        return self.running

    def unfinished_runs(self, head_sha):
        return self.unfinished.get(head_sha, 0)

    def pull(self, number):
        return self.pulls.get(number)

    def pulls_for_head(self, branch):
        return [p for p in self.pulls.values() if p.head_ref == branch]

    def pulls_with_commit(self, commit_sha):
        return [self.pulls[n] for n in self.containing.get(commit_sha, [])]

    def create_pull(self, *, head, title, body):
        self.writes.append(("create_pull", head, title, body))
        return 77, self.opened_at or self.git.tips(head)[head]

    def enable_auto_merge(self, number):
        self.writes.append(("enable_auto_merge", number))
        if self.auto_merge_error:
            raise self.auto_merge_error


class FakeGit:
    """Branches are lists of commits since main, oldest first."""

    def __init__(self) -> None:
        self.branches: dict[str, list[cw.Commit]] = {}
        self.off_main: set[str] = set()  # branches not yet brought onto main
        self.on_main: set[str] = set()  # commit ids that are ancestors of main
        self.fetches = 0
        self.remote: dict[str, str | None] = {}  # where origin differs from us
        self.remote_asked: list[str] = []

    def remote_tip(self, name):
        self.remote_asked.append(name)
        local = self.tips(name).get(name)
        return self.remote.get(name, local)

    def fetch(self):
        self.fetches += 1

    def is_valid_branch(self, name):
        return not any(bad in name for bad in (" ", "..", "~", "\n"))

    def tips(self, prefix):
        return {
            name: found[-1].sha if found else MAIN_TIP
            for name, found in self.branches.items()
            if name == prefix or name.startswith(prefix)
        }

    def commits(self, branch, exclude=None):
        found = self.branches[branch]
        ids = [c.sha for c in found]
        if exclude in ids:
            return found[ids.index(exclude) + 1 :]
        return list(found)

    def has_commit(self, commit_sha):
        everything = [c.sha for b in self.branches.values() for c in b]
        return commit_sha in everything or commit_sha in self.on_main

    def is_ancestor(self, ancestor, descendant):
        if ancestor == cw.MAIN_REF:
            tips = self.tips("")
            return descendant not in {tips[name] for name in self.off_main}
        return ancestor in self.on_main


class Harness(unittest.TestCase):
    def setUp(self) -> None:
        self.github = FakeGitHub()
        self.git = FakeGit()
        self.github.git = self.git
        self.warehouse = cw.Warehouse(self.github, self.git)

    def load(self, name: str) -> cw.Branch:
        """The verdict on one branch, listed or not."""
        survey = self.warehouse._survey(self.git.tips("claude/"))
        return self.warehouse._judge(name, self.warehouse._read(name, survey), survey)

    def run_cli(self, *argv: str) -> tuple[int, str, str]:
        out, err = io.StringIO(), io.StringIO()
        code = cw.main(
            list(argv),
            github=self.github,
            git=self.git,
            clock=FakeClock(),
            out=out,
            err=err,
        )
        return code, out.getvalue(), err.getvalue()


# ---------------------------------------------------------------------------
# The queue
# ---------------------------------------------------------------------------


class QueueTests(Harness):
    def test_zombies_are_left_out_of_depth_and_age(self) -> None:
        self.github.queued_ages = [
            5,
            cw.ZOMBIE_AFTER_MIN,
            cw.ZOMBIE_AFTER_MIN + 1,
            90000,
        ]
        state = cw.measure_queue(self.github, FakeClock())
        self.assertEqual(state, cw.QueueState(2, float(cw.ZOMBIE_AFTER_MIN)))

    def test_empty_queue_and_depth_never_negative(self) -> None:
        self.assertEqual(
            cw.measure_queue(self.github, FakeClock()), cw.QueueState(0, 0.0)
        )
        self.github.queued_total, self.github.queued_ages = 0, [99999]
        self.assertEqual(cw.measure_queue(self.github, FakeClock()).depth, 0)

    def test_threshold_edge_is_49_room_50_full(self) -> None:
        self.github.queued_ages = [1] * 49
        self.assertEqual(self.run_cli("can-release")[0], 0)
        self.github.queued_ages = [1] * 50
        code, out, _ = self.run_cli("can-release")
        self.assertEqual(code, 1)
        self.assertIn("no: queue is full: 50 queued, limit 49", out)

    def test_back_pressure_when_the_head_aged_by_the_whole_interval(self) -> None:
        self.github.queued_ages = [68]  # was 10, an hour ago: aged 58 of 60
        flags = ("--previous-oldest-min", "10", "--elapsed-min", "60")
        code, out, _ = self.run_cli("can-release", *flags)
        self.assertEqual(code, 1)
        self.assertIn("back pressure", out)

    def test_no_back_pressure_when_the_head_moved(self) -> None:
        self.github.queued_ages = [67]  # aged 57 of 60: beyond the tolerance
        flags = ("--previous-oldest-min", "10", "--elapsed-min", "60")
        self.assertEqual(self.run_cli("can-release", *flags)[0], 0)
        self.assertEqual(self.run_cli("can-release")[0], 0)  # not asked

    def test_back_pressure_flags_are_checked(self) -> None:
        for flags in (
            ["--previous-oldest-min", "1"],
            ["--elapsed-min", "60"],
            ["--previous-oldest-min", "1", "--elapsed-min", "2"],
            ["--previous-oldest-min", "-1", "--elapsed-min", "60"],
        ):
            with self.subTest(flags), contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as raised:
                    self.run_cli("can-release", *flags)
                self.assertEqual(raised.exception.code, 2)

    def test_status(self) -> None:
        self.github.queued_ages = [30, 90000]
        code, out, _ = self.run_cli("status")
        self.assertEqual(code, 0)
        for line in ("queued: 1 ", "running: 3", "oldest queued: 30 min", "not asked"):
            self.assertIn(line, out)

    def test_status_reports_only_open_prs_with_unfinished_runs_in_flight(self) -> None:
        busy, idle, closed = pull(1), pull(2), pull(3, state="closed")
        idle = cw.PullRequest(2, "open", False, "main", "claude/y", sha("e"))
        self.github.add(busy, idle, closed)
        self.github.unfinished = {sha("f"): 2}
        argv = ["status"] + [a for n in (1, 2, 3, 4) for a in ("--mine", str(n))]
        self.assertIn("in flight: #1\n", self.run_cli(*argv)[1])
        self.assertIn("in flight: none", self.run_cli("status", "--mine", "2")[1])


# ---------------------------------------------------------------------------
# Trailers and bodies
# ---------------------------------------------------------------------------


class TrailerTests(unittest.TestCase):
    def test_later_commit_wins_and_after_accumulates(self) -> None:
        meta = cw.read_metadata(
            [
                commit(
                    "a",
                    "one",
                    "Warehouse-Title: old",
                    "Warehouse-After: #1",
                    "Warehouse-Base: " + sha("1"),
                    "Warehouse-Closes: #5",
                ),
                commit(
                    "b", "two", "Warehouse-After: claude/dep", "Warehouse-After: #1"
                ),
                commit(
                    "c",
                    "three",
                    "warehouse-title: new",
                    "Warehouse-Base: " + sha("2"),
                    "Warehouse-Closes: #6",
                    "Warehouse-Closes: #7",
                    "Co-Authored-By: a <a@b>",
                ),
            ]
        )
        self.assertEqual(meta.title, "new")
        self.assertEqual(meta.after, ("#1", "claude/dep"))
        self.assertEqual(meta.base, sha("2"))
        self.assertEqual(meta.closes, ("#6", "#7"))
        self.assertEqual(meta.misplaced, ())

    def test_base_none_clears_an_earlier_base(self) -> None:
        meta = cw.read_metadata(
            [
                commit("a", "x", "Warehouse-Base: " + sha("1")),
                commit("b", "y", "Warehouse-Base: none"),
            ]
        )
        self.assertIsNone(meta.base)

    def test_a_line_outside_the_trailer_block_is_reported(self) -> None:
        lost = cw.Commit(
            sha("a"), 1, 1, "x\n\nWarehouse-After: #3\n\nSigned: y\n", "Signed: y"
        )
        self.assertEqual(cw.read_metadata([lost]).misplaced, ("Warehouse-After: #3",))
        fixed = [lost, commit("b", "fix", "Warehouse-After: #3")]
        self.assertEqual(cw.read_metadata(fixed).misplaced, ())

    def test_stripping_keeps_other_trailers_and_prose(self) -> None:
        message = (
            "subject\n\nWarehouse-After: in prose stays\nmore prose\n\n"
            "Warehouse-Title: a long\n  folded title\nCo-Authored-By: a <a@b>\n"
            "Warehouse-After: #1\n"
        )
        item = cw.Commit(sha("a"), 1, 1, message, "Warehouse-After: #1")
        self.assertEqual(
            cw.strip_warehouse_trailers(item),
            "subject\n\nWarehouse-After: in prose stays\nmore prose\n\n"
            "Co-Authored-By: a <a@b>",
        )

    def test_stripping_a_block_of_only_warehouse_trailers(self) -> None:
        item = commit("a", "subject\n\nbody", "Warehouse-After: #1")
        self.assertEqual(cw.strip_warehouse_trailers(item), "subject\n\nbody")

    def test_message_without_our_trailers_is_untouched(self) -> None:
        item = commit("a", "subject\n\nWarehouse-After: prose")
        self.assertIn("Warehouse-After: prose", cw.strip_warehouse_trailers(item))

    def test_body_is_oldest_first_without_merges_and_with_closes(self) -> None:
        commits = [
            commit("a", "first", "Warehouse-Title: T"),
            commit("b", "Merge origin/main", merge=True),
            commit("c", "second"),
        ]
        self.assertEqual(
            cw.pr_body(commits, ("#4, #5", "#4")),
            "first\n\nsecond\n\nCloses #4\nCloses #5",
        )

    def test_an_oversized_body_is_cut_but_keeps_closes(self) -> None:
        body = cw.pr_body([commit("a", "x" * 70000)], ("#9",))
        self.assertEqual(len(body), cw.MAX_BODY_CHARS)
        self.assertTrue(
            body.endswith("(truncated: see the commit messages)\n\nCloses #9")
        )
        self.assertEqual(
            len(cw.pr_body([commit("a", "x" * 70000)], ())), cw.MAX_BODY_CHARS
        )


# ---------------------------------------------------------------------------
# list and next
# ---------------------------------------------------------------------------


class ListingTests(Harness):
    def test_branches_with_any_pr_or_no_commits_are_not_warehoused(self) -> None:
        for name in ("claude/open", "claude/merged", "claude/closed", "claude/new"):
            self.git.branches[name] = [titled("a")]
        self.git.branches["claude/empty"] = []
        self.git.branches["other/thing"] = [titled("b")]
        self.git.branches["claude/bad name"] = [titled("c")]
        self.github.add(
            pull(1, "claude/open", at="a"),
            pull(2, "claude/merged", merged=True, state="closed", at="a"),
            pull(3, "claude/closed", state="closed", at="a"),
        )
        names = [b.name for b in self.warehouse.listing("claude/")]
        self.assertEqual(names, ["claude/new"])

    def test_after_entries(self) -> None:
        self.git.branches["claude/a"] = [
            commit(
                "a",
                "x",
                "Warehouse-After: #1",
                "Warehouse-After: #2",
                "Warehouse-After: #3",
                "Warehouse-After: #404",
                "Warehouse-After: claude/done",
                "Warehouse-After: claude/pending",
                "Warehouse-After: -oops",
            )
        ]
        self.github.add(
            pull(1, merged=True, state="closed"),
            pull(2),
            pull(3, merged=True, state="closed", base="claude/feature"),
            pull(9, "claude/done", merged=True, state="closed"),
        )
        branch = self.load("claude/a")
        text = " | ".join(branch.blockers)
        for waiting in ("PR #2 ", "PR #3 ", "PR #404 ", "claude/pending", "'-oops'"):
            self.assertIn(waiting, text)
        self.assertNotIn("PR #1 ", text)
        self.assertNotIn("claude/done", text)
        self.assertEqual(len(branch.blockers), 5)

    def test_stacked_branches_are_released_bottom_up(self) -> None:
        low = commit("a", "base work", "Warehouse-Title: base", time=100)
        high = commit(
            "b",
            "top work",
            "Warehouse-Title: top",
            "Warehouse-Base: " + sha("a"),
            time=200,
        )
        self.git.branches["claude/base"] = [low]
        self.git.branches["claude/top"] = [low, high]
        self.git.branches["claude/later"] = [titled("c", time=300)]

        listed = {b.name: b for b in self.warehouse.listing("claude/")}
        top = listed["claude/top"]
        # Its own commits only: not the base's title, age or message.
        self.assertEqual(top.commits, (high,))
        self.assertEqual((top.title, top.warehoused_at), ("top", 200))
        self.assertIsNone(top.implicit_base)
        self.assertEqual(len(top.blockers), 1)
        self.assertIn(f"base {sha('a')[:12]} has not reached main", top.blockers[0])
        self.assertEqual(self.warehouse.next_branch("claude/").name, "claude/base")

        # The base merges as a squash: its commit is in a merged PR, not on main.
        del self.git.branches["claude/base"]
        self.github.add(pull(5, "claude/base", merged=True, state="closed"))
        self.github.containing[sha("a")] = [5]
        self.assertEqual(self.warehouse.next_branch("claude/").name, "claude/top")

    def test_base_that_is_an_ancestor_of_main_has_reached_it(self) -> None:
        self.git.on_main.add(sha("1"))
        self.git.branches["claude/a"] = [
            commit("a", "x", "Warehouse-Base: " + sha("1"))
        ]
        self.assertTrue(self.load("claude/a").releasable)

    def test_unknown_or_malformed_base_blocks(self) -> None:
        for value, expected in (
            (sha("9"), "has not reached main"),
            ("--output=/x", "not a full commit id"),
            ("abc123", "not a full commit id"),
        ):
            self.git.branches["claude/a"] = [
                commit("a", "x", "Warehouse-Base: " + value)
            ]
            (blocker,) = self.load("claude/a").blockers
            self.assertIn(expected, blocker)

    def test_fifo_by_oldest_own_commit_ignoring_merges(self) -> None:
        self.git.branches["claude/z-old"] = [titled("a", time=10)]
        self.git.branches["claude/a-new"] = [
            commit("b", "Merge", merge=True, time=1),
            titled("c", time=20),
        ]
        self.git.branches["claude/oldest-but-blocked"] = [
            titled("d", "x", "Warehouse-After: #8", time=5)
        ]
        code, out, _ = self.run_cli("next")
        self.assertEqual((code, out), (0, "claude/z-old\n"))
        names = [b.name for b in self.warehouse.listing("claude/")]
        self.assertEqual(
            names, ["claude/oldest-but-blocked", "claude/z-old", "claude/a-new"]
        )

    def test_merge_only_branch_has_an_age_and_no_title(self) -> None:
        self.git.branches["claude/a"] = [commit("a", "Merge", merge=True, time=7)]
        branch = self.load("claude/a")
        self.assertEqual((branch.warehoused_at, branch.title), (7, ""))

    def test_an_untitled_wip_branch_is_ignored(self) -> None:
        self.git.branches["claude/wip"] = [commit("a", "wip: half done", time=1)]
        self.git.branches["claude/done"] = [titled("b", time=2)]
        self.assertEqual(
            [b.name for b in self.warehouse.listing("claude/")], ["claude/done"]
        )
        self.assertEqual(self.run_cli("next")[1], "claude/done\n")
        plain = self.run_cli("list")[1]
        self.assertNotIn("claude/wip", plain)
        everything = self.run_cli("list", "--all")[1]
        self.assertIn(
            "claude/wip  1970-01-01 00:00Z  not warehoused (no Warehouse-Title)",
            everything,
        )
        self.assertIn("title: wip: half done", everything)
        self.assertIn("1 warehoused branch(es)", everything)

    def test_fifo_uses_author_dates_so_a_rebase_keeps_its_place(self) -> None:
        self.git.branches["claude/first"] = [titled("a", time=10)]
        self.git.branches["claude/second"] = [titled("b", time=20)]
        # Rebased: a new id and committer date, the same author date.
        rebased = dataclasses.replace(
            self.git.branches["claude/first"][0], sha=sha("e"), commit_time=999
        )
        self.git.branches["claude/first"] = [rebased]
        self.assertEqual(self.run_cli("next")[1], "claude/first\n")

    def test_list_output_is_sanitised(self) -> None:
        self.git.branches["claude/a"] = [
            titled(
                "a",
                "evil \x1b[31m title",
                "Warehouse-After: #8",
                "Warehouse-Base: " + sha("9"),
                "Warehouse-Closes: #2",
            )
        ]
        code, out, _ = self.run_cli("list")
        self.assertEqual(code, 0)
        self.assertNotIn("\x1b", out)
        for text in (
            "blocked",
            "after: #8",
            "base: 999",
            "closes: #2",
            "why blocked: ",
            "1 warehoused branch(es)",
        ):
            self.assertIn(text, out)

    def test_next_with_nothing_releasable(self) -> None:
        code, out, err = self.run_cli("next")
        self.assertEqual((code, out), (1, ""))
        self.assertIn("nothing releasable", err)


# ---------------------------------------------------------------------------
# Stacks without a Warehouse-Base
# ---------------------------------------------------------------------------


class ImplicitStackTests(Harness):
    def setUp(self) -> None:
        super().setUp()
        self.low = titled("a", "low", time=50)
        self.high = titled("b", "high", time=20)
        self.git.branches["claude/low"] = [self.low]
        self.git.branches["claude/high"] = [self.low, self.high]

    def test_the_upper_branch_is_blocked_and_fifo_picks_the_lower(self) -> None:
        high = self.load("claude/high")
        self.assertEqual(high.implicit_base, "claude/low")
        self.assertEqual(high.commits, (self.high,))
        (blocker,) = high.blockers
        self.assertTrue(blocker.startswith("implicit base claude/low has not merged;"))
        self.assertIn("Warehouse-Base: none", blocker)
        # The upper one is older, so only the block puts the lower one first.
        self.assertEqual(self.run_cli("next")[1], "claude/low\n")
        listed = self.run_cli("list")[1]
        self.assertIn("    implicit base claude/low\n", listed)
        code, _, err = self.run_cli("release", "claude/high")
        self.assertEqual(code, 1)
        self.assertIn("implicit base claude/low", err)
        self.assertEqual(self.github.writes, [])

    def test_it_is_releasable_once_the_base_has_a_merged_pr(self) -> None:
        self.github.add(pull(5, "claude/low", merged=True, state="closed", at="a"))
        self.assertTrue(self.load("claude/high").releasable)
        self.assertEqual(self.run_cli("release", "claude/high")[0], 0)
        self.assertEqual(self.github.writes[0][3], "high")

    def test_an_untitled_base_still_counts(self) -> None:
        low = commit("a", "wip", time=1)
        self.git.branches["claude/low"] = [low]
        self.git.branches["claude/high"] = [low, self.high]
        self.assertEqual(self.load("claude/high").implicit_base, "claude/low")
        self.assertEqual(self.run_cli("next")[0], 1)  # neither may go

    def test_an_upper_branch_does_not_inherit_the_title(self) -> None:
        self.git.branches["claude/high"] = [self.low, commit("b", "wip")]
        self.assertFalse(self.load("claude/high").warehoused)

    def test_the_closest_ancestor_wins(self) -> None:
        top = titled("c", time=1)
        self.git.branches["claude/top"] = [self.low, self.high, top]
        branch = self.load("claude/top")
        self.assertEqual(
            (branch.implicit_base, branch.commits), ("claude/high", (top,))
        )

    def test_base_none_overrides_the_implicit_base(self) -> None:
        fix = commit("c", "replayed", "Warehouse-Base: none", time=60)
        self.git.branches["claude/high"].append(fix)
        high = self.load("claude/high")
        self.assertIsNone(high.implicit_base)
        self.assertEqual(high.commits, (self.low, self.high, fix))
        self.assertTrue(high.releasable)

    def test_an_explicit_base_overrides_the_implicit_base(self) -> None:
        self.git.on_main.add(sha("1"))
        self.git.branches["claude/high"].append(
            commit("c", "x", "Warehouse-Base: " + sha("1"))
        )
        high = self.load("claude/high")
        self.assertIsNone(high.implicit_base)
        # It names another base, yet still carries the lower branch's commit.
        (blocker,) = high.blockers
        self.assertIn("shares 1 unmerged commits with claude/low", blocker)

    def test_the_bases_own_none_does_not_switch_detection_off(self) -> None:
        low = titled("a", "low", "Warehouse-Base: none")
        self.git.branches["claude/low"] = [low]
        self.git.branches["claude/high"] = [low, self.high]
        self.assertEqual(self.load("claude/high").implicit_base, "claude/low")

    def test_two_names_for_one_commit_are_not_a_stack_but_block(self) -> None:
        self.git.branches["claude/copy"] = [self.low]
        for name in ("claude/copy", "claude/low"):
            self.assertIsNone(self.load(name).implicit_base)
            self.assertFalse(self.load(name).releasable)
        # ... also when the branch being released is outside the prefix.
        self.git.branches["other/copy"] = [self.low]
        code, _, err = self.run_cli("release", "other/copy")
        self.assertEqual(code, 1)
        self.assertIn("shares 1 unmerged commits with claude/copy", err)
        self.assertEqual(self.github.writes, [])


# ---------------------------------------------------------------------------
# Shared commits: ambiguity blocks
# ---------------------------------------------------------------------------


class SharedCommitTests(Harness):
    """``lower`` moved on (it merged main), so ``upper``, built on its old
    tip, no longer has it as an ancestor: the real moslayout case."""

    def setUp(self) -> None:
        super().setUp()
        self.shared = [titled("a", "one", time=1), commit("b", "two", time=2)]
        self.moved = commit("c", "Merge origin/main", merge=True, time=3)
        self.top = titled("d", "upper work", time=4)
        self.git.branches["claude/lower"] = [*self.shared, self.moved]
        self.git.branches["claude/upper"] = [*self.shared, self.top]

    def shares(self, other: str, count: int = 2) -> str:
        return (
            f"shares {count} unmerged commits with {other}; record "
            f"Warehouse-Base: {sha('b')} or Warehouse-Base: none"
        )

    def none(self, letter: str = "e") -> cw.Commit:
        return commit(letter, "these are mine", "Warehouse-Base: none", time=9)

    def test_both_are_blocked_with_a_reason_and_a_remedy(self) -> None:
        self.assertIsNone(self.load("claude/upper").implicit_base)
        self.assertEqual(
            self.load("claude/upper").blockers, (self.shares("claude/lower"),)
        )
        self.assertEqual(
            self.load("claude/lower").blockers, (self.shares("claude/upper"),)
        )
        self.assertEqual(self.run_cli("next")[0], 1)
        self.assertIn(self.shares("claude/upper"), self.run_cli("list")[1])
        code, _, err = self.run_cli("release", "claude/upper")
        self.assertEqual(code, 1)
        self.assertIn(self.shares("claude/lower"), err)
        self.assertEqual(self.github.writes, [])

    def test_recording_the_base_unblocks_the_lower_one(self) -> None:
        record = commit("e", "stacked", "Warehouse-Base: " + sha("b"), time=9)
        self.git.branches["claude/upper"].append(record)
        self.assertTrue(self.load("claude/lower").releasable)
        upper = self.load("claude/upper")
        self.assertEqual(upper.commits, (self.top, record))
        (blocker,) = upper.blockers
        self.assertIn("has not reached main", blocker)
        self.assertEqual(self.run_cli("next")[1], "claude/lower\n")

    def test_a_recorded_base_does_not_excuse_shared_commits_above_it(self) -> None:
        self.git.branches["claude/upper"].append(
            commit("e", "stacked", "Warehouse-Base: " + sha("a"), time=9)
        )
        self.assertIn("shares 1 unmerged", self.load("claude/upper").blockers[-1])
        self.assertFalse(self.load("claude/lower").releasable)

    def test_none_clears_the_branch_that_says_it(self) -> None:
        self.git.branches["claude/upper"].append(self.none())
        self.assertTrue(self.load("claude/upper").releasable)
        self.assertFalse(self.load("claude/lower").releasable)

    def test_a_none_inherited_from_the_other_branch_clears_nothing(self) -> None:
        theirs = titled("a", "one", "Warehouse-Base: none", time=1)
        self.git.branches["claude/lower"] = [theirs, self.moved]
        self.git.branches["claude/upper"] = [theirs, self.top]
        self.assertFalse(self.load("claude/upper").releasable)

    def test_a_closed_unmerged_pr_is_like_no_pr(self) -> None:
        self.github.add(pull(3, "claude/lower", state="closed"))
        self.assertEqual(
            self.load("claude/upper").blockers, (self.shares("claude/lower"),)
        )
        self.git.branches["claude/upper"].append(self.none())
        self.assertTrue(self.load("claude/upper").releasable)

    def test_none_does_not_clear_an_open_pr(self) -> None:
        self.github.add(pull(3, "claude/lower"))
        self.git.branches["claude/upper"].append(self.none())
        (blocker,) = self.load("claude/upper").blockers
        self.assertIn("with claude/lower, open as PR #3; wait for it", blocker)

    def test_a_merged_pr_means_replay_and_none_does_not_clear_it(self) -> None:
        self.github.add(pull(8, "claude/lower", merged=True, state="closed", at="c"))
        expected = (
            "carries 2 commits of claude/lower, merged as PR #8; "
            "replay onto origin/main (CI-S19 O4)"
        )
        self.assertEqual(self.load("claude/upper").blockers, (expected,))
        self.git.branches["claude/upper"].append(self.none())
        self.assertEqual(self.load("claude/upper").blockers, (expected,))

    def test_content_merged_through_an_upper_branch_also_blocks(self) -> None:
        self.git.branches["claude/upper"] = [*self.shared, self.moved, self.top]
        self.github.add(pull(8, "claude/upper", merged=True, state="closed", at="d"))
        self.assertIn("merged as PR #8", self.load("claude/lower").blockers[0])

    def test_a_branch_stacked_on_this_one_does_not_block_it(self) -> None:
        self.git.branches["claude/upper"] = [*self.shared, self.moved, self.top]
        self.assertTrue(self.load("claude/lower").releasable)

    def test_an_untitled_branch_that_shares_commits_still_blocks(self) -> None:
        self.git.branches["claude/lower"] = [commit("a", "wip"), self.moved]
        self.git.branches["claude/upper"] = [commit("a", "wip"), self.top]
        (blocker,) = self.load("claude/upper").blockers
        self.assertIn("shares 1 unmerged commits with claude/lower", blocker)

    def test_the_bottom_of_a_chain_is_not_blocked_by_the_top(self) -> None:
        # The top's base is the middle branch, which says nothing about the
        # bottom one; only ancestry shows that the bottom is underneath.
        low, mid = titled("a", time=1), titled("b", time=2)
        self.git.branches = {
            "claude/low": [low],
            "claude/mid": [low, mid],
            "claude/top": [low, mid, titled("c", time=3)],
        }
        self.assertTrue(self.load("claude/low").releasable)
        self.assertEqual(self.run_cli("next")[1], "claude/low\n")

    def test_a_backup_parked_on_an_earlier_commit(self) -> None:
        del self.git.branches["claude/lower"]
        self.git.branches["claude/backup"] = [self.shared[0]]
        upper = self.load("claude/upper")
        self.assertEqual(upper.implicit_base, "claude/backup")
        self.assertFalse(upper.releasable)
        # The backup itself is the lower of the two, so it is not blocked.
        self.assertTrue(self.load("claude/backup").releasable)
        self.git.branches["claude/upper"].append(self.none())
        self.assertTrue(self.load("claude/upper").releasable)

    def test_each_log_and_pr_lookup_is_made_once(self) -> None:
        asked: list[tuple] = []

        class CountingGit(FakeGit):
            def commits(self, branch, exclude=None):
                asked.append(("log", branch, exclude))
                return super().commits(branch, exclude)

        class CountingGitHub(FakeGitHub):
            def pulls_for_head(self, branch):
                asked.append(("pulls", branch))
                return super().pulls_for_head(branch)

        git = CountingGit()
        git.branches = self.git.branches
        cw.Warehouse(CountingGitHub(), git).listing("claude/")
        self.assertEqual(len(asked), len(set(asked)))


# ---------------------------------------------------------------------------
# release
# ---------------------------------------------------------------------------


class ReleaseTests(Harness):
    def setUp(self) -> None:
        super().setUp()
        self.git.branches["claude/a"] = [
            commit(
                "a",
                "feat: first\n\nWhy.",
                "Warehouse-Title: feat: the thing",
                "Warehouse-Closes: #12",
                time=1,
            ),
            commit("b", "test: second", time=2),
        ]

    def assert_refused(self, why: str, *argv: str) -> None:
        code, out, err = self.run_cli(*(argv or ("release", "claude/a")))
        self.assertEqual((code, out), (1, ""), err)
        self.assertIn(why, err)
        self.assertEqual(self.github.writes, [])

    def test_happy_path_makes_exactly_these_calls(self) -> None:
        code, out, err = self.run_cli("release", "claude/a")
        self.assertEqual((code, out), (0, "77\n"))
        self.assertIn("/babysit-pr 77", err)
        self.assertEqual(self.git.fetches, 1)
        self.assertEqual(
            self.github.writes,
            [
                (
                    "create_pull",
                    "claude/a",
                    "feat: the thing",
                    "feat: first\n\nWhy.\n\ntest: second\n\nCloses #12",
                ),
                ("enable_auto_merge", 77),
            ],
        )

    def test_refuses_an_untitled_branch(self) -> None:
        self.git.branches["claude/a"] = [commit("a", "fix: one")]
        self.assert_refused("not warehoused: it has no Warehouse-Title")

    def test_dry_run_writes_nothing(self) -> None:
        code, out, _ = self.run_cli("release", "claude/a", "--dry-run")
        self.assertEqual(code, 0)
        self.assertEqual(self.github.writes, [])
        for text in (
            "would open a PR: claude/a -> main",
            "title: feat: the thing",
            "Closes #12",
            "would enable squash auto-merge",
        ):
            self.assertIn(text, out)

    def test_refuses_a_full_queue(self) -> None:
        self.github.queued_ages = [1] * 50
        self.assert_refused("queue is full")

    def test_refuses_under_back_pressure(self) -> None:
        self.github.queued_ages = [70]
        self.assert_refused(
            "back pressure",
            "release",
            "claude/a",
            "--previous-oldest-min",
            "10",
            "--elapsed-min",
            "60",
        )

    def test_refuses_an_unreleasable_branch(self) -> None:
        self.git.branches["claude/a"].append(commit("c", "x", "Warehouse-After: #8"))
        self.assert_refused("waiting for PR #8")

    def test_refuses_a_branch_that_has_a_pr(self) -> None:
        self.github.add(pull(4, "claude/a", state="closed", at="b"))
        self.assert_refused("already has a PR: #4")

    def test_refuses_a_branch_not_brought_onto_main(self) -> None:
        self.git.off_main.add("claude/a")
        self.assert_refused("does not contain the current origin/main")

    def test_refuses_a_branch_that_is_not_pushed(self) -> None:
        self.assert_refused("not on origin", "release", "claude/nothing")

    def test_refuses_a_branch_without_commits(self) -> None:
        self.git.branches["claude/a"] = []
        self.assert_refused("no commits of its own")

    def test_refuses_main(self) -> None:
        self.assert_refused("main is not a warehoused branch", "release", "main")

    def test_refuses_hostile_names(self) -> None:
        for name in ("-rf", "--upload-pack=x", "a b", "x..y", "@{-1}"):
            with self.subTest(name):
                # "--" lets argparse hand a leading dash to our own check.
                self.assert_refused("not a valid branch name", "release", "--", name)

    def test_auto_merge_failure_still_reports_the_pr(self) -> None:
        self.github.auto_merge_error = cw.CommandError("boom")
        code, out, err = self.run_cli("release", "claude/a")
        self.assertEqual((code, out), (2, "77\n"))
        self.assertIn("PR #77 is open but auto-merge was NOT enabled: boom", err)


# ---------------------------------------------------------------------------
# Hostile and unlucky input (security review)
# ---------------------------------------------------------------------------


class Counting(FakeGitHub):
    def __init__(self) -> None:
        super().__init__()
        self.asked: list[tuple] = []

    def pull(self, number):
        self.asked.append(("pull", number))
        return super().pull(number)

    def pulls_for_head(self, branch):
        self.asked.append(("head", branch))
        return super().pulls_for_head(branch)

    def pulls_with_commit(self, commit_sha):
        self.asked.append(("commit", commit_sha))
        return super().pulls_with_commit(commit_sha)


class HeadMovedTests(Harness):
    def setUp(self) -> None:
        super().setUp()
        self.git.branches["claude/a"] = [titled("a")]

    def test_a_head_that_moved_never_gets_auto_merge(self) -> None:
        self.github.opened_at = sha("9")
        code, out, err = self.run_cli("release", "claude/a")
        self.assertEqual((code, out), (2, "77\n"))
        self.assertIn(
            f"PR #77 opened but its head moved from {sha('a')} to {sha('9')}; "
            "auto-merge not enabled",
            err,
        )
        self.assertEqual([w[0] for w in self.github.writes], ["create_pull"])

    def test_the_checked_head_gets_auto_merge(self) -> None:
        self.assertEqual(self.load("claude/a").tip, sha("a"))
        self.assertEqual(self.run_cli("release", "claude/a")[0], 0)
        self.assertEqual(self.github.writes[-1], ("enable_auto_merge", 77))

    def test_a_tip_that_moves_during_the_checks_is_refused(self) -> None:
        class Moving(FakeGit):
            moved = False

            def tips(self, prefix):
                if self.moved:
                    return {"claude/a": sha("9")}
                return super().tips(prefix)

            def is_ancestor(self, ancestor, descendant):
                self.moved = True  # someone pushed during the last check
                return True

        git = Moving()
        git.branches = self.git.branches
        self.git = git
        code, _, err = self.run_cli("release", "claude/a")
        self.assertEqual(code, 1)
        self.assertIn("moved while it was being checked", err)
        self.assertEqual(self.github.writes, [])


class LimitTests(Harness):
    def setUp(self) -> None:
        super().setUp()
        self.github = Counting()
        self.github.git = self.git
        self.warehouse = cw.Warehouse(self.github, self.git)

    def afters(self, count: int) -> list[str]:
        return [f"Warehouse-After: #{n}" for n in range(1, count + 1)]

    def test_over_the_cap_github_is_not_asked_about_the_branch(self) -> None:
        many = self.afters(cw.MAX_AFTER + 1)
        self.git.branches["claude/a"] = [titled("a", "x", *many, *many)]
        (blocker,) = self.load("claude/a").blockers
        self.assertEqual(blocker, "too many Warehouse-After entries (21 > 20)")
        code, _, err = self.run_cli("release", "claude/a")
        self.assertEqual(code, 1)
        self.assertIn(blocker, err)
        self.assertEqual(self.github.asked, [])

    def test_at_the_cap_entries_are_checked(self) -> None:
        twenty = self.afters(cw.MAX_AFTER)
        self.git.branches["claude/a"] = [titled("a", "x", *twenty, *twenty)]
        self.assertEqual(len(self.load("claude/a").blockers), 20)

    def test_each_pr_and_branch_is_asked_about_once(self) -> None:
        for letter in "ab":
            self.git.branches[f"claude/{letter}"] = [
                titled(letter, "x", "Warehouse-After: #5", "Warehouse-After: other/z")
            ]
        self.warehouse.listing("claude/")
        self.assertEqual(self.github.asked.count(("pull", 5)), 1)
        self.assertEqual(self.github.asked.count(("head", "other/z")), 1)


class UnreadableTests(Harness):
    def setUp(self) -> None:
        super().setUp()
        failing = self

        class Broken(FakeGit):
            def commits(self, branch, exclude=None):
                if branch in failing.errors:
                    raise failing.errors[branch]
                return super().commits(branch, exclude)

        self.errors: dict[str, Exception] = {}
        self.git = Broken()
        self.github.git = self.git
        self.warehouse = cw.Warehouse(self.github, self.git)
        self.git.branches["claude/bad"] = [titled("a", time=1)]
        self.git.branches["claude/good"] = [titled("b", time=2)]

    def test_one_unreadable_branch_leaves_the_others(self) -> None:
        for error in (
            cw.GitError("boom \x1b[31m"),
            ValueError("year is out of range"),
            OverflowError("too big"),
        ):
            with self.subTest(error):
                self.errors["claude/bad"] = error
                code, out, _ = self.run_cli("list")
                self.assertEqual(code, 0)
                self.assertIn("claude/bad  date unknown  blocked", out)
                self.assertIn("why blocked: unreadable: ", out)
                self.assertNotIn("\x1b", out)
                self.assertEqual(self.run_cli("next")[1], "claude/good\n")
                code, _, err = self.run_cli("release", "claude/bad")
                self.assertEqual(code, 1)
                self.assertIn("unreadable", err)
        self.assertEqual(self.github.writes, [])

    def test_a_failure_while_working_out_the_base_is_isolated(self) -> None:
        class Failing(FakeGit):
            def has_commit(self, commit_sha):
                raise cw.GitError("boom")

        git = Failing()
        git.branches = {
            "claude/bad": [titled("a", "x", "Warehouse-Base: " + sha("9"))],
            "claude/good": [titled("b")],
        }
        found = cw.Warehouse(self.github, git).listing("claude/")
        self.assertEqual([b.releasable for b in found], [True, False])

    def test_too_many_own_commits_blocks(self) -> None:
        self.git.branches["claude/bad"] = [
            dataclasses.replace(titled("a"), sha=f"{n:040x}")
            for n in range(cw.MAX_OWN_COMMITS + 1)
        ]
        self.assertEqual(
            self.load("claude/bad").blockers, ("more than 2000 own commits",)
        )
        del self.git.branches["claude/bad"][0]
        self.assertTrue(self.load("claude/bad").releasable)

    def test_unknown_author_dates_sort_last(self) -> None:
        self.git.branches["claude/bad"] = [
            dataclasses.replace(titled("a"), author_time=None)
        ]
        self.assertEqual(self.run_cli("next")[1], "claude/good\n")
        self.assertIn("claude/bad  date unknown  releasable", self.run_cli("list")[1])

    def test_out_of_range_dates_are_clamped(self) -> None:
        for given, shown in ((10**30, "date unknown"), (-(10**30), "1970-01-01")):
            self.git.branches["claude/bad"] = [
                dataclasses.replace(titled("a"), author_time=given)
            ]
            self.assertIn(shown, self.run_cli("list")[1])

    def test_git_timestamps_are_parsed_defensively(self) -> None:
        for text, expected in (
            ("", None),
            ("-1", None),
            ("1.5", None),
            ("\u00b2", None),
            ("12", 12),
            ("9" * 11, cw.MAX_EPOCH),
            ("9" * 5000, cw.MAX_EPOCH),
            (str(cw.MAX_EPOCH + 1), cw.MAX_EPOCH),
        ):
            self.assertEqual(cw._epoch(text), expected, text[:20])
        record = f"{sha('a')}\x00\x00{'9' * 40}\x00\x00m\x00\x00\n"
        (found,) = cw.GitCli(Script(ok(record))).commits("claude/a")
        self.assertEqual((found.author_time, found.commit_time), (None, cw.MAX_EPOCH))

    def test_overflow_and_os_errors_are_clean_at_the_boundary(self) -> None:
        for error in (OverflowError("big"), OSError("disk")):

            class Failing(FakeGit):
                def tips(self, prefix, error=error):
                    raise error

            self.git = Failing()
            code, _, err = self.run_cli("list")
            self.assertEqual(code, 2)
            self.assertIn(f"error: {type(error).__name__}: {error}", err)


class ReusedNameTests(Harness):
    """A branch name that was merged before, pushed again with other work."""

    def setUp(self) -> None:
        super().setUp()
        self.git.branches["claude/a"] = [titled("a", time=1)]

    def old(self, name: str = "claude/a", **kw) -> cw.PullRequest:
        kw = {"merged": True, "state": "closed", **kw}
        return pull(4, name, **kw)

    def test_old_prs_of_a_reused_name_do_not_count_as_a_pr(self) -> None:
        for kw in ({"merged": True}, {"merged": False}):
            self.github.pulls = {4: self.old(**kw)}
            self.assertTrue(self.load("claude/a").releasable)
            self.assertEqual(self.run_cli("release", "claude/a", "--dry-run")[0], 0)

    def test_an_open_pr_or_one_at_the_tip_still_counts(self) -> None:
        for kw in ({"merged": False, "state": "open"}, {"at": "a"}):
            self.github.pulls = {4: self.old(**kw)}
            self.assertEqual(self.warehouse.listing("claude/"), [])
            self.assertIn("already has a PR", self.run_cli("release", "claude/a")[2])

    def test_work_continued_on_a_merged_head_must_be_replayed(self) -> None:
        self.git.branches["claude/a"].append(commit("b", "more"))
        self.github.add(self.old(at="a"))
        (blocker,) = self.load("claude/a").blockers
        self.assertIn("carries commits merged as PR #4", blocker)

    def test_after_a_branch_needs_the_merged_head_to_be_that_branch(self) -> None:
        self.git.branches["claude/dep"] = [titled("c", time=2), commit("d")]
        self.git.branches["claude/a"] = [
            titled("a", "x", "Warehouse-After: claude/dep")
        ]
        for at, met in (("f", False), ("c", False), ("d", True)):
            self.github.pulls = {4: self.old("claude/dep", at=at)}
            self.assertEqual(self.load("claude/a").releasable, met, at)

    def test_implicit_base_and_shared_commits_ignore_a_reused_name(self) -> None:
        low = self.git.branches["claude/a"][0]
        self.git.branches["claude/top"] = [low, titled("b", time=2)]
        self.github.add(self.old())
        (blocker,) = self.load("claude/top").blockers
        self.assertIn("implicit base claude/a has not merged", blocker)
        self.git.branches["claude/top"].append(
            commit("e", "mine", "Warehouse-Base: none")
        )
        self.assertTrue(self.load("claude/top").releasable)


class OutputTests(Harness):
    def test_stderr_from_gh_is_printed_safely(self) -> None:
        noise = "HTTP 500 \x1b]0;pwn\x07\nsecond \x1b[2J" + "x" * 5000
        err = io.StringIO()
        code = cw.main(
            ["status"],
            github=cw.GhCli(Script(fail(noise))),
            git=self.git,
            clock=FakeClock(),
            out=io.StringIO(),
            err=err,
        )
        self.assertEqual(code, 2)
        lines = err.getvalue().splitlines()
        self.assertEqual(len(lines), 2)
        self.assertNotIn("\x1b", err.getvalue())
        self.assertNotIn("\x07", err.getvalue())
        self.assertEqual(len(lines[1]), len("error: ") + cw.MAX_ERROR_CHARS)

    def test_help_says_listed_text_is_data(self) -> None:
        self.assertIn(cw.UNTRUSTED_NOTE, cw.build_parser().epilog)


def many(count: int, prefix: str, make) -> dict[str, list[cw.Commit]]:
    """``count`` branches, each with its own commit ids."""
    base = sum(prefix.encode()) * 10_000
    return {f"claude/{prefix}{n:04}": make(f"{base + n:040x}", n) for n in range(count)}


class BudgetTests(Harness):
    def setUp(self) -> None:
        super().setUp()
        self.github = Counting()
        self.github.git = self.git
        self.warehouse = cw.Warehouse(self.github, self.git)

    def limited(self, calls: int) -> cw.Warehouse:
        return cw.Warehouse(self.github, self.git, max_calls=calls)

    @staticmethod
    def one(make):
        return lambda sha_, n: [dataclasses.replace(make(n), sha=sha_)]

    def test_untitled_and_empty_refs_cost_nothing(self) -> None:
        self.git.branches = {
            **many(175, "a-junk", self.one(lambda n: commit("a", time=1))),
            **many(175, "b-empty", lambda sha_, n: []),
            **many(50, "z-real", self.one(lambda n: titled("b", time=100 + n))),
        }
        found = self.limited(50).listing("claude/")
        self.assertEqual(len(found), 50)
        self.assertTrue(all(b.releasable for b in found))
        self.assertEqual(len(self.github.asked), 50)
        self.github.asked.clear()
        everything = self.limited(50).listing("claude/", True)
        self.assertEqual(len(everything), 225)
        self.assertTrue(all(b.releasable for b in everything))
        self.assertEqual(len(self.github.asked), 50)

    def test_early_named_refs_no_longer_hide_a_real_branch(self) -> None:
        self.git.branches = {
            **many(400, "0", self.one(lambda n: commit("a", time=1))),
            "claude/real": [titled("b")],
        }
        self.assertEqual(self.run_cli("next")[1], "claude/real\n")
        self.assertEqual(self.run_cli("release", "claude/real", "--dry-run")[0], 0)

    def test_a_spent_budget_fails_closed_youngest_first(self) -> None:
        self.git.branches = {
            "claude/a-young": [titled("a", time=3)],
            "claude/b-old": [titled("b", time=1)],
            "claude/c-mid": [titled("c", time=2)],
        }
        found = self.limited(2).listing("claude/")
        self.assertEqual(
            [(b.name, b.blockers) for b in found],
            [
                ("claude/b-old", ()),
                ("claude/c-mid", ()),
                ("claude/a-young", ("not examined (GitHub call budget spent)",)),
            ],
        )
        self.assertEqual(len(self.github.asked), 2)

    def test_every_kind_of_call_is_counted_and_fails_closed(self) -> None:
        self.git.branches["claude/dep"] = []
        for trailer in (
            "Warehouse-After: #5",
            "Warehouse-After: claude/dep",
            "Warehouse-Base: " + sha("9"),
        ):
            with self.subTest(trailer):
                self.github.asked.clear()
                self.git.branches["claude/a"] = [titled("a", "x", trailer)]
                (branch,) = self.limited(1).listing("claude/")
                self.assertEqual(branch.blockers, (cw.NOT_EXAMINED,))
                self.assertEqual(len(self.github.asked), 1)

    def test_an_unexamined_implicit_base_is_not_reported_as_unmerged(self) -> None:
        low = titled("a")
        self.git.branches = {"claude/low": [low], "claude/top": [low, titled("b")]}
        warehouse = self.limited(0)
        survey = warehouse._survey(self.git.tips("claude/"))
        branch = warehouse._judge(
            "claude/top", warehouse._read("claude/top", survey), survey
        )
        self.assertEqual(branch.blockers, (cw.NOT_EXAMINED,))

    def test_release_refuses_when_the_budget_is_spent(self) -> None:
        self.git.branches["claude/a"] = [titled("a", "x", "Warehouse-After: #5")]
        for calls in (0, 1):
            warehouse = self.limited(calls)
            with self.assertRaisesRegex(cw.Refusal, "budget spent"):
                warehouse.releasable_branch("claude/a", "claude/")

    def test_a_cached_answer_costs_nothing(self) -> None:
        for letter in "ab":
            self.git.branches[f"claude/{letter}"] = [
                titled(letter, "x", "Warehouse-After: #5")
            ]
        self.github.add(pull(5, merged=True, state="closed"))
        found = self.limited(3).listing("claude/")
        self.assertEqual([b.blockers for b in found], [(), ()])


class SlowGitTests(Harness):
    def test_a_timeout_or_start_failure_is_a_git_error(self) -> None:
        def run(argv, stdin=None, timeout=None):
            raise cw.CommandError("cannot run git: timed out")

        git = cw.GitCli(run)
        for call in (
            lambda: git.commits("claude/a"),
            lambda: git.has_commit(sha("a")),
            lambda: git.is_valid_branch("claude/a"),
        ):
            with self.assertRaisesRegex(cw.GitError, "timed out"):
                call()

    def test_one_slow_log_blocks_only_that_branch(self) -> None:
        def run(argv, stdin=None, timeout=None):
            if "log" in argv and "refs/remotes/origin/claude/slow" in argv:
                return cw.subprocess_runner(
                    [sys.executable, "-c", "import time; time.sleep(30)"],
                    timeout=0.2,
                )
            if "for-each-ref" in argv:
                return ok(
                    f"refs/remotes/origin/claude/fast {sha('a')}\n"
                    f"refs/remotes/origin/claude/slow {sha('b')}\n"
                )
            if "check-ref-format" in argv:
                return ok(argv[-1] + "\n")
            record = f"{sha('a')}\x001\x001\x00\x00T\x00Warehouse-Title: t\x00\n"
            return ok(record)

        found = cw.Warehouse(self.github, cw.GitCli(run)).listing("claude/")
        verdicts = {b.name: b.blockers for b in found}
        self.assertEqual(verdicts["claude/fast"], ())
        self.assertIn("unreadable: cannot run", verdicts["claude/slow"][0])

    def test_logs_and_ls_remote_get_the_short_timeout(self) -> None:
        script = Script(ok(""), ok(""), ok(""))
        git = cw.GitCli(script)
        git.commits("claude/a")
        git.remote_tip("claude/a")
        git.fetch()
        self.assertEqual(script.timeouts, [60, 60, 600])

    def test_a_failure_while_judging_blocks_that_branch(self) -> None:
        class Offline(FakeGit):
            def remote_tip(self, name):
                raise cw.GitError("no network")

        git = Offline()
        git.branches = {
            "claude/a": [titled("a", "x", "Warehouse-After: claude/dep")],
        }
        self.github.add(pull(4, "claude/dep", merged=True, state="closed"))
        (branch,) = cw.Warehouse(self.github, git).listing("claude/")
        self.assertEqual(branch.blockers, ("could not be checked: no network",))


class RemoteTipTests(Harness):
    """This clone never prunes, so only the remote knows what still exists."""

    def setUp(self) -> None:
        super().setUp()
        self.git.branches["claude/dep"] = [titled("c", time=1)]
        self.git.branches["claude/a"] = [
            titled("a", "x", "Warehouse-After: claude/dep", time=2)
        ]
        self.github.add(pull(4, "claude/dep", merged=True, state="closed", at="9"))

    def test_a_stale_ref_of_a_deleted_branch_counts_as_merged(self) -> None:
        self.git.remote["claude/dep"] = None
        self.assertTrue(self.load("claude/a").releasable)
        # ... and it is not itself offered for release.
        self.assertEqual(
            [b.name for b in self.warehouse.listing("claude/")], ["claude/a"]
        )
        code, _, err = self.run_cli("release", "claude/dep")
        self.assertEqual(code, 1)
        self.assertIn("already has a PR: #4", err)

    def test_the_remote_tip_decides_for_a_branch_that_exists(self) -> None:
        self.assertFalse(self.load("claude/a").releasable)  # head 9, tip c
        self.git.remote["claude/dep"] = sha("9")  # our ref is merely behind
        self.assertTrue(self.load("claude/a").releasable)

    def test_the_remote_is_asked_once_per_branch(self) -> None:
        self.git.branches["claude/b"] = list(self.git.branches["claude/a"])
        self.warehouse.listing("claude/")
        self.assertEqual(self.git.remote_asked.count("claude/dep"), 1)

    def test_ls_remote_matches_the_exact_ref(self) -> None:
        answer = f"{sha('1')}\trefs/heads/x/refs/heads/a\n{sha('2')}\trefs/heads/a\n"
        script = Script(ok(answer), ok(""))
        git = cw.GitCli(script, "/repo")
        self.assertEqual(git.remote_tip("a"), sha("2"))
        self.assertIsNone(git.remote_tip("a"))
        self.assertEqual(
            script.calls[0][0][3:], ["ls-remote", "--heads", "origin", "refs/heads/a"]
        )


class MalformedCreateTests(Harness):
    def test_the_number_is_reported_and_auto_merge_stays_off(self) -> None:
        for answer in ({"number": 8}, {"number": 8, "head": None}):
            with self.subTest(answer):
                script = Script(
                    ok([]), ok({"total_count": 0, "workflow_runs": []}), ok(answer)
                )
                self.git.branches = {"claude/a": [titled("a")]}
                out, err = io.StringIO(), io.StringIO()
                code = cw.main(
                    ["release", "claude/a"],
                    github=cw.GhCli(script),
                    git=self.git,
                    clock=FakeClock(),
                    out=out,
                    err=err,
                )
                self.assertEqual((code, out.getvalue()), (2, "8\n"), err.getvalue())
                self.assertIn("to an unknown commit; auto-merge not", err.getvalue())
                self.assertEqual(len(script.calls), 3)  # nothing after the POST


# ---------------------------------------------------------------------------
# The adapters, against a scripted process runner
# ---------------------------------------------------------------------------


class Script:
    """A runner that answers from a queue and records what it was asked."""

    def __init__(self, *answers) -> None:
        self.answers = list(answers)
        self.calls: list[tuple[list[str], str | None]] = []
        self.timeouts: list[float | None] = []

    def __call__(self, argv, stdin=None, timeout=None):
        self.calls.append((list(argv), stdin))
        self.timeouts.append(timeout)
        return self.answers.pop(0)


def ok(stdout="") -> cw.Completed:
    if not isinstance(stdout, str):
        stdout = json.dumps(stdout)
    return cw.Completed(0, stdout, "")


def fail(stderr="nope", code=1) -> cw.Completed:
    return cw.Completed(code, "", stderr)


def pull_json(number=1, ref="claude/a", merged_at=None) -> dict:
    return {
        "number": number,
        "state": "closed",
        "merged_at": merged_at,
        "base": {"ref": "main"},
        "head": {"ref": ref, "sha": sha("f")},
    }


class GhCliTests(unittest.TestCase):
    def make(self, *answers):
        script = Script(*answers)
        return cw.GhCli(script, "o/r"), script

    def test_queued_runs_reads_every_page(self) -> None:
        run = {"created_at": "2026-12-26T11:00:00Z"}
        api, script = self.make(
            ok({"total_count": 101, "workflow_runs": [run] * 100}),
            ok({"total_count": 101, "workflow_runs": [run]}),
        )
        total, created = api.queued_runs()
        self.assertEqual((total, len(created)), (101, 101))
        self.assertEqual(created[0], NOW - timedelta(hours=1))
        self.assertIn("page=2", script.calls[1][0][-1])

    def test_queued_runs_stops_at_the_page_cap(self) -> None:
        run = {"created_at": "2026-12-26T11:00:00Z"}
        page = ok({"total_count": 5000, "workflow_runs": [run] * 100})
        api, script = self.make(*[page] * cw.MAX_RUN_PAGES)
        self.assertEqual(api.queued_runs()[0], 5000)
        self.assertEqual(len(script.calls), cw.MAX_RUN_PAGES)

    def test_counts(self) -> None:
        api, _ = self.make(
            ok({"total_count": 4}), ok({"total_count": 1}), ok({"total_count": 2})
        )
        self.assertEqual(api.running_count(), 4)
        self.assertEqual(api.unfinished_runs(sha("a")), 3)

    def test_pull_and_missing_pull(self) -> None:
        api, _ = self.make(ok(pull_json(3, merged_at="t")), fail("HTTP 404"))
        self.assertTrue(api.pull(3).reached_main)
        self.assertIsNone(api.pull(4))

    def test_head_filter_is_escaped_and_answers_are_checked(self) -> None:
        api, script = self.make(ok([pull_json(1, "claude/a&b"), pull_json(2, "other")]))
        self.assertEqual([p.number for p in api.pulls_for_head("claude/a&b")], [1])
        self.assertEqual(
            script.calls[0][0],
            [
                "gh",
                "api",
                "repos/o/r/pulls?head=o%3Aclaude%2Fa%26b&state=all&per_page=100",
            ],
        )

    def test_pulls_with_commit(self) -> None:
        api, _ = self.make(ok([pull_json()]), fail("gh: No commit found (HTTP 422)"))
        self.assertEqual(len(api.pulls_with_commit(sha("a"))), 1)
        self.assertEqual(api.pulls_with_commit(sha("b")), [])

    def test_create_and_auto_merge_calls(self) -> None:
        api, script = self.make(ok({"number": 8, "head": {"sha": sha("9")}}), ok(""))
        self.assertEqual(
            api.create_pull(head="claude/a", title="@t", body="`$(x)`"), (8, sha("9"))
        )
        api.enable_auto_merge(8)
        argv, stdin = script.calls[0]
        self.assertEqual(
            argv, ["gh", "api", "-X", "POST", "--input", "-", "repos/o/r/pulls"]
        )
        self.assertEqual(
            json.loads(stdin),
            {
                "title": "@t",
                "head": "claude/a",
                "base": "main",
                "body": "`$(x)`",
                "draft": False,
            },
        )
        self.assertEqual(
            script.calls[1],
            (
                [
                    "gh",
                    "api",
                    "-X",
                    "PUT",
                    "-f",
                    "merge_method=squash",
                    "repos/o/r/pulls/8/ccr/auto_merge",
                ],
                None,
            ),
        )

    def test_failures_are_command_errors(self) -> None:
        for answer, text in (
            (fail("HTTP 500"), "HTTP 500"),
            (cw.Completed(1, "", ""), "no message"),
            (ok("<html>"), "unreadable"),
        ):
            api, _ = self.make(answer)
            with self.assertRaisesRegex(cw.CommandError, text):
                api.running_count()


class GitCliTests(unittest.TestCase):
    def make(self, *answers):
        script = Script(*answers)
        return cw.GitCli(script, "/repo"), script

    def test_log_is_parsed_record_by_record(self) -> None:
        output = (
            f"{sha('a')}\x005\x008\x00{sha('0')}\x00one\n\x00\x00\n"
            f"{sha('b')}\x006\x009\x00{sha('a')} {sha('1')}\x00"
            "two\n\nK: v\n\x00K: v\n\x00\n"
        )
        git, script = self.make(ok(output))
        self.assertEqual(
            git.commits("claude/a", exclude=sha("c")),
            [
                cw.Commit(sha("a"), 5, 8, "one\n", "", False),
                cw.Commit(sha("b"), 6, 9, "two\n\nK: v\n", "K: v\n", True),
            ],
        )
        argv = script.calls[0][0]
        self.assertIn("%at%x00%ct", argv[-5])
        self.assertIn("--max-count=2001", argv)
        self.assertEqual(argv[:4], ["git", "-C", "/repo", "log"])
        self.assertEqual(
            argv[-4:],
            ["refs/remotes/origin/claude/a", "^" + cw.MAIN_REF, "^" + sha("c"), "--"],
        )

    def test_branches_refs_and_ancestry(self) -> None:
        git, script = self.make(
            ok(""),
            ok(
                f"refs/remotes/origin/claude/a {sha('a')}\n"
                f"refs/remotes/origin/HEAD {sha('b')}\n"
            ),
            ok("claude/a\n"),
            ok("main\n"),
            fail(),
            ok(),
            fail(),
            ok(),
            fail(),
        )
        git.fetch()
        self.assertEqual(git.tips("claude/"), {"claude/a": sha("a")})
        self.assertTrue(git.is_valid_branch("claude/a"))
        self.assertFalse(git.is_valid_branch("@{-1}"))  # git expanded it
        self.assertFalse(git.is_valid_branch("a..b"))
        self.assertTrue(git.has_commit(sha("a")))
        self.assertFalse(git.has_commit(sha("b")))
        self.assertTrue(git.is_ancestor("x", "y"))
        self.assertFalse(git.is_ancestor("x", "y"))
        self.assertEqual(script.calls[0][0][3:], ["fetch", "--quiet", "origin"])

    def test_a_failed_git_call_is_a_command_error(self) -> None:
        git, _ = self.make(fail("fatal: bad", 128))
        with self.assertRaisesRegex(cw.CommandError, "git log .*128.*fatal: bad"):
            git.commits("claude/a")


class BoundaryTests(Harness):
    def test_gh_failure_is_a_clean_error(self) -> None:
        out, err = io.StringIO(), io.StringIO()
        code = cw.main(
            ["status"],
            github=cw.GhCli(Script(fail("HTTP 502: Bad gateway"))),
            git=self.git,
            clock=FakeClock(),
            out=out,
            err=err,
        )
        self.assertEqual(code, 2)
        self.assertIn("error: gh api actions/runs failed (1): HTTP 502", err.getvalue())
        self.assertNotIn("Traceback", err.getvalue())

    def test_unexpected_answer_is_a_clean_error(self) -> None:
        err = io.StringIO()
        code = cw.main(
            ["status"],
            github=cw.GhCli(Script(ok({"surprise": 1}))),
            git=self.git,
            clock=FakeClock(),
            out=io.StringIO(),
            err=err,
        )
        self.assertEqual(code, 2)
        self.assertIn("unexpected answer", err.getvalue())

    def test_default_adapters_use_the_injected_runner(self) -> None:
        run = Script(fail("fatal: not a git repository", 128))
        err = io.StringIO()
        code = cw.main(
            ["-C", "/elsewhere", "list"], run=run, out=io.StringIO(), err=err
        )
        self.assertEqual(code, 2)
        self.assertIn("error: git for-each-ref", err.getvalue())
        self.assertEqual(run.calls[0][0][:3], ["git", "-C", "/elsewhere"])

        run = Script(ok({"total_count": 0, "workflow_runs": []}))
        out = io.StringIO()
        code = cw.main(["--repo", "o/r", "can-release"], run=run, out=out, err=err)
        self.assertEqual(code, 0)
        self.assertIn("repos/o/r/actions/runs", run.calls[0][0][-1])

    def test_runner_passes_arguments_and_stdin_without_a_shell(self) -> None:
        program = "import sys; print(sys.argv[1] + sys.stdin.read())"
        done = cw.subprocess_runner([sys.executable, "-c", program, "$(x);"], "in")
        self.assertEqual((done.returncode, done.stdout), (0, "$(x);in\n"))

    def test_runner_reports_a_missing_program(self) -> None:
        with self.assertRaisesRegex(cw.CommandError, "cannot run"):
            cw.subprocess_runner(["/nonexistent-ci-warehouse"])

    def test_system_clock_is_timezone_aware(self) -> None:
        self.assertIsNotNone(cw.SystemClock().now().tzinfo)


if __name__ == "__main__":
    unittest.main()
