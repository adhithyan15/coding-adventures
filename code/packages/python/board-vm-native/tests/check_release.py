"""Run against the library as a release builds it, after the tests.

The tests need a deliberate panic, ``sim_panic_probe``, which is behind the
``panic-probe`` cargo feature.  The BUILD compiles with it, runs them, compiles
again without it and then runs this, so that the library left in ``src/`` is
the release one, and is shown to be.
"""

from __future__ import annotations

import board_vm_native
from board_vm_native import board_vm_native as native

assert hasattr(native, "sim_open"), "the control: the sim entries are there"
assert not hasattr(native, "sim_panic_probe"), "a release build has the panic probe"
with open(native.__file__, "rb") as library:
    assert b"panic_probe" not in library.read(), "a release build names the panic probe"
print("release build: no panic probe")
