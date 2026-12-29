"""Build a bounded synthetic byte-accounting comparison for NFSv2 READs."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
from typing import Any

from mach_experiment_io import anchor_directory, atomic_write_beneath

ROOT = Path(__file__).resolve().parents[2]
REPORT_DIR = ROOT / "specs/data/papers/experiments/sun-nfsv2"
FIXED_REQUEST_BYTES = 84
FIXED_REPLY_BYTES = 100
FIXED_EXCHANGE_BYTES = FIXED_REQUEST_BYTES + FIXED_REPLY_BYTES
TRANSFER_CAP = 8192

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


def _read_exchange_bytes(length: int) -> int:
    return FIXED_EXCHANGE_BYTES + round_up_4(length)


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
    return {
        "case_id": case_id,
        "range_lengths": list(lengths),
        "gap_bytes": gap,
        "requested_bytes": requested_bytes,
        "client_cap_bytes": client_cap,
        "server_cap_bytes": server_cap,
        "two_exact": {
            "read_ranges": ranges,
            "calls": 2,
            "returned_bytes": requested_bytes,
            "extra_bytes_read": 0,
            "exchange_bytes": exact_cost,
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
            "calls": len(selected_ranges),
            "returned_bytes": returned_bytes,
            "extra_bytes_read": returned_bytes - requested_bytes,
            "exchange_bytes": selected_cost,
        },
    }


def build_report() -> dict[str, Any]:
    cases = [_case_row(*spec) for spec in CASE_SPECS]
    return {
        "format": "sun-nfsv2-range-read-experiment/v1",
        "evidence_kind": "synthetic model output",
        "citation_id": "sun-xdr-onc-rpc-nfsv2-1987-89",
        "protocol_claims": "citation-only; no historical text is experiment evidence",
        "fixed_request_bytes": FIXED_REQUEST_BYTES,
        "fixed_reply_bytes": FIXED_REPLY_BYTES,
        "fixed_exchange_bytes": FIXED_EXCHANGE_BYTES,
        "accounting_rule": "fixed reply includes zero-length opaque marker; add four-byte-rounded payload data",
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
