#!/usr/bin/env python3
"""Run exact clean witnesses and controlled FTCA codec mutants."""
from __future__ import annotations

import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
GO = os.environ.get("GO", "go")

CASES = [
    (
        "checksum",
        "authority.go",
        "TestChecksumMismatchMarker",
        "checksum_mismatch",
        "if binary.LittleEndian.Uint32(frame[48:52]) != crc32.Checksum(frame[:48], castagnoli) {",
        "if false && binary.LittleEndian.Uint32(frame[48:52]) != crc32.Checksum(frame[:48], castagnoli) {",
        1,
    ),
    (
        "generation",
        "authority.go",
        "TestGenerationLowerBoundMarker",
        "generation_nonzero",
        "if record.Generation == 0 {\n\t\treturn Record{}, ErrGeneration\n\t}",
        "if false && record.Generation == 0 {\n\t\treturn Record{}, ErrGeneration\n\t}",
        1,
    ),
    (
        "checkpoint-width",
        "authority.go",
        "TestCheckpointLengthBoundsMarker",
        "checkpoint_length_bounds",
        "if !validCheckpointLength(record.CheckpointLength) {\n\t\treturn Record{}, ErrCheckpointLength\n\t}",
        "if false && !validCheckpointLength(record.CheckpointLength) {\n\t\treturn Record{}, ErrCheckpointLength\n\t}",
        1,
    ),
    (
        "successor-generation-adjacency",
        "successor.go",
        "TestSuccessorEncodeRefusalPrecedenceAndNilOutput",
        "generations are not adjacent",
        "if value.PredecessorGeneration != value.Authority.Generation-1 {",
        "if false && value.PredecessorGeneration != value.Authority.Generation-1 {",
        1,
    ),
    (
        "successor-predecessor-checksum",
        "successor.go",
        "TestSuccessorPredecessorChecksumBindingMarker",
        "predecessor bytes must be covered by checksum",
        "func successorChecksum(frame []byte) uint32 {\n\treturn crc32.Checksum(frame[:48], castagnoli)\n}",
        "func successorChecksum(frame []byte) uint32 {\n\treturn crc32.Checksum(frame[:32], castagnoli)\n}",
        1,
    ),
]


def run(pattern: str, marker: str, expected: bool) -> None:
    result = subprocess.run(
        [GO, "test", "-v", "-count=1", "-run", f"^{pattern}$", "./..."],
        check=False,
        cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        env={**os.environ, "GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=1"},
    )
    passed = result.returncode == 0 and f"--- PASS: {pattern}" in result.stdout
    killed = result.returncode != 0 and f"--- FAIL: {pattern}" in result.stdout and marker in result.stdout
    if (expected and not passed) or (not expected and not killed):
        print(result.stdout, file=sys.stderr)
        raise SystemExit(f"unexpected control result for {pattern}")
    print(f"{pattern}: {'PASS' if expected else 'EXPECTED-FAIL'}")


def main() -> None:
    originals: dict[Path, bytes] = {}
    try:
        for name, source_name, pattern, marker, old, new, count in CASES:
            source = ROOT / source_name
            original = originals.setdefault(source, source.read_bytes())
            run(pattern, marker, True)
            mutated = original.replace(old.encode(), new.encode(), count)
            if mutated == original:
                raise SystemExit(f"{name} mutation anchor not found")
            source.write_bytes(mutated)
            run(pattern, marker, False)
            source.write_bytes(original)
    finally:
        for source, original in originals.items():
            source.write_bytes(original)
    for source, original in originals.items():
        digest = hashlib.sha256(original).hexdigest()
        if hashlib.sha256(source.read_bytes()).hexdigest() != digest:
            raise SystemExit(f"{source.name} was not restored byte-for-byte")
        print(f"{source.name}-sha256={digest}")


if __name__ == "__main__":
    main()
