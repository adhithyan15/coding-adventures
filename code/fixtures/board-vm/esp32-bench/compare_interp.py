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
is not a per-operation cost. Ratios are to the ejected build ("native"), as
in the BVM20 reports.
"""

from __future__ import annotations

import importlib.util
import json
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

BVM20_MODES = ["live", "embedded", "native", "handwritten"]
WORKLOADS = ["mix", "toggle", "pulse"]


def run_problems(run: Path) -> list[str]:
    """Why a run's own record does not let it be compared."""
    path = run / "meta.json"
    if not path.exists():
        return [f"{run.name}: no meta.json, so not known to be complete or clean"]
    meta = json.loads(path.read_text())
    problems = []
    if (
        meta.get("status", "complete" if "finished" in meta else "unfinished")
        != "complete"
    ):
        problems.append(f"{run.name}: run status is {meta.get('status', 'unfinished')}")
    if meta.get("dirty_files_at_start", 0):
        files = ", ".join(meta.get("dirty_at_start", [])) or "not recorded"
        problems.append(f"{run.name}: made from a tree with uncommitted files: {files}")
    return problems


def interpreter_of(run: Path) -> str:
    """The interpreter a BVM21 run's record names. Records written before
    there was a second one name none: they are MicroPython's."""
    path = run / "meta.json"
    meta = json.loads(path.read_text()) if path.exists() else {}
    return meta.get("interpreter", "micropython")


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
        out.append({"build": interpreter_of(run), **meta.get("build", {})})
    return out


def compare(
    bvm20: Path,
    *bvm21: Path,
    vary: frozenset = frozenset(),
    allow_unknown: bool = False,
    images: list | None = None,
):
    """(rows, problems): one row per (workload, mode) found. `images`, if
    given, receives (what, record) for every boot line and build record."""
    rows, boards, clocks, found, cells = [], set(), set(), [], []
    problems = run_problems(bvm20)
    runs = [(bvm20, None, BVM20_MODES)]
    seen = set()
    for run in bvm21:
        problems += run_problems(run)
        interpreter = interpreter_of(run)
        if interpreter not in common.INTERPRETERS:
            problems.append(f"{run.name}: unknown interpreter {interpreter}")
        elif interpreter in seen:
            problems.append(f"{run.name}: a second run of {interpreter}")
        else:
            seen.add(interpreter)
            runs.append((run, interpreter, common.modes(interpreter)))
    for wl in WORKLOADS:
        for run, interpreter, modes in runs:
            for mode in modes:
                path = run / "raw" / f"{mode}-{wl}.txt"
                if not path.exists():
                    problems.append(f"{mode} {wl}: no traces ({path.name})")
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
                    continue
                boot = cell["boot"]
                if interpreter in common.ESPRUINO_OPT:
                    prefix = common.INTERPRETERS[interpreter][0]
                    variant = mode.removeprefix(f"{prefix}_")
                    problems += [
                        f"{mode} {wl}: {why}"
                        for why in common.espruino_boot_problems(
                            boot, variant, common.ESPRUINO_OPT[interpreter]
                        )
                    ]
                boards.add(boot.get("board"))
                clocks.add(boot.get("cpu_hz"))
                found += [(f"{mode} {wl}", b) for b in cell["boots"]]
                if interpreter is None:
                    cells.append(cell)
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
        missing = [k for k in common.BUILD_KEYS if k not in build]
        if missing:
            problems.append(f"{run.name}: build record lacks {', '.join(missing)}")
        found.append((f"{interpreter} build", build))
    if images is not None:
        images += found
    problems += analyze.image_problems(found, vary, allow_unknown)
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
                ok = native and native["region_us"] and r["region_us"]
                r["x_native"] = (
                    r["region_us"]["median"] / native["region_us"]["median"]
                    if ok
                    else None
                )
    return rows, problems


def table(rows) -> str:
    out = [
        "| Workload | Mode | Matched | Cycles per iteration: median [IQR] "
        "| Effect region, µs: median [IQR] | Gap, cycles | × ejected |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ]
    for r in rows:
        reg, gap = r["region_us"], r["gap_cycles"]
        per = r["cycles_per_iteration"]
        region = (
            f"{reg['median']:.1f} [{reg['q1']:.1f}–{reg['q3']:.1f}]" if reg else "–"
        )
        cycles = (
            f"{per['median']:,.0f} [{per['q1']:,.0f}–{per['q3']:,.0f}]" if per else "–"
        )
        gaps = f"{gap['median']:.0f}" if gap else "–"
        ratio = f"{r['x_native']:.2f}" if r.get("x_native") is not None else "–"
        out.append(
            f"| {r['workload']} | {r['mode']} | {r['match']}/{r['requested']} "
            f"| {cycles} | {region} | {gaps} | {ratio} |"
        )
    return "\n".join(out) + "\n"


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
        out.append(f"| {r['build']} | " + " | ".join(values) + " |")
    return "\n".join(out) + "\n"


def main(argv: list[str]) -> int:
    try:
        args, vary, allow_unknown = analyze.take_flags(argv[1:])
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
    runs = [Path(a) for a in args]
    rows, problems = compare(
        *runs, vary=vary, allow_unknown=allow_unknown, images=images
    )
    note = analyze.variable_note(images, vary, allow_unknown)
    made = builds(*runs)
    text = "\n".join(
        analyze.annotate((table(rows) + "\n" + build_table(made)).split("\n"), note)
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
