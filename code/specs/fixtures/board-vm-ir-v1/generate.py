#!/usr/bin/env python3
"""Generate independent TFV tables for the two CALL operand domains."""
from __future__ import annotations

import argparse
import hashlib
from pathlib import Path

FIXTURE_DIR = Path(__file__).resolve().parent


def table_bytes(constructor: str, width: int) -> bytes:
    """Encode each constructor operand and expected Option value as TFV text."""
    rows = ["tfv 1"]
    constructor_hex = constructor.encode("ascii").hex()
    for identifier in range(1 << width):
        op = f"L2 S{constructor_hex} L1 I{identifier}"
        want = f"L1 I{identifier}"
        rows.append(f"call-{identifier} R2 Kop {op} Kwant {want}")
    return ("\n".join(rows) + "\n").encode("ascii")


def expected_tables() -> dict[str, bytes]:
    """Return explicit independent tables; no Rust code is imported or called."""
    return {
        "call-u8.tfv": table_bytes("CallU8", 8),
        "call-u16.tfv": table_bytes("CallU16", 16),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="refuse stale or missing fixture bytes")
    parser.add_argument(
        "--fixture-dir",
        type=Path,
        default=FIXTURE_DIR,
        help="directory to check or write (defaults to this fixture directory)",
    )
    args = parser.parse_args()
    failed = False
    for name, expected in expected_tables().items():
        path = args.fixture_dir / name
        digest = hashlib.sha256(expected).hexdigest()
        if args.check:
            try:
                actual = path.read_bytes() if path.is_file() and not path.is_symlink() else None
            except OSError:
                actual = None
            if actual != expected:
                print(f"stale or missing fixture: {path}")
                failed = True
            else:
                print(f"{name}: {len(expected)} bytes sha256={digest}")
        else:
            path.write_bytes(expected)
            print(f"wrote {name}: {len(expected)} bytes sha256={digest}")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
