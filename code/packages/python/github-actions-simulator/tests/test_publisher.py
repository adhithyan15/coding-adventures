"""The publisher loop: the fake, the SAT circuit, and that they agree.

``code/scripts/tests/test_deploy_workflow_simulation.py`` compares the fake
with the real script; here the circuit that is *proved* is compared with the
fake, so the proofs are about something that was run.
"""

import itertools
import random

import pytest
from brute_force_solver import BruteForceSolver
from coding_adventures_sat_solver import Solver

from coding_adventures_github_actions_simulator.cdcl import CdclSolver
from coding_adventures_github_actions_simulator.fakes import (
    GhPagesRemote,
    MainBranch,
    PushFault,
)
from coding_adventures_github_actions_simulator.publish_sat import (
    PROPERTIES,
    PUSH_INPUTS,
    Booleans,
    Loop,
    prove_publisher,
)
from coding_adventures_github_actions_simulator.publisher import (
    INLINE,
    SCRIPT,
    Policy,
    publish,
)
from coding_adventures_github_actions_simulator.sat import (
    Sat,
    Unknown,
    Unsat,
    VacuousEncoding,
)

KINDS = {
    "rival_other": "competing_writer",
    "rival_same": "competing_same",
    "forbidden": "forbidden",
    "net_before": "network_before",
    "net_after": "network_after",
    "after": "writer_after_push",
    "fetch_fail": "fetch_failure",
}
FILES = (("index.html", "new"), ("assets/new.js", "new"))
SOLVER = CdclSolver(Solver)


def act(assignment, attempts=5, policy=None, remote=None):
    """Run the fake under one assignment of the circuit's inputs."""
    faults = [PushFault("clone_failure")] if assignment.get("clone_fail") else []
    for push in range(1, attempts + 1):
        faults += [
            PushFault(kind, push=push)
            for name, kind in KINDS.items()
            if assignment.get(f"{name} {push}")
        ]
    if remote is None:
        remote = GhPagesRemote()
        remote.write({"site/old.js": "old", "other/index.html": "sibling"})
    remote.faults = tuple(faults)
    landed, waits = [], []
    steps = publish(
        remote,
        "site",
        FILES,
        "r",
        policy=policy or Policy("test", float, attempts),
        landed=landed.append,
    )
    while True:
        try:
            wait = next(steps)
        except StopIteration as stop:
            return stop.value, landed, waits, remote
        if wait is not None:
            waits.append(wait)


def agree(assignment, attempts):
    outcome, landed, _, remote = act(assignment, attempts)
    symbolic = Loop(Booleans, attempts).run(lambda n: bool(assignment.get(n)))
    assert (outcome.status == "published", bool(landed)) == (
        symbolic.green,
        symbolic.landed,
    ), assignment
    assert len(landed) <= 1
    # Whatever happened, nobody else's file disappeared.
    assert remote.site["other/index.html"] == "sibling"
    assert remote.site["site/old.js"] == "old"
    if landed:
        assert all(remote.site[f"site/{name}"] == blob for name, blob in FILES)


def test_the_circuit_agrees_with_the_fake_on_every_two_push_history():
    names = [f"{name} {push}" for push in (1, 2) for name in PUSH_INPUTS]
    for bits in itertools.product((False, True), repeat=len(names)):
        agree(dict(zip(names, bits, strict=True)), attempts=2)


def test_the_circuit_agrees_with_the_fake_on_random_five_push_histories():
    pick = random.Random(2026)
    names = [f"{name} {push}" for push in range(1, 6) for name in PUSH_INPUTS]
    for _ in range(4000):
        density = pick.choice((0.05, 0.15, 0.4))
        assignment = {name: pick.random() < density for name in names}
        assignment["clone_fail"] = pick.random() < 0.05
        agree(assignment, attempts=5)


@pytest.mark.parametrize("name", PROPERTIES)
def test_each_property_is_proved(name):
    proof = prove_publisher(name, SOLVER)
    assert (proof.status, proof.note) == (
        "proved",
        "all server behaviour over 5 pushes",
    )


class Overwrites(Loop):
    """Replays even when another deploy changed our directory."""

    def replays(self, moved, changed):
        return moved


class NeverReplays(Loop):
    def replays(self, moved, changed):
        return self.logic.false


@pytest.mark.parametrize(
    ("loop", "name"),
    [
        (Overwrites, "never overwrites our directory"),
        (NeverReplays, "other directories never stop it"),
    ],
)
def test_a_broken_loop_has_a_counterexample(loop, name):
    proof = prove_publisher(name, SOLVER, loop)
    assert proof.status == "counterexample" and proof.faults


def test_the_brute_force_solver_agrees_on_two_pushes():
    for name in PROPERTIES:
        proof = prove_publisher(name, BruteForceSolver(), attempts=2)
        assert proof.status == "proved", name


class Answers:
    def __init__(self, *answers):
        self.answers = list(answers)

    def solve(self, cnf):
        answer = self.answers.pop(0)
        return SOLVER.solve(cnf) if answer is None else answer


@pytest.mark.parametrize(
    "answers", [(Unknown("steps"),), (None, None, None, Unknown("steps"))]
)
def test_unknown_is_never_a_proof(answers):
    proof = prove_publisher("lands at most once", Answers(*answers))
    assert proof.status == "unresolved"


def test_an_unreachable_outcome_is_not_a_proof():
    with pytest.raises(VacuousEncoding):
        prove_publisher("lands at most once", Answers(Unsat()))
    assert Sat({}).model == {}


def test_the_waits_between_five_pushes():
    always = {f"forbidden {push}": True for push in range(1, 6)}
    assert act(always, policy=SCRIPT)[2] == [2.0, 4.0, 8.0, 16.0]
    assert act(always, policy=INLINE)[2] == [1.0, 2.0, 3.0, 4.0]
    outcome = act(always, policy=SCRIPT)[0]
    assert (outcome.status, outcome.pushes) == ("failed", 5)
    assert "gave up" in outcome.why


def test_publishing_the_same_files_twice_is_up_to_date():
    first, _, _, remote = act({})
    again, landed, _, _ = act({}, remote=remote)
    assert (first.status, again.status, landed) == ("published", "up-to-date", [])


@pytest.mark.parametrize(
    ("policy", "status"), [(SCRIPT, "failed"), (INLINE, "published")]
)
def test_only_the_inline_publisher_can_create_the_branch(policy, status):
    remote = GhPagesRemote(exists=False)
    assert act({}, policy=policy, remote=remote)[0].status == status
    assert bool(remote.site) is (status == "published")


def test_a_fetch_that_fails_retries_the_same_push():
    outcome, landed, waits, _ = act({"net_after 1": True, "fetch_fail 1": True})
    assert (outcome.status, outcome.pushes, len(landed), len(waits)) == (
        "published",
        2,
        1,
        1,
    )


def test_main_never_moves_backwards():
    main = MainBranch()
    main.advance("c2", 2)
    main.advance("c1", 1)
    assert (main.sha, main.seq) == ("c2", 2)
