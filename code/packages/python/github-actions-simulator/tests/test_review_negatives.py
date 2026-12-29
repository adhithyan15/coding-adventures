"""Negative controls: things that look safe to a careless reader and are not.

Each one was accepted, or could stall the reader, before it was fixed.  The
workflow is :data:`conftest.GOOD` with one change, and the model must answer
"unresolved": never a pass, never a proof.
"""

import os
import random
import shutil
import subprocess

import pytest
import yaml
from coding_adventures_sat_solver import Solver
from conftest import GOOD

from coding_adventures_github_actions_simulator import load_workflow
from coding_adventures_github_actions_simulator.cdcl import CdclSolver
from coding_adventures_github_actions_simulator.model import (
    exits_on_rerun,
    only_exits_non_zero,
)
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


# ── action inputs are read as the action reads them ─────────────────────

# `@actions/core` getInput trims, and a YAML null arrives as the empty string,
# which every action treats as unset: the workspace, for `path`.
SPELLINGS = {
    "trailing space": "code/scripts ",
    "block scalar": "code/scripts\n",
    "leading space": " code/scripts",
    "spaced dot": " .",
    "null": None,
    "byte order mark": "\ufeffcode/scripts",
}


@pytest.mark.parametrize("action", ["download", "checkout"])
@pytest.mark.parametrize("key", ["path", "Path"])
@pytest.mark.parametrize("spelling", SPELLINGS)
def test_every_spelling_of_a_path_over_the_publisher(action, key, spelling):
    def change(document, job, step):
        inputs = {key: SPELLINGS[spelling]}
        if action == "download":
            job["steps"].insert(-1, {"uses": FETCH, "with": {"name": "site", **inputs}})
        else:
            inputs["persist-credentials"] = False
            job["steps"].insert(-1, {"uses": "actions/checkout@v7", "with": inputs})

    refused(variant(change))


@pytest.mark.parametrize("path", [None, "", " \n"])
def test_an_unset_download_path_is_the_workspace(path):
    workflow = variant(
        lambda d, job, s: job["steps"].insert(
            -1, {"uses": FETCH, "with": {"name": "site", "path": path}}
        )
    )
    step = workflow.job("publish").steps[-2]
    assert step.input("path", ".") == "."


@pytest.mark.parametrize(
    ("value", "read"),
    [(None, ""), (True, "true"), (7, "7"), (7.0, "7"), (1.5, "1.5"), (" a\n", "a")],
)
def test_inputs_are_converted_as_the_runner_does(value, read):
    workflow = variant(lambda d, j, s: j["steps"][0]["with"].update(extra=value))
    assert dict(workflow.job("publish").steps[0].inputs)["extra"] == read


@pytest.mark.parametrize("value", [["a"], {"a": "b"}])
def test_an_input_that_is_not_a_scalar_is_unresolved(value):
    refused(variant(lambda d, j, s: j["steps"][0]["with"].update(extra=value)))


def test_one_input_spelled_twice_is_unresolved():
    refused(variant(lambda d, j, s: j["steps"][0]["with"].update(Path="elsewhere")))


def test_a_null_env_value_is_empty():
    workflow = variant(lambda d, j, s: s["env"].update(EXTRA=None))
    assert dict(workflow.job("publish").steps[-1].env)["EXTRA"] == ""


# ── a guard must fail in bash ───────────────────────────────────────────

RERUN = 'if [ "${{ github.run_attempt }}" != "1" ]; then %s; fi'
SUCCEEDS = {
    "exit 0": "exit 0",
    "exit 256": "exit 256",
    "exit 512": "exit 512",
    "exit 1000": "exit 1000",
    "exit in a comment after echo": "echo #; exit 1",
    "exit in a comment after words": "echo stale #; exit 1",
    "exit in a comment after &&": "echo #&& exit 1",
    "exit in a comment after ;": "echo a;# exit 1",
    "a comment line": "echo a\n# exit 1",
    "no exit": "exit",
}


@pytest.mark.parametrize("script", SUCCEEDS.values(), ids=SUCCEEDS)
def test_a_script_that_can_succeed_is_not_a_guard(script):
    assert not only_exits_non_zero(script)
    assert not exits_on_rerun(RERUN % script)


@pytest.mark.parametrize(
    "script",
    # A whole-line comment leaves a plain `echo`: an ordinary step, no guard.
    [v for k, v in SUCCEEDS.items() if k not in ("no exit", "a comment line")]
    + [RERUN % "exit 256"],
)
def test_a_guard_that_is_not_understood_is_unresolved(script):
    refused(variant(lambda d, j, s: j["steps"].insert(0, {"run": script})))


@pytest.mark.parametrize(
    "script",
    [
        "exit 1",
        "exit 255",
        "echo a; exit 1",
        "echo a#; exit 1",
        'echo "# not a comment; exit 0" && exit 3',
        "echo one\necho two;\nexit 2  # why",
    ],
)
def test_real_guards_are_still_recognised(script):
    assert only_exits_non_zero(script)


ATOMS = (
    "echo", " ", " ", "a", "#", ";", "&&", '"', "exit", "1", "0", "256",
    "\\", "\n", "*", "{", "}", "x", "\t", "'", "&", "!", "~",
)  # fmt: skip
ENDINGS = ("; exit 1", "\nexit 1", "&& exit 1", " exit 1", "")
MOST_RUNS = 700


@pytest.mark.skipif(os.name != "posix" or not shutil.which("bash"), reason="needs bash")
def test_no_accepted_guard_succeeds_in_real_bash(tmp_path):
    """Random scripts; each one accepted as a guard must fail when run.

    The words hold no redirection, expansion or command but `echo` and `exit`
    (anything else is refused), and bash gets an empty directory and a bare
    environment.  Both the number of runs and each run are capped.
    """
    pick = random.Random(1)
    accepted: dict[str, str] = {}
    for _ in range(100_000):
        script = "".join(pick.choice(ATOMS) for _ in range(pick.randint(1, 9)))
        if pick.random() < 0.7:
            script = "echo " + script + pick.choice(ENDINGS)
        if only_exits_non_zero(script):
            accepted.setdefault(script, script)
        if exits_on_rerun(RERUN % script):
            runnable = (RERUN % script).replace("${{ github.run_attempt }}", "2")
            accepted.setdefault(RERUN % script, runnable)
        if len(accepted) >= MOST_RUNS:
            break
    assert len(accepted) >= 200, "too few guards generated to mean anything"
    mismatches = [
        script
        for script, runnable in accepted.items()
        if subprocess.run(
            ["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", runnable],
            capture_output=True,
            cwd=tmp_path,
            env={"PATH": "/usr/bin:/bin"},
            timeout=10,
            check=False,
        ).returncode
        == 0
    ]
    assert mismatches == []
