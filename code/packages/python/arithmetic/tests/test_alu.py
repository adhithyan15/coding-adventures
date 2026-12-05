"""Tests for the ALU."""

from __future__ import annotations

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    expect,
    run_main,
)

from arithmetic import ALU, ALUOp


def _int_to_bits(n: int, width: int) -> list[int]:
    """Convert integer to LSB-first bit list."""
    return [(n >> i) & 1 for i in range(width)]


def _bits_to_int(bits: list[int]) -> int:
    """Convert LSB-first bit list to integer."""
    return sum(bit << i for i, bit in enumerate(bits))


def _make_alu() -> ALU:
    return ALU(bit_width=8)


def test_alu_add_1_plus_2(_ctx: Ctx) -> HarnessVerdict:
    """The target program: x = 1 + 2 = 3."""
    alu = _make_alu()
    result = alu.execute(ALUOp.ADD, _int_to_bits(1, 8), _int_to_bits(2, 8))
    assert _bits_to_int(result.value) == 3
    assert result.zero is False
    assert result.carry is False
    return PASS


def test_alu_add_0_plus_0(_ctx: Ctx) -> HarnessVerdict:
    alu = _make_alu()
    result = alu.execute(ALUOp.ADD, _int_to_bits(0, 8), _int_to_bits(0, 8))
    assert _bits_to_int(result.value) == 0
    assert result.zero is True
    return PASS


def test_alu_add_overflow(_ctx: Ctx) -> HarnessVerdict:
    alu = _make_alu()
    result = alu.execute(ALUOp.ADD, _int_to_bits(255, 8), _int_to_bits(1, 8))
    assert _bits_to_int(result.value) == 0
    assert result.carry is True
    assert result.zero is True
    return PASS


def test_alu_sub_5_minus_3(_ctx: Ctx) -> HarnessVerdict:
    alu = _make_alu()
    result = alu.execute(ALUOp.SUB, _int_to_bits(5, 8), _int_to_bits(3, 8))
    assert _bits_to_int(result.value) == 2
    assert result.zero is False
    return PASS


def test_alu_sub_3_minus_3(_ctx: Ctx) -> HarnessVerdict:
    alu = _make_alu()
    result = alu.execute(ALUOp.SUB, _int_to_bits(3, 8), _int_to_bits(3, 8))
    assert _bits_to_int(result.value) == 0
    assert result.zero is True
    return PASS


def test_alu_bitwise_and(_ctx: Ctx) -> HarnessVerdict:
    # 0b11001100 AND 0b10101010 = 0b10001000
    alu = _make_alu()
    result = alu.execute(ALUOp.AND, _int_to_bits(0xCC, 8), _int_to_bits(0xAA, 8))
    assert _bits_to_int(result.value) == 0x88
    return PASS


def test_alu_bitwise_or(_ctx: Ctx) -> HarnessVerdict:
    # 0b11001100 OR 0b10101010 = 0b11101110
    alu = _make_alu()
    result = alu.execute(ALUOp.OR, _int_to_bits(0xCC, 8), _int_to_bits(0xAA, 8))
    assert _bits_to_int(result.value) == 0xEE
    return PASS


def test_alu_bitwise_xor(_ctx: Ctx) -> HarnessVerdict:
    # 0b11001100 XOR 0b10101010 = 0b01100110
    alu = _make_alu()
    result = alu.execute(ALUOp.XOR, _int_to_bits(0xCC, 8), _int_to_bits(0xAA, 8))
    assert _bits_to_int(result.value) == 0x66
    return PASS


def test_alu_bitwise_not(_ctx: Ctx) -> HarnessVerdict:
    # NOT 0b00000000 = 0b11111111
    alu = _make_alu()
    result = alu.execute(ALUOp.NOT, _int_to_bits(0, 8), [])
    assert _bits_to_int(result.value) == 255
    return PASS


def test_alu_zero_flag(_ctx: Ctx) -> HarnessVerdict:
    alu = _make_alu()
    result = alu.execute(ALUOp.AND, _int_to_bits(0xF0, 8), _int_to_bits(0x0F, 8))
    assert result.zero is True
    return PASS


def test_alu_negative_flag(_ctx: Ctx) -> HarnessVerdict:
    # MSB set = negative in two's complement
    alu = _make_alu()
    result = alu.execute(ALUOp.ADD, _int_to_bits(128, 8), _int_to_bits(0, 8))
    assert result.negative is True
    return PASS


def test_alu_signed_overflow(_ctx: Ctx) -> HarnessVerdict:
    # 127 + 1 = 128, but in signed 8-bit, 127 + 1 = -128 (overflow)
    alu = _make_alu()
    result = alu.execute(ALUOp.ADD, _int_to_bits(127, 8), _int_to_bits(1, 8))
    assert result.overflow is True
    return PASS


def test_alu_wrong_bit_width(_ctx: Ctx) -> HarnessVerdict:
    alu = _make_alu()
    expect(lambda: alu.execute(ALUOp.ADD, [0, 1], [0, 1])).to_raise(
        ValueError, "8 bits"
    )
    return PASS


def test_alu_invalid_bit_width(_ctx: Ctx) -> HarnessVerdict:
    expect(lambda: ALU(bit_width=0)).to_raise(ValueError, "at least 1")
    return PASS


def register_tests(suite: Suite) -> None:
    """Register all ALU tests into ``suite``."""
    suite.add("TestALUAdd/test_1_plus_2", test_alu_add_1_plus_2)
    suite.add("TestALUAdd/test_0_plus_0", test_alu_add_0_plus_0)
    suite.add("TestALUAdd/test_overflow", test_alu_add_overflow)
    suite.add("TestALUSub/test_5_minus_3", test_alu_sub_5_minus_3)
    suite.add("TestALUSub/test_3_minus_3", test_alu_sub_3_minus_3)
    suite.add("TestALUBitwise/test_and", test_alu_bitwise_and)
    suite.add("TestALUBitwise/test_or", test_alu_bitwise_or)
    suite.add("TestALUBitwise/test_xor", test_alu_bitwise_xor)
    suite.add("TestALUBitwise/test_not", test_alu_bitwise_not)
    suite.add("TestALUFlags/test_zero_flag", test_alu_zero_flag)
    suite.add("TestALUFlags/test_negative_flag", test_alu_negative_flag)
    suite.add("TestALUFlags/test_signed_overflow", test_alu_signed_overflow)
    suite.add("TestALUValidation/test_wrong_bit_width", test_alu_wrong_bit_width)
    suite.add("TestALUValidation/test_invalid_bit_width", test_alu_invalid_bit_width)


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
