"""Render Adj inputs only from the exact synthetic Mach report bytes."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
from typing import Any

from mach_1986_experiment import build_report

ROOT = Path(__file__).resolve().parents[2]
REPORT_DIR = ROOT / "specs/data/papers/experiments/mach-1986"
REPORT_PATH = REPORT_DIR / "report.json"
SNAPSHOT_DIR = REPORT_DIR / "snapshots/sha256"
OUTPUT_NAMES = (
    "mach-1986.dictionary.adj",
    "mach-1986.rulebook.adj",
    "mach-1986.query.adj",
)


def _no_duplicate_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON field: {key}")
        result[key] = value
    return result


def _exact(actual: Any, expected: Any, label: str) -> None:
    """Reject schema drift, relabeling, duplicates, and bool-as-int values."""
    if type(actual) is not type(expected):
        raise ValueError(f"{label} has the wrong JSON type")
    if isinstance(expected, dict):
        if actual.keys() != expected.keys():
            raise ValueError(f"{label} has unexpected or missing fields")
        for key, value in expected.items():
            _exact(actual[key], value, f"{label}.{key}")
    elif isinstance(expected, list):
        if len(actual) != len(expected):
            raise ValueError(f"{label} has the wrong length")
        for index, value in enumerate(expected):
            _exact(actual[index], value, f"{label}[{index}]")
    elif actual != expected:
        raise ValueError(f"{label} differs from the fixed experiment contract")


def _quote(report: bytes, row: dict[str, Any]) -> str:
    canonical = json.dumps(row, ensure_ascii=False, indent=2, sort_keys=True)
    encoded = "\n".join("    " + line for line in canonical.splitlines()).encode(
        "utf-8"
    )
    if report.count(encoded) != 1:
        raise ValueError("canonical case row must occur exactly once in report bytes")
    offset = report.find(encoded)
    digest = hashlib.sha256(report).hexdigest()
    escaped = encoded.decode("utf-8").replace("\\", "\\\\").replace('"', '\\"')
    escaped = escaped.replace("\n", "\\n").replace("\t", "\\t")
    return f'quote "{escaped}" at {offset} snapshot "{digest}"'


def render_from(report: bytes) -> tuple[str, str, str]:
    """Validate the complete typed report before selecting any evidence row."""
    digest = hashlib.sha256(report).hexdigest()
    try:
        document = json.loads(
            report.decode("utf-8"), object_pairs_hook=_no_duplicate_keys
        )
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ValueError(f"invalid Mach report JSON: {error}") from error
    if type(document) is not dict:
        raise ValueError("Mach report root must be an object")
    _exact(document, build_report(), "Mach report")
    canonical = (
        json.dumps(document, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode("utf-8")
    if report != canonical:
        raise ValueError("Mach report is not in canonical byte form")

    cases = document["cases"]
    boundary = next(
        row
        for row in cases
        if row["page_size"] == 4_096 and row["schedule"] == "page-boundary"
    )
    dense = next(
        row
        for row in cases
        if row["page_size"] == 4_096 and row["schedule"] == "dense-b"
    )
    boundary_quote = _quote(report, boundary)
    dense_quote = _quote(report, dense)
    eager = boundary["eager"]["payload_bytes_copied"]
    cow = boundary["copy_on_write"]["payload_bytes_copied"]
    saved = boundary["copy_bytes_saved"]
    dense_saved = dense["copy_bytes_saved"]

    dictionary = "\n".join(
        [
            f"% Generated from synthetic report bytes sha256:{digest}; no paper text is evidence.",
            "dictionary mach_message_copy_vocab {",
            "    define boundary_eager_bytes : finding",
            "    define boundary_cow_bytes : finding",
            "    define boundary_saved_bytes : finding",
            "    define dense_saved_bytes : finding",
            "    define boundary_copy_saving : hypothesis",
            "    define cow_saves_in_every_case : hypothesis",
            "}",
            "",
        ]
    )
    rulebook = "\n".join(
        [
            "% The universal-looking rule intentionally overgeneralizes from one sparse row; the dense row is the counterexample.",
            'import "mach-1986.dictionary.adj"',
            "formulabook mach_message_copy_formula {",
            "    formula boundary_saved_bytes(boundary_eager_bytes, boundary_cow_bytes) = boundary_eager_bytes - boundary_cow_bytes",
            f'        source "Synthetic Mach experiment sha256:{digest}" trust empirical',
            f"        {boundary_quote}",
            "}",
            "rulebook mach_message_copy_claims {",
            "    use mach_message_copy_vocab",
            "    prior 0.5 for boundary_copy_saving",
            f'        source "Synthetic Mach experiment sha256:{digest}" trust empirical',
            f"        {boundary_quote}",
            f"    contributes 1000000 from boundary_saved_bytes(boundary_eager_bytes, boundary_cow_bytes) == {saved} to boundary_copy_saving",
            f'        source "Synthetic Mach experiment sha256:{digest}" trust empirical',
            f"        {boundary_quote}",
            "    prior 0.5 for cow_saves_in_every_case",
            f'        source "Synthetic Mach experiment sha256:{digest}" trust empirical',
            f"        {boundary_quote}",
            f"    contributes 1000000 from boundary_saved_bytes(boundary_eager_bytes, boundary_cow_bytes) == {saved} to cow_saves_in_every_case",
            f'        source "Synthetic Mach experiment sha256:{digest}" trust empirical',
            f"        {boundary_quote}",
            "}",
            "",
        ]
    )
    query = "\n".join(
        [
            "% Both answers replay; the universal conclusion is separately checked against the dense row.",
            'import "mach-1986.rulebook.adj"',
            "use mach_message_copy_vocab",
            f"observe boundary_eager_bytes({eager})",
            f'    source "Synthetic Mach experiment sha256:{digest}" trust empirical',
            f"    {boundary_quote}",
            f"observe boundary_cow_bytes({cow})",
            f'    source "Synthetic Mach experiment sha256:{digest}" trust empirical',
            f"    {boundary_quote}",
            f"observe boundary_saved_bytes({saved})",
            f'    source "Synthetic Mach experiment sha256:{digest}" trust empirical',
            f"    {boundary_quote}",
            f"observe dense_saved_bytes({dense_saved})",
            f'    source "Synthetic Mach experiment sha256:{digest}" trust empirical',
            f"    {dense_quote}",
            "? boundary_copy_saving",
            "? cow_saves_in_every_case",
            "",
        ]
    )
    return dictionary, rulebook, query


def render() -> tuple[str, str, str]:
    report = REPORT_PATH.read_bytes()
    digest = hashlib.sha256(report).hexdigest()
    if (SNAPSHOT_DIR / digest).read_bytes() != report:
        raise ValueError("Mach report and byte-addressed snapshot differ")
    return render_from(report)


def _safe_path(path: Path, *, directory: bool) -> None:
    try:
        relative = path.relative_to(ROOT)
    except ValueError as error:
        raise ValueError(f"Mach generated path escapes code root: {path}") from error
    cursor = ROOT
    if cursor.is_symlink():
        raise ValueError(f"Mach generated root is a symlink: {cursor}")
    for index, part in enumerate(relative.parts):
        cursor = cursor / part
        if cursor.is_symlink():
            raise ValueError(f"Mach generated path contains a symlink: {cursor}")
        leaf = index == len(relative.parts) - 1
        if cursor.exists() and (not leaf or directory) and not cursor.is_dir():
            raise ValueError(
                f"Mach generated path ancestor is not a directory: {cursor}"
            )
        if cursor.exists() and leaf and not directory and not cursor.is_file():
            raise ValueError(f"Mach generated output is not a regular file: {cursor}")


def main() -> int:
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check", action="store_true", help="check report, snapshot, and Adj freshness"
    )
    args = parser.parse_args()
    try:
        _safe_path(REPORT_DIR, directory=True)
        _safe_path(REPORT_PATH, directory=False)
        _safe_path(SNAPSHOT_DIR, directory=True)
        for name in OUTPUT_NAMES:
            _safe_path(REPORT_DIR / name, directory=False)
        outputs = render()
        paths = tuple(REPORT_DIR / name for name in OUTPUT_NAMES)
        if args.check:
            for path, output in zip(paths, outputs):
                if path.read_text(encoding="utf-8") != output:
                    parser.exit(
                        1, f"{path.name} is stale; regenerate Mach Adj inputs.\n"
                    )
            return 0
        for path, output in zip(paths, outputs):
            path.write_text(output, encoding="utf-8")
        return 0
    except (OSError, ValueError) as error:
        parser.exit(1, f"Cannot process Mach Adj inputs: {error}\n")


if __name__ == "__main__":
    raise SystemExit(main())
