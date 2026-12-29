"""BVM21: one board's on-board interpreters beside its BVM20 builds.

    python3 compare_interp.py <bvm20-run-dir> <bvm21-run-dir> [--out table.md]

Reads raw/<mode>-<workload>.txt from the BVM20 run (live, embedded, native,
handwritten) and raw/<interp-mode>-<workload>.txt from the BVM21 run
(mpy_bytecode, mpy_native, mpy_viper), and measures every cell with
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
* both runs recorded themselves (meta.json) as complete, from a tree with
  no uncommitted bench or crate files.

Ratios are to the ejected build ("native"), as in the BVM20 reports.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import analyze

BVM20_MODES = ["live", "embedded", "native", "handwritten"]
INTERP_MODES = ["mpy_bytecode", "mpy_native", "mpy_viper"]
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


def compare(
    bvm20: Path,
    bvm21: Path,
    features_vary: bool = False,
    images: list | None = None,
):
    """(rows, problems): one row per (workload, mode) found. `images`, if
    given, receives (cell, extra_features) for every boot line."""
    rows, boards, clocks, features = [], set(), set(), []
    problems = run_problems(bvm20) + run_problems(bvm21)
    for wl in WORKLOADS:
        for run, modes in ((bvm20, BVM20_MODES), (bvm21, INTERP_MODES)):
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
                boards.add(boot.get("board"))
                clocks.add(boot.get("cpu_hz"))
                features += [
                    (f"{mode} {wl}", analyze.extra_features(b)) for b in cell["boots"]
                ]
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
                    }
                )
    if images is not None:
        images += features
    mismatch = analyze.feature_mismatch(features)
    if mismatch and not features_vary:
        problems.append(mismatch)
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
        "| Workload | Mode | Matched | Effect region, µs: median [IQR] | Gap, cycles | × ejected |",
        "| --- | --- | --- | --- | --- | --- |",
    ]
    for r in rows:
        reg, gap = r["region_us"], r["gap_cycles"]
        region = (
            f"{reg['median']:.1f} [{reg['q1']:.1f}–{reg['q3']:.1f}]" if reg else "–"
        )
        gaps = f"{gap['median']:.0f}" if gap else "–"
        ratio = f"{r['x_native']:.2f}" if r.get("x_native") is not None else "–"
        out.append(
            f"| {r['workload']} | {r['mode']} | {r['match']}/{r['requested']} "
            f"| {region} | {gaps} | {ratio} |"
        )
    return "\n".join(out) + "\n"


def main(argv: list[str]) -> int:
    args = argv[1:]
    features_vary = False
    if "--variable" in args:
        i = args.index("--variable")
        if args[i + 1 : i + 2] != ["extra_features"]:
            print("--variable takes one value: extra_features", file=sys.stderr)
            return 2
        features_vary = True
        args = args[:i] + args[i + 2 :]
    out = None
    if "--out" in args:
        i = args.index("--out")
        out = Path(args[i + 1])
        args = args[:i] + args[i + 2 :]
    if len(args) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    images: list = []
    rows, problems = compare(Path(args[0]), Path(args[1]), features_vary, images)
    note = analyze.variable_note(images) if features_vary else None
    text = "\n".join(analyze.annotate(table(rows).split("\n"), note))
    if problems:
        text += "\nNot comparable:\n\n" + "".join(f"* {p}\n" for p in problems)
    print(text, end="")
    if out:
        out.write_text(text)
        out.with_suffix(".json").write_text(
            json.dumps(
                {"rows": rows, "problems": problems, "extra_features_variable": note},
                indent=1,
            )
            + "\n"
        )
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
