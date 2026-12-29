"""BVM21: run every cell of one WebAssembly runtime on one board.

    python3 sweep.py <runtime> <board> <port> <cpu-hz> <trials> <image-dir> <run-dir>

<runtime> is wasm3, wamr_classic or wamr_fast; <image-dir> is
build_wasm.sh's output for that runtime and <board>. A WebAssembly runtime
has no REPL to upload a workload through: each workload is its own image
(as in a BVM20 embedded build), so each cell flashes one image with
../../flash.sh, then runs `bvm-bench collect` <trials> trials into
<run-dir>/raw/<mode>-<workload>.txt, the layout analyze.py reads.

Before an image is flashed its SHA-256 must equal the one build_wasm.sh
recorded in <image-dir>/images.sha256, whose own hash the run records as
its firmware_sha256; images.sha256 is copied into <run-dir>. <cpu-hz> is the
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

import hashlib
import importlib.util
import os
import subprocess
import sys
from collections.abc import Callable, Mapping
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parents[1]
BOARDS = ("esp32", "pico", "uno_r4")
RUNTIMES = ("wasm3", "wamr_classic", "wamr_fast")
# Boards whose facts carry stack high-water marks (see the docstring).
STACK_BOARDS = ("uno_r4",)
IMAGE_NAMES = {
    "esp32": "bvm_bench.ino.bin",
    "uno_r4": "bvm_bench.ino.bin",
    "pico": "bvm_bench.bin",
}


def _load_common():
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(
        "sweep_common", HERE.parent / "sweep_common.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


common = _load_common()


def expected_images(image_dir: Path) -> dict[str, str]:
    """<workload>/image/<file> -> SHA-256, from images.sha256."""
    images = {}
    for line in (image_dir / "images.sha256").read_text().splitlines():
        digest, name = line.split(None, 1)
        images[name.strip()] = digest
    return images


def call(
    run: Callable, command: list[str], timeout: int, what: str
) -> tuple[str, str] | None:
    """None if the command succeeded, else (kind of failure, its text)."""
    try:
        r = run(command, capture_output=True, text=True, timeout=timeout, check=False)
    except subprocess.TimeoutExpired:
        return f"{what} timed out", ""
    if r.returncode:
        return f"{what} failed", r.stderr.strip()[-300:]
    return None


def stack_problems(boot: dict[str, str]) -> list[str]:
    """Why a boot chunk shows a stack that ran out (the Uno R4's fields)."""
    found = []
    over = boot.get("stack_overflow_bytes", "0")
    if over != "0":
        found.append(f"the main stack ran {over} bytes past its limit")
    used, size = boot.get("bench_stack_used"), boot.get("bench_stack_bytes")
    if used is not None and size is not None and int(used) >= int(size):
        found.append(f"the bench stack was used to its end ({used} bytes)")
    return found


def run_cell(
    host: str,
    board: str,
    port: str,
    cpu_hz: int,
    trials: int,
    image_dir: Path,
    run_dir: Path,
    mode: str,
    workload: str,
    images: dict[str, str],
    run: Callable = subprocess.run,
) -> tuple[str, str] | None:
    """None on success, else (kind of failure, its full text)."""
    built = image_dir / workload / "image"
    name = f"{workload}/image/{IMAGE_NAMES[board]}"
    if name not in images:
        return "no recorded hash for the image", name
    digest = hashlib.sha256((image_dir / name).read_bytes()).hexdigest()
    if digest != images[name]:
        return "image differs from images.sha256", f"{name}: {digest}"
    flash = [str(BENCH / "flash.sh"), board, str(built), port]
    out = run_dir / "raw" / f"{mode}-{workload}.txt"
    collect = [host, "collect", board, port, mode, workload, str(trials), str(out)]
    why = call(run, flash, 300, "flash") or call(run, collect, 1800, "collect")
    if why:
        return why
    got = common.boot_cpu_hz(out)
    if got != cpu_hz:
        return f"ran at {got} Hz, not {cpu_hz}", ""
    if board not in STACK_BOARDS:
        return None
    after = run_dir / "after" / f"{mode}-{workload}.txt"
    why = call(run, [host, "info", board, port, str(after)], 60, "info")
    if why:
        return why
    problems = stack_problems(common.boot_fields(after) or {})
    if problems:
        return "; ".join(problems), ""
    return None


def main(
    argv: list[str],
    run: Callable = subprocess.run,
    environ: Mapping[str, str] = os.environ,
) -> int:
    if len(argv) != 8 or argv[1] not in RUNTIMES or argv[2] not in BOARDS:
        print(__doc__, file=sys.stderr)
        return 2
    runtime, board, port = argv[1], argv[2], argv[3]
    cpu_hz, trials = int(argv[4]), int(argv[5])
    image_dir, run_dir = Path(argv[6]), Path(argv[7])
    host = environ.get("BVM_BENCH_HOST")
    if not host:
        print("set BVM_BENCH_HOST to the bvm-bench binary", file=sys.stderr)
        return 2
    meta = common.start_run(
        run_dir, runtime, board, cpu_hz, trials, image_dir, Path(host)
    )
    if meta is None:
        print(
            f"{run_dir.name}: not empty; a run never adds to an old one",
            file=sys.stderr,
        )
        return 2
    (run_dir / "images.sha256").write_bytes((image_dir / "images.sha256").read_bytes())
    (run_dir / "after").mkdir()
    images = expected_images(image_dir)
    (mode,) = common.modes(runtime)

    def cell(workload: str, variant: str) -> tuple[str, str] | None:
        return run_cell(
            host,
            board,
            port,
            cpu_hz,
            trials,
            image_dir,
            run_dir,
            mode,
            workload,
            images,
            run,
        )

    return common.run_cells(run_dir, meta, cell)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
