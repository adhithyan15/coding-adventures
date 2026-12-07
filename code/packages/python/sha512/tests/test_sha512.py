"""Tests for the SHA-512 implementation.

Test vectors come from FIPS 180-4 (the official SHA-2 standard).  Any correct
SHA-512 implementation must produce exactly these digests for these inputs.

We also test the streaming API (SHA512Hasher class) to verify it produces the
same results as the one-shot sha512() function, and test edge cases like empty
input, exact block boundaries, and very long inputs.
"""

from __future__ import annotations

import re
import tempfile
from array import array
from contextlib import contextmanager
from pathlib import Path
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator

from coding_adventures_sha512 import (
    SHA512Hasher,
    _encode_bit_length,
    sha512,
    sha512_hex,
)

_FIXTURE = Path(__file__).resolve().parents[4] / "specs/fixtures/sha512-v1/cases.txt"


def _parse_fixture(raw: bytes) -> list[str]:
    if not 0 < len(raw) <= 4096:
        raise ValueError("fixture byte size outside bounds")
    lines = [
        line
        for line in raw.decode("ascii").splitlines()
        if line and not line.startswith("#")
    ]
    if not 0 < len(lines) <= 64:
        raise ValueError("fixture row count outside bounds")
    for line in lines:
        fields = line.split("|")
        if (
            len(fields) != 5
            or re.fullmatch(r"[a-z0-9]+(?:-[a-z0-9]+)*", fields[1]) is None
        ):
            raise ValueError("malformed fixture row")
        if fields[0] == "V":
            input_hex, chunks, digest = fields[2:]
            if (
                len(input_hex) > 8192
                or re.fullmatch(r"(?:[0-9a-f]{2})*", input_hex) is None
                or re.fullmatch(r"[0-9a-f]{128}", digest) is None
            ):
                raise ValueError("malformed vector row")
            byte_count = len(input_hex) // 2
            if byte_count > 4096 or (byte_count == 0) != (chunks == ""):
                raise ValueError("malformed vector size")
            if chunks:
                if re.fullmatch(r"[1-9][0-9]*(?:,[1-9][0-9]*)*", chunks) is None:
                    raise ValueError("malformed chunks")
                sizes = [int(value) for value in chunks.split(",")]
            else:
                sizes = []
            if (
                len(sizes) > 64
                or any(size > 4096 for size in sizes)
                or sum(sizes) != byte_count
            ):
                raise ValueError("malformed chunks")
        elif fields[0] == "L":
            if (
                re.fullmatch(r"[0-9a-f]{16}", fields[2]) is None
                or re.fullmatch(r"[0-9a-f]{16}", fields[3]) is None
                or (
                    fields[4] != "ERROR"
                    and re.fullmatch(r"[0-9a-f]{32}", fields[4]) is None
                )
            ):
                raise ValueError("malformed length row")
        else:
            raise ValueError("unknown fixture row tag")
    return lines


def _fixture_lines(path: Path = _FIXTURE) -> list[str]:
    with path.open("rb") as handle:
        raw = handle.read(4097)
    lines = _parse_fixture(raw)
    assert sum(line.startswith("V|") for line in lines) == 9
    assert sum(line.startswith("L|") for line in lines) == 6
    return lines


def test_fixture_reader_rejects_oversized_file() -> None:
    with tempfile.TemporaryDirectory() as tmp_dir:
        path = Path(tmp_dir) / "oversized.txt"
        path.write_bytes(b"x" * 4097)
        with _raises(ValueError, match="byte size outside bounds"):
            _fixture_lines(path)


def test_fixture_reader_rejects_malformed_rows() -> None:
    digest = "0" * 128
    rows = [
        "X|id|||",
        f"V|UPPER|00|1|{digest}",
        f"V|bad|0|1|{digest}",
        f"V|bad|00|2|{digest}",
        "L|bad|000000000000000G|0000000000000000|ERROR",
        "L|bad|0000000000000000|0000000000000000|ABC",
    ]
    for row in rows:
        with _raises(ValueError):
            _parse_fixture(row.encode("ascii"))


def test_portable_corpus() -> None:
    for line in (row for row in _fixture_lines() if row.startswith("V|")):
        _, case_id, input_hex, chunk_csv, expected = line.split("|")
        data = bytes.fromhex(input_hex)
        assert sha512_hex(data) == expected, case_id
        hasher = SHA512Hasher()
        offset = 0
        chunks = [] if not chunk_csv else [int(raw) for raw in chunk_csv.split(",")]
        assert len(chunks) <= 64
        for size in chunks:
            assert size > 0 and offset + size <= len(data)
            hasher.update(data[offset : offset + size])
            offset += size
        assert offset == len(data)
        assert hasher.hex_digest() == expected, case_id


def test_portable_length_corpus() -> None:
    for line in (row for row in _fixture_lines() if row.startswith("L|")):
        _, case_id, high_hex, low_hex, expected = line.split("|")
        byte_count = (int(high_hex, 16) << 64) | int(low_hex, 16)
        if expected == "ERROR":
            with _raises(ValueError, match="less than 2\\^128 bits"):
                _encode_bit_length(byte_count)
        else:
            assert _encode_bit_length(byte_count).hex() == expected, case_id


def test_update_consumes_input_without_aliasing() -> None:
    data = bytearray(b"abc")
    hasher = SHA512Hasher().update(data)
    data[0] = ord("z")
    assert hasher.digest() == sha512(b"abc")


def test_invalid_update_is_atomic() -> None:
    with _raises(TypeError, match="bytes-like object"):
        sha512("not bytes")  # type: ignore[arg-type]
    hasher = SHA512Hasher().update(b"ab")
    with _raises(TypeError, match="bytes-like object"):
        hasher.update("not bytes")  # type: ignore[arg-type]
    assert hasher.update(b"c").digest() == sha512(b"abc")


def test_multibyte_contiguous_memoryview_uses_byte_length() -> None:
    words = array("I", [0x01020304, 0xA0B0C0D0])
    view = memoryview(words)
    expected = view.cast("B").tobytes()
    assert sha512(view) == sha512(expected)
    assert SHA512Hasher().update(view).digest() == sha512(expected)


def test_noncontiguous_memoryview_failure_is_atomic() -> None:
    view = memoryview(bytearray(b"abcdef"))[::2]
    with _raises(TypeError, match="contiguous bytes-like object"):
        sha512(view)
    hasher = SHA512Hasher().update(b"ab")
    with _raises(TypeError, match="contiguous bytes-like object"):
        hasher.update(view)
    assert hasher.update(b"c").digest() == sha512(b"abc")


def test_length_overflow_update_is_atomic() -> None:
    hasher = SHA512Hasher()
    hasher._byte_count = (1 << 125) - 1
    before = (hasher._state, bytes(hasher._buffer), hasher._byte_count)
    with _raises(ValueError, match="less than 2\\^128 bits"):
        hasher.update(b"x")
    assert (hasher._state, bytes(hasher._buffer), hasher._byte_count) == before


# ---- FIPS 180-4 Test Vectors ----


class TestFIPSVectors:
    """Official test vectors from FIPS 180-4."""

    def test_empty_string(self) -> None:
        """The empty string still hashes to a non-zero digest via padding."""
        result = sha512(b"")
        assert result.hex() == (
            "cf83e1357eefb8bdf1542850d66d8007"
            "d620e4050b5715dc83f4a921d36ce9ce"
            "47d0d13c5d85f2b0ff8318d2877eec2f"
            "63b931bd47417a81a538327af927da3e"
        )

    def test_abc(self) -> None:
        """'abc' -- the canonical single-block test case."""
        result = sha512(b"abc")
        assert result.hex() == (
            "ddaf35a193617abacc417349ae204131"
            "12e6fa4e89a97ea20a9eeee64b55d39a"
            "2192992a274fc1a836ba3c23a3feebbd"
            "454d4423643ce80e2a9ac94fa54ca49f"
        )

    def test_896_bit_message(self) -> None:
        """112-byte (896-bit) input -- the long FIPS test vector.

        This input is exactly 112 bytes, which forces the padding to overflow
        into a second 128-byte block (since 112 + 1 + 16 > 128).
        """
        msg = (
            b"abcdefghbcdefghicdefghijdefghijk"
            b"efghijklfghijklmghijklmnhijklmno"
            b"ijklmnopjklmnopqklmnopqrlmnopqrs"
            b"mnopqrstnopqrstu"
        )
        assert len(msg) == 112
        result = sha512(msg)
        assert result.hex() == (
            "8e959b75dae313da8cf4f72814fc143f"
            "8f7779c6eb9f7fa17299aeadb6889018"
            "501d289e4900f7e4331b99dec4b5433a"
            "c7d329eeb6dd26545e96e55b874be909"
        )

    def test_million_a(self) -> None:
        """One million 'a' characters -- stress test for multi-block hashing."""
        result = sha512(b"a" * 1_000_000)
        assert result.hex() == (
            "e718483d0ce769644e2e42c7bc15b463"
            "8e1f98b13b2044285632a803afa973eb"
            "de0ff244877ea60a4cb0432ce577c31b"
            "eb009c5c2c49aa2e4eadb217ad8cc09b"
        )


# ---- Return Type and Format ----


class TestReturnType:
    """sha512() returns exactly 64 bytes."""

    def test_returns_bytes(self) -> None:
        assert isinstance(sha512(b"test"), bytes)

    def test_length_is_64(self) -> None:
        assert len(sha512(b"")) == 64
        assert len(sha512(b"hello world")) == 64
        assert len(sha512(b"x" * 1000)) == 64

    def test_deterministic(self) -> None:
        """Same input always produces same output."""
        assert sha512(b"hello") == sha512(b"hello")

    def test_avalanche_effect(self) -> None:
        """Changing one byte completely changes the output."""
        h1 = sha512(b"hello")
        h2 = sha512(b"helo")  # one character different
        assert h1 != h2
        # Statistically, about half the bits should differ
        xor_bytes = bytes(a ^ b for a, b in zip(h1, h2, strict=True))
        bits_different = sum(bin(b).count("1") for b in xor_bytes)
        assert bits_different > 100  # at least 100 of 512 bits should differ


# ---- Block Boundary Tests ----
#
# SHA-512 processes 128-byte blocks.  Inputs near block boundaries are the
# most common source of bugs, because padding behaves differently:
#
#   111 bytes: fits in one block (111 + 1 + 16 = 128)
#   112 bytes: overflows into a second block (112 + 1 + 15 > 112)
#   128 bytes: one data block + one full padding block


class TestBlockBoundaries:
    def test_111_bytes(self) -> None:
        """111 bytes -> exactly one block after padding."""
        result = sha512(b"x" * 111)
        assert len(result) == 64
        assert result == sha512(b"x" * 111)

    def test_112_bytes(self) -> None:
        """112 bytes -> requires a second block for padding."""
        result = sha512(b"x" * 112)
        assert len(result) == 64

    def test_111_and_112_differ(self) -> None:
        """111 bytes and 112 bytes must hash differently."""
        assert sha512(b"x" * 111) != sha512(b"x" * 112)

    def test_128_bytes(self) -> None:
        """128 bytes -> one data block + one full padding block."""
        result = sha512(b"x" * 128)
        assert len(result) == 64

    def test_255_bytes(self) -> None:
        """255 bytes -> two data blocks + one padding block."""
        result = sha512(b"x" * 255)
        assert len(result) == 64

    def test_256_bytes(self) -> None:
        """256 bytes -> exactly two data blocks + one full padding block."""
        result = sha512(b"x" * 256)
        assert len(result) == 64

    def test_exact_bytes_differ(self) -> None:
        """Each boundary length produces a unique digest."""
        digests = [sha512(b"x" * n) for n in [111, 112, 127, 128, 255, 256]]
        assert len(set(digests)) == 6  # all distinct


# ---- Edge Cases ----


class TestEdgeCases:
    def test_single_zero_byte(self) -> None:
        result = sha512(b"\x00")
        assert len(result) == 64
        assert result != sha512(b"")  # null byte != empty string

    def test_single_ff_byte(self) -> None:
        result = sha512(b"\xff")
        assert len(result) == 64

    def test_all_byte_values(self) -> None:
        """Can hash all 256 possible byte values."""
        result = sha512(bytes(range(256)))
        assert len(result) == 64

    def test_utf8_text(self) -> None:
        """Works correctly on UTF-8 encoded text."""
        text = "Hello, 世界!".encode()
        result = sha512(text)
        assert len(result) == 64

    def test_binary_zeros(self) -> None:
        """1000 zero bytes."""
        result = sha512(b"\x00" * 1000)
        assert len(result) == 64

    def test_different_single_bytes(self) -> None:
        """Every single-byte input should produce a unique digest."""
        digests = {sha512(bytes([i])) for i in range(256)}
        assert len(digests) == 256  # all distinct


# ---- sha512_hex ----


class TestSha512Hex:
    def test_returns_string(self) -> None:
        assert isinstance(sha512_hex(b""), str)

    def test_length_is_128(self) -> None:
        assert len(sha512_hex(b"")) == 128
        assert len(sha512_hex(b"hello")) == 128

    def test_lowercase(self) -> None:
        result = sha512_hex(b"abc")
        assert result == result.lower()
        assert not any(c.isupper() for c in result)

    def test_matches_digest_hex(self) -> None:
        """sha512_hex(data) == sha512(data).hex()"""
        for msg in [b"", b"abc", b"hello world"]:
            assert sha512_hex(msg) == sha512(msg).hex()

    def test_fips_vector(self) -> None:
        assert sha512_hex(b"abc") == (
            "ddaf35a193617abacc417349ae204131"
            "12e6fa4e89a97ea20a9eeee64b55d39a"
            "2192992a274fc1a836ba3c23a3feebbd"
            "454d4423643ce80e2a9ac94fa54ca49f"
        )


# ---- Streaming API (SHA512Hasher class) ----


class TestStreaming:
    """The SHA512Hasher streaming hasher must produce the same results as sha512()."""

    def test_single_update_equals_oneshot(self) -> None:
        h = SHA512Hasher()
        h.update(b"abc")
        assert h.digest() == sha512(b"abc")

    def test_split_at_byte_boundary(self) -> None:
        """Splitting input should not affect the result."""
        h = SHA512Hasher()
        h.update(b"ab")
        h.update(b"c")
        assert h.digest() == sha512(b"abc")

    def test_split_at_block_boundary(self) -> None:
        """Splitting exactly at 128-byte block boundary."""
        data = b"x" * 256
        h = SHA512Hasher()
        h.update(data[:128])
        h.update(data[128:])
        assert h.digest() == sha512(data)

    def test_many_tiny_updates(self) -> None:
        """One byte at a time for 200 bytes."""
        data = bytes(range(200))
        h = SHA512Hasher()
        for byte in data:
            h.update(bytes([byte]))
        assert h.digest() == sha512(data)

    def test_empty_input(self) -> None:
        h = SHA512Hasher()
        assert h.digest() == sha512(b"")

    def test_digest_is_nondestructive(self) -> None:
        """Calling digest() twice returns the same bytes."""
        h = SHA512Hasher()
        h.update(b"abc")
        d1 = h.digest()
        d2 = h.digest()
        assert d1 == d2

    def test_update_after_digest(self) -> None:
        """Can continue updating after calling digest()."""
        h = SHA512Hasher()
        h.update(b"ab")
        _ = h.digest()  # snapshot
        h.update(b"c")
        assert h.digest() == sha512(b"abc")

    def test_hex_digest(self) -> None:
        h = SHA512Hasher()
        h.update(b"abc")
        assert h.hex_digest() == sha512_hex(b"abc")

    def test_copy_is_independent(self) -> None:
        """Modifying a copy does not affect the original."""
        h = SHA512Hasher()
        h.update(b"ab")
        h2 = h.copy()
        h2.update(b"c")
        h.update(b"x")  # different suffix on original
        assert h2.digest() == sha512(b"abc")
        assert h.digest() == sha512(b"abx")

    def test_copy_same_result(self) -> None:
        """A copy of a hasher produces the same digest as the original."""
        h = SHA512Hasher()
        h.update(b"abc")
        h2 = h.copy()
        assert h.digest() == h2.digest()

    def test_fips_vector_streaming(self) -> None:
        """FIPS vectors work correctly via the streaming interface."""
        h = SHA512Hasher()
        h.update(b"a" * 500_000)
        h.update(b"a" * 500_000)
        assert h.digest() == sha512(b"a" * 1_000_000)

    def test_chaining(self) -> None:
        """update() returns self for method chaining."""
        h = SHA512Hasher()
        result = h.update(b"ab").update(b"c").hex_digest()
        assert result == sha512_hex(b"abc")


@contextmanager
def _raises(
    exc_type: type[BaseException],
    match: str | None = None,
) -> Iterator[None]:
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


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
    """Collect all sha512 tests into a deterministic Suite."""
    suite = Suite()
    for attr_name, obj in list(globals().items()):
        if attr_name.startswith("Test") and isinstance(obj, type):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(cls: type[Any] = obj, method_name: str = name) -> None:
                        getattr(cls(), method_name)()

                    suite.add(f"{obj.__name__}.{name}", _wrap(_call))
        elif attr_name.startswith("test_") and callable(obj):
            suite.add(attr_name, _wrap(obj))
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
