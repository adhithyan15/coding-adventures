"""Render Adj inputs only from independently checked synthetic NFS bytes."""

from __future__ import annotations

import hashlib
import json
import struct
from pathlib import Path
from typing import Any

from mach_experiment_io import anchor_directory, atomic_write_beneath, read_beneath

ROOT = Path(__file__).resolve().parents[2]
REPORT_DIR = ROOT / "specs/data/papers/experiments/sun-nfsv2"
OUTPUT_NAMES = (
    "sun-nfsv2.dictionary.adj",
    "sun-nfsv2.rulebook.adj",
    "sun-nfsv2.query.adj",
)
_ORACLE_SPECS = (
    ("gap-0", (3, 4), 0, 8192, 8192),
    ("gap-1", (3, 4), 1, 8192, 8192),
    ("gap-2", (3, 4), 2, 8192, 8192),
    ("gap-185", (3, 4), 185, 8192, 8192),
    ("gap-186", (3, 4), 186, 8192, 8192),
    ("cap-8192-fit", (4095, 4096), 1, 8192, 8192),
    ("cap-8192-over", (4095, 4096), 2, 8192, 8192),
)
_TRACE_SENTINEL = "SYNTHETIC-READ-PAYLOAD-REDACTION-TEST"


def _no_duplicate_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON field: {key}")
        result[key] = value
    return result


def _exact(actual: Any, expected: Any, label: str) -> None:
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
        raise ValueError(f"{label} differs from the independent experiment oracle")


def _oracle_case(
    case_id: str,
    lengths: tuple[int, int],
    gap: int,
    client_cap: int,
    server_cap: int,
) -> dict[str, Any]:
    first, second = lengths
    offset = first + gap
    span = offset + second
    exact_ranges = [
        {"offset": 0, "length": first},
        {"offset": offset, "length": second},
    ]
    exact_cost = 368 + ((first + 3) // 4 * 4) + ((second + 3) // 4 * 4)
    span_cost = 184 + ((span + 3) // 4 * 4)
    fits_client = span <= client_cap
    fits_server = span <= server_cap
    wins = span_cost < exact_cost
    selected_span = fits_client and fits_server and wins
    selected_ranges = [{"offset": 0, "length": span}] if selected_span else exact_ranges
    selected_bytes = sum(item["length"] for item in selected_ranges)
    selected_cost = sum(
        184 + ((item["length"] + 3) // 4 * 4) for item in selected_ranges
    )
    requested = first + second
    object_bytes = bytes(index % 251 for index in range(8193))

    def results(wire_ranges: list[dict[str, int]]) -> dict[str, Any]:
        wire_payloads = [
            object_bytes[item["offset"] : item["offset"] + item["length"]]
            for item in wire_ranges
        ]
        requested_payloads = []
        for requested in exact_ranges:
            start = requested["offset"]
            end = start + requested["length"]
            matches = [
                payload[start - wire["offset"] : end - wire["offset"]]
                for payload, wire in zip(wire_payloads, wire_ranges)
                if wire["offset"] <= start and end <= wire["offset"] + wire["length"]
            ]
            if len(matches) != 1:
                raise AssertionError("oracle wire ranges must cover each request once")
            requested_payloads.extend(matches)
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
            "wire_concatenated_sha256": hashlib.sha256(
                b"".join(wire_payloads)
            ).hexdigest(),
        }

    exact_results = results(exact_ranges)
    selected_results = results(selected_ranges)
    return {
        "case_id": case_id,
        "trace_redaction_sentinel": _TRACE_SENTINEL,
        "range_lengths": [first, second],
        "gap_bytes": gap,
        "requested_bytes": requested,
        "client_cap_bytes": client_cap,
        "server_cap_bytes": server_cap,
        "two_exact": {
            "read_ranges": exact_ranges,
            "requested_ranges": exact_ranges,
            "calls": 2,
            "returned_bytes": requested,
            "requested_payload_bytes": requested,
            "extra_bytes_read": 0,
            "exchange_bytes": exact_cost,
            **exact_results,
        },
        "span_candidate": {
            "read_range": {"offset": 0, "length": span},
            "span_bytes": span,
            "exchange_bytes": span_cost,
            "within_client_cap": fits_client,
            "within_server_cap": fits_server,
            "within_caps": fits_client and fits_server,
            "strictly_cheaper": wins,
            "selected": selected_span,
        },
        "selected": {
            "plan": "one-span" if selected_span else "two-exact",
            "read_ranges": selected_ranges,
            "requested_ranges": exact_ranges,
            "calls": len(selected_ranges),
            "returned_bytes": selected_bytes,
            "requested_payload_bytes": requested,
            "extra_bytes_read": selected_bytes - requested,
            "exchange_bytes": selected_cost,
            **selected_results,
        },
    }


def _expected_report() -> dict[str, Any]:
    cases = [_oracle_case(*spec) for spec in _ORACLE_SPECS]
    rpc_call = bytes.fromhex(
        "010203040000000000000002000186a3000000020000000600000000000000000000000000000000"
    )
    read_args = bytes(range(32)) + struct.pack(">3I", 0, 3, 3)
    request = rpc_call + read_args
    rpc_reply = bytes.fromhex("010203040000000100000000000000000000000000000000")
    attributes = struct.pack(
        ">17I",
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
    status = struct.pack(">I", 0)
    counted = bytes.fromhex("0000000300010200")
    reply = rpc_reply + status + attributes + counted
    wire_payload = bytes.fromhex("000102")
    return {
        "format": "sun-nfsv2-range-read-experiment/v1",
        "evidence_kind": "synthetic model output",
        "citation_id": "sun-xdr-onc-rpc-nfsv2-1987-89",
        "protocol_claims": "citation-only; no historical text is experiment evidence",
        "fixed_request_bytes": 84,
        "fixed_reply_bytes": 100,
        "fixed_exchange_bytes": 184,
        "accounting_rule": "fixed reply includes zero-length opaque marker; add four-byte-rounded payload data",
        "synthetic_object": {
            "length_bytes": 8193,
            "byte_rule": "byte_at_i = i % 251",
        },
        "trace_redaction_note": "the per-case marker is artificial test text used only to confirm sensitive trace redaction",
        "wire_example": {
            "payload_hex": wire_payload.hex(),
            "opaque_hex": counted.hex(),
            "request_hex": request.hex(),
            "reply_hex": reply.hex(),
            "request_bytes": 84,
            "reply_fixed_bytes": 100,
            "reply_bytes": 104,
            "exchange_bytes": 188,
        },
        "strict_selection_rule": "span fits both caps and costs strictly fewer modeled exchange bytes",
        "case_count": 7,
        "semantic_assessment": {
            "claim_id": "coalescing_always_saves_bytes",
            "status": "refuted",
            "counterexample_case": "gap-186",
            "replay_note": "ADJ replay verdict is separate from this semantic assessment",
        },
        "cases": cases,
    }


def _quote(report: bytes, row: dict[str, Any]) -> str:
    canonical = json.dumps(row, ensure_ascii=False, indent=2, sort_keys=True)
    encoded = "\n".join("    " + line for line in canonical.splitlines()).encode(
        "utf-8"
    )
    if report.count(encoded) != 1:
        raise ValueError("canonical NFS case must occur exactly once in report bytes")
    offset = report.find(encoded)
    digest = hashlib.sha256(report).hexdigest()
    escaped = encoded.decode("utf-8").replace("\\", "\\\\").replace('"', '\\"')
    escaped = escaped.replace("\n", "\\n").replace("\t", "\\t")
    return f'quote "{escaped}" at {offset} snapshot "{digest}"'


def render_from(report: bytes) -> tuple[str, str, str]:
    """Validate every serialized field before producing anchored Adj input."""
    digest = hashlib.sha256(report).hexdigest()
    try:
        document = json.loads(
            report.decode("utf-8"), object_pairs_hook=_no_duplicate_keys
        )
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ValueError(f"invalid NFS experiment JSON: {error}") from error
    if type(document) is not dict:
        raise ValueError("NFS experiment report root must be an object")
    _exact(document, _expected_report(), "report")
    canonical = (
        json.dumps(document, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode("utf-8")
    if report != canonical:
        raise ValueError("NFS experiment report is not in canonical byte form")
    rows = {row["case_id"]: row for row in document["cases"]}
    adjacent = rows["gap-0"]
    counterexample = rows["gap-186"]
    adjacent_pin = _quote(report, adjacent)
    counterexample_pin = _quote(report, counterexample)

    dictionary = "\n".join(
        [
            f"% Generated only from synthetic report bytes sha256:{digest}.",
            "dictionary sun_nfsv2_range_vocab {",
            "    define adjacent_exact_bytes : finding",
            "    define adjacent_span_bytes : finding",
            "    define adjacent_saving_bytes : finding",
            "    define adjacent_gap1_exact_bytes : finding",
            "    define adjacent_gap1_span_bytes : finding",
            "    define adjacent_gap1_saving_bytes : finding",
            "    define gap_186_exact_bytes : finding",
            "    define gap_186_span_candidate_bytes : finding",
            "    define gap_186_selected_bytes : finding",
            "    define coalescing_always_saves_bytes : hypothesis",
            "}",
            "",
        ]
    )
    rulebook = "\n".join(
        [
            "% The first rule intentionally overgeneralizes from adjacent synthetic ranges.",
            "% semantic_verdict=refuted is recorded separately from ADJ replay outcomes.",
            'import "sun-nfsv2.dictionary.adj"',
            "formulabook sun_nfsv2_range_formula {",
            "    formula adjacent_saving_bytes(adjacent_exact_bytes, adjacent_span_bytes) = adjacent_exact_bytes - adjacent_span_bytes",
            f'        source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"        {adjacent_pin}",
            "    formula adjacent_gap1_saving_bytes(adjacent_gap1_exact_bytes, adjacent_gap1_span_bytes) = adjacent_gap1_exact_bytes - adjacent_gap1_span_bytes",
            f'        source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"        {_quote(report, rows['gap-1'])}",
            "}",
            "rulebook sun_nfsv2_range_claims {",
            "    use sun_nfsv2_range_vocab",
            "    prior 0.5 for coalescing_always_saves_bytes",
            f'        source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"        {adjacent_pin}",
            "    contributes 1000000 from adjacent_saving_bytes(adjacent_exact_bytes, adjacent_span_bytes) == 184 to coalescing_always_saves_bytes",
            f'        source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"        {adjacent_pin}",
            "    contributes 1000000 from adjacent_gap1_saving_bytes(adjacent_gap1_exact_bytes, adjacent_gap1_span_bytes) == 184 to coalescing_always_saves_bytes",
            f'        source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"        {_quote(report, rows['gap-1'])}",
            "}",
            "",
        ]
    )
    query = "\n".join(
        [
            "% ADJ replay status and the independently recorded semantic verdict are separate.",
            'import "sun-nfsv2.rulebook.adj"',
            "use sun_nfsv2_range_vocab",
            "observe adjacent_exact_bytes(376)",
            f'    source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"    {adjacent_pin}",
            "observe adjacent_span_bytes(192)",
            f'    source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"    {adjacent_pin}",
            "observe adjacent_saving_bytes(184)",
            f'    source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"    {adjacent_pin}",
            "observe adjacent_gap1_exact_bytes(376)",
            f'    source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"    {_quote(report, rows['gap-1'])}",
            "observe adjacent_gap1_span_bytes(192)",
            f'    source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"    {_quote(report, rows['gap-1'])}",
            "observe adjacent_gap1_saving_bytes(184)",
            f'    source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"    {_quote(report, rows['gap-1'])}",
            "observe gap_186_exact_bytes(376)",
            f'    source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"    {counterexample_pin}",
            "observe gap_186_span_candidate_bytes(380)",
            f'    source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"    {counterexample_pin}",
            "observe gap_186_selected_bytes(376)",
            f'    source "Synthetic NFSv2 report sha256:{digest}" trust empirical',
            f"    {counterexample_pin}",
            "? coalescing_always_saves_bytes",
            "",
        ]
    )
    return dictionary, rulebook, query


def read_experiment_report(output_dir: Path = REPORT_DIR) -> bytes:
    root, relative_dir = anchor_directory(ROOT, output_dir)
    report = read_beneath(root, relative_dir / "report.json")
    digest = hashlib.sha256(report).hexdigest()
    snapshot = read_beneath(root, relative_dir / "snapshots" / "sha256" / digest)
    if snapshot != report:
        raise ValueError("NFS report and byte-addressed snapshot differ")
    render_from(report)
    return report


def write_adj_outputs(
    report: bytes, output_dir: Path, *, check: bool = False
) -> tuple[Path, ...] | bool:
    outputs = render_from(report)
    root, relative_dir = anchor_directory(ROOT, Path(output_dir))
    if check:
        try:
            return all(
                read_beneath(root, relative_dir / name) == content.encode("utf-8")
                for name, content in zip(OUTPUT_NAMES, outputs)
            )
        except (OSError, ValueError):
            return False
    for name, content in zip(OUTPUT_NAMES, outputs):
        atomic_write_beneath(root, relative_dir / name, content.encode("utf-8"))
    return tuple(Path(output_dir) / name for name in OUTPUT_NAMES)
