"""Render Plan 9 Adj files from canonical synthetic report bytes."""

from __future__ import annotations

import argparse
import hashlib
import itertools
import json
from pathlib import Path

from mach_experiment_io import atomic_write_beneath, read_beneath
from plan9_1995_namespace_experiment import CODE_ROOT, REPORT_DIR, render_report

NAMES = ("plan9-1995.dictionary.adj", "plan9-1995.rulebook.adj", "plan9-1995.query.adj")
LOOKUPS = {
    "A": {
        "shared": ("L:shared", "L", ["L"]),
        "left-only": ("L:left-only", "L", ["L"]),
        "right-only": ("R:right-only", "R", ["L", "R"]),
        "absent": (None, None, ["L", "R"]),
    },
    "B": {
        "shared": ("R:shared", "R", ["R"]),
        "left-only": ("L:left-only", "L", ["R", "L"]),
        "right-only": ("R:right-only", "R", ["R"]),
        "absent": (None, None, ["R", "L"]),
    },
}


def _quote(value: str) -> str:
    return (
        '"'
        + value.replace("\\", "\\\\")
        .replace('"', '\\"')
        .replace("\n", "\\n")
        .replace("\t", "\\t")
        + '"'
    )


def _safe(path: Path, directory: bool = False) -> None:
    try:
        parts = path.relative_to(CODE_ROOT).parts
    except ValueError as error:
        raise ValueError(f"Plan 9 output escapes code root: {path}") from error
    if CODE_ROOT.is_symlink():
        raise ValueError("code root is a symlink")
    cursor = CODE_ROOT
    for index, part in enumerate(parts):
        cursor = cursor / part
        if cursor.is_symlink():
            raise ValueError(f"Plan 9 output path has symlink: {cursor}")
        if (
            cursor.exists()
            and (index < len(parts) - 1 or directory)
            and not cursor.is_dir()
        ):
            raise ValueError(f"Plan 9 output ancestor is not directory: {cursor}")
        if (
            cursor.exists()
            and index == len(parts) - 1
            and not directory
            and not cursor.is_file()
        ):
            raise ValueError(f"Plan 9 output is not file: {cursor}")


def _pin(report: bytes, name: str, value: dict) -> str:
    lines = json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True).splitlines()
    snippet = (
        f'    "{name}": '
        + lines[0]
        + "\n"
        + "\n".join("    " + line for line in lines[1:])
    )
    encoded = snippet.encode()
    offset = report.find(encoded)
    if offset < 0 or report.find(encoded, offset + 1) >= 0:
        raise ValueError(f"witness {name} is absent or ambiguous")
    return f'quote {_quote(snippet)} at {offset} snapshot "{hashlib.sha256(report).hexdigest()}"'


def _expect(actual, expected, label: str) -> None:
    if type(actual) is not type(expected):
        raise ValueError(f"{label}: type differs")
    if isinstance(expected, dict):
        if actual.keys() != expected.keys():
            raise ValueError(f"{label}: fields differ")
        for key in expected:
            _expect(actual[key], expected[key], f"{label}.{key}")
    elif isinstance(expected, list):
        if len(actual) != len(expected):
            raise ValueError(f"{label}: length differs")
        for index, item in enumerate(expected):
            _expect(actual[index], item, f"{label}[{index}]")
    elif actual != expected:
        raise ValueError(f"{label}: value differs")


def _literal_run(schedule: str, policy: str) -> dict:
    installs, accesses = [], []
    if policy == "serial":
        prior = None
        for turn, view in enumerate(schedule, 1):
            if view != prior:
                installs.append({"turn": turn, "view": view})
            prior = view
        peak = 1
    else:
        seen = set()
        for turn, view in enumerate(schedule, 1):
            if view not in seen:
                installs.append({"turn": turn, "view": view})
                seen.add(view)
        peak = len(set(schedule))
    for turn, view in enumerate(schedule, 1):
        for name in ("shared", "left-only", "right-only", "absent"):
            value, source, probes = LOOKUPS[view][name]
            accesses.append(
                {
                    "turn": turn,
                    "requested_view": view,
                    "mapping_view": view,
                    "name": name,
                    "value": value,
                    "source_directory": source,
                    "directories_probed": probes,
                    "probe_count": len(probes),
                }
            )
    return {
        "schedule": schedule,
        "policy": policy,
        "fault": None,
        "mapping_installs": installs,
        "installations": len(installs),
        "peak_mappings": peak,
        "result_count": 16,
        "probe_count": 24,
        "accesses": accesses,
    }


def render_from(report: bytes) -> tuple[str, str, str]:
    doc = json.loads(report.decode("utf-8"))
    if (
        not isinstance(doc, dict)
        or doc.get("format") != "plan9-ordered-namespace-experiment/v1"
    ):
        raise ValueError("unexpected Plan 9 report format")
    schedule_order = ["".join(bits) for bits in itertools.product("AB", repeat=4)]
    rows = doc.get("schedules")
    if (
        not isinstance(rows, list)
        or [row.get("schedule") for row in rows if isinstance(row, dict)]
        != schedule_order
    ):
        raise ValueError("report does not contain the canonical 16 schedule identities")
    for row in rows:
        _expect(
            row.get("serial"),
            _literal_run(row["schedule"], "serial"),
            f"{row['schedule']}.serial",
        )
        _expect(
            row.get("retained"),
            _literal_run(row["schedule"], "retained"),
            f"{row['schedule']}.retained",
        )
    by_schedule = {row["schedule"]: row for row in rows}
    abab, aabb = by_schedule["ABAB"], by_schedule["AABB"]
    positive = {
        "schedule": "ABAB",
        "source_label": "Synthetic namespace fixture: BENIGN_PLAN9_NAMESPACE_SENTINEL",
        "serial_installations": 4,
        "retained_installations": 2,
        "installations_saved": 2,
    }
    tie = {
        "schedule": "AABB",
        "source_label": "Synthetic namespace fixture: BENIGN_PLAN9_NAMESPACE_SENTINEL",
        "serial_installations": 2,
        "retained_installations": 2,
        "installations_saved": 0,
        "serial_peak_mappings": 1,
        "retained_peak_mappings": 2,
    }
    _expect(doc.get("witnesses", {}).get("abab_positive"), positive, "positive witness")
    _expect(doc.get("witnesses", {}).get("aabb_tie"), tie, "tie witness")
    if (abab["serial"].get("installations"), abab["retained"].get("installations")) != (
        4,
        2,
    ):
        raise ValueError("ABAB serialized runs disagree with positive witness")
    if (aabb["serial"].get("installations"), aabb["retained"].get("installations")) != (
        2,
        2,
    ):
        raise ValueError("AABB serialized runs disagree with tie witness")
    if report != render_report():
        raise ValueError("report bytes differ from canonical deterministic rendering")
    digest = hashlib.sha256(report).hexdigest()
    pos_pin, tie_pin = (
        _pin(report, "abab_positive", positive),
        _pin(report, "aabb_tie", tie),
    )
    dictionary = "\n".join(
        [
            f"% Generated from synthetic report sha256:{digest}; no paper text is evidence.",
            "dictionary plan9_namespace_vocab {",
            "    define serial_abab_installs : finding",
            "    define retained_abab_installs : finding",
            "    define serial_aabb_installs : finding",
            "    define retained_aabb_installs : finding",
            "    define abab_savings : finding",
            "    define aabb_savings : finding",
            "    define retained_saves_on_abab : hypothesis",
            "    define retained_always_saves : hypothesis",
            "    define aabb_is_installation_tie : hypothesis",
            "}",
            "",
        ]
    )
    rulebook = "\n".join(
        [
            'import "plan9-1995.dictionary.adj"',
            "formulabook plan9_installation_formula {",
            "    formula abab_savings(serial_abab_installs, retained_abab_installs) = serial_abab_installs - retained_abab_installs",
            f'        source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"        {pos_pin}",
            "    formula aabb_savings(serial_aabb_installs, retained_aabb_installs) = serial_aabb_installs - retained_aabb_installs",
            f'        source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"        {tie_pin}",
            "}",
            "rulebook plan9_namespace_claims {",
            "    use plan9_namespace_vocab",
            "    prior 0.5 for retained_saves_on_abab",
            f'        source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"        {pos_pin}",
            "    contributes 1000000 from abab_savings(serial_abab_installs, retained_abab_installs) == 2 to retained_saves_on_abab",
            f'        source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"        {pos_pin}",
            "    prior 0.5 for retained_always_saves",
            f'        source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"        {pos_pin}",
            "    contributes 1000000 from abab_savings(serial_abab_installs, retained_abab_installs) == 2 to retained_always_saves",
            f'        source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"        {pos_pin}",
            "    prior 0.5 for aabb_is_installation_tie",
            f'        source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"        {tie_pin}",
            "    contributes 1000000 from aabb_savings(serial_aabb_installs, retained_aabb_installs) == 0 to aabb_is_installation_tie",
            f'        source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"        {tie_pin}",
            "}",
            "",
        ]
    )
    query = "\n".join(
        [
            "% Replay the positive ABAB result and separate AABB tie; neither is a kernel claim.",
            'import "plan9-1995.rulebook.adj"',
            "use plan9_namespace_vocab",
            "observe serial_abab_installs(4)",
            f'    source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"    {pos_pin}",
            "observe retained_abab_installs(2)",
            f'    source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"    {pos_pin}",
            "observe serial_aabb_installs(2)",
            f'    source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"    {tie_pin}",
            "observe retained_aabb_installs(2)",
            f'    source "Synthetic Plan 9 report sha256:{digest}" trust empirical',
            f"    {tie_pin}",
            "? retained_saves_on_abab",
            "? retained_always_saves",
            "? aabb_is_installation_tie",
            "",
        ]
    )
    return dictionary, rulebook, query


def check_outputs() -> bool:
    report = render_report()
    generated = render_from(report)
    for path, is_dir in (
        (REPORT_DIR, True),
        (REPORT_DIR / "report.json", False),
        (REPORT_DIR / "snapshots", True),
        (REPORT_DIR / "snapshots/sha256", True),
        *((REPORT_DIR / name, False) for name in NAMES),
    ):
        _safe(path, is_dir)
    if (
        read_beneath(CODE_ROOT, (REPORT_DIR / "report.json").relative_to(CODE_ROOT))
        != report
    ):
        raise ValueError("report is stale")
    digest = hashlib.sha256(report).hexdigest()
    if (
        read_beneath(
            CODE_ROOT, (REPORT_DIR / "snapshots/sha256" / digest).relative_to(CODE_ROOT)
        )
        != report
    ):
        raise ValueError("report snapshot is missing or stale")
    for name, content in zip(NAMES, generated, strict=True):
        if (
            read_beneath(CODE_ROOT, (REPORT_DIR / name).relative_to(CODE_ROOT))
            != content.encode()
        ):
            raise ValueError(f"{name} is stale")
    return True


def write_outputs() -> None:
    report = render_report()
    generated = render_from(report)
    for path, is_dir in (
        (REPORT_DIR, True),
        (REPORT_DIR / "snapshots", True),
        (REPORT_DIR / "snapshots/sha256", True),
        *((REPORT_DIR / name, False) for name in NAMES),
    ):
        _safe(path, is_dir)
    digest = hashlib.sha256(report).hexdigest()
    outputs = [
        (REPORT_DIR / "snapshots/sha256" / digest, report),
        (REPORT_DIR / "report.json", report),
    ]
    outputs.extend(
        (REPORT_DIR / name, content.encode())
        for name, content in zip(NAMES, generated, strict=True)
    )
    for path, content in outputs:
        atomic_write_beneath(CODE_ROOT, path.relative_to(CODE_ROOT), content)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--write", action="store_true")
    group.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)
    try:
        write_outputs() if args.write else check_outputs()
    except (OSError, ValueError) as error:
        parser.exit(1, f"plan9-adj: {error}\n")
    print("Plan 9 outputs current" if args.check else "Wrote Plan 9 outputs")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
