"""I5r, and the `github.event_name` conditions the deploy jobs are gated on."""

import pytest
from coding_adventures_sat_solver import Solver
from conftest import GOOD

from coding_adventures_github_actions_simulator import load_workflow
from coding_adventures_github_actions_simulator.cdcl import CdclSolver
from coding_adventures_github_actions_simulator.sat import RERUN, prove

SOLVER = CdclSolver(Solver)
CHECK_STEP = """      - env:
          RUN_SHA: ${{ github.sha }}
        if: github.run_attempt != 1
        run: |
          set -euo pipefail
          tip="$(git ls-remote origin refs/heads/main | cut -f1)"
          if [ "$tip" != "$RUN_SHA" ]; then
            echo "::error::${RUN_SHA} is not ${tip}"
            exit 1
          fi
"""
CHECKOUT = "      - uses: actions/checkout@v7\n"
PUBLISH = "      - env:\n          GH_TOKEN:"


def checked():
    """GOOD with the re-run check between the checkout and the publish."""
    head, tail = GOOD.rsplit(PUBLISH, 1)
    return head + CHECK_STEP + PUBLISH + tail


def test_the_rerun_check_is_what_proves_i5r():
    guarded = load_workflow(checked())
    assert any(step.rerun_check for job in guarded.jobs for step in job.steps)
    assert prove(guarded, RERUN, SOLVER).status == "proved"
    unguarded = prove(load_workflow(GOOD), RERUN, SOLVER)
    assert unguarded.status == "counterexample", unguarded
    assert any("tip-is-mine" in name for name in unguarded.faults), unguarded


@pytest.mark.parametrize(
    ("condition", "status"),
    [
        # Skips the check on the very attempts it exists for.
        # Not listed shapes, so nothing is claimed either way.
        ("github.run_attempt == 1", "unresolved"),
        ("github.run_attempt == '1'", "unresolved"),
        ("always()", "proved"),
    ],
)
def test_a_wrongly_gated_check_proves_nothing(condition, status):
    text = checked().replace("github.run_attempt != 1", condition)
    assert prove(load_workflow(text), RERUN, SOLVER).status == status


@pytest.mark.parametrize(
    ("condition", "status"),
    [
        (None, "counterexample"),
        ("github.ref == 'refs/heads/main'", "proved"),
        (
            "github.event_name == 'push' && github.ref == 'refs/heads/main'",
            "proved",
        ),
        (
            "github.event_name != 'pull_request' && github.ref == 'refs/heads/main'",
            "proved",
        ),
        ("github.event_name != 'pull_request'", "counterexample"),
        ("github.event_name == 'push'", "unresolved"),
        ("'push' == github.event_name", "unresolved"),
        # Nothing can publish, which is not a proof of anything.
        ("github.event_name == 'schedule'", "unresolved"),
    ],
)
def test_dispatch_from_a_branch(condition, status):
    """A push trigger limited to main says nothing about a manual dispatch."""
    text = GOOD.replace("on:\n  push:", "on:\n  workflow_dispatch:\n  push:")
    if condition:
        text = text.replace("  publish:\n", f'  publish:\n    if: "{condition}"\n')
    proof = prove(load_workflow(text), "I7", SOLVER)
    assert proof.status == status, proof
