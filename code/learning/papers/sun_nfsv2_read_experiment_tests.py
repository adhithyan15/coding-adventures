"""Independent byte-cost and evidence checks for the synthetic NFSv2 study."""

from __future__ import annotations

import copy
import hashlib
import json
import tempfile
from pathlib import Path

from coding_adventures_test_bootstrap import PASS, Suite, raises, run_main
from sun_nfsv2_read_experiment import REPORT_DIR, render_report, write_report
from sun_nfsv2_read_experiment_adj import (
    OUTPUT_NAMES,
    read_experiment_report,
    render_from,
    write_adj_outputs,
)

EXPECTED_ROWS = (
    ("gap-0", 0, 376, 192, True, 7, 0),
    ("gap-1", 1, 376, 192, True, 8, 1),
    ("gap-2", 2, 376, 196, True, 9, 2),
    ("gap-185", 185, 376, 376, False, 7, 0),
    ("gap-186", 186, 376, 380, False, 7, 0),
    ("cap-8192-fit", 1, 8560, 8376, True, 8192, 1),
    ("cap-8192-over", 2, 8560, 8380, False, 8192, 0),
)


def _report() -> bytes:
    return render_report()


def _report_rows(document: dict[str, object]) -> dict[str, dict[str, object]]:
    return {row["case_id"]: row for row in document["cases"]}


def _matrix_matches_independent_literal_costs(_ctx):
    report = json.loads(_report().decode("utf-8"))
    assert report["format"] == "sun-nfsv2-range-read-experiment/v1"
    assert report["evidence_kind"] == "synthetic model output"
    assert report["fixed_request_bytes"] == 84
    assert report["fixed_reply_bytes"] == 100
    assert report["fixed_exchange_bytes"] == 184
    rows = _report_rows(report)
    assert set(rows) == {item[0] for item in EXPECTED_ROWS}
    for case_id, gap, exact_cost, span_cost, use_span, returned, extra in EXPECTED_ROWS:
        row = rows[case_id]
        assert row["gap_bytes"] == gap
        assert row["two_exact"]["calls"] == 2
        assert row["two_exact"]["exchange_bytes"] == exact_cost
        assert row["span_candidate"]["exchange_bytes"] == span_cost
        assert row["span_candidate"]["selected"] is use_span
        chosen = row["selected"]
        assert chosen["plan"] == ("one-span" if use_span else "two-exact")
        assert chosen["calls"] == (1 if use_span else 2)
        assert chosen["returned_bytes"] == returned
        assert chosen["extra_bytes_read"] == extra
        assert chosen["exchange_bytes"] == (span_cost if use_span else exact_cost)
    assert rows["gap-185"]["span_candidate"]["strictly_cheaper"] is False
    assert rows["gap-186"]["span_candidate"]["strictly_cheaper"] is False
    assert rows["cap-8192-fit"]["span_candidate"]["span_bytes"] == 8192
    assert rows["cap-8192-fit"]["span_candidate"]["within_caps"] is True
    assert rows["cap-8192-over"]["span_candidate"]["span_bytes"] == 8193
    assert rows["cap-8192-over"]["span_candidate"]["within_caps"] is False
    return PASS


def _xdr_padding_and_wire_partition_controls_are_independent(_ctx):
    report = json.loads(_report().decode("utf-8"))
    rows = _report_rows(report)
    assert rows["gap-0"]["span_candidate"]["exchange_bytes"] == 184 + 8
    assert rows["gap-2"]["span_candidate"]["exchange_bytes"] == 184 + 12
    assert rows["gap-186"]["span_candidate"]["exchange_bytes"] == 184 + 196
    mutated_padding = copy.deepcopy(report)
    mutated_padding_rows = _report_rows(mutated_padding)
    mutated_padding_rows["gap-0"]["span_candidate"]["exchange_bytes"] += 4
    with raises(ValueError):
        render_from(
            (json.dumps(mutated_padding, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode()
        )
    wrong_resplit = copy.deepcopy(report)
    _report_rows(wrong_resplit)["gap-0"]["selected"]["plan"] = "two-exact"
    with raises(ValueError):
        render_from(
            (json.dumps(wrong_resplit, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode()
        )
    return PASS


def _report_snapshot_and_adj_claim_keep_replay_separate(_ctx):
    report_bytes = _report()
    digest = hashlib.sha256(report_bytes).hexdigest()
    dictionary, rulebook, query = render_from(report_bytes)
    for output in (dictionary, rulebook, query):
        assert digest in output
        assert "RFC 1094" not in output
        assert "synthetic" in output.lower()
    assert "coalescing_always_saves_bytes" in query
    assert "gap_186_refutes_universal_savings" in query
    assert "semantic_verdict" in rulebook
    rows = _report_rows(json.loads(report_bytes.decode("utf-8")))
    assert rows["gap-0"]["selected"]["exchange_bytes"] == 192
    assert rows["gap-186"]["selected"]["exchange_bytes"] == 376

    changed = json.loads(report_bytes.decode("utf-8"))
    _report_rows(changed)["gap-0"]["gap_bytes"] = 1
    with raises(ValueError):
        render_from(
            (json.dumps(changed, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode()
        )
    duplicate_key = report_bytes.replace(
        b'"format": "sun-nfsv2-range-read-experiment/v1"',
        b'"format": "sun-nfsv2-range-read-experiment/v1", "format": "sun-nfsv2-range-read-experiment/v1"',
        1,
    )
    with raises(ValueError):
        render_from(duplicate_key)
    return PASS


def _public_writers_store_exact_synthetic_bytes_only(_ctx):
    with tempfile.TemporaryDirectory() as temporary:
        output_dir = Path(temporary) / "sun-nfsv2"
        report_path, snapshot_path, digest = write_report(output_dir)
        report_bytes = report_path.read_bytes()
        assert hashlib.sha256(report_bytes).hexdigest() == digest
        assert snapshot_path.read_bytes() == report_bytes
        assert read_experiment_report(output_dir) == report_bytes
        paths = write_adj_outputs(report_bytes, output_dir)
        assert tuple(path.name for path in paths) == OUTPUT_NAMES
        assert all(path.is_file() for path in paths)
        assert "Synthetic" in paths[0].read_text(encoding="utf-8")
    citation_path = REPORT_DIR.parents[1] / "citations" / "1987-89-sun-nfsv2.json"
    citation = json.loads(citation_path.read_text(encoding="utf-8"))
    assert citation["claims"] == []
    assert citation["synthetic_evidence"].startswith("Experiment output is generated locally")
    assert citation["publication_records"][0]["source_identity"]["bytes"] == 38198
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add("sun/matrix-literal-cost-oracle", _matrix_matches_independent_literal_costs)
    suite.add("sun/xdr-padding-and-wire-partition-controls", _xdr_padding_and_wire_partition_controls_are_independent)
    suite.add("sun/report-snapshot-and-adj-replay-separation", _report_snapshot_and_adj_claim_keep_replay_separate)
    suite.add("sun/public-writers-and-citation-scope", _public_writers_store_exact_synthetic_bytes_only)
    raise SystemExit(run_main(suite))
