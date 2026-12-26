#!/usr/bin/env python3
"""Check the table of machine-code targets and their simulators (LANG109 NJ22).

LANG109 (the native JIT tier spec) is pending in its own spec PR; until that
merges, the NJ rule numbers cited here are not yet in ``code/specs``.

The rule being enforced is "no simulator, no codegen": generated machine code is
run on the repository's own simulators, and a target that cannot be run is
written down as a gap.  The table is ``code/specs/iir-sim-targets.json``.  This
script fails when

* a row names a crate or test that does not exist;
* a listed test does not look like it runs that back end on that simulator;
* a row's optional ``entry_point_test`` does not look like it lays the image
  out with ``lang-aot`` and runs it on that simulator (#23023); it is written
  ``<path>::<test function>``, and that ``#[test]`` function must exist;
* a row lost a test field that the table at ``--base-ref`` had;
* a ``*-backend`` crate that emits machine code has no row;
* the gap list grew, or a closed gap is still on the baseline;
* there are gaps, or more of them, than in the table at ``--base-ref``
  (default ``origin/main``).  The in-file baseline alone is not enough: one
  change could add a gap and its baseline entry together.  If the base has no
  table yet, only the in-file baseline applies, and the output says so.

It reads source text; it does not compile.  ``iir-sim-verify.sh`` then runs the
listed tests, which is what shows the code really executes.

Standard library only.  Run it directly::

    python3 code/scripts/iir_sim_targets.py
    python3 code/scripts/iir_sim_targets.py --base-ref HEAD^
    python3 code/scripts/iir_sim_targets.py --list-tests   # "<package> <test>"
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path

TABLE = "code/specs/iir-sim-targets.json"
CRATES = "code/packages/rust"
ROW_KEYS = {
    "id",
    "backend",
    "simulator",
    "execution_test",
    "independent_check",
    "independent_check_evidence",
    "status",
    "reason",
}
# Optional: the test that runs a multi-function flat image on the simulator and
# proves execution starts in the entry function.  It goes through ``lang-aot``,
# which does the layout, rather than through the back end alone.
ENTRY_TEST = "entry_point_test"
# A back end with more than one ABI needs a row for each; "the crate has a row"
# would otherwise let one be dropped unnoticed.
REQUIRED_ABI_ROWS = {
    "x86_64-backend": {"x86_64-sysv", "x86_64-ms"},
    "aarch64-backend": {"aarch64-linux", "aarch64-macos"},
}
INDEPENDENT_CHECKS = {"none", "cpu-lockstep", "real-cpu"}
STATUSES = {"verified", "gap"}

# A call that moves a simulator (or a back end's own simulator runner) forward.
RUNS = re.compile(r"\b(?:run|run_\w+|step|execute|execute_\w+)\s*\(")


def _manifest_section(text: str, wanted: str) -> str:
    """The lines of one ``[section]`` of a Cargo manifest."""
    lines, inside = [], False
    for line in text.splitlines():
        if line.startswith("["):
            inside = line.strip() == f"[{wanted}]"
        elif inside and not line.lstrip().startswith("#"):
            lines.append(line)
    return "\n".join(lines)


def _dependencies(manifest: str, *sections: str) -> set[str]:
    names: set[str] = set()
    for section in sections:
        body = _manifest_section(manifest, section)
        names.update(re.findall(r"^([A-Za-z0-9_-]+)\s*[=.]", body, re.MULTILINE))
    return names


def _names(manifest: str) -> tuple[str, str]:
    """``(package name, library identifier used in Rust source)``."""

    def name_in(section: str) -> str | None:
        found = re.search(
            r'^name\s*=\s*"([^"]+)"', _manifest_section(manifest, section), re.MULTILINE
        )
        return found.group(1) if found else None

    package = name_in("package") or ""
    return package, name_in("lib") or package.replace("-", "_")


def _code_only(source: str) -> str:
    """Rust source without comments, so that a mention in prose does not count."""
    source = re.sub(r"/\*.*?\*/", "", source, flags=re.DOTALL)
    return re.sub(r"//[^\n]*", "", source)


def machine_backends(root: Path) -> set[str]:
    """Back-end crates that emit machine code.

    A crate counts when its directory ends in ``-backend`` and it depends on
    ``jit-core`` (it implements the CIR back-end interface) or on an
    instruction ``*-encoder``.
    """
    found = set()
    for manifest_path in (root / CRATES).glob("*-backend/Cargo.toml"):
        deps = _dependencies(manifest_path.read_text("utf-8"), "dependencies")
        if "jit-core" in deps or any(d.endswith("-encoder") for d in deps):
            found.add(manifest_path.parent.name)
    return found


def _crate_manifest(root: Path, crate: str) -> str | None:
    path = root / CRATES / crate / "Cargo.toml"
    return path.read_text("utf-8") if path.is_file() else None


def _check_test(root: Path, row: dict, key: str = "execution_test") -> list[str]:
    """Does the test named by ``key`` run generated code on this simulator?

    ``execution_test`` must use the back end and the simulator.  An
    ``entry_point_test`` must use ``lang-aot`` and either the simulator or the
    back end's own simulator runner (RV32I's ``run_binary``).
    """
    label, test = row["id"], row[key]
    name = None
    if key == ENTRY_TEST:
        test, separator, name = test.partition("::")
        if not separator or not name:
            return [f"{label}: {key} must be <path>::<test function>"]
    path = root / test
    parts = Path(test).parts
    if (
        len(parts) != 6
        or "/".join(parts[:3]) != CRATES
        or parts[4] != "tests"
        or ".." in parts
        or not test.endswith(".rs")
    ):
        return [f"{label}: {key} must be {CRATES}/<crate>/tests/<name>.rs"]
    if not path.is_file():
        return [f"{label}: {key} {test} does not exist"]

    owner = parts[3]
    owner_manifest = _crate_manifest(root, owner)
    if owner_manifest is None:
        return [f"{label}: {test} is not inside a crate"]
    declared = _dependencies(owner_manifest, "dependencies", "dev-dependencies")

    problems = []
    code = _code_only(path.read_text("utf-8"))
    if "#[test]" not in code:
        problems.append(f"{label}: {test} has no #[test]")
    if not RUNS.search(code):
        problems.append(f"{label}: {test} never runs or steps anything")
    if name is not None and not _has_test(code, name):
        problems.append(f"{label}: {test} has no #[test] fn {name}")
    if key == ENTRY_TEST:
        used = [
            c
            for c in (row["simulator"], row["backend"])
            if _used(root, c, code)
        ]
        if not used:
            problems.append(f"{label}: {test} uses neither the simulator nor back end")
        required = ["lang-aot", *used[:1]]
    else:
        required = [row["backend"], row["simulator"]]
    for crate in required:
        manifest = _crate_manifest(root, crate)
        if manifest is None:
            continue  # a missing back end or simulator is reported by the caller
        package, ident = _names(manifest)
        if not _used(root, crate, code):
            problems.append(f"{label}: {test} does not use {ident}")
        if crate != owner and package not in declared:
            problems.append(f"{label}: {owner} does not depend on {package}")
    return problems


def _has_test(code: str, name: str) -> bool:
    """Is ``name`` a ``#[test]`` function in ``code``, and not ``#[ignore]``d?"""
    for match in re.finditer(rf"((?:#\[[^\]]*\]\s*)+)fn\s+{re.escape(name)}\s*\(", code):
        attributes = match.group(1)
        if "#[test]" in attributes and "#[ignore" not in attributes:
            return True
    return False


def _used(root: Path, crate: str, code: str) -> bool:
    """Does ``code`` name the library of ``crate``?"""
    manifest = _crate_manifest(root, crate)
    if manifest is None:
        return False
    return bool(re.search(rf"\b{re.escape(_names(manifest)[1])}\b", code))


class BaseTableError(Exception):
    """The base table could not be read, so growth cannot be ruled out."""


def git_base_table(root: Path, ref: str) -> dict | None:
    """The table as committed at ``ref``; ``None`` if ``ref`` has no table.

    A ref that does not resolve is an error rather than ``None``: otherwise a
    typo or a shallow clone would silently switch the comparison off.
    """

    def git(*args: str) -> subprocess.CompletedProcess:
        return subprocess.run(
            ["git", "-C", str(root), *args],
            capture_output=True,
            encoding="utf-8",
            check=False,
        )

    if git("rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}").returncode:
        raise BaseTableError(f"base ref {ref!r} does not resolve to a commit")
    listed = git("ls-tree", "--name-only", ref, "--", TABLE)
    if listed.returncode:
        raise BaseTableError(f"git ls-tree {ref} failed: {listed.stderr.strip()}")
    if not listed.stdout.strip():
        return None
    shown = git("show", f"{ref}:{TABLE}")
    if shown.returncode:
        raise BaseTableError(f"git show {ref}:{TABLE} failed: {shown.stderr.strip()}")
    try:
        return json.loads(shown.stdout)
    except json.JSONDecodeError as error:
        raise BaseTableError(f"{ref}:{TABLE} is not JSON: {error}") from error


def _gap_rows(table: dict) -> list:
    return [
        r.get("id")
        for r in table.get("targets", [])
        if isinstance(r, dict) and r.get("status") == "gap"
    ]


def _check_growth(table: dict, base: dict) -> list[str]:
    """Gaps may not be added relative to the base table."""
    now, before = _gap_rows(table), _gap_rows(base)
    problems = [
        f"{label}: gap not present at the base ref; the gap list may only shrink"
        for label in sorted(set(now) - set(before))
    ]
    if len(now) > len(before):
        problems.append(f"gap count rose from {len(before)} to {len(now)}")
    return problems


def _check_lost_tests(table: dict, base: dict) -> list[str]:
    """A row may not drop a test field that the base table had."""
    now = {
        r.get("id"): r for r in table.get("targets", []) if isinstance(r, dict)
    }
    problems = []
    for before in base.get("targets", []):
        if not isinstance(before, dict) or before.get("id") not in now:
            continue  # a dropped row is reported by the coverage checks
        label = before["id"]
        for key in ("execution_test", ENTRY_TEST):
            if before.get(key) is not None and now[label].get(key) is None:
                problems.append(f"{label}: {key} was removed; the base ref had one")
    return problems


def check(
    root: Path,
    table: dict,
    load_base: Callable[[], dict | None] | None = None,
    note: Callable[[str], None] = lambda _message: None,
) -> list[str]:
    """Every problem with the table; an empty list means it passes.

    ``load_base`` returns the table to compare against, or ``None`` when the
    base has none (reported through ``note``).  Without a loader only the
    table itself is checked.
    """
    if table.get("schema_version") != 1:
        return ["schema_version must be 1"]
    rows, baseline = table.get("targets"), table.get("gap_baseline")
    if not isinstance(rows, list) or not rows or not isinstance(baseline, list):
        return ["targets must be a non-empty list and gap_baseline a list"]

    problems: list[str] = []
    seen: set[str] = set()
    for row in rows:
        if not isinstance(row, dict) or set(row) - {ENTRY_TEST} != ROW_KEYS:
            problems.append(f"row {row!r}: keys must be exactly {sorted(ROW_KEYS)}")
            continue
        label = row["id"]
        if label in seen:
            problems.append(f"{label}: duplicate id")
        seen.add(label)
        for key in ("backend", "simulator"):
            if _crate_manifest(root, row[key]) is None:
                problems.append(f"{label}: {key} crate {row[key]!r} does not exist")
        if row["status"] not in STATUSES:
            problems.append(f"{label}: status must be one of {sorted(STATUSES)}")
        if not row["reason"]:
            problems.append(f"{label}: reason is required")
        if row["independent_check"] not in INDEPENDENT_CHECKS:
            problems.append(f"{label}: unknown independent_check")
        evidence = row["independent_check_evidence"]
        if (row["independent_check"] == "none") != (evidence is None):
            problems.append(
                f"{label}: evidence is required exactly when there is a check"
            )
        elif evidence is not None and not (root / evidence).is_file():
            problems.append(f"{label}: evidence {evidence} does not exist")
        if row["execution_test"] is not None:
            problems.extend(_check_test(root, row))
        elif row["status"] == "verified":
            problems.append(f"{label}: verified without an execution_test")
        if row.get(ENTRY_TEST) is not None:
            problems.extend(_check_test(root, row, ENTRY_TEST))

    missing = machine_backends(root) - {
        row.get("backend") for row in rows if isinstance(row, dict)
    }
    for backend in sorted(missing):
        problems.append(f"{backend}: emits machine code but has no row")

    for backend, wanted in sorted(REQUIRED_ABI_ROWS.items()):
        if backend in machine_backends(root):
            for label in sorted(wanted - seen):
                problems.append(f"{label}: {backend} needs a row for this ABI")

    gaps = {
        r.get("id") for r in rows if isinstance(r, dict) and r.get("status") == "gap"
    }
    for label in sorted(gaps - set(baseline)):
        problems.append(f"{label}: new gap; the gap list may only shrink")
    for label in sorted(set(baseline) - gaps):
        problems.append(f"{label}: no longer a gap; remove it from gap_baseline")

    if load_base is not None:
        try:
            base = load_base()
        except BaseTableError as error:
            problems.append(str(error))
        else:
            if base is None:
                note("no table at the base ref; using the in-file gap_baseline only")
            else:
                problems.extend(_check_growth(table, base))
                problems.extend(_check_lost_tests(table, base))
    return problems


def test_targets(root: Path, table: dict) -> list[tuple[str, str]]:
    """``(cargo package, integration test name)`` for every listed test."""
    found = set()
    for row in table["targets"]:
        for test in (row["execution_test"], row.get(ENTRY_TEST)):
            if test is not None:
                path = Path(test.partition("::")[0])
                manifest = _crate_manifest(root, path.parts[3]) or ""
                found.add((_names(manifest)[0], path.stem))
    return sorted(found)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--root", type=Path, default=Path(__file__).resolve().parents[2]
    )
    parser.add_argument("--list-tests", action="store_true")
    parser.add_argument("--base-ref", default="origin/main")
    args = parser.parse_args(argv)

    table = json.loads((args.root / TABLE).read_text("utf-8"))
    problems = check(
        args.root,
        table,
        load_base=lambda: git_base_table(args.root, args.base_ref),
        # stderr, so that --list-tests output stays machine-readable.
        note=lambda message: print(f"iir-sim-targets: {message}", file=sys.stderr),
    )
    for problem in problems:
        print(f"iir-sim-targets: {problem}", file=sys.stderr)
    if problems:
        return 1
    if args.list_tests:
        for package, test in test_targets(args.root, table):
            print(package, test)
    else:
        gaps = sum(r["status"] == "gap" for r in table["targets"])
        print(f"iir-sim-targets: {len(table['targets'])} targets, {gaps} gaps: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
