"""Check that fixed vectors detect altered SST trailer checksums."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "trailer.go"
GO = os.environ.get("GO", "go")


def run_mutation(name: str, old: str, new: str, marker: str, test: str = "TestIndependentLevelDBGoldenVectors") -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if original.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="sst-trailer-mutant-") as temporary:
        directory = Path(temporary)
        mutated = directory / "trailer.go"
        overlay = directory / "overlay.json"
        mutated.write_text(original.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(
            json.dumps({"Replace": {str(SOURCE): str(mutated)}}),
            encoding="utf-8",
        )
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test}$", "."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or marker not in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill the mutant")
        print(f"PASS {name}")


run_mutation(
    "rotate-checksum-left-instead-of-right",
    "bits.RotateLeft32(checksum, -15)",
    "bits.RotateLeft32(checksum, 15)",
    "Encode(",
)
run_mutation(
    "omit-compression-type-from-checksum",
	"maskChecksum(storagecrc32c.Checksum(framed[:len(payload)+1]))",
	"maskChecksum(storagecrc32c.Checksum(payload))",
    "Encode(",
)
run_mutation(
    "accept-oversized-framed-length",
    "if payloadBytes > MaxPayloadBytes {\n\t\treturn 0, ErrPayloadTooLarge\n\t}",
    "if payloadBytes > MaxPayloadBytes {\n\t\treturn payloadBytes + trailerBytes, nil\n\t}",
    "FramedSize(",
    "TestMaximumAndZeroPayloadOwnership",
)
