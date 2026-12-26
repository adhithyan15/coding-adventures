"""Every gate, checked against its full truth table."""

from __future__ import annotations

from itertools import product

import pytest

from coding_adventures_sat_solver import (
    CnfBuilder,
    LiteralError,
    ResourceLimitError,
    Sat,
    Solver,
    SolverConfig,
    Unsat,
    negate,
)

GATES = [
    ("and_", 2, lambda a, b: a and b),
    ("or_", 2, lambda a, b: a or b),
    ("implies", 2, lambda a, b: (not a) or b),
    ("equiv", 2, lambda a, b: a == b),
    ("not_", 1, lambda a: not a),
    ("ite", 3, lambda c, t, e: t if c else e),
]


@pytest.mark.parametrize(("name", "arity", "truth"), GATES)
def test_gate_matches_truth_table(name, arity, truth) -> None:
    builder = CnfBuilder(Solver())
    inputs = [builder.new_lit() for _ in range(arity)]
    out = getattr(builder, name)(*inputs)
    for values in product([False, True], repeat=arity):
        fixed = [x if v else negate(x) for x, v in zip(inputs, values, strict=True)]
        result = builder.solver.solve(fixed)
        assert isinstance(result, Sat)
        assert result.value(out) is bool(truth(*values))
        # The other output value is impossible: the gate binds both ways.
        wrong = negate(out) if truth(*values) else out
        assert isinstance(builder.solver.solve([*fixed, wrong]), Unsat)


def test_constants() -> None:
    builder = CnfBuilder(Solver())
    yes, no = builder.true_lit(), builder.false_lit()
    result = builder.solver.solve()
    assert result.value(yes) and not result.value(no)


def test_proving_a_property() -> None:
    """De Morgan: assume the claim is false; Unsat is the proof."""
    b = CnfBuilder(Solver())
    p, q = b.new_lit(), b.new_lit()
    claim = b.equiv(negate(b.and_(p, q)), b.or_(negate(p), negate(q)))
    assert isinstance(b.solver.solve([negate(claim)]), Unsat)
    false_claim = b.equiv(b.and_(p, q), b.or_(p, q))
    assert isinstance(b.solver.solve([negate(false_claim)]), Sat)


@pytest.mark.parametrize(("name", "arity", "truth"), GATES)
def test_unallocated_operands_are_refused(name, arity, truth) -> None:
    builder = CnfBuilder(Solver())
    good = builder.new_lit()
    for slot in range(arity):
        operands = [good] * arity
        operands[slot] = 2  # variable 1 does not exist yet
        before = builder.solver.n_vars
        with pytest.raises(LiteralError):
            getattr(builder, name)(*operands)
        assert builder.solver.n_vars == before


@pytest.mark.parametrize(
    "config",
    [
        SolverConfig(max_vars=2),
        SolverConfig(max_clauses=1),
        SolverConfig(max_input_literals=4),
        SolverConfig(max_stored_literals=4),
    ],
)
@pytest.mark.parametrize("name", ["and_", "or_", "equiv", "ite"])
def test_gates_are_failure_atomic(config, name) -> None:
    builder = CnfBuilder(Solver(config))
    a, b = builder.new_lit(), builder.new_lit()
    args = (a, b, a) if name == "ite" else (a, b)
    with pytest.raises(ResourceLimitError):
        getattr(builder, name)(*args)
    assert (builder.solver.n_vars, builder.solver.n_clauses) == (2, 0)
