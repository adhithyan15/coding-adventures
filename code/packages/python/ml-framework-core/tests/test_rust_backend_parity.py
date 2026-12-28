"""
================================================================
test_rust_backend_parity — Rust versus pure Python
================================================================

Runs each accelerated op twice, forward and backward, on tensors above the
production thresholds: once with ``RustAccel(<the real extension>)`` and once
with ``RustAccel(None)``.

Without ``coding_adventures_matrix_rust_python`` there is nothing to compare,
so every test here is **skipped**, and the runner says so.  CI does not build
the extension today.  See ``code/packages/rust/matrix-rust-python/``.
"""

from __future__ import annotations

import unittest

from _cases import CASES, assert_close

from ml_framework_core import RustAccel, load_rust_extension

_EXTENSION, _AVAILABLE = load_rust_extension()

RUST = RustAccel(_EXTENSION)
PURE = RustAccel(None)

ROWS, COLS = 500, 200  # 100_000 cells: the elementwise threshold


@unittest.skipUnless(
    _AVAILABLE, "matrix_rust_python C extension not installed; parity not checked"
)
class RustParityTests(unittest.TestCase):
    """One test per case, so a skip or a failure names the op."""

    def _parity(self, name: str) -> None:
        case = CASES[name]
        assert_close(case(RUST, ROWS, COLS), case(PURE, ROWS, COLS))

    def test_add(self) -> None:
        self._parity("add")

    def test_sub(self) -> None:
        self._parity("sub")

    def test_mul(self) -> None:
        self._parity("mul")

    def test_div(self) -> None:
        self._parity("div")

    def test_neg(self) -> None:
        self._parity("neg")

    def test_abs(self) -> None:
        self._parity("abs")

    def test_pow(self) -> None:
        self._parity("pow")

    def test_matmul(self) -> None:
        self._parity("matmul")

    def test_relu(self) -> None:
        self._parity("relu")

    def test_sigmoid(self) -> None:
        self._parity("sigmoid")

    def test_tanh(self) -> None:
        self._parity("tanh")

    def test_gelu(self) -> None:
        self._parity("gelu")

    def test_softmax_dim0(self) -> None:
        self._parity("softmax_dim0")

    def test_softmax_dim1(self) -> None:
        self._parity("softmax_dim1")

    def test_sum_all(self) -> None:
        self._parity("sum_all")

    def test_sum_dim0(self) -> None:
        self._parity("sum_dim0")

    def test_sum_dim1_keep(self) -> None:
        self._parity("sum_dim1_keep")

    def test_mean_all(self) -> None:
        self._parity("mean_all")

    def test_mean_dim0(self) -> None:
        self._parity("mean_dim0")

    def test_mean_dim1_keep(self) -> None:
        self._parity("mean_dim1_keep")
