"""Hostile input and security invariant tests for dsp_conv.

Covers:
- CWE-400: MAX_SAMPLES and MAX_KERNEL_LEN pre-flight bounds.
- CWE-20: Non-finite floats (NaN, +Inf, -Inf) fail-closed.
- CWE-674: Zero recursion.
- CWE-1333: Zero regular expression imports.
- Empty signals, empty kernels, dimension mismatches, kernel too large.
"""

from __future__ import annotations

import ast
from pathlib import Path

from _harness import assert_raises, register_module_tests
from coding_adventures_test_bootstrap import Suite

from dsp_conv import (
    MAX_KERNEL_LEN,
    MAX_SAMPLES,
    ConvMode,
    EmptyKernelError,
    EmptySignalError,
    ImageSizeMismatchError,
    InvalidInputError,
    KernelTooLargeError,
    box_blur_kernel,
    conv1d,
    conv2d,
    convolve,
    convolve2d,
    correlate,
    extend_index,
    fft_convolve,
    gaussian_blur_kernel,
    overlap_add,
    parse_boundary_mode,
    parse_conv_mode,
    sep_conv2d,
    sharpen_kernel,
)


def test_empty_inputs_rejected() -> None:
    assert_raises(EmptySignalError, lambda: conv1d([], [1.0]))
    assert_raises(EmptyKernelError, lambda: conv1d([1.0], []))
    assert_raises(EmptySignalError, lambda: convolve([], [1.0]))
    assert_raises(EmptyKernelError, lambda: convolve([1.0], []))
    assert_raises(EmptySignalError, lambda: correlate([], [1.0]))
    assert_raises(EmptyKernelError, lambda: correlate([1.0], []))
    assert_raises(EmptySignalError, lambda: fft_convolve([], [1.0]))
    assert_raises(EmptyKernelError, lambda: fft_convolve([1.0], []))
    assert_raises(EmptySignalError, lambda: overlap_add([], [1.0]))
    assert_raises(EmptyKernelError, lambda: overlap_add([1.0], []))
    assert_raises(ImageSizeMismatchError, lambda: conv2d([1.0], [1.0], 0, 1, 1, 1))
    assert_raises(EmptyKernelError, lambda: conv2d([1.0], [1.0], 1, 1, 0, 1))
    assert_raises(
        ImageSizeMismatchError, lambda: sep_conv2d([1.0], [1.0], [1.0], 0, 1)
    )
    assert_raises(EmptyKernelError, lambda: sep_conv2d([1.0], [], [1.0], 1, 1))
    assert_raises(EmptyKernelError, lambda: sep_conv2d([1.0], [1.0], [], 1, 1))
    assert_raises(EmptySignalError, lambda: convolve2d([], [[1.0]]))
    assert_raises(EmptyKernelError, lambda: convolve2d([[1.0]], []))
    assert_raises(
        ImageSizeMismatchError, lambda: convolve2d([[1.0, 2.0], [3.0]], [[1.0]])
    )
    assert_raises(
        ImageSizeMismatchError, lambda: convolve2d([[1.0]], [[1.0, 2.0], [3.0]])
    )
    assert_raises(
        ImageSizeMismatchError,
        lambda: convolve2d(
            [1.0], [1.0], image_height=0, image_width=1, kernel_height=1, kernel_width=1
        ),
    )
    assert_raises(
        ImageSizeMismatchError,
        lambda: convolve2d(
            [1.0], [1.0], image_height=1, image_width=0, kernel_height=1, kernel_width=1
        ),
    )
    assert_raises(
        EmptyKernelError,
        lambda: convolve2d(
            [1.0], [1.0], image_height=1, image_width=1, kernel_height=0, kernel_width=1
        ),
    )
    assert_raises(
        EmptyKernelError,
        lambda: convolve2d(
            [1.0], [1.0], image_height=1, image_width=1, kernel_height=1, kernel_width=0
        ),
    )
    assert_raises(
        ImageSizeMismatchError,
        lambda: convolve2d(
            [1.0], [1.0], image_height=1, image_width=2, kernel_height=1, kernel_width=1
        ),
    )
    assert_raises(
        ImageSizeMismatchError,
        lambda: convolve2d(
            [1.0], [1.0], image_height=1, image_width=1, kernel_height=1, kernel_width=2
        ),
    )
    assert_raises(ImageSizeMismatchError, lambda: convolve2d([1.0], [1.0]))
    assert_raises(ImageSizeMismatchError, lambda: convolve2d([[1.0]], [1.0]))
    assert_raises(
        KernelTooLargeError,
        lambda: convolve2d([[1.0]], [[1.0, 2.0]], mode=ConvMode.VALID),
    )


def test_cwe20_nan_and_inf_fail_closed() -> None:
    for bad in [float("nan"), float("inf"), float("-inf")]:
        assert_raises(
            InvalidInputError,
            lambda bad=bad: conv1d([1.0, bad], [0.5]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: conv1d([1.0], [0.5, bad]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: convolve([1.0, bad], [0.5]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: convolve([1.0], [0.5, bad]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: fft_convolve([1.0, bad], [0.5]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: fft_convolve([1.0], [0.5, bad]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: overlap_add([1.0, bad], [0.5]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: overlap_add([1.0], [0.5, bad]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: conv2d([1.0, bad, 0.0, 0.0], [1.0], 2, 2, 1, 1),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: conv2d([1.0, 0.0, 0.0, 0.0], [bad], 2, 2, 1, 1),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: convolve2d([[1.0, bad]], [[1.0]]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: convolve2d([[1.0]], [[bad]]),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: sep_conv2d([1.0, bad, 0.0, 0.0], [1.0], [1.0], 2, 2),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: sep_conv2d([1.0, 0.0, 0.0, 0.0], [bad], [1.0], 2, 2),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: sep_conv2d([1.0, 0.0, 0.0, 0.0], [1.0], [bad], 2, 2),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: gaussian_blur_kernel(bad, 5),
            match="positive and finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: sharpen_kernel(bad),
            match="must be finite",
        )


def test_kernel_too_large_rejected() -> None:
    # 1D valid mode where kernel > signal
    assert_raises(
        KernelTooLargeError,
        lambda: convolve([1.0, 2.0], [1.0, 2.0, 3.0], mode=ConvMode.VALID),
    )
    assert_raises(
        KernelTooLargeError,
        lambda: fft_convolve([1.0, 2.0], [1.0, 2.0, 3.0], mode=ConvMode.VALID),
    )
    assert_raises(
        KernelTooLargeError,
        lambda: overlap_add([1.0, 2.0], [1.0, 2.0, 3.0], mode=ConvMode.VALID),
    )

    # 2D where kernel dimensions exceed image dimensions
    assert_raises(
        KernelTooLargeError,
        lambda: conv2d([1.0, 2.0, 3.0, 4.0], [1.0] * 9, 2, 2, 3, 3),
    )
    assert_raises(
        KernelTooLargeError,
        lambda: convolve2d([[1.0]], [[1.0, 2.0], [3.0, 4.0]], mode=ConvMode.VALID),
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
        InvalidInputError,
        lambda: conv1d(huge_samples, [1.0]),
        match="exceeds MAX_SAMPLES",
    )
    assert_raises(
        InvalidInputError,
        lambda: convolve(huge_samples, [1.0]),
        match="exceeds MAX_SAMPLES",
    )
    assert_raises(
        InvalidInputError,
        lambda: fft_convolve(huge_samples, [1.0]),
        match="exceeds MAX_SAMPLES",
    )
    assert_raises(
        InvalidInputError,
        lambda: overlap_add(huge_samples, [1.0]),
        match="exceeds MAX_SAMPLES",
    )
    assert_raises(
        InvalidInputError,
        lambda: convolve2d(
            huge_samples,
            [1.0],
            image_height=1,
            image_width=MAX_SAMPLES + 1,
            kernel_height=1,
            kernel_width=1,
        ),
        match="exceeds MAX_SAMPLES",
    )
    huge_max = FakeHugeSequence(MAX_SAMPLES)
    huge_two = FakeHugeSequence(2)
    assert_raises(
        InvalidInputError,
        lambda: convolve2d(
            huge_max,
            huge_two,
            mode=ConvMode.FULL,
            image_height=MAX_SAMPLES,
            image_width=1,
            kernel_height=2,
            kernel_width=1,
        ),
        match="exceeds MAX_SAMPLES",
    )

    huge_kernel = FakeHugeSequence(MAX_KERNEL_LEN + 1)
    assert_raises(
        InvalidInputError,
        lambda: conv1d([1.0], huge_kernel),
        match="exceeds MAX_KERNEL_LEN",
    )
    assert_raises(
        InvalidInputError,
        lambda: convolve([1.0], huge_kernel),
        match="exceeds MAX_KERNEL_LEN",
    )
    assert_raises(
        InvalidInputError,
        lambda: fft_convolve([1.0], huge_kernel),
        match="exceeds MAX_KERNEL_LEN",
    )
    assert_raises(
        InvalidInputError,
        lambda: overlap_add([1.0], huge_kernel),
        match="exceeds MAX_KERNEL_LEN",
    )
    assert_raises(
        InvalidInputError,
        lambda: gaussian_blur_kernel(1.0, MAX_KERNEL_LEN + 1),
        match="exceeds MAX_KERNEL_LEN",
    )
    assert_raises(
        InvalidInputError,
        lambda: box_blur_kernel(MAX_KERNEL_LEN + 1),
        match="exceeds MAX_KERNEL_LEN",
    )


def test_invalid_parameters_and_parsing() -> None:
    assert_raises(
        InvalidInputError,
        lambda: parse_boundary_mode("nonexistent"),
        match="unsupported boundary mode",
    )
    assert_raises(
        InvalidInputError,
        lambda: parse_conv_mode("nonexistent"),
        match="unsupported conv mode",
    )
    assert_raises(
        InvalidInputError,
        lambda: gaussian_blur_kernel(1.0, 4),
        match="odd and > 0",
    )
    assert_raises(
        InvalidInputError,
        lambda: gaussian_blur_kernel(1.0, 0),
        match="odd and > 0",
    )
    assert_raises(
        InvalidInputError,
        lambda: gaussian_blur_kernel(-1.0, 5),
        match="positive and finite",
    )
    assert_raises(
        InvalidInputError,
        lambda: box_blur_kernel(0),
        match="must be > 0",
    )
    assert_raises(
        InvalidInputError,
        lambda: overlap_add([1.0], [1.0], block_size=0),
        match="block_size must be > 0",
    )

    # 1D reflect on length 1
    assert extend_index(5, 1, parse_boundary_mode("reflect")) == 0


def test_cwe1333_zero_regex_imports() -> None:
    pkg_src = Path(__file__).resolve().parents[1] / "src" / "dsp_conv"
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
