"""BVM21: run every cell of one hosted engine on one board.

A hosted engine (wasm3, WAMR, and BVM21a's Lua, Berry and JerryScript) has no
REPL to upload a workload through: each cell is its own image, the engine
linked into Board VM's bench firmware (build.sh's "hosted" mode). Each
engine's sweep.py calls main() with its own list of engines and its usage
text; see interp/wasm/sweep.py for what a run does and checks.

Image directories under <image-dir> are <workload>/ for an engine with one
mode, <variant>-<workload>/ for an engine with several (source and compiled
forms), and control-<name>/ for the flashed controls (controls.py), which
run in the first mode.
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
BENCH = HERE.parent
BOARDS = ("esp32", "pico", "uno_r4")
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
        "sweep_common", HERE / "sweep_common.py"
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


def image_directory(runtime: str, variant: str, workload: str) -> str:
    """Where a cell's image is, under <image-dir>."""
    one = len(common.INTERPRETERS[runtime][1]) == 1
    return workload if one else f"{variant}-{workload}"


def main(
    argv: list[str],
    runtimes: tuple[str, ...],
    usage: str,
    run: Callable = subprocess.run,
    environ: Mapping[str, str] = os.environ,
) -> int:
    if len(argv) != 8 or argv[1] not in runtimes or argv[2] not in BOARDS:
        print(usage, file=sys.stderr)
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
    variants = common.INTERPRETERS[runtime][1]
    modes = dict(zip(variants, common.modes(runtime), strict=True))
    (run_dir / "controls").mkdir()

    def cell_of(
        mode: str, workload: str, directory: str, out: Path | None = None
    ) -> tuple[str, str] | None:
        # A harness error (an unreadable file, odd board text) fails the
        # cell and the run is still finished, never left "running".
        try:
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
                directory=directory,
                out=out,
            )
        except (OSError, ValueError, UnicodeDecodeError) as e:
            return "harness error", repr(e)

    def control(name: str) -> tuple[tuple[str, str] | None, Path]:
        workload = common.controls.CONTROL_WORKLOAD
        mode = modes[variants[0]]
        out = run_dir / "controls" / f"{mode}-{workload}-{name}.txt"
        return cell_of(mode, workload, f"control-{name}", out), out

    if common.run_controls(run_dir, meta, control):
        return 1

    def cell(workload: str, variant: str) -> tuple[str, str] | None:
        directory = image_directory(runtime, variant, workload)
        return cell_of(modes[variant], workload, directory)

    return common.run_cells(run_dir, meta, cell)
