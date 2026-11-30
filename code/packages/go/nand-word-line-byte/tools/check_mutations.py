#!/usr/bin/env python3
"""Run exact controls for DB03c1 byte-line composition mistakes."""
from __future__ import annotations

import hashlib
import os
import subprocess
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "word_line.go"
GO = os.environ.get("GO", "go")
ENV = os.environ.copy()
ENV.update({"GOPROXY": "off", "GOWORK": "off", "GOFLAGS": "-p=1", "GOMAXPROCS": "2"})


def run(test: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{test}$", "./..."],
        cwd=PACKAGE,
        env=ENV,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    cases = (
        (
            "TestEveryByteAcrossMultipleWidthsAndDB01",
            "reversed bit order",
            b"observation.Byte |= lower.Bit << uint(bitLine)",
            b"observation.Byte |= lower.Bit << uint(BitLines-1-bitLine)",
            "byte=0x01 got=0x80",
        ),
        (
            "TestSameWordLineAcrossEveryString",
            "different word line used per string",
            b"nandslcstring.Sense(strings[bitLine], wordLine, passMilliVolts)",
            b"nandslcstring.Sense(strings[bitLine], wordLine+int64(bitLine), passMilliVolts)",
            "line 1 selected bit=0, packed byte=0xfd",
        ),
        (
            "TestSelectedBitIsSuppressedByPassCutoff",
            "selected bit packed past pass cutoff",
            b"observation.Byte |= lower.Bit << uint(bitLine)",
            b"observation.Byte |= lower.SelectedBit << uint(bitLine)",
            "got=0xff, want=0xfe",
        ),
    )
    for test, label, anchor, replacement, witness in cases:
        clean = run(test)
        pass_marker = f"--- PASS: {test}"
        if clean.returncode != 0 or pass_marker not in clean.stdout:
            raise SystemExit(f"clean control failed: {label}\n{clean.stdout}")
        print(f"clean control PASS: {pass_marker}")
        if original.count(anchor) != 1:
            raise SystemExit(f"mutation anchor is not unique: {label}")
        try:
            SOURCE.write_bytes(original.replace(anchor, replacement, 1))
            mutant = run(test)
            fail_marker = f"--- FAIL: {test}"
            if mutant.returncode == 0 or fail_marker not in mutant.stdout or witness not in mutant.stdout:
                raise SystemExit(f"mutation survived or exact witness missing: {label}\n{mutant.stdout}")
            print(f"mutant killed: {label}; {fail_marker}; witness={witness}")
        finally:
            SOURCE.write_bytes(original)
        if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
            raise SystemExit(f"runtime source failed to restore after {label}")
    print(f"DB03c1 mutation controls passed; word_line.go sha256={digest}")


if __name__ == "__main__":
    main()
