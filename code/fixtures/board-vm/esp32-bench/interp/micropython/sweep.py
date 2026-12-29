"""BVM21: run every MicroPython cell on one board.

    python3 sweep.py <board> <port> <cpu-hz> <trials> <image-dir> <run-dir>

For each workload (toggle, mix, pulse) and emitter (bytecode, native,
viper): write a main.py that sets the board's BVM20 clock and serves that
variant, upload it with the workload through the raw REPL (`bvm-bench
mpy-put`), then `bvm-bench collect` <trials> trials into
<run-dir>/raw/mpy_<variant>-<workload>.txt, the layout analyze.py reads.

The host tool is $BVM_BENCH_HOST. <board> is esp32, pico or uno_r4; the
host reaches it as <board>-mpy. <cpu-hz> is the clock the board's BVM20
firmware runs at (240000000, 125000000, 48000000), and the boot chunk of
every cell is checked to report exactly that clock: a cell measured at
another clock is a failed cell, not a slower one.

The run records itself in <run-dir>/meta.json, as a BVM20 run does: the
commit, the files of the bench and the Rust crates that differed from it,
the SHA-256 of the image flashed (<image-dir>/firmware.sha256, from
build_mpy.sh) and of the host tool, and the status: "running" until the
end, then "complete" only if every cell succeeded. compare_interp.py
refuses a run that is not complete or was made from a dirty tree. The
record names no port and holds no tool output: a port's path can carry
the adapter's serial number. Why a cell failed, in full, goes to standard
output only. <run-dir> must be new or empty, as for bench.py, so a run's
raw files are all from that run.

Exits non-zero if any cell fails; the other cells still run.
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parents[1]
WORKLOADS = ("toggle", "mix", "pulse")
VARIANTS = ("bytecode", "native", "viper")


def main_py(workload: str, variant: str, cpu_hz: int) -> str:
    template = (HERE / "workloads" / "main_template.py").read_text()
    return (
        template.replace("WORKLOAD", workload)
        .replace("VARIANT", variant)
        .replace("FREQ", str(cpu_hz))
    )


def boot_cpu_hz(path: Path) -> int | None:
    for line in path.read_bytes().split(b"\n"):
        if line.startswith(b"#BVMBOOT "):
            for field in line.split():
                if field.startswith(b"cpu_hz="):
                    # Board-sent text: a malformed clock fails the cell.
                    value = field[7:]
                    return int(value) if value.isdigit() else None
    return None


def boot_feature_problem(path: Path) -> str | None:
    """A cell's image must add no firmware features: the interpreters have
    none, so a boot line naming some is another image than the one meant."""
    for line in path.read_bytes().split(b"\n"):
        if line.startswith(b"#BVMBOOT "):
            for field in line.split():
                if (
                    field.startswith(b"extra_features=")
                    and field != b"extra_features=none"
                ):
                    return "boot line names extra_features, so not comparable"
    return None


def run_cell(
    host, board, port, cpu_hz, trials, raw, workload, variant
) -> tuple[str, str] | None:
    """None on success, else (kind of failure, its full text)."""
    main = raw.parent / "main.py"
    main.write_text(main_py(workload, variant, cpu_hz))
    source = HERE / "workloads" / f"{workload}.py"
    put = [
        host,
        "mpy-put",
        f"{board}-mpy",
        port,
        f"{workload}.py={source}",
        f"main.py={main}",
    ]
    try:
        r = subprocess.run(
            put, capture_output=True, text=True, timeout=120, check=False
        )
        if r.returncode:
            return "upload failed", r.stderr.strip()[-300:]
        out = raw / f"mpy_{variant}-{workload}.txt"
        collect = [
            host,
            "collect",
            f"{board}-mpy",
            port,
            f"mpy_{variant}",
            workload,
            str(trials),
            str(out),
        ]
        r = subprocess.run(
            collect, capture_output=True, text=True, timeout=600, check=False
        )
        if r.returncode:
            return "collect failed", r.stderr.strip()[-300:]
    except subprocess.TimeoutExpired as e:
        return "timed out", e.cmd[1]
    got = boot_cpu_hz(out)
    if got != cpu_hz:
        return f"ran at {got} Hz, not {cpu_hz}", ""
    problem = boot_feature_problem(out)
    if problem:
        return problem, ""
    return None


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


def main(argv: list[str]) -> int:
    if len(argv) != 7:
        print(__doc__, file=sys.stderr)
        return 2
    board, port, cpu_hz, trials = argv[1], argv[2], int(argv[3]), int(argv[4])
    image, run_dir = Path(argv[5]), Path(argv[6])
    host = os.environ.get("BVM_BENCH_HOST")
    if not host:
        print("set BVM_BENCH_HOST to the bvm-bench binary", file=sys.stderr)
        return 2
    if run_dir.exists() and any(run_dir.iterdir()):
        print(
            f"{run_dir.name}: not empty; a run never adds to an old one",
            file=sys.stderr,
        )
        return 2
    raw = run_dir / "raw"
    raw.mkdir(parents=True, exist_ok=True)
    # The same scope bench.py records: this bench and the Rust crates.
    dirty = git(
        "status", "--porcelain", "--", ".", "../../../packages/rust"
    ).splitlines()
    meta = {
        "board": board,
        "cpu_hz": cpu_hz,
        "trials": trials,
        "commit": git("rev-parse", "HEAD"),
        "dirty_files_at_start": len(dirty),
        "dirty_at_start": dirty,
        "firmware_sha256": (image / "firmware.sha256").read_text().split()[0],
        "host_sha256": sha256(Path(host)),
        "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "status": "running",
    }
    meta_path = run_dir / "meta.json"
    meta_path.write_text(json.dumps(meta, indent=1) + "\n")
    failures = []
    for workload in WORKLOADS:
        for variant in VARIANTS:
            why = run_cell(host, board, port, cpu_hz, trials, raw, workload, variant)
            if why is None:
                print(f"{board} mpy_{variant} {workload}: ok", flush=True)
                continue
            kind, detail = why
            print(f"{board} mpy_{variant} {workload}: {kind}: {detail}", flush=True)
            failures.append(f"mpy_{variant} {workload}: {kind}")
    meta["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    meta["status"] = "failed" if failures else "complete"
    meta["failures"] = failures
    meta_path.write_text(json.dumps(meta, indent=1) + "\n")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
