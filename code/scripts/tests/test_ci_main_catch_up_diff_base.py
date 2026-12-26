"""Run CI's "Determine diff base" step for real, against hostile API answers.

Why this test exists
====================

A push to ``main`` builds incrementally: the detect job diffs HEAD against a
*base* commit and rebuilds only what changed. The workflow never cancels a
main run in progress, but GitHub keeps only the newest *waiting* run in a
concurrency group. When three merges land while one main run is busy, the
runs for the first two are dropped, and if the survivor diffed only against
``github.event.before`` (its own push), the first two merges would never be
built on main at all. 87 of the last 100 main push runs ended cancelled when
this was measured (2026-12-22).

So the step now diffs against the *catch-up base*: the head SHA of the newest
main run that **succeeded** and **proved its coverage**. Picture main as a line of merges, with the
run that covered each one::

    a ---- b ---- c ---- d ---- e (HEAD)
    |      |      |      |
    ok   dropped  red   dropped      -> base = a, range a..e = 4 commits

A red run does not move the base. If merge ``c`` broke package P, a base at
``c`` would drop ``c`` from the next range and P would not be rebuilt unless
something else touched it: main would go green with P still broken. So a red
streak keeps everything since the last green run in range, until a run is
green again or the 50-commit cap sends the step to its fallback.

Green alone is not enough to *prove* coverage (#22504). A run that fell back to
``github.event.before`` built only its own push; used as a base it would hide
every merge between the previous base and that push. So a run counts only if
its detect job ran the step ``Record proven catch-up coverage`` successfully,
which happens when it used a catch-up base or ran the forced full build. A run
where that step was skipped, is missing (an older workflow) or cannot be read
never counts as proof. The step therefore has two tiers: the newest proven
run; failing that, the newest successful push run, which widens the range but
leaves ``covered=false`` so this run cannot anchor a later one. A green full
build (schedule or dispatch) is how the proven chain starts and restarts.

Every value that comes back from the Actions API is untrusted. The step must
accept a candidate only when it is a 40-character lowercase hex SHA, present
locally (after one bounded fetch), an ancestor of HEAD and of
``github.event.before``, 1 to 50 first-parent commits behind HEAD, and
diffable without fetching. Anything else falls back, with a warning, to the
old behaviour: ``github.event.before``, then ``HEAD~1``. No path may ever
select ``-force`` or a full build: that was the owner's constraint ("the main
build cannot be a full build that rebuilds the world").

How the test works
==================

The test cuts the step's ``run:`` block out of ``.github/workflows/ci.yml`` (it
never keeps a copy) and runs it with ``bash --noprofile --norc -eo pipefail``,
the flags GitHub uses for ``shell: bash``, inside a throwaway git repository.
``gh`` is a stub on ``PATH`` that records its arguments and returns a fixture
response, and the real ``gh`` is never reached.

The fixture runs are **shuffled with a fresh random seed on every call**. The
step must rank runs by ``run_number``, not by where they sit in the page; a
step that quietly relied on GitHub's "newest first" order would pass with a
sorted fixture and fail here. The seed is printed in every failure message so
a failing order can be replayed.
"""

from __future__ import annotations

import json
import os
import random
import re
import shutil
import stat
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CI = ROOT / ".github/workflows/ci.yml"
STEP_NAME = "Determine diff base"
MARKER_NAME = "Record proven catch-up coverage"
MAX_LOOKUPS = 30
REPOSITORY = "example-owner/example-repo"
CURRENT_RUN_ID = 9_000_000_001
CAP = 50
ZEROS = "0" * 40

# A diff base the build tool can be handed: a SHA, HEAD~1, or origin/<ref>.
# "-force", "--force", an empty string or anything else is a failure.
SAFE_BASE = re.compile(r"(?:[0-9a-f]{40}|HEAD~1|origin/[A-Za-z0-9_./-]+)")


def step_source(source: str, name: str) -> str:
    """Return one detect step, from its ``- name:`` line to the next step."""
    marker = f"      - name: {name}\n"
    if source.count(marker) != 1:
        raise AssertionError(f"expected exactly one step named {name!r}")
    start = source.index(marker)
    following = re.search(r"^      - name:", source[start + len(marker) :], re.MULTILINE)
    end = start + len(marker) + following.start() if following else len(source)
    return source[start:end]


def run_block(step: str) -> str:
    """Return the step's ``run: |`` literal block, dedented as YAML would.

    The block ends at the first non-blank line indented less than its body:
    in ci.yml that is the comment that introduces the next step.
    """
    body = step.split("        run: |\n", 1)[1]
    kept: list[str] = []
    for line in body.splitlines(keepends=True):
        if line.strip() and not line.startswith("          "):
            break
        kept.append(line)
    return textwrap.dedent("".join(kept))


GH_STUB = """#!/bin/sh
# Stub gh: record the call, then answer from a fixture or fail.
printf '%s|token=%s\\n' "$*" "${GH_TOKEN:+set}" >> "$GH_STUB_LOG"
if [ "$GH_STUB_MODE" != "ok" ]; then echo "gh: HTTP 502" >&2; exit 1; fi
case "$2" in
  *"event=${GH_STUB_FAIL_EVENT:-none}&"*) echo "gh: HTTP 502" >&2; exit 1 ;;
  */jobs\\?*)
    id="${2%%/jobs\\?*}"
    id="${id##*/}"
    if [ -f "$GH_STUB_JOBS/$id.json" ]; then cat "$GH_STUB_JOBS/$id.json"
    else echo "gh: HTTP 502" >&2; exit 1; fi ;;
  *) cat "$GH_STUB_RESPONSE" ;;
esac
"""

# A hostile python3: the step's API reader is replaced by one that prints
# whatever the test wants, so the shell's own regex guard is tested alone.
PYTHON_STUB = """#!/bin/sh
cat > /dev/null
printf '%s' "$PYTHON_STUB_OUTPUT"
"""


def write_executable(path: Path, text: str) -> None:
    path.write_text(text, encoding="utf-8")
    path.chmod(path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def jobs_response(marker: str | None) -> str:
    """The jobs of one run. ``marker`` is the marker step's conclusion, or
    None for a run of a workflow that had no such step."""
    steps = [{"name": "Determine diff base", "conclusion": "success"}]
    if marker is not None:
        steps.append({"name": MARKER_NAME, "conclusion": marker})
    # A step of the same name in another job proves nothing.
    other = {"name": "contracts", "steps": [{"name": MARKER_NAME, "conclusion": "success"}]}
    return json.dumps({"total_count": 2, "jobs": [{"name": "detect", "steps": steps}, other]})


def run(head_sha: str, number: int, conclusion: str = "success", **overrides: object) -> dict:
    """One Actions API ``workflow_run`` object, shaped like GitHub's.

    ``marker`` is not part of GitHub's object: it says what the stub answers
    for this run's jobs. The default is a proven run; ``"unreadable"`` makes
    the jobs request fail.
    """
    entry: dict[str, object] = {
        "id": 8_000_000_000 + number,
        "run_number": number,
        "event": "push",
        "head_branch": "main",
        "path": ".github/workflows/ci.yml",
        "status": "completed",
        "conclusion": conclusion,
        "head_sha": head_sha,
        "created_at": "2026-12-22T00:00:00Z",
        "marker": "success",
    }
    entry.update(overrides)
    return entry


class MainCatchUpDiffBaseTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.ci = CI.read_text(encoding="utf-8")
        cls.step = step_source(cls.ci, STEP_NAME)
        cls.script = run_block(cls.step)
        cls.tmp = Path(tempfile.mkdtemp(prefix="ci-catch-up-base-"))
        cls.git_env = {
            **os.environ,
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_AUTHOR_NAME": "CI fixture",
            "GIT_AUTHOR_EMAIL": "ci-fixture@example.invalid",
            "GIT_COMMITTER_NAME": "CI fixture",
            "GIT_COMMITTER_EMAIL": "ci-fixture@example.invalid",
            "GIT_TERMINAL_PROMPT": "0",
        }
        # origin: c0 .. c60 on main, plus a commit that only origin has.
        cls.origin = cls.tmp / "origin"
        cls.git("init", "-q", "-b", "main", str(cls.origin), cwd=cls.tmp)
        cls.commits: list[str] = []
        for index in range(61):
            cls.git("commit", "-q", "--allow-empty", "-m", f"c{index}", cwd=cls.origin)
            cls.commits.append(cls.git("rev-parse", "HEAD", cwd=cls.origin))
        cls.work = cls.tmp / "work"
        cls.git("clone", "-q", str(cls.origin), str(cls.work), cwd=cls.tmp)
        # A side commit that is in the clone but is not on main's line.
        cls.git("checkout", "-q", "-b", "side", cls.commits[30], cwd=cls.work)
        cls.git("commit", "-q", "--allow-empty", "-m", "side", cwd=cls.work)
        cls.side = cls.git("rev-parse", "HEAD", cwd=cls.work)
        # A commit only origin has: a bounded fetch can retrieve it.
        cls.git("checkout", "-q", "-b", "origin-only", cls.commits[10], cwd=cls.origin)
        cls.git("commit", "-q", "--allow-empty", "-m", "origin only", cwd=cls.origin)
        cls.origin_only = cls.git("rev-parse", "HEAD", cwd=cls.origin)
        cls.git("checkout", "-q", "main", cwd=cls.origin)
        cls.bin = cls.tmp / "bin"
        cls.bin.mkdir()
        write_executable(cls.bin / "gh", GH_STUB)
        cls.hostile_bin = cls.tmp / "hostile-bin"
        cls.hostile_bin.mkdir()
        write_executable(cls.hostile_bin / "gh", GH_STUB)
        write_executable(cls.hostile_bin / "python3", PYTHON_STUB)
        # A repository whose candidate commit is present but whose root tree
        # is not: the commit graph checks pass, but the build tool's diff
        # would fail and fall back to a hash-cache build of everything.
        cls.torn = cls.tmp / "torn"
        cls.git("init", "-q", "-b", "main", str(cls.torn), cwd=cls.tmp)
        cls.torn_commits: list[str] = []
        for name in ("a", "b", "c"):
            (cls.torn / name).write_text(f"{name}\n", encoding="utf-8")
            cls.git("add", name, cwd=cls.torn)
            cls.git("commit", "-q", "-m", name, cwd=cls.torn)
            cls.torn_commits.append(cls.git("rev-parse", "HEAD", cwd=cls.torn))
        tree = cls.git("rev-parse", f"{cls.torn_commits[1]}^{{tree}}", cwd=cls.torn)
        (cls.torn / ".git/objects" / tree[:2] / tree[2:]).unlink()
        cls.script_path = cls.tmp / "diff-base.sh"
        cls.script_path.write_text(cls.script, encoding="utf-8")
        cls.case_number = 0

    @classmethod
    def tearDownClass(cls) -> None:
        shutil.rmtree(cls.tmp, ignore_errors=True)

    @classmethod
    def git(cls, *args: str, cwd: Path) -> str:
        return subprocess.run(
            ["git", *args], cwd=cwd, env=cls.git_env, check=True,
            capture_output=True, text=True,
        ).stdout.strip()

    def c(self, index: int) -> str:
        return self.commits[index]

    # ── running the extracted step ──────────────────────────────────────

    def execute(
        self,
        *,
        head: str,
        before: str = "",
        runs: list[dict] | None = None,
        response: str | None = None,
        gh_mode: str = "ok",
        event: str = "push",
        ref: str = "refs/heads/main",
        pr_base_ref: str = "",
        repository: str = REPOSITORY,
        run_id: str = str(CURRENT_RUN_ID),
        python_output: str | None = None,
        repo: Path | None = None,
        fail_event: str = "",
    ) -> dict[str, object]:
        """Run the step once; return its base, output, exit code and gh calls."""
        type(self).case_number += 1
        case = self.tmp / f"case-{self.case_number}"
        case.mkdir()
        seed = random.SystemRandom().randrange(2**32)
        if response is None:
            shuffled = list(runs or [])
            random.Random(seed).shuffle(shuffled)
            response = json.dumps({"total_count": len(shuffled), "workflow_runs": shuffled})
        (case / "response.json").write_text(response, encoding="utf-8")
        jobs = case / "jobs"
        jobs.mkdir()
        for entry in runs or []:
            if isinstance(entry, dict) and entry.get("marker") != "unreadable":
                (jobs / f"{entry['id']}.json").write_text(jobs_response(entry["marker"]), encoding="utf-8")
        output = case / "github_output"
        output.write_text("", encoding="utf-8")
        repo = repo or self.work
        self.git("checkout", "-q", "--detach", head, cwd=repo)
        bin_dir = self.hostile_bin if python_output is not None else self.bin
        env = {
            **self.git_env,
            "PATH": f"{bin_dir}{os.pathsep}{os.environ.get('PATH', '')}",
            "TMPDIR": str(case),
            "GITHUB_OUTPUT": str(output),
            "EVENT_NAME": event,
            "GIT_REF": ref,
            "PR_BASE_REF": pr_base_ref,
            "BEFORE_SHA": before,
            "GH_TOKEN": "fixture-token-not-a-secret",
            "REPOSITORY": repository,
            "RUN_ID": run_id,
            "GH_STUB_LOG": str(case / "gh.log"),
            "GH_STUB_MODE": gh_mode,
            "GH_STUB_RESPONSE": str(case / "response.json"),
            "GH_STUB_JOBS": str(jobs),
            "GH_STUB_FAIL_EVENT": fail_event,
            "PYTHON_STUB_OUTPUT": python_output or "",
        }
        completed = subprocess.run(
            ["bash", "--noprofile", "--norc", "-eo", "pipefail", str(self.script_path)],
            cwd=repo, env=env, capture_output=True, text=True, timeout=300, check=False,
        )
        lines = output.read_text(encoding="utf-8").splitlines()
        gh_log = case / "gh.log"
        result: dict[str, object] = {
            "seed": seed,
            "code": completed.returncode,
            "stdout": completed.stdout,
            "stderr": completed.stderr,
            "outputs": lines,
            "base": lines[0].removeprefix("base=") if len(lines) == 2 else None,
            "covered": lines[1].removeprefix("covered=") if len(lines) == 2 else None,
            "gh_calls": gh_log.read_text(encoding="utf-8").splitlines() if gh_log.exists() else [],
            "leftovers": sorted(p.name for p in case.iterdir()),
        }
        self.assert_never_forced(result)
        return result

    def assert_never_forced(self, result: dict[str, object]) -> None:
        """Every run, whatever it chose: no force, no full build, one safe base."""
        context = self.describe(result)
        text = f"{result['stdout']}\n{result['outputs']}"
        self.assertNotIn("force", text.lower(), context)
        self.assertNotIn("full_build", text, context)
        if result["code"] == 0:
            self.assertEqual(len(result["outputs"]), 2, context)
            self.assertRegex(result["outputs"][0], r"\Abase=", context)
            self.assertRegex(result["outputs"][1], r"\Acovered=(true|false)\Z", context)
            self.assertTrue(SAFE_BASE.fullmatch(str(result["base"])), context)

    @staticmethod
    def describe(result: dict[str, object]) -> str:
        return (
            f"seed={result['seed']} code={result['code']} base={result['base']!r}\n"
            f"stdout:\n{result['stdout']}\nstderr:\n{result['stderr']}"
        )

    def assert_chose(self, result: dict[str, object], base: str) -> None:
        context = self.describe(result)
        self.assertEqual(result["code"], 0, context)
        self.assertEqual(result["base"], base, context)
        self.assertIn(f"Diff base: {base}", str(result["stdout"]), context)
        self.assertRegex(
            str(result["stdout"]),
            rf"Diff range: \d+ first-parent commits from {re.escape(base)} to HEAD",
            context,
        )

    def assert_catch_up(self, result: dict[str, object], base: str, length: int) -> None:
        self.assert_chose(result, base)
        context = self.describe(result)
        self.assertIn("Catch-up base: head of the newest successful main run with proven coverage", str(result["stdout"]), context)
        self.assertEqual(result["covered"], "true", context)
        self.assertIn(f"Diff range: {length} first-parent commits from {base} to HEAD", str(result["stdout"]), context)
        self.assertNotIn("::warning::", str(result["stdout"]), context)

    def assert_fell_back(self, result: dict[str, object], base: str, reason: str) -> None:
        self.assert_chose(result, base)
        context = self.describe(result)
        warnings = [line for line in str(result["stdout"]).splitlines() if line.startswith("::warning::")]
        self.assertEqual(len(warnings), 1, context)
        self.assertIn("main catch-up diff base not used: ", warnings[0], context)
        self.assertIn(reason, warnings[0], context)
        self.assertIn("Falling back to github.event.before, then HEAD~1.", warnings[0], context)
        self.assertNotIn("Catch-up base:", str(result["stdout"]), context)
        self.assertEqual(result["covered"], "false", context)

    def assert_tier_two(self, result: dict[str, object], base: str, reason: str) -> None:
        self.assert_chose(result, base)
        context = self.describe(result)
        warnings = [line for line in str(result["stdout"]).splitlines() if line.startswith("::warning::")]
        self.assertEqual(len(warnings), 1, context)
        self.assertIn("main proven catch-up base not used: ", warnings[0], context)
        self.assertIn(reason, warnings[0], context)
        self.assertIn("this run proves no coverage.", warnings[0], context)
        self.assertIn(
            "Catch-up base: head of the newest successful main push run (coverage not proven)",
            str(result["stdout"]), context,
        )
        self.assertEqual(result["covered"], "false", context)

    def list_calls(self, result: dict[str, object]) -> list[str]:
        return [call for call in result["gh_calls"] if "/runs?" in call]

    def jobs_calls(self, result: dict[str, object]) -> list[str]:
        return [call for call in result["gh_calls"] if "/jobs?" in call]

    def noise(self) -> list[dict]:
        """Runs a careless filter would pick: all newer, all ineligible."""
        newest = self.c(59)
        return [
            run(newest, 900, "cancelled"),
            run(newest, 916, "failure"),
            run(newest, 901, "timed_out"),
            run(newest, 902, "skipped"),
            run(newest, 903, "startup_failure"),
            run(newest, 904, "action_required"),
            run(newest, 905, None, status="in_progress"),
            run(newest, 906, event="pull_request"),
            run(newest, 907, event="schedule", marker="skipped"),
            run(newest, 908, event="workflow_dispatch", marker="skipped"),
            run(newest, 909, head_branch="feature"),
            run(newest, 910, path=".github/workflows/codeql.yml"),
            run(newest, 911, path=".github/workflows/ci.yml@refs/heads/main"),
            run(newest, 912, id=CURRENT_RUN_ID),
            run(newest, 913, run_number="914"),
            run(newest, 915, id="8000000915"),
            "not a run",
            None,
        ]

    # ── the catch-up base is chosen when it is valid ────────────────────

    def test_catch_up_base_is_the_newest_successful_run_and_covers_dropped_merges(self) -> None:
        # c55 succeeded; the runs for c56..c59 were dropped; this run is c60.
        runs = [run(self.c(50), 10), run(self.c(55), 11), run(self.c(57), 12, "cancelled")]
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_catch_up(result, self.c(55), 5)

    def test_choice_does_not_depend_on_the_order_of_the_page(self) -> None:
        conclusions = ("success", "failure", "cancelled")
        runs = [run(self.c(i), 100 + i, conclusions[i % 3]) for i in range(40, 60)]
        runs += self.noise()
        # Newest eligible: run_number 157 (i = 57, success); 158 failed, 159 was cancelled.
        for _ in range(12):
            result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
            self.assert_catch_up(result, self.c(57), 3)

    def test_failed_run_is_ignored_and_the_base_goes_back_to_the_last_success(self) -> None:
        # c50 was green; the run for c56 went red; c58's run was dropped.
        runs = [run(self.c(50), 10), run(self.c(56), 11, "failure"), run(self.c(58), 12, "cancelled")]
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_catch_up(result, self.c(50), 10)

    def test_red_streak_within_the_cap_keeps_everything_since_the_last_green_run(self) -> None:
        runs = [run(self.c(20), 20)] + [run(self.c(i), i, "failure") for i in range(21, 60)]
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_catch_up(result, self.c(20), 40)

    def test_red_streak_longer_than_the_cap_falls_back_with_the_warning(self) -> None:
        runs = [run(self.c(5), 5)] + [run(self.c(i), i, "failure") for i in range(6, 60)]
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_fell_back(
            result,
            self.c(59),
            f"the last proven main run, {self.c(5)}, is 55 first-parent commits behind HEAD, "
            f"over the cap of {CAP}; the 6-hourly scheduled Linux full build covers the remainder",
        )

    def test_ordinary_push_with_nothing_dropped_matches_event_before(self) -> None:
        result = self.execute(head=self.c(60), before=self.c(59), runs=[run(self.c(59), 20)])
        self.assert_catch_up(result, self.c(59), 1)

    def test_range_of_exactly_the_cap_is_accepted(self) -> None:
        result = self.execute(head=self.c(60), before=self.c(59), runs=[run(self.c(60 - CAP), 20)])
        self.assert_catch_up(result, self.c(60 - CAP), CAP)

    def test_api_request_is_the_narrow_read_with_the_job_token(self) -> None:
        result = self.execute(head=self.c(60), before=self.c(59), runs=[run(self.c(58), 20)])
        self.assert_catch_up(result, self.c(58), 2)
        context = self.describe(result)
        self.assertEqual(len(result["gh_calls"]), 4, context)
        *lists, jobs = result["gh_calls"]
        for call, event in zip(lists, ("push", "schedule", "workflow_dispatch")):
            self.assertTrue(call.startswith(f"api repos/{REPOSITORY}/actions/workflows/ci.yml/runs?"), context)
            query = call.split("?", 1)[1].split("|", 1)[0].split("&")
            for field in ("branch=main", f"event={event}", "status=success", "per_page=100"):
                self.assertIn(field, query, context)
        run_id = 8_000_000_020
        self.assertEqual(
            jobs, f"api repos/{REPOSITORY}/actions/runs/{run_id}/jobs?filter=latest&per_page=100|token=set", context
        )
        for one in result["gh_calls"]:
            self.assertNotIn("--paginate", one, context)
            self.assertNotIn("-X", one.split(), context)
            self.assertTrue(one.endswith("|token=set"), context)
        self.assertEqual(result["leftovers"], ["gh.log", "github_output", "jobs", "response.json"], context)

    # ── ineligible runs are ignored ─────────────────────────────────────

    def test_cancelled_and_other_unfinished_runs_are_ignored(self) -> None:
        runs = [run(self.c(52), 30)] + self.noise()
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_catch_up(result, self.c(52), 8)

    def test_only_cancelled_or_failed_runs_falls_back_to_event_before(self) -> None:
        runs = [run(self.c(i), i, ("cancelled", "failure")[i % 2]) for i in range(50, 60)]
        result = self.execute(head=self.c(60), before=self.c(58), runs=runs)
        self.assert_fell_back(result, self.c(58), "no successful main run with proven coverage was found (checked 0)")

    def test_current_run_is_excluded(self) -> None:
        runs = [run(self.c(51), 40), run(self.c(59), 41, id=CURRENT_RUN_ID)]
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_catch_up(result, self.c(51), 9)

    # ── a run that fell back is never a base (#22504) ───────────────────

    def test_fallback_run_is_skipped_for_an_older_proven_run(self) -> None:
        runs = [run(self.c(50), 10), run(self.c(58), 11, marker="skipped")]
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_catch_up(result, self.c(50), 10)
        self.assertEqual(len(self.jobs_calls(result)), 2, self.describe(result))

    def test_the_marker_alone_decides_negative_control(self) -> None:
        # The same page as above, but the newer run is proven: it must win.
        # If this and the test above ever agree, the marker is not being read.
        runs = [run(self.c(50), 10), run(self.c(58), 11, marker="success")]
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_catch_up(result, self.c(58), 2)

    def test_the_run_that_follows_a_fallback_reaches_past_it(self) -> None:
        # First run: the API is down, so it falls back and says covered=false.
        first = self.execute(head=self.c(58), before=self.c(57), gh_mode="fail")
        self.assertEqual(first["covered"], "false", self.describe(first))
        # It goes green. The marker step is skipped exactly when covered=false.
        marker = "success" if first["covered"] == "true" else "skipped"
        runs = [run(self.c(55), 10), run(self.c(58), 11, marker=marker)]
        second = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_catch_up(second, self.c(55), 5)

    def test_unknown_coverage_never_counts(self) -> None:
        for marker in (None, "skipped", "failure", "cancelled", "unreadable"):
            with self.subTest(marker=marker):
                runs = [run(self.c(50), 10), run(self.c(58), 11, marker=marker)]
                result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
                self.assert_catch_up(result, self.c(50), 10)

    def test_no_proven_run_uses_the_newest_successful_push_run(self) -> None:
        runs = [run(self.c(i), i, marker="skipped") for i in range(50, 57)]
        result = self.execute(head=self.c(60), before=self.c(58), runs=runs)
        self.assert_tier_two(
            result, self.c(56), "no successful main run with proven coverage was found (checked 7)"
        )

    def test_proven_run_over_the_cap_uses_the_newest_successful_push_run(self) -> None:
        runs = [run(self.c(5), 5), run(self.c(55), 55, marker="skipped")]
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_tier_two(result, self.c(55), f"the last proven main run, {self.c(5)}, is 55 first-parent")

    def test_proven_run_newer_than_this_push_falls_to_the_push_tier(self) -> None:
        runs = [run(self.c(58), 58, event="schedule"), run(self.c(50), 50, marker="skipped")]
        result = self.execute(head=self.c(60), before=self.c(55), runs=runs)
        self.assert_tier_two(result, self.c(50), "is not an ancestor of github.event.before")

    def test_only_push_runs_can_be_the_second_tier(self) -> None:
        for event in ("schedule", "workflow_dispatch"):
            with self.subTest(event=event):
                runs = [run(self.c(55), 55, event=event, marker="skipped")]
                result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
                self.assert_fell_back(result, self.c(59), "no successful main push run is on the newest page")

    def test_a_second_tier_run_cannot_anchor_a_later_one(self) -> None:
        first = self.execute(head=self.c(58), before=self.c(57), runs=[run(self.c(50), 10, marker="skipped")])
        self.assert_tier_two(first, self.c(50), "no successful main run with proven coverage")
        marker = "success" if first["covered"] == "true" else "skipped"
        runs = [run(self.c(40), 9), run(self.c(58), 11, marker=marker)]
        second = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_catch_up(second, self.c(40), 20)

    def test_range_is_never_narrower_than_the_newest_green_push_rule(self) -> None:
        # The rule on main before #22504: the newest green push head if it
        # passes the checks, else event.before. On push-only pages the base
        # chosen here must be that commit or an ancestor of it.
        def is_ancestor(old: str, new: str) -> bool:
            return subprocess.run(
                ["git", "merge-base", "--is-ancestor", old, new],
                cwd=self.work, env=self.git_env, capture_output=True, check=False,
            ).returncode == 0

        cases = {
            "nothing proven": [(30, "skipped"), (55, "skipped")],
            "older run proven": [(40, "success"), (55, "skipped")],
            "proven over the cap": [(5, "success"), (55, "skipped")],
            "newest proven": [(40, "success"), (55, "success")],
            "unreadable": [(30, "unreadable"), (55, "unreadable")],
        }
        for name, page in cases.items():
            with self.subTest(name=name):
                runs = [run(self.c(i), i, marker=marker) for i, marker in page]
                result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
                self.assertTrue(is_ancestor(str(result["base"]), self.c(55)), self.describe(result))
        # Negative control: skipping straight to event.before would be narrower.
        self.assertFalse(is_ancestor(self.c(59), self.c(55)))

    def test_one_failing_list_request_does_not_lose_the_others(self) -> None:
        runs = [run(self.c(40), 40, event="schedule"), run(self.c(55), 55, marker="skipped")]
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs, fail_event="push")
        self.assert_catch_up(result, self.c(40), 20)
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs, fail_event="schedule")
        self.assert_tier_two(result, self.c(55), "no successful main run with proven coverage")
        self.assertEqual(len(self.list_calls(result)), 3, self.describe(result))

    def test_full_build_run_restarts_the_chain(self) -> None:
        for event in ("schedule", "workflow_dispatch"):
            with self.subTest(event=event):
                runs = [run(self.c(55), 10, event=event), run(self.c(58), 11, marker="skipped")]
                result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
                self.assert_catch_up(result, self.c(55), 5)

    def test_lookups_are_bounded(self) -> None:
        runs = [run(self.c(i), i, marker="skipped") for i in range(11, 60)]
        runs.append(run(self.c(10), 1))
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_tier_two(result, self.c(59), f"(checked {MAX_LOOKUPS})")
        self.assertEqual(len(self.jobs_calls(result)), MAX_LOOKUPS, self.describe(result))

    def test_three_failed_lookups_in_a_row_stop_the_walk(self) -> None:
        runs = [run(self.c(i), i, marker="unreadable") for i in range(50, 60)]
        result = self.execute(head=self.c(60), before=self.c(59), runs=runs)
        self.assert_tier_two(result, self.c(59), "(checked 3)")
        self.assertEqual(len(self.jobs_calls(result)), 3, self.describe(result))

    def test_marker_step_matches_the_reader_and_runs_only_when_coverage_is_proven(self) -> None:
        self.assertIn(f'COVERAGE_STEP="{MARKER_NAME}"', self.script)
        self.assertIn(f"MAX_LOOKUPS={MAX_LOOKUPS}\n", self.script)
        marker = step_source(self.ci, MARKER_NAME)
        self.assertIn(
            "        if: github.ref == 'refs/heads/main' && "
            "(steps.diff-base.outputs.covered == 'true' || steps.detect-main.outputs.full_build == 'true')\n",
            marker,
        )
        self.assertNotIn("continue-on-error", marker)
        # It reads detect-main's verdict, so it must come after that step.
        self.assertLess(self.ci.index("- name: Check if main branch\n"), self.ci.index(f"- name: {MARKER_NAME}\n"))
        # The reader looks for the job by the id the API shows as its name.
        detect = self.ci.split("\n  detect:\n", 1)[1].split("\n    steps:\n", 1)[0]
        self.assertNotRegex(detect, r"(?m)^    name:")

    # ── an untrusted candidate is rejected ──────────────────────────────

    def test_non_ancestor_is_rejected(self) -> None:
        result = self.execute(head=self.c(60), before=self.c(59), runs=[run(self.side, 50)])
        self.assert_fell_back(result, self.c(59), f"catch-up base {self.side} is not an ancestor of HEAD")

    def test_descendant_of_event_before_is_rejected_so_the_range_never_narrows(self) -> None:
        # c58 is newer than this push's own base, c55: using it would skip c56..c58.
        result = self.execute(head=self.c(60), before=self.c(55), runs=[run(self.c(58), 50)])
        self.assert_fell_back(result, self.c(55), "is not an ancestor of github.event.before")

    def test_head_itself_is_rejected(self) -> None:
        result = self.execute(head=self.c(60), before=ZEROS, runs=[run(self.c(60), 50)])
        self.assert_fell_back(result, "HEAD~1", f"catch-up base {self.c(60)} is HEAD itself")

    def test_malformed_shas_are_rejected_and_never_echoed(self) -> None:
        good = self.c(55)
        hostile = [
            good.upper(),
            good[:39],
            good + "0",
            good + "0" * 24,  # a SHA-256 shaped value
            f"{good}\n::error::injected",
            f"{good}\u0000",  # bash would silently drop the NUL
            f" {good}",
            "HEAD~40",
            "--force",
            f"origin/main;{good}",
            1234,
            None,
            [good],
        ]
        for value in hostile:
            with self.subTest(value=value):
                result = self.execute(head=self.c(60), before=self.c(59), runs=[run(value, 60)])
                self.assert_fell_back(result, self.c(59), "has a malformed head SHA")
                self.assertNotIn("injected", str(result["stdout"]))

    def test_shell_regex_rejects_a_hostile_reader_output_on_its_own(self) -> None:
        good = self.c(55)
        for value in (good.upper(), good[:39], f"{good}\n{good}", f"{good}x", "../x", "malformed"):
            with self.subTest(value=value):
                result = self.execute(head=self.c(60), before=self.c(59), python_output=value)
                self.assert_fell_back(result, self.c(59), "has a malformed head SHA")
                self.assertNotIn("\n" + good + "\n", "\n" + str(result["stdout"]) + "\n")

    def test_missing_commit_is_fetched_once_then_checked_like_any_other(self) -> None:
        # Fetchable from origin: the bounded fetch brings it in, and the
        # ancestry guard (not the availability guard) is what rejects it.
        result = self.execute(head=self.c(60), before=self.c(59), runs=[run(self.origin_only, 70)])
        self.assert_fell_back(result, self.c(59), f"catch-up base {self.origin_only} is not an ancestor of HEAD")

    def test_commit_missing_everywhere_is_rejected(self) -> None:
        absent = "1" * 40
        result = self.execute(head=self.c(60), before=self.c(59), runs=[run(absent, 70)])
        self.assert_fell_back(result, self.c(59), f"catch-up base {absent} is not available locally")

    def test_candidate_the_build_tool_could_not_diff_is_rejected(self) -> None:
        _, middle, head = self.torn_commits
        result = self.execute(repo=self.torn, head=head, before=ZEROS, runs=[run(middle, 75)])
        self.assert_fell_back(result, "HEAD~1", f"catch-up base {middle} cannot be diffed against HEAD without fetching")

    def test_malformed_repository_or_run_id_skip_the_api(self) -> None:
        for field, value in (("repository", "owner/repo/../x"), ("repository", "owner"), ("run_id", "12a"), ("run_id", "")):
            with self.subTest(field=field, value=value):
                result = self.execute(
                    head=self.c(60), before=self.c(59), runs=[run(self.c(55), 80)], **{field: value}
                )
                self.assert_fell_back(result, self.c(59), "the repository or run id is not well formed")
                self.assertEqual(result["gh_calls"], [])

    # ── API failures fall back to event.before, then HEAD~1 ─────────────

    def test_api_failure_falls_back_to_event_before(self) -> None:
        result = self.execute(head=self.c(60), before=self.c(57), gh_mode="fail")
        self.assert_fell_back(result, self.c(57), "the Actions API request for successful main runs failed")
        self.assertEqual(result["leftovers"], ["gh.log", "github_output", "jobs", "response.json"])

    def test_unreadable_api_responses_fall_back(self) -> None:
        for response in ("", "<html>rate limited</html>", "[]", '{"workflow_runs": {}}', '{"message": "Not Found"}', "null"):
            with self.subTest(response=response):
                result = self.execute(head=self.c(60), before=self.c(57), response=response)
                self.assert_fell_back(result, self.c(57), "the Actions API response could not be read")

    def test_empty_run_list_falls_back(self) -> None:
        result = self.execute(head=self.c(60), before=self.c(57), runs=[])
        self.assert_fell_back(result, self.c(57), "no successful main run with proven coverage was found")

    def test_api_failure_with_unusable_event_before_falls_back_to_head_parent(self) -> None:
        for before in ("", ZEROS, "2" * 40, self.c(57).upper()):
            with self.subTest(before=before):
                result = self.execute(head=self.c(60), before=before, gh_mode="fail")
                self.assert_fell_back(result, "HEAD~1", "the Actions API request")

    # ── a range over the cap falls back, never to a full build ──────────

    def test_range_over_the_cap_falls_back_and_names_the_scheduled_full_build(self) -> None:
        result = self.execute(head=self.c(60), before=self.c(59), runs=[run(self.c(60 - CAP - 1), 90)])
        self.assert_fell_back(
            result,
            self.c(59),
            f"is {CAP + 1} first-parent commits behind HEAD, over the cap of {CAP}; "
            "the 6-hourly scheduled Linux full build covers the remainder",
        )
        result = self.execute(head=self.c(60), before=self.c(59), runs=[run(self.c(0), 91)])
        self.assert_fell_back(result, self.c(59), "60 first-parent commits behind HEAD, over the cap of 50")

    # ── other events keep their old behaviour ───────────────────────────

    def test_pull_request_path_is_unchanged_and_never_calls_the_api(self) -> None:
        result = self.execute(
            head=self.c(60), event="pull_request", ref="refs/pull/1/merge", pr_base_ref="main",
            before=self.c(1), runs=[run(self.c(55), 99)],
        )
        self.assertEqual(result["code"], 0, self.describe(result))
        self.assertEqual(result["base"], "origin/main", self.describe(result))
        self.assertEqual(result["gh_calls"], [])
        self.assertEqual(str(result["stdout"]).splitlines(), ["Diff base: origin/main"])

        result = self.execute(
            head=self.c(60), event="pull_request", ref="refs/pull/1/merge",
            pr_base_ref="main$(touch pwned)", runs=[run(self.c(55), 99)],
        )
        self.assertEqual(result["code"], 1, self.describe(result))
        self.assertEqual(result["outputs"], [])
        self.assertIn("::error::Unsafe base ref value:", str(result["stdout"]))
        self.assertFalse((self.work / "pwned").exists())
        self.assertEqual(result["gh_calls"], [])

    def test_scheduled_and_dispatched_main_runs_keep_head_parent(self) -> None:
        for event in ("schedule", "workflow_dispatch"):
            with self.subTest(event=event):
                result = self.execute(head=self.c(60), event=event, runs=[run(self.c(55), 99)])
                self.assertEqual(result["code"], 0, self.describe(result))
                self.assertEqual(result["base"], "HEAD~1", self.describe(result))
                self.assertEqual(result["covered"], "false", self.describe(result))
                self.assertEqual(result["gh_calls"], [])
                self.assertNotIn("::warning::", str(result["stdout"]))

    # ── the workflow wiring around the script ───────────────────────────

    def test_untrusted_values_reach_the_script_only_through_env(self) -> None:
        self.assertNotIn("${{", self.script)
        self.assertIn("shell: bash", self.step)
        for line in (
            "GH_TOKEN: ${{ github.token }}",
            "REPOSITORY: ${{ github.repository }}",
            "RUN_ID: ${{ github.run_id }}",
            "BEFORE_SHA: ${{ github.event.before }}",
        ):
            self.assertIn(f"          {line}\n", self.step)
        # The only outputs are the base and whether it proves coverage; no
        # path writes a force or full-build flag.
        self.assertEqual(
            [line.strip() for line in self.script.splitlines() if "GITHUB_OUTPUT" in line],
            ['echo "base=$BASE" >> "$GITHUB_OUTPUT"', 'echo "covered=$COVERED" >> "$GITHUB_OUTPUT"'],
        )
        self.assertNotRegex(self.script, r"(?i)-force\b|full_build|shard")
        # The fetch is bounded and is the workflow's, not the build tool's.
        self.assertIn('timeout 120 git fetch --no-tags --no-recurse-submodules --quiet origin "$1"', self.script)
        self.assertIn("timeout 60 gh api ", self.script)

    def test_only_the_detect_job_gains_read_only_actions_access(self) -> None:
        header = self.ci.split("\njobs:\n", 1)[0]
        self.assertIn("\npermissions:\n  contents: read\n\n", header)
        self.assertNotIn("actions:", header.split("\npermissions:\n", 1)[1].split("\n\n", 1)[0])
        detect = self.ci.split("\n  detect:\n", 1)[1].split("\n    outputs:\n", 1)[0]
        permissions = detect.split("    permissions:\n", 1)[1]
        granted = [line.strip() for line in permissions.splitlines() if line.strip() and not line.strip().startswith("#")]
        self.assertEqual(granted, ["contents: read", "actions: read"])
        self.assertNotRegex(self.ci, r"(?m)^\s+actions: write\b")

    def test_the_header_no_longer_claims_main_pushes_run_a_forced_build(self) -> None:
        header = self.ci.split("\nname: CI\n", 1)[0]
        self.assertNotIn("full forced build", header)
        main = header.split("# - Main pushes:", 1)[1].split("\n# - PRs", 1)[0]
        self.assertIn("newest successful main run with proven coverage", " ".join(main.replace("#", " ").split()))
        self.assertIn("never a forced full build", " ".join(main.replace("#", " ").split()))


if __name__ == "__main__":
    unittest.main()
