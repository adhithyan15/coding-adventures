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

Each region is reported twice: gross, and net of in-hook time. A hook's
in-hook time runs from its entry (t_in) to the moment its effect completed
(t_out), so it covers the port's own work (a pin write, a close's mode
change, a sleep), which every mode pays alike. Subtracting it leaves the
cost of getting from one effect to the next: dispatch, interpretation and
the calling convention. What a hook does after t_out (storing its trace
record and returning) is not subtracted.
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


def is_number(text: str) -> bool:
    """Plain ASCII digits that fit in 32 bits. str.isdigit() alone also
    accepts characters such as "²", which int() then refuses: a corrupted
    byte could crash the analysis instead of marking a trial corrupt."""
    return 0 < len(text) <= 10 and text.isascii() and text.isdigit()


def fnv1a(data: bytes) -> int:
    """32-bit FNV-1a, as out_end_chunk in core/bench_core.c computes it."""
    h = 2166136261
    for b in data:
        h = ((h ^ b) * 16777619) & 0xFFFF_FFFF
    return h


def parse_collect(path: Path, require_sums: bool = True):
    """Return (boot fields, host meta, trials, every boot chunk's fields).

    The board seals every text chunk with a "#SUM <fnv1a>" line over the
    chunk's earlier bytes. A trial is "intact" only when its chunk's sum
    verifies and every event line parses; anything else (a dropped,
    flipped or duplicated byte, a missing trailer) marks it corrupt. Lines
    the host wrote ("#HOST...") are not part of any chunk. (The host
    refuses a board chunk containing such a line, so the prefix alone tells
    them apart.)

    The boot chunk is used only when its own sum verifies: its cpu_hz scales
    every timing, so a damaged one must not be read. The last intact one
    wins; every intact one is returned too, for the stack checks.

    require_sums=False reads data from before the board sealed its chunks
    (the pilot run); every trial is then "unchecked" and the report says so.
    """
    trials, boot, meta, current = [], None, {}, None
    boots, pending_boot = [], None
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
            ok = is_number(line[5:]) and int(line[5:]) == fnv1a(bytes(chunk))
            if pending_boot is not None:
                if ok:
                    boot = pending_boot
                    boots.append(pending_boot)
                pending_boot = None
            elif current is not None and current.get("intact") is None:
                current["intact"] = ok and current["parsed"]
            chunk.clear()
            continue
        chunk += raw + b"\n"
        if line.startswith("#BVMBOOT"):
            pending_boot = fields(line)
            if not require_sums:
                boot = pending_boot
                boots.append(pending_boot)
                pending_boot = None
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
            if len(parts) == 5 and all(is_number(p) for p in parts):
                current["events"].append(tuple(int(x) for x in parts))
            else:
                current["parsed"] = False
    for t in trials:
        if not require_sums:
            t["intact"] = t["parsed"]
        elif t["intact"] is None:
            t["intact"] = False  # its chunk never ended with a "#SUM" line
    return boot, meta, trials, boots


def cyc(a: int, b: int) -> int:
    return (b - a) & 0xFFFF_FFFF


def in_hook_cycles(
    events: list, start: int | None = None, end: int | None = None
) -> int:
    """Total cycles spent inside hooks, t_in to t_out, over `events`.

    With `start` and `end` (counter values), only events wholly inside that
    span count, measured with wrap-around like every other span. Without
    them, every event counts: the call region brackets every hook a trial
    records (a trial with an extra effect never matches the oracle, so an
    event outside the call region never reaches the timing)."""
    total = 0
    for e in events:
        if start is not None and end is not None:
            span = cyc(start, end)
            if cyc(start, e[3]) > span or cyc(start, e[4]) > span:
                continue
        total += cyc(e[3], e[4])
    return total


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


def extra_features(record: dict) -> str:
    """The firmware features a boot line or footprint says were added.

    A record without the field predates BVM_BENCH_EXTRA_FEATURES (or comes
    from a build that has no such knob, like BVM21's interpreters): "none".
    """
    return record.get("extra_features", "none")


def feature_mismatch(labelled: list[tuple[str, str]]) -> str | None:
    """A refusal if the images do not all have the same extra features.

    `labelled` is (what, features). Images built with different features are
    different firmware, so their figures are compared only when that
    difference is the thing being measured (`--variable extra_features`).
    """
    by: dict[str, list[str]] = {}
    for what, features in labelled:
        by.setdefault(features, []).append(what)
    if len(by) < 2:
        return None
    detail = "; ".join(
        f"{features}: {', '.join(sorted(set(what)))}"
        for features, what in sorted(by.items())
    )
    return f"images differ in extra_features ({detail}); not comparable"


def variable_note(labelled: list[tuple[str, str]]) -> str:
    """The line every output carries when --variable extra_features was given:
    which features each run or image has. `labelled` as for
    feature_mismatch."""
    by: dict[str, set[str]] = {}
    for what, features in labelled:
        by.setdefault(what, set()).add(features)
    named = "; ".join(f"{what}: {' and '.join(sorted(f))}" for what, f in by.items())
    return f"Declared variable extra_features (images differ by design or may): {named or 'no images'}."


def annotate(lines: list[str], note: str | None) -> list[str]:
    """`lines` of Markdown with `note` before every table and under the run
    status heading, so no table or verdict can be read without it."""
    if note is None:
        return lines
    out: list[str] = []
    previous = ""
    for line in lines:
        if line.startswith("|") and not previous.startswith("|"):
            out += [note, ""]
        out.append(line)
        if line == "## Run status":
            out += ["", note]
        previous = line
    return out


def image_features(cells: list, feet: dict | None) -> list[tuple[str, str]]:
    """(image, extra_features) for every boot line and footprint of a run."""
    return [
        (f"{c['mode']} {c['workload']}", extra_features(b))
        for c in cells
        for b in c["boots"]
    ] + [(f"footprint {k}", extra_features(f)) for k, f in (feet or {}).items()]


def analyse_cell(path: Path, mode: str, wl: str, require_sums: bool = True):
    boot, meta, trials, boots = parse_collect(path, require_sums)
    if boot is None:
        raise SystemExit(f"{path}: no intact #BVMBOOT chunk, so no clock to time it by")
    # Cycles per microsecond, from the clock the board reports at boot.
    mhz = int(boot["cpu_hz"]) / 1e6 if "cpu_hz" in boot else int(boot["cpu_mhz"])
    want_events, want_ret = oracle.expected(wl)
    good, bad, calls, regions, gaps, hosts, wakes = 0, [], [], [], [], [], []
    calls_net, regions_net = [], []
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
        call = int(t["hdr"]["call"])
        calls.append(call / mhz)
        calls_net.append((call - in_hook_cycles(t["events"])) / mhz)
        start, end = effects[0][3], effects[-1][4]
        regions.append(cyc(start, end) / mhz)
        regions_net.append(
            (cyc(start, end) - in_hook_cycles(t["events"], start, end)) / mhz
        )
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
        "call_net_us": summarize(calls_net),
        "effect_region_us": summarize(regions),
        "effect_region_net_us": summarize(regions_net),
        "median_gap_cycles": summarize(gaps),
        "host_round_trip_us": summarize(hosts),
        "transition_gap_us": summarize(wakes),
        "boot": boot,
        "boots": boots,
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
            if key == "extra_features":
                out[key] = value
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


def run_problems(
    run: Path,
    cells: list,
    iters: dict,
    feet: dict | None = None,
    features_vary: bool = False,
) -> list[str]:
    """Everything that keeps this run from being a complete, clean result.

    An empty list is the only "complete": a missing file, a failed or
    unfinished run, a missing, corrupt or mismatched trial, an uncommitted
    source tree, or a stack that reached its limit are each reported, never
    passed over. The report still shows whatever data there is.
    """
    problems = []
    meta_path = run / "meta.json"
    if not meta_path.exists():
        problems.append(
            "no meta.json: the run did not record itself (it stopped early)"
        )
    else:
        meta = json.loads(meta_path.read_text())
        status = meta.get("status", "complete" if "finished" in meta else "unfinished")
        if status != "complete":
            problems.append(
                f"run status is {status}: {meta.get('failure', 'no reason recorded')}"
            )
        dirty = meta.get("dirty_files_at_start", 0)
        if dirty:
            files = ", ".join(meta.get("dirty_at_start", [])) or "not recorded"
            problems.append(
                f"built from a tree with {dirty} uncommitted file(s): {files}"
            )
    mismatch = feature_mismatch(image_features(cells, feet))
    if mismatch and not features_vary:
        problems.append(mismatch)
    have = {(c["mode"], c["workload"]): c for c in cells}
    for m in MODES:
        for w in WORKLOADS:
            c = have.get((m, w))
            if c is None:
                problems.append(f"{m} {w}: no trials")
                continue
            if c["missing"]:
                problems.append(
                    f"{m} {w}: {c['missing']} of {c['requested']} trials never arrived"
                )
            if c["corrupt"]:
                problems.append(
                    f"{m} {w}: {len(c['corrupt'])} trial(s) corrupt in transit"
                )
            if c["mismatch"]:
                problems.append(
                    f"{m} {w}: {len(c['mismatch'])} trial(s) differ from the oracle"
                )
            for b in c["boots"]:
                over = int(b.get("stack_overflow_bytes", 0))
                used, size = b.get("bench_stack_used"), b.get("bench_stack_bytes")
                if over:
                    problems.append(
                        f"{m} {w}: the stack ran {over} bytes past its limit"
                    )
                if used is not None and size is not None and int(used) >= int(size):
                    problems.append(
                        f"{m} {w}: the bench stack was used to its end ({used} bytes)"
                    )
    for m in ["live", "embedded", "native"]:
        it = iters.get(m)
        if it is None:
            problems.append(f"iteration latency, {m}: not measured")
        elif it["trace_ok"] != it["edits"]:
            problems.append(
                f"iteration latency, {m}: {it['edits'] - it['trace_ok']} edit(s) gave a wrong trace"
            )
    return sorted(set(problems), key=problems.index)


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
    # Say so when a difference in extra_features is what the run measures.
    features_vary = False
    if "--variable" in args:
        i = args.index("--variable")
        if args[i + 1 : i + 2] != ["extra_features"]:
            raise SystemExit("--variable takes one value: extra_features")
        features_vary = True
        args = args[:i] + args[i + 2 :]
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
    problems = run_problems(run, cells, iters, feet, features_vary)
    note = variable_note(image_features(cells, feet)) if features_vary else None
    result = {
        "extra_features_variable": note,
        "complete": not problems,
        "problems": problems,
        "cells": cells,
        "footprint": feet,
        "iteration": iters,
    }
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
        "## Run status",
        "",
        *(
            ["Complete: every cell has every trial, intact and matching the oracle."]
            if not problems
            else ["**Not a complete, clean run:**", ""] + [f"* {x}" for x in problems]
        ),
        "",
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
    gross_and_net = " | ".join(f"{m} | {m} net" for m in MODES)

    def both(w: str, key: str) -> str:
        """Each mode's `key` (a "..._us" summary) and its "..._net_us" twin."""
        net = key.removesuffix("_us") + "_net_us"
        return " | ".join(
            f"{fmt(by[(m, w)][key])} | {fmt(by[(m, w)][net])}"
            if (m, w) in by
            else "- | -"
            for m in MODES
        )

    md += [
        "",
        "## Effect region (first effect start to last effect end), microseconds",
        "",
        "Each mode gross, then net of in-hook time (t_in to t_out of every hook inside the region).",
        "",
        "| Workload | " + gross_and_net + " |",
        "| --- |" + " --- |" * (2 * len(MODES)),
    ]
    for w in WORKLOADS:
        md.append(f"| {w} | {both(w, 'effect_region_us')} |")
    md += [
        "",
        "## Call region (the whole run as the firmware sees it), microseconds",
        "",
        "Live includes receiving and decoding the RUN frame, validation, the run's release and the report frame.",
        "Each mode gross, then net of in-hook time.",
        "",
        "| Workload | " + gross_and_net + " |",
        "| --- |" + " --- |" * (2 * len(MODES)),
    ]
    for w in WORKLOADS:
        md.append(f"| {w} | {both(w, 'call_us')} |")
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
        "## Ratios of median effect region, net of in-hook time",
        "",
        "In-hook time is the same work in every mode, so it pulls every gross ratio toward 1; these leave it out.",
        "",
        "| Workload | live/native | embedded/native | native/handwritten |",
        "| --- | --- | --- | --- |",
    ]
    for w in WORKLOADS:
        r = [
            by[(m, w)]["effect_region_net_us"].get("median") if (m, w) in by else None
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
    out.write_text("\n".join(annotate(md, note)) + "\n")
    print(out.read_text())
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
