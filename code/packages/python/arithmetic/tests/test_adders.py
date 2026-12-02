"""Tests for adder circuits."""

from __future__ import annotations

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    expect,
    run_main,
)

from arithmetic import full_adder, half_adder, ripple_carry_adder


def _int_to_bits(n: int, width: int) -> list[int]:
    """Convert integer to LSB-first bit list."""
    return [(n >> i) & 1 for i in range(width)]


def _bits_to_int(bits: list[int]) -> int:
    """Convert LSB-first bit list to integer."""
    return sum(bit << i for i, bit in enumerate(bits))


def test_half_adder_0_plus_0(_ctx: Ctx) -> HarnessVerdict:
    assert half_adder(0, 0) == (0, 0)
    return PASS


def test_half_adder_0_plus_1(_ctx: Ctx) -> HarnessVerdict:
    assert half_adder(0, 1) == (1, 0)
    return PASS


def test_half_adder_1_plus_0(_ctx: Ctx) -> HarnessVerdict:
    assert half_adder(1, 0) == (1, 0)
    return PASS


def test_half_adder_1_plus_1(_ctx: Ctx) -> HarnessVerdict:
    assert half_adder(1, 1) == (0, 1)
    return PASS


def test_full_adder_0_0_0(_ctx: Ctx) -> HarnessVerdict:
    assert full_adder(0, 0, 0) == (0, 0)
    return PASS


def test_full_adder_0_0_1(_ctx: Ctx) -> HarnessVerdict:
    assert full_adder(0, 0, 1) == (1, 0)
    return PASS


def test_full_adder_0_1_0(_ctx: Ctx) -> HarnessVerdict:
    assert full_adder(0, 1, 0) == (1, 0)
    return PASS


def test_full_adder_0_1_1(_ctx: Ctx) -> HarnessVerdict:
    assert full_adder(0, 1, 1) == (0, 1)
    return PASS


def test_full_adder_1_0_0(_ctx: Ctx) -> HarnessVerdict:
    assert full_adder(1, 0, 0) == (1, 0)
    return PASS


def test_full_adder_1_0_1(_ctx: Ctx) -> HarnessVerdict:
    assert full_adder(1, 0, 1) == (0, 1)
    return PASS


def test_full_adder_1_1_0(_ctx: Ctx) -> HarnessVerdict:
    assert full_adder(1, 1, 0) == (0, 1)
    return PASS


def test_full_adder_1_1_1(_ctx: Ctx) -> HarnessVerdict:
    assert full_adder(1, 1, 1) == (1, 1)
    return PASS


def test_ripple_0_plus_0(_ctx: Ctx) -> HarnessVerdict:
    a = [0, 0, 0, 0]
    b = [0, 0, 0, 0]
    result, carry = ripple_carry_adder(a, b)
    assert _bits_to_int(result) == 0
    assert carry == 0
    return PASS


def test_ripple_1_plus_2(_ctx: Ctx) -> HarnessVerdict:
    """The target program: x = 1 + 2 = 3."""
    a = _int_to_bits(1, 4)  # [1, 0, 0, 0]
    b = _int_to_bits(2, 4)  # [0, 1, 0, 0]
    result, carry = ripple_carry_adder(a, b)
    assert _bits_to_int(result) == 3
    assert carry == 0
    return PASS


def test_ripple_5_plus_3(_ctx: Ctx) -> HarnessVerdict:
    a = _int_to_bits(5, 4)
    b = _int_to_bits(3, 4)
    result, carry = ripple_carry_adder(a, b)
    assert _bits_to_int(result) == 8
    assert carry == 0
    return PASS


def test_ripple_15_plus_1_overflow(_ctx: Ctx) -> HarnessVerdict:
    """4-bit overflow: 15 + 1 = 16, which doesn't fit in 4 bits."""
    a = _int_to_bits(15, 4)  # [1, 1, 1, 1]
    b = _int_to_bits(1, 4)  # [1, 0, 0, 0]
    result, carry = ripple_carry_adder(a, b)
    assert _bits_to_int(result) == 0  # wraps around
    assert carry == 1
    return PASS


def test_ripple_with_carry_in(_ctx: Ctx) -> HarnessVerdict:
    a = _int_to_bits(1, 4)
    b = _int_to_bits(1, 4)
    result, carry = ripple_carry_adder(a, b, carry_in=1)
    assert _bits_to_int(result) == 3  # 1 + 1 + carry = 3
    assert carry == 0
    return PASS


def test_ripple_8_bit_addition(_ctx: Ctx) -> HarnessVerdict:
    a = _int_to_bits(100, 8)
    b = _int_to_bits(155, 8)
    result, carry = ripple_carry_adder(a, b)
    assert _bits_to_int(result) == 255
    assert carry == 0
    return PASS


def test_ripple_mismatched_lengths(_ctx: Ctx) -> HarnessVerdict:
    expect(lambda: ripple_carry_adder([0, 1], [0, 1, 0])).to_raise(
        ValueError, "same length"
    )
    return PASS


def test_ripple_empty_bits(_ctx: Ctx) -> HarnessVerdict:
    expect(lambda: ripple_carry_adder([], [])).to_raise(
        ValueError, "must not be empty"
    )
    return PASS


def register_tests(suite: Suite) -> None:
    """Register all adder tests into ``suite``."""
    suite.add("TestHalfAdder/test_0_plus_0", test_half_adder_0_plus_0)
    suite.add("TestHalfAdder/test_0_plus_1", test_half_adder_0_plus_1)
    suite.add("TestHalfAdder/test_1_plus_0", test_half_adder_1_plus_0)
    suite.add("TestHalfAdder/test_1_plus_1", test_half_adder_1_plus_1)
    suite.add("TestFullAdder/test_0_0_0", test_full_adder_0_0_0)
    suite.add("TestFullAdder/test_0_0_1", test_full_adder_0_0_1)
    suite.add("TestFullAdder/test_0_1_0", test_full_adder_0_1_0)
    suite.add("TestFullAdder/test_0_1_1", test_full_adder_0_1_1)
    suite.add("TestFullAdder/test_1_0_0", test_full_adder_1_0_0)
    suite.add("TestFullAdder/test_1_0_1", test_full_adder_1_0_1)
    suite.add("TestFullAdder/test_1_1_0", test_full_adder_1_1_0)
    suite.add("TestFullAdder/test_1_1_1", test_full_adder_1_1_1)
    suite.add("TestRippleCarryAdder/test_0_plus_0", test_ripple_0_plus_0)
    suite.add("TestRippleCarryAdder/test_1_plus_2", test_ripple_1_plus_2)
    suite.add("TestRippleCarryAdder/test_5_plus_3", test_ripple_5_plus_3)
    suite.add(
        "TestRippleCarryAdder/test_15_plus_1_overflow", test_ripple_15_plus_1_overflow
    )
    suite.add("TestRippleCarryAdder/test_with_carry_in", test_ripple_with_carry_in)
    suite.add("TestRippleCarryAdder/test_8_bit_addition", test_ripple_8_bit_addition)
    suite.add(
        "TestRippleCarryAdder/test_mismatched_lengths", test_ripple_mismatched_lengths
    )
    suite.add("TestRippleCarryAdder/test_empty_bits", test_ripple_empty_bits)


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
