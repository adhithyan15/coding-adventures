"""BVM21: what every interpreter sweep shares, and what a cell must show.

`micropython/sweep.py` and `espruino/sweep.py` run a board's cells and record
the run in <run-dir>/meta.json, as a BVM20 run does: the interpreter, the
commit, the files of the bench and the Rust crates that differed from it, the
SHA-256 of the image flashed (<image-dir>/firmware.sha256) and of the host
tool, and the status: "running" until the end, then "complete" only if every
cell succeeded. compare_interp.py refuses a run that is not complete or was
made from a dirty tree. The record names no port and holds no tool output: a
port's path can carry the adapter's serial number. Why a cell failed, in
full, goes to standard output only. <run-dir> must be new or empty, as for
bench.py, so a run's raw files are all from that run.

The rules a cell's boot chunk must meet live here too, because the sweep and
the comparison both apply them.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import subprocess
import time
from collections.abc import Callable
from pathlib import Path

BENCH = Path(__file__).resolve().parents[1]
WORKLOADS = ("toggle", "mix", "pulse")

# board_text.py lives beside analyze.py, one directory up; loaded by path, so
# nothing changes the import path for the sweeps.
_spec = importlib.util.spec_from_file_location("board_text", BENCH / "board_text.py")
_board_text = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_board_text)
printable = _board_text.printable


def line_fields(line: bytes) -> dict[str, str]:
    """A boot line's key=value words, escaped for printing."""
    pairs = (f.split(b"=", 1) for f in line.split() if b"=" in f)
    return {
        printable(k.decode("latin-1")): printable(v.decode("latin-1"))
        for k, v in pairs
    }
# How each interpreter's variants are named in the chunks and the raw files.
INTERPRETERS = {
    "micropython": ("mpy", ("bytecode", "native", "viper")),
    "espruino": ("espruino", ("source", "ram", "flash")),
    # The same tree and library with the interpreter itself compiled -O2
    # (build_espruino.sh, BVM_ESPRUINO_OPT=O2): its own engine, so a stock
    # figure is never replaced by an optimised one, only set beside it.
    "espruino_o2": ("espruino_o2", ("source", "ram", "flash")),
    # WebAssembly (interp/wasm): one runtime build per run, so one variant.
    "wasm3": ("wasm3", ("interp",)),
    "wamr_classic": ("wamr", ("classic",)),
    "wamr_fast": ("wamr", ("fast",)),
}


# The Espruino engines, and what each image's boot chunk says of itself (opt=).
ESPRUINO_OPT = {"espruino": "Og", "espruino_o2": "O2"}

# What a build's footprint.txt must say before a run of it starts.
BUILD_KEYS = ("engine", "opt_flags", "idf_version", "flash_hz", "flash_mode")
# Kept too when an image has them (Pico images); analyze.py requires them
# there.
OPTIONAL_BUILD_KEYS = ("flash_boot2", "flash_boot2_sha256")


def read_build(image: Path) -> dict[str, str]:
    """An image directory's footprint.txt, as far as BUILD_KEYS; ValueError
    if a line is missing, so an image that does not say how it was built is
    never measured."""
    build = {}
    for line in (image / "footprint.txt").read_text().splitlines():
        key, eq, value = line.partition("=")
        if eq and key in BUILD_KEYS + OPTIONAL_BUILD_KEYS:
            build[key] = value
    missing = [k for k in BUILD_KEYS if not build.get(k)]
    if missing:
        raise ValueError(f"footprint.txt lacks {', '.join(missing)}")
    return build


def boot_flash_problem(path: Path, build: dict[str, str]) -> str | None:
    """Why a cell's boot chunks do not show the flash clock the image was
    built with. Every boot line must carry both fields; a board that says
    nothing is not measured, and one that disagrees ran another image."""
    lines = [
        line
        for line in path.read_bytes().split(b"\n")
        if line.startswith(b"#BVMBOOT ")
    ]
    if not lines:
        return "no boot chunk, so no flash clock"
    for line in lines:
        boot = line_fields(line)
        for key in ("flash_hz", "flash_mode"):
            if key not in boot:
                return f"boot chunk has no {key}"
            if boot[key] != build[key]:
                return f"boot chunk says {key}={boot[key]}, built for {build[key]}"
    return None


def modes(interpreter: str) -> list[str]:
    prefix, variants = INTERPRETERS[interpreter]
    return [f"{prefix}_{v}" for v in variants]


def boot_fields(path: Path) -> dict[str, str] | None:
    """The "key=value" fields of a collect file's first boot chunk."""
    for line in path.read_bytes().split(b"\n"):
        if line.startswith(b"#BVMBOOT "):
            return line_fields(line)
    return None


def boot_cpu_hz(path: Path) -> int | None:
    value = (boot_fields(path) or {}).get("cpu_hz", "")
    # Board-sent text: a malformed clock fails the cell.
    return int(value) if value.isascii() and value.isdigit() else None


def espruino_boot_problems(
    boot: dict[str, str], variant: str, opt: str = "Og"
) -> list[str]:
    """Why a boot chunk does not show the Espruino cell that was asked for.

    The radios must be off, as no other contender has one running; the image
    must be the engine asked for (opt=: stock and -O2 boards look alike); and the
    board must report the workload's code where the variant puts it, so a
    "ram" or "flash" row cannot be some other way of loading the program.
    The host build used in tests (impl=espruino-linux) is never a
    measurement.
    """
    want = {
        "impl": "espruino",
        "ble": "0",
        "wifi": "0",
        "opt": opt,
        "code": "flash" if variant == "flash" else "ram",
        "tokens": "1" if variant == "ram" else "0",
    }
    return [
        f"boot chunk says {key}={boot.get(key, '?')}, not {value}"
        for key, value in want.items()
        if boot.get(key) != value
    ]


def git(*args: str) -> str:
    r = subprocess.run(
        ["git", "-C", str(BENCH), *args],
        capture_output=True,
        text=True,
        check=True,
    )
    return r.stdout.strip()


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def start_run(
    run_dir: Path,
    interpreter: str,
    board: str,
    cpu_hz: int,
    trials: int,
    image: Path,
    host: Path,
) -> dict | None:
    """Make <run-dir> and its meta.json; None if the directory is not empty.

    Raises ValueError, making nothing, if <image-dir>/footprint.txt does not
    say how the image was built (read_build).
    """
    if run_dir.exists() and any(run_dir.iterdir()):
        return None
    build = read_build(image)
    (run_dir / "raw").mkdir(parents=True, exist_ok=True)
    # The same scope bench.py records: this bench and the Rust crates.
    dirty = git(
        "status", "--porcelain", "--", ".", "../../../packages/rust"
    ).splitlines()
    meta = {
        "interpreter": interpreter,
        "board": board,
        "cpu_hz": cpu_hz,
        "trials": trials,
        "commit": git("rev-parse", "HEAD"),
        "dirty_files_at_start": len(dirty),
        "dirty_at_start": dirty,
        "firmware_sha256": (image / "firmware.sha256").read_text().split()[0],
        "build": build,
        "host_sha256": sha256(host),
        "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "status": "running",
    }
    write_meta(run_dir, meta)
    return meta


def write_meta(run_dir: Path, meta: dict) -> None:
    (run_dir / "meta.json").write_text(json.dumps(meta, indent=1) + "\n")


def run_cells(
    run_dir: Path,
    meta: dict,
    cell: Callable[[str, str], tuple[str, str] | None],
) -> int:
    """Run every cell of meta's interpreter and finish the record.

    cell(workload, variant) returns None on success, else (kind of failure,
    its full text); only the kind is recorded. Returns the exit code.
    """
    prefix, variants = INTERPRETERS[meta["interpreter"]]
    failures = []
    for workload in WORKLOADS:
        for variant in variants:
            why = cell(workload, variant)
            name = f"{prefix}_{variant} {workload}"
            if why is None:
                print(f"{meta['board']} {name}: ok", flush=True)
                continue
            kind, detail = why
            print(f"{meta['board']} {name}: {kind}: {printable(detail)}", flush=True)
            failures.append(f"{name}: {kind}")
    meta["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    meta["status"] = "failed" if failures else "complete"
    meta["failures"] = failures
    write_meta(run_dir, meta)
    return 1 if failures else 0
