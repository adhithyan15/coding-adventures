#!/usr/bin/env python3
"""Run exact clean controls for checkpoint fragment marker and tail checks."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "fragments.go"
GO = os.environ.get("GO", "go")
MARKER = "if !page.Programmed || page.Bytes[PayloadSize] != 0 {"
TAIL = "if i == count-1 {"
TEST = "TestUnpackErrorPrecedenceAndFrameValidation"
PACK_TEST = "TestPackFrameEmitsCommitMarkerAndErasedTail"
PACK_MARKER = "pages[i][PayloadSize] = 0"
PACK_PADDING = "pages[i][j] = 0xff"

def run(label: str, passed: bool, marker: str, test: str = TEST) -> None:
    result = subprocess.run(
        [GO, "test", "-v", "-count=1", "-run", f"^{test}$", "./..."],
        check=False, cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        env={**os.environ, "GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=1"},
    )
    clean = result.returncode == 0 and f"--- PASS: {test}" in result.stdout
    mutant = result.returncode != 0 and f"--- FAIL: {test}" in result.stdout and marker in result.stdout
    if (passed and not clean) or (not passed and not mutant):
        print(f"{label}: unexpected outcome\n{result.stdout}", file=sys.stderr)
        raise SystemExit(1)
    print(f"{label}: {'PASS' if passed else 'EXPECTED-FAIL'} ({test})")

def main() -> None:
    original = SOURCE.read_bytes()
    digest = hashlib.sha256(original).hexdigest()
    try:
        run("clean-marker-control", True, "")
        changed = original.replace(MARKER.encode(), b"if !page.Programmed {")
        if changed == original: raise SystemExit("marker mutation anchor missing")
        SOURCE.write_bytes(changed)
        run("fragment-marker-bypass-mutant", False, "marker=")
        SOURCE.write_bytes(original)

        run("clean-pack-marker-control", True, "", PACK_TEST)
        changed = original.replace(PACK_MARKER.encode(), b"pages[i][PayloadSize] = 0xff")
        if changed == original: raise SystemExit("pack marker mutation anchor missing")
        SOURCE.write_bytes(changed)
        run("pack-marker-mutant", False, "commit marker", PACK_TEST)
        SOURCE.write_bytes(original)

        run("clean-pack-padding-control", True, "", PACK_TEST)
        changed = original.replace(PACK_PADDING.encode(), b"pages[i][j] = 0x00")
        if changed == original: raise SystemExit("pack padding mutation anchor missing")
        SOURCE.write_bytes(changed)
        run("pack-padding-mutant", False, "erased padding byte", PACK_TEST)
        SOURCE.write_bytes(original)

        run("clean-tail-control", True, "")
        changed = original.replace(TAIL.encode(), b"if false && i == count-1 {")
        if changed == original: raise SystemExit("tail mutation anchor missing")
        SOURCE.write_bytes(changed)
        run("final-tail-ignored-mutant", False, "padding=")
    finally:
        SOURCE.write_bytes(original)
    if hashlib.sha256(SOURCE.read_bytes()).hexdigest() != digest:
        raise SystemExit("runtime source did not restore exactly")
    print(f"production-sha256={digest}")

if __name__ == "__main__": main()
