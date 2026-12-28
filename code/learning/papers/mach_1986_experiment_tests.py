"""Independent byte and cost oracles for the synthetic Mach page model."""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import tempfile
from pathlib import Path
from unittest import mock

import mach_experiment_io
from coding_adventures_test_bootstrap import PASS, Suite, raises, run_main
from mach_1986_experiment import (
    EAGER,
    PAGE_SIZES,
    REPORT_DIR,
    WRITE_SCHEDULES,
    render_report,
    simulate_policy,
    write_report,
)
from mach_1986_experiment_adj import (
    OUTPUT_NAMES,
    read_experiment_report,
    render_from,
    write_adj_outputs,
)

MESSAGE_BYTES = 16_384
EXPECTED_PAGE_SIZES = (1_024, 4_096, 16_384)
EXPECTED_SCHEDULES = (
    ("empty", (), ()),
    ("a-first-byte", (0,), ()),
    ("b-first-byte", (), (0,)),
    ("repeated-page", (0, 0), (0,)),
    ("page-boundary", (4_095,), (4_096,)),
    ("dense-b", (), tuple(range(0, MESSAGE_BYTES, 1_024))),
)


def _tag(owner: str, index: int) -> int:
    return (0xA0 if owner == "A" else 0xC0) + index


def _flat_oracle(a_offsets: tuple[int, ...], b_offsets: tuple[int, ...]):
    sender = bytearray(index % 251 for index in range(MESSAGE_BYTES))
    frozen = bytes(sender)
    receiver = bytearray(frozen)
    states = [{"event": "post", "sender": bytes(sender), "message": frozen}]
    for index, offset in enumerate(a_offsets):
        sender[offset] = _tag("A", index)
        states.append(
            {
                "event": f"a-write-{index}",
                "sender": bytes(sender),
                "message": frozen,
            }
        )
    states.append(
        {"event": "deliver", "sender": bytes(sender), "message": bytes(receiver)}
    )
    for index, offset in enumerate(b_offsets):
        receiver[offset] = _tag("B", index)
        states.append(
            {
                "event": f"b-write-{index}",
                "sender": bytes(sender),
                "message": bytes(receiver),
            }
        )
    return states


def _expected_split_count(
    page_size: int, a_offsets: tuple[int, ...], b_offsets: tuple[int, ...]
) -> int:
    return len({offset // page_size for offset in (*a_offsets, *b_offsets)})


def _matrix_matches_independent_bytes_and_counts(_ctx):
    assert PAGE_SIZES == EXPECTED_PAGE_SIZES
    assert WRITE_SCHEDULES == EXPECTED_SCHEDULES
    case_count = 0
    total_splits = total_eager_bytes = total_cow_bytes = 0
    for page_size in EXPECTED_PAGE_SIZES:
        pages = MESSAGE_BYTES // page_size
        for _, a_offsets, b_offsets in EXPECTED_SCHEDULES:
            split_count = _expected_split_count(page_size, a_offsets, b_offsets)
            expected_states = _flat_oracle(a_offsets, b_offsets)
            eager = simulate_policy(page_size, a_offsets, b_offsets, EAGER)
            cow = simulate_policy(page_size, a_offsets, b_offsets, "copy_on_write")
            for actual, policy in ((eager, "eager"), (cow, "copy_on_write")):
                assert actual["policy"] == policy
                assert actual["event_states"] == expected_states
            assert eager["payload_bytes_copied"] == MESSAGE_BYTES
            assert eager["peak_live_payload_frames"] == 2 * pages
            assert cow["split_pages"] == split_count
            assert cow["payload_bytes_copied"] == split_count * page_size
            assert cow["peak_live_payload_frames"] == pages + split_count
            case_count += 1
            total_splits += split_count
            total_eager_bytes += eager["payload_bytes_copied"]
            total_cow_bytes += cow["payload_bytes_copied"]
    assert case_count == 18
    assert (total_splits, total_eager_bytes, total_cow_bytes) == (35, 294_912, 140_288)
    return PASS


def _serialized_matrix_has_independent_cost_and_counterexamples(_ctx):
    report = json.loads(render_report().decode("utf-8"))
    assert report["format"] == "mach-message-copy-experiment/v1"
    assert report["case_count"] == 18
    assert len(report["cases"]) == 18
    ids = [row["case_id"] for row in report["cases"]]
    expected_ids = [
        f"p{page_size}-{schedule}"
        for page_size in EXPECTED_PAGE_SIZES
        for schedule, _, _ in EXPECTED_SCHEDULES
    ]
    assert ids == expected_ids
    assert len(set(ids)) == 18
    expected_cases = [
        (page_size, name, a_offsets, b_offsets)
        for page_size in EXPECTED_PAGE_SIZES
        for name, a_offsets, b_offsets in EXPECTED_SCHEDULES
    ]
    for row, (page_size, name, a_offsets, b_offsets) in zip(
        report["cases"], expected_cases
    ):
        assert type(row["case_id"]) is str
        assert row["case_id"] == f"p{page_size}-{name}"
        assert type(row["page_size"]) is int and row["page_size"] == page_size
        assert type(row["schedule"]) is str
        assert row["schedule"] == name
        assert type(row["writes_a"]) is list
        assert type(row["writes_b"]) is list
        assert all(type(offset) is int for offset in row["writes_a"])
        assert all(type(offset) is int for offset in row["writes_b"])
        assert row["writes_a"] == list(a_offsets)
        assert row["writes_b"] == list(b_offsets)
    assert report["totals"] == {
        "cases": 18,
        "initial_shared_pages": 126,
        "split_pages": 35,
        "eager_payload_bytes_copied": 294_912,
        "cow_payload_bytes_copied": 140_288,
        "copy_bytes_saved": 154_624,
    }

    boundary = next(
        row
        for row in report["cases"]
        if row["page_size"] == 4_096 and row["schedule"] == "page-boundary"
    )
    assert boundary["initial_shared_pages"] == 4
    assert boundary["split_pages"] == 2
    assert boundary["eager"]["payload_bytes_copied"] == 16_384
    assert boundary["copy_on_write"]["payload_bytes_copied"] == 8_192
    assert boundary["copy_bytes_saved"] == 8_192

    dense_rows = [row for row in report["cases"] if row["schedule"] == "dense-b"]
    assert len(dense_rows) == 3
    for row in dense_rows:
        expected_splits = MESSAGE_BYTES // row["page_size"]
        assert row["split_pages"] == expected_splits
        assert row["copy_bytes_saved"] == 0
        assert (
            row["eager"]["payload_bytes_copied"]
            == row["copy_on_write"]["payload_bytes_copied"]
            == MESSAGE_BYTES
        )

    for row, (p, _schedule_name, a_offsets, b_offsets) in zip(
        report["cases"], expected_cases
    ):
        n = MESSAGE_BYTES // p
        expected_s = _expected_split_count(p, a_offsets, b_offsets)
        assert row["initial_shared_pages"] == n
        assert row["split_pages"] == expected_s
        assert row["eager"]["payload_bytes_copied"] == MESSAGE_BYTES
        assert row["copy_on_write"]["payload_bytes_copied"] == expected_s * p
        assert row["eager"]["peak_live_payload_frames"] == 2 * n
        assert row["copy_on_write"]["peak_live_payload_frames"] == n + expected_s
        saved = MESSAGE_BYTES - expected_s * p
        assert row["copy_bytes_saved"] == saved
        cost = row["unit_cost_scenario"]
        assert cost["cost_per_byte_unit"] == "synthetic cost units per payload byte"
        assert (
            cost["extra_mapping_cost_unit"]
            == "synthetic cost units per initially shared page"
        )
        assert cost["split_cost_unit"] == "synthetic cost units per split page"
        for key in ("cost_per_byte", "extra_mapping_cost", "split_cost"):
            assert type(cost[key]) is int and cost[key] >= 0
        lhs = saved * cost["cost_per_byte"]
        rhs = n * cost["extra_mapping_cost"] + expected_s * cost["split_cost"]
        assert cost["strict_win"] is (lhs > rhs)
        assert cost["eager_cost"] == MESSAGE_BYTES * cost["cost_per_byte"]
        assert cost["cow_cost"] == expected_s * p * cost["cost_per_byte"] + rhs
        expected_states = _flat_oracle(a_offsets, b_offsets)
        expected_views = [
            {
                "event": state["event"],
                "sender_sha256": hashlib.sha256(state["sender"]).hexdigest(),
                "message_sha256": hashlib.sha256(state["message"]).hexdigest(),
            }
            for state in expected_states
        ]
        assert row["eager"]["event_views"] == expected_views
        assert row["copy_on_write"]["event_views"] == expected_views
    return PASS


def _report_and_snapshot_are_byte_stable(_ctx):
    first = render_report()
    second = render_report()
    assert first == second
    assert hashlib.sha256(first).hexdigest() in render_from(first)[2]
    with tempfile.TemporaryDirectory() as left, tempfile.TemporaryDirectory() as right:
        left_report, left_snapshot, left_digest = write_report(Path(left))
        right_report, right_snapshot, right_digest = write_report(Path(right))
        assert left_report.read_bytes() == right_report.read_bytes() == first
        assert left_snapshot.read_bytes() == right_snapshot.read_bytes() == first
        assert left_digest == right_digest == hashlib.sha256(first).hexdigest()
        assert left_snapshot.name == right_snapshot.name == left_digest
        assert left.encode() not in first and right.encode() not in first
    return PASS


def _public_generators_confine_and_atomically_replace_fixed_outputs(_ctx):
    expected_report = render_report()
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        output_dir = root / "experiment"
        output_dir.mkdir()
        unrelated = output_dir / "keep-this-file"
        unrelated.write_bytes(b"leave this file alone")

        report_path, snapshot_path, digest = write_report(output_dir)
        assert digest == hashlib.sha256(expected_report).hexdigest()
        assert report_path.read_bytes() == snapshot_path.read_bytes() == expected_report
        assert read_experiment_report(output_dir) == expected_report
        adj_paths = write_adj_outputs(expected_report, output_dir)
        expected_adj = render_from(expected_report)
        assert tuple(path.name for path in adj_paths) == OUTPUT_NAMES
        assert (
            tuple(path.read_text(encoding="utf-8") for path in adj_paths)
            == expected_adj
        )
        assert unrelated.read_bytes() == b"leave this file alone"

        alias = root / "experiment-alias"
        alias.symlink_to(output_dir, target_is_directory=True)
        with raises(ValueError):
            write_report(alias)
        with raises(ValueError):
            write_adj_outputs(expected_report, alias)
        alias.unlink()

        outside = root / "outside-target"
        outside.write_bytes(b"protected sentinel")
        report_path.unlink()
        report_path.symlink_to(outside)
        with raises(ValueError):
            write_report(output_dir)
        assert outside.read_bytes() == b"protected sentinel"
        report_path.unlink()
        report_path.write_bytes(expected_report)

        snapshot_path.unlink()
        snapshot_path.symlink_to(outside)
        with raises(ValueError):
            read_experiment_report(output_dir)
        with raises(ValueError):
            write_report(output_dir)
        assert outside.read_bytes() == b"protected sentinel"
        snapshot_path.unlink()
        snapshot_path.write_bytes(expected_report)

        snapshots = output_dir / "snapshots"
        shutil.rmtree(snapshots)
        snapshots.symlink_to(root, target_is_directory=True)
        with raises(ValueError):
            read_experiment_report(output_dir)
        with raises(ValueError):
            write_report(output_dir)
        snapshots.unlink()
        snapshots.mkdir()
        snapshot_path.parent.mkdir(parents=True)
        snapshot_path.write_bytes(expected_report)

        query_path = output_dir / OUTPUT_NAMES[-1]
        query_path.unlink()
        query_path.symlink_to(outside)
        with raises(ValueError):
            write_adj_outputs(expected_report, output_dir)
        assert outside.read_bytes() == b"protected sentinel"
        assert unrelated.read_bytes() == b"leave this file alone"

    with tempfile.TemporaryDirectory() as temporary:
        output_dir = Path(temporary) / "experiment"
        output_dir.mkdir()
        report_path, _, _ = write_report(output_dir)
        before = report_path.read_bytes()
        with (
            mock.patch.object(
                mach_experiment_io.os,
                "replace",
                side_effect=OSError("injected failure before atomic replacement"),
            ),
            raises(OSError),
        ):
            write_report(output_dir)
        assert report_path.read_bytes() == before
        assert not list(output_dir.rglob("*.tmp-*"))

    with tempfile.TemporaryDirectory() as temporary:
        output_dir = Path(temporary) / "experiment"
        output_dir.mkdir()
        occupied_temp = Path(temporary) / ".report.json.tmp-fixed"
        occupied_temp.write_bytes(b"unowned temporary-name collision")
        with (
            mock.patch.object(
                mach_experiment_io.secrets, "token_hex", return_value="fixed"
            ),
            raises(FileExistsError),
        ):
            mach_experiment_io.atomic_write_beneath(
                Path(temporary), "report.json", b"replacement"
            )
        assert occupied_temp.read_bytes() == b"unowned temporary-name collision"

    with tempfile.TemporaryDirectory() as temporary:
        output_dir = Path(temporary) / "experiment"
        report_path, _, _ = write_report(output_dir)
        report_path.unlink()
        os.mkfifo(report_path)
        with raises(ValueError):
            read_experiment_report(output_dir)
    return PASS


def _citation_and_adj_inputs_use_synthetic_bytes_only(_ctx):
    citation_path = REPORT_DIR.parents[1] / "citations" / "1986-mach.json"
    citation = json.loads(citation_path.read_text(encoding="utf-8"))
    assert citation["paper_id"] == "paper_mach_1986"
    assert citation["title"] == "Mach: A New Kernel Foundation for UNIX Development"
    assert citation["authors"] == [
        "Mike Accetta",
        "Robert Baron",
        "William Bolosky",
        "David Golub",
        "Richard Rashid",
        "Avadis Tevanian",
        "Michael Young",
    ]
    assert citation["claims"] == []
    assert citation["rights_status"] == "citation-only; no redistribution clearance"
    assert citation["full_text_included"] is False
    assert citation["external_ocr_identity"] == {
        "bytes": 1_385_368,
        "sha256": "2085dd60ce1e39ef03f6834fafefeb267131dd2830f27be059e5365a056b9f22",
        "stored": False,
    }
    assert (
        citation["later_practice"]["xnu_revision"]
        == "f6217f891ac0bb64f3d375211650a4c1ff8ca1ea"
    )

    report_bytes = render_report()
    dictionary, rulebook, query = render_from(report_bytes)
    digest = hashlib.sha256(report_bytes).hexdigest()
    for output in (dictionary, rulebook, query):
        assert digest in output
        assert "A New Kernel Foundation" not in output
    assert "boundary_copy_saving" in query
    assert "cow_saves_in_every_case" in query
    assert "dense" in rulebook

    document = json.loads(report_bytes.decode("utf-8"))
    changed = json.loads(json.dumps(document))
    boundary = next(
        row
        for row in changed["cases"]
        if row["page_size"] == 4_096 and row["schedule"] == "page-boundary"
    )
    boundary["copy_on_write"]["payload_bytes_copied"] = 16_384
    mutated = (
        json.dumps(changed, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode()
    with raises(ValueError):
        render_from(mutated)

    for mutate in (
        lambda value: value["cases"][0].__setitem__("case_id", "relabeled"),
        lambda value: value["cases"].append(value["cases"][0]),
        lambda value: value["cases"][0].__setitem__("initial_shared_pages", True),
    ):
        changed = json.loads(report_bytes.decode("utf-8"))
        mutate(changed)
        altered = (
            json.dumps(changed, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
        ).encode()
        with raises(ValueError):
            render_from(altered)

    with raises(ValueError):
        render_from(
            report_bytes.replace(
                b'"format": "mach-message-copy-experiment/v1"',
                b'"format": "mach-message-copy-experiment/v1", "format": "mach-message-copy-experiment/v1"',
                1,
            )
        )
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add(
        "mach/matrix-byte-oracle-and-counts",
        _matrix_matches_independent_bytes_and_counts,
    )
    suite.add(
        "mach/serialized-matrix-cost-and-dense-control",
        _serialized_matrix_has_independent_cost_and_counterexamples,
    )
    suite.add(
        "mach/report-snapshot-reproducibility", _report_and_snapshot_are_byte_stable
    )
    suite.add(
        "mach/fixed-output-io-safety",
        _public_generators_confine_and_atomically_replace_fixed_outputs,
    )
    suite.add(
        "mach/citation-rights-and-adj-scope",
        _citation_and_adj_inputs_use_synthetic_bytes_only,
    )
    raise SystemExit(run_main(suite))
