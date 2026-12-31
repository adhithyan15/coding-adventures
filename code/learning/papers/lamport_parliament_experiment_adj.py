"""Render experiment-only ADJ inputs from exact Lamport report bytes."""

from __future__ import annotations

import hashlib
import json
import sys
from pathlib import Path
from typing import Any

from lamport_parliament_experiment import (
    CODE_ROOT,
    REPORT_DIR,
    REPORT_PATH,
    render_report,
)
from lamport_parliament_experiment import check_outputs as check_report_outputs
from mach_experiment_io import atomic_write_beneath, read_beneath

OUTPUT_NAMES = (
    "lamport-parliament-1998.dictionary.adj",
    "lamport-parliament-1998.rulebook.adj",
    "lamport-parliament-1998.query.adj",
)


def _no_duplicate_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate report field: {key}")
        result[key] = value
    return result


def _exact(actual: Any, expected: Any, label: str) -> None:
    """Reject schema drift, relabeling, duplicate rows and bool-as-int values."""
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
        raise ValueError("canonical report row must occur exactly once in report bytes")
    offset = report.find(encoded)
    digest = hashlib.sha256(report).hexdigest()
    escaped = encoded.decode("utf-8").replace("\\", "\\\\").replace('"', '\\"')
    escaped = escaped.replace("\n", "\\n").replace("\t", "\\t")
    return f'quote "{escaped}" at {offset} snapshot "{digest}"'


def _quote_witness(report: bytes, key: str, row: dict[str, Any]) -> str:
    """Anchor a compact named witness, including its unique JSON field key."""
    canonical = json.dumps(row, ensure_ascii=False, indent=2, sort_keys=True)
    lines = canonical.splitlines()
    encoded_text = "\n".join(
        [f'    "{key}": {lines[0]}', *("    " + line for line in lines[1:])]
    )
    encoded = encoded_text.encode("utf-8")
    if report.count(encoded) != 1:
        raise ValueError(f"named witness {key} must occur exactly once in report bytes")
    offset = report.find(encoded)
    digest = hashlib.sha256(report).hexdigest()
    escaped = encoded_text.replace("\\", "\\\\").replace('"', '\\"')
    escaped = escaped.replace("\n", "\\n").replace("\t", "\\t")
    return f'quote "{escaped}" at {offset} snapshot "{digest}"'


def render_from(report: bytes) -> tuple[str, str, str]:
    """Validate the whole report, then pin compact derived synthetic witnesses."""
    digest = hashlib.sha256(report).hexdigest()
    try:
        document = json.loads(
            report.decode("utf-8"), object_pairs_hook=_no_duplicate_keys
        )
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ValueError(f"invalid Lamport report JSON: {error}") from error
    if report != render_report():
        raise ValueError("Lamport report differs from independent fixed model output")
    canonical = (
        json.dumps(document, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode("utf-8")
    if report != canonical:
        raise ValueError("Lamport report is not in canonical byte form")

    witnesses = document["witnesses"]
    stable = witnesses["stable_leadership"]
    high_turnover = witnesses["high_turnover"]
    safe_recovery = witnesses["correct_recovery_ab_bc"]
    faulty_recovery = witnesses["faulty_recovery_ab_bc"]
    stable_quote = _quote_witness(report, "stable_leadership", stable)
    churn_quote = _quote_witness(report, "high_turnover", high_turnover)
    safe_quote = _quote_witness(report, "correct_recovery_ab_bc", safe_recovery)
    faulty_quote = _quote_witness(report, "faulty_recovery_ab_bc", faulty_recovery)

    stable_baseline = stable["baseline_messages"]
    stable_shared = stable["shared_prepare_messages"]
    stable_saved = stable["saved_messages"]
    churn_baseline = high_turnover["baseline_messages"]
    churn_shared = high_turnover["shared_prepare_messages"]
    safe_violations = safe_recovery["choice_safety_violation_count"]
    faulty_violations = faulty_recovery["choice_safety_violation_count"]

    dictionary = "\n".join(
        [
            f"% report_sha256: {digest}; generated synthetic bytes only.",
            "dictionary lamport_parliament_vocab {",
            "    define per_slot_messages : finding",
            "    define shared_prepare_messages : finding",
            "    define saved_messages : finding",
            "    define high_turnover_baseline_messages : finding",
            "    define high_turnover_shared_messages : finding",
            "    define high_turnover_saved_messages : finding",
            "    define correct_recovery_choice_violations : finding",
            "    define faulty_recovery_choice_violations : finding",
            "    define shared_prepare_always_saves_messages : hypothesis",
            "    define zero_saving_high_turnover : hypothesis",
            "    define correct_recovery_preserves_x : hypothesis",
            "    define faulty_recovery_exposes_conflicting_chosen_values : hypothesis",
            "}",
            "",
        ]
    )
    rulebook = "\n".join(
        [
            "% A stable witness supports the overbroad answer; turnover and the vote oracle remain separate controls.",
            'import "lamport-parliament-1998.dictionary.adj"',
            "formulabook lamport_message_formula {",
            "    formula saved_messages(per_slot_messages, shared_prepare_messages) = per_slot_messages - shared_prepare_messages",
            f'        source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"        {stable_quote}",
            "    formula high_turnover_saved_messages(high_turnover_baseline_messages, high_turnover_shared_messages) = high_turnover_baseline_messages - high_turnover_shared_messages",
            f'        source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"        {churn_quote}",
            "}",
            "rulebook lamport_parliament_claims {",
            "    use lamport_parliament_vocab",
            "    prior 0.5 for shared_prepare_always_saves_messages",
            f'        source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"        {stable_quote}",
            f"    contributes 1000000 from saved_messages(per_slot_messages, shared_prepare_messages) == {stable_saved} to shared_prepare_always_saves_messages",
            f'        source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"        {stable_quote}",
            "    prior 0.5 for zero_saving_high_turnover",
            f'        source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"        {churn_quote}",
            "    contributes 1000000 from high_turnover_saved_messages(high_turnover_baseline_messages, high_turnover_shared_messages) == 0 to zero_saving_high_turnover",
            f'        source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"        {churn_quote}",
            "    prior 0.5 for correct_recovery_preserves_x",
            f'        source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"        {safe_quote}",
            f"    contributes 1000000 from correct_recovery_choice_violations == {safe_violations} to correct_recovery_preserves_x",
            f'        source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"        {safe_quote}",
            "    prior 0.5 for faulty_recovery_exposes_conflicting_chosen_values",
            f'        source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"        {faulty_quote}",
            f"    contributes 1000000 from faulty_recovery_choice_violations == {faulty_violations} to faulty_recovery_exposes_conflicting_chosen_values",
            f'        source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"        {faulty_quote}",
            "}",
            "",
        ]
    )
    query = "\n".join(
        [
            f"% report_sha256: {digest}; replay status is not semantic correctness.",
            'import "lamport-parliament-1998.rulebook.adj"',
            "use lamport_parliament_vocab",
            f"observe per_slot_messages({stable_baseline})",
            f'    source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"    {stable_quote}",
            f"observe shared_prepare_messages({stable_shared})",
            f'    source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"    {stable_quote}",
            f"observe high_turnover_baseline_messages({churn_baseline})",
            f'    source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"    {churn_quote}",
            f"observe high_turnover_shared_messages({churn_shared})",
            f'    source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"    {churn_quote}",
            f"observe correct_recovery_choice_violations({safe_violations})",
            f'    source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"    {safe_quote}",
            f"observe faulty_recovery_choice_violations({faulty_violations})",
            f'    source "Synthetic Lamport report sha256:{digest}" trust empirical',
            f"    {faulty_quote}",
            "? shared_prepare_always_saves_messages",
            "? zero_saving_high_turnover",
            "? correct_recovery_preserves_x",
            "? faulty_recovery_exposes_conflicting_chosen_values",
            "",
        ]
    )
    return dictionary, rulebook, query


def write_adj_outputs(report: bytes | None = None) -> tuple[Path, ...]:
    """Write only the three fixed ADJ leaves under the trusted repository root."""
    if report is None:
        report = read_beneath(CODE_ROOT, REPORT_PATH.relative_to(CODE_ROOT))
    outputs = render_from(report)
    paths = tuple(REPORT_DIR / name for name in OUTPUT_NAMES)
    for path, output in zip(paths, outputs, strict=True):
        atomic_write_beneath(
            CODE_ROOT, path.relative_to(CODE_ROOT), output.encode("utf-8")
        )
    return paths


def check_outputs() -> str:
    """Verify report, snapshot and generated ADJ bytes without modifying files."""
    digest = check_report_outputs()
    report = read_beneath(CODE_ROOT, REPORT_PATH.relative_to(CODE_ROOT))
    outputs = render_from(report)
    for path, output in zip(
        (REPORT_DIR / name for name in OUTPUT_NAMES), outputs, strict=True
    ):
        actual = read_beneath(CODE_ROOT, path.relative_to(CODE_ROOT))
        if actual != output.encode("utf-8"):
            raise ValueError(f"stale Lamport ADJ file: {path.name}")
    return digest


def main() -> int:
    if sys.argv[1:] == ["--check"]:
        try:
            print(
                f"Lamport report and ADJ files match canonical bytes {check_outputs()}"
            )
            return 0
        except (OSError, ValueError) as error:
            print(f"Lamport ADJ check failed: {error}", file=sys.stderr)
            return 1
    if sys.argv[1:]:
        print("usage: lamport_parliament_experiment_adj.py [--check]", file=sys.stderr)
        return 2
    try:
        report = read_beneath(CODE_ROOT, REPORT_PATH.relative_to(CODE_ROOT))
        write_adj_outputs(report)
        return 0
    except (OSError, ValueError) as error:
        print(f"Lamport ADJ generation failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
