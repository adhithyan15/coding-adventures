"""A mutation harness: break one rule of the encoder, expect to be told.

A test suite that stays green when a rule is wrong is not testing that rule.
Each mutant is a *subclass* that overrides one method, handed to ``prove``
through its ``encoder`` parameter.  Nothing is patched.
"""

import pytest
from brute_force_solver import BruteForceSolver
from corpus import WORKFLOWS, disagreements

from coding_adventures_github_actions_simulator.sat import Encoder


class NoImplicitSuccess(Encoder):
    def implicit_success(self, succeeded, value):
        return value


class JobsAlwaysSucceeded(Encoder):
    def job_success(self, before, upstream):
        return self.c.true


class StepsAlwaysSucceeded(Encoder):
    def step_success(self, failed, stopped):
        return self.c.true


# No "direct needs only" mutant: with a success() in front of every condition,
# a successful need already implies successful ancestors.
MUTANTS = {
    "no implicit success()": NoImplicitSuccess,
    "job success() is true": JobsAlwaysSucceeded,
    "step success() is true": StepsAlwaysSucceeded,
}


def caught_by(encoder):
    solver = BruteForceSolver()
    return [
        name for name, text in WORKFLOWS.items() if disagreements(text, solver, encoder)
    ]


def test_the_unmutated_encoder_is_caught_by_nothing():
    assert caught_by(Encoder) == []


@pytest.mark.parametrize("name", MUTANTS)
def test_every_mutant_is_caught(name):
    caught = caught_by(MUTANTS[name])
    print(f"{name}: caught by {caught}")
    assert caught, f"nothing noticed: {name}"
