#!/usr/bin/env python3
"""Check field admission order and borrowed-slice capacity isolation."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "length_prefixed.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="length-prefixed-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "length_prefixed.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8")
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
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


mutation(
    "size-refusal-precedes-missing-payload",
    "if length > maxBytes {\n\t\treturn nil, 0, ErrFieldTooLarge\n\t}\n\n\tavailable := len(input) - prefixBytes\n\tif uint64(length) > uint64(available) {\n\t\treturn nil, 0, ErrShortPayload\n\t}",
    "available := len(input) - prefixBytes\n\tif uint64(length) > uint64(available) {\n\t\treturn nil, 0, ErrShortPayload\n\t}\n\tif length > maxBytes {\n\t\treturn nil, 0, ErrFieldTooLarge\n\t}",
    "TestReadUsesExactLimitAndFieldTooLargePrecedesPayloadAvailability",
    "oversized unavailable field",
)
mutation(
    "borrow-cannot-expose-trailing-input-capacity",
    "input[prefixBytes:consumed:consumed]",
    "input[prefixBytes:consumed]",
    "TestReadReturnsExactBorrowAndLeavesTrailingBytes",
    "field capacity",
)

mutation(
    "encoder-size-refusal-precedes-copy",
    "if uint64(len(field)) > uint64(maxBytes) {\n\t\treturn nil, ErrFieldTooLarge\n\t}",
    "if false {\n\t\treturn nil, ErrFieldTooLarge\n\t}",
    "TestEncodeRefusesOverLimitWithoutMutation",
    "Encode over limit",
)
mutation(
    "encoder-payload-follows-prefix",
    "copy(encoded[len(encodedPrefix):], field)",
    "copy(encoded[:len(field)], field)",
    "TestEncodeReturnsCanonicalDetachedRoundTrip",
    "Encode =",
)
