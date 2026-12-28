"""Render Adj inputs only from the synthetic RPC report's exact bytes."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path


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
    if document.get("format") != "rpc-retry-cache-experiment/v1":
        raise ValueError("unexpected RPC experiment report format")
    rs = next(row for row in document["schedules"] if row["schedule"] == "RS")
    evidence = _quote(report, rs)
    dictionary = "\n".join(
        [
            f"% Generated from synthetic report bytes sha256:{digest}; no paper text is evidence.",
            "dictionary rpc_retry_vocab {",
            "    define baseline_rs_effects : finding",
            "    define cached_rs_effects : finding",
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
            "    contributes 1000000 from avoided_increment(baseline_rs_effects, cached_rs_effects) == 1 to rs_avoids_one_increment",
            f'        source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"        {evidence}",
            "    prior 0.5 for every_duplicate_has_one_effect",
            f'        source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"        {evidence}",
            "    contributes 1000000 from avoided_increment(baseline_rs_effects, cached_rs_effects) == 1 to every_duplicate_has_one_effect",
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
            "observe baseline_rs_effects(2)",
            f'    source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"    {evidence}",
            "observe cached_rs_effects(1)",
            f'    source "Synthetic RPC report sha256:{digest}" trust empirical',
            f"    {evidence}",
            "? rs_avoids_one_increment",
            "? every_duplicate_has_one_effect",
            "",
        ]
    )
    return dictionary, rulebook, query


def write_adj(report: bytes, output_dir) -> tuple[str, ...]:
    """Write generated Adj inputs beside the report's addressed snapshot."""
    dictionary, rulebook, query = render_from(report)
    output_dir.mkdir(parents=True, exist_ok=True)
    values = (dictionary, rulebook, query)
    names = ("rpc-1984.dictionary.adj", "rpc-1984.rulebook.adj", "rpc-1984.query.adj")
    for name, value in zip(names, values):
        (output_dir / name).write_text(value, encoding="utf-8")
    return names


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
    if args.check:
        try:
            if report_path.read_bytes() != expected_report:
                parser.exit(1, "report.json is stale; regenerate the RPC experiment.\n")
            actual_snapshots = sorted(
                path.name for path in snapshot_dir.iterdir() if path.is_file()
            )
            if actual_snapshots != [digest]:
                parser.exit(
                    1,
                    "snapshot directory has stale or missing digest files; regenerate the RPC experiment.\n",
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
    for path in snapshot_dir.iterdir():
        if path.is_file() and path.name != digest:
            path.unlink()
    report_path.write_bytes(expected_report)
    (snapshot_dir / digest).write_bytes(expected_report)
    for name, output in zip(names, expected):
        (REPORT_DIR / name).write_text(output, encoding="utf-8")


if __name__ == "__main__":
    main()
