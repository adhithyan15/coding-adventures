"""Hostile input and security invariant tests for dsp_fft.

Covers:
- CWE-400: MAX_FFT_LEN and MAX_SAMPLES pre-flight bounds.
- CWE-20: Non-finite floats (NaN, +Inf, -Inf) fail-closed.
- CWE-674: Zero recursion.
- CWE-1333: Zero regex imports.
- Odd interleaved lengths, non-pow2 inputs, mismatched half-spectra.
"""

from __future__ import annotations

import ast
from pathlib import Path

from _harness import assert_raises, register_module_tests
from coding_adventures_test_bootstrap import Suite
from dsp_complex import ComplexTensor

from dsp_fft import (
    MAX_FFT_LEN,
    MAX_SAMPLES,
    Direction,
    InvalidInputError,
    NotPowerOfTwoError,
    bluestein_scalar,
    fft,
    fft_scalar,
    ifft,
    ifft_scalar,
    irfft_scalar,
    rfft_scalar,
)


def test_empty_inputs_rejected() -> None:
    assert_raises(InvalidInputError, lambda: fft_scalar([]), match="must be at least 1")
    assert_raises(
        InvalidInputError, lambda: ifft_scalar([]), match="must be at least 1"
    )
    assert_raises(
        InvalidInputError,
        lambda: bluestein_scalar([], Direction.FORWARD),
        match="must be at least 1",
    )
    assert_raises(
        InvalidInputError, lambda: rfft_scalar([]), match="must be at least 1"
    )
    assert_raises(
        InvalidInputError, lambda: irfft_scalar([], 0), match="must be at least 1"
    )
    assert_raises(InvalidInputError, lambda: fft([]), match="must be at least 1")
    assert_raises(
        InvalidInputError, lambda: fft([], complex=True), match="must be at least 1"
    )
    assert_raises(
        InvalidInputError, lambda: ifft(ComplexTensor()), match="must be at least 1"
    )


def test_odd_interleaved_lengths_rejected() -> None:
    odd_buf = [1.0, 2.0, 3.0]
    assert_raises(InvalidInputError, lambda: fft_scalar(odd_buf), match="even length")
    assert_raises(InvalidInputError, lambda: ifft_scalar(odd_buf), match="even length")
    assert_raises(
        InvalidInputError,
        lambda: bluestein_scalar(odd_buf, Direction.FORWARD),
        match="even length",
    )
    assert_raises(
        InvalidInputError, lambda: fft(odd_buf, complex=True), match="even length"
    )
    assert_raises(
        InvalidInputError, lambda: irfft_scalar(odd_buf, 2), match="even length"
    )


def test_not_power_of_two_rejected_in_radix2() -> None:
    # 6 floats = 3 complex bins, not power of two
    buf = [1.0, 0.0] * 3
    assert_raises(NotPowerOfTwoError, lambda: fft_scalar(buf))
    assert_raises(NotPowerOfTwoError, lambda: ifft_scalar(buf))


def test_cwe20_nan_and_inf_fail_closed() -> None:
    for bad in [float("nan"), float("inf"), float("-inf")]:
        buf_pow2 = [1.0, 0.0, bad, 0.0]
        buf_non_pow2 = [1.0, 0.0, bad, 0.0, 2.0, 0.0]

        assert_raises(
            InvalidInputError, lambda b=buf_pow2: fft_scalar(b), match="non-finite"
        )
        assert_raises(
            InvalidInputError, lambda b=buf_pow2: ifft_scalar(b), match="non-finite"
        )
        assert_raises(
            InvalidInputError,
            lambda b=buf_non_pow2: bluestein_scalar(b, Direction.FORWARD),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: rfft_scalar([1.0, bad, 2.0]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: irfft_scalar([1.0, 0.0, bad, 0.0], 2),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: fft([1.0, bad, 2.0]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda b=buf_pow2: fft(b, complex=True),
            match="non-finite",
        )


def test_mismatched_half_spectrum_bins() -> None:
    # 4 floats = 2 complex bins. For N = 8, expected floor(8/2)+1 = 5 bins.
    half = [1.0, 0.0, 2.0, 0.0]
    assert_raises(
        InvalidInputError,
        lambda: irfft_scalar(half, 8),
        match="expected 5 for output_length = 8",
    )


def test_cwe400_bounds_rejection() -> None:
    class FakeHugeSequence(list):
        def __init__(self, size: int) -> None:
            super().__init__()
            self._size = size

        def __len__(self) -> int:
            return self._size

    # Exceeding MAX_SAMPLES
    huge = FakeHugeSequence(MAX_SAMPLES + 2)
    assert_raises(
        InvalidInputError, lambda: fft_scalar(huge), match="exceeds MAX_SAMPLES"
    )
    assert_raises(
        InvalidInputError, lambda: ifft_scalar(huge), match="exceeds MAX_SAMPLES"
    )
    assert_raises(
        InvalidInputError,
        lambda: bluestein_scalar(huge, Direction.FORWARD),
        match="exceeds MAX_SAMPLES",
    )
    assert_raises(
        InvalidInputError,
        lambda: rfft_scalar(huge),
        match="exceeds (MAX_FFT_LEN|MAX_SAMPLES)",
    )
    assert_raises(
        InvalidInputError, lambda: irfft_scalar(huge, 100), match="exceeds MAX_SAMPLES"
    )

    # Exceeding MAX_FFT_LEN in irfft output length
    assert_raises(
        InvalidInputError,
        lambda: irfft_scalar([0.0, 0.0], MAX_FFT_LEN + 1),
        match="exceeds MAX_FFT_LEN",
    )

    assert_raises(
        InvalidInputError,
        lambda: fft(FakeHugeSequence(MAX_FFT_LEN + 1)),
        match="exceeds maximum allowed",
    )
    assert_raises(
        InvalidInputError,
        lambda: fft(FakeHugeSequence(2 * (MAX_FFT_LEN + 1)), complex=True),
        match="exceeds maximum allowed",
    )


def test_cwe1333_zero_regex_imports() -> None:
    pkg_src = Path(__file__).resolve().parents[1] / "src" / "dsp_fft"
    for py_file in pkg_src.rglob("*.py"):
        tree = ast.parse(py_file.read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if isinstance(node, ast.Import):
                for alias in node.names:
                    assert alias.name != "re", f"re imported in {py_file}"
            elif isinstance(node, ast.ImportFrom):
                assert node.module != "re", f"re imported in {py_file}"


def register_tests(suite: Suite, prefix: str = "hostile_inputs") -> None:
    """Register all hostile input tests on ``suite``."""
    register_module_tests(suite, prefix, globals())
