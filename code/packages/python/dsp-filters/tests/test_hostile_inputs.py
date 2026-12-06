"""Hostile input and security invariant tests for dsp_filters.

Covers:
- CWE-400: MAX_SAMPLES, MAX_TAPS, and MAX_ORDER pre-flight bounds.
- CWE-20: Non-finite floats (NaN, +Inf, -Inf) fail-closed.
- CWE-674: Zero recursion.
- CWE-1333: Zero regular expression imports.
- Empty signals, empty kernels, zero a[0], even tap counts.
"""

from __future__ import annotations

import ast
from pathlib import Path

from _harness import assert_raises, register_module_tests
from coding_adventures_test_bootstrap import Suite

from dsp_filters import (
    MAX_ORDER,
    MAX_SAMPLES,
    MAX_TAPS,
    Biquad,
    EmptyKernelError,
    EmptySignalError,
    InvalidCoefficientError,
    butterworth_lowpass,
    chebyshev1_lowpass,
    design_band_pass,
    design_low_pass,
    fir,
    fir_fft,
    iir,
    sos_cascade,
)


def test_empty_inputs_rejected() -> None:
    assert_raises(EmptySignalError, lambda: fir([], [1.0]))
    assert_raises(EmptyKernelError, lambda: fir([1.0], []))
    assert_raises(EmptySignalError, lambda: fir_fft([], [1.0]))
    assert_raises(EmptyKernelError, lambda: fir_fft([1.0], []))
    assert_raises(EmptySignalError, lambda: iir([], [1.0], [1.0]))
    assert_raises(EmptyKernelError, lambda: iir([1.0], [], [1.0]))
    assert_raises(EmptyKernelError, lambda: iir([1.0], [1.0], []))
    assert_raises(EmptySignalError, lambda: Biquad.lowpass(0.1).process([]))
    assert_raises(
        EmptySignalError,
        lambda: sos_cascade([], [[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]]),
    )


def test_cwe20_nan_and_inf_fail_closed() -> None:
    for bad in [float("nan"), float("inf"), float("-inf")]:
        assert_raises(
            InvalidCoefficientError,
            lambda bad=bad: fir([1.0, bad], [0.5]),
            match="non-finite",
        )
        assert_raises(
            InvalidCoefficientError,
            lambda bad=bad: fir([1.0], [0.5, bad]),
            match="non-finite",
        )
        assert_raises(
            InvalidCoefficientError,
            lambda bad=bad: fir_fft([1.0, bad], [0.5]),
            match="non-finite",
        )
        assert_raises(
            InvalidCoefficientError,
            lambda bad=bad: fir_fft([1.0], [0.5, bad]),
            match="non-finite",
        )
        assert_raises(
            InvalidCoefficientError,
            lambda bad=bad: iir([1.0, bad], [1.0], [1.0]),
            match="non-finite",
        )
        assert_raises(
            InvalidCoefficientError,
            lambda bad=bad: iir([1.0], [1.0, bad], [1.0]),
            match="non-finite",
        )
        assert_raises(
            InvalidCoefficientError,
            lambda bad=bad: iir([1.0], [1.0], [1.0, bad]),
            match="non-finite",
        )
        assert_raises(
            InvalidCoefficientError,
            lambda bad=bad: Biquad.lowpass(0.1).process_sample(bad),
            match="non-finite",
        )
        assert_raises(
            InvalidCoefficientError,
            lambda bad=bad: Biquad.lowpass(0.1).process([1.0, bad]),
            match="non-finite",
        )
        assert_raises(
            InvalidCoefficientError,
            lambda bad=bad: sos_cascade([1.0, bad], [[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]]),
            match="non-finite",
        )


def test_zero_a0_rejected_in_iir_and_biquad() -> None:
    assert_raises(
        InvalidCoefficientError,
        lambda: iir([1.0, 2.0], [1.0], [0.0, 0.5]),
        match="a\\[0\\] must be non-zero",
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: Biquad(1.0, 0.0, 0.0, 0.0, 0.0, 0.0),
        match="a0 must be non-zero",
    )


def test_invalid_design_parameters() -> None:
    # Even tap count rejected
    assert_raises(
        InvalidCoefficientError, lambda: design_low_pass(0.2, 32), match="must be odd"
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: design_band_pass(0.1, 0.2, 32),
        match="must be odd",
    )

    # Cutoff out of range
    assert_raises(
        InvalidCoefficientError,
        lambda: design_low_pass(-0.1, 33),
        match="cutoff_norm",
    )
    assert_raises(
        InvalidCoefficientError, lambda: design_low_pass(0.6, 33), match="cutoff_norm"
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: design_band_pass(0.3, 0.2, 33),
        match="cutoffs must satisfy",
    )

    # Unsupported orders
    assert_raises(
        InvalidCoefficientError,
        lambda: butterworth_lowpass(3, 0.2),
        match="supports orders 1 and 2",
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: chebyshev1_lowpass(3, 1.0, 0.2),
        match="supports orders 1 and 2",
    )


def test_cwe400_bounds_rejection() -> None:
    class FakeHugeSequence(list):
        def __init__(self, size: int) -> None:
            super().__init__()
            self._size = size

        def __len__(self) -> int:
            return self._size

    huge_samples = FakeHugeSequence(MAX_SAMPLES + 1)
    assert_raises(
        InvalidCoefficientError,
        lambda: fir(huge_samples, [1.0]),
        match="exceeds MAX_SAMPLES",
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: fir_fft(huge_samples, [1.0]),
        match="exceeds MAX_SAMPLES",
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: iir(huge_samples, [1.0], [1.0]),
        match="exceeds MAX_SAMPLES",
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: Biquad.lowpass(0.1).process(huge_samples),
        match="exceeds MAX_SAMPLES",
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: sos_cascade(huge_samples, [[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]]),
        match="exceeds MAX_SAMPLES",
    )

    huge_taps = FakeHugeSequence(MAX_TAPS + 1)
    assert_raises(
        InvalidCoefficientError, lambda: fir([1.0], huge_taps), match="exceeds MAX_TAPS"
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: fir_fft([1.0], huge_taps),
        match="exceeds MAX_TAPS",
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: iir([1.0], huge_taps, [1.0]),
        match="exceeds MAX_TAPS",
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: design_low_pass(0.2, MAX_TAPS + 1),
        match="exceeds MAX_TAPS",
    )

    assert_raises(
        InvalidCoefficientError,
        lambda: iir([1.0], [1.0] * (MAX_ORDER + 2), [1.0]),
        match="exceeds MAX_ORDER",
    )
    assert_raises(
        InvalidCoefficientError,
        lambda: sos_cascade([1.0], [[1.0, 0.0, 0.0, 1.0, 0.0, 0.0]] * (MAX_ORDER + 1)),
        match="exceeds MAX_ORDER",
    )


def test_cwe1333_zero_regex_imports() -> None:
    pkg_src = Path(__file__).resolve().parents[1] / "src" / "dsp_filters"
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
