"""Render Adj inputs only from the synthetic RPC report's exact bytes."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path


def _exact(actual: object, expected: object, label: str) -> None:
    """Require exact recursive values and JSON types for a pinned record."""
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
        raise ValueError(f"{label} does not match the independent RS expectation")


def _expected_rs_pair() -> dict[str, object]:
    return {
        "schedule": "RS",
        "baseline": {
            "schedule": "RS",
            "policy": "unprotected-retry",
            "attempts": 2,
            "server_deliveries": 2,
            "handler_invocations": 2,
            "committed_increments": 2,
            "replies_sent": 2,
            "replies_received": 1,
            "replay_hits": 0,
            "cache_peak_entries": 0,
            "cache_end_entries": 0,
            "cache_evictions": 0,
            "client_outcome": "returned",
            "client_result": 2,
            "events": [
                {"attempt": 1, "kind": "request", "disposition": "delivered"},
                {"attempt": 1, "kind": "commit", "result": 1},
                {"attempt": 2, "kind": "request", "disposition": "delivered"},
                {"attempt": 2, "kind": "commit", "result": 2},
                {"attempt": 2, "kind": "reply-received", "result": 2},
            ],
        },
        "capacity_one": {
            "schedule": "RS",
            "policy": "retained-result-capacity-1",
            "attempts": 2,
            "server_deliveries": 2,
            "handler_invocations": 1,
            "committed_increments": 1,
            "replies_sent": 2,
            "replies_received": 1,
            "replay_hits": 1,
            "cache_peak_entries": 1,
            "cache_end_entries": 1,
            "cache_evictions": 0,
            "client_outcome": "returned",
            "client_result": 1,
            "events": [
                {"attempt": 1, "kind": "request", "disposition": "delivered"},
                {"attempt": 1, "kind": "commit", "result": 1},
                {"attempt": 2, "kind": "request", "disposition": "delivered"},
                {"attempt": 2, "kind": "replay", "result": 1},
                {"attempt": 2, "kind": "reply-received", "result": 1},
            ],
        },
    }


def _quote(report: bytes, row: dict[str, object]) -> str:
    canonical = json.dumps(row, ensure_ascii=False, indent=2, sort_keys=True)
    encoded = "\n".join("    " + line for line in canonical.splitlines()).encode(
        "utf-8"
    )
    offset = report.find(encoded)
    if offset < 0:
        raise ValueError("canonical report record is not present in report bytes")
    digest = hashlib.sha256(report).hexdigest()
    pinned_text = encoded.decode("utf-8")
    escaped = pinned_text.replace("\\", "\\\\").replace('"', '\\"')
    escaped = escaped.replace("\n", "\\n").replace("\t", "\\t")
    return f'quote "{escaped}" at {offset} snapshot "{digest}"'


def render_from(report: bytes) -> tuple[str, str, str]:
    digest = hashlib.sha256(report).hexdigest()
    document = json.loads(report.decode("utf-8"))
    if not isinstance(document, dict):
        raise TypeError("RPC report root must be an object")
    if document.get("format") != "rpc-retry-cache-experiment/v1":
        raise ValueError("unexpected RPC experiment report format")
    schedules = document.get("schedules")
    if not isinstance(schedules, list):
        raise TypeError("RPC report schedules must be a list")
    rs_rows = [
        row
        for row in schedules
        if isinstance(row, dict) and row.get("schedule") == "RS"
    ]
    if len(rs_rows) != 1:
        raise ValueError("RPC report needs exactly one RS schedule row")
    rs = rs_rows[0]
    _exact(rs, _expected_rs_pair(), "RS")
    baseline_effects = rs["baseline"]["committed_increments"]
    cached_effects = rs["capacity_one"]["committed_increments"]
    baseline_result = rs["baseline"]["client_result"]
    cached_result = rs["capacity_one"]["client_result"]
    avoided = baseline_effects - cached_effects
    evidence = _quote(report, rs)
    dictionary = "\n".join(
        [
            f"% Generated from synthetic report bytes sha256:{digest}; no paper text is evidence.",
            "dictionary rpc_retry_vocab {",
            "    define baseline_rs_effects : finding",
            "    define cached_rs_effects : finding",
            "    define baseline_rs_result : finding",
            "    define cached_rs_result : finding",
            "    define avoided_increment : finding",
            "    define rs_avoids_one_increment : hypothesis",
            "    define every_duplicate_has_one_effect : hypothesis",
            "}",
            "",
        ]
    )
    rulebook = "\n".join(
        [
            "% The universal-looking rule intentionally demonstrates an overgeneralization from RS.",
            'import "rpc-1984.dictionary.adj"',
            "formulabook rpc_retry_formula {",
            "    formula avoided_increment(baseline_rs_effects, cached_rs_effects) = baseline_rs_effects - cached_rs_effects",
            f'        source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"        {evidence}",
            "}",
            "rulebook rpc_retry_claims {",
            "    use rpc_retry_vocab",
            "    prior 0.5 for rs_avoids_one_increment",
            f'        source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"        {evidence}",
            f"    contributes 1000000 from avoided_increment(baseline_rs_effects, cached_rs_effects) == {avoided} to rs_avoids_one_increment",
            f'        source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"        {evidence}",
            "    prior 0.5 for every_duplicate_has_one_effect",
            f'        source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"        {evidence}",
            f"    contributes 1000000 from avoided_increment(baseline_rs_effects, cached_rs_effects) == {avoided} to every_duplicate_has_one_effect",
            f'        source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"        {evidence}",
            "}",
            "",
        ]
    )
    query = "\n".join(
        [
            "% Both answers replay from RS; the universal claim is separately tested against eviction.",
            'import "rpc-1984.rulebook.adj"',
            "use rpc_retry_vocab",
            f"observe baseline_rs_effects({baseline_effects})",
            f'    source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"    {evidence}",
            f"observe cached_rs_effects({cached_effects})",
            f'    source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"    {evidence}",
            f"observe baseline_rs_result({baseline_result})",
            f'    source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"    {evidence}",
            f"observe cached_rs_result({cached_result})",
            f'    source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"    {evidence}",
            "? rs_avoids_one_increment",
            "? every_duplicate_has_one_effect",
            "",
        ]
    )
    return dictionary, rulebook, query


def _safe_fixed_path(path: Path, root: Path, *, leaf_kind: str | None = None) -> None:
    """Reject symlinks and non-directory ancestors for fixed generated paths."""
    try:
        relative = path.relative_to(root)
    except ValueError as error:
        raise ValueError(
            f"generated path escapes repository code root: {path}"
        ) from error
    cursor = root
    if cursor.is_symlink():
        raise ValueError(f"generated root is a symlink: {cursor}")
    for index, part in enumerate(relative.parts):
        cursor = cursor / part
        if cursor.is_symlink():
            raise ValueError(f"generated path contains a symlink: {cursor}")
        is_leaf = index == len(relative.parts) - 1
        if cursor.exists():
            expect_dir = leaf_kind == "directory" if is_leaf else True
            if expect_dir and not cursor.is_dir():
                raise ValueError(
                    f"generated path ancestor is not a directory: {cursor}"
                )
            if leaf_kind == "file" and is_leaf and not cursor.is_file():
                raise ValueError(f"generated output is not a regular file: {cursor}")


def _validate_output_paths(report_dir: Path, names: tuple[str, ...]) -> None:
    root = Path(__file__).resolve().parents[2]
    for path, kind in (
        (report_dir, "directory"),
        (report_dir / "report.json", "file"),
        (report_dir / "snapshots", "directory"),
        (report_dir / "snapshots" / "sha256", "directory"),
        *((report_dir / name, "file") for name in names),
    ):
        _safe_fixed_path(path, root, leaf_kind=kind)
    digest_dir = report_dir / "snapshots" / "sha256"
    if digest_dir.exists():
        for entry in digest_dir.iterdir():
            if entry.is_symlink():
                raise ValueError(f"snapshot directory contains a symlink: {entry}")


def main() -> None:
    from rpc_reply_cache_experiment import REPORT_DIR, render_report

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check", action="store_true", help="fail if report or Adj files are stale"
    )
    args = parser.parse_args()
    report_path = REPORT_DIR / "report.json"
    snapshot_dir = REPORT_DIR / "snapshots" / "sha256"
    expected_report = render_report()
    digest = hashlib.sha256(expected_report).hexdigest()
    expected = render_from(expected_report)
    names = ("rpc-1984.dictionary.adj", "rpc-1984.rulebook.adj", "rpc-1984.query.adj")
    try:
        _validate_output_paths(REPORT_DIR, names)
    except ValueError as error:
        parser.exit(1, f"Unsafe RPC output path: {error}\n")
    if args.check:
        try:
            if report_path.read_bytes() != expected_report:
                parser.exit(1, "report.json is stale; regenerate the RPC experiment.\n")
            stale_digests = sorted(
                path.name
                for path in snapshot_dir.iterdir()
                if len(path.name) == 64
                and all(char in "0123456789abcdef" for char in path.name)
                and path.name != digest
            )
            if stale_digests:
                parser.exit(
                    1,
                    "snapshot directory has stale digest files (remove only after review): "
                    + ", ".join(stale_digests)
                    + "\n",
                )
            if (snapshot_dir / digest).read_bytes() != expected_report:
                parser.exit(
                    1,
                    "byte-addressed snapshot is stale; regenerate the RPC experiment.\n",
                )
            for name, output in zip(names, expected):
                if (REPORT_DIR / name).read_text(encoding="utf-8") != output:
                    parser.exit(1, f"{name} is stale. Run {Path(__file__).name}.\n")
        except OSError as error:
            parser.exit(1, f"Cannot check RPC experiment: {error}\n")
        return
    report_path.parent.mkdir(parents=True, exist_ok=True)
    snapshot_dir.mkdir(parents=True, exist_ok=True)
    report_path.write_bytes(expected_report)
    (snapshot_dir / digest).write_bytes(expected_report)
    for name, output in zip(names, expected):
        (REPORT_DIR / name).write_text(output, encoding="utf-8")


if __name__ == "__main__":
    main()
