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

The engine is the one <image-dir>/footprint.txt names: "espruino" (stock
flags) or "espruino_o2" (the interpreter at -O2), whose cells are named
espruino_o2_<variant>. A cell also fails if the board does not report that
build's opt=, flash_hz= and flash_mode=: the two images look alike otherwise.

The run records itself in <run-dir>/meta.json, as ../sweep_common.py
describes; <image-dir> is build_espruino.sh's output. Its "uploads" holds, by
raw file, how many attempts each upload took and how many of them the board
restarting ended (espruino-put says so). compare_interp.py
refuses a run that is not complete or was made from a dirty tree.

Before the cells, the controls of ../controls.py are uploaded and collected
and each must be refused; if one is not, no cell is measured.

Exits non-zero if the radios cannot be switched off, a control is not
refused, or any cell fails.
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


def boot_js(workload: str, variant: str, engine: str = "espruino") -> str:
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
        .replace("VARIANT", variant if engine == "espruino" else f"o2_{variant}")
    )


def call(
    run: Callable,
    command: list[str],
    timeout: int,
    what: str,
    said: list[str] | None = None,
) -> tuple[str, str] | None:
    """None if the command succeeded, else (kind of failure, its text). Its
    error output, when it succeeded, is appended to `said`."""
    try:
        r = run(command, capture_output=True, text=True, timeout=timeout, check=False)
    except subprocess.TimeoutExpired:
        return f"{what} timed out", ""
    if r.returncode:
        return f"{what} failed", r.stderr.strip()[-300:]
    if said is not None:
        said.append(r.stderr)
    return None


def run_cell(
    host,
    port,
    cpu_hz,
    trials,
    raw,
    workload,
    variant,
    build,
    run: Callable = subprocess.run,
    source: Path | None = None,
    out: Path | None = None,
    uploads: dict | None = None,
) -> tuple[str, str] | None:
    """None on success, else (kind of failure, its full text). A control
    passes its own `source` (uploaded as the workload) and `out`."""
    engine = build["engine"]
    mode = f"{common.INTERPRETERS[engine][0]}_{variant}"
    boot = raw.parent / "boot.js"
    boot.write_text(boot_js(workload, variant, engine))
    source = source or HERE / "workloads" / f"{workload}.js"
    put = [host, "espruino-put", TARGET, port]
    put += [f"{workload}.js={source}", f".bootcde={boot}"]
    out = out or raw / f"{mode}-{workload}.txt"
    collect = [host, "collect", TARGET, port, mode, workload]
    collect += [str(trials), str(out)]
    said: list[str] = []
    why = call(run, put, 120, "upload", said)
    if not why:
        cost = common.upload_record(said[0])
        if cost is None:
            return "upload did not say what it took", ""
        if uploads is not None:
            uploads[out.stem] = cost
    why = why or call(run, collect, 900, "collect")
    if why:
        return why
    got = common.boot_cpu_hz(out)
    if got != cpu_hz:
        return f"ran at {got} Hz, not {cpu_hz}", ""
    problem = common.boot_flash_problem(out, build) or common.boot_gates_problem(
        out, engine, BOARD
    )
    if problem:
        return problem, ""
    problems = common.espruino_boot_problems(
        common.boot_fields(out) or {}, variant, common.ESPRUINO_OPT[engine]
    )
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
    try:
        engine = common.read_build(image)["engine"]
        if engine not in common.ESPRUINO_OPT:
            raise ValueError(f"footprint.txt names engine {engine}, not Espruino")
        meta = common.start_run(
            run_dir, engine, BOARD, cpu_hz, trials, image, Path(host)
        )
    except (OSError, ValueError) as e:
        print(f"{image.name}: {e}", file=sys.stderr)
        return 2
    if meta is None:
        print(
            f"{run_dir.name}: not empty; a run never adds to an old one",
            file=sys.stderr,
        )
        return 2
    why = call(run, [host, "espruino-setup", TARGET, port], 120, "setup")
    if why:
        print(f"{BOARD} {why[0]}: {common.printable(why[1])}", flush=True)
        meta["status"] = "failed"
        meta["failures"] = [why[0]]
        common.write_meta(run_dir, meta)
        return 1
    raw = run_dir / "raw"
    meta["uploads"] = {}  # written with the rest of the record
    (run_dir / "controls").mkdir()
    prefix, variants = common.INTERPRETERS[engine]

    def control(name: str) -> tuple[tuple[str, str] | None, Path]:
        workload = common.controls.CONTROL_WORKLOAD
        source = run_dir / "controls" / f"{name}.js"
        original = (HERE / "workloads" / f"{workload}.js").read_text()
        source.write_text(common.controls.source_control("espruino", name, original))
        out = run_dir / "controls" / f"{prefix}_{variants[0]}-{workload}-{name}.txt"
        why = run_cell(
            host,
            port,
            cpu_hz,
            trials,
            raw,
            workload,
            variants[0],
            meta["build"],
            run,
            source=source,
            out=out,
            uploads=meta["uploads"],
        )
        return why, out

    if common.run_controls(run_dir, meta, control):
        return 1

    def cell(workload: str, variant: str) -> tuple[str, str] | None:
        return run_cell(
            host,
            port,
            cpu_hz,
            trials,
            raw,
            workload,
            variant,
            meta["build"],
            run,
            uploads=meta["uploads"],
        )

    return common.run_cells(run_dir, meta, cell)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
