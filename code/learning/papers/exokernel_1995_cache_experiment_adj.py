"""Render ADJ only from canonical synthetic Exokernel report bytes."""

from __future__ import annotations

import hashlib
import json
import sys
from pathlib import Path
from typing import Any

from exokernel_1995_cache_experiment import (
    CODE_ROOT,
    REPORT_DIR,
    REPORT_PATH,
    render_report,
)
from exokernel_1995_cache_experiment import check_outputs as check_report_outputs
from mach_experiment_io import atomic_write_beneath, read_beneath

OUTPUT_NAMES = (
    "exokernel-1995.dictionary.adj",
    "exokernel-1995.rulebook.adj",
    "exokernel-1995.query.adj",
)


def _no_duplicate_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate report field: {key}")
        result[key] = value
    return result


def _exact(actual: Any, expected: Any, label: str) -> None:
    """Reject schema drift, swapped rows, and bool-as-int values."""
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
        raise ValueError(f"{label} differs from canonical model output")


def _quote_witness(report: bytes, key: str, row: dict[str, Any]) -> str:
    canonical = json.dumps(row, ensure_ascii=False, indent=2, sort_keys=True)
    lines = canonical.splitlines()
    text = "\n".join(
        [f'    "{key}": {lines[0]}', *("    " + line for line in lines[1:])]
    )
    encoded = text.encode("utf-8")
    if report.count(encoded) != 1:
        raise ValueError(f"named report witness {key} must occur exactly once")
    offset = report.find(encoded)
    digest = hashlib.sha256(report).hexdigest()
    escaped = text.replace("\\", "\\\\").replace('"', '\\"')
    escaped = escaped.replace("\n", "\\n").replace("\t", "\\t")
    return f'quote "{escaped}" at {offset} snapshot "{digest}"'


def render_from(report: bytes) -> tuple[str, str, str]:
    """Validate the complete report before producing its three ADJ files."""
    digest = hashlib.sha256(report).hexdigest()
    try:
        document = json.loads(
            report.decode("utf-8"), object_pairs_hook=_no_duplicate_keys
        )
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ValueError(f"invalid Exokernel report JSON: {error}") from error
    expected_report = render_report()
    expected_document = json.loads(expected_report.decode("utf-8"))
    _exact(document, expected_document, "report")
    if report != expected_report:
        raise ValueError("Exokernel report differs from fixed canonical model output")
    canonical = (
        json.dumps(document, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode()
    if report != canonical:
        raise ValueError("Exokernel report is not in canonical byte form")
    witnesses = document["claim_witnesses"]
    positive = witnesses["positive_scan"]
    harmful = witnesses["harmful_stale_hints"]
    tie = witnesses["capacity_two_scan_tie"]
    universal = witnesses["overbroad_never_harms"]
    controls = document["controls"]
    if universal["positive_misses_saved"] != positive["misses_saved"]:
        raise ValueError("universal witness does not bind the named positive evidence")
    if universal["harmful_extra_misses"] != harmful["extra_misses"]:
        raise ValueError("universal witness does not bind the named harm evidence")
    positive_quote = _quote_witness(report, "positive_scan", positive)
    harmful_quote = _quote_witness(report, "harmful_stale_hints", harmful)
    tie_quote = _quote_witness(report, "capacity_two_scan_tie", tie)
    universal_quote = _quote_witness(report, "overbroad_never_harms", universal)
    dropped = controls["dropped_tagged_read"]
    promotion = controls["skipped_tagged_hit_promotion"]
    dropped_quote = _quote_witness(report, "dropped_tagged_read", dropped)
    promotion_quote = _quote_witness(report, "skipped_tagged_hit_promotion", promotion)
    dictionary = "\n".join(
        [
            f"% Generated from synthetic report sha256:{digest}; no source text is evidence.",
            "dictionary exokernel_cache_vocab {",
            "    define lru_scan_misses : finding",
            "    define hinted_scan_misses : finding",
            "    define scan_misses_saved : finding",
            "    define lru_harm_trace_misses : finding",
            "    define hinted_harm_trace_misses : finding",
            "    define stale_hints_extra_misses : finding",
            "    define scan_tie_lru_misses : finding",
            "    define scan_tie_hinted_misses : finding",
            "    define scan_tie_misses_saved : finding",
            "    define dropped_tagged_read_matched_bytes : finding",
            "    define skipped_promotion_final_b_hit : finding",
            "    define complete_matrix_semantic_truth : finding",
            "    define hints_never_increase_misses : hypothesis",
            "    define stale_hints_harm_reuse : hypothesis",
            "    define cap_two_scan_has_equal_misses : hypothesis",
            "}",
            "",
        ]
    )
    rulebook = "\n".join(
        [
            "% A positive scan result and an independent stale-hint harm case are kept separate.",
            'import "exokernel-1995.dictionary.adj"',
            "formulabook exokernel_cache_formula {",
            "    formula scan_misses_saved(lru_scan_misses, hinted_scan_misses) = lru_scan_misses - hinted_scan_misses",
            f'        source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"        {positive_quote}",
            "    formula stale_hints_extra_misses(hinted_harm_trace_misses, lru_harm_trace_misses) = hinted_harm_trace_misses - lru_harm_trace_misses",
            f'        source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"        {harmful_quote}",
            "    formula scan_tie_misses_saved(scan_tie_lru_misses, scan_tie_hinted_misses) = scan_tie_lru_misses - scan_tie_hinted_misses",
            f'        source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"        {tie_quote}",
            "}",
            "rulebook exokernel_cache_claims {",
            "    use exokernel_cache_vocab",
            "    prior 0.5 for hints_never_increase_misses",
            f'        source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"        {positive_quote}",
            f"    contributes 1000000 from scan_misses_saved(lru_scan_misses, hinted_scan_misses) == {positive['misses_saved']} to hints_never_increase_misses",
            f'        source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"        {positive_quote}",
            "    prior 0.5 for stale_hints_harm_reuse",
            f'        source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"        {harmful_quote}",
            f"    contributes 1000000 from stale_hints_extra_misses(hinted_harm_trace_misses, lru_harm_trace_misses) == {harmful['extra_misses']} to stale_hints_harm_reuse",
            f'        source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"        {harmful_quote}",
            "    prior 0.5 for cap_two_scan_has_equal_misses",
            f'        source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"        {tie_quote}",
            f"    contributes 1000000 from scan_tie_misses_saved(scan_tie_lru_misses, scan_tie_hinted_misses) == {tie['misses_saved']} to cap_two_scan_has_equal_misses",
            f'        source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"        {tie_quote}",
            "}",
            "",
        ]
    )
    query = "\n".join(
        [
            "% All three statements replay; the universal no-harm claim is false for the fixed matrix.",
            'import "exokernel-1995.rulebook.adj"',
            "use exokernel_cache_vocab",
            f"observe lru_scan_misses({positive['lru_misses']})",
            f'    source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"    {positive_quote}",
            f"observe hinted_scan_misses({positive['hinted_misses']})",
            f'    source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"    {positive_quote}",
            f"observe lru_harm_trace_misses({harmful['lru_misses']})",
            f'    source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"    {harmful_quote}",
            f"observe hinted_harm_trace_misses({harmful['hinted_misses']})",
            f'    source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"    {harmful_quote}",
            f"observe scan_tie_lru_misses({tie['lru_misses']})",
            f'    source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"    {tie_quote}",
            f"observe scan_tie_hinted_misses({tie['hinted_misses']})",
            f'    source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"    {tie_quote}",
            f"observe dropped_tagged_read_matched_bytes({int(dropped['byte_match'])})",
            f'    source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"    {dropped_quote}",
            f"observe skipped_promotion_final_b_hit({int(promotion['final_b_hit'])})",
            f'    source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"    {promotion_quote}",
            f"observe complete_matrix_semantic_truth({int(universal['semantic_truth'])})",
            f'    source "Synthetic cache fixture sha256:{digest}" trust empirical',
            f"    {universal_quote}",
            "? hints_never_increase_misses",
            "? stale_hints_harm_reuse",
            "? cap_two_scan_has_equal_misses",
            "",
        ]
    )
    return dictionary, rulebook, query


def write_adj_outputs(report: bytes | None = None) -> tuple[Path, ...]:
    if report is None:
        report = read_beneath(CODE_ROOT, REPORT_PATH.relative_to(CODE_ROOT))
    outputs = render_from(report)
    paths = tuple(REPORT_DIR / name for name in OUTPUT_NAMES)
    for path, contents in zip(paths, outputs, strict=True):
        atomic_write_beneath(CODE_ROOT, path.relative_to(CODE_ROOT), contents.encode())
    return paths


def check_outputs() -> str:
    digest = check_report_outputs()
    report = read_beneath(CODE_ROOT, REPORT_PATH.relative_to(CODE_ROOT))
    generated = render_from(report)
    for path, contents in zip(
        (REPORT_DIR / name for name in OUTPUT_NAMES), generated, strict=True
    ):
        if read_beneath(CODE_ROOT, path.relative_to(CODE_ROOT)) != contents.encode():
            raise ValueError(f"stale Exokernel ADJ file: {path.name}")
    return digest


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        print(f"Exokernel report and ADJ outputs match {check_outputs()}")
    elif not sys.argv[1:]:
        report = read_beneath(CODE_ROOT, REPORT_PATH.relative_to(CODE_ROOT))
        write_adj_outputs(report)
    else:
        raise SystemExit("usage: exokernel_1995_cache_experiment_adj.py [--check]")
