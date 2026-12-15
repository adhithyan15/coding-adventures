"""Explicit host-reader application boundary for pure inventory data decoding."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ver35_candidate import CandidateError, _read_identity
from ver35_definitions import (
    DESCRIPTION_SCHEMA,
    MAX_BYTES,
    InventoryError,
    _crate,
    decode_inventory,
)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", required=True)
    parser.add_argument("--profile", required=True)
    args = parser.parse_args(argv)
    try:
        _crate(args.profile)
        _, payload = _read_identity(Path(args.input), MAX_BYTES, collect=True)
        report = decode_inventory(payload, profile=args.profile).describe()
    except (InventoryError, CandidateError, OSError, ValueError, TypeError) as error:
        reason = str(error) if isinstance(error, InventoryError) else "definition inventory input refused"
        print(json.dumps({"schema": DESCRIPTION_SCHEMA, "eligibility": "not-evaluated",
                          "capability_verdict": "not-evaluated", "semantic_completeness": "not-established",
                          "status": "unavailable-or-failed", "reason": reason}, sort_keys=True))
        return 1
    print(json.dumps(report, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
