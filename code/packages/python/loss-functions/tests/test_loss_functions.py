from __future__ import annotations

import math
from collections.abc import Callable, Iterator, Sequence
from contextlib import contextmanager
from functools import partial

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from loss_functions import (
    bce,
    bce_derivative,
    cce,
    cce_derivative,
    mae,
    mae_derivative,
    mse,
    mse_derivative,
)


@contextmanager
def _raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
) -> Iterator[None]:
    """Assert that the block raises ``exc_type``."""
    try:
        yield
    except exc_type:
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def _approx_equal(
    actual: float | Sequence[float],
    expected: float | Sequence[float],
    rel: float = 1e-6,
    abs_tol: float = 1e-12,
) -> bool:
    """Match pytest.approx default relative/absolute tolerance for scalars and lists."""
    if isinstance(actual, Sequence) and isinstance(expected, Sequence):
        return len(actual) == len(expected) and all(
            math.isclose(a, b, rel_tol=rel, abs_tol=abs_tol)
            for a, b in zip(actual, expected, strict=True)
        )
    if isinstance(actual, (int, float)) and isinstance(expected, (int, float)):
        return math.isclose(actual, expected, rel_tol=rel, abs_tol=abs_tol)
    return False


def almost_equal(a: float, b: float) -> bool:
    return abs(a - b) <= 1e-6


def test_mse() -> None:
    y_true = [1.0, 0.0]
    y_pred = [0.9, 0.1]
    result = mse(y_true, y_pred)
    assert almost_equal(result, 0.010)


def test_mae() -> None:
    y_true = [1.0, 0.0]
    y_pred = [0.9, 0.1]
    result = mae(y_true, y_pred)
    assert almost_equal(result, 0.100)


def test_bce() -> None:
    y_true = [1.0, 0.0]
    y_pred = [0.9, 0.1]
    result = bce(y_true, y_pred)
    assert almost_equal(result, 0.1053605)


def test_cce() -> None:
    y_true = [1.0, 0.0]
    y_pred = [0.9, 0.1]
    result = cce(y_true, y_pred)
    assert almost_equal(result, 0.0526802)


def test_errors_on_mismatch() -> None:
    y_true = [1.0]
    y_pred = [0.9, 0.1]
    with _raises(ValueError):
        mse(y_true, y_pred)
    with _raises(ValueError):
        mae(y_true, y_pred)
    with _raises(ValueError):
        bce(y_true, y_pred)
    with _raises(ValueError):
        cce(y_true, y_pred)


def test_errors_on_empty() -> None:
    with _raises(ValueError):
        mse([], [])
    with _raises(ValueError):
        mae([], [])
    with _raises(ValueError):
        bce([], [])
    with _raises(ValueError):
        cce([], [])


def test_identical_slices() -> None:
    y_true = [1.0, 0.0, 0.5]
    y_pred = [1.0, 0.0, 0.5]
    assert almost_equal(mse(y_true, y_pred), 0.0)
    assert almost_equal(mae(y_true, y_pred), 0.0)


def test_mse_derivative() -> None:
    y_true = [1.0, 0.0]
    y_pred = [0.8, 0.2]
    result = mse_derivative(y_true, y_pred)
    assert almost_equal(result[0], -0.2)
    assert almost_equal(result[1], 0.2)


def test_mae_derivative() -> None:
    y_true = [1.0, 0.0, 0.5]
    y_pred = [0.8, 0.2, 0.5]
    result = mae_derivative(y_true, y_pred)
    assert almost_equal(result[0], -1.0 / 3.0)
    assert almost_equal(result[1], 1.0 / 3.0)
    assert almost_equal(result[2], 0.0)


def test_bce_derivative() -> None:
    y_true = [1.0, 0.0]
    y_pred = [0.8, 0.2]
    result = bce_derivative(y_true, y_pred)
    assert almost_equal(result[0], -0.625)
    assert almost_equal(result[1], 0.625)


def test_cce_derivative() -> None:
    y_true = [1.0, 0.0]
    y_pred = [0.8, 0.2]
    result = cce_derivative(y_true, y_pred)
    assert almost_equal(result[0], -0.625)
    assert almost_equal(result[1], 0.0)


def test_ml01_parity_vectors() -> None:
    assert _approx_equal(mse([1.0, 0.0, 0.0], [0.9, 0.1, 0.2]), 0.02)
    assert _approx_equal(mae([1.0, 0.0, 0.0], [0.9, 0.1, 0.2]), 0.1333333333)
    assert _approx_equal(bce([1.0, 0.0, 1.0], [0.9, 0.1, 0.8]), 0.1446215275)
    assert _approx_equal(cce([1.0, 0.0, 0.0], [0.8, 0.1, 0.1]), 0.07438118)


def test_cross_entropy_clamps_zero_and_one_predictions() -> None:
    epsilon = 1e-7

    assert _approx_equal(bce([1.0, 0.0], [1.0, 0.0]), -math.log(1.0 - epsilon))
    assert _approx_equal(
        bce_derivative([1.0, 0.0], [1.0, 0.0]),
        [-1.0 / (2.0 * (1.0 - epsilon)), 1.0 / (2.0 * (1.0 - epsilon))],
    )

    assert _approx_equal(cce([1.0, 0.0], [0.0, 1.0]), -math.log(epsilon) / 2.0)
    assert _approx_equal(
        cce_derivative([1.0, 0.0], [0.0, 1.0]),
        [-1.0 / (2.0 * epsilon), 0.0],
    )

    assert _approx_equal(cce([0.0, 1.0], [0.0, 1.0]), -math.log(1.0 - epsilon) / 2.0)
    assert _approx_equal(
        cce_derivative([0.0, 1.0], [0.0, 1.0]),
        [0.0, -1.0 / (2.0 * (1.0 - epsilon))],
    )


_DERIVATIVES = [mse_derivative, mae_derivative, bce_derivative, cce_derivative]


def check_derivatives_validate_inputs_and_return_fresh_lists(
    derivative: Callable[[list[float], list[float]], list[float]],
) -> None:
    with _raises(ValueError):
        derivative([], [])
    with _raises(ValueError):
        derivative([1.0], [1.0, 0.0])

    y_true = [1.0, 0.0]
    y_pred = [0.8, 0.2]
    first = derivative(y_true, y_pred)
    second = derivative(y_true, y_pred)
    assert first == second
    assert first is not second
    assert len(first) == len(y_true)
    assert y_true == [1.0, 0.0]
    assert y_pred == [0.8, 0.2]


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
    """Collect all loss-functions tests into a deterministic Suite."""
    suite = Suite()
    for name, obj in list(globals().items()):
        if name.startswith("test_") and callable(obj):
            suite.add(name, _wrap(obj))
    for derivative in _DERIVATIVES:
        suite.add(
            f"test_derivatives_validate_inputs_and_return_fresh_lists/{derivative.__name__}",
            _wrap(partial(check_derivatives_validate_inputs_and_return_fresh_lists, derivative)),
        )
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
