#!/usr/bin/env python3
"""Put several BVM20 runs side by side, one column group per board.

    python3 compare.py <run-dir> [<run-dir> ...] [--out compare.md]

Each run directory must already hold `summary.json` from `analyze.py`; this
script computes nothing new from raw traces, so every number here is one that
a run's own report also shows, or a ratio of two of them. That keeps a single
place (analyze.py) where a measurement is defined.

What it answers, per board:

* Fidelity: how many trials were asked for, arrived intact, and matched the
  oracle. A board whose cells are not all matches is flagged, and its timing
  rows are still shown, because analyze.py already restricts timing to the
  matching trials.
* Speed: the median effect region of each mode relative to native, and native
  relative to hand-written C. Ratios are unitless, so they compare across
  boards with different clocks.
* Per-effect overhead: the median gap between consecutive effects, in CPU
  cycles and in nanoseconds at that board's clock.
* Footprint: program storage and static RAM per mode, and what the VM costs
  over native on the same board.
* Iteration: seconds from an edit to its first trace, live against native.

Boards are compared with each other only as ratios and as each board's own
toolchain reports footprint; the absolute numbers come from different clocks,
cores and compilers and are not a ranking of the chips.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import analyze

MODES = ["live", "embedded", "native", "handwritten"]
WORKLOADS = ["mix", "toggle", "pulse"]


def load(run: Path) -> dict:
    """Read one run's summary and the board it ran on."""
    summary = json.loads((run / "summary.json").read_text())
    meta_path = run / "meta.json"
    meta = json.loads(meta_path.read_text()) if meta_path.exists() else {}
    cells = summary["cells"]
    boot = cells[0]["boot"] if cells else {}
    board = meta.get("board") or boot.get("board") or run.name
    hz = boot.get("cpu_hz")
    if hz is None and boot.get("cpu_mhz"):
        hz = int(boot["cpu_mhz"]) * 10**6
    return {
        "run": run,
        "board": board,
        "cpu_hz": int(hz) if hz else None,
        "commit": meta.get("commit", "?"),
        "by": {(c["mode"], c["workload"]): c for c in cells},
        "footprint": summary.get("footprint", {}),
        "iteration": summary.get("iteration", {}),
        "extra_features": [
            analyze.extra_features(b)
            for c in cells
            for b in c.get("boots", [c.get("boot", {})])
        ]
        + [analyze.extra_features(f) for f in summary.get("footprint", {}).values()],
    }


def median(stats: dict | None) -> float | None:
    return (stats or {}).get("median")


def ratio(a: float | None, b: float | None) -> str:
    return f"{a / b:.2f}x" if a and b else "-"


def num(value: float | None, digits: int = 0) -> str:
    return "-" if value is None else f"{value:,.{digits}f}"


def fidelity(runs: list[dict]) -> list[str]:
    md = [
        "## Fidelity",
        "",
        "| Board | Commit | Cells | Requested | Intact | Match oracle | All cells match |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ]
    for r in runs:
        cells = list(r["by"].values())
        # The pilot's analyzer (4eb80ccfcb7) predates chunk sums: it records
        # no "requested" or "corrupt", so received trials stand in for both.
        requested = sum(c.get("requested", c["trials"]) for c in cells)
        intact = sum(c["trials"] - len(c.get("corrupt", [])) for c in cells)
        match = sum(c["match"] for c in cells)
        every = all(c["match"] == c.get("requested", c["trials"]) for c in cells)
        md.append(
            f"| {r['board']} | {r['commit']} | {len(cells)} | {requested} | {intact} | "
            f"{match} | {'yes' if every else '**no**'} |"
        )
    return md


def speed(runs: list[dict]) -> list[str]:
    md = [
        "## Median effect region relative to native",
        "",
        "| Board | Workload | live/native | embedded/native | native/handwritten |",
        "| --- | --- | --- | --- | --- |",
    ]
    for r in runs:
        for w in WORKLOADS:
            m = {
                mode: median(r["by"].get((mode, w), {}).get("effect_region_us"))
                for mode in MODES
            }
            md.append(
                f"| {r['board']} | {w} | {ratio(m['live'], m['native'])} | "
                f"{ratio(m['embedded'], m['native'])} | "
                f"{ratio(m['native'], m['handwritten'])} |"
            )
    return md


def overhead(runs: list[dict]) -> list[str]:
    md = [
        "## Median gap between consecutive effects (mix)",
        "",
        "Cycles at each board's own clock, and the same in nanoseconds.",
        "",
        "| Board | Clock | " + " | ".join(f"{m} cycles | {m} ns" for m in MODES) + " |",
        "| --- | --- |" + " --- | --- |" * len(MODES),
    ]
    for r in runs:
        row = [r["board"], num(r["cpu_hz"] / 1e6 if r["cpu_hz"] else None) + " MHz"]
        for m in MODES:
            cycles = median(r["by"].get((m, "mix"), {}).get("median_gap_cycles"))
            ns = (
                cycles * 1e9 / r["cpu_hz"]
                if cycles is not None and r["cpu_hz"]
                else None
            )
            row += [num(cycles), num(ns)]
        md.append("| " + " | ".join(row) + " |")
    md += [
        "",
        "## Transition gap (pulse): sleep return to next effect, microseconds",
        "",
        "| Board | " + " | ".join(MODES) + " |",
        "| --- |" + " --- |" * len(MODES),
    ]
    for r in runs:
        md.append(
            f"| {r['board']} | "
            + " | ".join(
                num(median(r["by"].get((m, "pulse"), {}).get("transition_gap_us")), 2)
                for m in MODES
            )
            + " |"
        )
    return md


def footprint(runs: list[dict]) -> list[str]:
    md = [
        "## Footprint, bytes (each board's own toolchain report)",
        "",
        (
            "Embedded, native and hand-written builds hold one workload; the table "
            "shows mix. Live holds no workload."
        ),
        "",
        (
            "| Board | Mode | Program storage | Static RAM | Over native: storage | "
            "Over native: RAM |"
        ),
        "| --- | --- | --- | --- | --- | --- |",
    ]
    for r in runs:
        feet = r["footprint"]
        native = feet.get("native-mix", {})
        for key in ["live", "embedded-mix", "native-mix", "handwritten-mix"]:
            f = feet.get(key)
            if not f:
                continue
            extra = [
                f.get(field) - native[field]
                if key != "native-mix" and field in f and field in native
                else None
                for field in ("program_bytes", "static_ram_bytes")
            ]
            md.append(
                f"| {r['board']} | {key} | {num(f.get('program_bytes'))} | "
                f"{num(f.get('static_ram_bytes'))} | {num(extra[0])} | {num(extra[1])} |"
            )
    return md


def iteration(runs: list[dict]) -> list[str]:
    md = [
        "## Iteration latency, seconds (edit saved to first trace on the host)",
        "",
        "| Board | live | embedded | native | native/live |",
        "| --- | --- | --- | --- | --- |",
    ]
    for r in runs:
        it = {m: median(v.get("total_s")) for m, v in r["iteration"].items()}
        md.append(
            f"| {r['board']} | {num(it.get('live'), 3)} | {num(it.get('embedded'), 2)} | "
            f"{num(it.get('native'), 2)} | {ratio(it.get('native'), it.get('live'))} |"
        )
    return md


def main(argv: list[str]) -> int:
    features_vary = False
    if "--variable" in argv:
        i = argv.index("--variable")
        if argv[i + 1 : i + 2] != ["extra_features"]:
            print("--variable takes one value: extra_features", file=sys.stderr)
            return 2
        features_vary = True
        argv = argv[:i] + argv[i + 2 :]
    out = None
    if "--out" in argv:
        i = argv.index("--out")
        out = Path(argv[i + 1])
        argv = argv[:i] + argv[i + 2 :]
    if not argv:
        print(__doc__.split("\n\n")[1], file=sys.stderr)
        return 2
    runs = [load(Path(a)) for a in argv]
    mismatch = analyze.feature_mismatch(
        [(r["run"].name, f) for r in runs for f in r["extra_features"]]
    )
    if mismatch and not features_vary:
        print(f"refused: {mismatch}", file=sys.stderr)
        return 1
    md = [
        "# BVM20 across boards",
        "",
        (
            "Device-instrumented. Every number is from a run's own summary "
            "(analyze.py): medians over trials that arrived intact and matched the "
            "oracle."
        ),
        "",
        "Runs: " + ", ".join(f"{r['board']} ({r['run'].name})" for r in runs) + ".",
        "",
    ]
    for section in (fidelity, speed, overhead, footprint, iteration):
        md += section(runs) + [""]
    if features_vary:
        note = analyze.variable_note(
            [(r["run"].name, f) for r in runs for f in r["extra_features"]]
        )
        md = analyze.annotate(md, note)
    text = "\n".join(md)
    if out:
        out.write_text(text)
    else:
        print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
