"""A Conflict-Driven Clause Learning (CDCL) SAT solver.

The problem: given clauses such as ``(x0 OR NOT x1) AND (x1 OR x2)``, find
values that make every clause true, or show that none exist.  Think of filling
in a sudoku:

1. **Propagate.**  A clause with all but one literal false forces the last one.
   (*Unit propagation*, done with *two watched literals* so that only clauses
   which might have become unit are looked at.)
2. **Decide.**  When nothing is forced, guess a variable.  The guess is a new
   *decision level*.
3. **Learn.**  When a clause becomes all false (a *conflict*), walk the chain of
   forcings backwards to the *first unique implication point* (1-UIP), and
   record a new clause that forbids the combination that caused it.
4. **Backjump** to the level where the new clause forces something, skipping
   guesses that had nothing to do with the conflict.

If a conflict happens with no guesses at all, the formula is unsatisfiable.

The *trail* is the list of literals made true, in order::

    trail      [ x3 | x0, NOT x5 | x1, x2 ]
                root  level 1      level 2
    trail_lim  [ 1, 3 ]        where each level starts
    qhead      the next trail literal not yet propagated

**Assumptions** are literals that are decided first, one per level.  If they
cannot all hold, the answer is ``Unsat`` with a *core*: a subset of the
assumptions that is already contradictory with the clauses.

**Honesty about bounds.**  Each ``solve`` call may be limited in conflicts,
decisions and propagation steps.  Hitting a limit gives ``Unknown``, never a
guess.  ``Unsat`` is only returned for a contradiction actually derived.
"""

from __future__ import annotations

from collections.abc import Callable, Iterable
from dataclasses import dataclass
from functools import wraps
from itertools import islice

from .errors import LiteralError, ResourceLimitError, SatError, SolverPoisoned
from .heap import VarHeap
from .literals import LBool, check_literal

# Results of propagation that are not a clause index.
_NO_CONFLICT = -1
_OUT_OF_STEPS = -2
# "This variable was decided, not forced."
_DECISION = -1

_HARD_MAX_VARS = 1 << 20
_HARD_MAX_CLAUSES = 1 << 20
_HARD_MAX_LITERALS = 1 << 24


@dataclass(frozen=True)
class Sat:
    """Satisfiable.  ``model[v]`` is the value of variable ``v``."""

    model: tuple[bool, ...]

    def value(self, lit: int) -> bool:
        """The truth of a literal under this model."""
        check_literal(lit)
        if lit >> 1 >= len(self.model):
            raise LiteralError("literal's variable is not in this model")
        return self.model[lit >> 1] != bool(lit & 1)


@dataclass(frozen=True)
class Unsat:
    """Unsatisfiable.  ``core`` is a sufficient subset of the assumptions
    (empty if the clauses alone are contradictory); it need not be minimal."""

    core: tuple[int, ...] = ()


@dataclass(frozen=True)
class Unknown:
    """A bound was hit first.  ``reason``: ``"conflicts"``, ``"decisions"``,
    ``"steps"`` or ``"memory"``."""

    reason: str


SolveResult = Sat | Unsat | Unknown


def _check_ceiling(value: object, name: str, hard: int, low: int = 1) -> None:
    if type(value) is not int or not low <= value <= hard:
        raise LiteralError(f"{name} must be an int in [{low}, {hard}]")


@dataclass(frozen=True)
class SolverConfig:
    """State ceilings (may be lowered, never raised) and search tuning.

    The tuning knobs exist so that tests can force restarts, rescaling and
    clause deletion quickly; production code should keep the defaults.
    """

    max_vars: int = _HARD_MAX_VARS
    max_clauses: int = _HARD_MAX_CLAUSES
    max_input_literals: int = _HARD_MAX_LITERALS
    max_stored_literals: int = _HARD_MAX_LITERALS
    restart_base: int = 100
    learnt_limit: int = 2000
    var_decay: float = 0.95

    def __post_init__(self) -> None:
        _check_ceiling(self.max_vars, "max_vars", _HARD_MAX_VARS, low=0)
        _check_ceiling(self.max_clauses, "max_clauses", _HARD_MAX_CLAUSES)
        _check_ceiling(
            self.max_input_literals, "max_input_literals", _HARD_MAX_LITERALS
        )
        _check_ceiling(
            self.max_stored_literals, "max_stored_literals", _HARD_MAX_LITERALS
        )
        _check_ceiling(self.restart_base, "restart_base", _HARD_MAX_LITERALS)
        _check_ceiling(self.learnt_limit, "learnt_limit", _HARD_MAX_LITERALS)
        if not isinstance(self.var_decay, float) or not 0 < self.var_decay <= 1:
            raise LiteralError("var_decay must be a float in (0, 1]")


def luby(index: int) -> int:
    """The Luby restart sequence, from index 0: 1 1 2 1 1 2 4 1 1 2 ...

    Term ``i`` (one-based) is ``2**(k-1)`` when ``i = 2**k - 1``; otherwise the
    sequence repeats itself from the start of the current block.
    """
    position = index + 1
    while True:
        k = position.bit_length()
        if position == (1 << k) - 1:
            return 1 << (k - 1)
        position -= (1 << (k - 1)) - 1


def _check_budget(value: int | None, name: str) -> None:
    if value is not None and (type(value) is not int or value < 0):
        raise LiteralError(f"{name} must be None or a non-negative int")


def _guarded[**P, R](method: Callable[P, R]) -> Callable[P, R]:
    """Poison the solver if anything but a :class:`SatError` escapes ``method``.

    A ``SatError`` is a deliberate refusal, raised before any state changes.
    Anything else (even ``KeyboardInterrupt``) may have struck between two
    halves of an update, so every later call is refused.
    """

    @wraps(method)
    def call(*args: P.args, **kwargs: P.kwargs) -> R:
        solver = args[0]
        if solver._poisoned:
            raise SolverPoisoned("an earlier call was interrupted; discard solver")
        try:
            return method(*args, **kwargs)
        except SatError:
            raise
        except BaseException:
            solver._poisoned = True
            raise

    return call


class Solver:
    """An incremental CDCL solver.

    Clauses can be added between calls to :meth:`solve`; learnt clauses are
    kept.  Between calls the solver is always at decision level 0.
    """

    def __init__(self, config: SolverConfig | None = None) -> None:
        self._config = config if config is not None else SolverConfig()
        self._poisoned = False  # see _guarded

        # Per variable.
        self._assigns: list[int] = []  # 1, -1 or 0 (LBool)
        self._level: list[int] = []
        self._reason: list[int] = []  # clause index, or _DECISION
        self._phase: list[bool] = []  # last value, reused by the next guess
        self._activity: list[float] = []
        self._order = VarHeap(self._activity)

        # Clause arena.  A clause is a list whose first two literals are
        # watched.  Deleted slots are None and are recycled.
        self._clauses: list[list[int] | None] = []
        self._learnt: set[int] = set()
        self._age: dict[int, int] = {}  # learnt index -> conflict that made it
        self._free: list[int] = []
        # watches[l]: clauses watching literal l, visited when l turns false.
        # Each entry is (clause index, "blocker" literal): if the blocker is
        # already true the clause need not be opened.
        self._watches: list[list[tuple[int, int]]] = []

        self._trail: list[int] = []
        self._trail_lim: list[int] = []
        self._qhead = 0

        self._var_inc = 1.0
        self._learnt_limit = self._config.learnt_limit
        self._input_clauses = 0
        self._input_literals = 0
        self._learnt_literals = 0
        self._ok = True

        #: Cumulative statistics.
        self.conflicts = 0
        self.decisions = 0
        self.propagations = 0
        self.restarts = 0

    # --- inspection ----------------------------------------------------------

    @property
    @_guarded
    def n_vars(self) -> int:
        """Allocated variables."""
        return len(self._assigns)

    @property
    @_guarded
    def n_clauses(self) -> int:
        """Stored clauses of two or more literals, including learnt ones."""
        return len(self._clauses) - len(self._free)

    @property
    @_guarded
    def okay(self) -> bool:
        """False once the clauses are known contradictory on their own."""
        return self._ok

    @_guarded
    def value(self, lit: int) -> LBool:
        """The value forced at root level (``UNDEF`` if not forced)."""
        check_literal(lit)
        if lit >> 1 >= len(self._assigns):
            return LBool.UNDEF
        return LBool(self._value(lit))

    def _value(self, lit: int) -> int:
        value = self._assigns[lit >> 1]
        return -value if lit & 1 else value

    # --- construction --------------------------------------------------------

    @_guarded
    def require_capacity(
        self, variables: int = 0, clauses: int = 0, literals: int = 0
    ) -> None:
        """Raise :class:`ResourceLimitError` unless this much more would fit.

        Lets a caller that makes several additions (a Tseitin gate) check them
        all first, so that it never stops half way.
        """
        config = self._config
        if self.n_vars + variables > config.max_vars:
            raise ResourceLimitError("variable ceiling exceeded")
        if self._input_clauses + clauses > config.max_clauses:
            raise ResourceLimitError("clause ceiling exceeded")
        if self._input_literals + literals > config.max_input_literals:
            raise ResourceLimitError("input literal ceiling exceeded")
        stored = self._input_literals + self._learnt_literals
        if stored + literals > config.max_stored_literals:
            raise ResourceLimitError("stored literal ceiling exceeded")

    @_guarded
    def new_var(self) -> int:
        """Allocate and return the next variable."""
        self.require_capacity(variables=1)
        var = len(self._assigns)
        self._assigns.append(0)
        self._level.append(0)
        self._reason.append(_DECISION)
        self._phase.append(False)
        self._activity.append(0.0)
        self._watches.append([])
        self._watches.append([])
        self._order.insert(var)
        return var

    def _collect(self, literals: Iterable[int], limit: int) -> list[int]:
        # islice bounds the read, so an endless iterator cannot hang us.
        lits = list(islice(literals, limit + 1))
        if len(lits) > limit:
            raise ResourceLimitError("too many literals in one request")
        for lit in lits:
            check_literal(lit)
        return lits

    def _grow_to(self, lits: list[int], clauses: int, literals: int) -> None:
        """Allocate the variables ``lits`` mentions, after checking all quotas."""
        needed = max((lit >> 1 for lit in lits), default=-1) + 1
        extra = max(0, needed - self.n_vars)
        self.require_capacity(extra, clauses, literals)
        for _ in range(extra):
            self.new_var()

    @_guarded
    def add_clause(self, literals: Iterable[int]) -> bool:
        """Require at least one of ``literals``.  False if now contradictory.

        Unknown variables are allocated.  The request is validated in full
        before anything changes.
        """
        lits = self._collect(literals, self._config.max_input_literals)
        self._grow_to(lits, clauses=1, literals=len(lits))
        self._input_clauses += 1
        self._input_literals += len(lits)
        if not self._ok:
            return False

        # Between solves every assignment is a root fact, so: a true literal
        # satisfies the clause for good, a false one can never help.
        kept: list[int] = []
        seen: set[int] = set()
        for lit in lits:
            value = self._value(lit)
            if value == 1 or lit ^ 1 in seen:
                return True  # already satisfied, or (x OR NOT x)
            if value == 0 and lit not in seen:
                seen.add(lit)
                kept.append(lit)

        if not kept:
            self._ok = False
            return False
        if len(kept) == 1:
            self._assign(kept[0], _DECISION)
            self._propagate(None)
            return self._ok
        self._attach(kept)
        return True

    def _attach(self, lits: list[int]) -> int:
        """Store a clause (two or more literals) and watch its first two."""
        if self._free:
            index = self._free.pop()
            self._clauses[index] = lits
        else:
            index = len(self._clauses)
            self._clauses.append(lits)
        self._watches[lits[0]].append((index, lits[1]))
        self._watches[lits[1]].append((index, lits[0]))
        return index

    # --- trail ---------------------------------------------------------------

    def _assign(self, lit: int, reason: int) -> None:
        var = lit >> 1
        value = not lit & 1
        self._assigns[var] = 1 if value else -1
        self._phase[var] = value
        self._level[var] = len(self._trail_lim)
        self._reason[var] = reason
        self._trail.append(lit)

    def _backjump(self, level: int) -> None:
        """Undo every assignment above ``level``."""
        if len(self._trail_lim) <= level:
            return
        start = self._trail_lim[level]
        for lit in self._trail[start:]:
            var = lit >> 1
            self._assigns[var] = 0
            self._reason[var] = _DECISION
            self._order.insert(var)
        del self._trail[start:]
        del self._trail_lim[level:]
        # Anything below the cut that was not yet propagated stays pending.
        self._qhead = min(self._qhead, len(self._trail))

    # --- propagation ---------------------------------------------------------

    @_guarded
    def propagate(self) -> bool:
        """Propagate pending root facts.  True if they are contradictory."""
        if self._ok:
            self._propagate(None)
        return not self._ok

    def _propagate(self, step_limit: int | None) -> int:
        """Return a conflicting clause index, ``_NO_CONFLICT`` or
        ``_OUT_OF_STEPS`` (``step_limit`` bounds ``self.propagations``)."""
        clauses = self._clauses
        watches = self._watches
        value = self._value
        while self._qhead < len(self._trail):
            # Check *before* taking the literal, so nothing is lost.
            if step_limit is not None and self.propagations >= step_limit:
                return _OUT_OF_STEPS
            false_lit = self._trail[self._qhead] ^ 1
            self._qhead += 1
            self.propagations += 1

            watching = watches[false_lit]
            keep: list[tuple[int, int]] = []
            for position, entry in enumerate(watching):
                index, blocker = entry
                if value(blocker) == 1:
                    keep.append(entry)
                    continue
                clause = clauses[index]
                assert clause is not None  # deletion removes its watchers
                # Put the false literal second.
                if clause[0] == false_lit:
                    clause[0], clause[1] = clause[1], false_lit
                first = clause[0]
                if first != blocker and value(first) == 1:
                    keep.append((index, first))
                    continue
                # Find another literal that is not false and watch that.
                for k in range(2, len(clause)):
                    if value(clause[k]) != -1:
                        clause[1], clause[k] = clause[k], false_lit
                        watches[clause[1]].append((index, first))
                        break
                else:
                    # Every other literal is false: unit or conflict.
                    keep.append(entry)
                    if value(first) == -1:
                        keep.extend(watching[position + 1 :])
                        watches[false_lit] = keep
                        self._qhead = len(self._trail)
                        if not self._trail_lim:
                            self._ok = False  # contradiction with no guesses
                        return index
                    self._assign(first, index)
            watches[false_lit] = keep
        return _NO_CONFLICT

    # --- learning ------------------------------------------------------------

    def _bump(self, var: int) -> None:
        self._activity[var] += self._var_inc
        self._order.update(var)

    def _decay(self) -> None:
        # Growing the increment is the same as shrinking every old score.
        self._var_inc /= self._config.var_decay
        if self._var_inc > 1e100:
            for var, score in enumerate(self._activity):
                self._activity[var] = score * 1e-100
            self._var_inc *= 1e-100

    def _analyze(self, conflict: int) -> tuple[list[int], int]:
        """First-UIP analysis: the learnt clause and the level to return to.

        Start from the conflicting clause and repeatedly *resolve* it with the
        reason of the most recently forced literal in it, until only one
        literal of the current level is left.  That literal's negation goes
        first in the learnt clause, and is forced after the backjump.
        """
        current = len(self._trail_lim)
        seen: set[int] = set()
        learnt = [0]  # slot 0 is filled with the asserting literal at the end
        pending = 0
        position = len(self._trail) - 1
        clause_index = conflict
        skip = -1
        while True:
            clause = self._clauses[clause_index]
            assert clause is not None  # reasons are never deleted
            for lit in clause:
                var = lit >> 1
                if var == skip or var in seen or self._level[var] == 0:
                    continue
                seen.add(var)
                self._bump(var)
                if self._level[var] == current:
                    pending += 1
                else:
                    learnt.append(lit)
            while self._trail[position] >> 1 not in seen:
                position -= 1
            resolved = self._trail[position]
            position -= 1
            skip = resolved >> 1
            pending -= 1
            if pending == 0:
                break
            clause_index = self._reason[skip]
        learnt[0] = resolved ^ 1

        level = 0
        for i in range(1, len(learnt)):
            if self._level[learnt[i] >> 1] > level:
                level = self._level[learnt[i] >> 1]
                learnt[1], learnt[i] = learnt[i], learnt[1]  # watch the deepest
        return learnt, level

    def _reduce_learnt(self) -> None:
        """Forget the older half of the long learnt clauses.

        Learnt clauses are consequences of the input, so forgetting one never
        changes an answer.  A clause that is the reason for a current
        assignment is *locked* and stays.
        """
        locked = {self._reason[lit >> 1] for lit in self._trail}
        candidates: list[int] = []
        for index in sorted(self._learnt, key=self._age.__getitem__):
            clause = self._clauses[index]
            assert clause is not None
            if index not in locked and len(clause) > 2:
                candidates.append(index)
        doomed = set(candidates[: len(candidates) // 2])
        for index in doomed:
            clause = self._clauses[index]
            assert clause is not None
            self._learnt_literals -= len(clause)
            self._clauses[index] = None
            self._learnt.discard(index)
            del self._age[index]
            self._free.append(index)
        if doomed:
            self._watches = [
                [entry for entry in entries if entry[0] not in doomed]
                for entries in self._watches
            ]
        self._learnt_limit += self._learnt_limit // 10 + 1

    def _learn(self, learnt: list[int]) -> bool:
        """Store and assert a learnt clause.  False if it does not fit."""
        if len(learnt) == 1:
            self._assign(learnt[0], _DECISION)
            return True
        stored = self._input_literals + self._learnt_literals + len(learnt)
        if stored > self._config.max_stored_literals:
            self._reduce_learnt()
            stored = self._input_literals + self._learnt_literals + len(learnt)
            if stored > self._config.max_stored_literals:
                return False
        index = self._attach(learnt)
        self._learnt.add(index)
        self._age[index] = self.conflicts
        self._learnt_literals += len(learnt)
        self._assign(learnt[0], index)
        if len(self._learnt) >= self._learnt_limit:
            self._reduce_learnt()
        return True

    def _core(self, seeds: list[int], assumptions: list[int]) -> tuple[int, ...]:
        """Which assumptions led to the literals in ``seeds``?

        Walk the trail backwards through reasons until only decisions are
        left.  Only called while every decision is an assumption.
        """
        wanted = {lit >> 1 for lit in seeds if self._level[lit >> 1] > 0}
        used: set[int] = set()
        for lit in reversed(self._trail):
            var = lit >> 1
            if var not in wanted:
                continue
            reason = self._reason[var]
            if reason == _DECISION:
                used.add(lit)
                continue
            clause = self._clauses[reason]
            assert clause is not None
            wanted.update(q >> 1 for q in clause if self._level[q >> 1] > 0)
        return tuple(dict.fromkeys(a for a in assumptions if a in used))

    # --- search --------------------------------------------------------------

    @_guarded
    def reset(self) -> None:
        """Return to decision level 0 (``solve`` already does this itself)."""
        self._backjump(0)

    @_guarded
    def solve(
        self,
        assumptions: Iterable[int] = (),
        *,
        max_conflicts: int | None = None,
        max_decisions: int | None = None,
        max_steps: int | None = None,
    ) -> SolveResult:
        """Decide the clauses under ``assumptions``, within the given bounds.

        ``max_conflicts``: conflicts that may be analysed in this call.
        ``max_decisions``: heuristic guesses (assumptions are not counted).
        ``max_steps``: trail literals propagated.  ``None`` means unbounded.
        """
        _check_budget(max_conflicts, "max_conflicts")
        _check_budget(max_decisions, "max_decisions")
        _check_budget(max_steps, "max_steps")
        assumed = self._collect(assumptions, self._config.max_input_literals)
        self._grow_to(assumed, clauses=0, literals=0)
        if not self._ok:
            return Unsat()
        step_limit = None if max_steps is None else self.propagations + max_steps
        try:
            return self._search(assumed, max_conflicts, max_decisions, step_limit)
        finally:
            self._backjump(0)

    def _search(
        self,
        assumptions: list[int],
        max_conflicts: int | None,
        max_decisions: int | None,
        step_limit: int | None,
    ) -> SolveResult:
        conflicts = 0
        decisions = 0
        restart = 0
        until_restart = self._config.restart_base * luby(restart)
        while True:
            conflict = self._propagate(step_limit)
            if conflict == _OUT_OF_STEPS:
                return Unknown("steps")

            if conflict != _NO_CONFLICT:
                if not self._trail_lim:
                    return Unsat()
                if max_conflicts is not None and conflicts >= max_conflicts:
                    return Unknown("conflicts")
                conflicts += 1
                self.conflicts += 1
                # All levels so far are assumptions: they are to blame.
                if len(self._trail_lim) <= len(assumptions):
                    clause = self._clauses[conflict]
                    assert clause is not None
                    return Unsat(self._core(clause, assumptions))

                learnt, level = self._analyze(conflict)
                self._backjump(level)
                if not self._learn(learnt):
                    return Unknown("memory")
                self._decay()
                until_restart -= 1
                if until_restart <= 0:
                    restart += 1
                    self.restarts += 1
                    until_restart = self._config.restart_base * luby(restart)
                    self._backjump(0)
                continue

            depth = len(self._trail_lim)
            if depth < len(assumptions):
                lit = assumptions[depth]
                value = self._value(lit)
                if value == -1:
                    core = self._core([lit], assumptions)
                    if lit not in core:
                        core += (lit,)
                    return Unsat(core)
                self._trail_lim.append(len(self._trail))
                if value == 0:
                    self._assign(lit, _DECISION)
                continue

            var = self._next_variable()
            if var is None:
                return Sat(tuple(value == 1 for value in self._assigns))
            if max_decisions is not None and decisions >= max_decisions:
                self._order.insert(var)
                return Unknown("decisions")
            decisions += 1
            self.decisions += 1
            self._trail_lim.append(len(self._trail))
            self._assign(2 * var + (0 if self._phase[var] else 1), _DECISION)

    def _next_variable(self) -> int | None:
        while len(self._order):
            var = self._order.pop()
            if self._assigns[var] == 0:
                return var
        return None
