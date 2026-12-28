"""Turn a bench.py run directory into the BVM20 results.

    python3 analyze.py <run-dir> [<out.md>]

Every trial is checked against the independent oracle (oracle.py): the effect
sequence (kind, pin, argument) and the return value must match exactly. A
trial that does not match is counted as a failure and excluded from timing,
never silently dropped. Clock reads (kind 6) are not program effects: the
live protocol reads the clock once after each run to fill its report.

Timing is device-instrumented: Xtensa CCOUNT at the CPU clock the board
reports at boot (240 MHz). It is not a physical observation of the pins.
"""

from __future__ import annotations

import json
import statistics
import sys
from itertools import pairwise
from pathlib import Path

import oracle

MODES = ["live", "embedded", "native", "handwritten"]
WORKLOADS = ["mix", "toggle", "pulse"]
EFFECT_KINDS = {1, 2, 3, 4, 5}


def fields(line: str) -> dict[str, str]:
    return dict(p.split("=", 1) for p in line.split()[1:] if "=" in p)


def parse_collect(path: Path):
    """Yield one dict per trial: header fields, events, and host fields."""
    trials, boot, current = [], None, None
    for line in path.read_text().splitlines():
        if line.startswith("#BVMBOOT"):
            boot = fields(line)
        elif line.startswith("#BVMTRACE"):
            current = {"hdr": fields(line), "events": []}
            trials.append(current)
        elif line.startswith("#HOST "):
            current["host"] = fields(line)
        elif line.startswith("#"):
            current = None if not line.startswith("#HOST") else current
        elif current is not None and line.strip():
            k, pin, arg, t_in, t_out = (int(x) for x in line.split())
            current["events"].append((k, pin, arg, t_in, t_out))
    return boot, trials


def cyc(a: int, b: int) -> int:
    return (b - a) & 0xFFFF_FFFF


def summarize(values: list[float]) -> dict:
    if not values:
        return {}
    q = statistics.quantiles(values, n=4) if len(values) > 1 else [values[0]] * 3
    return {"n": len(values), "median": statistics.median(values), "q1": q[0], "q3": q[2],
            "min": min(values), "max": max(values)}


def analyse_cell(path: Path, mode: str, wl: str):
    boot, trials = parse_collect(path)
    mhz = int(boot["cpu_mhz"])
    want_events, want_ret = oracle.expected(wl)
    good, bad, calls, regions, gaps, hosts, wakes = 0, [], [], [], [], [], []
    for i, t in enumerate(trials):
        effects = [e for e in t["events"] if e[0] in EFFECT_KINDS]
        src = t.get("host", t["hdr"])
        ret = (int(src["kind"]), int(src["value"]))
        status = int(src["status"])
        overflow = int(t["hdr"].get("overflow", 0))
        got = [e[:3] for e in effects]
        if got != want_events or ret != want_ret or status != 0 or overflow:
            bad.append({"trial": i, "status": status, "ret": ret, "events": len(got),
                        "first_diff": next((j for j, (a, b) in enumerate(zip(got, want_events))
                                            if a != b), None)})
            continue
        good += 1
        calls.append(int(t["hdr"]["call"]) / mhz)
        regions.append(cyc(effects[0][3], effects[-1][4]) / mhz)
        # Dispatch gap: cycles from one effect finishing to the next starting.
        g = [cyc(a[4], b[3]) for a, b in pairwise(effects)
             if a[0] != 5 and b[0] != 5]
        gaps.append(statistics.median(g))
        # Transition gap (pulse): a sleep hook's return to the next effect.
        wakes += [cyc(a[4], b[3]) / mhz for a, b in pairwise(effects) if a[0] == 5]
        if "host" in t:
            hosts.append(int(t["host"]["host_us"]))
    return {
        "mode": mode, "workload": wl, "trials": len(trials), "match": good, "mismatch": bad,
        "call_us": summarize(calls), "effect_region_us": summarize(regions),
        "median_gap_cycles": summarize(gaps), "host_round_trip_us": summarize(hosts),
        "transition_gap_us": summarize(wakes),
        "boot": boot,
    }


def footprint(path: Path) -> dict:
    out = {}
    for line in path.read_text().splitlines():
        if line.startswith("Sketch uses"):
            out["program_bytes"] = int(line.split()[2])
        elif line.startswith("Global variables use"):
            out["static_ram_bytes"] = int(line.split()[3])
        elif line.startswith("image_bytes="):
            out["image_bytes"] = int(line.split("=")[1])
        elif line.startswith("embedded_module_bytes="):
            out["module_bytes"] = int(line.split()[0].split("=")[1])
    return out


def symbol_size(elf: Path, name: str) -> int | None:
    """Size of one function in a linked image (xtensa nm -S), if present."""
    import os
    import subprocess
    tools = os.environ.get("BVM_ESP32_TOOLS")
    if not tools or not elf.exists():
        return None
    nm = Path(tools) / "arduino-data/packages/esp32/tools/esp-x32/2610/bin/xtensa-esp-elf-nm"
    out = subprocess.run([str(nm), "-S", str(elf)], capture_output=True, text=True, check=True).stdout
    for line in out.splitlines():
        parts = line.split()
        if len(parts) == 4 and parts[3] == name:
            return int(parts[1], 16)
    return None


def ratio(a: float | None, b: float | None) -> str:
    return f"{a / b:.2f}x" if a and b else "-"


def iterate(path: Path) -> dict:
    rows = path.read_text().strip().splitlines()
    head = rows[0].split(",")
    recs = [dict(zip(head, r.split(","))) for r in rows[1:]]
    key = "total_us" if "total_us" in head else "total_s"
    scale = 1e-6 if key == "total_us" else 1.0
    ok = sum(r["trace_ok"] == "True" for r in recs)
    return {"edits": len(recs), "trace_ok": ok,
            "total_s": summarize([float(r[key]) * scale for r in recs])}


def fmt(s: dict, digits=1) -> str:
    if not s:
        return "-"
    return (f"{s['median']:.{digits}f} [{s['q1']:.{digits}f}, {s['q3']:.{digits}f}] "
            f"({s['min']:.{digits}f}-{s['max']:.{digits}f})")


def main() -> int:
    run = Path(sys.argv[1])
    raw = run / "raw"
    cells = [analyse_cell(raw / f"{m}-{w}.txt", m, w)
             for m in MODES for w in WORKLOADS if (raw / f"{m}-{w}.txt").exists()]
    feet = {p.stem.removeprefix("footprint-"): footprint(p) for p in sorted(raw.glob("footprint-*.txt"))}
    for key, f in feet.items():
        size = symbol_size(run / "build" / key / "bvm_bench.ino.elf", "bench_workload")
        if size is not None:
            f["workload_function_bytes"] = size
    iters = {m: iterate(raw / f"iterate-{m}.csv") for m in ["live", "embedded", "native"]
             if (raw / f"iterate-{m}.csv").exists()}
    result = {"cells": cells, "footprint": feet, "iteration": iters}
    (run / "summary.json").write_text(json.dumps(result, indent=2, default=str) + "\n")

    by = {(c["mode"], c["workload"]): c for c in cells}
    md = ["# BVM20 results", "",
          ("Device-instrumented (Xtensa CCOUNT), one ESP32 DevKit V1. "
           "Cells: median [IQR] (min-max) over trials whose trace matched the oracle."), "",
          "## Fidelity", "", "| Mode | Workload | Trials | Match oracle |", "| --- | --- | --- | --- |"]
    for c in cells:
        md.append(f"| {c['mode']} | {c['workload']} | {c['trials']} | {c['match']} |")
    md += ["", "## Effect region (first effect start to last effect end), microseconds", "",
           "| Workload | " + " | ".join(MODES) + " |", "| --- |" + " --- |" * len(MODES)]
    for w in WORKLOADS:
        md.append(f"| {w} | " + " | ".join(fmt(by[(m, w)]["effect_region_us"]) if (m, w) in by else "-"
                                           for m in MODES) + " |")
    md += ["", "## Call region (the whole run as the firmware sees it), microseconds", "",
           "Live includes receiving and decoding the RUN frame, validation and the report frame.", "",
           "| Workload | " + " | ".join(MODES) + " |", "| --- |" + " --- |" * len(MODES)]
    for w in WORKLOADS:
        md.append(f"| {w} | " + " | ".join(fmt(by[(m, w)]["call_us"]) if (m, w) in by else "-"
                                           for m in MODES) + " |")
    md += ["", "## Median gap between consecutive effects, CPU cycles", "",
           "| Workload | " + " | ".join(MODES) + " |", "| --- |" + " --- |" * len(MODES)]
    for w in WORKLOADS:
        md.append(f"| {w} | " + " | ".join(fmt(by[(m, w)]["median_gap_cycles"], 0) if (m, w) in by else "-"
                                           for m in MODES) + " |")
    md += ["", "## Transition gap (pulse): sleep return to next effect, microseconds", "",
           "| " + " | ".join(MODES) + " |", "|" + " --- |" * len(MODES),
           "| " + " | ".join(fmt(by[(m, "pulse")]["transition_gap_us"], 2) if (m, "pulse") in by else "-"
                             for m in MODES) + " |"]
    md += ["", "## Ratios of median effect region", "", "| Workload | live/native | embedded/native | native/handwritten |",
           "| --- | --- | --- | --- |"]
    for w in WORKLOADS:
        r = [by[(m, w)]["effect_region_us"].get("median") if (m, w) in by else None for m in MODES]
        md.append(f"| {w} | {ratio(r[0], r[2])} | {ratio(r[1], r[2])} | {ratio(r[2], r[3])} |")
    md += ["", "## Footprint, bytes", "",
           "| Build | Program storage | Static RAM | Image | Module | Workload function |",
           "| --- | --- | --- | --- | --- | --- |"]
    for k, f in feet.items():
        md.append(f"| {k} | {f.get('program_bytes', '-')} | {f.get('static_ram_bytes', '-')} | "
                  f"{f.get('image_bytes', '-')} | {f.get('module_bytes', '-')} | "
                  f"{f.get('workload_function_bytes', '-')} |")
    heaps = {c["mode"]: c["boot"].get("free_heap") for c in cells}
    md += ["", "Free heap at boot: " + ", ".join(f"{m} {h}" for m, h in heaps.items()) + "."]
    md += ["", "## Iteration latency (edit saved to first run's trace on the host), seconds", "",
           "| Mode | Edits | Trace correct | Latency |", "| --- | --- | --- | --- |"]
    for m, it in iters.items():
        md.append(f"| {m} | {it['edits']} | {it['trace_ok']} | {fmt(it['total_s'], 3)} |")
    mismatches = [(c["mode"], c["workload"], c["mismatch"]) for c in cells if c["mismatch"]]
    md += ["", "## Mismatches", ""] + ([f"* {m} {w}: {json.dumps(b)}" for m, w, b in mismatches]
                                      or ["None."])
    out = Path(sys.argv[2]) if len(sys.argv) > 2 else run / "summary.md"
    out.write_text("\n".join(md) + "\n")
    print(out.read_text())
    return 0


if __name__ == "__main__":
    sys.exit(main())
