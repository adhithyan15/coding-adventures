"""Ergonomic Level 1 assertions built on top of the TF01 L0 verdict core.

Zero external dependencies, zero OS capabilities.  Every assertion delegates
structural equality to ``tfv.values_equal`` and ``verdict.deep_equal`` so
``-0.0 != +0.0``, NaN payloads compare equal, and ``1 != True != 1.0``.
"""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

from coding_adventures_test_bootstrap.tfv import to_tfv_value, values_equal
from coding_adventures_test_bootstrap.verdict import (
    HarnessVerdict,
    deep_equal,
    error_is,
)


def assert_deep_equal(actual: Any, expected: Any) -> None:
    """Assert TF01 deep equality between ``actual`` and ``expected``."""
    verdict = deep_equal(to_tfv_value(actual), to_tfv_value(expected))
    if verdict.failed:
        raise AssertionError(f"[{verdict.failure_id}] {verdict.message}")


def assert_error_is(raised: str | None, expected_id: str) -> None:
    """Assert that ``raised`` matches ``expected_id`` per TF01 §3.2."""
    verdict: HarnessVerdict = error_is(raised, expected_id)
    if verdict.failed:
        raise AssertionError(f"[{verdict.failure_id}] {verdict.message}")


class Expectation:
    """Fluent Level 1 matcher wrapper for ``expect(actual)``."""

    def __init__(self, actual: Any, negated: bool = False) -> None:
        self._actual = actual
        self._negated = negated

    @property
    def not_(self) -> Expectation:
        """Return an inverted matcher."""
        return Expectation(self._actual, negated=not self._negated)

    def _check(self, passed: bool, message: str) -> None:
        if self._negated:
            if passed:
                raise AssertionError(f"Expected negation to fail: {message}")
        elif not passed:
            raise AssertionError(message)

    def to_be(self, expected: Any) -> None:
        """Assert object/primitive identity (``actual is expected`` or exact equal)."""
        if isinstance(self._actual, float) and isinstance(expected, float):
            passed = values_equal(
                to_tfv_value(self._actual), to_tfv_value(expected)
            )
        elif isinstance(self._actual, bool) or isinstance(expected, bool):
            passed = (
                isinstance(self._actual, bool)
                and isinstance(expected, bool)
                and self._actual == expected
            )
        else:
            passed = self._actual is expected or (
                type(self._actual) is type(expected) and self._actual == expected
            )
        self._check(passed, f"expected {expected!r}, got {self._actual!r}")

    def to_equal(self, expected: Any) -> None:
        """Assert TF01 pure deep equality (NaN == NaN, -0 != +0, bool != int)."""
        a_val = to_tfv_value(self._actual)
        e_val = to_tfv_value(expected)
        verdict = deep_equal(a_val, e_val)
        self._check(verdict.passed, verdict.message)

    def to_be_none(self) -> None:
        """Assert ``actual is None``."""
        self._check(self._actual is None, f"expected None, got {self._actual!r}")

    def to_be_true(self) -> None:
        """Assert ``actual is True``."""
        self._check(self._actual is True, f"expected True, got {self._actual!r}")

    def to_be_false(self) -> None:
        """Assert ``actual is False``."""
        self._check(self._actual is False, f"expected False, got {self._actual!r}")

    def to_be_greater_than(self, limit: int | float) -> None:
        """Assert ``actual > limit``."""
        self._check(
            self._actual > limit, f"expected {self._actual!r} > {limit!r}"
        )

    def to_be_less_than(self, limit: int | float) -> None:
        """Assert ``actual < limit``."""
        self._check(
            self._actual < limit, f"expected {self._actual!r} < {limit!r}"
        )

    def to_contain(self, item: Any) -> None:
        """Assert membership (``item in actual``)."""
        try:
            contained = item in self._actual
        except TypeError:
            contained = False
        self._check(contained, f"expected {self._actual!r} to contain {item!r}")

    def to_have_length(self, length: int) -> None:
        """Assert ``len(actual) == length``."""
        actual_len = len(self._actual)
        self._check(
            actual_len == length,
            f"expected length {length}, got {actual_len}",
        )

    def to_raise(
        self,
        expected_exc: type[BaseException] | tuple[type[BaseException], ...] = Exception,
        match_text: str | None = None,
    ) -> None:
        """Assert that calling ``actual()`` raises ``expected_exc``."""
        if not callable(self._actual):
            raise TypeError("expect(...).to_raise() requires a callable subject")
        fn: Callable[[], Any] = self._actual
        raised: BaseException | None = None
        try:
            fn()
        except BaseException as err:  # noqa: BLE001
            raised = err
        if raised is None:
            self._check(False, f"expected {expected_exc} to be raised, none raised")
            return
        matches_type = isinstance(raised, expected_exc)
        matches_msg = True if match_text is None else (match_text in str(raised))
        self._check(
            matches_type and matches_msg,
            f"expected {expected_exc} matching {match_text!r}, got {raised!r}",
        )


def expect(actual: Any) -> Expectation:
    """Create a Level 1 ``Expectation`` matcher around ``actual``."""
    return Expectation(actual)
