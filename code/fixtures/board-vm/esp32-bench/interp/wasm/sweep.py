"""BVM21: run every cell of one WebAssembly runtime on one board.

    python3 sweep.py <runtime> <board> <port> <cpu-hz> <trials> <image-dir> <run-dir>

<runtime> is wasm3, wamr_classic or wamr_fast; <image-dir> is
build_wasm.sh's output for that runtime and <board>. A WebAssembly runtime
has no REPL to upload a workload through: each workload is its own image
(as in a BVM20 embedded build), so each cell flashes one image with
../../flash.sh, then runs `bvm-bench collect` <trials> trials into
<run-dir>/raw/<mode>-<workload>.txt, the layout analyze.py reads.

Before an image is flashed, every file ../../flash.sh writes to the board
for it (FLASHED_FILES: on the ESP32 the bootloader, partition table,
boot_app0 and app; on the Pico the ELF picotool loads; on the Uno R4 the
binary bossac writes) must be listed in <image-dir>/images.sha256 and match
its SHA-256 there; a file missing from the list fails the cell. The run
records the hash of images.sha256 as its firmware_sha256, and the sweep
refuses to flash anything unless images.sha256 still has that hash
(firmware.sha256, written by build_wasm.sh); the bytes it checked are
copied into <run-dir>. A file could still change between its check and the
flasher reading it: the hashes guard against a stale or rebuilt image
directory, not against someone racing the sweep. <cpu-hz> is the
clock the board's BVM20 firmware runs at (240000000, 125000000, 48000000):
a cell whose boot chunk reports another one fails. On the Uno R4, after a
cell's trials the board's boot chunk is asked for again, without a reset,
into <run-dir>/after/<mode>-<workload>.txt: it carries the stack high-water
marks, and a cell whose stack ran past its limit fails. The other boards
report no stack marks, and the ESP32 DevKit resets when the host closes its
port (macOS drops DTR and RTS on close; measured: the heap a trial had used
was free again at the next open), so facts asked for there would describe a
fresh boot, not the run.

The host tool is $BVM_BENCH_HOST; the board is reached as <board>, at the
BVM20 firmware's line settings. The run records itself in <run-dir>/meta.json
(../sweep_common.py). compare_interp.py refuses a run that is not complete or
was made from a dirty tree.

Exits non-zero if any cell fails; the other cells still run.
"""

from __future__ import annotations

import importlib.util
import os
import subprocess
import sys
from collections.abc import Callable, Mapping
from pathlib import Path

HERE = Path(__file__).resolve().parent
RUNTIMES = ("wasm3", "wamr_classic", "wamr_fast")


def _load_hosted():
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(
        "hosted_sweep", HERE.parent / "hosted_sweep.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


hosted = _load_hosted()
FLASHED_FILES = hosted.FLASHED_FILES
expected_images = hosted.expected_images
run_cell = hosted.run_cell


def main(
    argv: list[str],
    run: Callable = subprocess.run,
    environ: Mapping[str, str] = os.environ,
) -> int:
    return hosted.main(argv, RUNTIMES, __doc__, run, environ)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
