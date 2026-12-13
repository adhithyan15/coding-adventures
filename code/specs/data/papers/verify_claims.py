"""Resolve paper-claim quotes to byte spans in the CAS source blob and verify them.

Usage: python3 code/specs/data/papers/verify_claims.py
Checks: source blob sha256 matches the registry; every quote resolves
verbatim (first hit); every resolved span re-hashes. Prints ledger rows.
Exit nonzero on any failure. Stdlib only.
"""

import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def main() -> int:
    registry = json.loads((ROOT / "cas" / "registry.json").read_text())
    failures = 0
    total_spans = 0
    for claims_path in sorted((ROOT / "claims").glob("*.json")):
        claims = json.loads(claims_path.read_text())
        src = registry["sources"][claims["source"]]
        blob = (ROOT / src["local_path"]).read_bytes()
        want = src["sha256"]
        if sha256_hex(blob) != want or len(blob) != src["bytes"]:
            print(f"FAIL blob {claims['source']}: hash/size mismatch")
            return 1
        print(f"blob {claims['source']}: sha256 OK ({len(blob)} bytes)")
        for claim in claims["claims"]:
            ok = 0
            for quote in claim["quotes"]:
                needle = quote.encode("utf-8")
                start = blob.find(needle)
                if start < 0:
                    print(f"  FAIL {claim['id']}: quote not found: {quote!r}")
                    failures += 1
                    continue
                end = start + len(needle)
                span_hash = sha256_hex(blob[start:end])
                total_spans += 1
                ok += 1
                print(f"  ok {claim['id']} [{start}:{end}] sha256:{span_hash[:16]}")
            status = "grounded" if ok == len(claim["quotes"]) else "UNVERIFIED"
            print(f"  {claim['id']}: {status} ({ok}/{len(claim['quotes'])} spans)")
    print(f"spans verified: {total_spans}, failures: {failures}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
