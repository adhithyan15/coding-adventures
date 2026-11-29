"""Run clean-controlled, named semantic mutations for the mapping codec."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
FILES = ("go.mod", "record.go", "record_test.go")
MUTATIONS = (
    (
        "write-wrong-magic",
        "TestPortableExampleFramesAndCRC32C",
        "portable kind 1 frame=",
        'copy(frame[0:4], "FTLM")',
        'copy(frame[0:4], "FTLX")',
    ),
    (
        "checksum-wrong-span",
        "TestPortableExampleFramesAndCRC32C",
        "portable kind 1 frame=",
        "binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:48], castagnoli))",
        "binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:47], castagnoli))",
    ),
    (
        "allow-equal-prior-publication",
        "TestEqualPriorPublicationIsRejected",
        "equal prior sequence accepted",
        "record.PriorPublication >= record.Sequence",
        "record.PriorPublication > record.Sequence",
    ),
    (
        "allow-erase-count-over-portable-limit",
        "TestPortableFieldBoundaries",
        "max+1 erase count accepted",
        "record.CompletedErases > MaxCompletedErases",
        "record.CompletedErases > MaxCompletedErases+1",
    ),
)


def run(go: str, directory: Path, test: str | None = None) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if test:
        command.extend(("-run", f"^{test}$"))
    command.append("./...")
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(command, cwd=directory, env=environment, text=True, capture_output=True, check=False)


def replace_one(path: Path, old: str, new: str) -> None:
    source = path.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise RuntimeError(f"expected exactly one mutation anchor in {path.name}: {old!r}")
    path.write_text(source.replace(old, new, 1), encoding="utf-8")


def materialize(destination: Path) -> Path:
    destination.mkdir(parents=True)
    for name in FILES:
        shutil.copy2(PACKAGE / name, destination / name)
    return destination


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="ftl-mapping-record-mutations-") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        baseline = run(go, clean)
        if baseline.returncode != 0:
            raise RuntimeError("clean mapping-record tests failed:\n" + baseline.stdout + baseline.stderr)
        print("clean control passed")
        for name, test, witness, old, new in MUTATIONS:
            variant = materialize(root / name)
            replace_one(variant / "record.go", old, new)
            result = run(go, variant, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} did not fail at its exact test witness:\n{output}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
