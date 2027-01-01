"""BVM21: one board's on-board interpreters beside its BVM20 builds.

    python3 compare_interp.py <bvm20-run-dir> <bvm21-run-dir>... [--out table.md]

Reads raw/<mode>-<workload>.txt from the BVM20 run (live, embedded, native,
handwritten) and raw/<interp-mode>-<workload>.txt from each BVM21 run, one
per interpreter (its meta.json names it: MicroPython's mpy_bytecode,
mpy_native, mpy_viper; Espruino's espruino_source, espruino_ram,
espruino_flash), and measures every cell with
analyze.analyse_cell, so a number here is defined exactly as in a BVM20
report: the median effect region (first effect start to last effect end)
over the trials that matched the oracle, and the median gap between
effects in CPU cycles.

It fails closed (exit 1, with the table still printed and every problem
listed) unless:

* every cell exists and every requested trial arrived intact and matched
  the oracle;
* every boot chunk names the same board;
* every boot chunk reports the same CPU clock: a contender run at another
  clock is not comparable, however its ratios come out;
* every Espruino boot chunk shows the radios off and the workload's code
  where its variant puts it (interp/sweep_common.py);
* every image (boot chunk and build footprint) says what flash clock and
  read mode it ran, they are all the same (--variable flash_hz / flash_mode
  to compare two on purpose), and each board's readback is what its image
  was built with; "unknown" only with --allow-unknown-flash-hz;
* every run records its build (engine, optimisation flags, ESP-IDF release);
* no two BVM21 runs are of the same interpreter;
* every run recorded themselves (meta.json) as complete, from a tree with
  no uncommitted bench or crate files.

The primary cost figure is CPU cycles per loop iteration (the effect region
over the loop's iterations): mix's gaps fall in two groups, so its median gap
is not a per-operation cost. It is given gross and net of in-hook time (t_in
to t_out of every hook). The hooks run each engine's own port code, and that
cost, common to both sides of a ratio, pulls the ratio toward 1: so engines
are compared on **net** ("x ejected, net"), with the gross ratio beside it.
Both ratios are to the ejected build ("native").

A row exists only if its run equals Board VM's, digest for digest (BVM21a,
"The check that fails closed"). For each mode and workload a SHA-256 is taken
over what the board did (workload name, trial count, and each trial's status,
result and effects, with no timestamps). It must equal the digest of the
BVM20 run's *live* cell, Board VM running the same workload, and the digest
of the oracle repeated as often. If any of a mode's three workloads does not,
none of that mode's rows is printed. The output records which Board VM run
that was, by its meta.json's SHA-256 and commit.

Also required, and listed when missing: each BVM21 run's flashed controls,
refused (the raw files are judged again here, interp/controls.py); the core
and integer width on every boot line; load_cycles from a hosted engine; and
where each image's dispatch loop runs from.
"""

from __future__ import annotations

import hashlib
import importlib.util
import json
import re
import struct
import sys
from pathlib import Path

import analyze


def _load_common():
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(
        "sweep_common", Path(__file__).resolve().parent / "interp" / "sweep_common.py"
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


common = _load_common()

DIGEST_TAG = b"BVM21a-digest-v1"
# A control's raw file, inside its run directory.
CONTROL_RAW = re.compile(r"controls/[A-Za-z0-9_][A-Za-z0-9_.-]*")


def digest(workload: str, trials: list[tuple]) -> str:
    """SHA-256 of a cell's behaviour. `trials` is one (status, kind, value,
    effects) per trial, in order; each effect is (kind, pin, argument).

    Every number is a fixed four bytes and every list is preceded by its
    length, so two different runs cannot encode to the same bytes. A number
    that is not an unsigned 32-bit one is an error, never cut to fit."""
    name = workload.encode("ascii")
    data = bytearray(DIGEST_TAG)
    data += struct.pack("<I", len(name)) + name
    data += struct.pack("<I", len(trials))
    for status, kind, value, effects in trials:
        data += struct.pack("<IIII", status, kind, value, len(effects))
        for effect in effects:
            data += struct.pack("<III", *effect)
    return hashlib.sha256(data).hexdigest()


def oracle_digest(workload: str, count: int) -> str:
    """The digest a run of `count` trials, each exactly right, has."""
    events, (kind, value) = analyze.oracle.expected(workload)
    return digest(workload, [(0, kind, value, events)] * count)


def cell_digest(path: Path, mode: str, workload: str, count: int) -> str:
    """The digest of one collect file. Raises ValueError, saying why, unless
    it holds exactly `count` intact trials of `workload`, numbered in order.
    The live firmware is one image for every workload, so its board lines may
    name the workload "any"; its results are the host's "#HOST" lines."""
    _, hostmeta, trials, _ = analyze.parse_collect(path)
    if hostmeta.get("trials") != str(count):
        raise ValueError(
            f"collected {hostmeta.get('trials', '?')} trials, the run says {count}"
        )
    if hostmeta.get("wl") != workload:
        raise ValueError(f"collected as workload {hostmeta.get('wl', '?')}")
    if len(trials) != count:
        raise ValueError(f"{len(trials)} trials in the file, {count} asked for")
    names = (workload, "any") if mode == "live" else (workload,)
    records = []
    for i, t in enumerate(trials):
        if not t["intact"]:
            raise ValueError(f"trial {i} is corrupt")
        if t["hdr"].get("wl") not in names:
            raise ValueError(f"trial {i} ran workload {t['hdr'].get('wl', '?')}")
        if t["hdr"].get("trial") != str(i):
            raise ValueError(f"trial {i} is numbered {t['hdr'].get('trial', '?')}")
        if mode == "live" and "host" not in t:
            raise ValueError(f"trial {i} has no result line from the host")
        result = t.get("host", t["hdr"])
        try:
            status, kind, value = (int(result[k]) for k in ("status", "kind", "value"))
        except (KeyError, ValueError):
            raise ValueError(f"trial {i} lacks its status or result") from None
        effects = [e[:3] for e in t["events"] if e[0] in analyze.EFFECT_KINDS]
        records.append((status, kind, value, effects))
    try:
        return digest(workload, records)
    except struct.error:
        raise ValueError("a number is not an unsigned 32-bit one") from None


# A published comparison has at least this many trials in every cell (BVM20:
# "Each timing cell is 30 trials"). Fewer is for looking at, and says so.
TRIALS_REQUIRED = 30
NOT_PUBLISHABLE = "NOT FOR PUBLICATION"


def trial_count(meta: dict) -> int:
    """meta.json's trials, or 0 if it is not a positive whole number."""
    count = meta.get("trials")
    return count if type(count) is int and count > 0 else 0


def trials_problems(run: Path, meta: dict, needed: int) -> list[str]:
    count = trial_count(meta)
    if not count:
        return [
            (
                f"{run.name}: meta.json's trials is not a positive whole number: "
                f"{meta.get('trials')!r}"
            )
        ]
    if count < needed:
        return [
            (
                f"{run.name}: {count} trials per cell, a published comparison "
                f"needs {needed}"
            )
        ]
    return []


def is_published_copy(run: Path) -> bool:
    """Whether publish_copy.py made this directory: it writes REDACTIONS.md
    and leaves the host's log and the images behind."""
    return (run / "REDACTIONS.md").is_file() and not any(
        (run / private).exists() for private in ("bench.log", "build")
    )


def read_meta(run: Path) -> dict:
    path = run / "meta.json"
    return json.loads(path.read_text()) if path.exists() else {}


def compared_run(
    bvm20: Path, not_for_publication: bool = False
) -> tuple[dict, list[str]]:
    """Which Board VM run a comparison used: its directory's name (not its
    path, which would name a person's machine), the commit its meta.json
    names, and the SHA-256 of that file and of every raw file.

    The hashes are only ever those of a published copy (publish_copy.py).
    A hash of an unredacted file, printed beside its redacted copy, would let
    a reader test guesses at what was removed (a MAC address has little
    entropy), so none is taken of any other directory."""
    path = bvm20 / "meta.json"
    if not path.exists():
        return {"run": bvm20.name}, []  # run_problems reports it
    meta = read_meta(bvm20)
    record = {"run": bvm20.name, "commit": meta.get("commit")}
    problems = []
    if not record["commit"]:
        problems.append(f"{bvm20.name}: meta.json names no commit")
    if is_published_copy(bvm20):
        record["meta_sha256"] = common.sha256(path)
        record["raw_sha256"] = {
            p.name: common.sha256(p)
            for p in sorted((bvm20 / "raw").iterdir())
            if p.is_file()
        }
    elif not not_for_publication:
        problems.append(
            f"{bvm20.name}: not a publish_copy.py copy; compare the published "
            "copy, whose hashes can be printed"
        )
    return record, problems


def control_problems(run: Path, interpreter: str, meta: dict, board: str) -> list[str]:
    """Why a run does not show that its flashed controls were refused."""
    recorded = meta.get("controls")
    recorded = recorded if isinstance(recorded, dict) else {}
    problems = []
    for name in common.controls.REQUIRED[interpreter]:
        what = f"{run.name}: control {name}"
        entry = recorded.get(name)
        if not isinstance(entry, dict):
            problems.append(f"{what}: no record that it was flashed and refused")
            continue
        raw = entry.get("raw", "")
        if not isinstance(raw, str) or not CONTROL_RAW.fullmatch(raw):
            problems.append(f"{what}: its record names no file of the run")
            continue
        path = run / raw
        if not path.is_file() or common.sha256(path) != entry.get("sha256"):
            problems.append(f"{what}: {raw} is missing or not the file recorded")
            continue
        _, _, trials, boots = analyze.parse_collect(path)
        problems += [
            f"{run.name}: {why}"
            for why in common.controls.judge(name, trials, trial_count(meta))
        ]
        if not boots or any(b.get("board") != board for b in boots):
            problems.append(f"{what}: not shown to have run on a {board}")
        # An Espruino control is uploaded like a cell, and owes the same record.
        if (
            interpreter in common.ESPRUINO_OPT
            and common.recorded_upload(meta, path.stem) is None
        ):
            problems.append(f"{what}: no record of its upload")
    return problems


BVM20_MODES = ["live", "embedded", "native", "handwritten"]
WORKLOADS = ["mix", "toggle", "pulse"]


def run_problems(run: Path) -> list[str]:
    """Why a run's own record does not let it be compared. Nothing absent is
    assumed to be well."""
    path = run / "meta.json"
    if not path.exists():
        return [f"{run.name}: no meta.json, so not known to be complete or clean"]
    meta = json.loads(path.read_text())
    problems = []
    if meta.get("status") != "complete":
        problems.append(
            f"{run.name}: run status is {meta.get('status', 'not recorded')}"
        )
    dirty = meta.get("dirty_files_at_start")
    if type(dirty) is not int:
        problems.append(f"{run.name}: meta.json records no dirty_files_at_start")
    elif dirty:
        files = ", ".join(meta.get("dirty_at_start", [])) or "not recorded"
        problems.append(f"{run.name}: made from a tree with uncommitted files: {files}")
    return problems


def interpreter_of(run: Path) -> str | None:
    """The interpreter a BVM21 run's record names, if it names one."""
    named = read_meta(run).get("interpreter")
    return named if isinstance(named, str) and named else None


def footprints(run: Path) -> dict:
    """A BVM20 run's footprints, by build ("live", "native-mix", ...)."""
    return {
        p.stem.removeprefix("footprint-"): analyze.footprint(p)
        for p in sorted((run / "raw").glob("footprint-*.txt"))
    }


def builds(bvm20: Path, *bvm21: Path) -> list[dict]:
    """One row per build compared: what it is and how it was built."""
    out = [
        {"build": f"bvm20 {name}", **foot} for name, foot in footprints(bvm20).items()
    ]
    for run in bvm21:
        path = run / "meta.json"
        meta = json.loads(path.read_text()) if path.exists() else {}
        out.append({"build": interpreter_of(run) or "unknown", **meta.get("build", {})})
    return out


def compare(
    bvm20: Path,
    *bvm21: Path,
    vary: frozenset = frozenset(),
    allow_unknown: bool = False,
    images: list | None = None,
    record: dict | None = None,
    not_for_publication: bool = False,
    trials_required: int = TRIALS_REQUIRED,
):
    """(rows, problems): one row per (workload, mode) found, except the modes
    whose digests do not all match. `images`, if given, receives (what,
    record) for every boot line and build record; `record`, the Board VM run
    compared with. `not_for_publication` admits fewer than TRIALS_REQUIRED
    trials and an unpublished Board VM run, and marks every row.
    `trials_required` is for tests, whose made-up runs are short."""
    needed = 1 if not_for_publication else trials_required
    rows, boards, clocks, found, cells = [], set(), set(), [], []
    problems = run_problems(bvm20)
    problems += trials_problems(bvm20, read_meta(bvm20), needed)
    compared, why = compared_run(bvm20, not_for_publication)
    problems += why
    if record is not None:
        record.update(compared)
    runs = [(bvm20, None, BVM20_MODES)]
    seen = set()
    for run in bvm21:
        problems += run_problems(run)
        interpreter = interpreter_of(run)
        meta = read_meta(run)
        if meta:
            problems += trials_problems(run, meta, needed)
            if not meta.get("commit"):
                problems.append(f"{run.name}: meta.json names no commit")
        if interpreter is None:
            problems.append(f"{run.name}: meta.json names no interpreter")
        elif interpreter not in common.INTERPRETERS:
            problems.append(f"{run.name}: unknown interpreter {interpreter}")
        elif interpreter in seen:
            problems.append(f"{run.name}: a second run of {interpreter}")
        else:
            seen.add(interpreter)
            runs.append((run, interpreter, common.modes(interpreter)))
    # Board VM's own live digest of each workload, what every other is held to.
    live, live_count = {}, trial_count(read_meta(bvm20))
    withheld = set()
    for wl in WORKLOADS:
        try:
            if live_count < needed:
                raise ValueError(f"Board VM's run has too few trials: {live_count}")
            live[wl] = cell_digest(
                bvm20 / "raw" / f"live-{wl}.txt", "live", wl, live_count
            )
            if live[wl] != oracle_digest(wl, live_count):
                problems.append(
                    f"live {wl}: Board VM's digest is not the oracle's; "
                    "no row can be admitted"
                )
                del live[wl]
        except OSError:
            problems.append(f"live {wl}: no Board VM run to compare with")
        except ValueError as e:
            problems.append(f"live {wl}: {e}")
    for wl in WORKLOADS:
        for run, interpreter, modes in runs:
            meta = read_meta(run)
            feet_here = footprints(run) if interpreter is None else {}
            for mode in modes:
                path = run / "raw" / f"{mode}-{wl}.txt"
                if not path.exists():
                    problems.append(f"{mode} {wl}: no traces ({path.name})")
                    withheld.add(mode)
                    continue
                try:
                    cell = analyze.analyse_cell(path, mode, wl)
                except SystemExit as e:  # analyse_cell refuses a file it cannot time
                    # Its message names the file by the path it was given,
                    # which may be absolute; reports name it by run and file.
                    why = str(e).replace(
                        str(path), f"{path.parent.parent.name}/raw/{path.name}"
                    )
                    problems.append(f"{mode} {wl}: {why}")
                    withheld.add(mode)
                    continue
                count = trial_count(meta)
                try:
                    if count < needed:
                        raise ValueError(f"too few trials: {count}")
                    mine = cell_digest(path, mode, wl, count)
                    want = oracle_digest(wl, count)
                    if not (mine == want and mine == live.get(wl)):
                        raise ValueError(
                            "digest differs from the oracle's or Board VM's"
                        )
                except ValueError as e:
                    problems.append(f"{mode} {wl}: {e}")
                    withheld.add(mode)
                boot = cell["boot"]
                # What a run must carry depends on its board (BOARD_BUILD_KEYS),
                # which the run names itself; its cells must agree.
                if interpreter is not None and boot.get("board") != meta.get("board"):
                    problems.append(
                        f"{mode} {wl}: its boot chunk is not from the board the "
                        "run names"
                    )
                    withheld.add(mode)
                # One collection is one boot. A second chunk means the board
                # restarted, or files were joined: which one the trials ran
                # under is then not known.
                if len(cell["boots"]) != 1:
                    problems.append(
                        f"{mode} {wl}: {len(cell['boots'])} boot chunks, not one"
                    )
                    withheld.add(mode)
                if interpreter in common.ESPRUINO_OPT:
                    prefix = common.INTERPRETERS[interpreter][0]
                    variant = mode.removeprefix(f"{prefix}_")
                    problems += [
                        f"{mode} {wl}: {why}"
                        for why in common.espruino_boot_problems(
                            boot, variant, common.ESPRUINO_OPT[interpreter]
                        )
                    ]
                for line in cell["boots"]:
                    problems += [
                        f"{mode} {wl}: {why}"
                        for why in common.gate_problems(
                            interpreter, line.get("board"), line
                        )
                    ]
                if interpreter in common.HOSTED and cell["load_cycles"] is None:
                    problems.append(f"{mode} {wl}: no intact load_cycles fact")
                cost = None
                if interpreter in common.ESPRUINO_OPT:
                    cost = common.recorded_upload(meta, f"{mode}-{wl}")
                    if cost is None:
                        problems.append(f"{mode} {wl}: no record of its upload")
                        withheld.add(mode)
                placed = (
                    feet_here.get(analyze.footprint_key(mode, wl), {})
                    if interpreter is None
                    else meta.get("build") or {}
                ).get("dispatch_region")
                if not placed:
                    problems.append(f"{mode} {wl}: no dispatch placement recorded")
                elif placed not in common.DISPATCH_REGIONS or (
                    placed == "none" and mode not in common.NO_DISPATCH_MODES
                ):
                    problems.append(f"{mode} {wl}: dispatch_region={placed}")
                boards.add(boot.get("board"))
                clocks.add(boot.get("cpu_hz"))
                found += [(f"{mode} {wl}", b) for b in cell["boots"]]
                if interpreter is None:
                    cells.append(cell)
                else:
                    # Held to the run's own build record, so it holds even
                    # when the field is the declared variable.
                    problems += analyze.readback_problems(
                        f"{mode} {wl}", meta.get("build") or {}, cell["boots"]
                    )
                bad = cell["requested"] - cell["match"]
                if bad:
                    problems.append(
                        f"{mode} {wl}: {cell['match']} of {cell['requested']} trials "
                        "arrived intact and matched the oracle"
                    )
                rows.append(
                    {
                        "workload": wl,
                        "mode": mode,
                        "match": cell["match"],
                        "requested": cell["requested"],
                        "region_us": cell["effect_region_us"],
                        "gap_cycles": cell["median_gap_cycles"],
                        "iterations": cell["iterations"],
                        "cycles_per_iteration": cell["cycles_per_iteration"],
                        "cycles_per_iteration_net": cell["cycles_per_iteration_net"],
                        "core": boot.get("core"),
                        "dispatch": placed,
                        "call_us": cell["call_us"],
                        "load_cycles": cell["load_cycles"],
                        "upload": cost,
                    }
                )
    feet = footprints(bvm20)
    for mode in BVM20_MODES:
        for wl in WORKLOADS:
            key = analyze.footprint_key(mode, wl)
            if key not in feet:
                problems.append(f"{bvm20.name}: no footprint for {key}")
    found += [(f"footprint {k}", f) for k, f in feet.items()]
    problems += analyze.flash_readback_problems(cells, feet)
    for run, interpreter, _ in runs[1:]:
        path = run / "meta.json"
        meta = json.loads(path.read_text()) if path.exists() else {}
        build = meta.get("build")
        if not build:
            problems.append(f"{run.name}: no build record (flags, IDF, flash clock)")
            continue
        board = meta.get("board")
        if not isinstance(board, str) or not board:
            problems.append(f"{run.name}: meta.json names no board")
            continue
        problems += [
            f"{run.name}: build record {why}"
            for why in common.build_problems(build, interpreter, board)
        ]
        found.append((f"{interpreter} build", build))
    for run, interpreter, _ in runs[1:]:
        board = next(iter(boards)) if len(boards) == 1 else None
        problems += control_problems(run, interpreter, read_meta(run), board)
    rows = [r for r in rows if r["mode"] not in withheld]
    if not_for_publication:
        for r in rows:
            r["not_for_publication"] = True
    for mode in sorted(withheld):
        problems.append(f"{mode}: rows withheld")
    if images is not None:
        images += found
    problems += analyze.image_problems(
        found, vary, allow_unknown, board="pico" if "pico" in boards else None
    )
    if len(boards) > 1:
        problems.append(
            f"the cells come from different boards: {sorted(map(str, boards))}"
        )
    if len(clocks) > 1:
        problems.append(
            f"the cells ran at different clocks: {sorted(map(str, clocks))}"
        )
    for wl in WORKLOADS:
        native = next(
            (r for r in rows if r["workload"] == wl and r["mode"] == "native"), None
        )
        for r in rows:
            if r["workload"] == wl:
                for name, key in (
                    ("x_native_net", "cycles_per_iteration_net"),
                    ("x_native", "cycles_per_iteration"),
                ):
                    ok = native and native[key] and r[key]
                    r[name] = (
                        r[key]["median"] / native[key]["median"]
                        if ok and native[key]["median"]
                        else None
                    )
    return rows, problems


def labelled(row: dict, first_cell: str) -> str:
    """A table row's first cell, saying if the row may not be published."""
    mark = f" ({NOT_PUBLISHABLE})" if row.get("not_for_publication") else ""
    return first_cell + mark


# Marks a main-table row whose upload was not clean. The cell is not tainted:
# what ran was checked byte for byte against the host's files.
RETRIED = "†"


def retried(row: dict) -> bool:
    cost = row.get("upload")
    return bool(cost) and (cost["attempts"] > 1 or cost["restarts"] > 0)


def table(rows) -> str:
    out = [
        (
            "| Workload | Mode | Matched | Cycles per iteration, net: median [IQR] "
            "| Cycles per iteration, gross | Effect region, µs: median [IQR] "
            "| Gap, cycles | × ejected, net | × ejected, gross "
            "| Core | Dispatch loop in | Call region, µs: median (n) | Load, cycles |"
        ),
        "|" + " --- |" * 13,
    ]

    def cycles(s: dict) -> str:
        return f"{s['median']:,.0f} [{s['q1']:,.0f}–{s['q3']:,.0f}]" if s else "–"

    def times(value: float | None) -> str:
        return f"{value:.2f}" if value is not None else "–"

    for r in rows:
        reg, gap = r["region_us"], r["gap_cycles"]
        region = (
            f"{reg['median']:.1f} [{reg['q1']:.1f}–{reg['q3']:.1f}]" if reg else "–"
        )
        gaps = f"{gap['median']:.0f}" if gap else "–"
        call = r.get("call_us")
        called = f"{call['median']:.1f} ({call['n']})" if call else "–"
        load = r.get("load_cycles")
        loaded = f"{load:,}" if load is not None else "–"
        out.append(
            f"| {labelled(r, r['workload'])}{f' {RETRIED}' if retried(r) else ''} "
            f"| {r['mode']} "
            f"| {r['match']}/{r['requested']} "
            f"| {cycles(r['cycles_per_iteration_net'])} "
            f"| {cycles(r['cycles_per_iteration'])} | {region} | {gaps} "
            f"| {times(r.get('x_native_net'))} | {times(r.get('x_native'))} "
            f"| {r.get('core') or '–'} | {r.get('dispatch') or '–'} "
            f"| {called} | {loaded} |"
        )
    if any(r.get("load_cycles") is not None for r in rows):
        out.append(
            "\nA hosted engine is created and loaded inside its first trial, so "
            "its call region leaves trial 1 out (one trial fewer)."
        )
    if any(retried(r) for r in rows):
        out.append(
            f"\n{RETRIED} Uploading this cell took more than one attempt, or the "
            "board restarted during it (see the upload table)."
        )
    return "\n".join(out) + "\n"


def upload_table(rows: list[dict]) -> str:
    """What uploading each Espruino cell took: input lost on the way in, or a
    board that restarted, costs another attempt."""
    out = [
        "| Espruino cell | Upload attempts | Ended by a restart |",
        "| --- | --- | --- |",
    ]
    for r in rows:
        if r.get("upload"):
            first = labelled(r, f"{r['mode']} {r['workload']}")
            cost = r["upload"]
            out.append(f"| {first} | {cost['attempts']} | {cost['restarts']} |")
    return "\n".join(out) + "\n" if len(out) > 2 else ""


def build_table(rows: list[dict]) -> str:
    """How each build compared was made: the build-flags row."""
    out = [
        "| Build | Optimisation flags | ESP-IDF | flash_hz | flash_mode |",
        "| --- | --- | --- | --- | --- |",
    ]
    for r in rows:
        values = [
            r.get(k, "–")
            for k in ("opt_flags", "idf_version", "flash_hz", "flash_mode")
        ]
        first = labelled(r, r["build"])
        out.append(f"| {first} | " + " | ".join(values) + " |")
    return "\n".join(out) + "\n"


def main(argv: list[str], trials_required: int = TRIALS_REQUIRED) -> int:
    draft = "--not-for-publication" in argv[1:]
    try:
        args, vary, allow_unknown = analyze.take_flags(
            [a for a in argv[1:] if a != "--not-for-publication"]
        )
    except ValueError as e:
        print(e, file=sys.stderr)
        return 2
    out = None
    if "--out" in args:
        i = args.index("--out")
        out = Path(args[i + 1])
        args = args[:i] + args[i + 2 :]
    if len(args) < 2:
        print(__doc__, file=sys.stderr)
        return 2
    images: list = []
    compared: dict = {}
    runs = [Path(a) for a in args]
    rows, problems = compare(
        *runs,
        vary=vary,
        allow_unknown=allow_unknown,
        images=images,
        record=compared,
        not_for_publication=draft,
        trials_required=trials_required,
    )
    note = analyze.variable_note(images, vary, allow_unknown)
    made = builds(*runs)
    if draft:
        for r in made:
            r["not_for_publication"] = True
    text = "\n".join(
        analyze.annotate(
            "\n".join(
                t for t in (table(rows), build_table(made), upload_table(rows)) if t
            ).split("\n"),
            note,
        )
    )
    text += (
        f"\nBoard VM run compared with: {compared.get('run')}, meta.json SHA-256 "
        f"{compared.get('meta_sha256', 'none')}, commit "
        f"{compared.get('commit') or 'none'}.\n"
    )
    if compared.get("raw_sha256"):
        text += "\nIts raw files, SHA-256:\n\n" + "".join(
            f"* `{name}` {digest}\n" for name, digest in compared["raw_sha256"].items()
        )
    if problems:
        text += "\nNot comparable:\n\n" + "".join(f"* {p}\n" for p in problems)
    print(text, end="")
    if out:
        out.write_text(text)
        out.with_suffix(".json").write_text(
            json.dumps(
                {
                    "rows": rows,
                    "builds": made,
                    "compared_with": compared,
                    "problems": problems,
                    "declared_variables": note,
                },
                indent=1,
            )
            + "\n"
        )
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
