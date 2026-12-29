"""Run against the library as a release builds it, after the tests.

The tests need a deliberate panic, ``sim_panic_probe``, which is behind the
``panic-probe`` cargo feature.  The BUILD compiles with it, runs them, compiles
again without it and then runs this, so that the library left in ``src/`` is
the release one, and is shown to be.
"""

from __future__ import annotations

from board_vm_native import board_vm_native as native


def require(holds: bool, failure: str) -> None:
    """Not ``assert``: ``python -O`` and ``PYTHONOPTIMIZE`` strip those."""
    if not holds:
        raise SystemExit(f"release check failed: {failure}")


require(hasattr(native, "sim_open"), "the control: the sim entries are not there")
require(hasattr(native, "serial_open"), "the control: the serial entries are not there")
require(not hasattr(native, "sim_panic_probe"), "the library has the panic probe")
require(not hasattr(native, "serial_panic_arm"), "the library has the panic probe")
with open(native.__file__, "rb") as library:
    built = library.read()
for name in (b"panic_probe", b"serial_panic_arm", b"panic probe at"):
    require(name not in built, "the library names the panic probe")
print("release build: no panic probe")
