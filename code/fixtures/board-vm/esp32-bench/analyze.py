"""Turn a bench.py run directory into the BVM20 results.

    python3 analyze.py <run-dir> [<out.md>]

Every trial is checked against the independent oracle (oracle.py): the effect
sequence (kind, pin, argument) and the return value must match exactly. A
trial that does not match is counted as a failure and excluded from timing,
never silently dropped. Clock reads (kind 6) are not program effects: the
live protocol reads the clock once after each run to fill its report.

Timing is device-instrumented: the board's cycle counter (ESP32 CCOUNT,
Cortex-M4 DWT CYCCNT, Cortex-M0+ SysTick extended to 32 bits) at the CPU clock
the board reports at boot. It is not a physical observation of the pins.

Every text chunk is sealed with an FNV-1a sum; trials whose chunk fails it are
"corrupt in transit" and excluded from both fidelity and timing.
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


def fnv1a(data: bytes) -> int:
    """32-bit FNV-1a, as out_end_chunk in core/bench_core.c computes it."""
    h = 2166136261
    for b in data:
        h = ((h ^ b) * 16777619) & 0xFFFF_FFFF
    return h


def parse_collect(path: Path, require_sums: bool = True):
    """Return (boot fields, host meta, trials).

    The board seals every text chunk with a "#SUM <fnv1a>" line over the
    chunk's earlier bytes. A trial is "intact" only when its chunk's sum
    verifies and every event line parses; anything else (a dropped,
    flipped or duplicated byte, a missing trailer) marks it corrupt. Lines
    the host wrote ("#HOST...") are not part of any chunk.

    require_sums=False reads data from before the board sealed its chunks
    (the pilot run); every trial is then "unchecked" and the report says so.
    """
    trials, boot, meta, current = [], None, {}, None
    chunk = bytearray()
    for raw in path.read_bytes().split(b"\n")[:-1]:
        line = raw.decode("latin-1")
        if line.startswith("#HOST"):
            if line.startswith("#HOSTMETA"):
                meta = fields(line)
            elif line.startswith("#HOST ") and current is not None:
                current["host"] = fields(line)
            continue
        if line.startswith("#SUM "):
            ok = line[5:].isdigit() and int(line[5:]) == fnv1a(bytes(chunk))
            if current is not None and current.get("intact") is None:
                current["intact"] = ok and current["parsed"]
            chunk.clear()
            continue
        chunk += raw + b"\n"
        if line.startswith("#BVMBOOT"):
            boot = fields(line)
        elif line.startswith("#BVMTRACE"):
            current = {
                "hdr": fields(line),
                "events": [],
                "parsed": True,
                "intact": None,
            }
            trials.append(current)
        elif line.startswith("#"):
            continue
        elif current is not None and line.strip():
            parts = line.split()
            if len(parts) == 5 and all(p.isdigit() for p in parts):
                current["events"].append(tuple(int(x) for x in parts))
            else:
                current["parsed"] = False
    for t in trials:
        if not require_sums:
            t["intact"] = t["parsed"]
        elif t["intact"] is None:
            t["intact"] = False  # its chunk never ended with a "#SUM" line
    return boot, meta, trials


def cyc(a: int, b: int) -> int:
    return (b - a) & 0xFFFF_FFFF


def summarize(values: list[float]) -> dict:
    if not values:
        return {}
    q = statistics.quantiles(values, n=4) if len(values) > 1 else [values[0]] * 3
    return {
        "n": len(values),
        "median": statistics.median(values),
        "q1": q[0],
        "q3": q[2],
        "min": min(values),
        "max": max(values),
    }


def analyse_cell(path: Path, mode: str, wl: str, require_sums: bool = True):
    boot, meta, trials = parse_collect(path, require_sums)
    # Cycles per microsecond, from the clock the board reports at boot.
    mhz = int(boot["cpu_hz"]) / 1e6 if "cpu_hz" in boot else int(boot["cpu_mhz"])
    want_events, want_ret = oracle.expected(wl)
    good, bad, calls, regions, gaps, hosts, wakes = 0, [], [], [], [], [], []
    corrupt = [i for i, t in enumerate(trials) if not t["intact"]]
    requested = int(meta.get("trials", len(trials)))
    for i, t in enumerate(trials):
        if not t["intact"]:
            continue  # counted under "corrupt", never as a match or mismatch
        effects = [e for e in t["events"] if e[0] in EFFECT_KINDS]
        src = t.get("host", t["hdr"])
        ret = (int(src["kind"]), int(src["value"]))
        status = int(src["status"])
        overflow = int(t["hdr"].get("overflow", 0))
        got = [e[:3] for e in effects]
        if got != want_events or ret != want_ret or status != 0 or overflow:
            bad.append(
                {
                    "trial": i,
                    "status": status,
                    "ret": ret,
                    "events": len(got),
                    "first_diff": next(
                        (j for j, (a, b) in enumerate(zip(got, want_events)) if a != b),
                        None,
                    ),
                }
            )
            continue
        good += 1
        calls.append(int(t["hdr"]["call"]) / mhz)
        regions.append(cyc(effects[0][3], effects[-1][4]) / mhz)
        # Dispatch gap: cycles from one effect finishing to the next starting.
        g = [cyc(a[4], b[3]) for a, b in pairwise(effects) if a[0] != 5 and b[0] != 5]
        gaps.append(statistics.median(g))
        # Transition gap (pulse): a sleep hook's return to the next effect.
        wakes += [cyc(a[4], b[3]) / mhz for a, b in pairwise(effects) if a[0] == 5]
        if "host" in t:
            hosts.append(int(t["host"]["host_us"]))
    return {
        "mode": mode,
        "workload": wl,
        "requested": requested,
        "trials": len(trials),
        "corrupt": corrupt,
        "missing": max(0, requested - len(trials)),
        "match": good,
        "mismatch": bad,
        "call_us": summarize(calls),
        "effect_region_us": summarize(regions),
        "median_gap_cycles": summarize(gaps),
        "host_round_trip_us": summarize(hosts),
        "transition_gap_us": summarize(wakes),
        "boot": boot,
    }


def footprint(path: Path) -> dict:
    """Read a build's footprint.txt: "key=value" tokens, plus the Arduino
    core's own report lines in the pilot's older format."""
    keys = {
        "program_bytes",
        "static_ram_bytes",
        "image_bytes",
        "workload_function_bytes",
        "module_bytes",
        "embedded_module_bytes",
    }
    out = {}
    for line in path.read_text().splitlines():
        if line.startswith("Sketch uses"):
            out.setdefault("program_bytes", int(line.split()[2]))
        elif line.startswith("Global variables use"):
            out.setdefault("static_ram_bytes", int(line.split()[3]))
        for token in line.split():
            key, _, value = token.partition("=")
            if key in keys and value.isdigit():
                out[key.removeprefix("embedded_")] = int(value)
    return out


def symbol_size(elf: Path, name: str) -> int | None:
    """Size of one function in a linked image (xtensa nm -S), if present."""
    import os
    import subprocess

    tools = os.environ.get("BVM_ESP32_TOOLS")
    if not tools or not elf.exists():
        return None
    nm = (
        Path(tools)
        / "arduino-data/packages/esp32/tools/esp-x32/2610/bin/xtensa-esp-elf-nm"
    )
    out = subprocess.run(
        [str(nm), "-S", str(elf)], capture_output=True, text=True, check=True
    ).stdout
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
    ok = sum(r["trace_ok"].lower() == "true" for r in recs)
    return {
        "edits": len(recs),
        "trace_ok": ok,
        "total_s": summarize([float(r[key]) * scale for r in recs]),
    }


def fmt(s: dict, digits=1) -> str:
    if not s:
        return "-"
    return (
        f"{s['median']:.{digits}f} [{s['q1']:.{digits}f}, {s['q3']:.{digits}f}] "
        f"({s['min']:.{digits}f}-{s['max']:.{digits}f})"
    )


def main() -> int:
    args = sys.argv[1:]
    # The pilot run predates chunk sums; reading it needs this flag, and the
    # report then says its trials were not integrity-checked.
    require_sums = "--legacy-unchecked" not in args
    args = [a for a in args if a != "--legacy-unchecked"]
    run = Path(args[0])
    raw = run / "raw"
    cells = [
        analyse_cell(raw / f"{m}-{w}.txt", m, w, require_sums)
        for m in MODES
        for w in WORKLOADS
        if (raw / f"{m}-{w}.txt").exists()
    ]
    feet = {
        p.stem.removeprefix("footprint-"): footprint(p)
        for p in sorted(raw.glob("footprint-*.txt"))
    }
    # build.sh records the size for every board; only the pilot's footprints
    # predate that, and it was an ESP32 run, so nm from those tools fills in.
    for key, f in feet.items():
        if "workload_function_bytes" in f:
            continue
        size = symbol_size(run / "build" / key / "bvm_bench.ino.elf", "bench_workload")
        if size is not None:
            f["workload_function_bytes"] = size
    iters = {
        m: iterate(raw / f"iterate-{m}.csv")
        for m in ["live", "embedded", "native"]
        if (raw / f"iterate-{m}.csv").exists()
    }
    result = {"cells": cells, "footprint": feet, "iteration": iters}
    # With an explicit output, both files go there: re-analysing a finished
    # run (for example with a later analyzer) must never overwrite its own
    # summary, which is part of that run's evidence.
    out = Path(args[1]) if len(args) > 1 else run / "summary.md"
    out.with_suffix(".json").write_text(
        json.dumps(result, indent=2, default=str) + "\n"
    )

    by = {(c["mode"], c["workload"]): c for c in cells}
    md = [
        "# BVM20 results",
        "",
        (
            f"Device-instrumented: the {cells[0]['boot'].get('board', 'esp32')} board's cycle counter at "
            f"{cells[0]['boot'].get('cpu_hz', str(int(cells[0]['boot'].get('cpu_mhz', 0)) * 10**6))} Hz. "
            "Cells: median [IQR] (min-max) over trials whose trace matched the oracle."
        ),
        "",
        *(
            []
            if require_sums
            else [
                "**Legacy data: chunks carried no sums, so trials were not integrity-checked.**",
                "",
            ]
        ),
        "## Fidelity",
        "",
        "| Mode | Workload | Requested | Received | Corrupt in transit | Match oracle |",
        "| --- | --- | --- | --- | --- | --- |",
    ]
    for c in cells:
        md.append(
            f"| {c['mode']} | {c['workload']} | {c['requested']} | {c['trials']} | "
            f"{len(c['corrupt'])} | {c['match']} |"
        )
    md += [
        "",
        "## Effect region (first effect start to last effect end), microseconds",
        "",
        "| Workload | " + " | ".join(MODES) + " |",
        "| --- |" + " --- |" * len(MODES),
    ]
    for w in WORKLOADS:
        md.append(
            f"| {w} | "
            + " | ".join(
                fmt(by[(m, w)]["effect_region_us"]) if (m, w) in by else "-"
                for m in MODES
            )
            + " |"
        )
    md += [
        "",
        "## Call region (the whole run as the firmware sees it), microseconds",
        "",
        "Live includes receiving and decoding the RUN frame, validation and the report frame.",
        "",
        "| Workload | " + " | ".join(MODES) + " |",
        "| --- |" + " --- |" * len(MODES),
    ]
    for w in WORKLOADS:
        md.append(
            f"| {w} | "
            + " | ".join(
                fmt(by[(m, w)]["call_us"]) if (m, w) in by else "-" for m in MODES
            )
            + " |"
        )
    md += [
        "",
        "## Median gap between consecutive effects, CPU cycles",
        "",
        "| Workload | " + " | ".join(MODES) + " |",
        "| --- |" + " --- |" * len(MODES),
    ]
    for w in WORKLOADS:
        md.append(
            f"| {w} | "
            + " | ".join(
                fmt(by[(m, w)]["median_gap_cycles"], 0) if (m, w) in by else "-"
                for m in MODES
            )
            + " |"
        )
    md += [
        "",
        "## Transition gap (pulse): sleep return to next effect, microseconds",
        "",
        "| " + " | ".join(MODES) + " |",
        "|" + " --- |" * len(MODES),
        "| "
        + " | ".join(
            fmt(by[(m, "pulse")]["transition_gap_us"], 2) if (m, "pulse") in by else "-"
            for m in MODES
        )
        + " |",
    ]
    md += [
        "",
        "## Ratios of median effect region",
        "",
        "| Workload | live/native | embedded/native | native/handwritten |",
        "| --- | --- | --- | --- |",
    ]
    for w in WORKLOADS:
        r = [
            by[(m, w)]["effect_region_us"].get("median") if (m, w) in by else None
            for m in MODES
        ]
        md.append(
            f"| {w} | {ratio(r[0], r[2])} | {ratio(r[1], r[2])} | {ratio(r[2], r[3])} |"
        )
    md += [
        "",
        "## Footprint, bytes",
        "",
        "| Build | Program storage | Static RAM | Image | Module | Workload function |",
        "| --- | --- | --- | --- | --- | --- |",
    ]
    for k, f in feet.items():
        md.append(
            f"| {k} | {f.get('program_bytes', '-')} | {f.get('static_ram_bytes', '-')} | "
            f"{f.get('image_bytes', '-')} | {f.get('module_bytes', '-')} | "
            f"{f.get('workload_function_bytes', '-')} |"
        )
    heaps = {c["mode"]: c["boot"].get("free_heap") for c in cells}
    md += [
        "",
        "Free heap at boot: " + ", ".join(f"{m} {h}" for m, h in heaps.items()) + ".",
    ]
    md += [
        "",
        "## Iteration latency (edit saved to first run's trace on the host), seconds",
        "",
        "| Mode | Edits | Trace correct | Latency |",
        "| --- | --- | --- | --- |",
    ]
    for m, it in iters.items():
        md.append(
            f"| {m} | {it['edits']} | {it['trace_ok']} | {fmt(it['total_s'], 3)} |"
        )
    mismatches = [
        (c["mode"], c["workload"], c["mismatch"]) for c in cells if c["mismatch"]
    ]
    md += ["", "## Mismatches", ""] + (
        [f"* {m} {w}: {json.dumps(b)}" for m, w, b in mismatches] or ["None."]
    )
    out.write_text("\n".join(md) + "\n")
    print(out.read_text())
    return 0


if __name__ == "__main__":
    sys.exit(main())
