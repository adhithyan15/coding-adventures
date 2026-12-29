#!/usr/bin/env python3
"""Turn a BVM27 W0 run directory into medians and spreads.

    w0_summary.py <run-dir> [--allow-rejected-chunks]
                            [--allow-unrecorded-features]

Reads the host logs under raw/<board>/ (written by `bvm-bench w0`) and the
footprints under build/, and prints one Markdown table per board. Cycle
figures are per turn or per read, as medians over the 30 trials with their
interquartile range and extremes. Nothing here talks to a board.

These figures size safety constants, so the logs are not taken on trust:

* every chunk a board sent must end with a "#SUM <fnv1a>" line that matches
  it. A chunk that does not is left out, counted in the output, and makes the
  script exit 1 unless --allow-rejected-chunks is given;
* every log must end with the host's "#HOSTW0 done" line (the host's own
  lines carry no sum, so a cut log is the way one of them gets shortened);
* a line missing a field, or a zero where a divisor belongs, is a refusal;
* the live and live-small footprints must record the extra_features that
  make them the pair being compared. --allow-unrecorded-features reads runs
  made before build.sh recorded it, and the output then says so.

Exit status: 0 for a clean summary, 1 for any refusal.
"""
import re
import statistics
import sys
from pathlib import Path

import analyze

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


class Refused(Exception):
    """The run cannot be summarised; the message says why."""


class Logs:
    """One board's logs, with every board chunk checked against its sum."""

    def __init__(self, run, board):
        self.run, self.board = run, board
        self.rejected = []  # one "<log>: <first line>" per bad chunk
        self.texts = {}

    def read(self, name):
        """The log's host lines and intact chunks; "" if there is none."""
        if name not in self.texts:
            path = self.run / "raw" / self.board / f"{name}.log"
            self.texts[name] = self.verify(name, path.read_bytes()) if path.exists() else ""
        return self.texts[name]

    def verify(self, name, data):
        if not data.endswith(b"#HOSTW0 done\n"):
            raise Refused(f"{self.board}/{name}.log does not end with '#HOSTW0 done': it was cut short")
        kept, chunk = [], []
        for line in data.split(b"\n")[:-1]:
            if line.startswith(b"#HOST"):
                # A host line inside a chunk means the chunk lost its end.
                if chunk:
                    self.reject(name, chunk)
                    chunk = []
                kept.append(line)
            elif line.startswith(b"#SUM "):
                body = b"".join(part + b"\n" for part in chunk)
                digits = line[5:].decode("latin-1")
                if analyze.is_number(digits) and int(digits) == analyze.fnv1a(body):
                    kept += [*chunk, line]
                else:
                    self.reject(name, chunk or [line])
                chunk = []
            else:
                chunk.append(line)
        if chunk:
            self.reject(name, chunk)
        return "".join(line.decode("utf-8", "replace") + "\n" for line in kept)

    def reject(self, name, chunk):
        first = chunk[0][:40].decode("latin-1")
        # A damaged boot line can carry a MAC or unique ID: name the kind only.
        self.rejected.append(f"{self.board}/{name}.log: {first.split(' ')[0]}")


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


def features_of(path):
    """A footprint's extra_features, or None if it did not record them."""
    found = re.search(r"^extra_features=(\S+)$", path.read_text(), re.M)
    return found.group(1) if found else None


def footprint_rows(run, board, allow_unrecorded):
    """The live image and the small-endpoint one: the one pair here whose
    extra_features are meant to differ, and only in that way."""
    rows = []
    for variant, wanted in (("live", "none"), ("live-small", "small-endpoint")):
        path = run / "build" / f"{board}-{variant}" / "footprint.txt"
        if not path.exists():
            continue
        recorded, note = features_of(path), ""
        if recorded is None:
            if not allow_unrecorded:
                raise Refused(f"{board}-{variant}: footprint records no extra_features "
                              "(--allow-unrecorded-features reads an older run)")
            note = " (extra_features not recorded)"
        elif recorded != wanted:
            raise Refused(f"{board}-{variant}: extra_features={recorded}, expected {wanted}; "
                          "these images are not comparable")
        values = dict(re.findall(r"^(program_bytes|static_ram_bytes)=(\d+)", path.read_text(), re.M))
        rows.append((f"{variant} image: flash / static RAM, bytes{note}",
                     f"{values['program_bytes']} / {values['static_ram_bytes']}"))
    return rows


def summarise(logs, allow_unrecorded=False):
    run, board = logs.run, logs.board
    rows = []
    boot = logs.read("w0-stack")
    hz_match = CPU_HZ_RE.search(boot)
    hz = int(hz_match.group(1)) if hz_match else 0
    rows.append(("cpu_hz", str(hz)))

    lengths = re.findall(r"#HOSTW0 turn module_len=(\d+)", logs.read("w0-turn"))
    for length, trials in zip(lengths, trial_lines(logs.read("w0-turn"), "turn")):
        ok = [t for t in trials if t["turns"] == 1000]
        for key, label in (("serve", "idle transport look"), ("poll", "poll_background(1)")):
            rows.append((f"{label}, cycles, {length} B module",
                         spread([t[key] / t["turns"] for t in ok])))
        rows.append((f"whole turn, cycles, {length} B module",
                     spread([(t["serve"] + t["poll"]) / t["turns"] for t in ok])))
        rows.append((f"worst single turn, cycles, {length} B module",
                     spread([t["max"] for t in ok])))

    for trials in trial_lines(logs.read("w0-clock"), "clock"):
        empty = [t["empty"] / t["n"] for t in trials]
        base = statistics.median(empty)
        rows.append(("cycle-counter read pair, cycles", spread(empty)))
        rows.append(("port_millis, cycles (pair cost removed)",
                     spread([t["millis"] / t["n"] - base for t in trials])))
        rows.append(("traced now_ms hook, cycles (pair cost removed)",
                     spread([t["hook"] / t["n"] - base for t in trials])))
    for trials in trial_lines(logs.read("w0-tick"), "tick"):
        rows.append(("largest clock step, ms", spread([t["max_step"] for t in trials])))

    tx = logs.read("w0-tx")
    board_ms = [int(m) for m in re.findall(r"#BVMW0 txms ms=(\d+)", tx)]
    host_us = [int(m) for m in re.findall(r"#HOSTW0 tx trial=\d+ n=4096 host_us=(\d+)", tx)]
    rows.append(("tx 4,096 B, board ms", spread(board_ms)))
    rows.append(("tx rate by host clock, bytes/s", spread([4096e6 / u for u in host_us])))
    drift = [int(u) / 10_000_000 for u in re.findall(
        r"#HOSTW0 drift trial=\d+ board_ms=10000 host_us=(\d+)", logs.read("w0-drift"))]
    rows.append(("host time / board time, parts per million from 1",
                 spread([(d - 1) * 1e6 for d in drift])))

    rx = logs.read("w0-rx")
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

    ips = logs.read("live-ips")
    for program in ("spin", "arith", "pin", "nops"):
        trials = re.findall(rf"#HOSTW0 ips program={program} trial=\d+ budget=\d+ insns=(\d+) "
                            r"elapsed_ms=(\d+)", ips)
        rates = [int(i) * 1000 / int(ms) for i, ms in trials if int(ms)]
        rows.append((f"instructions/s, {program}", spread(rates)))
        if rates and hz:
            rows.append((f"cycles/instruction, {program}", spread([hz / r for r in rates])))

    up = logs.read("live-upload")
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
                           logs.read(name).split("#HOSTW0 done")[0].split("\n", 1)[-1])
        last = dict(m.split("=") for m in marks)
        rows.append((f"stack marks after exercising, {label}",
                     " ".join(f"{k}={v}" for k, v in last.items()) or "not reported"))

    rows += footprint_rows(run, board, allow_unrecorded)
    return rows


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    flags = {a for a in argv if a.startswith("--")}
    paths = [a for a in argv if not a.startswith("--")]
    if flags - {"--allow-rejected-chunks", "--allow-unrecorded-features"} or len(paths) != 1:
        print("usage: w0_summary.py <run-dir> [--allow-rejected-chunks] "
              "[--allow-unrecorded-features]", file=sys.stderr)
        return 2
    run = Path(paths[0])
    rejected = []
    out = []
    for board in ("esp32", "pico", "uno_r4"):
        if not (run / "raw" / board).is_dir():
            out.append(f"\n## {board}\n\nnot measured")
            continue
        logs = Logs(run, board)
        try:
            rows = summarise(logs, "--allow-unrecorded-features" in flags)
        except Refused as why:
            print(f"refused: {why}", file=sys.stderr)
            return 1
        except (KeyError, IndexError, ValueError, ZeroDivisionError) as why:
            print(f"refused: {board}: a line is cut short or malformed "
                  f"({type(why).__name__}: {why})", file=sys.stderr)
            return 1
        rows.append(("chunks rejected for a bad #SUM", str(len(logs.rejected))))
        rejected += logs.rejected
        out.append(f"\n## {board}\n\n| quantity | value |\n| --- | --- |")
        out += [f"| {name} | {value} |" for name, value in rows]
    print("\n".join(out))
    print(f"\nRejected chunks: {len(rejected)}")
    for what in rejected:
        print(f"rejected: {what}", file=sys.stderr)
    if rejected and "--allow-rejected-chunks" not in flags:
        print("refused: chunks failed their #SUM; these figures are not to be used "
              "(--allow-rejected-chunks overrides)", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
