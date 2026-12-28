"""
================================================================
_default_accel — the one place the default backend is chosen
================================================================

``ml_framework_core`` asks "is the Rust extension installed?" exactly once,
here, at the package boundary, and freezes the answer into an object::

    load_rust_extension()  ──>  RustAccel(extension or None)  ──> DEFAULT_ACCEL

Everything downstream receives an accelerator as an argument; ``a @ b`` and
the other operators receive this one.  It is bound as a default argument of
``Function.apply``, so nothing needs to (or can usefully) reassign it later:
to use a different backend, pass ``accel=``.

Known gap (MX10): CLAUDE.md rule 17 says reusable code should not default to
a native backend.  This module is that default, kept so the torch, keras and
tf layers behave as before.
"""

from __future__ import annotations

from typing import Final

from ._rust_backend import RustAccel, load_rust_extension

_extension, _ = load_rust_extension()

DEFAULT_ACCEL: Final[RustAccel] = RustAccel(_extension)
