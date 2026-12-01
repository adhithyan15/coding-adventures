"""Run exact clean controls and clean-controlled watermark mutations."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO_ROOT = PACKAGE.parent
DEPENDENCIES = (
    "ftl-erase-intent-record",
    "ftl-erase-role-evidence",
    "ftl-mapping-record",
    "ftl-mapping-record-page",
    "ftl-mapping-replay-sequence",
    "ftl-metadata-record-slot",
    "ftl-page-map",
    "nand-page-program-cuts",
)
FILES = ("go.mod", "metadata_replay_order.go", "metadata_replay_order_test.go")
MUTATIONS = (
    (
        "accept-sequence-gap",
        "TestSequenceOrderingAndExactFrameIdentity",
        "sequence gap",
        "sequence == cursor.sequence+1",
        "sequence <= cursor.sequence+2",
    ),
    (
        "duplicate-by-sequence-only",
        "TestSequenceOrderingAndExactFrameIdentity",
        "other family and rank conflict",
        "if frame == cursor.frame {",
        "if frame == cursor.frame || sequence == cursor.sequence {",
    ),
    (
        "restore-sequence-one-early",
        "TestRestoreCheckpointPreservesLastSequence",
        "restore rank=",
        "return Cursor{sequence: sequence, frame: frame, hasLast: true}\n}",
        "return Cursor{sequence: sequence-1, frame: frame, hasLast: true}\n}",
    ),
    (
        "restore-without-exact-frame",
        "TestRestoreCheckpointPreservesExactFrameIdentity",
        "restored original frame not duplicate",
        "return Cursor{sequence: sequence, frame: frame, hasLast: true}\n}",
        "frame = [canonicalFrameSize]byte{}\n\treturn Cursor{sequence: sequence, frame: frame, hasLast: true}\n}",
    ),
    (
        "next-sequence-wraps-at-maximum",
        "TestNextSequenceExhaustionBoundaryAndWrappedRefusal",
        "exhausted next=",
        "return 0, ErrSequenceExhausted",
        "return cursor.sequence + 1, nil",
    ),
    (
        "last-legal-sequence-marked-exhausted",
        "TestNextSequenceExhaustionBoundaryAndWrappedRefusal",
        "last legal next=",
        "if cursor.sequence == ^uint64(0) {",
        "if cursor.sequence >= ^uint64(0)-1 {",
    ),
    (
        "validated-accept-sequence-gap",
        "TestValidatedFrameGapControl",
        "validated sequence gap",
        "sequence == cursor.sequence+1",
        "sequence <= cursor.sequence+2",
    ),
    (
        "validated-same-rank-conflict-as-retry",
        "TestValidatedFrameSameRankControl",
        "FTLM/FTLE/FTLR same-rank conflict",
        "if frame == cursor.frame {",
        "if frame == cursor.frame || sequence == cursor.sequence {",
    ),
)


def copy_module(source: Path, target: Path) -> None:
    target.mkdir(parents=True)
    shutil.copy2(source / "go.mod", target / "go.mod")
    for path in source.glob("*.go"):
        if not path.name.endswith("_test.go"):
            shutil.copy2(path, target / path.name)


def materialize(root: Path) -> Path:
    root.mkdir(parents=True)
    for dependency in DEPENDENCIES:
        copy_module(GO_ROOT / dependency, root / dependency)
    package = root / PACKAGE.name
    package.mkdir()
    for filename in FILES:
        shutil.copy2(PACKAGE / filename, package / filename)
    return package


def run(go: str, package: Path, test: str | None = None) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if test:
        command.extend(("-v", "-run", f"^{test}$"))
    command.append("./...")
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(command, cwd=package, env=environment, text=True, capture_output=True, check=False, timeout=90)


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="metadata-replay-order-mutations-") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        baseline = run(go, clean)
        if baseline.returncode:
            raise RuntimeError("clean control failed:\n" + baseline.stdout + baseline.stderr)
        print("clean package suite: PASS")
        for test in (
            "TestRestoreCheckpointPreservesLastSequence",
            "TestRestoreCheckpointPreservesExactFrameIdentity",
            "TestNextSequenceReturnsOneAndOrdinarySuccessor",
            "TestNextSequenceExhaustionBoundaryAndWrappedRefusal",
            "TestValidatedFrameGapControl",
            "TestValidatedFrameSameRankControl",
        ):
            result = run(go, clean, test)
            marker = f"--- PASS: {test}"
            if result.returncode or marker not in result.stdout:
                raise RuntimeError(f"clean named control missed {marker!r}:\n{result.stdout}{result.stderr}")
            print(f"clean control passed: {marker}")
        for name, test, witness, old, new in MUTATIONS:
            package = materialize(root / name)
            source_path = package / "metadata_replay_order.go"
            source = source_path.read_text(encoding="utf-8")
            if source.count(old) != 1:
                raise RuntimeError(f"expected one exact mutation anchor: {old!r}")
            source_path.write_text(source.replace(old, new, 1), encoding="utf-8")
            result = run(go, package, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} missed its intended assertion:\n{output}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
