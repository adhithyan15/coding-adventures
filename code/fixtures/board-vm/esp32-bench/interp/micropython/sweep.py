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

<image-dir> is build_mpy.sh's output. Its footprint.txt says how the image
was built; every cell's boot chunk must read back that flash clock and read
mode (flash_hz=, flash_mode=).

The run records itself in <run-dir>/meta.json (see ../sweep_common.py, which
every interpreter's sweep shares). compare_interp.py refuses a run that is not
complete or was made from a dirty tree.

Exits non-zero if any cell fails; the other cells still run.
"""

from __future__ import annotations

import importlib.util
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent


def _load_common():
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(
        "sweep_common", HERE.parent / "sweep_common.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


common = _load_common()


def main_py(workload: str, variant: str, cpu_hz: int) -> str:
    template = (HERE / "workloads" / "main_template.py").read_text()
    return (
        template.replace("WORKLOAD", workload)
        .replace("VARIANT", variant)
        .replace("FREQ", str(cpu_hz))
    )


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
    host, board, port, cpu_hz, trials, raw, workload, variant, build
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
    got = common.boot_cpu_hz(out)
    if got != cpu_hz:
        return f"ran at {got} Hz, not {cpu_hz}", ""
    problem = boot_feature_problem(out) or common.boot_flash_problem(out, build)
    if problem:
        return problem, ""
    return None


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
    try:
        meta = common.start_run(
            run_dir, "micropython", board, cpu_hz, trials, image, Path(host)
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
    raw = run_dir / "raw"

    def cell(workload: str, variant: str) -> tuple[str, str] | None:
        return run_cell(
            host, board, port, cpu_hz, trials, raw, workload, variant, meta["build"]
        )

    return common.run_cells(run_dir, meta, cell)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
