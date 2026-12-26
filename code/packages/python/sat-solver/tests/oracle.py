"""An independent, obviously-correct reference: try every assignment.

It deliberately shares no code with the solver (no literal helpers either).
"""

from __future__ import annotations

from collections.abc import Sequence


def holds(lit: int, mask: int) -> bool:
    """Truth of a packed literal when bit ``v`` of ``mask`` is variable v."""
    return bool((mask >> (lit // 2)) & 1) != (lit % 2 == 1)


def brute_force(
    num_vars: int, clauses: Sequence[Sequence[int]], assumptions: Sequence[int] = ()
) -> bool:
    """Is there any assignment satisfying clauses and assumptions?"""
    assert num_vars <= 16
    return any(
        all(holds(lit, mask) for lit in assumptions)
        and all(any(holds(lit, mask) for lit in clause) for clause in clauses)
        for mask in range(1 << num_vars)
    )


def satisfies(model: Sequence[bool], clauses: Sequence[Sequence[int]]) -> bool:
    return all(any(model[x // 2] != (x % 2 == 1) for x in c) for c in clauses)
