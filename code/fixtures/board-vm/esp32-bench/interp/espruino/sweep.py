"""BVM21: run every Espruino cell on the ESP32.

    python3 sweep.py <port> <cpu-hz> <trials> <image-dir> <run-dir>

First switches the board's radios off (`bvm-bench espruino-setup`). Then, for
each workload (toggle, mix, pulse) and variant (source, ram, flash): write
the boot code that loads that variant and serves it (workloads/
boot_template.js), upload it with the workload through Espruino's REPL
(`bvm-bench espruino-put`), then `bvm-bench collect` <trials> trials into
<run-dir>/raw/espruino_<variant>-<workload>.txt, the layout analyze.py reads.

| Variant | The workload's function is                                    |
| ------- | ------------------------------------------------------------- |
| source  | source text in RAM, as code sent to the REPL is               |
| ram     | the same body marked "ram": in RAM, reserved words as tokens  |
| flash   | source read in place from flash, as code saved to flash is    |

Espruino has no compiled mode here: its "jit" functions and its "compiled"
functions produce ARM Thumb code, and the ESP32 is an Xtensa.

The host tool is $BVM_BENCH_HOST; it reaches the board as esp32-espruino.
<cpu-hz> is the clock the board's BVM20 firmware runs at (240000000). A cell
whose boot chunk reports another clock, a radio that is on, or code that is
not where its variant puts it, is a failed cell (../sweep_common.py).

The run records itself in <run-dir>/meta.json, as ../sweep_common.py
describes; <image-dir> is build_espruino.sh's output. compare_interp.py
refuses a run that is not complete or was made from a dirty tree.

Exits non-zero if the radios cannot be switched off or any cell fails.
"""

from __future__ import annotations

import importlib.util
import os
import subprocess
import sys
from collections.abc import Callable, Mapping
from pathlib import Path

HERE = Path(__file__).resolve().parent
BOARD = "esp32"
TARGET = f"{BOARD}-espruino"


def _load_common():
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(
        "sweep_common", HERE.parent / "sweep_common.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


common = _load_common()


def boot_js(workload: str, variant: str) -> str:
    """The boot code (.bootcde) for one cell."""
    read = f'require("Storage").read("{workload}.js")'
    source = read if variant == "flash" else f"E.toFlatString({read})"
    entry = "workload_ram" if variant == "ram" else "workload"
    template = (HERE / "workloads" / "boot_template.js").read_text()
    # The comments stay behind: every byte of boot code is flash written.
    code = "".join(
        line for line in template.splitlines(keepends=True) if not line.startswith("//")
    )
    return (
        code.replace("SOURCE", source)
        .replace("ENTRY", entry)
        .replace("WORKLOAD", workload)
        .replace("VARIANT", variant)
    )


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


def run_cell(
    host, port, cpu_hz, trials, raw, workload, variant, run: Callable = subprocess.run
) -> tuple[str, str] | None:
    """None on success, else (kind of failure, its full text)."""
    boot = raw.parent / "boot.js"
    boot.write_text(boot_js(workload, variant))
    source = HERE / "workloads" / f"{workload}.js"
    put = [host, "espruino-put", TARGET, port]
    put += [f"{workload}.js={source}", f".bootcde={boot}"]
    out = raw / f"espruino_{variant}-{workload}.txt"
    collect = [host, "collect", TARGET, port, f"espruino_{variant}", workload]
    collect += [str(trials), str(out)]
    why = call(run, put, 120, "upload") or call(run, collect, 900, "collect")
    if why:
        return why
    got = common.boot_cpu_hz(out)
    if got != cpu_hz:
        return f"ran at {got} Hz, not {cpu_hz}", ""
    problems = common.espruino_boot_problems(common.boot_fields(out) or {}, variant)
    if problems:
        return "; ".join(problems), ""
    return None


def main(
    argv: list[str],
    run: Callable = subprocess.run,
    environ: Mapping[str, str] = os.environ,
) -> int:
    if len(argv) != 6:
        print(__doc__, file=sys.stderr)
        return 2
    port, cpu_hz, trials = argv[1], int(argv[2]), int(argv[3])
    image, run_dir = Path(argv[4]), Path(argv[5])
    host = environ.get("BVM_BENCH_HOST")
    if not host:
        print("set BVM_BENCH_HOST to the bvm-bench binary", file=sys.stderr)
        return 2
    meta = common.start_run(
        run_dir, "espruino", BOARD, cpu_hz, trials, image, Path(host)
    )
    if meta is None:
        print(
            f"{run_dir.name}: not empty; a run never adds to an old one",
            file=sys.stderr,
        )
        return 2
    why = call(run, [host, "espruino-setup", TARGET, port], 120, "setup")
    if why:
        print(f"{BOARD} {why[0]}: {why[1]}", flush=True)
        meta["status"] = "failed"
        meta["failures"] = [why[0]]
        common.write_meta(run_dir, meta)
        return 1
    raw = run_dir / "raw"

    def cell(workload: str, variant: str) -> tuple[str, str] | None:
        return run_cell(host, port, cpu_hz, trials, raw, workload, variant, run)

    return common.run_cells(run_dir, meta, cell)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
