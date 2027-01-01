"""Run the whole BVM20 experiment on one board.

    python3 bench.py <board> <port> <run-dir> [--trials 30] [--edits 10]

<board> is esp32, uno_r4 or pico; <port> a device path or usb:<vid>:<pid>
(the Pico's port changes name across resets: use usb:2e8a:000a).

For every mode and workload: build the image, flash it, collect <trials>
runs. Then the iteration-latency runs: <edits> timed edits per deployment
mode, each from "edit saved" to "first run's trace received on the host".
Everything the board sends is kept, unfiltered, under <run-dir>/raw.

A collection that fails (a board that resets, a port that vanishes, a
corrupted frame) is retried up to twice from a fresh reset, and so is a
flash whose flasher loses the link. Every failure is
logged and counted in meta.json: retries are reported, never hidden.

Environment: see build.sh (BVM_ESP32_TOOLS, BVM_UNO_R4_ARDUINO,
BVM_ARDUINO_CLI, BVM_BENCH_HOST).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path

import analyze
import check_sensor

HERE = Path(__file__).resolve().parent
WORKLOADS = ["mix", "toggle", "pulse"]
FLASH_MODES = ["embedded", "native", "handwritten"]


def sh(*args: str, log: Path | None = None) -> None:
    if log is None:
        subprocess.run(
            list(args), check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
        )
        return
    with open(log, "a") as out:
        subprocess.run(list(args), check=True, stdout=out, stderr=out)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("board", choices=["esp32", "uno_r4", "pico"])
    ap.add_argument("port")
    ap.add_argument("run_dir")
    ap.add_argument("--trials", type=int, default=30)
    ap.add_argument("--edits", type=int, default=10)
    ap.add_argument("--skip-trials", action="store_true")
    ap.add_argument("--sensor", action="store_true", help="run only the BMP388 sensor_loop")
    ap.add_argument("--sensor-build-only", action="store_true", help="build sensor images without opening the board")
    ap.add_argument("--sensor-wasm3", action="store_true", help="also build and run the wasm3 sensor arm")
    ap.add_argument("--sensor-mpy-image", type=Path, help="also flash a prepared BMP388 MicroPython image")
    a = ap.parse_args()
    if a.sensor and a.skip_trials:
        ap.error("--sensor requires trials")
    if (a.sensor_wasm3 or a.sensor_mpy_image or a.sensor_build_only) and not a.sensor:
        ap.error("sensor runtime options require --sensor")
    if a.sensor_wasm3 and any(not os.environ.get(key) for key in ("BVM_WASM3_DIR", "BVM_WASI_SDK")):
        ap.error("--sensor-wasm3 requires BVM_WASM3_DIR and BVM_WASI_SDK")
    if a.sensor_mpy_image:
        if a.board == "uno_r4":
            ap.error("the MicroPython BMP388 adapter supports ESP32 and Pico")
        a.sensor_mpy_image = a.sensor_mpy_image.resolve()
        filename = "firmware.uf2" if a.board == "pico" else "firmware.bin"
        try:
            facts = analyze.fields((a.sensor_mpy_image / "footprint.txt").read_text())
            with (a.sensor_mpy_image / filename).open("rb") as image:
                digest = hashlib.file_digest(image, "sha256").hexdigest()
            wanted = (a.sensor_mpy_image / "firmware.sha256").read_text().split()[0]
        except (OSError, IndexError):
            ap.error("MicroPython image is missing a footprint, firmware, or checksum")
        if facts.get("board") != a.board or facts.get("sensor") != "bmp388" or digest != wanted:
            ap.error("MicroPython image does not match the board, BMP388 adapter or checksum")

    run = Path(a.run_dir).resolve()
    # A run directory is evidence: never add to or overwrite an old one.
    if run.exists():
        raise SystemExit(f"{run} already exists; give each run a new directory")
    raw, builds = run / "raw", run / "build"
    raw.mkdir(parents=True)
    log = run / "bench.log"
    host = os.environ["BVM_BENCH_HOST"]

    # The source every image in this run is built from, read now: reading it
    # at the end would name whatever HEAD had become by then. A dirty tree is
    # recorded, not refused, so a deliberate local experiment stays possible
    # and visibly labelled.
    def git(*args: str) -> str:
        return subprocess.run(
            ["git", "-C", str(HERE), *args], capture_output=True, text=True, check=True
        ).stdout.strip()

    dirty = git("status", "--porcelain", "--", ".", "../../../packages/rust")
    meta = {
        "board": a.board,
        "commit": git("rev-parse", "HEAD"),
        "dirty_files_at_start": len(dirty.splitlines()),
        "dirty_at_start": dirty.splitlines(),
        "started": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        "trials": a.trials,
        "edits": a.edits,
        "status": "running",
        "retries": [],
    }

    # meta.json is written now and rewritten at the end, so a run that stops
    # part-way still says what it was, and says that it did not finish. The
    # analysis refuses to call a run complete unless status is "complete".
    def save_meta() -> None:
        (run / "meta.json").write_text(json.dumps(meta, indent=2) + "\n")

    save_meta()
    try:
        steps(a, run, raw, builds, log, host, meta)
    except BaseException as err:
        meta["status"] = "failed"
        meta["failure"] = f"{type(err).__name__}: {err}"
        meta["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
        save_meta()
        raise
    meta["status"] = "built" if a.sensor_build_only else "complete"
    meta["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    save_meta()
    print("done", flush=True)
    return 0


def steps(
    a, run: Path, raw: Path, builds: Path, log: Path, host: str, meta: dict
) -> None:
    """Every build, flash and collection of one run, in order."""

    def build(mode: str, wl: str, out: Path) -> None:
        sh(str(HERE / "build.sh"), a.board, mode, wl, str(out), log=log)

    def flash(out: Path) -> int:
        """Flash one image; return how many attempts it took.

        A flasher can lose the link while it is still talking to the boot
        ROM (esptool's "No more data to read from the serial port" during
        Connecting, seen once on the ESP32 bench). That says nothing
        about the image or the VM, so it is retried like a collection, up to
        twice, and every retry is recorded in meta.json. The iteration
        latency rows also record the attempt count, and their flash time
        includes the failed attempts: that is what the developer waited.
        """
        for attempt in range(3):
            try:
                sh(str(HERE / "flash.sh"), a.board, str(out), a.port, log=log)
                return attempt + 1
            except subprocess.CalledProcessError as err:
                meta["retries"].append(
                    {
                        "what": f"flash {out.name}",
                        "attempt": attempt,
                        "exit": err.returncode,
                    }
                )
                print(
                    f"  flash {out.name}: attempt {attempt} failed (exit {err.returncode})",
                    flush=True,
                )
        raise SystemExit(f"flash {out.name}: failed three times; see {log}")

    def build_flash(mode: str, wl: str, out: Path) -> None:
        build(mode, wl, out)
        flash(out)

    def retrying(what: str, *args: str) -> None:
        for attempt in range(3):
            try:
                sh(host, *args, log=log)
                return
            except subprocess.CalledProcessError as err:
                meta["retries"].append(
                    {"what": what, "attempt": attempt, "exit": err.returncode}
                )
                print(
                    f"  {what}: attempt {attempt} failed (exit {err.returncode})",
                    flush=True,
                )
        raise SystemExit(f"{what}: failed three times; see {log}")

    def collect(mode: str, wl: str, n: int, dest: Path, board: str | None = None,
                port: str | None = None) -> None:
        retrying(
            f"collect {mode} {wl}",
            "collect",
            board or a.board,
            port or a.port,
            mode,
            wl,
            str(n),
            str(dest),
        )

    if a.sensor:
        meta["sensor"] = {}

        def sensor_trial(mode: str, image: Path, board: str | None = None,
                         port: str | None = None) -> None:
            print(f"{mode} sensor_loop", flush=True)
            (raw / f"footprint-{mode}-sensor_loop.txt").write_text(
                (image / "footprint.txt").read_text()
            )
            trace = raw / f"{mode}-sensor_loop.txt"
            collect(mode, "sensor_loop", a.trials, trace, board, port)
            meta["sensor"][mode] = check_sensor.check(trace)

        wasm = builds / "wasm3-sensor_loop"
        if a.sensor_wasm3:
            sh("/bin/bash", str(HERE / "interp/sensor/build_wasm3.sh"), a.board,
               str(wasm), log=log)
        if a.sensor_build_only:
            for mode in ("embedded", "handwritten"):
                build(mode, "sensor_loop", builds / f"{mode}-sensor_loop")
            return
        for mode in ("embedded", "handwritten"):
            target = builds / f"{mode}-sensor_loop"
            build_flash(mode, "sensor_loop", target)
            sensor_trial(mode, target)
        if a.sensor_wasm3:
            flash(wasm / "image")
            sensor_trial("wasm3_interp", wasm / "image")
        if a.sensor_mpy_image:
            mpy = a.sensor_mpy_image
            sh("/bin/bash", str(HERE / "interp/micropython/flash_mpy.sh"), a.board,
               str(mpy), a.port, log=log)
            board = f"{a.board}-mpy"
            port = "usb:2e8a:0005" if a.board == "pico" else a.port
            sources = HERE / "interp/sensor"
            retrying("MicroPython sensor upload", "mpy-put", board, port,
                     f"sensor_loop.py={sources / 'sensor_loop.py'}", f"main.py={sources / 'main.py'}")
            sensor_trial("mpy_bytecode", mpy, board, port)
        return

    if not a.skip_trials:
        # Live: one image serves every workload.
        build_flash("live", "any", builds / "live")
        (raw / "footprint-live.txt").write_text(
            (builds / "live/footprint.txt").read_text()
        )
        for wl in WORKLOADS:
            print(f"live {wl}", flush=True)
            collect("live", wl, a.trials, raw / f"live-{wl}.txt")
        for mode in FLASH_MODES:
            for wl in WORKLOADS:
                print(f"{mode} {wl}", flush=True)
                out = builds / f"{mode}-{wl}"
                build_flash(mode, wl, out)
                (raw / f"footprint-{mode}-{wl}.txt").write_text(
                    (out / "footprint.txt").read_text()
                )
                collect(mode, wl, a.trials, raw / f"{mode}-{wl}.txt")

    # Iteration latency. Live: the session is already open; each edit is
    # assemble + upload + run. Flash modes: regenerate + build + flash +
    # boot + run, reusing one build directory per mode as a developer would.
    build_flash("live", "any", builds / "live")
    print("live iterate", flush=True)
    retrying(
        "live iterate",
        "live-iterate",
        a.board,
        a.port,
        str(a.edits),
        str(raw / "iterate-live.csv"),
    )
    for mode in ["embedded", "native"]:
        out = builds / f"iterate-{mode}"
        build_flash(mode, "edit99", out)  # untimed warm-up of the build cache
        rows = ["edit,build_s,flash_s,boot_run_s,total_s,trace_ok,flash_attempts"]
        for e in range(a.edits):
            print(f"{mode} iterate {e}", flush=True)
            t0 = time.monotonic()
            build(mode, f"edit{e}", out)
            t1 = time.monotonic()
            attempts = flash(out)
            t2 = time.monotonic()
            dest = raw / f"iterate-{mode}-{e}.txt"
            collect(mode, f"edit{e}", 1, dest)
            t3 = time.monotonic()
            # The trace must arrive intact and show exactly the edited
            # number of writes.
            _, _, trials, _ = analyze.parse_collect(dest)
            ok = (
                len(trials) == 1
                and trials[0]["intact"]
                and sum(1 for ev in trials[0]["events"] if ev[:2] == (2, 2))
                == 10 + 2 * e
            )
            rows.append(
                f"{e},{t1 - t0:.3f},{t2 - t1:.3f},{t3 - t2:.3f},{t3 - t0:.3f},{ok},"
                f"{attempts}"
            )
        (raw / f"iterate-{mode}.csv").write_text("\n".join(rows) + "\n")


if __name__ == "__main__":
    sys.exit(main())
