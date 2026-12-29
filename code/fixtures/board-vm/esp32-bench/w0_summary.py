#!/usr/bin/env python3
"""Turn a BVM27 W0 run directory into medians and spreads.

    w0_summary.py <run-dir>

Reads the host logs under raw/<board>/ (written by `bvm-bench w0`) and the
footprints under build/, and prints one Markdown table per board. Cycle
figures are per turn or per read, as medians over the 30 trials with their
interquartile range and extremes. Nothing here talks to a board.
"""
import re
import statistics
import sys
from pathlib import Path

CPU_HZ_RE = re.compile(r"#BVMBOOT .*?cpu_hz=(\d+)")


def fields(line):
    """`t turns=1000 serve=5` -> {"turns": 1000, "serve": 5}."""
    return {k: int(v) for k, v in re.findall(r"(\w+)=(\d+)\b", line)}


def spread(values):
    """median [q1, q3] min..max, rounded to one decimal."""
    values = sorted(values)
    if not values:
        return "not measured"
    if len(values) < 4:
        q1, q3 = values[0], values[-1]
    else:
        q1, _, q3 = statistics.quantiles(values, n=4)
    def f(x):
        return f"{x:,.1f}".removesuffix(".0")
    return (f"{f(statistics.median(values))} (IQR {f(q1)}-{f(q3)}, "
            f"range {f(values[0])}-{f(values[-1])}, n={len(values)})")


def read(run, board, name):
    path = run / "raw" / board / f"{name}.log"
    return path.read_text(errors="replace") if path.exists() else ""


def trial_lines(text, kind):
    """The `t ...` lines of each `#BVMW0 <kind>` chunk, grouped by chunk."""
    groups, current = [], None
    for line in text.splitlines():
        if line.startswith("#BVMW0 " + kind):
            current = []
            groups.append(current)
        elif current is not None and line.startswith("t "):
            current.append(fields(line))
        elif line.startswith("#SUM"):
            current = None
    return groups


def summarise(run, board):
    rows = []
    boot = read(run, board, "w0-stack")
    hz_match = CPU_HZ_RE.search(boot)
    hz = int(hz_match.group(1)) if hz_match else 0
    rows.append(("cpu_hz", str(hz)))

    lengths = re.findall(r"#HOSTW0 turn module_len=(\d+)", read(run, board, "w0-turn"))
    for length, trials in zip(lengths, trial_lines(read(run, board, "w0-turn"), "turn")):
        ok = [t for t in trials if t["turns"] == 1000]
        for key, label in (("serve", "idle transport look"), ("poll", "poll_background(1)")):
            rows.append((f"{label}, cycles, {length} B module",
                         spread([t[key] / t["turns"] for t in ok])))
        rows.append((f"whole turn, cycles, {length} B module",
                     spread([(t["serve"] + t["poll"]) / t["turns"] for t in ok])))
        rows.append((f"worst single turn, cycles, {length} B module",
                     spread([t["max"] for t in ok])))

    for trials in trial_lines(read(run, board, "w0-clock"), "clock"):
        empty = [t["empty"] / t["n"] for t in trials]
        base = statistics.median(empty)
        rows.append(("cycle-counter read pair, cycles", spread(empty)))
        rows.append(("port_millis, cycles (pair cost removed)",
                     spread([t["millis"] / t["n"] - base for t in trials])))
        rows.append(("traced now_ms hook, cycles (pair cost removed)",
                     spread([t["hook"] / t["n"] - base for t in trials])))
    for trials in trial_lines(read(run, board, "w0-tick"), "tick"):
        rows.append(("largest clock step, ms", spread([t["max_step"] for t in trials])))

    tx = read(run, board, "w0-tx")
    board_ms = [int(m) for m in re.findall(r"#BVMW0 txms ms=(\d+)", tx)]
    host_us = [int(m) for m in re.findall(r"#HOSTW0 tx trial=\d+ n=4096 host_us=(\d+)", tx)]
    rows.append(("tx 4,096 B, board ms", spread(board_ms)))
    rows.append(("tx rate by host clock, bytes/s", spread([4096e6 / u for u in host_us])))
    drift = [int(u) / 10_000_000 for u in re.findall(
        r"#HOSTW0 drift trial=\d+ board_ms=10000 host_us=(\d+)", read(run, board, "w0-drift"))]
    rows.append(("host time / board time, parts per million from 1",
                 spread([(d - 1) * 1e6 for d in drift])))

    rx = read(run, board, "w0-rx")
    for length, lost in re.findall(r"#HOSTW0 sweep len=(\d+) lost=(\d+)", rx):
        rows.append((f"rx: {length} B while not reading", f"lost {lost}"))
    for key, value in re.findall(r"#HOSTW0 rx_boundary (\w+)=(\d+)", rx):
        rows.append((f"rx: {key}", value))
    stalled = re.findall(r"#HOSTW0 rx len=(\d+) got=(\d+) .*?stall_ms=(\d+) host_write_us=(\d+) "
                         r"host_accepted_early=(\d+)", rx)
    if stalled:
        length, got, stall, us, early = max(stalled, key=lambda r: int(r[0]))
        rows.append(("rx: largest write tried",
                     f"{length} B: got {got}, host write took {int(us) // 1000} ms of a "
                     f"{stall} ms stall, {early} B accepted in the first half"))

    ips = read(run, board, "live-ips")
    for program in ("spin", "arith", "pin", "nops"):
        trials = re.findall(rf"#HOSTW0 ips program={program} trial=\d+ budget=\d+ insns=(\d+) "
                            r"elapsed_ms=(\d+)", ips)
        rates = [int(i) * 1000 / int(ms) for i, ms in trials if int(ms)]
        rows.append((f"instructions/s, {program}", spread(rates)))
        if rates and hz:
            rows.append((f"cycles/instruction, {program}", spread([hz / r for r in rates])))

    up = read(run, board, "live-upload")
    by_len = {}
    for length, us in re.findall(r"#HOSTW0 upload len=(\d+) trial=\d+ us=(\d+)", up):
        by_len.setdefault(int(length), []).append(int(us) / 1000)
    for length, values in sorted(by_len.items()):
        rows.append((f"upload {length} B, ms", spread(values)))
    rows.append(("PING round trip, ms", spread(
        [int(u) / 1000 for u in re.findall(r"#HOSTW0 ping trial=\d+ us=(\d+)", up)])))
    over = re.search(r"#HOSTW0 upload_over (.*)", up)
    rows.append(("upload one byte over", over.group(1) if over else "not measured"))

    for name, label in (("w0-stack", "w0 image"), ("live-stack", "live image")):
        marks = re.findall(r"\b((?:loop_stack|main_stack|bench_stack|stack)_\w+=\d+)",
                           read(run, board, name).split("#HOSTW0 done")[0].split("\n", 1)[-1])
        last = dict(m.split("=") for m in marks)
        rows.append((f"stack marks after exercising, {label}",
                     " ".join(f"{k}={v}" for k, v in last.items()) or "not reported"))

    for variant in ("live", "live-small"):
        path = run / "build" / f"{board}-{variant}" / "footprint.txt"
        if path.exists():
            values = dict(re.findall(r"^(program_bytes|static_ram_bytes)=(\d+)", path.read_text(), re.M))
            rows.append((f"{variant} image: flash / static RAM, bytes",
                         f"{values.get('program_bytes')} / {values.get('static_ram_bytes')}"))
    return rows


def main():
    run = Path(sys.argv[1])
    for board in ("esp32", "pico", "uno_r4"):
        if not (run / "raw" / board).is_dir():
            print(f"\n## {board}\n\nnot measured")
            continue
        print(f"\n## {board}\n\n| quantity | value |\n| --- | --- |")
        for name, value in summarise(run, board):
            print(f"| {name} | {value} |")


if __name__ == "__main__":
    main()
