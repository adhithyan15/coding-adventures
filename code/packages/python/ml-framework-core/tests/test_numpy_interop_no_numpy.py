"""
================================================================
test_numpy_interop_no_numpy — MX11 soft-dependency tests
================================================================

The MX11 spec mandates that ``Tensor.from_numpy`` and
``Tensor.to_numpy`` raise ``ImportError`` with a helpful message
pointing at ``pip install numpy`` when numpy isn't available at call
time — without crashing the package import or polluting state.

Both methods take the importer as a parameter (``import_numpy``), so the
"numpy not installed" environment is simulated by passing one that raises.
The interpreter's module table is left alone.

These tests **always run** (not skipped by NUMPY_AVAILABLE) because
the soft-dep behaviour is critical regardless of whether numpy is
installed in the test environment — we always want to know the error
path works.
"""

from __future__ import annotations

import unittest

from ml_framework_core import Tensor


def _numpy_not_installed() -> object:
    """An importer that fails the way ``import numpy`` does without numpy."""
    raise ModuleNotFoundError("No module named 'numpy'")


class NumpyInteropNoNumpyTests(unittest.TestCase):
    """Confirm both methods raise ImportError when numpy is missing."""

    def test_from_numpy_raises_importerror_when_numpy_missing(self) -> None:
        """Without numpy, ``from_numpy`` must raise ImportError pointing
        at the fix (`pip install numpy`), not crash with a NameError or
        confusing ModuleNotFoundError trace.
        """
        with self.assertRaises(ImportError) as ctx:
            Tensor.from_numpy(  # any non-array also fine
                [1, 2, 3], import_numpy=_numpy_not_installed
            )
        msg = str(ctx.exception)
        self.assertIn("numpy", msg.lower())
        self.assertIn("pip install numpy", msg)

    def test_to_numpy_raises_importerror_when_numpy_missing(self) -> None:
        """Same for ``to_numpy`` — must give the same helpful message."""
        t = Tensor([1.0, 2.0, 3.0], (3,))
        with self.assertRaises(ImportError) as ctx:
            t.to_numpy(import_numpy=_numpy_not_installed)
        msg = str(ctx.exception)
        self.assertIn("numpy", msg.lower())
        self.assertIn("pip install numpy", msg)


if __name__ == "__main__":
    unittest.main()
