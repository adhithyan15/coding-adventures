"""Runner waits, job-level concurrency, re-runs, and the real SAT solver."""

import pytest
from brute_force_solver import BruteForceSolver
from coding_adventures_sat_solver import ResourceLimitError, Solver, SolverPoisoned
from conftest import BAD, GOOD, load_any

from coding_adventures_github_actions_simulator import (
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    Rule,
    RunnerPool,
    RunRequest,
    ScriptedExecutor,
    Simulator,
    StepResult,
    Unresolved,
    VirtualClock,
    WorkflowError,
    evaluate,
    violations,
)
from coding_adventures_github_actions_simulator.cdcl import CdclSolver
from coding_adventures_github_actions_simulator.sat import (
    PROVABLE,
    Cnf,
    Sat,
    Unknown,
    Unsat,
    VacuousEncoding,
    encode,
    prove,
)

DAY = 24 * 60.0
# The two guards the deploy workflows use against re-runs.
REFUSE = """
  refuse-rerun:
    if: github.run_attempt != '1'
    runs-on: ubuntu-latest
    timeout-minutes: 1
    permissions: {}
    steps:
      - run: echo "::error::Start a new run instead." && exit 1
"""
GUARD = """
      - run: |
          if [ "${{ github.run_attempt }}" != "1" ]; then echo "no"; exit 1; fi
"""
# The guard job alone can be proved; the guard *step* has an expression in its
# script, so a workflow with it is only ever simulated.
REFUSING = GOOD.replace("jobs:\n", "jobs:" + REFUSE)
GUARDED = REFUSING.replace(
    "    steps:\n      - uses: actions/download-artifact",
    "    steps:" + GUARD + "      - uses: actions/download-artifact",
)


def make(rules=(), starved=(), groups=None, **options):
    return Simulator(
        ScriptedExecutor(tuple(rules)),
        VirtualClock(),
        ArtifactStore(),
        GhPagesRemote(),
        groups or ConcurrencyController(),
        RunnerPool(frozenset(starved)),
        **options,
    )


def app(name, publish_group="shared-publish", queue=""):
    """A per-app workflow group and a job-level publish group."""
    text = GOOD.replace("name: Good", f"name: {name}")
    text = text.replace("group: app-pages", f"group: deploy-{name}")
    text = text.replace("  queue: max\n", "")
    return load_any(
        text.replace(
            "    needs: build\n",
            "    needs: build\n    concurrency:\n"
            f"      group: {publish_group}\n{queue}",
        )
    )


# ── the solver ──────────────────────────────────────────────────────────


@pytest.mark.parametrize("text", [GOOD, BAD, REFUSING])
@pytest.mark.parametrize("invariant", PROVABLE)
def test_the_cdcl_solver_agrees_with_brute_force(text, invariant):
    workflow = load_any(text)
    real = prove(workflow, invariant, CdclSolver(Solver))
    oracle = prove(workflow, invariant, BruteForceSolver())
    assert real.status == oracle.status != "unresolved"


def test_an_exhausted_budget_is_unknown():
    # Six pigeons, five holes: more than one conflict is needed.
    def var(pigeon, hole):
        return pigeon * 5 + hole + 1

    clauses = [tuple(var(p, h) for h in range(5)) for p in range(6)]
    clauses += [
        (-var(p, h), -var(q, h)) for h in range(5) for p in range(6) for q in range(p)
    ]
    cnf = Cnf(30, tuple(clauses), ())
    assert CdclSolver(Solver, max_conflicts=1).solve(cnf) == Unknown("conflicts")
    assert CdclSolver(Solver).solve(cnf) == Unsat()


@pytest.mark.parametrize(
    ("budget", "reason"), [("max_decisions", "decisions"), ("max_steps", "steps")]
)
def test_work_without_conflicts_is_bounded_too(budget, reason):
    solver = CdclSolver(Solver, **{budget: 0})
    proof = prove(load_any(GOOD), "I1", solver)
    assert proof.status == "unresolved"
    assert proof.note == f"unknown: {reason}"


class Broken:
    """An engine that raises instead of answering."""

    def __init__(self, error):
        self.error = error

    def new_var(self):
        pass

    def add_clause(self, literals):
        pass

    def solve(self, *, max_conflicts, max_decisions, max_steps):
        assert min(max_conflicts, max_decisions, max_steps) > 0
        raise self.error


@pytest.mark.parametrize("error", [SolverPoisoned, ResourceLimitError])
def test_a_solver_error_is_not_a_proof_and_the_next_query_is_fresh(error):
    engines = [Broken(error("x")), Solver()]
    solver = CdclSolver(lambda: engines.pop(0))
    cnf = Cnf(1, ((1,),), ())
    assert solver.solve(cnf) == Unknown(f"solver error: {error.__name__}")
    assert solver.solve(cnf) == Sat({1: True})
    broken = CdclSolver(lambda: Broken(error("x")))
    assert prove(load_any(GOOD), "I1", broken).status == "unresolved"


def test_other_exceptions_are_not_swallowed():
    solver = CdclSolver(lambda: Broken(MemoryError()))
    with pytest.raises(MemoryError):
        solver.solve(Cnf(1, ((1,),), ()))


class Answers:
    """A solver that gives the listed answers; None means ask the real one."""

    def __init__(self, *answers):
        self.answers = list(answers)

    def solve(self, cnf):
        answer = self.answers.pop(0)
        return CdclSolver(Solver).solve(cnf) if answer is None else answer


@pytest.mark.parametrize("answers", [(Unknown("conflicts"),), (None, Unknown("steps"))])
def test_unknown_is_never_a_proof(answers):
    proof = prove(load_any(GOOD), "I1", Answers(*answers))
    assert proof.status == "unresolved" and proof.note.startswith("unknown: ")


def test_a_contradictory_circuit_is_not_a_proof():
    with pytest.raises(VacuousEncoding):
        prove(load_any(GOOD), "I1", Answers(Unsat()))


def test_a_guard_step_with_an_expression_is_never_proved():
    for invariant in PROVABLE:
        proof = prove(load_any(GUARDED), invariant, CdclSolver(Solver))
        assert proof.status == "unresolved", invariant
        assert "an expression in a script" in proof.note


def test_a_guard_job_does_not_make_the_graph_parallel():
    workflow = load_any(REFUSING)
    assert any(n.startswith("cancel ") for n, _ in encode(workflow, "I5").inputs)
    assert "cancelled during it" in prove(workflow, "I5", CdclSolver(Solver)).note


# ── expressions and guards ──────────────────────────────────────────────


@pytest.mark.parametrize("text", ["github.run_attempt == 'one'", "true == true"])
def test_coercion_is_not_modelled(text):
    workflow = load_any(GOOD.replace("needs: build", f"needs: build\n    if: {text}"))
    simulator = make()
    simulator.submit(RunRequest("r", workflow))
    assert simulator.run().unresolved
    assert callable(evaluate) and issubclass(Unresolved, Exception)


@pytest.mark.parametrize(
    "script",
    [
        "echo run_attempt",
        'echo "$(curl x) run_attempt" && exit 1',
        'test "${{ github.run_attempt }}" = 1',
    ],
)
def test_other_uses_of_run_attempt_are_unresolved(script):
    text = GOOD.replace("run: npm ci", f"run: |\n          {script}")
    assert any("run_attempt" in note for note in load_any(text).unresolved)


def test_guards_are_understood_and_run_no_repository_code():
    assert load_any(REFUSING).unresolved == ()
    workflow = load_any(GUARDED)
    assert workflow.unresolved == (
        "publish[0]: an expression in a script, expanded before it runs",
    )
    assert not workflow.job("refuse-rerun").runs_other_code
    assert not workflow.job("publish").runs_other_code


def test_queue_max_with_cancel_in_progress_is_invalid():
    text = GOOD.replace("cancel-in-progress: false", "cancel-in-progress: true")
    with pytest.raises(WorkflowError):
        load_any(text)


def test_undefined_job_concurrency_cases_are_noted():
    workflow = app("a", queue="      cancel-in-progress: true\n")
    assert any("cancel-in-progress" in n for n in workflow.unresolved)
    assert any("share one group" in n for n in app("a", "deploy-a").unresolved)


# ── re-runs ─────────────────────────────────────────────────────────────


@pytest.mark.parametrize("everything", [False, True])
@pytest.mark.parametrize("label", ["build", "publish"])
@pytest.mark.parametrize("rerun_skipped", [False, True])
def test_a_guarded_rerun_is_red_and_publishes_nothing(everything, label, rerun_skipped):
    rules = (Rule(StepResult("failure"), label=label, attempt=1),)
    simulator = make(rules, rerun_skipped=rerun_skipped)
    simulator.submit(RunRequest("r", load_any(GUARDED)))
    (simulator.rerun_all if everything else simulator.rerun_failed)("r", at=60)
    trace = simulator.run()
    assert trace.runs["r"].attempt == 2
    assert trace.runs["r"].conclusion == "failure"
    assert not trace.publications and not violations(trace)["I5"]


def test_an_unguarded_rerun_that_publishes_breaks_i5():
    rules = (Rule(StepResult("failure"), label="publish", attempt=1),)
    simulator = make(rules)
    simulator.submit(RunRequest("r", load_any(GOOD)))
    simulator.rerun_failed("r", at=60)
    assert violations(simulator.run())["I5"] == [
        "r: a re-run published without proving main's tip"
    ]


def test_an_unguarded_green_rerun_without_publishing_breaks_i5():
    text = GOOD.replace(
        "    needs: build\n",
        "    needs: build\n    if: github.run_attempt == 1\n",
    )
    rules = (Rule(StepResult("failure"), label="build", attempt=1),)
    simulator = make(rules)
    simulator.submit(RunRequest("r", load_any(text)))
    simulator.rerun_failed("r", at=60)
    assert violations(simulator.run())["I5"] == ["r: a re-run ended green, unpublished"]


@pytest.mark.parametrize("everything, attempts", [(False, 1), (True, 2)])
def test_only_rerun_all_repeats_a_successful_run(everything, attempts):
    simulator = make()
    simulator.submit(RunRequest("r", load_any(GUARDED)))
    (simulator.rerun_all if everything else simulator.rerun_failed)("r", at=60)
    trace = simulator.run()
    assert trace.runs["r"].attempt == attempts
    assert len(trace.publications) == 1


def test_reruns_end_after_thirty_days_and_fifty_attempts():
    rules = (Rule(StepResult("failure"), label="build"),)
    late = make(rules)
    late.submit(RunRequest("r", load_any(GOOD)))
    late.rerun_failed("r", at=31 * DAY)
    assert late.run().of_kind("rerun_refused")
    often = make(rules)
    often.submit(RunRequest("r", load_any(GOOD)))
    for n in range(1, 53):
        often.rerun_failed("r", at=n * 100)
    assert often.run().runs["r"].attempt == 51


def test_rerunning_a_cancelled_job_is_marked_unresolved():
    rules = (Rule(StepResult("cancel_run"), label="build", attempt=1),)
    simulator = make(rules)
    simulator.submit(RunRequest("r", load_any(GOOD)))
    simulator.rerun_failed("r", at=60)
    assert any("cancelled jobs" in n for n in simulator.run().unresolved)


# ── waiting for a runner ────────────────────────────────────────────────


def test_timeouts_do_not_bound_the_wait_for_a_runner():
    simulator = make(starved={"r/build"})
    simulator.submit(RunRequest("r", load_any(GOOD)))
    snapshot = simulator.run(until=33 * 60)
    assert snapshot.runs["r"].conclusion == "pending"
    assert not snapshot.of_kind("job_start") and violations(snapshot)["I9"]
    final = simulator.run()
    assert final.of_kind("run_expired") and final.runs["r"].conclusion == "cancelled"
    assert final.events[-1].time == 35 * DAY


# The observed queue was 93 pending and 6 queued.  The documented limit counts
# pending runs; a limit of 99 pending is the reading where the holder counts.
def test_ninety_nine_pending_and_one_rejected():
    groups = ConcurrencyController(queue_limit=99)
    simulator = make(starved={"head/build"}, groups=groups)
    workflow = load_any(GOOD)
    simulator.submit(RunRequest("head", workflow))
    for n in range(100):
        simulator.submit(RunRequest(f"r{n}", workflow, at=1 + n * 0.1))
    trace = simulator.run(until=33 * 60)
    assert len(groups.pending["app-pages"]) == 99
    assert [e.run_id for e in trace.of_kind("rejected")] == ["r99"]
    assert trace.runs["r99"].jobs == {} and trace.runs["r99"].conclusion == "failure"


def test_a_starved_head_of_queue_blocks_another_app_until_it_expires():
    simulator = make(starved={"x/build"})
    other = load_any(GOOD.replace("name: Good", "name: Other"))
    simulator.submit(RunRequest("x", load_any(GOOD)))
    simulator.submit(RunRequest("y", other, at=2))
    assert violations(simulator.run())["I8"]


def test_even_a_short_wait_behind_another_app_is_reported_with_its_length():
    simulator = make()
    simulator.submit(RunRequest("x", load_any(GOOD)))
    other = load_any(GOOD.replace("name: Good", "name: Other"))
    simulator.submit(RunRequest("y", other, at=0.5))
    found = violations(simulator.run())["I8"]
    assert found == ["y waited behind Good for 7.5 minutes"]


# ── job-level concurrency ───────────────────────────────────────────────


def three(queue):
    simulator = make()
    for n, name in enumerate("abc"):
        flow = app(name, queue=queue)
        simulator.submit(RunRequest(name, flow, sha=name, seq=n, at=n * 0.01))
    return simulator.run()


def test_a_single_slot_job_group_cancels_another_app():
    trace = three("")
    assert trace.runs["b"].conclusion == "cancelled"
    assert "b was cancelled by c" in violations(trace)["I8"]
    assert [p.run_id for p in trace.publications] == ["a", "c"]


def test_a_queued_job_group_publishes_everyone():
    trace = three("      queue: max\n")
    assert [p.run_id for p in trace.publications] == ["a", "b", "c"]
    assert not any(violations(trace)[i] for i in ("I3", "I9"))


def test_a_full_job_queue_rejects_the_job():
    simulator = make(groups=ConcurrencyController(queue_limit=1))
    for n, name in enumerate("abc"):
        flow = app(name, queue="      queue: max\n")
        simulator.submit(RunRequest(name, flow, sha=name, seq=n, at=n * 0.01))
    trace = simulator.run()
    assert [e.run_id for e in trace.of_kind("rejected")] == ["c"]
    assert trace.runs["c"].conclusion == "cancelled"


def test_cancelling_a_job_that_waits_leaves_the_holder_alone():
    rules = (Rule(StepResult("cancel_run"), label="install", run_id="b"),)
    simulator = make(rules, starved={"a/publish"})
    for name in "ab":
        simulator.submit(RunRequest(name, app(name)))
    trace = simulator.run(until=DAY)
    assert trace.runs["a"].conclusion == "pending"
    assert trace.runs["b"].conclusion == "cancelled"


def test_a_starved_job_holding_a_group_is_unresolved():
    simulator = make(starved={"a/publish"})
    for n, name in enumerate("ab"):
        simulator.submit(RunRequest(name, app(name), at=n * 5.0))
    trace = simulator.run(until=DAY)
    assert any("holds its concurrency group" in n for n in trace.unresolved)
