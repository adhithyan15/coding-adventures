"""Proofs rest on an allow-list of texts, not on evaluating expressions.

Every negative control here is a workflow that was, or could be, proved safe
while GitHub would do something else.  The model must answer "unresolved".
"""

import pytest
import yaml
from coding_adventures_sat_solver import Solver
from conftest import GOOD, load_any

from coding_adventures_github_actions_simulator import (
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    RunRequest,
    ScriptedExecutor,
    Simulator,
    Unresolved,
    VirtualClock,
    parse,
    violations,
)
from coding_adventures_github_actions_simulator.cdcl import CdclSolver
from coding_adventures_github_actions_simulator.conditions import SHAPES
from coding_adventures_github_actions_simulator.faults import fault, simulate
from coding_adventures_github_actions_simulator.sat import prove

SOLVER = CdclSolver(Solver)
MAIN_ONLY = "github.ref == 'refs/heads/main'"


def variant(change):
    """GOOD, dispatchable, main-only, after ``change(document, publish_job)``."""
    document = yaml.safe_load(GOOD)
    document["on"] = document.pop(True)
    document["on"]["workflow_dispatch"] = None
    job = document["jobs"]["publish"]
    job["if"] = MAIN_ONLY
    change(document, job)
    return load_any(yaml.safe_dump(document, sort_keys=False, width=10_000))


def status(workflow, invariant="I7"):
    return prove(workflow, invariant, SOLVER).status


def refused(workflow):
    assert workflow.unresolved, "accepted as understood"
    assert {status(workflow, i) for i in ("I1", "I4", "I7")} == {"unresolved"}


# ── conditions ──────────────────────────────────────────────────────────

WRAPPED = "${{ " + MAIN_ONLY + " }}"
NOT_A_SHAPE = {
    "block scalar": WRAPPED + "\n",
    "trailing space": WRAPPED + " ",
    "leading space": " " + WRAPPED,
    "text before": "x " + WRAPPED,
    "two wrappers": "${{ false }}" + WRAPPED,
    "bare with a newline": MAIN_ONLY + "\n",
    "bare with a space": MAIN_ONLY + " ",
    "not binds tighter than !=": "!github.ref != 'refs/heads/main'",
    "not binds tighter than ==": "${{ !github.ref == 'refs/heads/main' }}",
    "case of the context": "GitHub.Ref == 'refs/heads/main'",
    "case of the value": "github.ref == 'Refs/Heads/Main'",
    "case of a function": "Success()",
    "parentheses": "(" + MAIN_ONLY + ")",
    "an extra clause": MAIN_ONLY + " || true",
    "nothing": None,
    "true": True,
    # Once listed, but no modelled workflow uses them.
    "false": False,
    "the text false": "false",
    "a numeric attempt": "github.run_attempt != 1",
    "push and main": "github.event_name == 'push' && " + MAIN_ONLY,
    "not a pull request alone": "github.event_name != 'pull_request'",
    "not a pull request and main": "github.event_name != 'pull_request' && "
    + MAIN_ONLY,
    "success()": "success()",
    "failure()": "failure()",
    "always()": "always()",
    "cancelled()": "cancelled()",
    "!cancelled()": "!cancelled()",
    "wrapped !cancelled()": "${{ !cancelled() }}",
}


@pytest.mark.parametrize("where", ["job", "step"])
@pytest.mark.parametrize("shape", NOT_A_SHAPE)
def test_a_condition_that_is_not_a_listed_shape_is_unresolved(shape, where):
    def change(document, job):
        target = job if where == "job" else job["steps"][-1]
        target["if"] = NOT_A_SHAPE[shape]

    refused(variant(change))


@pytest.mark.parametrize("shape", SHAPES)
@pytest.mark.parametrize("wrapping", ["%s", "${{ %s }}", "${{%s}}"])
def test_every_listed_shape_is_read(shape, wrapping):
    workflow = variant(lambda d, job: job["steps"][-1].update({"if": wrapping % shape}))
    assert workflow.unresolved == ()


@pytest.mark.parametrize("shape", SHAPES)
def test_each_shape_means_what_the_evaluator_reads(shape):
    """The hand-written trees agree with the parser on these simple texts."""
    assert SHAPES[shape] == parse(shape)


def test_the_main_only_shapes_prove_and_their_absence_does_not():
    assert status(variant(lambda *_: None)) == "proved"
    assert status(variant(lambda d, job: job.pop("if"))) == "counterexample"


@pytest.mark.parametrize(
    "text",
    ["${{ a }} ", " ${{ github.ref }}", "${{ github.ref }}\n", "x${{ true }}"],
)
def test_the_parser_does_not_trim_around_a_wrapper(text):
    with pytest.raises(Unresolved):
        parse(text)


def test_the_parser_binds_not_tighter_than_comparison():
    assert parse("!github.ref != 'x'") == ("ne", ("not", ("ref",)), ("str", "x"))
    assert parse("!(github.ref != 'x')") == ("not", ("ne", ("ref",), ("str", "x")))


# ── runners ─────────────────────────────────────────────────────────────

RUNNERS = [
    "macos-latest",
    "windows-latest",
    "Ubuntu-latest",
    "ubuntu-latest ",
    "self-hosted",
    "ubuntu-like",
    ["ubuntu-latest"],
    "${{ matrix.os }}",
    None,
]


@pytest.mark.parametrize("job", ["publish", "build"])
@pytest.mark.parametrize("runner", RUNNERS, ids=str)
def test_only_an_ubuntu_runner_is_understood(runner, job):
    def change(document, publish):
        if runner is None:
            del document["jobs"][job]["runs-on"]
        else:
            document["jobs"][job]["runs-on"] = runner

    refused(variant(change))


@pytest.mark.parametrize(
    "runner", ["ubuntu-latest", "ubuntu-24.04", "ubuntu-22.04-arm"]
)
def test_ubuntu_labels(runner):
    def change(document, job):
        job["runs-on"] = runner

    assert variant(change).unresolved == ()


# ── concurrency groups ──────────────────────────────────────────────────


@pytest.mark.parametrize(
    "group", ["pages\n", "pages ", "${{ github.ref_name }}", "a ${{ github.ref }}"]
)
def test_an_odd_group_name_is_unresolved(group):
    refused(variant(lambda d, job: d["concurrency"].update(group=group)))


def test_groups_ignore_case_when_runs_queue():
    one = variant(lambda d, job: d["concurrency"].update(group="Pages"))
    two = variant(lambda d, job: d["concurrency"].update(group="pAGES"))
    groups = ConcurrencyController()
    simulator = Simulator(
        ScriptedExecutor(()),
        VirtualClock(),
        ArtifactStore(),
        GhPagesRemote(),
        groups,
    )
    simulator.submit(RunRequest("a", one))
    simulator.submit(RunRequest("b", two, sha="c2", seq=2))
    trace = simulator.run()
    waits = ("waiting", "blocked_by_other")
    assert [e.run_id for e in trace.events if e.kind in waits] == ["b"]


def test_a_group_differing_only_in_case_is_still_the_shared_one():
    """The neighbour must queue in the shared group, not get one of its own."""
    workflow = variant(
        lambda d, job: d["concurrency"].update(group="GH-Pages-Deployment")
    )
    trace = simulate(workflow, fault("another-app-is-slow"))
    assert violations(trace)["I8"]
