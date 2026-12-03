"""Unit tests for ``encode_compact_term`` — BEAM's operand encoding.

These tests live separately from the module-level encode tests
because the bit-wrangling is fiddly enough that we want a dense
property-style suite covering all three length forms (small,
medium, large) and the boundary values between them.

Round-trip parity against ``beam-bytes-decoder._decode_compact_u``
lives in ``test_round_trip.py`` for the ``BEAMTag.U`` cases the
decoder handles.
"""

from __future__ import annotations

from collections.abc import Callable

from coding_adventures_test_bootstrap import (
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    expect,
    run_main,
)

from beam_bytecode_encoder import (
    BEAMEncodeError,
    BEAMTag,
    encode_compact_term,
)


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _body(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _body


class TestSmallForm:
    """The high-4-bit form for values 0..15."""

    def test_zero_atom(self) -> None:
        # tag=A (2), value=0 → first byte 0b00000010 = 0x02
        assert encode_compact_term(BEAMTag.A, 0) == bytes([0x02])

    def test_zero_x_register(self) -> None:
        # tag=X (3), value=0 → 0b00000011 = 0x03
        assert encode_compact_term(BEAMTag.X, 0) == bytes([0x03])

    def test_max_small(self) -> None:
        # value=15 fits in the high 4 bits.  tag=U → 0b11110000.
        assert encode_compact_term(BEAMTag.U, 15) == bytes([0xF0])


def _check_small_value_round_trip(value: int) -> None:
    """Every value 0..15 fits in one byte under the small form."""
    encoded = encode_compact_term(BEAMTag.U, value)
    assert len(encoded) == 1
    assert (encoded[0] & 0b1000) == 0, "small form sets bit 3 to 0"
    assert (encoded[0] >> 4) == value


class TestMediumForm:
    """The 11-bit form for values 16..2047."""

    def test_just_over_small_threshold(self) -> None:
        # value=16 needs the medium form.  tag=U → first byte
        # has bits: high-3 of value (=0b000) shifted into the top 3
        # positions (0b00000000), bit 4 = 0 (medium), bit 3 = 1, low 3 bits = tag (U=0).
        # = 0b00001000 = 0x08; second byte = low 8 bits of 16 = 0x10.
        assert encode_compact_term(BEAMTag.U, 16) == bytes([0x08, 0x10])

    def test_max_medium(self) -> None:
        # value=2047 (= 0x7FF = 0b11111111111, 11 bits):
        # top 3 bits = 0b111, low 8 bits = 0xFF.
        # First byte = (0b111 << 5) | 0b1000 | tag(U=0) = 0xE8.
        assert encode_compact_term(BEAMTag.U, 2047) == bytes([0xE8, 0xFF])


def _check_medium_form_is_two_bytes(value: int) -> None:
    encoded = encode_compact_term(BEAMTag.U, value)
    assert len(encoded) == 2
    # Bit 4 = 0, bit 3 = 1 ⇒ low nibble 0b1000 plus tag bits.
    assert (encoded[0] & 0b00010000) == 0
    assert (encoded[0] & 0b00001000) != 0


class TestLargeForm:
    """The variable-byte form for values >= 2048."""

    def test_just_over_medium_threshold(self) -> None:
        # value=2048 = 0x800, fits in 2 bytes (0x08 0x00).
        # length-2 = 0 → top 3 bits of first byte = 0.
        # First byte = 0b00011000 | tag_U(0) = 0x18.
        assert encode_compact_term(BEAMTag.U, 2048) == bytes([0x18, 0x08, 0x00])

    def test_three_byte_value(self) -> None:
        # value=0x10000 = 65536, needs 3 bytes; length-2 = 1.
        # First byte = (1 << 5) | 0b11000 | tag_U(0) = 0b00111000 = 0x38.
        assert encode_compact_term(BEAMTag.U, 0x10000) == bytes(
            [0x38, 0x01, 0x00, 0x00]
        )


class TestErrors:
    def test_negative_value_rejected(self) -> None:
        expect(lambda: encode_compact_term(BEAMTag.U, -1)).to_raise(
            BEAMEncodeError, "non-negative"
        )


def register_tests(suite: Suite, prefix: str = "compact_term") -> None:
    """Register all compact-term encoding tests on ``suite``."""
    for cls in (TestSmallForm, TestMediumForm, TestLargeForm, TestErrors):
        instance = cls()
        for attr in dir(instance):
            if attr.startswith("test_"):
                suite.add(
                    f"{prefix}/{cls.__name__}/{attr}", _wrap(getattr(instance, attr))
                )

    for value in range(16):
        suite.add(
            f"{prefix}/TestSmallForm/small_value_{value}",
            _wrap(lambda v=value: _check_small_value_round_trip(v)),
        )

    for value in (16, 100, 255, 256, 1023, 2047):
        suite.add(
            f"{prefix}/TestMediumForm/medium_value_{value}",
            _wrap(lambda v=value: _check_medium_form_is_two_bytes(v)),
        )


if __name__ == "__main__":
    _suite = Suite()
    register_tests(_suite)
    raise SystemExit(run_main(_suite))
