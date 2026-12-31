"""Generate byte-anchored ADJ inputs from the exact synthetic vector report."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

from fidge_mattern_vector_experiment import (
    CODE_ROOT,
    REPORT_DIR,
    REPORT_NAME,
    render_report,
    write_report,
)
from fidge_mattern_vector_experiment_io import confined_relative
from mach_experiment_io import atomic_write_beneath, read_beneath

OUTPUT_NAMES = (
    "fidge-mattern-1988.dictionary.adj",
    "fidge-mattern-1988.rulebook.adj",
    "fidge-mattern-1988.query.adj",
)
FORMAT = "fidge-mattern-vector-time-experiment/v1"
SENTINEL = "BENIGN_FIDGE_SENTINEL"


def _exact(actual: object, expected: object, label: str) -> None:
    """Compare a pinned JSON record recursively, including exact JSON types."""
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
        raise ValueError(f"{label} differs from the fixed synthetic expectation")


def _expected_row(
    left_event: str,
    right_event: str,
    left_vector: list[int],
    right_vector: list[int],
    short_probes: int,
    *,
    relation: str = "concurrent",
    witness_id: str | None = None,
) -> dict[str, object]:
    row = {
        "left_event": left_event,
        "right_event": right_event,
        "scope": "baseline",
        "source_label": f"Synthetic comparison fixture: {SENTINEL}",
        "left_vector": left_vector,
        "right_vector": right_vector,
        "graph_relation": relation,
        "full": {"relation": relation, "comparison_probes": 4},
        "short_circuit": {
            "relation": relation,
            "comparison_probes": short_probes,
        },
        "saved_comparison_probes": 4 - short_probes,
    }
    if witness_id is not None:
        row = {"witness_id": witness_id, **row}
    return row


def _quote_witness(
    report: bytes, row: dict[str, object], witness_id: str, digest: str
) -> str:
    """Quote the named witness field including its literal key and exact bytes."""
    canonical = json.dumps(row, ensure_ascii=False, indent=2, sort_keys=True)
    lines = canonical.splitlines()
    field_lines = [f'    "{witness_id}": {lines[0]}']
    field_lines.extend("    " + line for line in lines[1:])
    encoded = "\n".join(field_lines).encode("utf-8")
    offset = report.find(encoded)
    if offset < 0 or report.find(encoded, offset + 1) >= 0:
        raise ValueError(
            "expected named witness field is not uniquely present in report"
        )
    quoted = encoded.decode("utf-8")
    escaped = quoted.replace("\\", "\\\\").replace('"', '\\"')
    escaped = escaped.replace("\n", "\\n").replace("\t", "\\t")
    return f'quote "{escaped}" at {offset} snapshot "{digest}"'


def _expected_short_probes(left: list[int], right: list[int]) -> int:
    less = greater = False
    probes = 0
    for first, second in zip(left, right, strict=True):
        probes += 1
        less = less or first < second
        greater = greater or first > second
        if less and greater:
            break
    return probes


def render_from(report: bytes) -> tuple[str, str, str]:
    """Render one intentionally overgeneralized rule and its counterevidence."""
    digest = hashlib.sha256(report).hexdigest()
    document = json.loads(report.decode("utf-8"))
    if not isinstance(document, dict):
        raise TypeError("vector-time report root must be an object")
    canonical = (
        json.dumps(document, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode("utf-8")
    if report != canonical:
        raise ValueError("vector-time report bytes are not canonical JSON")
    if document.get("format") != FORMAT:
        raise ValueError("unexpected vector-time report format")
    baseline = document.get("baseline")
    if not isinstance(baseline, dict) or baseline.get("ordered_pairs") != 16:
        raise ValueError("vector-time report needs the exact baseline matrix")
    if type(baseline.get("full_comparison_probes")) is not int:
        raise ValueError("baseline full probe count must be an integer")
    if baseline.get("full_comparison_probes") != 64:
        raise ValueError("baseline full probe count drifted")
    if type(baseline.get("short_circuit_comparison_probes")) is not int:
        raise ValueError("baseline short-circuit probe count must be an integer")
    if baseline.get("short_circuit_comparison_probes") != 56:
        raise ValueError("baseline short-circuit probe count drifted")

    rows = baseline.get("ordered_pair_rows")
    if not isinstance(rows, list):
        raise TypeError("baseline pair rows must be a list")
    if len(rows) != 16:
        raise ValueError("baseline must contain exactly 16 ordered pair rows")
    baseline_vectors = {
        "A1": [1, 0, 0, 0],
        "B1": [0, 1, 0, 0],
        "C1": [0, 0, 1, 0],
        "D1": [0, 0, 0, 1],
    }
    expected_pairs = {}
    for left, left_vector in baseline_vectors.items():
        for right, right_vector in baseline_vectors.items():
            relation = "equal" if left == right else "concurrent"
            expected_pairs[(left, right)] = _expected_row(
                left,
                right,
                left_vector,
                right_vector,
                _expected_short_probes(left_vector, right_vector),
                relation=relation,
            )
    selected: dict[tuple[str, str], dict[str, object]] = {}
    for row in rows:
        if not isinstance(row, dict):
            raise TypeError("baseline pair rows must be objects")
        left_id = row.get("left_event")
        right_id = row.get("right_event")
        if type(left_id) is not str or type(right_id) is not str:
            raise ValueError("baseline pair identities must be strings")
        identity = (left_id, right_id)
        if identity in selected:
            raise ValueError("baseline pair identity is duplicated")
        selected[identity] = row
    if set(selected) != set(expected_pairs):
        raise ValueError("baseline pair identities are incomplete")
    for identity, expected in expected_pairs.items():
        _exact(
            selected[identity], expected, f"baseline {identity[0]}/{identity[1]} row"
        )

    expected_witnesses = {
        "early_ab": _expected_row(
            "A1", "B1", [1, 0, 0, 0], [0, 1, 0, 0], 2, witness_id="early_ab"
        ),
        "late_cd": _expected_row(
            "C1", "D1", [0, 0, 1, 0], [0, 0, 0, 1], 4, witness_id="late_cd"
        ),
    }
    witnesses = document.get("witnesses")
    if not isinstance(witnesses, dict):
        raise TypeError("named witnesses must be an object")
    _exact(witnesses, expected_witnesses, "named witnesses")
    early_quote = _quote_witness(report, witnesses["early_ab"], "early_ab", digest)
    late_quote = _quote_witness(report, witnesses["late_cd"], "late_cd", digest)
    expected_claims = [
        {
            "claim_id": "short_circuit_saves_for_every_concurrent_pair",
            "value": False,
            "counterexample_pair": ["C1", "D1"],
            "graph_relation": "concurrent",
            "saved_comparison_probes": 0,
        },
        {
            "claim_id": "short_circuit_saves_two_for_early_ab_pair",
            "value": True,
            "witness_pair": ["A1", "B1"],
            "graph_relation": "concurrent",
            "saved_comparison_probes": 2,
        },
    ]
    _exact(document.get("claims"), expected_claims, "claims")
    source = f"Synthetic Fidge-Mattern report sha256:{digest}"

    dictionary = """% Synthetic four-process evidence; citation metadata is not claim evidence.
dictionary fidge_mattern_vector_vocab {
    define early_ab_full_probes : finding
    define early_ab_short_probes : finding
    define late_cd_full_probes : finding
    define late_cd_short_probes : finding
    define early_pair_saves_probes : hypothesis
    define late_pair_is_counterexample : hypothesis
    define short_circuit_saves_for_every_concurrent_pair : hypothesis
}
"""
    rulebook = f'''% Fidge's historical two-integer context comparison is prior art; this is a synthetic trace.
import "fidge-mattern-1988.dictionary.adj"
formulabook fidge_mattern_vector_formula {{
    use fidge_mattern_vector_vocab
    formula early_ab_saved_probes(early_ab_full_probes, early_ab_short_probes) = early_ab_full_probes - early_ab_short_probes
        source "{source}" trust empirical
        {early_quote}
    formula late_cd_saved_probes(late_cd_full_probes, late_cd_short_probes) = late_cd_full_probes - late_cd_short_probes
        source "{source}" trust empirical
        {late_quote}
}}
rulebook fidge_mattern_vector_rules {{
    contributes 1000000 from early_ab_saved_probes(early_ab_full_probes, early_ab_short_probes) == 2 to early_pair_saves_probes
        source "{source}" trust empirical
        {early_quote}
    % Deliberately bad generalization: one saving pair does not prove every concurrent pair saves.
    contributes 1000000 from early_ab_saved_probes(early_ab_full_probes, early_ab_short_probes) == 2 to short_circuit_saves_for_every_concurrent_pair
        source "{source}" trust empirical
        {early_quote}
    contributes 1000000 from late_cd_saved_probes(late_cd_full_probes, late_cd_short_probes) == 0 to late_pair_is_counterexample
        source "{source}" trust empirical
        {late_quote}
}}
'''
    query = f'''% The late zero-saving pair is independent truth evidence against the universal answer.
import "fidge-mattern-1988.rulebook.adj"
use fidge_mattern_vector_vocab
observe early_ab_full_probes(4)
    source "{source}" trust empirical
    {early_quote}
observe early_ab_short_probes(2)
    source "{source}" trust empirical
    {early_quote}
observe late_cd_full_probes(4)
    source "{source}" trust empirical
    {late_quote}
observe late_cd_short_probes(4)
    source "{source}" trust empirical
    {late_quote}
? early_pair_saves_probes
? short_circuit_saves_for_every_concurrent_pair
? late_pair_is_counterexample
'''
    return dictionary, rulebook, query


def write_adj_outputs(
    report: bytes,
    output_dir: Path = REPORT_DIR,
    *,
    trusted_root: Path = CODE_ROOT,
) -> tuple[Path, Path, Path]:
    """Write only the three fixed ADJ outputs, atomically and beneath a root."""
    outputs = render_from(report)
    root, relative = confined_relative(Path(trusted_root), Path(output_dir))
    paths = []
    for name, text in zip(OUTPUT_NAMES, outputs, strict=True):
        path = relative / name
        atomic_write_beneath(root, path, text.encode("utf-8"))
        paths.append(root / path)
    return tuple(paths)  # type: ignore[return-value]


def check_outputs(
    output_dir: Path = REPORT_DIR, *, trusted_root: Path = CODE_ROOT
) -> str:
    """Check canonical bytes and all pins without writing any output."""
    report = render_report()
    digest = hashlib.sha256(report).hexdigest()
    outputs = render_from(report)
    root, relative = confined_relative(Path(trusted_root), Path(output_dir))
    expected = {
        relative / REPORT_NAME: report,
        relative / "snapshots" / "sha256" / digest: report,
    }
    expected.update(
        {
            relative / name: text.encode("utf-8")
            for name, text in zip(OUTPUT_NAMES, outputs, strict=True)
        }
    )
    for path, canonical in expected.items():
        if read_beneath(root, path) != canonical:
            raise ValueError(f"stale or mismatched Fidge/Mattern output: {path}")
    return digest


def main(arguments: list[str] | None = None) -> int:
    """Regenerate outputs or check their byte identity without writing."""
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    options = parser.parse_args(arguments)
    if options.check:
        print(f"fidge-mattern outputs match canonical report {check_outputs()}")
        return 0
    report = render_report()
    write_report()
    write_adj_outputs(report)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
