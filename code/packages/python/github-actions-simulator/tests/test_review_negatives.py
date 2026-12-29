"""Negative controls: things that look safe to a careless reader and are not.

Each one was accepted, or could stall the reader, before it was fixed.  The
workflow is :data:`conftest.GOOD` with one change, and the model must answer
"unresolved": never a pass, never a proof.
"""

import pytest
import yaml
from coding_adventures_sat_solver import Solver
from conftest import GOOD

from coding_adventures_github_actions_simulator import load_workflow
from coding_adventures_github_actions_simulator.cdcl import CdclSolver
from coding_adventures_github_actions_simulator.recognise import (
    command_hash,
    inline_publisher,
    is_rerun_check,
    looks_like_publisher,
)
from coding_adventures_github_actions_simulator.sat import prove

SOLVER = CdclSolver(Solver)
PUSH = "git push --force origin HEAD:main"


def variant(change):
    """GOOD after ``change(document, publish_job, publish_step)``."""
    document = yaml.safe_load(GOOD)
    document["on"] = document.pop(True)
    job = document["jobs"]["publish"]
    change(document, job, job["steps"][-1])
    return load_workflow(yaml.safe_dump(document, sort_keys=False, width=10_000))


def refused(workflow):
    assert workflow.unresolved, "accepted as understood"
    assert prove(workflow, "I4", SOLVER).status == "unresolved"


def test_the_unchanged_document_is_understood():
    assert variant(lambda *_: None).unresolved == ()


# ── what bash calls a line ──────────────────────────────────────────────

# Each hides a command from a reader that splits, strips or joins unlike bash.
NOT_WHAT_BASH_READS = {
    "a comment ending in a backslash": "# note \\\n" + PUSH + "\n{run}",
    "a trailing comment ending in a backslash": "true # note \\\n{run}",
    "form feed": "{run}\x0c#; " + PUSH,
    "vertical tab": "{run}\x0b#; " + PUSH,
    "file separator": "{run}\x1c#; " + PUSH,
    "group separator": "{run}\x1d#; " + PUSH,
    "record separator": "{run}\x1e#; " + PUSH,
    "next line": "{run}\x85#; " + PUSH,
    "line separator": "{run}\u2028#; " + PUSH,
    "paragraph separator": "{run}\u2029#; " + PUSH,
    "no-break space": "\xa0{run}",
    "carriage return": "{run}\r",
    "null": "{run}\x00",
    "a blank line after a backslash": "{run} \\\n\n",
    "a comment line after a backslash": "{run} \\\n# more\n",
    "a final backslash before a blank": "{run} \\ ",
}


@pytest.mark.parametrize("shape", NOT_WHAT_BASH_READS)
def test_a_script_bash_reads_differently_is_unresolved(shape):
    def change(document, job, step):
        step["run"] = NOT_WHAT_BASH_READS[shape].format(run=step["run"])

    refused(variant(change))


@pytest.mark.parametrize("shape", NOT_WHAT_BASH_READS)
def test_the_hash_pin_and_the_rerun_check_read_as_bash_does(shape):
    script = "set -euo pipefail\ngit push origin HEAD:gh-pages"
    env = {"GH_TOKEN": "${{ secrets.GITHUB_TOKEN }}", "DESTINATION_DIR": "app"}
    pinned = command_hash(script)
    assert inline_publisher(script, env, pinned)
    changed = NOT_WHAT_BASH_READS[shape].format(run=script)
    assert inline_publisher(changed, env, pinned) is None

    check = (
        "set -euo pipefail\n"
        'tip="$(git ls-remote origin refs/heads/main | cut -f1)"\n'
        'if [ "$tip" != "$RUN_SHA" ]; then\n'
        'echo "stale"\nexit 1\nfi'
    )
    sha = {"RUN_SHA": "${{ github.sha }}"}
    assert is_rerun_check(check, sha)
    assert not is_rerun_check(NOT_WHAT_BASH_READS[shape].format(run=check), sha)


# ── what the publishing job may write ───────────────────────────────────

FETCH = "actions/download-artifact@v8"


@pytest.mark.parametrize(
    "path",
    ["code/scripts", "code", ".", "./code//scripts", "code/scripts/x", "..", None],
)
def test_a_download_over_the_publisher_is_unresolved(path):
    def change(document, job, step):
        inputs = {"name": "site"} if path is None else {"name": "site", "path": path}
        job["steps"].insert(-1, {"uses": FETCH, "with": inputs})

    refused(variant(change))


@pytest.mark.parametrize(
    "inputs",
    [
        {},
        {"path": "code"},
        {"sparse-checkout": "code/scripts", "repository": "someone/else"},
        {"sparse-checkout": "code/scripts", "ref": "a-branch"},
    ],
)
def test_another_checkout_over_the_publisher_is_unresolved(inputs):
    def change(document, job, step):
        with_ = {"persist-credentials": False, **inputs}
        job["steps"].insert(-1, {"uses": "actions/checkout@v7", "with": with_})

    refused(variant(change))


# ── environment ─────────────────────────────────────────────────────────


@pytest.mark.parametrize(
    "name", ["BASH_ENV", "PYTHONPATH", "GIT_DIR", "LD_PRELOAD", "HARMLESS"]
)
@pytest.mark.parametrize("where", ["workflow", "job", "step", "another step"])
def test_env_the_publisher_does_not_ask_for_is_unresolved(name, where):
    def change(document, job, step):
        target = {
            "workflow": document,
            "job": job,
            "step": step,
            "another step": job["steps"][0],
        }[where]
        target.setdefault("env", {})[name] = "site/x"

    refused(variant(change))


# ── a hostile script is read in linear time ─────────────────────────────


@pytest.mark.parametrize("words", [1_000, 10_000])
def test_looking_for_a_push_scans_each_line_a_bounded_number_of_times(words):
    calls = []

    def search(pattern, line, position=0):
        calls.append(len(line) - position)
        return pattern.search(line, position)

    script = "\n".join(["git " * words, "nothing", "git status"])
    assert not looks_like_publisher(script, search)
    # At most two passes over each line: one for `git`, one for `push` after it.
    assert len(calls) <= 2 * 3
    assert sum(calls) <= 2 * len(script)


@pytest.mark.parametrize(
    ("script", "found"),
    [
        ("git -C x push", True),
        ("git \\\n  push", True),
        ("gi\\\nt pu\\\nsh", True),
        ("push then git", False),
        ("legit pushy", False),
    ],
)
def test_what_counts_as_a_push(script, found):
    assert looks_like_publisher(script) is found
