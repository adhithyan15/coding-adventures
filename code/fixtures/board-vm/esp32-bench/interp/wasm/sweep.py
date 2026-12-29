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

import hashlib
import importlib.util
import os
import re
import subprocess
import sys
import time
from collections.abc import Callable, Mapping
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parents[1]
BOARDS = ("esp32", "pico", "uno_r4")
RUNTIMES = ("wasm3", "wamr_classic", "wamr_fast")
# Boards whose facts carry stack high-water marks (see the docstring).
STACK_BOARDS = ("uno_r4",)
# Every file flash.sh writes to the board, per board (see flash.sh).
FLASHED_FILES = {
    "esp32": (
        "bvm_bench.ino.bootloader.bin",
        "bvm_bench.ino.partitions.bin",
        "boot_app0.bin",
        "bvm_bench.ino.bin",
    ),
    "uno_r4": ("bvm_bench.ino.bin",),
    "pico": ("bvm_bench.elf",),
}
STACK_FIELDS = ("stack_overflow_bytes", "bench_stack_used", "bench_stack_bytes")


def _load_common():
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(
        "sweep_common", HERE.parent / "sweep_common.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


common = _load_common()


def parse_images(text: str) -> dict[str, str]:
    """<workload>/image/<file> -> SHA-256, from images.sha256's text."""
    images = {}
    for line in text.splitlines():
        digest, name = line.split(None, 1)
        images[name.strip()] = digest
    return images


def expected_images(image_dir: Path) -> dict[str, str]:
    return parse_images((image_dir / "images.sha256").read_text())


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
    """Why a boot chunk shows a stack that ran out (the Uno R4's fields).

    The fields are board-sent text: each must be present and plain ASCII
    digits, or the chunk proves nothing and the cell fails.
    """
    values = {}
    for key in STACK_FIELDS:
        text = boot.get(key)
        if text is None or not (text.isascii() and text.isdigit()):
            return [f"no readable {key} in the board's facts"]
        values[key] = int(text)
    found = []
    if values["stack_overflow_bytes"]:
        over = values["stack_overflow_bytes"]
        found.append(f"the main stack ran {over} bytes past its limit")
    if values["bench_stack_used"] >= values["bench_stack_bytes"]:
        used = values["bench_stack_used"]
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
    build: dict[str, str],
    run: Callable = subprocess.run,
    directory: str | None = None,
    out: Path | None = None,
) -> tuple[str, str] | None:
    """None on success, else (kind of failure, its full text). A control
    passes its own image `directory` (under <image-dir>) and `out`."""
    directory = directory or workload
    built = image_dir / directory / "image"
    for file in FLASHED_FILES[board]:
        name = f"{directory}/image/{file}"
        if name not in images:
            return "no recorded hash for a flashed file", name
        digest = hashlib.sha256((image_dir / name).read_bytes()).hexdigest()
        if digest != images[name]:
            return "image differs from images.sha256", f"{name}: {digest}"
    flash = [str(BENCH / "flash.sh"), board, str(built), port]
    out = out or run_dir / "raw" / f"{mode}-{workload}.txt"
    collect = [host, "collect", board, port, mode, workload, str(trials), str(out)]
    why = call(run, flash, 300, "flash") or call(run, collect, 1800, "collect")
    if why:
        return why
    got = common.boot_cpu_hz(out)
    if got != cpu_hz:
        return f"ran at {got} Hz, not {cpu_hz}", ""
    problem = common.boot_flash_problem(out, build) or common.boot_gates_problem(
        out, build["engine"], board
    )
    if problem:
        return problem, ""
    if common.analyze.load_cycles(out) is None:
        return "no intact load_cycles fact after the trials", ""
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
    try:
        meta = common.start_run(
            run_dir, runtime, board, cpu_hz, trials, image_dir, Path(host)
        )
    except (OSError, ValueError) as e:
        print(f"{image_dir.name}: {e}", file=sys.stderr)
        return 2
    if meta is None:
        print(
            f"{run_dir.name}: not empty; a run never adds to an old one",
            file=sys.stderr,
        )
        return 2

    def fail_run(reason: str) -> int:
        # Nothing was flashed; the record says why, and is finished.
        meta["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
        meta["status"] = "failed"
        meta["failures"] = [reason]
        common.write_meta(run_dir, meta)
        print(reason, file=sys.stderr)
        return 1

    # A set built with a stand-in builder (build_wasm.sh's BVM_BENCH_BUILD)
    # records a marker, not a digest, and is never flashed.
    if not re.fullmatch(r"[0-9a-f]{64}", meta["firmware_sha256"]):
        return fail_run(
            f"firmware.sha256 is not a SHA-256: {meta['firmware_sha256']!r}"
        )
    # One read of the list: the bytes hashed are the bytes copied and used.
    try:
        listing = (image_dir / "images.sha256").read_bytes()
        (run_dir / "images.sha256").write_bytes(listing)
        (run_dir / "after").mkdir()
    except OSError as e:
        return fail_run(f"cannot read or copy images.sha256: {e!r}")
    if hashlib.sha256(listing).hexdigest() != meta["firmware_sha256"]:
        return fail_run("images.sha256 does not match firmware.sha256")
    try:
        images = parse_images(listing.decode("ascii"))
    except (ValueError, UnicodeDecodeError) as e:
        return fail_run(f"images.sha256 is malformed: {e!r}")
    (mode,) = common.modes(runtime)
    (run_dir / "controls").mkdir()

    def control(name: str) -> tuple[tuple[str, str] | None, Path]:
        workload = common.controls.CONTROL_WORKLOAD
        out = run_dir / "controls" / f"{mode}-{workload}-{name}.txt"
        try:
            why = run_cell(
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
                meta["build"],
                run,
                directory=f"control-{name}",
                out=out,
            )
        except (OSError, ValueError, UnicodeDecodeError) as e:
            why = "harness error", repr(e)
        return why, out

    if common.run_controls(run_dir, meta, control):
        return 1

    def cell(workload: str, variant: str) -> tuple[str, str] | None:
        # A harness error (an unreadable file, odd board text) fails the
        # cell and the run is still finished, never left "running".
        try:
            return guarded_cell(workload)
        except (OSError, ValueError, UnicodeDecodeError) as e:
            return "harness error", repr(e)

    def guarded_cell(workload: str) -> tuple[str, str] | None:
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
            meta["build"],
            run,
        )

    return common.run_cells(run_dir, meta, cell)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
