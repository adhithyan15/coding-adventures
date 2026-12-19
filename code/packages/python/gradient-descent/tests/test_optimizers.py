"""Executable examples for the ML02 stochastic-gradient update."""

from __future__ import annotations

import math
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from gradient_descent import sgd


def _assert_allclose(
    actual: list[float], expected: list[float], rel: float = 1e-6, abs_tol: float = 1e-12
) -> None:
    assert len(actual) == len(expected), f"length mismatch: {len(actual)} != {len(expected)}"
    for a, e in zip(actual, expected, strict=True):
        assert math.isclose(a, e, rel_tol=rel, abs_tol=abs_tol), (
            f"expected {expected!r}, got {actual!r}"
        )


@contextmanager
def _raises(exc_type: type[BaseException], match: str | None = None) -> Iterator[None]:
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(f"Pattern {match!r} did not match {str(exc)!r}") from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def test_sgd_matches_the_ml02_parity_vector() -> None:
    """Each coordinate takes one independent step opposite its gradient."""
    result = sgd(
        weights=[1.0, -0.5, 2.0],
        gradients=[0.1, -0.2, 0.0],
        learning_rate=0.1,
    )

    _assert_allclose(result, [0.99, -0.48, 2.0])


_FORMULA_CASES: list[tuple[list[float], list[float], float, list[float]]] = [
    ([4.0], [2.0], 0.25, [3.5]),
    ([1.0, -2.0], [-3.0, 4.0], 0.5, [2.5, -4.0]),
    ([1.0, -2.0], [-3.0, 4.0], 0.0, [1.0, -2.0]),
    ([1.0, -2.0], [-3.0, 4.0], -0.5, [-0.5, 0.0]),
]


def test_sgd_applies_the_formula_for_each_coordinate(
    weights: list[float],
    gradients: list[float],
    learning_rate: float,
    expected: list[float],
) -> None:
    _assert_allclose(sgd(weights, gradients, learning_rate), expected)


def test_sgd_returns_a_new_list_without_mutating_inputs() -> None:
    weights = [1.0, 2.0]
    gradients = [0.0, 0.0]

    result = sgd(weights, gradients, learning_rate=1.0)

    assert result == weights
    assert result is not weights
    assert weights == [1.0, 2.0]
    assert gradients == [0.0, 0.0]


_INVALID_CASES: list[tuple[list[float], list[float]]] = [
    ([], []),
    ([1.0], []),
    ([], [1.0]),
    ([1.0], [1.0, 2.0]),
    ([1.0, 2.0], [1.0]),
]


def test_sgd_rejects_empty_or_differently_sized_vectors(
    weights: list[float], gradients: list[float]
) -> None:
    with _raises(
        ValueError,
        match="Weights and gradients must have the same non-zero length",
    ):
        sgd(weights, gradients, learning_rate=0.1)


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def build_suite() -> Suite:
    """Collect all gradient_descent tests into a deterministic Suite."""
    suite = Suite()
    suite.add(
        "test_sgd_matches_the_ml02_parity_vector",
        _wrap(test_sgd_matches_the_ml02_parity_vector),
    )
    suite.add(
        "test_sgd_returns_a_new_list_without_mutating_inputs",
        _wrap(test_sgd_returns_a_new_list_without_mutating_inputs),
    )
    for idx, (weights, gradients, lr, expected) in enumerate(_FORMULA_CASES):

        def _call_formula(
            w: list[float] = weights,
            g: list[float] = gradients,
            rate: float = lr,
            exp: list[float] = expected,
        ) -> None:
            test_sgd_applies_the_formula_for_each_coordinate(w, g, rate, exp)

        suite.add(f"test_sgd_applies_the_formula_for_each_coordinate.{idx}", _wrap(_call_formula))
    for idx, (weights, gradients) in enumerate(_INVALID_CASES):

        def _call_invalid(w: list[float] = weights, g: list[float] = gradients) -> None:
            test_sgd_rejects_empty_or_differently_sized_vectors(w, g)

        suite.add(
            f"test_sgd_rejects_empty_or_differently_sized_vectors.{idx}",
            _wrap(_call_invalid),
        )
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
