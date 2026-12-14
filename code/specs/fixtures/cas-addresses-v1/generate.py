"""Generate cas-addresses-v1 vectors from the hashlib oracle.

Ground truth is Python's hashlib (stdlib SHA-256), independent of every CAS
lane under test. Inputs cover the empty message, SHA-256 padding edges
(55/56/57 bytes), block/Jumbo sizes, hostile bytes (NUL, 0xFF), and
multi-byte UTF-8. Rerun to regenerate vectors.json byte-identically.
"""

import base64
import hashlib
import json
from pathlib import Path

CASES = [
    ("empty", b""),
    ("abc", b"abc"),
    ("pad55", b"a" * 55),
    ("pad56", b"a" * 56),
    ("pad57", b"a" * 57),
    ("block64", b"a" * 64),
    ("kilo", b"a" * 1000),
    ("zeros8", b"\x00" * 8),
    ("ff16", b"\xff" * 16),
    ("echar", "é".encode()),
    ("party", "🎉".encode()),
    ("fox", b"The quick brown fox jumps over the lazy dog"),
]


def main() -> None:
    vectors = []
    for vid, raw in CASES:
        try:
            text = raw.decode("utf-8")
            printable = text.isprintable()
        except UnicodeDecodeError:
            printable = False
            text = ""
        entry = {"id": vid, "sha256": hashlib.sha256(raw).hexdigest()}
        if printable:
            entry["input_utf8"] = text
        else:
            entry["input_base64"] = base64.b64encode(raw).decode()
        vectors.append(entry)
    out = Path(__file__).resolve().parent / "vectors.json"
    out.write_text(json.dumps({"vectors": vectors}, indent=2) + "\n")
    print(f"wrote {len(vectors)} vectors to {out}")


if __name__ == "__main__":
    main()
