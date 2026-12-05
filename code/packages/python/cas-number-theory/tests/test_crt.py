"""Tests for cas_number_theory.crt."""
from __future__ import annotations

from _harness import assert_raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from cas_number_theory.crt import chinese_remainder


def test_crt_simple() -> None:
    # x ≡ 2 (mod 3), x ≡ 3 (mod 5) → x = 8
    assert chinese_remainder([2, 3], [3, 5]) == 8


def test_crt_single() -> None:
    assert chinese_remainder([5], [7]) == 5


def test_crt_empty() -> None:
    assert chinese_remainder([], []) == 0


def test_crt_non_coprime_returns_none() -> None:
    assert chinese_remainder([0, 0], [4, 6]) is None  # gcd(4,6)=2


def test_crt_three_moduli() -> None:
    # x ≡ 1 (mod 2), x ≡ 2 (mod 3), x ≡ 3 (mod 5)
    result = chinese_remainder([1, 2, 3], [2, 3, 5])
    assert result is not None
    assert result % 2 == 1
    assert result % 3 == 2
    assert result % 5 == 3


def test_crt_mismatched_length() -> None:
    assert_raises(ValueError, lambda: chinese_remainder([1, 2], [3]))


def register_tests(suite: Suite) -> None:
    """Register all CRT tests into ``suite``."""
    register_module_tests(suite, "crt", globals())


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
