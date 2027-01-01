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
* the image behind every figure must be the plain one. Every boot line of
  every log read, and every footprint of the board (w0 included), must say
  extra_features=none; the one exception is the live-small footprint, the
  image being compared with live, which must say small-endpoint. Each boot
  line must also name the board, and the mode the log's name says, and each
  log's image must have a footprint. --allow-unrecorded-features reads runs
  made before build.sh recorded the field (a missing field only, never a
  different value), and every row that rests on such a record is labelled.

Exit status: 0 for a clean summary, 1 for any refusal.
"""

import re
import statistics
import sys
from pathlib import Path

import analyze
from board_text import printable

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

    return (
        f"{f(statistics.median(values))} (IQR {f(q1)}-{f(q3)}, "
        f"range {f(values[0])}-{f(values[-1])}, n={len(values)})"
    )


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
            self.texts[name] = (
                self.verify(name, path.read_bytes()) if path.exists() else ""
            )
        return self.texts[name]

    def verify(self, name, data):
        if not data.endswith(b"#HOSTW0 done\n"):
            raise Refused(
                f"{self.board}/{name}.log does not end with '#HOSTW0 done': it was cut short"
            )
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
        # Parsed and printed from here on, so escaped here (the sums above
        # were taken over the bytes as sent).
        return printable(
            "".join(line.decode("utf-8", "replace") + "\n" for line in kept)
        )

    def reject(self, name, chunk):
        first = printable(chunk[0][:40].decode("latin-1"))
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


# The logs summarise() reads, each named for the image that produced it.
LOGS = (
    "w0-stack",
    "w0-turn",
    "w0-clock",
    "w0-tick",
    "w0-tx",
    "w0-drift",
    "w0-rx",
    "live-ips",
    "live-upload",
    "live-stack",
)
UNRECORDED = " (extra_features not recorded)"


def features_of(path):
    """A footprint's extra_features, or None if it did not record them."""
    found = re.search(r"^extra_features=(\S*)$", path.read_text(), re.MULTILINE)
    return found.group(1) if found else None


def require_features(what, recorded, wanted, allow_unrecorded):
    """True if `recorded` is missing and that is allowed; refuses otherwise
    unless it is exactly `wanted`."""
    if recorded is None:
        if not allow_unrecorded:
            raise Refused(
                f"{what} records no extra_features "
                "(--allow-unrecorded-features reads an older run)"
            )
        return True
    if recorded != wanted:
        raise Refused(
            f"{what}: extra_features={recorded}, expected {wanted}; "
            "these figures are not those of that image"
        )
    return False


def check_images(logs, allow_unrecorded):
    """Refuse figures from any image but the intended one. Returns what has no
    record of its features: log names, and "footprint <dir>" names."""
    run, board = logs.run, logs.board
    unrecorded = set()
    footprints = {}
    for path in sorted((run / "build").glob(f"{board}-*/footprint.txt")):
        image = path.parent.name.removeprefix(f"{board}-")
        footprints[image] = path
        wanted = "small-endpoint" if image == "live-small" else "none"
        if require_features(
            f"{board}-{image}/footprint.txt",
            features_of(path),
            wanted,
            allow_unrecorded,
        ):
            unrecorded.add(f"footprint {image}")
    for name in LOGS:
        text = logs.read(name)
        if not text:
            continue
        mode = name.split("-")[0]
        if mode not in footprints:
            raise Refused(
                f"{board}/{name}.log: no footprint for the {board}-{mode} image"
            )
        boots = [
            analyze.fields(line)
            for line in text.split("\n")
            if line.startswith("#BVMBOOT ")
        ]
        if not boots:
            raise Refused(
                f"{board}/{name}.log: no intact #BVMBOOT line, so its image is unknown"
            )
        for boot in boots:
            what = f"{board}/{name}.log boot line"
            if (boot.get("board"), boot.get("mode")) != (board, mode):
                raise Refused(
                    f"{what} is from board={boot.get('board')} mode={boot.get('mode')}, "
                    f"not the {board} {mode} image"
                )
            if require_features(
                what, boot.get("extra_features"), "none", allow_unrecorded
            ):
                unrecorded.add(name)
        # The footprint describes the same image as the log.
        if f"footprint {mode}" in unrecorded:
            unrecorded.add(name)
    return unrecorded


def footprint_rows(run, board):
    """The live image and the small-endpoint one (check_images has vouched
    for both)."""
    rows = []
    for variant in ("live", "live-small"):
        path = run / "build" / f"{board}-{variant}" / "footprint.txt"
        if not path.exists():
            continue
        values = dict(
            re.findall(
                r"^(program_bytes|static_ram_bytes)=(\d+)",
                path.read_text(),
                re.MULTILINE,
            )
        )
        rows.append(
            (
                f"{variant} image: flash / static RAM, bytes",
                f"{values['program_bytes']} / {values['static_ram_bytes']}",
                (f"footprint {variant}",),
            )
        )
    return rows


def summarise(logs, allow_unrecorded=False):
    """(name, value) rows. Each is collected with the logs and footprints it
    rests on, so that one with no feature record labels exactly its rows."""
    run, board = logs.run, logs.board
    unrecorded = check_images(logs, allow_unrecorded)
    rows = []

    def add(name, value, *sources):
        rows.append((name, value, sources))

    boot = logs.read("w0-stack")
    hz_match = CPU_HZ_RE.search(boot)
    hz = int(hz_match.group(1)) if hz_match else 0
    add("cpu_hz", str(hz), "w0-stack")

    lengths = re.findall(r"#HOSTW0 turn module_len=(\d+)", logs.read("w0-turn"))
    for length, trials in zip(lengths, trial_lines(logs.read("w0-turn"), "turn")):
        ok = [t for t in trials if t["turns"] == 1000]
        for key, label in (
            ("serve", "idle transport look"),
            ("poll", "poll_background(1)"),
        ):
            add(
                f"{label}, cycles, {length} B module",
                spread([t[key] / t["turns"] for t in ok]),
                "w0-turn",
            )
        add(
            f"whole turn, cycles, {length} B module",
            spread([(t["serve"] + t["poll"]) / t["turns"] for t in ok]),
            "w0-turn",
        )
        add(
            f"worst single turn, cycles, {length} B module",
            spread([t["max"] for t in ok]),
            "w0-turn",
        )

    for trials in trial_lines(logs.read("w0-clock"), "clock"):
        empty = [t["empty"] / t["n"] for t in trials]
        base = statistics.median(empty)
        add("cycle-counter read pair, cycles", spread(empty), "w0-clock")
        add(
            "port_millis, cycles (pair cost removed)",
            spread([t["millis"] / t["n"] - base for t in trials]),
            "w0-clock",
        )
        add(
            "traced now_ms hook, cycles (pair cost removed)",
            spread([t["hook"] / t["n"] - base for t in trials]),
            "w0-clock",
        )
    for trials in trial_lines(logs.read("w0-tick"), "tick"):
        add(
            "largest clock step, ms", spread([t["max_step"] for t in trials]), "w0-tick"
        )

    tx = logs.read("w0-tx")
    board_ms = [int(m) for m in re.findall(r"#BVMW0 txms ms=(\d+)", tx)]
    host_us = [
        int(m) for m in re.findall(r"#HOSTW0 tx trial=\d+ n=4096 host_us=(\d+)", tx)
    ]
    add("tx 4,096 B, board ms", spread(board_ms), "w0-tx")
    add(
        "tx rate by host clock, bytes/s", spread([4096e6 / u for u in host_us]), "w0-tx"
    )
    drift = [
        int(u) / 10_000_000
        for u in re.findall(
            r"#HOSTW0 drift trial=\d+ board_ms=10000 host_us=(\d+)",
            logs.read("w0-drift"),
        )
    ]
    add(
        "host time / board time, parts per million from 1",
        spread([(d - 1) * 1e6 for d in drift]),
        "w0-drift",
    )

    rx = logs.read("w0-rx")
    for length, lost in re.findall(r"#HOSTW0 sweep len=(\d+) lost=(\d+)", rx):
        add(f"rx: {length} B while not reading", f"lost {lost}", "w0-rx")
    for key, value in re.findall(r"#HOSTW0 rx_boundary (\w+)=(\d+)", rx):
        add(f"rx: {key}", value, "w0-rx")
    stalled = re.findall(
        r"#HOSTW0 rx len=(\d+) got=(\d+) .*?stall_ms=(\d+) host_write_us=(\d+) "
        r"host_accepted_early=(\d+)",
        rx,
    )
    if stalled:
        length, got, stall, us, early = max(stalled, key=lambda r: int(r[0]))
        add(
            "rx: largest write tried",
            f"{length} B: got {got}, host write took {int(us) // 1000} ms of a "
            f"{stall} ms stall, {early} B accepted in the first half",
            "w0-rx",
        )

    ips = logs.read("live-ips")
    for program in ("spin", "arith", "pin", "nops"):
        trials = re.findall(
            rf"#HOSTW0 ips program={program} trial=\d+ budget=\d+ insns=(\d+) "
            r"elapsed_ms=(\d+)",
            ips,
        )
        rates = [int(i) * 1000 / int(ms) for i, ms in trials if int(ms)]
        add(f"instructions/s, {program}", spread(rates), "live-ips")
        if rates and hz:
            add(
                f"cycles/instruction, {program}",
                spread([hz / r for r in rates]),
                "live-ips",
                "w0-stack",
            )

    up = logs.read("live-upload")
    by_len = {}
    for length, us in re.findall(r"#HOSTW0 upload len=(\d+) trial=\d+ us=(\d+)", up):
        by_len.setdefault(int(length), []).append(int(us) / 1000)
    for length, values in sorted(by_len.items()):
        add(f"upload {length} B, ms", spread(values), "live-upload")
    add(
        "PING round trip, ms",
        spread(
            [int(u) / 1000 for u in re.findall(r"#HOSTW0 ping trial=\d+ us=(\d+)", up)]
        ),
        "live-upload",
    )
    over = re.search(r"#HOSTW0 upload_over (.*)", up)
    add(
        "upload one byte over", over.group(1) if over else "not measured", "live-upload"
    )

    for name, label in (("w0-stack", "w0 image"), ("live-stack", "live image")):
        marks = re.findall(
            r"\b((?:loop_stack|main_stack|bench_stack|stack)_\w+=\d+)",
            logs.read(name).split("#HOSTW0 done")[0].split("\n", 1)[-1],
        )
        last = dict(m.split("=") for m in marks)
        add(
            f"stack marks after exercising, {label}",
            " ".join(f"{k}={v}" for k, v in last.items()) or "not reported",
            name,
        )

    rows += footprint_rows(run, board)
    return [
        (name + (UNRECORDED if unrecorded.intersection(sources) else ""), value)
        for name, value, sources in rows
    ]


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    flags = {a for a in argv if a.startswith("--")}
    paths = [a for a in argv if not a.startswith("--")]
    if (
        flags - {"--allow-rejected-chunks", "--allow-unrecorded-features"}
        or len(paths) != 1
    ):
        print(
            "usage: w0_summary.py <run-dir> [--allow-rejected-chunks] "
            "[--allow-unrecorded-features]",
            file=sys.stderr,
        )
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
            print(
                f"refused: {board}: a line is cut short or malformed "
                f"({type(why).__name__}: {why})",
                file=sys.stderr,
            )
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
        print(
            "refused: chunks failed their #SUM; these figures are not to be used "
            "(--allow-rejected-chunks overrides)",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
