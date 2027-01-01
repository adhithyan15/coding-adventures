"""Turn a bench.py run directory into the BVM20 results.

    python3 analyze.py <run-dir> [<out.md>]
    python3 analyze.py --peripheral-tex <out.tex> [--sensor <trace>] [--logic <report.json>]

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

Cycles per loop iteration are the effect region, in CPU cycles, divided by the
number of times the workload's loop runs (oracle.iterations). It is the
primary cost figure for mix: mix alternates a read and a write, so its gaps
fall in two groups (read to write is the arithmetic, write to read the loop),
and the median of the pooled set lands on one group or between them. It is not
the cost of an operation.

Every image says, on its boot line, the flash clock and read mode it is
running (flash_hz=, flash_mode=, read back from the controller) and its build
footprint says what it was configured for. Images that differ are not
compared, unless that difference is declared (--variable flash_hz); an image
that says nothing is never compared; and "unknown" (a board with no flash
controller to read) only with --allow-unknown-flash-hz.
"""

from __future__ import annotations

import importlib.util
import json
import statistics
import sys
from itertools import pairwise
from pathlib import Path


def _sibling(name: str):
    """A module beside this one, loaded by its path, so that this file can be
    loaded the same way (the sweeps do) with no change to the import path."""
    spec = importlib.util.spec_from_file_location(
        name, Path(__file__).resolve().parent / f"{name}.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


oracle = _sibling("oracle")
printable = _sibling("board_text").printable

MODES = ["live", "embedded", "native", "handwritten"]
WORKLOADS = ["mix", "toggle", "pulse"]
EFFECT_KINDS = {1, 2, 3, 4, 5}


def fields(line: str) -> dict[str, str]:
    """The key=value words of a line, keys and values escaped (board_text):
    this is where board text is parsed, and these values get printed."""
    return {
        printable(k): printable(v)
        for k, v in (p.split("=", 1) for p in line.split()[1:] if "=" in p)
    }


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


def parse_facts(path: Path) -> list[dict[str, str]]:
    """The fields of every "#BVMFACTS" chunk whose own sum verifies: what a
    hosted build reports after its trials (load_cycles). A damaged chunk is
    not used, as a damaged boot chunk is not."""
    facts, pending = [], None
    chunk = bytearray()
    for raw in path.read_bytes().split(b"\n")[:-1]:
        line = raw.decode("latin-1")
        if line.startswith("#HOST"):
            continue
        if line.startswith("#SUM "):
            if (
                pending is not None
                and is_number(line[5:])
                and int(line[5:]) == fnv1a(bytes(chunk))
            ):
                facts.append(pending)
            pending = None
            chunk.clear()
            continue
        chunk += raw + b"\n"
        if line.startswith("#BVMFACTS "):
            pending = fields(line)
    return facts


def load_cycles(path: Path) -> int | None:
    """The load_cycles of a collect file's last intact facts chunk."""
    for facts in reversed(parse_facts(path)):
        value = facts.get("load_cycles", "")
        return int(value) if is_number(value) else None
    return None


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


def embedded_fast(record: dict) -> bool:
    return "embedded-fast" in extra_features(record).split(",")


def value_mismatch(field: str, labelled: list[tuple[str, str]]) -> str | None:
    """A refusal if the images do not all have the same `field`.

    `labelled` is (what, value). Images that differ are different firmware, or
    run their flash differently, so their figures are compared only when that
    difference is the thing being measured (`--variable <field>`).
    """
    by: dict[str, list[str]] = {}
    for what, value in labelled:
        by.setdefault(value, []).append(what)
    if len(by) < 2:
        return None
    detail = "; ".join(
        f"{value}: {', '.join(sorted(set(what)))}"
        for value, what in sorted(by.items())
    )
    return f"images differ in {field} ({detail}); not comparable"


# The fields a comparison may declare as its variable.
VARIABLES = ("extra_features", "flash_hz", "flash_mode")
# The XIP controller's three registers on a Pico's boot line.
# The Pico's registers that decide how flash is read and cached.
XIP_REGISTERS = ("ssi_baudr", "ssi_ctrlr0", "ssi_spi_ctrlr0", "xip_ctrl")
FLASH_FIELDS = ("flash_hz", "flash_mode")
ALLOW_UNKNOWN = "--allow-unknown-flash-hz"


def flash_value_ok(field: str, value: str) -> bool:
    """Board-sent text: a flash_hz is "unknown", "n/a" or a clock in Hz that
    is not zero; a flash_mode is "n/a" or a short word ("qio", "unknown").

    "n/a" says the board has no such setting (code in internal flash). It
    equals "n/a" and nothing else, and needs no flag."""
    if value == "n/a":
        return True
    if field == "flash_hz":
        return value == "unknown" or (is_number(value) and int(value) > 0)
    return 0 < len(value) <= 8 and value.isascii() and value.isalnum()


def image_problems(
    images: list[tuple[str, dict]],
    vary: frozenset = frozenset(),
    allow_unknown: bool = False,
    board: str | None = None,
) -> list[str]:
    """Everything that keeps a set of images from being compared.

    `images` is (what, record): a boot line's or a footprint's fields. In
    order: extra_features (absent means "none", see extra_features), then
    each flash field, which every record must carry. A missing or unreadable
    flash field is refused whatever was declared: a declared variable says
    the images differ, not that nobody knows what they ran.
    """
    problems = []
    if "extra_features" not in vary:
        mismatch = value_mismatch(
            "extra_features", [(w, extra_features(r)) for w, r in images]
        )
        if mismatch:
            problems.append(mismatch)
    for field in FLASH_FIELDS:
        missing = sorted({w for w, r in images if field not in r})
        if missing:
            problems.append(
                f"no {field} recorded ({', '.join(missing)}); not comparable"
            )
        bad = sorted(
            {w for w, r in images if field in r and not flash_value_ok(field, r[field])}
        )
        if bad:
            problems.append(f"unreadable {field} ({', '.join(bad)}); not comparable")
        present = [(w, r[field]) for w, r in images if field in r]
        if field not in vary:
            mismatch = value_mismatch(field, present)
            if mismatch:
                problems.append(mismatch)
        unknown = sorted({w for w, v in present if v == "unknown"})
        if unknown and not allow_unknown:
            problems.append(
                f"{field}=unknown ({', '.join(unknown)}): pass {ALLOW_UNKNOWN} "
                "to compare unknown with unknown"
            )
    return (
        problems + ssi_problems(images, board) + boot2_problems(images, board)
    )


def ssi_problems(images: list[tuple[str, dict]], board: str | None) -> list[str]:
    """On a Pico, every boot line must carry XIP_REGISTERS and they must all
    be equal: they, not the second stage's bytes, decide how flash is read and
    whether it is cached (BVM21a). Boot lines are the records with a CPU
    clock, and with none there is nothing to hold equal, so that is refused
    too. Nothing may be declared away: a difference is a different machine.
    """
    if board != "pico":
        return []
    problems = []
    boots = [(w, r) for w, r in images if "cpu_hz" in r]
    if not boots:
        return ["no boot record with the Pico's XIP registers; not comparable"]
    for field in XIP_REGISTERS:
        missing = sorted({w for w, r in boots if field not in r})
        if missing:
            problems.append(
                f"no {field} on the boot line ({', '.join(missing)}); not comparable"
            )
        bad = sorted(
            {w for w, r in boots if field in r and not is_number(r[field])}
        )
        if bad:
            problems.append(f"unreadable {field} ({', '.join(bad)}); not comparable")
        mismatch = value_mismatch(
            field, [(w, r[field]) for w, r in boots if field in r]
        )
        if mismatch:
            problems.append(mismatch)
    return problems


def boot2_problems(images: list[tuple[str, dict]], board: str | None) -> list[str]:
    """RP2040 build records must say which second stage they booted with: the
    SHA-256 of the image's first 256 bytes. It is recorded, not compared
    (Board VM's Rust port and pico-sdk bring their own blocks, which may
    program the flash identically; ssi_problems gates what they leave behind).
    Boot lines cannot carry it (they are the records with a CPU clock)."""
    builds_ = [
        (w, r) for w, r in images if "cpu_hz" not in r and "cpu_mhz" not in r
    ]
    have = [
        (w, r["flash_boot2_sha256"]) for w, r in builds_ if "flash_boot2_sha256" in r
    ]
    problems = []
    missing = sorted(
        {
            w
            for w, r in builds_
            if "flash_boot2_sha256" not in r
            and (board == "pico" or "flash_boot2" in r)
        }
    )
    if missing:
        problems.append(
            f"no flash_boot2_sha256 recorded ({', '.join(missing)}); not comparable"
        )
    bad = sorted(
        {w for w, v in have if len(v) != 64 or v.strip("0123456789abcdef")}
    )
    if bad:
        problems.append(
            f"unreadable flash_boot2_sha256 ({', '.join(bad)}); not comparable"
        )
    return problems


def variable_note(
    images: list[tuple[str, dict]],
    vary: frozenset,
    allow_unknown: bool = False,
) -> str | None:
    """The line every output carries when a variable was declared, or unknown
    flash clocks were accepted: what each run or image has. None if neither."""
    parts = []
    for field in VARIABLES:
        if field not in vary:
            continue
        by: dict[str, set[str]] = {}
        for what, record in images:
            value = (
                extra_features(record)
                if field == "extra_features"
                else record.get(field, "not recorded")
            )
            by.setdefault(what, set()).add(value)
        named = "; ".join(
            f"{what}: {' and '.join(sorted(v))}" for what, v in by.items()
        )
        parts.append(
            f"Declared variable {field} (images differ by design or may): "
            f"{named or 'no images'}."
        )
    if allow_unknown:
        parts.append(
            f"Unknown flash clocks accepted ({ALLOW_UNKNOWN}): they are not "
            "known to be the same."
        )
    return " ".join(parts) or None


def take_flags(args: list[str]) -> tuple[list[str], frozenset, bool]:
    """(the other arguments, declared variables, unknown flash allowed).

    "--variable <field>" may be given once per field; anything else after it
    is an error, raised as ValueError.
    """
    rest, vary, allow_unknown, i = [], set(), False, 0
    while i < len(args):
        if args[i] == "--variable":
            value = args[i + 1] if i + 1 < len(args) else None
            if value not in VARIABLES:
                raise ValueError(f"--variable takes one of: {', '.join(VARIABLES)}")
            vary.add(value)
            i += 2
            continue
        if args[i] == ALLOW_UNKNOWN:
            allow_unknown = True
        else:
            rest.append(args[i])
        i += 1
    return rest, frozenset(vary), allow_unknown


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


def run_images(cells: list, feet: dict | None) -> list[tuple[str, dict]]:
    """(image, record) for every boot line and footprint of a run."""
    return [
        (f"{c['mode']} {c['workload']}", b) for c in cells for b in c["boots"]
    ] + [(f"footprint {k}", f) for k, f in (feet or {}).items()]


def footprint_key(mode: str, wl: str) -> str:
    """Which footprint describes a cell's image: one live image serves every
    workload, the other modes build one per workload."""
    return "live" if mode == "live" else f"{mode}-{wl}"


def readback_problems(what: str, built: dict, boots: list) -> list[str]:
    """Where a board read back something else than its build record says."""
    problems = [
        f"{what}: the image was built with {field}={built[field]} but the board "
        f"reads {boot[field]}"
        for field in FLASH_FIELDS
        for boot in boots
        if field in built and field in boot and built[field] != boot[field]
    ]
    for boot in boots:
        if embedded_fast(built) != embedded_fast(boot):
            problems.append(
                f"{what}: the image was built with extra_features={extra_features(built)} "
                f"but the board reports {extra_features(boot)}"
            )
    return sorted(set(problems), key=problems.index)


def flash_readback_problems(cells: list, feet: dict) -> list[str]:
    """Where a board's readback is not what its image was built for. Checked
    image by image, so it holds even when flash_hz is the declared variable.
    A cell whose image left no footprint is refused: nothing says what it was
    built with. (A field missing on either side is image_problems'.)"""
    problems = []
    for c in cells:
        what = f"{c['mode']} {c['workload']}"
        key = footprint_key(c["mode"], c["workload"])
        if key not in feet:
            problems.append(f"{what}: no footprint ({key}); not comparable")
            continue
        boots = c.get("boots") or [c.get("boot", {})]
        problems += readback_problems(what, feet[key], boots)
    return problems


def analyse_cell(
    path: Path,
    mode: str,
    wl: str,
    require_sums: bool = True,
    iterations: int | None = None,
    hosted: bool | None = None,
):
    """One cell's measures. `hosted` says the engine is created and the
    program loaded inside the first trial (BVM21a), so its call region is
    left out of the call figures (n = one fewer). None reads it from the
    file: only a hosted build sends a "#BVMFACTS" chunk."""
    boot, meta, trials, boots = parse_collect(path, require_sums)
    if boot is None:
        raise SystemExit(f"{path}: no intact #BVMBOOT chunk, so no clock to time it by")
    # Cycles per microsecond, from the clock the board reports at boot.
    mhz = int(boot["cpu_hz"]) / 1e6 if "cpu_hz" in boot else int(boot["cpu_mhz"])
    if hosted is None:
        hosted = b"\n#BVMFACTS " in path.read_bytes()
    want_events, want_ret = oracle.expected(wl)
    if iterations is None:
        iterations = oracle.iterations(wl)
    per_iter, per_iter_net = [], []
    good, bad, calls, regions, gaps, hosts, wakes = 0, [], [], [], [], [], []
    calls_net, regions_net = [], []
    corrupt = [i for i, t in enumerate(trials) if not t["intact"]]
    # How many trials were asked for comes from the host's own line, never
    # from how many turned up: a cut-off file would then count as complete.
    asked = meta.get("trials", "")
    if not is_number(asked) or int(asked) <= 0:
        raise SystemExit(f"{path}: no number of trials asked for (#HOSTMETA trials=)")
    requested = int(asked)
    require_fast = any(embedded_fast(boot) for boot in boots)
    for i, t in enumerate(trials):
        if not t["intact"]:
            continue  # counted under "corrupt", never as a match or mismatch
        effects = [e for e in t["events"] if e[0] in EFFECT_KINDS]
        src = t.get("host", t["hdr"])
        ret = (int(src["kind"]), int(src["value"]))
        status = int(src["status"])
        overflow = int(t["hdr"].get("overflow", 0))
        got = [e[:3] for e in effects]
        ran_in = t["hdr"].get("ran_in")
        if (
            got != want_events
            or ret != want_ret
            or status != 0
            or overflow
            or (require_fast and ran_in != "fast")
        ):
            bad.append(
                {
                    "trial": i,
                    "status": status,
                    "ret": ret,
                    "events": len(got),
                    **({"ran_in": ran_in} if require_fast else {}),
                    "first_diff": next(
                        (j for j, (a, b) in enumerate(zip(got, want_events)) if a != b),
                        None,
                    ),
                }
            )
            continue
        good += 1
        call = int(t["hdr"]["call"])
        if not (hosted and i == 0):
            calls.append(call / mhz)
            calls_net.append((call - in_hook_cycles(t["events"])) / mhz)
        start, end = effects[0][3], effects[-1][4]
        region = cyc(start, end)
        net = region - in_hook_cycles(t["events"], start, end)
        regions.append(region / mhz)
        regions_net.append(net / mhz)
        per_iter.append(region / iterations)
        per_iter_net.append(net / iterations)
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
        "iterations": iterations,
        "cycles_per_iteration": summarize(per_iter),
        "cycles_per_iteration_net": summarize(per_iter_net),
        "host_round_trip_us": summarize(hosts),
        "transition_gap_us": summarize(wakes),
        "load_cycles": load_cycles(path),
        "boot": boot,
        "boots": boots,
    }


# Footprint values that are text, kept as they are.
TEXT_KEYS = (
    "extra_features",
    "engine",
    "opt_flags",
    "flash_clkdiv",
    "flash_boot2",
    "flash_boot2_sha256",
    "dispatch_symbol",
    "dispatch_address",
    "dispatch_section",
    "dispatch_region",
    "fast_dispatch_symbol",
    "fast_dispatch_address",
    "fast_dispatch_section",
    "fast_dispatch_region",
    "managed_components",
    "idf_version",
    "flash_hz",
    "flash_mode",
)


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
            if key in TEXT_KEYS:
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
    vary: frozenset = frozenset(),
    allow_unknown: bool = False,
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
        # Nothing absent is assumed to be well ("finished" says nothing
        # about success).
        status = meta.get("status", "not recorded")
        if status != "complete":
            problems.append(
                f"run status is {status}: {meta.get('failure', 'no reason recorded')}"
            )
        dirty = meta.get("dirty_files_at_start")
        if type(dirty) is not int:
            problems.append("meta.json records no dirty_files_at_start")
        elif dirty:
            files = ", ".join(meta.get("dirty_at_start", [])) or "not recorded"
            problems.append(
                f"built from a tree with {dirty} uncommitted file(s): {files}"
            )
    boards = {b.get("board") for c in cells for b in c["boots"]}
    problems += image_problems(
        run_images(cells, feet),
        vary,
        allow_unknown,
        board="pico" if "pico" in boards else None,
    )
    problems += flash_readback_problems(cells, feet or {})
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
                    f"{m} {w}: {len(c['mismatch'])} trial(s) failed the oracle or route check"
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


def write_peripheral_tex(args: list[str]) -> int:
    import argparse

    from check_sensor import check

    parser = argparse.ArgumentParser(description="Export verified peripheral counts as LaTeX macros")
    parser.add_argument("output", type=Path)
    parser.add_argument("--sensor", action="append", type=Path, default=[])
    parser.add_argument("--logic", action="append", type=Path, default=[])
    options = parser.parse_args(args)
    labels = {"esp32": "ESP32", "pico": "Pico", "uno_r4": "Uno R4"}

    def totals(paths, read, count):
        values = {}
        resolved = [path.resolve() for path in paths]
        if len(set(resolved)) != len(resolved):
            raise ValueError("the same evidence path was supplied twice")
        for path in resolved:
            row = read(path)
            board, number = row.get("board"), row.get(count)
            if board not in labels or type(number) is not int or number <= 0:
                raise ValueError(f"{path}: expected a verified board and positive trial count")
            values[board] = values.get(board, 0) + number
        return values

    def logic_result(path):
        row = json.loads(path.read_text())
        if (row.get("match") is not True or row.get("workload") != "pulse"
                or not row.get("capture_sha256") or not row.get("trace_sha256")):
            raise ValueError(f"{path}: expected a verified pulse alignment receipt")
        return row

    def format_counts(values, unit):
        return ", ".join(f"{labels[board]} ({count} {unit})" for board, count in values.items()) or "Not measured"

    try:
        sensors = totals(options.sensor, check, "verified_conversions")
        alignments = totals(options.logic, logic_result, "edges")
        options.output.write_text(
            "% Generated by analyze.py --peripheral-tex. No raw filenames or serial identifiers.\n"
            f"\\newcommand{{\\HardwareSensorStatus}}{{{format_counts(sensors, 'conversions')}}}\n"
            f"\\newcommand{{\\LogicAnalyzerStatus}}{{{format_counts(alignments, 'edges')}}}\n"
        )
    except (OSError, ValueError) as error:
        parser.error(str(error))
    return 0


def main() -> int:
    args = sys.argv[1:]
    if args and args[0] == "--peripheral-tex":
        return write_peripheral_tex(args[1:])
    # The pilot run predates chunk sums; reading it needs this flag, and the
    # report then says its trials were not integrity-checked.
    require_sums = "--legacy-unchecked" not in args
    args = [a for a in args if a != "--legacy-unchecked"]
    # Say so when a difference between images is what the run measures.
    try:
        args, vary, allow_unknown = take_flags(args)
    except ValueError as e:
        raise SystemExit(str(e)) from None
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
    problems = run_problems(run, cells, iters, feet, vary, allow_unknown)
    note = variable_note(run_images(cells, feet), vary, allow_unknown)
    result = {
        "declared_variables": note,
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
        "## CPU cycles per loop iteration (effect region / iterations)",
        "",
        "The primary figure for mix, whose gaps fall in two groups. Iterations: "
        + ", ".join(f"{w} {oracle.iterations(w)}" for w in WORKLOADS)
        + ". pulse's iterations are mostly sleep.",
        "",
        "| Workload | " + " | ".join(f"{m} | {m} net" for m in MODES) + " |",
        "| --- |" + " --- |" * (2 * len(MODES)),
    ]
    for w in WORKLOADS:
        md.append(
            f"| {w} | "
            + " | ".join(
                f"{fmt(by[(m, w)]['cycles_per_iteration'], 0)} | "
                f"{fmt(by[(m, w)]['cycles_per_iteration_net'], 0)}"
                if (m, w) in by
                else "- | -"
                for m in MODES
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
    md += [
        "",
        "## Flash clock and build flags",
        "",
        (
            "Flash clock and read mode as the board read them back; flags and IDF "
            "as the build recorded them."
        ),
        "",
        "| Build | flash_hz | flash_mode | Optimisation flags | ESP-IDF |",
        "| --- | --- | --- | --- | --- |",
    ]
    for k, f in feet.items():
        boot = next(
            (
                c["boot"]
                for c in cells
                if footprint_key(c["mode"], c["workload"]) == k
            ),
            {},
        )
        md.append(
            f"| {k} | {boot.get('flash_hz', '-')} | {boot.get('flash_mode', '-')} | "
            f"{f.get('opt_flags', '-')} | {f.get('idf_version', '-')} |"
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
