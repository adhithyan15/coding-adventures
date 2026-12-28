"""Prove invariants over every combination of the encoded step faults.

A simulation answers "what happens if the build fails?".  A SAT solver answers
"is there any set of failures at all that gets an unchecked site published?".
We describe one run as a Boolean circuit, assert that the promise is broken,
and ask for an assignment.  None (UNSAT) is a proof; one (SAT) is a
counterexample, which we then act out in the simulator so that nobody has to
take the encoding on trust.

The circuit is turned into clauses the standard (Tseitin) way: one variable
per gate, with clauses that force it to equal its inputs.  For ``g = a AND b``::

    (~g | a) & (~g | b) & (g | ~a | ~b)

A literal is a non-zero integer; ``-x`` means "not x".

The free variables are, per step, "fails if it runs", "the runner is lost
during it", "the job's time runs out during it" and (when jobs form a chain)
"the run is cancelled during it", plus "the ref is main".  Timeout and runner
loss are per step, not per job, because *where* they strike decides what was
already published and what an ``always()`` step still does.  Everything else
follows from them, mirroring :mod:`.simulator` rule for rule.

Two questions are asked besides the promise itself.  Is there any run at all?
And, for I1 and I7, can anything be published?  A promise about publishing is
worthless in a model where publishing is impossible.
"""

from __future__ import annotations

from collections.abc import Iterator, Mapping
from dataclasses import dataclass, replace
from itertools import product
from math import prod
from typing import Protocol

from .errors import Unresolved
from .expressions import Node, evaluate, has_status_function
from .fakes import (
    CANCEL_RUN,
    FAILURE,
    JOB_TIMEOUT,
    RUNNER_LOST,
    SUCCESS,
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    Rule,
    ScriptedExecutor,
    StepResult,
    VirtualClock,
)
from .invariants import violations
from .model import Condition, Job, Step, Workflow
from .simulator import MAIN, RunRequest, Simulator, Trace

PROVABLE = ("I1", "I4", "I5", "I7")
EXHAUSTIVE_LIMIT = 100_000  # runs the exhaustive oracle is willing to act out
# Upload, download and publish steps are compared pairwise for races, so their
# number is capped.  Real workflows have a handful.
MAX_SHARING_STEPS = 128
# The outcomes a step can be given, strongest first, as the simulator ranks them.
_EVENTS = (
    ("cancel", CANCEL_RUN),
    ("timeout", JOB_TIMEOUT),
    ("lose", RUNNER_LOST),
    ("fail", FAILURE),
)
_OTHER_REF = "refs/heads/feature"


@dataclass(frozen=True)
class Cnf:
    """Clauses in conjunctive normal form, plus which variables are free."""

    num_vars: int
    clauses: tuple[tuple[int, ...], ...]
    inputs: tuple[tuple[str, int], ...]


@dataclass(frozen=True)
class Sat:
    model: Mapping[int, bool]


@dataclass(frozen=True)
class Unsat:
    pass


@dataclass(frozen=True)
class Unknown:
    """The solver gave up (a budget ran out).  It is not a proof."""

    reason: str


class Solver(Protocol):
    """All this module needs from a SAT solver."""

    def solve(self, cnf: Cnf) -> Sat | Unsat | Unknown: ...


class VacuousEncoding(Exception):
    """The circuit alone has no solution, so "UNSAT" would prove nothing."""


class SolverDisagreement(Exception):
    """The solver's model is not a model, or the simulator cannot act it out."""


def to_dimacs(cnf: Cnf) -> str:
    """The standard text form.  A pure function; writing files is the caller's."""
    lines = [f"c input {var} {name}" for name, var in cnf.inputs]
    lines.append(f"p cnf {cnf.num_vars} {len(cnf.clauses)}")
    lines += [" ".join(map(str, clause)) + " 0" for clause in cnf.clauses]
    return "\n".join(lines) + "\n"


class _Circuit:
    def __init__(self) -> None:
        self.count = 0
        self.clauses: list[tuple[int, ...]] = []
        self.inputs: list[tuple[str, int]] = []
        self.true = self.fresh()
        self.false = -self.true
        self.clauses.append((self.true,))

    def fresh(self) -> int:
        self.count += 1
        return self.count

    def input(self, name: str) -> int:
        variable = self.fresh()
        self.inputs.append((name, variable))
        return variable

    def all(self, *literals: int) -> int:
        if self.false in literals:
            return self.false
        kept = [x for x in literals if x != self.true]
        if len(kept) < 2:
            return kept[0] if kept else self.true
        gate = self.fresh()
        self.clauses += [(-gate, x) for x in kept]
        self.clauses.append((gate, *[-x for x in kept]))
        return gate

    def any(self, *literals: int) -> int:
        return -self.all(*[-x for x in literals])

    def pick(self, choose: int, then: int, otherwise: int) -> int:
        """``then if choose else otherwise``."""
        if then == otherwise:
            return then
        return self.any(self.all(choose, then), self.all(-choose, otherwise))


@dataclass(frozen=True)
class _Site:
    """Symbolic build output: is it there, was it built, was it checked?"""

    present: int
    built: int
    checked: int

    def choose(self, circuit: _Circuit, when: int, new: _Site) -> _Site:
        return _Site(
            circuit.pick(when, new.present, self.present),
            circuit.pick(when, new.built, self.built),
            circuit.pick(when, new.checked, self.checked),
        )


def _is_chain(workflow: Workflow) -> bool:
    jobs = workflow.jobs
    return all(
        a.id in workflow.ancestors(b.id) for a, b in zip(jobs, jobs[1:], strict=False)
    )


def _ref_is_free(workflow: Workflow) -> bool:
    on = workflow.triggers
    return on.dispatch or (on.push and on.branches != ("main",))


def _check_timing_independent(workflow: Workflow) -> None:
    """Refuse graphs whose result depends on which parallel job is faster."""
    touching: list[tuple[str, str, str]] = []  # (job, what, name)
    for job in workflow.jobs:
        for step in job.steps:
            if step.kind in ("upload", "download"):
                touching.append((job.id, step.kind, step.input("name", "artifact")))
            if step.kind == "publish":
                touching.append((job.id, "publish", "gh-pages"))
    if len(touching) > MAX_SHARING_STEPS:
        raise Unresolved(
            f"more than {MAX_SHARING_STEPS} upload, download and publish steps"
        )
    # Each job's ancestors are walked once, not once per pair of steps.
    before = {job_id: workflow.ancestors(job_id) for job_id, _, _ in touching}
    for first, kind_a, name_a in touching:
        for second, kind_b, name_b in touching:
            ordered = (
                first == second or first in before[second] or second in before[first]
            )
            shares = name_a == name_b and (kind_a, kind_b) != ("download", "download")
            if shares and not ordered:
                raise Unresolved(f"`{first}` and `{second}` race for `{name_a}`")


def _skipped_on_first_attempt(job: Job) -> bool:
    """A condition on ``run_attempt`` alone that is false for attempt 1."""
    node = job.condition.node if job.condition else None
    if node is None or node[0] not in ("eq", "ne"):
        return False
    if sorted(side[0] for side in node[1:]) != ["attempt", "num"]:
        return False
    return not evaluate(node, "", lambda _: True, 1)


def _first_attempt(workflow: Workflow) -> Workflow:
    """Drop jobs that cannot run on attempt 1 and that nothing depends on."""
    needed = {need for job in workflow.jobs for need in job.needs}
    jobs = tuple(
        job
        for job in workflow.jobs
        if job.id in needed or not _skipped_on_first_attempt(job)
    )
    return replace(workflow, jobs=jobs)


class Encoder:
    """One run as a circuit.  The small methods are the rules of GitHub's
    status functions; the mutation tests override them one at a time."""

    def __init__(self, workflow: Workflow, with_cancel: bool) -> None:
        if workflow.unresolved:
            raise Unresolved("; ".join(workflow.unresolved))
        on = workflow.triggers
        if not on.dispatch and on.branches and on.branches != ("main",):
            raise Unresolved("push filters other than `main` are not encoded")
        _check_timing_independent(workflow)
        self.workflow = workflow
        self.c = c = _Circuit()
        self.with_cancel = with_cancel and _is_chain(workflow)
        self.ref_main = c.input("ref-main") if _ref_is_free(workflow) else c.true
        self.cancelled = c.false  # has the run been cancelled so far?
        self.artifacts: dict[str, _Site] = {}
        self.ok: dict[str, int] = {}
        self.failed: dict[str, int] = {}
        self.faults: list[int] = []
        self.stopped: list[int] = []  # jobs that end "cancelled"
        self.published: list[tuple[int, int]] = []  # (happened, output was good)
        self.ran: dict[str, int] = {}
        for job in workflow.jobs:
            self.job(job)

    # ── conditions ──────────────────────────────────────────────────────

    def condition(self, condition: Condition | None, status) -> int:
        if condition is None:
            return status("success")
        value = self.term(condition.node, status)
        if not has_status_function(condition.node):
            return self.implicit_success(status, value)
        return value

    def implicit_success(self, status, value: int) -> int:
        return self.c.all(status("success"), value)

    def upstream(self, job: Job) -> list[str]:
        return sorted(self.workflow.ancestors(job.id))

    def job_status(self, name: str, before: int, upstream: list[str]) -> int:
        c = self.c
        if name == "always":
            return c.true
        if name == "cancelled":
            return before
        if name == "success":
            return c.all(-before, *[self.ok[a] for a in upstream])
        return c.all(-before, c.any(*[self.failed[a] for a in upstream]))

    def step_status(self, name: str, failed: int, stopped: int) -> int:
        c = self.c
        if name == "always":
            return c.true
        if name == "cancelled":
            return stopped
        return c.all(-stopped, failed if name == "failure" else -failed)

    def term(self, node: Node, status) -> int:
        c, kind = self.c, node[0]
        if kind == "call":
            return status(node[1])
        if kind == "bool":
            return c.true if node[1] else c.false
        if kind == "str":
            return c.true if node[1] else c.false
        if kind in ("ref", "attempt"):
            return c.true
        if kind == "num":
            return c.true if node[1] else c.false
        if kind == "not":
            return -self.term(node[1], status)
        if kind == "and":
            return c.all(self.term(node[1], status), self.term(node[2], status))
        if kind == "or":
            return c.any(self.term(node[1], status), self.term(node[2], status))
        # A proof covers one first attempt.
        left = ("num", 1) if node[1] == ("attempt",) else node[1]
        right = ("num", 1) if node[2] == ("attempt",) else node[2]
        if left[0] == "num" and right[0] == "num":
            same = c.true if left[1] == right[1] else c.false
            return same if kind == "eq" else -same
        if right == ("ref",):
            left, right = right, left
        if left[0] == "str" and right[0] == "str":
            same = c.true if left[1].lower() == right[1].lower() else c.false
        elif left == ("ref",) and right[0] == "str" and right[1].lower() == MAIN:
            same = self.ref_main
        else:
            raise Unresolved("only comparisons of github.ref with main are encoded")
        return same if kind == "eq" else -same

    # ── jobs and steps ──────────────────────────────────────────────────

    def job(self, job: Job) -> None:
        c = self.c
        upstream = self.upstream(job)
        before = self.cancelled

        def job_status(name: str) -> int:
            return self.job_status(name, before, upstream)

        ran = self.ran[job.id] = self.condition(job.condition, job_status)
        failed = interrupted = timed_out = lost = c.false
        nothing = _Site(c.false, c.false, c.false)
        dist = nothing
        directories: dict[str, _Site] = {}
        for step in job.steps:
            stopped = c.any(interrupted, timed_out)

            def step_status(name: str, failed=failed, stopped=stopped) -> int:
                return self.step_status(name, failed, stopped)

            # A lost runner runs nothing more, not even `always()` steps.
            runs = c.all(ran, -lost, self.condition(step.condition, step_status))
            key = f"{job.id} {step.index}"
            fails = c.input(f"fail {key}")
            lose = c.input(f"lose {key}")
            timeout = c.input(f"timeout {key}")
            cancel = c.input(f"cancel {key}") if self.with_cancel else c.false
            if step.always_fails:
                fails = c.true
            cancel_now = c.all(runs, cancel)
            timeout_now = c.all(runs, -cancel, timeout)
            lost_now = c.all(runs, -cancel, -timeout, lose)
            undisturbed = c.all(runs, -cancel, -timeout, -lose)
            attempt = c.all(undisturbed, -fails)
            old_dist = dist
            error = c.false
            if step.builds:
                dist = dist.choose(c, attempt, _Site(c.true, c.true, c.false))
            if step.checks_dist:
                error = c.all(attempt, -dist.present)
                dist = dist.choose(
                    c, c.all(attempt, dist.present), _Site(c.true, dist.built, c.true)
                )
            error = c.any(error, self.effect(job, step, attempt, dist, directories))
            failure = c.all(undisturbed, c.any(fails, error))
            unfinished = c.any(cancel_now, timeout_now, lost_now, failure)
            if step.builds:
                partial = _Site(
                    c.true, c.false, c.all(old_dist.present, old_dist.checked)
                )
                dist = dist.choose(c, unfinished, partial)
            self.faults.append(unfinished)
            interrupted = c.any(interrupted, cancel_now)
            timed_out = c.any(timed_out, timeout_now)
            lost = c.any(lost, lost_now)
            self.cancelled = c.any(self.cancelled, cancel_now)
            # `continue-on-error` forgives a failed step, not a lost runner.
            if not step.continue_on_error:
                failed = c.any(failed, failure)
            failed = c.any(failed, lost_now)
        stopped = c.any(interrupted, timed_out)
        self.ok[job.id] = c.all(ran, -failed, -stopped)
        self.failed[job.id] = c.all(ran, failed, -stopped)
        self.stopped.append(c.all(ran, stopped))

    def effect(
        self,
        job: Job,
        step: Step,
        attempt: int,
        dist: _Site,
        directories: dict[str, _Site],
    ) -> int:
        """Apply an upload, download or publish; return when it errors."""
        c = self.c
        nothing = _Site(c.false, c.false, c.false)
        if step.kind == "upload":
            name = step.input("name", "artifact")
            try:
                days = float(step.input("retention-days", "90"))
            except ValueError:
                raise Unresolved("retention-days is not a number") from None
            if days <= 0:
                raise Unresolved("retention-days is not positive")
            old = self.artifacts.get(name, nothing)
            clash = c.false if step.input("overwrite") == "true" else old.present
            strict = step.input("if-no-files-found", "warn") == "error"
            error = c.all(
                attempt,
                c.any(
                    c.all(-dist.present, c.true if strict else c.false),
                    c.all(dist.present, clash),
                ),
            )
            stored = c.all(attempt, dist.present, -clash)
            self.artifacts[name] = old.choose(c, stored, dist)
            return error
        if step.kind == "download":
            name = step.input("name")
            if not name:
                raise Unresolved("download-artifact without a `name`")
            source = self.artifacts.get(name, nothing)
            path = step.input("path", ".")
            got = c.all(attempt, source.present)
            directories[path] = directories.get(path, nothing).choose(c, got, source)
            return c.all(attempt, -source.present)
        if step.kind == "publish":
            if not step.input("github_token"):
                raise Unresolved("publishing without `github_token`")
            if not self.workflow.can_write(job):
                return attempt
            path = step.input("publish_dir", "public")
            site = directories.get(path, nothing)
            if path.rstrip("/").endswith("dist"):
                site = dist.choose(c, site.present, site)
            done = c.all(attempt, site.present)
            self.published.append((done, c.all(site.built, site.checked)))
            return c.all(attempt, -site.present)
        return c.false

    # ── the negated promises ────────────────────────────────────────────

    def broken(self, invariant: str) -> int:
        c, workflow = self.c, self.workflow
        if invariant == "I1":
            return c.any(*[c.all(done, -good) for done, good in self.published])
        if invariant == "I4":
            # Holding the token is the problem, whether or not the job runs.
            return c.any(
                *[
                    c.true
                    for job in workflow.jobs
                    if job.runs_repository_code and workflow.holds_any_write(job)
                ]
            )
        if invariant == "I5":
            red = c.any(
                *[self.failed[j.id] for j in workflow.jobs if not j.continue_on_error]
            )
            return c.all(
                c.any(*self.faults), -self.cancelled, -red, -c.any(*self.stopped)
            )
        if invariant == "I7":
            return c.all(c.any(*[done for done, _ in self.published]), -self.ref_main)
        raise ValueError(f"{invariant} is not provable; it depends on time")


def _build(
    workflow: Workflow,
    invariant: str,
    with_cancel: bool,
    encoder: type[Encoder],
) -> tuple[Encoder, Cnf, Cnf]:
    """The encoder, "the promise breaks" and "something gets published"."""
    # I4 is about who *holds* the token, so every job counts, including one
    # that only a re-run would run.  The others are about one first attempt.
    subject = workflow if invariant == "I4" else _first_attempt(workflow)
    built = encoder(subject, with_cancel)
    bad = built.broken(invariant)
    circuit = built.c
    reach = circuit.any(*[done for done, _ in built.published])
    clauses, inputs = tuple(circuit.clauses), tuple(circuit.inputs)
    return (
        built,
        Cnf(circuit.count, (*clauses, (bad,)), inputs),
        Cnf(circuit.count, (*clauses, (reach,)), inputs),
    )


def encode(
    workflow: Workflow,
    invariant: str,
    with_cancel: bool = True,
    encoder: type[Encoder] = Encoder,
) -> Cnf:
    """CNF that is satisfiable exactly when ``invariant`` can be broken."""
    return _build(workflow, invariant, with_cancel, encoder)[1]


def replay(workflow: Workflow, assignment: Mapping[str, bool]) -> Trace:
    """Act out one assignment of the inputs as concrete faults."""
    rules = []
    for job in workflow.jobs:
        for step in job.steps:
            key = f"{job.id} {step.index}"
            status = next(
                (s for name, s in _EVENTS if assignment.get(f"{name} {key}")),
                SUCCESS,
            )
            # Zero minutes: how long things take is not part of this question.
            rules.append(
                Rule(StepResult(status=status, minutes=0), job=job.id, index=step.index)
            )
    main = assignment.get("ref-main", True)
    on = workflow.triggers
    event = "push" if on.push else "workflow_dispatch"
    if not main and on.dispatch:
        event = "workflow_dispatch"
    simulator = Simulator(
        ScriptedExecutor(tuple(rules)),
        VirtualClock(),
        ArtifactStore(),
        GhPagesRemote(),
        ConcurrencyController(),
    )
    simulator.submit(
        RunRequest("replay", workflow, event=event, ref=MAIN if main else _OTHER_REF)
    )
    return simulator.run()


@dataclass(frozen=True)
class Proof:
    status: str  # proved | counterexample | unresolved
    faults: tuple[str, ...] = ()
    note: str = ""


def prove(
    workflow: Workflow,
    invariant: str,
    solver: Solver,
    with_cancel: bool = True,
    encoder: type[Encoder] = Encoder,
) -> Proof:
    """Decide ``invariant`` over the faults that :attr:`Proof.note` lists.

    A counterexample is replayed before it is believed.  An UNSAT answer is
    only as good as the solver: nothing here can check it.
    """
    try:
        built, cnf, reachable = _build(workflow, invariant, with_cancel, encoder)
    except Unresolved as problem:
        return Proof("unresolved", note=str(problem))
    # Vacuity check: without the negated promise (the last clause) there must
    # be a run at all.  A contradictory circuit would "prove" anything.
    base = Cnf(cnf.num_vars, cnf.clauses[:-1], cnf.inputs)
    possible = solver.solve(base)
    if isinstance(possible, Unsat):
        raise VacuousEncoding("the base constraints are unsatisfiable")
    if isinstance(possible, Unknown):
        return Proof("unresolved", note=f"unknown: {possible.reason}")
    _require_model(base, possible.model)
    answer = solver.solve(cnf)
    if isinstance(answer, Unknown):
        return Proof("unresolved", note=f"unknown: {answer.reason}")
    if isinstance(answer, Unsat):
        if invariant in ("I1", "I7"):
            published = solver.solve(reachable)
            if isinstance(published, Unsat):
                return Proof("unresolved", note="vacuous: publish unreachable")
            if isinstance(published, Unknown):
                return Proof("unresolved", note=f"unknown: {published.reason}")
            _require_model(reachable, published.model)
        parallel = with_cancel and not built.with_cancel
        if invariant != "I4" and parallel and any(_uses_status(workflow)):
            return Proof(
                "unresolved", note="cancellation of parallel jobs is not encoded"
            )
        return Proof("proved", note=_coverage(built, invariant))
    model = answer.model
    _require_model(cnf, model)
    assignment = {name: model.get(var, False) for name, var in cnf.inputs}
    confirm(workflow, invariant, assignment)
    chosen = tuple(
        name for name, value in assignment.items() if value is (name != "ref-main")
    )
    return Proof("counterexample", chosen)


def _coverage(built: Encoder, invariant: str) -> str:
    """Exactly what a "proved" answer covers, and what it leaves out."""
    if invariant == "I4":
        return (
            "static: the permissions and steps of every job, including jobs "
            "that only a re-run would run; no faults are involved"
        )
    covered = (
        "one run on its first attempt; any step may fail, lose its runner or "
        "hit the job time limit"
    )
    if built.with_cancel:
        covered += ", or the run be cancelled during it"
    if built.ref_main != built.c.true:
        covered += "; the ref may be another branch"
    left_out = "empty build output, artifact or remote faults, waiting, other runs"
    assumed = (
        "the build writes only its app's dist, the check inspects all of it, no "
        "action or process left running changes it afterwards, and a downloaded "
        "directory holds only the artifact"
    )
    if not built.with_cancel:
        left_out = f"cancellation of the run (not encoded here), {left_out}"
    return f"covers {covered}. Not covered: {left_out}. Assumed: {assumed}."


def _require_model(cnf: Cnf, model: Mapping[int, bool]) -> None:
    """Never trust a model: check it against every clause."""
    if not all(
        any(model.get(abs(x), False) == (x > 0) for x in clause)
        for clause in cnf.clauses
    ):
        raise SolverDisagreement("the model does not satisfy the clauses")


def confirm(
    workflow: Workflow, invariant: str, assignment: Mapping[str, bool]
) -> Trace:
    """Replay a claimed counterexample; it must really break ``invariant``."""
    trace = replay(workflow, assignment)
    if not violations(trace)[invariant]:
        raise SolverDisagreement(f"the simulator does not reproduce {invariant}")
    return trace


def _uses_status(workflow: Workflow):
    """Every condition that could run something after a cancellation."""
    for job in workflow.jobs:
        for condition in (job.condition, *[s.condition for s in job.steps]):
            if condition is not None and condition.node is not None:
                yield has_status_function(condition.node)


def outcomes(workflow: Workflow, with_cancel: bool = True) -> Iterator[Trace]:
    """Act out *every* choice, one trace each.

    Each step gets one outcome: success or one of the events.  Combinations of
    events on one step add nothing, since the strongest one wins.
    """
    names = [name for name, _ in encode(workflow, "I5", with_cancel).inputs]
    choices: dict[str, list[str]] = {}
    for name in names:
        if name != "ref-main":
            event, key = name.split(" ", 1)
            choices.setdefault(key, [""]).append(f"{event} {key}")
    if "ref-main" in names:
        choices["ref"] = ["", "ref-main"]
    if prod(len(options) for options in choices.values()) > EXHAUSTIVE_LIMIT:
        raise ValueError(f"{len(names)} inputs is too many to enumerate")
    for picked in product(*choices.values()):
        yield replay(workflow, {name: name in picked for name in names})


def exhaustive(workflow: Workflow, with_cancel: bool = True) -> set[str]:
    """Simulate every choice; return the provable invariants that break."""
    found: set[str] = set()
    for trace in outcomes(workflow, with_cancel):
        found |= {name for name, items in violations(trace).items() if items}
    return found & set(PROVABLE)
