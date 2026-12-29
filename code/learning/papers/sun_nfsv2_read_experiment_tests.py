"""Independent byte-cost and evidence checks for the synthetic NFSv2 study."""

from __future__ import annotations

import copy
import hashlib
import json
import struct
import tempfile
from pathlib import Path

from coding_adventures_test_bootstrap import PASS, Suite, raises, run_main
from sun_nfsv2_read_experiment import (
    REPORT_DIR,
    compare_requested_payloads,
    decode_read_reply_data,
    encode_counted_opaque,
    encode_read_reply,
    encode_read_request,
    read_range,
    reassemble_requested_ranges,
    render_report,
    round_up_4,
    write_report,
)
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
    ("cap-8192-over", 2, 8560, 8380, False, 8191, 0),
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
        assert (
            row["trace_redaction_sentinel"] == "SYNTHETIC-READ-PAYLOAD-REDACTION-TEST"
        )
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
        object_bytes = bytes(index % 251 for index in range(8193))
        for plan in (row["two_exact"], chosen):
            wire_payloads = [
                decode_read_reply_data(
                    encode_read_reply(
                        read_range(object_bytes, item["offset"], item["length"]),
                        len(object_bytes),
                    )
                )
                for item in plan["read_ranges"]
            ]
            direct_requested_payloads = [
                object_bytes[item["offset"] : item["offset"] + item["length"]]
                for item in plan["requested_ranges"]
            ]
            reassembled_payloads = reassemble_requested_ranges(
                wire_payloads, plan["read_ranges"], plan["requested_ranges"]
            )
            assert compare_requested_payloads(
                reassembled_payloads, direct_requested_payloads
            )
            assert sum(map(len, wire_payloads)) == plan["returned_bytes"]
            assert plan["requested_payload_bytes"] == sum(
                map(len, direct_requested_payloads)
            )
            assert plan["requested_payload_sha256"] == [
                hashlib.sha256(payload).hexdigest()
                for payload in direct_requested_payloads
            ]
            assert (
                plan["requested_concatenated_sha256"]
                == hashlib.sha256(b"".join(direct_requested_payloads)).hexdigest()
            )
            assert plan["wire_payload_sha256"] == [
                hashlib.sha256(payload).hexdigest() for payload in wire_payloads
            ]
            assert (
                plan["wire_concatenated_sha256"]
                == hashlib.sha256(b"".join(wire_payloads)).hexdigest()
            )
    assert rows["gap-185"]["span_candidate"]["strictly_cheaper"] is False
    assert rows["gap-186"]["span_candidate"]["strictly_cheaper"] is False
    gap_one = rows["gap-1"]
    assert (
        gap_one["selected"]["requested_payload_sha256"]
        == gap_one["two_exact"]["requested_payload_sha256"]
    )
    assert (
        gap_one["selected"]["requested_concatenated_sha256"]
        == gap_one["two_exact"]["requested_concatenated_sha256"]
    )
    assert (
        gap_one["selected"]["wire_concatenated_sha256"]
        != gap_one["selected"]["requested_concatenated_sha256"]
    )
    assert gap_one["selected"]["extra_bytes_read"] == 1
    assert rows["cap-8192-fit"]["span_candidate"]["span_bytes"] == 8192
    assert rows["cap-8192-fit"]["span_candidate"]["within_caps"] is True
    assert rows["cap-8192-over"]["span_candidate"]["span_bytes"] == 8193
    assert rows["cap-8192-over"]["span_candidate"]["within_caps"] is False
    assert report["semantic_assessment"] == {
        "claim_id": "coalescing_always_saves_bytes",
        "status": "refuted",
        "counterexample_case": "gap-186",
        "replay_note": "ADJ replay verdict is separate from this semantic assessment",
    }
    return PASS


def _fixed_output_writer_rejects_linked_report_leaf(_ctx):
    with tempfile.TemporaryDirectory() as temporary:
        output_dir = Path(temporary) / "experiment"
        output_dir.mkdir()
        sentinel = Path(temporary) / "sentinel"
        sentinel.write_bytes(b"preserve this unrelated file")
        report_path = output_dir / "report.json"
        try:
            report_path.symlink_to(sentinel)
        except (NotImplementedError, OSError):
            return PASS
        with raises(ValueError):
            write_report(output_dir)
        assert sentinel.read_bytes() == b"preserve this unrelated file"
        assert report_path.is_symlink()
    return PASS


def _xdr_padding_and_wire_partition_controls_are_independent(_ctx):
    report = json.loads(_report().decode("utf-8"))
    rows = _report_rows(report)
    assert rows["gap-0"]["span_candidate"]["exchange_bytes"] == 184 + 8
    assert rows["gap-2"]["span_candidate"]["exchange_bytes"] == 184 + 12
    assert rows["gap-186"]["span_candidate"]["exchange_bytes"] == 184 + 196
    assert [round_up_4(length) for length in (0, 1, 3, 4, 5)] == [0, 4, 4, 4, 8]
    payload = bytes.fromhex("000102")
    expected_request = (
        bytes.fromhex(
            "010203040000000000000002000186a3000000020000000600000000000000000000000000000000"
        )
        + bytes(range(32))
        + struct.pack(">3I", 0, 3, 3)
    )
    expected_reply = (
        bytes.fromhex("010203040000000100000000000000000000000000000000")
        + struct.pack(
            ">I17I",
            0,
            1,
            0o644,
            1,
            1000,
            1000,
            8193,
            4096,
            0,
            1,
            0x534E4653,
            0x4E465332,
            0,
            0,
            0,
            0,
            0,
            0,
        )
        + bytes.fromhex("0000000300010200")
    )
    assert encode_counted_opaque(payload) == bytes.fromhex("0000000300010200")
    assert encode_read_request(0, 3) == expected_request
    assert encode_read_reply(payload, 8193) == expected_reply
    assert decode_read_reply_data(expected_reply) == payload
    assert len(expected_request) == 84
    assert len(expected_reply) == 104
    assert len(expected_request) + len(expected_reply) == 188
    with raises(ValueError):
        read_range(b"abc", 2, 2)
    mutated_padding = copy.deepcopy(report)
    mutated_padding_rows = _report_rows(mutated_padding)
    mutated_padding_rows["gap-0"]["span_candidate"]["exchange_bytes"] += 4
    with raises(ValueError):
        render_from(
            (
                json.dumps(
                    mutated_padding, ensure_ascii=False, indent=2, sort_keys=True
                )
                + "\n"
            ).encode()
        )
    row = rows["gap-1"]["selected"]
    object_bytes = bytes(index % 251 for index in range(8193))
    wire_payloads = [
        decode_read_reply_data(
            encode_read_reply(
                object_bytes[item["offset"] : item["offset"] + item["length"]],
                len(object_bytes),
            )
        )
        for item in row["read_ranges"]
    ]
    expected_requested = [object_bytes[0:3], object_bytes[4:8]]
    valid_projection = reassemble_requested_ranges(
        wire_payloads, row["read_ranges"], row["requested_ranges"]
    )
    assert compare_requested_payloads(valid_projection, expected_requested)
    wrong_projection_offsets = [
        row["requested_ranges"][0],
        {"offset": 3, "length": 4},
    ]
    wrong_projection = reassemble_requested_ranges(
        wire_payloads, row["read_ranges"], wrong_projection_offsets
    )
    assert not compare_requested_payloads(wrong_projection, expected_requested)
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
    assert "adjacent_gap1_saving_bytes(184)" in query
    assert "gap_186_span_candidate_bytes(380)" in query
    assert "semantic_verdict" in rulebook
    rows = _report_rows(json.loads(report_bytes.decode("utf-8")))
    assert rows["gap-0"]["selected"]["exchange_bytes"] == 192
    assert rows["gap-186"]["selected"]["exchange_bytes"] == 376

    changed = json.loads(report_bytes.decode("utf-8"))
    _report_rows(changed)["gap-0"]["gap_bytes"] = 1
    with raises(ValueError):
        render_from(
            (
                json.dumps(changed, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
            ).encode()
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
        unrelated = output_dir / "leave-this-file-alone.txt"
        unrelated.write_bytes(b"preserve")
        paths = write_adj_outputs(report_bytes, output_dir)
        assert tuple(path.name for path in paths) == OUTPUT_NAMES
        assert all(path.is_file() for path in paths)
        assert "synthetic" in paths[0].read_text(encoding="utf-8").lower()
        assert unrelated.read_bytes() == b"preserve"
    citation_path = REPORT_DIR.parents[1] / "citations" / "1987-89-sun-nfsv2.json"
    citation = json.loads(citation_path.read_text(encoding="utf-8"))
    assert citation["claims"] == []
    assert citation["synthetic_evidence"].startswith(
        "Experiment output is generated locally"
    )
    assert "IETF Trust" not in citation["rights"]
    sandberg = next(
        row
        for row in citation["publication_records"]
        if row["id"] == "sandberg-nfs-account"
    )
    assert sandberg["authors"] == ["Russel Sandberg"]
    assert sandberg["author_affiliation"] == "Sun Microsystems"
    assert sandberg["date_status"].startswith("unknown; the cited copy is undated")
    expected_identities = {
        "rfc-1014": (
            38198,
            "80087f90e4ad6e4ac3254216086d99ab122f9f05ea25bc1305bd45f2663e64fc",
        ),
        "rfc-1050": (
            50194,
            "9ef0a8d80ca3a1bbd6f29c37790c2e7d3b8017d146130a1d2e0bd61fc3fa2a8b",
        ),
        "rfc-1057": (
            51065,
            "1afe65c5c8efa3280183191c13e42b15505789fc9cbb86cf0f5cc9a095d95960",
        ),
        "rfc-1094": (
            49940,
            "04ffc70a4efab610faec5768d64a1adf6ab4025203424dec0b2b9982d2389c0b",
        ),
        "sandberg-nfs-account": (
            44877,
            "c97406c54b0c56ce9febbbc8051ffca9bb744ade0e756c3d2b0f1c7b112446b4",
        ),
    }
    identities = {
        row["id"]: (row["source_identity"]["bytes"], row["source_identity"]["sha256"])
        for row in citation["publication_records"]
        if "source_identity" in row
    }
    assert identities == expected_identities
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add(
        "sun/matrix-literal-cost-oracle", _matrix_matches_independent_literal_costs
    )
    suite.add(
        "sun/xdr-padding-and-wire-partition-controls",
        _xdr_padding_and_wire_partition_controls_are_independent,
    )
    suite.add(
        "sun/report-snapshot-and-adj-replay-separation",
        _report_snapshot_and_adj_claim_keep_replay_separate,
    )
    suite.add(
        "sun/public-writers-and-citation-scope",
        _public_writers_store_exact_synthetic_bytes_only,
    )
    suite.add(
        "sun/fixed-output-link-refusal", _fixed_output_writer_rejects_linked_report_leaf
    )
    raise SystemExit(run_main(suite))
