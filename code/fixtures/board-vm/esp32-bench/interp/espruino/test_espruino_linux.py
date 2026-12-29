"""End-to-end test of the BVM21 Espruino harness, under the real interpreter.

    python3 test_espruino_linux.py <espruino-binary>

<espruino-binary> is `build_espruino.sh linux`'s output: Espruino 2v29 for
the host, with the same bvmbench library and bench core as the ESP32 image.

For all nine cells, the host tool's own code (an ignored cargo test drives
`espruino::put_files` and `bench::collect` against the running binary, where
a reset is the process restarting) uploads the boot code sweep.py generates
and the workload, then collects two trials. Each log is checked the way a
board's is: analyze.py against the oracle, and the boot chunk against the
variant.

What this cannot check is the ESP32 port (pins, cycle counter, UART) and
memory-mapped flash; only a board does. Nothing here is a measurement.

What each cell's upload and collection cost (attempts, and the process
crashing or exiting and being started again) is printed cell by cell and added
up at the end. A cell with no such record fails the test.

The flashed controls of ../controls.py are run the same way, each in place of
mix, and must be refused under the real interpreter and binding.

Not collected by `unittest` discovery on purpose: it needs a built binary.
"""

from __future__ import annotations

import importlib.util
import os
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parents[1]
TRIALS = 2


def _load(name: str, path: Path):
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    binary = Path(argv[1]).resolve(strict=True)
    sys.path.insert(0, str(BENCH))  # analyze.py imports its sibling oracle
    analyze = _load("analyze", BENCH / "analyze.py")
    sweep = _load("espruino_sweep", HERE / "sweep.py")
    common = sweep.common
    costs: list[dict[str, int]] = []
    unrecorded: list[str] = []

    def note(root: Path, only: str | None) -> None:
        """Add up uploads.txt, which the cargo test writes per cell."""
        path = root / "uploads.txt"
        lines = path.read_text().splitlines() if path.exists() else []
        for line in lines:
            _cell, *words = line.split()
            pairs = (w.split("=", 1) for w in words)
            costs.append({k: int(v) for k, v in pairs})
            print(f"upload record {root.name} {line}")
        cells = len(common.INTERPRETERS["espruino"][1])
        cells *= 1 if only else len(common.WORKLOADS)
        if len(lines) != cells:
            unrecorded.append(f"{root.name}: {len(lines)} upload records, not {cells}")

    def summary() -> None:
        def total(key: str) -> int:
            return sum(c[key] for c in costs)

        print(
            f"summary: {len(costs)} cells, {total('crashes')} crashes, "
            f"{total('resets')} process restarts, "
            f"{total('attempts') - len(costs)} extra attempts, "
            f"{total('uploads') - len(costs)} re-uploads"
        )

    def collect(root: Path, workloads: Path, only: str | None = None) -> bool:
        """Upload and collect the cells into `root`, of one workload if `only`."""
        for wl in common.WORKLOADS:
            for variant in common.INTERPRETERS["espruino"][1]:
                (root / f"{variant}-{wl}.boot.js").write_text(
                    sweep.boot_js(wl, variant)
                )
        env = dict(
            os.environ,
            BVM_ESPRUINO_LINUX=str(binary),
            BVM_ESPRUINO_CASES=str(root),
            BVM_ESPRUINO_WORKLOADS=str(workloads),
        )
        env.pop("BVM_ESPRUINO_ONLY", None)
        if only:
            env["BVM_ESPRUINO_ONLY"] = only
        command = ["cargo", "test", "--offline", "--locked", "--manifest-path"]
        command += [str(BENCH / "host" / "Cargo.toml"), "real_espruino"]
        command += ["--", "--ignored", "--nocapture"]
        passed = not subprocess.run(command, env=env, check=False).returncode
        note(root, only)
        return passed

    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        if not collect(root, HERE / "workloads"):
            summary()
            return 1
        problems = []
        for name in common.controls.REQUIRED["espruino"]:
            case = root / f"control-{name}"
            workloads = case / "workloads"
            workloads.mkdir(parents=True)
            for wl in common.WORKLOADS:
                source = (HERE / "workloads" / f"{wl}.js").read_text()
                if wl == common.controls.CONTROL_WORKLOAD:
                    source = common.controls.source_control("espruino", name, source)
                (workloads / f"{wl}.js").write_text(source)
            if not collect(case, workloads, common.controls.CONTROL_WORKLOAD):
                summary()
                return 1
            # The sweep runs a control as the first variant, which calls
            # workload(); "flash" calls it too. The "ram" variant calls
            # workload_ram(), which a control does not edit.
            for mode in ("espruino_source", "espruino_flash"):
                log = case / f"{mode}-{common.controls.CONTROL_WORKLOAD}.txt"
                _, _, trials, _ = analyze.parse_collect(log)
                why = common.controls.judge(name, trials, TRIALS)
                problems += [f"{mode}: {p}" for p in why]
                print(f"{mode} control {name}: {'NOT ' if why else ''}refused")
        for wl in common.WORKLOADS:
            for mode in common.modes("espruino"):
                log = root / f"{mode}-{wl}.txt"
                cell = analyze.analyse_cell(log, mode, wl)
                if (cell["match"], cell["requested"]) != (TRIALS, TRIALS):
                    problems.append(f"{mode} {wl}: {cell['match']} trials matched")
                variant = mode.removeprefix("espruino_")
                # The host build is neither board engine, so it names no
                # opt=; stand in for that and impl= before the board checks.
                if "opt" in cell["boot"]:
                    problems.append(f"{mode} {wl}: the host build names an opt=")
                boot = dict(cell["boot"], impl="espruino", opt="Og")
                problems += [
                    f"{mode} {wl}: {p}"
                    for p in common.espruino_boot_problems(boot, variant)
                ]
                if cell["boot"]["impl"] != "espruino-linux":
                    problems.append(f"{mode} {wl}: not the host build")
                print(
                    f"{mode} {wl}: {cell['match']}/{cell['requested']} {boot['code']}"
                )
        summary()
        problems += unrecorded
        for p in problems:
            print("FAIL", p)
        return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
