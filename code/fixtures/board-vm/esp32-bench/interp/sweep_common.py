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
import json
import subprocess
import time
from collections.abc import Callable
from pathlib import Path

BENCH = Path(__file__).resolve().parents[1]
WORKLOADS = ("toggle", "mix", "pulse")
# How each interpreter's variants are named in the chunks and the raw files.
INTERPRETERS = {
    "micropython": ("mpy", ("bytecode", "native", "viper")),
    "espruino": ("espruino", ("source", "ram", "flash")),
    # WebAssembly (interp/wasm): one runtime build per run, so one variant.
    "wasm3": ("wasm3", ("interp",)),
    "wamr_classic": ("wamr", ("classic",)),
    "wamr_fast": ("wamr", ("fast",)),
}


def modes(interpreter: str) -> list[str]:
    prefix, variants = INTERPRETERS[interpreter]
    return [f"{prefix}_{v}" for v in variants]


def boot_fields(path: Path) -> dict[str, str] | None:
    """The "key=value" fields of a collect file's first boot chunk."""
    for line in path.read_bytes().split(b"\n"):
        if line.startswith(b"#BVMBOOT "):
            pairs = (f.split(b"=", 1) for f in line.split() if b"=" in f)
            return {k.decode("latin-1"): v.decode("latin-1") for k, v in pairs}
    return None


def boot_cpu_hz(path: Path) -> int | None:
    value = (boot_fields(path) or {}).get("cpu_hz", "")
    # Board-sent text: a malformed clock fails the cell.
    return int(value) if value.isascii() and value.isdigit() else None


def espruino_boot_problems(boot: dict[str, str], variant: str) -> list[str]:
    """Why a boot chunk does not show the Espruino cell that was asked for.

    The radios must be off, as no other contender has one running; and the
    board must report the workload's code where the variant puts it, so a
    "ram" or "flash" row cannot be some other way of loading the program.
    The host build used in tests (impl=espruino-linux) is never a
    measurement.
    """
    want = {
        "impl": "espruino",
        "ble": "0",
        "wifi": "0",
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
    """Make <run-dir> and its meta.json; None if the directory is not empty."""
    if run_dir.exists() and any(run_dir.iterdir()):
        return None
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
            print(f"{meta['board']} {name}: {kind}: {detail}", flush=True)
            failures.append(f"{name}: {kind}")
    meta["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    meta["status"] = "failed" if failures else "complete"
    meta["failures"] = failures
    write_meta(run_dir, meta)
    return 1 if failures else 0
