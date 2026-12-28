"""Prove properties of the publisher's retry loop, over every server behaviour.

:mod:`.publisher` answers "what happens if the second push loses its reply?".
Here the question is "is there *any* sequence of rival writers and network
failures, over all five pushes, that makes the publisher overwrite somebody or
claim success without publishing?".  Each push has seven free booleans::

    rival_other  another writer changes another directory before the push
    rival_same   another writer changes our directory before the push
    forbidden    the server refuses the ref update (403)
    net_before   the push fails before the ref is updated
    net_after    the reply is lost after the ref was updated
    after        another writer changes another directory after the push
    fetch_fail   the fetch that follows a failed push fails too

plus one ``clone_fail``.  The loop is unrolled five times into a circuit whose
state is five bits: still running, is the branch past our base (``stale``), is
our commit the tip (``at_tip``), does our directory differ between base and tip
(``changed``), and is our commit on the branch (``landed``).

The equations are written once, against a tiny "logic" interface, and used
twice: on literals to build clauses for the solver, and on Python booleans
(:class:`Booleans`) so that a test can compare them exhaustively with
:mod:`.publisher`.

Assumed, as in the script: a push is atomic and fast-forward only, and our
files differ from what the branch has (otherwise there is nothing to publish).
"""

from __future__ import annotations

from collections.abc import Callable, Mapping
from dataclasses import dataclass, field

from .sat import Cnf, Proof, Solver, Unknown, Unsat, VacuousEncoding, _Circuit

ATTEMPTS = 5
PUSH_INPUTS = (
    "rival_other",
    "rival_same",
    "forbidden",
    "net_before",
    "net_after",
    "after",
    "fetch_fail",
)


class Booleans:
    """The circuit's interface on plain ``True`` and ``False``."""

    true, false = True, False

    @staticmethod
    def all(*values: bool) -> bool:
        return all(values)

    @staticmethod
    def any(*values: bool) -> bool:
        return any(values)

    @staticmethod
    def no(value: bool) -> bool:
        return not value


class Literals(_Circuit):
    """The same interface on CNF literals."""

    @staticmethod
    def no(literal: int) -> int:
        return -literal


@dataclass
class Run:
    """What one symbolic publish did."""

    green: object
    landed: object
    pushes_that_landed: list = field(default_factory=list)


class Loop:
    """The publisher's loop.  The mutation tests override one rule at a time."""

    def __init__(self, logic, attempts: int = ATTEMPTS) -> None:
        self.logic = logic
        self.attempts = attempts

    def replays(self, moved, changed):
        """Reset to the new tip and try again: only if ours is untouched."""
        return self.logic.all(moved, self.logic.no(changed))

    def run(self, value: Callable[[str], object]) -> Run:
        """``value`` maps an input name to a literal or a boolean."""
        lg = self.logic
        no, land_list = lg.no, []
        alive = no(value("clone_fail"))
        stale = at_tip = changed = landed = green = lg.false
        for push in range(1, self.attempts + 1):
            v = {name: value(f"{name} {push}") for name in PUSH_INPUTS}
            rival = lg.all(alive, lg.any(v["rival_other"], v["rival_same"]))
            stale = lg.any(stale, rival)
            at_tip = lg.all(at_tip, no(rival))
            changed = lg.any(changed, lg.all(alive, v["rival_same"]))
            blocked = lg.any(v["forbidden"], v["net_before"])
            # A fast-forward, or "Everything up-to-date".
            accepts = lg.all(alive, no(blocked), lg.any(at_tip, no(stale)))
            lands = lg.all(accepts, no(landed))
            land_list.append(lands)
            landed = lg.any(landed, lands)
            # Now the tip is ours, and base..tip differs in our directory.
            stale = lg.any(stale, lands)
            at_tip = lg.any(at_tip, lands)
            changed = lg.any(changed, lands)
            reported = lg.all(accepts, no(v["net_after"]))
            green = lg.any(green, reported)
            failing = lg.all(alive, no(reported))
            late = lg.all(failing, v["after"])
            stale = lg.any(stale, late)
            at_tip = lg.all(at_tip, no(late))
            fetched = lg.all(failing, no(v["fetch_fail"]))
            sees_ours = lg.all(fetched, at_tip)
            green = lg.any(green, sees_ours)
            moved = lg.all(fetched, no(at_tip), stale)
            replay = self.replays(moved, changed)
            refuse = lg.all(moved, no(replay))
            stale = lg.all(stale, no(replay))
            changed = lg.all(changed, no(replay))
            alive = lg.all(failing, no(sees_ours), no(refuse))
        return Run(green, landed, land_list)


def _any_of(lg, value, name: str, upto: int) -> object:
    return lg.any(*[value(f"{name} {push}") for push in range(1, upto + 1)])


def _green_means_published(loop: Loop, run: Run, value):
    return loop.logic.all(run.green, loop.logic.no(run.landed))


def _never_overwrites(loop: Loop, run: Run, value):
    """Landing after someone else changed our directory."""
    lg = loop.logic
    return lg.any(
        *[
            lg.all(lands, _any_of(lg, value, "rival_same", push))
            for push, lands in enumerate(run.pushes_that_landed, 1)
        ]
    )


def _red_but_published_only_by_a_lost_reply(loop: Loop, run: Run, value):
    lg = loop.logic
    return lg.all(
        run.landed,
        lg.no(run.green),
        lg.no(_any_of(lg, value, "net_after", loop.attempts)),
    )


def _lands_at_most_once(loop: Loop, run: Run, value):
    lg = loop.logic
    twice, once = [], lg.false
    for lands in run.pushes_that_landed:
        twice.append(lg.all(once, lands))
        once = lg.any(once, lands)
    return lg.any(*twice)


def _other_directories_never_stop_it(loop: Loop, run: Run, value):
    """Red although only other directories moved and one push was undisturbed."""
    lg = loop.logic
    harmless = [
        lg.no(_any_of(lg, value, name, loop.attempts))
        for name in ("rival_same", "forbidden", "net_after", "after", "fetch_fail")
    ]
    clean = [
        lg.no(lg.any(value(f"rival_other {p}"), value(f"net_before {p}")))
        for p in range(1, loop.attempts + 1)
    ]
    return lg.all(
        lg.no(value("clone_fail")), *harmless, lg.any(*clean), lg.no(run.green)
    )


PROPERTIES: Mapping[str, Callable] = {
    "green means published": _green_means_published,
    "never overwrites our directory": _never_overwrites,
    "red but published only by a lost reply": _red_but_published_only_by_a_lost_reply,
    "lands at most once": _lands_at_most_once,
    "other directories never stop it": _other_directories_never_stop_it,
}


def prove_publisher(
    name: str,
    solver: Solver,
    loop: type[Loop] = Loop,
    attempts: int = ATTEMPTS,
) -> Proof:
    """Assert the property is broken; UNSAT is a proof.

    As in :func:`.sat.prove`, "green", "red" and "landed" must each be
    reachable first: a promise about a loop that cannot run proves nothing.
    """
    circuit = Literals()
    variables: dict[str, int] = {}

    def value(key: str) -> int:
        if key not in variables:
            variables[key] = circuit.input(key)
        return variables[key]

    machine = loop(circuit, attempts)
    run = machine.run(value)
    bad = PROPERTIES[name](machine, run, value)
    clauses, inputs = tuple(circuit.clauses), tuple(circuit.inputs)

    def solve(literal: int):
        return solver.solve(Cnf(circuit.count, (*clauses, (literal,)), inputs))

    for reach in (run.green, -run.green, run.landed):
        answer = solve(reach)
        if isinstance(answer, Unsat):
            raise VacuousEncoding("the publisher circuit cannot reach an outcome")
        if isinstance(answer, Unknown):
            return Proof("unresolved", note=f"unknown: {answer.reason}")
    answer = solve(bad)
    if isinstance(answer, Unknown):
        return Proof("unresolved", note=f"unknown: {answer.reason}")
    if isinstance(answer, Unsat):
        return Proof("proved", note=f"all server behaviour over {attempts} pushes")
    chosen = tuple(n for n, var in inputs if answer.model.get(var, False))
    return Proof("counterexample", chosen)
