"""Run a finite synthetic eager-copy versus two-owner COW message model."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
from typing import Any

from mach_experiment_io import (
    anchor_directory,
    atomic_write_beneath,
    read_beneath,
)

ROOT = Path(__file__).resolve().parents[2]
REPORT_DIR = ROOT / "specs/data/papers/experiments/mach-1986"
MESSAGE_BYTES = 16_384
PAGE_SIZES = (1_024, 4_096, 16_384)
WRITE_SCHEDULES = (
    ("empty", (), ()),
    ("a-first-byte", (0,), ()),
    ("b-first-byte", (), (0,)),
    ("repeated-page", (0, 0), (0,)),
    ("page-boundary", (4_095,), (4_096,)),
    ("dense-b", (), tuple(range(0, MESSAGE_BYTES, 1_024))),
)
EAGER = "eager"
COPY_ON_WRITE = "copy_on_write"
POLICIES = (EAGER, COPY_ON_WRITE)
UNIT_COSTS = {
    "cost_per_byte": 1,
    "cost_per_byte_unit": "synthetic cost units per payload byte",
    "extra_mapping_cost": 1,
    "extra_mapping_cost_unit": "synthetic cost units per initially shared page",
    "split_cost": 1,
    "split_cost_unit": "synthetic cost units per split page",
}


def _initial_pages(page_size: int) -> list[bytearray]:
    if page_size not in PAGE_SIZES:
        raise ValueError(f"unsupported page size: {page_size}")
    return [
        bytearray(
            (offset + page_index * page_size) % 251 for offset in range(page_size)
        )
        for page_index in range(MESSAGE_BYTES // page_size)
    ]


def _flatten(pages: list[bytearray]) -> bytes:
    return b"".join(pages)


def _write_tag(owner: str, write_index: int) -> int:
    if owner not in ("A", "B") or not 0 <= write_index < 64:
        raise ValueError("write tag is outside the fixed synthetic schedule")
    return (0xA0 if owner == "A" else 0xC0) + write_index


def _live_frames(sender: list[bytearray], message: list[bytearray]) -> int:
    return len({id(page) for page in (*sender, *message)})


def simulate_policy(
    page_size: int,
    a_offsets: tuple[int, ...],
    b_offsets: tuple[int, ...],
    policy: str,
) -> dict[str, Any]:
    """Simulate owner writes and retain exact byte views for independent tests."""
    if policy not in POLICIES:
        raise ValueError(f"unsupported copy policy: {policy}")
    for owner, offsets in (("A", a_offsets), ("B", b_offsets)):
        if any(
            type(offset) is not int or not 0 <= offset < MESSAGE_BYTES
            for offset in offsets
        ):
            raise ValueError(f"{owner} write offset is outside the message")

    sender_pages = _initial_pages(page_size)
    if policy == EAGER:
        message_pages = [bytearray(page) for page in sender_pages]
        copied_bytes = MESSAGE_BYTES
    else:
        message_pages = sender_pages.copy()
        copied_bytes = 0
    split_pages: set[int] = set()
    peak_frames = _live_frames(sender_pages, message_pages)
    event_states: list[dict[str, Any]] = []

    def observe(event: str, current_message: list[bytearray]) -> None:
        nonlocal peak_frames
        peak_frames = max(peak_frames, _live_frames(sender_pages, current_message))
        event_states.append(
            {
                "event": event,
                "sender": _flatten(sender_pages),
                "message": _flatten(current_message),
            }
        )

    observe("post", message_pages)
    for write_index, offset in enumerate(a_offsets):
        page_index = offset // page_size
        if (
            policy == COPY_ON_WRITE
            and sender_pages[page_index] is message_pages[page_index]
        ):
            sender_pages[page_index] = bytearray(sender_pages[page_index])
            copied_bytes += page_size
            split_pages.add(page_index)
        sender_pages[page_index][offset % page_size] = _write_tag("A", write_index)
        observe(f"a-write-{write_index}", message_pages)

    receiver_pages = message_pages
    observe("deliver", receiver_pages)
    for write_index, offset in enumerate(b_offsets):
        page_index = offset // page_size
        if (
            policy == COPY_ON_WRITE
            and sender_pages[page_index] is receiver_pages[page_index]
        ):
            receiver_pages[page_index] = bytearray(receiver_pages[page_index])
            copied_bytes += page_size
            split_pages.add(page_index)
        receiver_pages[page_index][offset % page_size] = _write_tag("B", write_index)
        observe(f"b-write-{write_index}", receiver_pages)

    return {
        "policy": policy,
        "payload_bytes_copied": copied_bytes,
        "split_pages": len(split_pages),
        "peak_live_payload_frames": peak_frames,
        "event_states": event_states,
    }


def _case_row(
    page_size: int, name: str, a_offsets: tuple[int, ...], b_offsets: tuple[int, ...]
) -> dict[str, Any]:
    eager = simulate_policy(page_size, a_offsets, b_offsets, EAGER)
    cow = simulate_policy(page_size, a_offsets, b_offsets, COPY_ON_WRITE)
    initial_pages = MESSAGE_BYTES // page_size
    copy_bytes_saved = eager["payload_bytes_copied"] - cow["payload_bytes_copied"]
    costs = dict(UNIT_COSTS)
    costs["eager_cost"] = MESSAGE_BYTES * costs["cost_per_byte"]
    costs["cow_cost"] = (
        cow["payload_bytes_copied"] * costs["cost_per_byte"]
        + initial_pages * costs["extra_mapping_cost"]
        + cow["split_pages"] * costs["split_cost"]
    )
    costs["strict_win"] = costs["eager_cost"] > costs["cow_cost"]
    return {
        "case_id": f"p{page_size}-{name}",
        "page_size": page_size,
        "schedule": name,
        "writes_a": list(a_offsets),
        "writes_b": list(b_offsets),
        "initial_shared_pages": initial_pages,
        "split_pages": cow["split_pages"],
        "eager": {
            "payload_bytes_copied": eager["payload_bytes_copied"],
            "peak_live_payload_frames": eager["peak_live_payload_frames"],
            "event_views": _event_digests(eager["event_states"]),
        },
        "copy_on_write": {
            "payload_bytes_copied": cow["payload_bytes_copied"],
            "peak_live_payload_frames": cow["peak_live_payload_frames"],
            "event_views": _event_digests(cow["event_states"]),
        },
        "copy_bytes_saved": copy_bytes_saved,
        "unit_cost_scenario": costs,
    }


def _event_digests(states: list[dict[str, Any]]) -> list[dict[str, str]]:
    return [
        {
            "event": state["event"],
            "sender_sha256": hashlib.sha256(state["sender"]).hexdigest(),
            "message_sha256": hashlib.sha256(state["message"]).hexdigest(),
        }
        for state in states
    ]


def build_report() -> dict[str, Any]:
    cases = [
        _case_row(page_size, name, a_offsets, b_offsets)
        for page_size in PAGE_SIZES
        for name, a_offsets, b_offsets in WRITE_SCHEDULES
    ]
    totals = {
        "cases": len(cases),
        "initial_shared_pages": sum(row["initial_shared_pages"] for row in cases),
        "split_pages": sum(row["split_pages"] for row in cases),
        "eager_payload_bytes_copied": sum(
            row["eager"]["payload_bytes_copied"] for row in cases
        ),
        "cow_payload_bytes_copied": sum(
            row["copy_on_write"]["payload_bytes_copied"] for row in cases
        ),
        "copy_bytes_saved": sum(row["copy_bytes_saved"] for row in cases),
    }
    return {
        "format": "mach-message-copy-experiment/v1",
        "evidence_kind": "original synthetic model output",
        "citation_id": "paper_mach_1986",
        "message_bytes": MESSAGE_BYTES,
        "initial_byte_rule": "byte_at_i = i % 251",
        "write_tag_rule": "A_j = 0xa0 + j; B_j = 0xc0 + j",
        "cost_formula": "(message_bytes - split_pages * page_size) * cost_per_byte > initial_shared_pages * extra_mapping_cost + split_pages * split_cost",
        "case_count": len(cases),
        "cases": cases,
        "totals": totals,
    }


def render_report() -> bytes:
    return (
        json.dumps(build_report(), ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode("utf-8")


def write_report(output_dir: Path = REPORT_DIR) -> tuple[Path, Path, str]:
    output_dir = Path(output_dir)
    root, output_relative = anchor_directory(ROOT, output_dir)
    report = render_report()
    digest = hashlib.sha256(report).hexdigest()
    report_path = output_dir / "report.json"
    snapshot_path = output_dir / "snapshots" / "sha256" / digest
    atomic_write_beneath(root, output_relative / "report.json", report)
    atomic_write_beneath(
        root, output_relative / "snapshots" / "sha256" / digest, report
    )
    return report_path, snapshot_path, digest


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="check report and digest snapshot freshness",
    )
    args = parser.parse_args()
    expected = render_report()
    digest = hashlib.sha256(expected).hexdigest()
    report_path = REPORT_DIR / "report.json"
    snapshot_path = REPORT_DIR / "snapshots" / "sha256" / digest
    if args.check:
        try:
            if read_beneath(ROOT, report_path.relative_to(ROOT)) != expected:
                parser.exit(1, "Mach report is stale; regenerate it.\n")
            if read_beneath(ROOT, snapshot_path.relative_to(ROOT)) != expected:
                parser.exit(1, "Mach snapshot is stale; regenerate it.\n")
        except OSError as error:
            parser.exit(1, f"Cannot check Mach experiment: {error}\n")
        return 0
    try:
        write_report()
    except (OSError, ValueError) as error:
        parser.exit(1, f"Cannot write Mach experiment: {error}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
