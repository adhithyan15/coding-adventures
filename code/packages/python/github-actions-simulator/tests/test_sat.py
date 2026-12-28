"""The SAT encoding: known verdicts, replay, and agreement with enumeration."""

import pytest
from brute_force_solver import BruteForceSolver
from coding_adventures_test_bootstrap.pbt import (
    for_all,
    gen_bool,
    gen_int,
    gen_list,
    gen_tuple,
)
from conftest import BAD, DIST, GOOD

from coding_adventures_github_actions_simulator import load_workflow
from coding_adventures_github_actions_simulator.sat import (
    MAX_SHARING_STEPS,
    PROVABLE,
    Sat,
    SolverDisagreement,
    confirm,
    encode,
    exhaustive,
    prove,
    to_dimacs,
)

SOLVER = BruteForceSolver()


@pytest.mark.parametrize("invariant", PROVABLE)
def test_the_good_workflow_is_proved(invariant):
    proof = prove(load_workflow(GOOD), invariant, SOLVER)
    assert proof.status == "proved"
    assert proof.note.startswith("static" if invariant == "I4" else "covers one run")


@pytest.mark.parametrize("invariant", PROVABLE)
def test_the_bad_workflow_has_a_replayed_counterexample(invariant):
    proof = prove(load_workflow(BAD), invariant, SOLVER)
    assert proof.status == "counterexample"


def test_dimacs_is_well_formed():
    cnf = encode(load_workflow(GOOD), "I1")
    lines = to_dimacs(cnf).splitlines()
    header = next(line for line in lines if line.startswith("p "))
    assert header == f"p cnf {cnf.num_vars} {len(cnf.clauses)}"
    clauses = [line for line in lines if line[0] not in "cp"]
    assert len(clauses) == len(cnf.clauses)
    assert all(line.endswith(" 0") for line in clauses)
    assert any(line.startswith("c input ") for line in lines)


def test_time_invariants_are_not_encoded():
    with pytest.raises(ValueError):
        encode(load_workflow(GOOD), "I3")


class Lying:
    def __init__(self, model):
        self.model = model

    def solve(self, cnf):
        return Sat(self.model(cnf))


def test_a_model_that_breaks_the_clauses_is_refused():
    with pytest.raises(SolverDisagreement, match="clauses"):
        prove(load_workflow(GOOD), "I1", Lying(lambda cnf: {}))


def test_a_counterexample_the_simulator_cannot_reproduce_is_refused():
    with pytest.raises(SolverDisagreement, match="does not reproduce"):
        confirm(load_workflow(GOOD), "I1", {})


def variant(old, new):
    assert old in GOOD
    return load_workflow(GOOD.replace(old, new, 1))


@pytest.mark.parametrize(
    ("old", "new"),
    [
        ("name: Good", "name: Good\nenv:\n  A: ${{ vars.X }}"),
        ("    needs: build\n", ""),
        ("retention-days: 1", "retention-days: x"),
        ("retention-days: 1", "retention-days: 0"),
        ("          name: site\n          path: site\n", "          path: site\n"),
        ("github_token: ${{ secrets.GITHUB_TOKEN }}", "keep_files: true"),
        ("    branches: [main]\n", "    branches: [dev]\n"),
        (
            "    needs: build\n",
            "    needs: build\n    if: github.ref == 'refs/heads/x'\n",
        ),
    ],
)
def test_what_cannot_be_encoded_is_unresolved(old, new):
    assert prove(variant(old, new), "I1", SOLVER).status == "unresolved"


@pytest.mark.parametrize(
    "condition",
    [
        "github.ref == 'refs/heads/main'",
        "'refs/heads/main' != github.ref",
        "'a' == 'A' && github.ref",
        "!cancelled() && 'x'",
        "false || always()",
    ],
)
def test_conditions_agree_with_enumeration(condition):
    text = BAD.replace(
        "      - uses: actions/upload-artifact@v7\n",
        f'      - uses: actions/upload-artifact@v7\n        if: "{condition}"\n',
    )
    agree(load_workflow(text))


def agree(workflow):
    expected = exhaustive(workflow)
    for invariant in PROVABLE:
        proof = prove(workflow, invariant, SOLVER)
        if proof.status == "unresolved":
            continue
        assert (proof.status == "counterexample") is (invariant in expected), (
            invariant,
            proof,
            expected,
        )


def test_parallel_jobs_drop_cancellation_and_say_so():
    text = """
on: push
permissions: {contents: read}
jobs:
  a: {steps: [{run: a}]}
  b: {steps: [{run: b}]}
"""
    assert "not encoded here" in prove(load_workflow(text), "I5", SOLVER).note
    conditional = text.replace("{run: b}", "{run: b, if: always()}")
    assert prove(load_workflow(conditional), "I5", SOLVER).status == "unresolved"


def test_enumeration_is_bounded():
    steps = "\n".join("      - run: x" for _ in range(11))
    text = f"on: push\npermissions: {{}}\njobs:\n  a:\n    steps:\n{steps}\n"
    with pytest.raises(ValueError):
        exhaustive(load_workflow(text))


@pytest.mark.parametrize("invariant", PROVABLE)
def test_too_many_sharing_steps_are_unresolved(invariant):
    step = "      - {uses: actions/download-artifact@v8, with: {name: a}}"
    steps = "\n".join(step for _ in range(MAX_SHARING_STEPS + 1))
    text = f"on: push\npermissions: {{}}\njobs:\n  a:\n    steps:\n{steps}\n"
    proof = prove(load_workflow(text), invariant, SOLVER)
    assert proof.status == "unresolved"
    assert "upload, download and publish steps" in proof.note


# ── random graphs ───────────────────────────────────────────────────────

BUILD = "(cd code/programs/typescript/app && npm run build)"
CHECK = (
    '"cd code/programs/typescript/app\\n'
    'node ../../../packages/typescript/vite-plugin-lattice/check-dist-cli.mjs dist"'
)
TOKEN = "${{ secrets.GITHUB_TOKEN }}"
STEPS = (
    [f"run: {BUILD}"],
    [f"run: {CHECK}"],
    ["run: work"],
    ["uses: actions/upload-artifact@v7", f"with: {{name: site, path: {DIST}}}"],
    ["uses: actions/download-artifact@v8", "with: {name: site, path: site}"],
    [
        "uses: peaceiris/actions-gh-pages@v4",
        "with: {github_token: '${{ secrets.GITHUB_TOKEN }}', publish_dir: site}",
    ],
    [
        "uses: peaceiris/actions-gh-pages@v4",
        f"with: {{github_token: '{TOKEN}', publish_dir: {DIST}}}",
    ],
)
CONDITIONS = (
    "",
    "",
    "",
    "always()",
    "failure()",
    "cancelled()",
    "github.ref == 'refs/heads/main'",
)
STEP = gen_tuple(
    gen_int(0, len(STEPS) - 1), gen_int(0, len(CONDITIONS) - 1), gen_bool()
)
# (steps, job condition, may write, needs the previous job)
JOB = gen_tuple(
    gen_list(STEP, 1, 2), gen_int(0, len(CONDITIONS) - 1), gen_bool(), gen_bool()
)


def graph_text(jobs, dispatch):
    lines = ["on:", "  push: {branches: [main]}"]
    lines += ["  workflow_dispatch:"] if dispatch else []
    lines += ["permissions: {contents: read}", "jobs:"]
    for number, (steps, condition, write, needs) in enumerate(jobs):
        lines.append(f"  j{number}:")
        if number and needs:
            lines.append(f"    needs: j{number - 1}")
        if CONDITIONS[condition]:
            lines.append(f'    if: "{CONDITIONS[condition]}"')
        if write:
            lines.append("    permissions: {contents: write}")
        lines.append("    steps:")
        for kind, when, tolerated in steps:
            body = list(STEPS[kind])
            if CONDITIONS[when]:
                body.append(f'if: "{CONDITIONS[when]}"')
            if tolerated:
                body.append("continue-on-error: true")
            lines.append(f"      - {body[0]}")
            lines += [f"        {line}" for line in body[1:]]
    return "\n".join(lines)


def test_solver_and_enumeration_agree_on_random_graphs():
    seen = set()

    def prop(jobs, dispatch):
        workflow = load_workflow(graph_text(jobs, dispatch))
        if prove(workflow, "I4", SOLVER).status == "unresolved":
            return True
        expected = exhaustive(workflow)
        for invariant in PROVABLE:
            status = prove(workflow, invariant, SOLVER).status
            if status == "unresolved":
                continue
            if (status == "counterexample") is not (invariant in expected):
                return False
            seen.add((invariant, status))
        return True

    result = for_all(prop, gen_list(JOB, 1, 2), gen_bool(), count=250, seed=2026)
    assert result.passed, result
    # The comparison is only worth something if both answers occurred.
    # The comparison is only worth something if both answers occurred.  A
    # publish from a branch needs a longer pipeline than these graphs usually
    # have, so that case is required of the single-job test below.
    wanted = {
        (name, status) for name in PROVABLE for status in ("proved", "counterexample")
    }
    # "proved" for I1 and I7 needs a publish that can happen, which the
    # single-job test below is also left to reach.
    rare = {("I7", "counterexample"), ("I7", "proved"), ("I1", "proved")}
    assert seen >= wanted - rare, sorted(seen)


def test_single_job_pipelines_agree_too():
    """Longer single jobs reach the publish step far more often."""
    seen = set()

    def prop(steps, dispatch):
        text = graph_text([(steps, 0, True, False)], dispatch)
        workflow = load_workflow(text)
        if workflow.unresolved:
            return True  # a shape that is never proved
        expected = exhaustive(workflow)
        statuses = {name: prove(workflow, name, SOLVER).status for name in PROVABLE}
        seen.update(statuses.items())
        return all(
            (status == "counterexample") is (name in expected)
            for name, status in statuses.items()
        )

    # A build step leads, so that there is usually something to publish.
    result = for_all(
        lambda rest, dispatch: prop([(0, 0, False), *rest], dispatch),
        gen_list(STEP, 2, 3),
        gen_bool(),
        count=500,
        seed=7,
    )
    assert result.passed, result
    assert {("I7", "counterexample"), ("I7", "proved"), ("I1", "proved")} <= seen, (
        sorted(seen)
    )
