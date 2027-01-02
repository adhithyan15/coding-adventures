"""Build a bounded synthetic byte-accounting comparison for NFSv2 READs."""

from __future__ import annotations

import argparse
import hashlib
import json
import struct
from pathlib import Path
from typing import Any

from mach_experiment_io import anchor_directory, atomic_write_beneath

ROOT = Path(__file__).resolve().parents[2]
REPORT_DIR = ROOT / "specs/data/papers/experiments/sun-nfsv2"
FIXED_REQUEST_BYTES = 84
FIXED_REPLY_BYTES = 100
FIXED_EXCHANGE_BYTES = FIXED_REQUEST_BYTES + FIXED_REPLY_BYTES
TRANSFER_CAP = 8192
OBJECT_BYTES = bytes(index % 251 for index in range(8193))
TRACE_REDACTION_SENTINEL = "SYNTHETIC-READ-PAYLOAD-REDACTION-TEST"

# Each tuple is a fixed fixture: id, two exact range lengths, gap, client cap,
# and server cap. Expected costs are kept separately in the tests and Adj
# consumer so the producer is not its own oracle.
CASE_SPECS = (
    ("gap-0", (3, 4), 0, TRANSFER_CAP, TRANSFER_CAP),
    ("gap-1", (3, 4), 1, TRANSFER_CAP, TRANSFER_CAP),
    ("gap-2", (3, 4), 2, TRANSFER_CAP, TRANSFER_CAP),
    ("gap-185", (3, 4), 185, TRANSFER_CAP, TRANSFER_CAP),
    ("gap-186", (3, 4), 186, TRANSFER_CAP, TRANSFER_CAP),
    ("cap-8192-fit", (4095, 4096), 1, TRANSFER_CAP, TRANSFER_CAP),
    ("cap-8192-over", (4095, 4096), 2, TRANSFER_CAP, TRANSFER_CAP),
)


def round_up_4(length: int) -> int:
    """Return the data portion's XDR four-byte padding, excluding its count."""
    if type(length) is not int or length < 0:
        raise ValueError("opaque data length must be a non-negative integer")
    return (length + 3) // 4 * 4


def _u32(value: int) -> bytes:
    if type(value) is not int or not 0 <= value <= 0xFFFFFFFF:
        raise ValueError("synthetic XDR u32 must be an unsigned 32-bit integer")
    return struct.pack(">I", value)


def encode_counted_opaque(data: bytes) -> bytes:
    """Encode one XDR counted opaque body, including zero-filled pad bytes."""
    return _u32(len(data)) + data + bytes(round_up_4(len(data)) - len(data))


def encode_read_request(offset: int, count: int) -> bytes:
    """Construct the fixed 84-byte synthetic AUTH_NULL NFSv2 READ request."""
    if type(offset) is not int or offset < 0 or type(count) is not int or count < 0:
        raise ValueError(
            "synthetic READ offset and count must be non-negative integers"
        )
    rpc_call = struct.pack(">10I", 0x01020304, 0, 2, 100003, 2, 6, 0, 0, 0, 0)
    file_handle = bytes(range(32))
    request = rpc_call + file_handle + _u32(offset) + _u32(count) + _u32(count)
    if len(request) != FIXED_REQUEST_BYTES:
        raise AssertionError("synthetic READ request layout is not 84 bytes")
    return request


def encode_read_reply(data: bytes, object_length: int) -> bytes:
    """Construct an accepted READ reply with fattr and counted opaque data."""
    if type(object_length) is not int or object_length < len(data):
        raise ValueError("synthetic file attributes must cover the returned data")
    rpc_reply = struct.pack(">6I", 0x01020304, 1, 0, 0, 0, 0)
    status = _u32(0)
    attributes = (
        1,
        0o644,
        1,
        1000,
        1000,
        object_length,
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
    fixed = rpc_reply + status + b"".join(_u32(value) for value in attributes)
    if len(fixed) + 4 != FIXED_REPLY_BYTES:
        raise AssertionError("synthetic READ reply prefix is not 100 bytes")
    return fixed + encode_counted_opaque(data)


def decode_read_reply_data(reply: bytes) -> bytes:
    """Extract and validate the counted opaque data from a synthetic reply."""
    if len(reply) < FIXED_REPLY_BYTES:
        raise ValueError("synthetic READ reply is shorter than its fixed fields")
    if struct.unpack_from(">I", reply, 24)[0] != 0:
        raise ValueError("synthetic READ reply has a nonzero NFS status")
    length = struct.unpack_from(">I", reply, 96)[0]
    padded_length = round_up_4(length)
    if len(reply) != FIXED_REPLY_BYTES + padded_length:
        raise ValueError("synthetic READ reply has an invalid counted opaque length")
    data = reply[FIXED_REPLY_BYTES : FIXED_REPLY_BYTES + length]
    if any(reply[FIXED_REPLY_BYTES + length :]):
        raise ValueError("synthetic READ reply has nonzero XDR padding")
    return data


def read_range(data: bytes, offset: int, count: int) -> bytes:
    """Return one complete in-bounds slice from the immutable synthetic object."""
    if not isinstance(data, bytes):
        raise TypeError("synthetic READ input must be immutable bytes")
    if type(offset) is not int or type(count) is not int:
        raise TypeError("synthetic READ offset and count must be integers")
    if offset < 0 or count < 0 or offset + count > len(data):
        raise ValueError("synthetic READ range is outside the immutable object")
    return data[offset : offset + count]


def reassemble_requested_ranges(
    wire_payloads: list[bytes],
    wire_ranges: list[dict[str, int]],
    requested_ranges: list[dict[str, int]],
) -> list[bytes]:
    """Project the original reads out of one or more returned wire spans."""
    if len(wire_payloads) != len(wire_ranges):
        raise ValueError("wire payload and range counts differ")
    if any(
        type(item.get("offset")) is not int
        or type(item.get("length")) is not int
        or item["offset"] < 0
        or item["length"] < 0
        or len(payload) != item["length"]
        for payload, item in zip(wire_payloads, wire_ranges)
    ):
        raise ValueError("wire payloads must match valid returned ranges")
    projected: list[bytes] = []
    for requested in requested_ranges:
        start = requested["offset"]
        end = start + requested["length"]
        covering = [
            (payload, wire_range)
            for payload, wire_range in zip(wire_payloads, wire_ranges)
            if wire_range["offset"] <= start
            and end <= wire_range["offset"] + wire_range["length"]
        ]
        if len(covering) != 1:
            raise ValueError(
                "wire responses do not cover one requested range exactly once"
            )
        payload, wire_range = covering[0]
        relative_start = start - wire_range["offset"]
        projected.append(payload[relative_start : relative_start + requested["length"]])
    return projected


def compare_requested_payloads(actual: list[bytes], expected: list[bytes]) -> bool:
    """Check the reconstructed requested reads against direct file slices."""
    return len(actual) == len(expected) and all(
        type(left) is bytes and type(right) is bytes and left == right
        for left, right in zip(actual, expected)
    )


def _read_exchange_bytes(length: int) -> int:
    payload = bytes(length)
    return len(encode_read_request(0, length)) + len(
        encode_read_reply(payload, max(length, len(OBJECT_BYTES)))
    )


def _plan_results(
    wire_ranges: list[dict[str, int]], requested_ranges: list[dict[str, int]]
) -> dict[str, Any]:
    wire_payloads = [
        decode_read_reply_data(
            encode_read_reply(
                read_range(OBJECT_BYTES, item["offset"], item["length"]),
                len(OBJECT_BYTES),
            )
        )
        for item in wire_ranges
    ]
    requested_payloads = reassemble_requested_ranges(
        wire_payloads, wire_ranges, requested_ranges
    )
    direct_payloads = [
        OBJECT_BYTES[item["offset"] : item["offset"] + item["length"]]
        for item in requested_ranges
    ]
    if not compare_requested_payloads(requested_payloads, direct_payloads):
        raise ValueError("selected wire responses do not reconstruct requested bytes")
    return {
        "requested_payload_sha256": [
            hashlib.sha256(payload).hexdigest() for payload in requested_payloads
        ],
        "requested_concatenated_sha256": hashlib.sha256(
            b"".join(requested_payloads)
        ).hexdigest(),
        "wire_payload_sha256": [
            hashlib.sha256(payload).hexdigest() for payload in wire_payloads
        ],
        "wire_concatenated_sha256": hashlib.sha256(b"".join(wire_payloads)).hexdigest(),
    }


def _case_row(
    case_id: str,
    lengths: tuple[int, int],
    gap: int,
    client_cap: int,
    server_cap: int,
) -> dict[str, Any]:
    first_length, second_length = lengths
    if min(first_length, second_length) <= 0 or gap < 0:
        raise ValueError("fixed READ lengths must be positive and the gap non-negative")
    ranges = [
        {"offset": 0, "length": first_length},
        {"offset": first_length + gap, "length": second_length},
    ]
    requested_bytes = first_length + second_length
    span_bytes = first_length + gap + second_length
    exact_cost = sum(_read_exchange_bytes(item["length"]) for item in ranges)
    span_cost = _read_exchange_bytes(span_bytes)
    within_client_cap = span_bytes <= client_cap
    within_server_cap = span_bytes <= server_cap
    strictly_cheaper = span_cost < exact_cost
    span_selected = within_client_cap and within_server_cap and strictly_cheaper
    selected_ranges = [{"offset": 0, "length": span_bytes}] if span_selected else ranges
    returned_bytes = sum(item["length"] for item in selected_ranges)
    selected_cost = sum(
        _read_exchange_bytes(item["length"]) for item in selected_ranges
    )
    exact_results = _plan_results(ranges, ranges)
    selected_results = _plan_results(selected_ranges, ranges)
    return {
        "case_id": case_id,
        "trace_redaction_sentinel": TRACE_REDACTION_SENTINEL,
        "range_lengths": list(lengths),
        "gap_bytes": gap,
        "requested_bytes": requested_bytes,
        "client_cap_bytes": client_cap,
        "server_cap_bytes": server_cap,
        "two_exact": {
            "read_ranges": ranges,
            "requested_ranges": ranges,
            "calls": 2,
            "returned_bytes": requested_bytes,
            "requested_payload_bytes": requested_bytes,
            "extra_bytes_read": 0,
            "exchange_bytes": exact_cost,
            **exact_results,
        },
        "span_candidate": {
            "read_range": {"offset": 0, "length": span_bytes},
            "span_bytes": span_bytes,
            "exchange_bytes": span_cost,
            "within_client_cap": within_client_cap,
            "within_server_cap": within_server_cap,
            "within_caps": within_client_cap and within_server_cap,
            "strictly_cheaper": strictly_cheaper,
            "selected": span_selected,
        },
        "selected": {
            "plan": "one-span" if span_selected else "two-exact",
            "read_ranges": selected_ranges,
            "requested_ranges": ranges,
            "calls": len(selected_ranges),
            "returned_bytes": returned_bytes,
            "requested_payload_bytes": requested_bytes,
            "extra_bytes_read": returned_bytes - requested_bytes,
            "exchange_bytes": selected_cost,
            **selected_results,
        },
    }


def build_report() -> dict[str, Any]:
    cases = [_case_row(*spec) for spec in CASE_SPECS]
    wire_payload = OBJECT_BYTES[:3]
    wire_request = encode_read_request(0, len(wire_payload))
    wire_reply = encode_read_reply(wire_payload, len(OBJECT_BYTES))
    return {
        "format": "sun-nfsv2-range-read-experiment/v1",
        "evidence_kind": "synthetic model output",
        "citation_id": "sun-xdr-onc-rpc-nfsv2-1987-89",
        "protocol_claims": "citation-only; no historical text is experiment evidence",
        "fixed_request_bytes": FIXED_REQUEST_BYTES,
        "fixed_reply_bytes": FIXED_REPLY_BYTES,
        "fixed_exchange_bytes": FIXED_EXCHANGE_BYTES,
        "accounting_rule": "fixed reply includes zero-length opaque marker; add four-byte-rounded payload data",
        "synthetic_object": {
            "length_bytes": len(OBJECT_BYTES),
            "byte_rule": "byte_at_i = i % 251",
        },
        "trace_redaction_note": "the per-case marker is artificial test text used only to confirm sensitive trace redaction",
        "wire_example": {
            "payload_hex": wire_payload.hex(),
            "opaque_hex": encode_counted_opaque(wire_payload).hex(),
            "request_hex": wire_request.hex(),
            "reply_hex": wire_reply.hex(),
            "request_bytes": len(wire_request),
            "reply_fixed_bytes": FIXED_REPLY_BYTES,
            "reply_bytes": len(wire_reply),
            "exchange_bytes": len(wire_request) + len(wire_reply),
        },
        "strict_selection_rule": "span fits both caps and costs strictly fewer modeled exchange bytes",
        "case_count": len(cases),
        "semantic_assessment": {
            "claim_id": "coalescing_always_saves_bytes",
            "status": "refuted",
            "counterexample_case": "gap-186",
            "replay_note": "ADJ replay verdict is separate from this semantic assessment",
        },
        "cases": cases,
    }


def render_report() -> bytes:
    return (
        json.dumps(build_report(), ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode("utf-8")


def write_report(output_dir: Path = REPORT_DIR) -> tuple[Path, Path, str]:
    output_dir = Path(output_dir)
    root, relative_dir = anchor_directory(ROOT, output_dir)
    report = render_report()
    digest = hashlib.sha256(report).hexdigest()
    report_relative = relative_dir / "report.json"
    snapshot_relative = relative_dir / "snapshots" / "sha256" / digest
    atomic_write_beneath(root, report_relative, report)
    atomic_write_beneath(root, snapshot_relative, report)
    return (
        output_dir / "report.json",
        output_dir / "snapshots" / "sha256" / digest,
        digest,
    )


def main() -> int:
    from sun_nfsv2_read_experiment_adj import write_adj_outputs

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="check generated files")
    args = parser.parse_args()
    expected_report = render_report()
    if args.check:
        from sun_nfsv2_read_experiment_adj import read_experiment_report

        try:
            report = read_experiment_report(REPORT_DIR)
            if report != expected_report:
                parser.exit(
                    1, "NFSv2 report is stale; regenerate the synthetic report.\n"
                )
            if not write_adj_outputs(report, REPORT_DIR, check=True):
                parser.exit(1, "NFSv2 Adj files are stale; regenerate them.\n")
        except (OSError, ValueError) as error:
            parser.exit(1, f"Cannot check NFSv2 experiment: {error}\n")
        return 0
    write_report(REPORT_DIR)
    report = expected_report
    write_adj_outputs(report, REPORT_DIR)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
