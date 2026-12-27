"""Resolve paper-claim quotes to byte spans in the CAS source blob and verify them.

Usage: python3 code/specs/data/papers/verify_claims.py
Checks: source blob sha256 matches the registry; every quote resolves
verbatim at a unique byte offset; recorded anchors match the resolved spans.
Prints ledger rows with span hashes.
Exit nonzero on any failure. Stdlib only.
"""

import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def read_verified_blob(path: Path, sha256: str, size: int) -> bytes:
    blob = path.read_bytes()
    if sha256_hex(blob) != sha256 or len(blob) != size:
        raise ValueError(f"{path.name}: hash/size mismatch")
    return blob


def unique_quote_offset(blob: bytes, quote: str) -> int:
    if not quote.strip():
        raise ValueError("quote is empty or whitespace only")
    needle = quote.encode("utf-8")
    start = blob.find(needle)
    if start == -1:
        raise ValueError(f"quote not found: {quote!r}")
    if blob.find(needle, start + 1) != -1:
        raise ValueError(f"quote is ambiguous: {quote!r}")
    return start


def main() -> int:
    registry = json.loads((ROOT / "cas" / "registry.json").read_text())
    failures = 0
    total_spans = 0
    for claims_path in sorted((ROOT / "claims").glob("*.json")):
        claims = json.loads(claims_path.read_text())
        src = registry["sources"][claims["source"]]
        try:
            relative_path = Path(src["local_path"])
            if relative_path.is_absolute():
                raise ValueError("source path must be relative to the papers directory")
            source_path = (ROOT / relative_path).resolve()
            if not source_path.is_relative_to(ROOT) or not source_path.is_file():
                raise ValueError("source path must resolve to a file inside the papers directory")
            blob = read_verified_blob(source_path, src["sha256"], src["bytes"])
        except (OSError, ValueError) as error:
            print(f"FAIL blob {claims['source']}: {error}")
            return 1
        print(f"blob {claims['source']}: sha256 OK ({len(blob)} bytes)")
        for claim in claims["claims"]:
            anchors = claim.get("anchors")
            if "anchors" in claim and (
                not isinstance(anchors, list) or len(anchors) != len(claim["quotes"])
            ):
                print(f"  FAIL {claim['id']}: expected one anchor per quote")
                failures += 1
                continue
            ok = 0
            for index, quote in enumerate(claim["quotes"]):
                try:
                    start = unique_quote_offset(blob, quote)
                except ValueError as error:
                    print(f"  FAIL {claim['id']}: {error}")
                    failures += 1
                    continue
                end = start + len(quote.encode("utf-8"))
                span_hash = sha256_hex(blob[start:end])
                if anchors is not None and anchors[index] != {
                    "start_byte": start,
                    "end_byte": end,
                    "span_sha256": span_hash,
                }:
                    print(f"  FAIL {claim['id']}: anchor {index + 1} does not match")
                    failures += 1
                    continue
                total_spans += 1
                ok += 1
                print(f"  ok {claim['id']} [{start}:{end}] sha256:{span_hash[:16]}")
            status = "grounded" if ok == len(claim["quotes"]) else "UNVERIFIED"
            print(f"  {claim['id']}: {status} ({ok}/{len(claim['quotes'])} spans)")
    print(f"spans verified: {total_spans}, failures: {failures}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
