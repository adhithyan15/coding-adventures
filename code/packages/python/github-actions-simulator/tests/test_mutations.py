"""A mutation harness: break one rule of the encoder, expect to be told.

A test suite that stays green when a rule is wrong is not testing that rule.
Each mutant is a *subclass* that overrides one method, handed to ``prove``
through its ``encoder`` parameter.  Nothing is patched.
"""

import pytest
from brute_force_solver import BruteForceSolver
from corpus import WORKFLOWS, disagreements

from coding_adventures_github_actions_simulator.sat import Encoder


def status_is(method, name, value):
    """An encoder whose ``method`` answers ``value`` for one status function."""

    def mutant(self, asked, *rest):
        if asked == name:
            return self.c.true if value else self.c.false
        return getattr(Encoder, method)(self, asked, *rest)

    return type(f"{method}_{name}", (Encoder,), {method: mutant})


class DirectNeedsOnly(Encoder):
    def upstream(self, job):
        return sorted(job.needs)


class NoImplicitSuccess(Encoder):
    def implicit_success(self, status, value):
        return value


MUTANTS = {
    "job failure() is false": status_is("job_status", "failure", False),
    "job cancelled() is false": status_is("job_status", "cancelled", False),
    "ancestors are direct needs": DirectNeedsOnly,
    "step failure() is false": status_is("step_status", "failure", False),
    "step always() is false": status_is("step_status", "always", False),
    "no implicit success()": NoImplicitSuccess,
    "job success() is true": status_is("job_status", "success", True),
    "step success() is true": status_is("step_status", "success", True),
}


def caught_by(encoder):
    solver = BruteForceSolver()
    return [
        name
        for name, text in WORKFLOWS.items()
        if disagreements(text, solver, encoder)
    ]


def test_the_unmutated_encoder_is_caught_by_nothing():
    assert caught_by(Encoder) == []


@pytest.mark.parametrize("name", MUTANTS)
def test_every_mutant_is_caught(name):
    caught = caught_by(MUTANTS[name])
    print(f"{name}: caught by {caught}")
    assert caught, f"nothing noticed: {name}"
