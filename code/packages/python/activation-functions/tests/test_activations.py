from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

from activation_functions import (
    leaky_relu,
    leaky_relu_derivative,
    linear,
    linear_derivative,
    relu,
    relu_derivative,
    sigmoid,
    sigmoid_derivative,
    softplus,
    softplus_derivative,
    tanh,
    tanh_derivative,
    tanh_func,
)


def assert_approx(
    actual: float,
    expected: float,
    *,
    rel: float = 1e-6,
    abs_tol: float = 1e-12,
) -> None:
    """Assert ``actual`` and ``expected`` match within relative/absolute tolerances."""
    tol = max(rel * max(abs(actual), abs(expected)), abs_tol)
    if abs(actual - expected) > tol:
        raise AssertionError(f"expected {expected!r} ± {tol!r}, got {actual!r}")


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _body(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _body


def _slug_float(value: float) -> str:
    return repr(value).replace("-", "neg").replace("+", "pos")


def build_suite() -> Suite:
    """Register all activation-function tests on a deterministic TAP v14 Suite."""
    suite = Suite()

    for idx, value in enumerate((-3.0, 0.0, 5.0)):

        def _linear_case(v: float = value) -> None:
            assert linear(v) == v
            assert linear_derivative(v) == 1.0

        suite.add(f"linear/case-{idx}-{_slug_float(value)}", _wrap(_linear_case))

    for idx, (value, expected, expected_derivative) in enumerate(
        (
            (0.0, 0.5, 0.25),
            (1.0, 0.7310585786300049, 0.19661193324148185),
            (10.0, 0.9999546021312976, 0.000045395807735907655),
        )
    ):

        def _sigmoid_case(
            v: float = value,
            exp: float = expected,
            exp_d: float = expected_derivative,
        ) -> None:
            assert_approx(sigmoid(v), exp)
            assert_approx(sigmoid_derivative(v), exp_d)

        suite.add(f"sigmoid/reference-{idx}", _wrap(_sigmoid_case))

    def _sigmoid_negative_reference_value() -> None:
        assert_approx(sigmoid(-1.0), 0.2689414213699951)

    suite.add("sigmoid/negative-reference-value", _wrap(_sigmoid_negative_reference_value))

    def _sigmoid_clamps_overflow_boundaries() -> None:
        assert sigmoid(-710.0) == 0.0
        assert sigmoid(710.0) == 1.0
        assert sigmoid_derivative(-710.0) == 0.0
        assert sigmoid_derivative(710.0) == 0.0

    suite.add("sigmoid/clamps-overflow-boundaries", _wrap(_sigmoid_clamps_overflow_boundaries))

    for idx, (value, expected, derivative) in enumerate(
        ((-3.0, 0.0, 0.0), (0.0, 0.0, 0.0), (5.0, 5.0, 1.0))
    ):

        def _relu_case(v: float = value, exp: float = expected, d: float = derivative) -> None:
            assert relu(v) == exp
            assert relu_derivative(v) == d

        suite.add(f"relu/zero-convention-{idx}", _wrap(_relu_case))

    for idx, (value, expected, derivative) in enumerate(
        ((-3.0, -0.03, 0.01), (0.0, 0.0, 0.01), (5.0, 5.0, 1.0))
    ):

        def _leaky_relu_case(
            v: float = value, exp: float = expected, d: float = derivative
        ) -> None:
            assert_approx(leaky_relu(v), exp)
            assert leaky_relu_derivative(v) == d

        suite.add(f"leaky-relu/zero-convention-{idx}", _wrap(_leaky_relu_case))

    for idx, (value, expected, expected_derivative) in enumerate(
        (
            (0.0, 0.0, 1.0),
            (1.0, 0.7615941559557649, 0.4199743416140261),
            (-1.0, -0.7615941559557649, 0.4199743416140261),
        )
    ):

        def _tanh_case(
            v: float = value,
            exp: float = expected,
            exp_d: float = expected_derivative,
        ) -> None:
            assert_approx(tanh(v), exp)
            assert_approx(tanh_derivative(v), exp_d)

        suite.add(f"tanh/reference-{idx}", _wrap(_tanh_case))

    def _tanh_compatibility_alias() -> None:
        assert tanh_func(0.75) == tanh(0.75)

    suite.add("tanh/compatibility-alias", _wrap(_tanh_compatibility_alias))

    for idx, (value, expected, expected_derivative) in enumerate(
        (
            (0.0, 0.6931471805599453, 0.5),
            (1.0, 1.3132616875182228, 0.7310585786300049),
            (-1.0, 0.31326168751822286, 0.2689414213699951),
        )
    ):

        def _softplus_case(
            v: float = value,
            exp: float = expected,
            exp_d: float = expected_derivative,
        ) -> None:
            assert_approx(softplus(v), exp)
            assert_approx(softplus_derivative(v), exp_d)

        suite.add(f"softplus/reference-{idx}", _wrap(_softplus_case))

    def _softplus_is_stable_for_large_values() -> None:
        assert_approx(softplus(1000.0), 1000.0)
        assert_approx(softplus(-1000.0), 0.0)

    suite.add("softplus/stable-large-values", _wrap(_softplus_is_stable_for_large_values))

    for idx, value in enumerate((-10.0, -1.0, 0.0, 1.0, 10.0)):

        def _range_case(v: float = value) -> None:
            assert 0.0 < sigmoid(v) < 1.0
            assert -1.0 < tanh(v) < 1.0
            assert softplus(v) >= 0.0

        suite.add(f"properties/ranges-{idx}", _wrap(_range_case))

        def _prop_case(v: float = value) -> None:
            assert_approx(sigmoid(-v), 1.0 - sigmoid(v))
            assert relu(relu(v)) == relu(v)
            assert_approx(tanh(-v), -tanh(v))
            assert_approx(softplus_derivative(v), sigmoid(v))

            derivatives = [
                linear_derivative(v),
                sigmoid_derivative(v),
                relu_derivative(v),
                leaky_relu_derivative(v),
                tanh_derivative(v),
                softplus_derivative(v),
            ]
            assert all(derivative >= 0.0 for derivative in derivatives)

        suite.add(f"properties/identities-{idx}", _wrap(_prop_case))

    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
