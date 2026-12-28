"""The fault catalogue against a good workflow, and the negative controls.

Each test id carries the CWE class of the fault it injects.
"""

from dataclasses import replace

import pytest
from conftest import BAD, GOOD

from coding_adventures_github_actions_simulator import (
    CATALOGUE,
    INVARIANTS,
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    Rule,
    RunRequest,
    ScriptedExecutor,
    Simulator,
    StepResult,
    VirtualClock,
    every_step_fails,
    fault,
    load_workflow,
    simulate,
    verdicts,
    violations,
)

SINGLE = [f for f in CATALOGUE if f.story == "single"]


@pytest.mark.parametrize("item", SINGLE, ids=lambda f: f"{f.cwe}-{f.name}")
def test_a_single_run_fault_is_red_unless_recovered_and_never_harmful(item):
    trace = simulate(load_workflow(GOOD), item)
    assert (trace.runs["old"].conclusion == "success") is item.recovers
    assert len(trace.publications) == item.publications
    broken = violations(trace)
    assert not any(broken[name] for name in INVARIANTS), broken


@pytest.mark.parametrize("item", CATALOGUE, ids=lambda f: f"{f.cwe}-{f.name}")
def test_the_catalogue_is_deterministic(item):
    workflow = load_workflow(BAD)
    assert simulate(workflow, item) == simulate(workflow, item)


@pytest.mark.parametrize(
    "item", every_step_fails(load_workflow(GOOD)), ids=lambda f: f.name
)
def test_no_single_step_fault_breaks_the_good_workflow(item):
    trace = simulate(load_workflow(GOOD), item)
    assert not any(violations(trace).values()), violations(trace)


# Negative controls: the invariant checks must be able to fire.
CONTROLS = {
    "I1": "build-fails",
    "I2": "build-fails",
    "I3": "older-run-finishes-last",
    "I4": "no-fault",
    "I5": "build-fails",
    "I6": "no-fault",
    "I7": "dispatch-from-branch",
    "I8": "another-app-is-slow",
    "I9": "group-held-forever",
}


class ForcePushRemote(GhPagesRemote):
    """A branch that accepts any push, which is what loses updates."""

    def push(self, commit):
        self.head, self.exists = commit, True
        return True


@pytest.mark.parametrize("remote", [GhPagesRemote, ForcePushRemote])
def test_only_a_forced_push_can_lose_an_update(remote):
    workflow = replace(load_workflow(GOOD), concurrency=None)
    other = load_workflow(
        GOOD.replace("--destination-dir app", "--destination-dir other")
    )
    simulator = Simulator(
        ScriptedExecutor((Rule(StepResult(minutes=5), label="publish"),)),
        VirtualClock(),
        ArtifactStore(),
        remote(),
        ConcurrencyController(),
    )
    simulator.submit(RunRequest("x", workflow))
    simulator.submit(RunRequest("y", replace(other, concurrency=None)))
    lost = violations(simulator.run())["I10"]
    assert bool(lost) is (remote is ForcePushRemote)


@pytest.mark.parametrize("invariant", [i for i in INVARIANTS if i != "I10"])
def test_the_bad_workflow_violates_every_invariant(invariant):
    workflow = load_workflow(BAD)
    if invariant == "I8":
        # The neighbour must share the group.
        item = fault("another-app-is-slow")
    elif invariant == "I3":
        # Without a group, nothing orders two pushes.
        workflow = replace(workflow, concurrency=None)
        item = fault("older-run-finishes-last")
    else:
        item = fault(CONTROLS[invariant])
    assert violations(simulate(workflow, item))[invariant]


def test_a_per_app_group_is_not_blocked_by_a_neighbour():
    trace = simulate(load_workflow(GOOD), fault("another-app-is-slow"))
    assert not violations(trace)["I8"]


def test_verdicts_never_pass_an_unresolved_workflow():
    workflow = load_workflow(GOOD)
    healthy = fault("no-fault")
    assert set(verdicts(simulate(workflow, healthy)).values()) == {"held"}
    unsure = replace(workflow, unresolved=("something",))
    assert set(verdicts(simulate(unsure, healthy)).values()) == {"unresolved"}
    assert verdicts(simulate(load_workflow(BAD), healthy))["I4"] == "violated"


def test_two_pushes_finish_in_order_in_a_queue():
    trace = simulate(load_workflow(GOOD), fault("older-run-finishes-last"))
    assert [p.content.sha for p in trace.publications] == ["c1", "c2"]
    flipped = simulate(
        load_workflow(GOOD), fault("three-pushes-while-busy"), newest_first=True
    )
    assert violations(flipped)["I3"]
