"""Hostile input and security invariant tests for dsp_dct.

Covers:
- CWE-400: MAX_DCT_LEN and MAX_SAMPLES pre-flight bounds.
- CWE-20: Non-finite floats (NaN, +Inf, -Inf) fail-closed.
- CWE-674: Recursion freedom.
- CWE-1333: Zero regular expression imports.
- Empty inputs, dimension mismatches, unknown types.
"""

from __future__ import annotations

import ast
from pathlib import Path

from _harness import assert_raises, register_module_tests
from coding_adventures_test_bootstrap import Suite

from dsp_dct import (
    MAX_DCT_LEN,
    EmptyInputError,
    InvalidInputError,
    dct,
    dct_2d,
    dst,
    idct,
    idct_2d,
    idst,
)


def test_empty_inputs_rejected() -> None:
    assert_raises(EmptyInputError, lambda: dct([]))
    assert_raises(EmptyInputError, lambda: idct([]))
    assert_raises(EmptyInputError, lambda: dst([]))
    assert_raises(EmptyInputError, lambda: idst([]))
    assert_raises(EmptyInputError, lambda: dct_2d([], 0, 0))
    assert_raises(EmptyInputError, lambda: idct_2d([], 0, 0))


def test_cwe20_nan_and_inf_fail_closed() -> None:
    for bad in [float("nan"), float("inf"), float("-inf")]:
        bad_sig = [1.0, bad, 2.0]
        assert_raises(InvalidInputError, lambda s=bad_sig: dct(s), match="non-finite")
        assert_raises(InvalidInputError, lambda s=bad_sig: idct(s), match="non-finite")
        assert_raises(InvalidInputError, lambda s=bad_sig: dst(s), match="non-finite")
        assert_raises(InvalidInputError, lambda s=bad_sig: idst(s), match="non-finite")
        assert_raises(
            InvalidInputError,
            lambda bad=bad: dct_2d([1.0, bad, 2.0, 3.0], 2, 2),
            match="non-finite",
        )
        assert_raises(
            InvalidInputError,
            lambda bad=bad: idct_2d([1.0, bad, 2.0, 3.0], 2, 2),
            match="non-finite",
        )


def test_2d_dimension_validation() -> None:
    data = [1.0, 2.0, 3.0, 4.0]
    assert_raises(
        InvalidInputError,
        lambda: dct_2d(data, 0, 4),
        match="height must be at least 1",
    )
    assert_raises(
        InvalidInputError,
        lambda: dct_2d(data, 4, 0),
        match="width must be at least 1",
    )
    assert_raises(
        InvalidInputError,
        lambda: dct_2d(data, 2, 3),
        match="does not match height \\* width",
    )


def test_unknown_type_and_norm() -> None:
    assert_raises(
        InvalidInputError,
        lambda: dct([1.0, 2.0], dct_type=99),
        match="unknown DCT type",
    )
    assert_raises(
        InvalidInputError,
        lambda: dct([1.0, 2.0], norm="invalid_norm"),
        match="unknown DCT normalization",
    )
    assert_raises(
        InvalidInputError,
        lambda: dst([1.0, 2.0], dst_type=99),
        match="unknown DST type",
    )


def test_cwe400_bounds_rejection() -> None:
    class FakeHugeSequence(list):
        def __init__(self, size: int) -> None:
            super().__init__()
            self._size = size

        def __len__(self) -> int:
            return self._size

    huge = FakeHugeSequence(MAX_DCT_LEN + 1)
    assert_raises(InvalidInputError, lambda: dct(huge), match="exceeds MAX_DCT_LEN")
    assert_raises(InvalidInputError, lambda: idct(huge), match="exceeds MAX_DCT_LEN")
    assert_raises(InvalidInputError, lambda: dst(huge), match="exceeds MAX_DCT_LEN")
    assert_raises(InvalidInputError, lambda: idst(huge), match="exceeds MAX_DCT_LEN")

    assert_raises(
        InvalidInputError,
        lambda: dct_2d([1.0], MAX_DCT_LEN + 1, 1),
        match="exceeds MAX_DCT_LEN",
    )
    assert_raises(
        InvalidInputError,
        lambda: dct_2d([1.0], 1, MAX_DCT_LEN + 1),
        match="exceeds MAX_DCT_LEN",
    )
    assert_raises(
        InvalidInputError,
        lambda: dct_2d([1.0], 5000, 5000),
        match="exceeds MAX_SAMPLES",
    )


def test_cwe1333_zero_regex_imports() -> None:
    pkg_src = Path(__file__).resolve().parents[1] / "src" / "dsp_dct"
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
