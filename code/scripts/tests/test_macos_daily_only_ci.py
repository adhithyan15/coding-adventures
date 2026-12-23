"""No pull request and no main push may wait on a GitHub-hosted macOS runner.

Hosted macOS runners are scarce. In the week before this test was written,
81 macOS jobs ran for pull requests: 47 were cancelled after queueing for
five minutes to five and a half hours without ever getting a runner, and the
29 that passed had waited a median of about 1h40m. Every one of them held a
pull request (and, through the required gates, the merge queue) the whole
time, while producing almost no evidence.

So macOS runs only where nobody is waiting on it:

    event                          macOS?   why
    -----------------------------  -------  -------------------------------
    pull_request / merge_group     never    would hold the PR for hours
    push to a branch (main)        never    would hold main's status
    schedule (daily)               yes      catches a macOS-only regression
                                            up to a day later; fix forward
    workflow_dispatch              yes      someone asked for it explicitly
    release / tag push             yes      a release must ship macOS bits

This test reads every workflow and fails when a job that can land on a macOS
runner is reachable from a change-driven event (pull request, merge queue or
branch push) without one of the recognised daily-only guards:

  * a job-level ``if:`` that admits only ``schedule`` and/or
    ``workflow_dispatch``; or
  * macOS appearing only inside a two-armed matrix expression,
    ``${{ fromJSON(<daily condition> && '<with macOS>' || '<without>') }}``,
    whose condition is a recognised daily one and whose fallback arm has no
    macOS.

The CI planner in ci.yml builds its matrix at run time, so its rows are not
visible here; test_c_bounded_json_windows_ci.py runs that planner and checks
that no pull request gets a ``macos-latest`` row.
"""

from __future__ import annotations

import itertools
import re
import unittest
from pathlib import Path

import yaml


WORKFLOWS = Path(__file__).resolve().parents[3] / ".github" / "workflows"

# Events where someone (a PR author, the merge queue, main's status) waits on
# the result. A `push` that names only tags is a release, not a change.
CHANGE_EVENTS = {"pull_request", "pull_request_target", "merge_group"}

# The conditions that mean "only when nobody is waiting".
DAILY_CONDITIONS = {
    "github.event_name == 'schedule' || github.event_name == 'workflow_dispatch'",
    "github.event_name == 'workflow_dispatch'",
    "github.event_name == 'schedule'",
    # ci.yml's daily cross-OS full build (cron 00:00 UTC, or a dispatch).
    "needs.detect.outputs.cross_os_full == 'true'",
}

GUARDED_MATRIX = re.compile(
    r"^\$\{\{\s*fromJSON\((?P<cond>.+?)\s*&&\s*'(?P<daily>[^']*)'\s*\|\|\s*'(?P<other>[^']*)'\)\s*\}\}$",
    re.DOTALL,
)


def _strip_parens(text: str) -> str:
    text = " ".join(text.split())
    while text.startswith("(") and text.endswith(")"):
        text = text[1:-1].strip()
    return text


def _triggers(workflow: dict) -> dict:
    # PyYAML reads the bare key `on` as the boolean True.
    on = workflow.get(True, workflow.get("on"))
    if isinstance(on, str):
        return {on: None}
    if isinstance(on, list):
        return {name: None for name in on}
    return on or {}


def change_driven(workflow: dict) -> bool:
    triggers = _triggers(workflow)
    if CHANGE_EVENTS & set(triggers):
        return True
    push = triggers.get("push", False)
    if push is False:
        return False
    if not isinstance(push, dict):
        return True  # a bare `push:` fires on every branch
    return "branches" in push or "branches-ignore" in push or "tags" not in push


def _strings(value) -> list[str]:
    if isinstance(value, str):
        return [value]
    if isinstance(value, dict):
        return [s for item in value.values() for s in _strings(item)]
    if isinstance(value, list):
        return [s for item in value for s in _strings(item)]
    return []


def unguarded_macos(job: dict) -> list[str]:
    """Return the places where this job can reach macOS on a change event."""
    if _strip_parens(str(job.get("if", ""))) in DAILY_CONDITIONS:
        return []
    strategy = job.get("strategy") if isinstance(job.get("strategy"), dict) else {}
    problems = []
    for text in _strings(job.get("runs-on", "")) + _strings(strategy.get("matrix", {})):
        if "macos" not in text.lower():
            continue
        guarded = GUARDED_MATRIX.match(text.strip())
        if (
            guarded
            and _strip_parens(guarded["cond"]) in DAILY_CONDITIONS
            and "macos" in guarded["daily"].lower()
            and "macos" not in guarded["other"].lower()
        ):
            continue
        problems.append(" ".join(text.split())[:160])
    return problems


def violations(text: str) -> list[str]:
    workflow = yaml.safe_load(text) or {}
    if not change_driven(workflow):
        return []
    found = []
    for name, job in (workflow.get("jobs") or {}).items():
        for where in unguarded_macos(job or {}):
            found.append(f"{name}: {where}")
    return found


class NoChangeDrivenMacOSTests(unittest.TestCase):
    def test_no_workflow_puts_a_change_on_a_macos_runner(self) -> None:
        files = sorted(WORKFLOWS.glob("*.yml")) + sorted(WORKFLOWS.glob("*.yaml"))
        self.assertGreater(len(files), 10)
        for path in files:
            with self.subTest(workflow=path.name):
                self.assertEqual(violations(path.read_text(encoding="utf-8")), [])

    def test_the_known_macos_lanes_are_still_there_off_the_pr_path(self) -> None:
        # Moving macOS off the PR path must not delete it. Each of these still
        # names a macOS runner somewhere -- daily, on demand, or for a release.
        for name in (
            "ci.yml",
            "build-swift.yml",
            "human-languages-books-macos.yml",
            "matrix-rust-napi.yml",
            "matrix-rust-python.yml",
            "release-engram.yml",
            "release-task-app.yml",
            "codeql.yml",
            "publish.yml",
        ):
            with self.subTest(workflow=name):
                self.assertIn("macos", (WORKFLOWS / name).read_text(encoding="utf-8"))

    def test_python_binding_macos_job_mirrors_the_pull_request_job(self) -> None:
        workflow = yaml.safe_load(
            (WORKFLOWS / "matrix-rust-python.yml").read_text(encoding="utf-8")
        )
        pr_job = workflow["jobs"]["build-smoke"]
        mac_job = workflow["jobs"]["build-smoke-macos"]
        self.assertEqual(mac_job["steps"], pr_job["steps"])
        self.assertEqual(mac_job["defaults"], pr_job["defaults"])
        self.assertEqual(
            {row["os"] for row in mac_job["strategy"]["matrix"]["include"]},
            {"macos-latest"},
        )
        self.assertNotIn(
            "macos-latest",
            {row["os"] for row in pr_job["strategy"]["matrix"]["include"]},
        )
        # Same three CPython minors on macOS as on the PR job's other OSes.
        minors = lambda job: sorted(  # noqa: E731
            row["python-version"].rsplit(".", 1)[0]
            for row in job["strategy"]["matrix"]["include"]
        )
        self.assertEqual(minors(mac_job), ["3.10", "3.11", "3.12"])
        self.assertEqual(sorted(set(minors(pr_job))), ["3.10", "3.11", "3.12"])


class CheckerNegativeControls(unittest.TestCase):
    """The checker must catch the shapes it exists to catch."""

    PR = "on:\n  pull_request:\n    branches: [main]\njobs:\n"

    def test_flags_a_literal_macos_runner_on_a_pull_request(self) -> None:
        text = self.PR + "  a:\n    runs-on: macos-latest\n    steps: []\n"
        self.assertEqual(len(violations(text)), 1)

    def test_flags_a_macos_matrix_row_on_a_main_push(self) -> None:
        text = (
            "on:\n  push:\n    branches: [main]\njobs:\n  a:\n"
            "    runs-on: ${{ matrix.os }}\n    strategy:\n      matrix:\n"
            "        os: [ubuntu-latest, macos-latest]\n    steps: []\n"
        )
        self.assertEqual(len(violations(text)), 1)

    def test_flags_a_guard_whose_fallback_still_has_macos(self) -> None:
        text = self.PR + (
            "  a:\n    runs-on: ${{ matrix.os }}\n    strategy:\n      matrix:\n"
            "        os: ${{ fromJSON(github.event_name == 'schedule' && "
            "'[\"macos-latest\"]' || '[\"macos-latest\"]') }}\n    steps: []\n"
        )
        self.assertEqual(len(violations(text)), 1)

    def test_flags_a_guard_on_an_unrecognised_condition(self) -> None:
        text = self.PR + (
            "  a:\n    runs-on: ${{ matrix.os }}\n    strategy:\n      matrix:\n"
            "        os: ${{ fromJSON(github.event_name == 'pull_request' && "
            "'[\"macos-latest\"]' || '[\"ubuntu-latest\"]') }}\n    steps: []\n"
        )
        self.assertEqual(len(violations(text)), 1)

    def test_flags_a_job_if_that_still_admits_pull_requests(self) -> None:
        text = self.PR + (
            "  a:\n    if: github.event_name != 'push'\n"
            "    runs-on: macos-latest\n    steps: []\n"
        )
        self.assertEqual(len(violations(text)), 1)

    def test_flags_a_bare_push_and_a_list_trigger(self) -> None:
        job = "jobs:\n  a:\n    runs-on: macos-15\n    steps: []\n"
        self.assertEqual(len(violations("on: push\n" + job)), 1)
        self.assertEqual(len(violations("on: [schedule, pull_request]\n" + job)), 1)

    def test_accepts_the_daily_only_shapes(self) -> None:
        daily = "on:\n  schedule:\n    - cron: '0 0 * * *'\n  workflow_dispatch:\njobs:\n"
        tag = "on:\n  push:\n    tags: ['v*']\njobs:\n"
        mac = "  a:\n    runs-on: macos-latest\n    steps: []\n"
        guarded_job = self.PR + (
            "  a:\n    if: github.event_name == 'schedule' || "
            "github.event_name == 'workflow_dispatch'\n"
            "    runs-on: macos-latest\n    steps: []\n"
        )
        guarded_matrix = self.PR + (
            "  a:\n    runs-on: ${{ matrix.os }}\n    strategy:\n      matrix:\n"
            "        os: ${{ fromJSON((github.event_name == 'schedule' || "
            "github.event_name == 'workflow_dispatch') && "
            "'[\"ubuntu-latest\", \"macos-latest\"]' || '[\"ubuntu-latest\"]') }}\n"
            "    steps: []\n"
        )
        for text in (daily + mac, tag + mac, guarded_job, guarded_matrix):
            with self.subTest(text=text):
                self.assertEqual(violations(text), [])

    def test_every_change_event_is_covered(self) -> None:
        for event, extra in itertools.product(sorted(CHANGE_EVENTS), ("", "  workflow_dispatch:\n")):
            text = f"on:\n  {event}:\n{extra}jobs:\n  a:\n    runs-on: macos-latest\n    steps: []\n"
            with self.subTest(event=event, extra=bool(extra)):
                self.assertEqual(len(violations(text)), 1)


if __name__ == "__main__":
    unittest.main()
