"""Run the whole BVM20 experiment on one ESP32 DevKit V1.

    python3 bench.py <port> <run-dir> [--trials 30] [--edits 10]

For every mode and workload: build the image, flash it, collect <trials>
runs. Then the iteration-latency runs: <edits> timed edits per deployment
mode, each from "edit saved" to "first run's trace received on the host".
Everything the board sends is kept, unfiltered, under <run-dir>/raw.

Environment: BVM_ESP32_TOOLS, BVM_ARDUINO_CLI, BVM_BENCH_HOST (see build.sh).
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
WORKLOADS = ["mix", "toggle", "pulse"]
FLASH_MODES = ["embedded", "native", "handwritten"]


def sh(*args: str, log: Path | None = None) -> None:
    if log is None:
        subprocess.run(list(args), check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        return
    with open(log, "a") as out:
        subprocess.run(list(args), check=True, stdout=out, stderr=out)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("port")
    ap.add_argument("run_dir")
    ap.add_argument("--trials", type=int, default=30)
    ap.add_argument("--edits", type=int, default=10)
    ap.add_argument("--skip-trials", action="store_true")
    a = ap.parse_args()

    run = Path(a.run_dir).resolve()
    raw, build = run / "raw", run / "build"
    raw.mkdir(parents=True, exist_ok=True)
    log = run / "bench.log"
    host = os.environ["BVM_BENCH_HOST"]
    meta = {"started": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "trials": a.trials, "edits": a.edits}

    def build_flash(mode: str, wl: str, out: Path) -> None:
        sh(str(HERE / "build.sh"), mode, wl, str(out), log=log)
        sh(str(HERE / "flash.sh"), str(out), a.port, log=log)

    def collect(mode: str, wl: str, n: int, dest: Path) -> None:
        sh(host, "collect", a.port, mode, wl, str(n), str(dest), log=log)

    if not a.skip_trials:
        # Live: one image serves every workload.
        build_flash("live", "any", build / "live")
        (raw / "footprint-live.txt").write_text((build / "live/footprint.txt").read_text())
        for wl in WORKLOADS:
            print(f"live {wl}", flush=True)
            collect("live", wl, a.trials, raw / f"live-{wl}.txt")
        for mode in FLASH_MODES:
            for wl in WORKLOADS:
                print(f"{mode} {wl}", flush=True)
                out = build / f"{mode}-{wl}"
                build_flash(mode, wl, out)
                (raw / f"footprint-{mode}-{wl}.txt").write_text((out / "footprint.txt").read_text())
                collect(mode, wl, a.trials, raw / f"{mode}-{wl}.txt")

    # Iteration latency. Live: the session is already open; each edit is
    # assemble + upload + run. Flash modes: regenerate + build + flash +
    # boot + run, reusing one build directory per mode as a developer would.
    build_flash("live", "any", build / "live")
    print("live iterate", flush=True)
    sh(host, "live-iterate", a.port, str(a.edits), str(raw / "iterate-live.csv"), log=log)
    for mode in ["embedded", "native"]:
        out = build / f"iterate-{mode}"
        build_flash(mode, "edit99", out)  # untimed warm-up of the build cache
        rows = ["edit,build_s,flash_s,boot_run_s,total_s,trace_ok"]
        for e in range(a.edits):
            print(f"{mode} iterate {e}", flush=True)
            t0 = time.monotonic()
            sh(str(HERE / "build.sh"), mode, f"edit{e}", str(out), log=log)
            t1 = time.monotonic()
            sh(str(HERE / "flash.sh"), str(out), a.port, log=log)
            t2 = time.monotonic()
            dest = raw / f"iterate-{mode}-{e}.txt"
            collect(mode, f"edit{e}", 1, dest)
            t3 = time.monotonic()
            writes = sum(1 for line in dest.read_text().splitlines() if line.startswith("2 2 "))
            ok = writes == 10 + 2 * e
            rows.append(f"{e},{t1-t0:.3f},{t2-t1:.3f},{t3-t2:.3f},{t3-t0:.3f},{ok}")
        (raw / f"iterate-{mode}.csv").write_text("\n".join(rows) + "\n")

    meta["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    (run / "meta.json").write_text(json.dumps(meta, indent=2) + "\n")
    print("done", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
