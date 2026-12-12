#!/usr/bin/env python3
"""Kill ordering, short-write, record-CRC, and verified-EOF mutants."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO = os.environ.get("GO", "go")
ENV = os.environ.copy()
ENV.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2 -mod=readonly", "GOMAXPROCS": "2"})

MUTATIONS = [
    {
        "name": "reject-exact-duplicate-internal-key",
        "old": "if order >= 0 {\n\t\t\treturn writer.fail(ErrUnorderedKey)",
        "new": "if order > 0 {\n\t\t\treturn writer.fail(ErrUnorderedKey)",
        "test": "TestWriterValidationFailureIsStickyAndDoesNotWriteFurther",
        "witness": "duplicate append error=",
    },
    {
        "name": "reject-short-nil-writes",
        "old": "if n != len(data) {\n\t\treturn io.ErrShortWrite",
        "new": "if false {\n\t\treturn io.ErrShortWrite",
        "test": "TestWriterRawAndShortErrorsAreSticky",
        "witness": "Append error=",
    },
    {
        "name": "verify-per-record-crc",
        "old": "if checksum != binary.LittleEndian.Uint32(checksumBytes[:]) {\n\t\treturn memtable.Entry{}, ErrRecordChecksum",
        "new": "if false {\n\t\treturn memtable.Entry{}, ErrRecordChecksum",
        "test": "TestReaderDetectsFrameAggregateAndCountCorruption",
        "witness": "bad record error=",
    },
    {
        "name": "verify-aggregate-before-clean-eof",
        "old": "if reader.aggregate != reader.wantAggregate {\n\t\treturn ErrAggregateChecksum",
        "new": "if false {\n\t\treturn ErrAggregateChecksum",
        "test": "TestReaderDetectsFrameAggregateAndCountCorruption",
        "witness": "aggregate terminal Next=",
    },
]

selected = set(sys.argv[1:])
if selected:
    known = {mutation["name"] for mutation in MUTATIONS}
    unknown = selected - known
    if unknown:
        raise SystemExit(f"unknown mutation name(s): {', '.join(sorted(unknown))}")
    MUTATIONS = [mutation for mutation in MUTATIONS if mutation["name"] in selected]

source = PACKAGE / "run.go"
original = source.read_text(encoding="utf-8")
for mutation in MUTATIONS:
    if original.count(mutation["old"]) != 1:
        raise SystemExit(f"{mutation['name']}: source anchor count changed")
    with tempfile.TemporaryDirectory(prefix="lsm-ordered-run-mutant-") as temporary:
        root = Path(temporary)
        mutated, overlay = root / "run.go", root / "overlay.json"
        mutated.write_text(original.replace(mutation["old"], mutation["new"], 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(source): str(mutated)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{mutation['test']}$", "."],
            cwd=PACKAGE,
            env=ENV,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or mutation["witness"] not in result.stdout or "build failed" in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{mutation['name']}: behavioral witness did not kill the mutant")
    print(f"PASS {mutation['name']}")
