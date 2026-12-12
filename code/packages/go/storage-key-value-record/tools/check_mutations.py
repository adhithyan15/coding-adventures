"""Run clean-controlled key-value record mutations in disposable modules."""

from __future__ import annotations

import hashlib
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
FILES = ("go.mod", "key_value_record.go", "key_value_record_test.go")
MUTATIONS = (
    (
        "shift-key-boundary",
        "TestExactOpaqueVector",
        "Encode differs from independent vector",
        "binary.LittleEndian.PutUint32(record[:KeyLengthBytes], uint32(len(key)))",
        "binary.LittleEndian.PutUint32(record[:KeyLengthBytes], uint32(len(key)+1))",
    ),
    (
        "accept-one-byte-truncated-key",
        "TestRefusalOrderAndMalformedUnsignedLengths",
        "Decode panicked instead of returning ErrKeyLength",
        "if keyLength > available {",
        "if keyLength > available+1 {",
    ),
)


def source_digest() -> str:
    return hashlib.sha256((PACKAGE / "key_value_record.go").read_bytes()).hexdigest()


def materialize(destination: Path) -> Path:
    destination.mkdir(parents=True)
    for name in FILES:
        shutil.copy2(PACKAGE / name, destination / name)
    module = destination / "go.mod"
    text = module.read_text(encoding="utf-8")
    for dependency in ("storage-page-layout", "block-device-contract"):
        text = text.replace(
            f"=> ../{dependency}",
            f"=> {(PACKAGE.parent / dependency).resolve()}",
        )
    module.write_text(text, encoding="utf-8")
    return destination


def replace_one(path: Path, old: str, new: str) -> None:
    source = path.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise RuntimeError(f"expected one mutation anchor in {path.name}: {old!r}")
    path.write_text(source.replace(old, new, 1), encoding="utf-8")


def run(go: str, directory: Path, test: str) -> subprocess.CompletedProcess[str]:
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(
        [go, "test", "-v", "-count=1", "-run", f"^{test}$", "./..."],
        cwd=directory,
        env=environment,
        capture_output=True,
        text=True,
        check=False,
    )


def main() -> int:
    go = os.environ.get("GO", "go")
    before = source_digest()
    with tempfile.TemporaryDirectory(prefix="db10c key-value mutations ") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean")
        for test in ("TestExactOpaqueVector", "TestRefusalOrderAndMalformedUnsignedLengths"):
            result = run(go, clean, test)
            output = result.stdout + result.stderr
            marker = f"--- PASS: {test}"
            if result.returncode != 0 or marker not in output:
                raise RuntimeError(f"clean test {test} missed its exact pass marker:\n{output}")
            print(f"PASS clean {test}: {marker}")
        print(f"PASS clean production digest: {before}")
        for name, test, witness, old, new in MUTATIONS:
            variant = materialize(root / name)
            replace_one(variant / "key_value_record.go", old, new)
            result = run(go, variant, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} missed its named witness:\n{output}")
            print(f"PASS killed {name}: {witness}")
    after = source_digest()
    if before != after:
        raise RuntimeError(f"production source was not restored: before={before} after={after}")
    print(f"PASS restored production digest: {after}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
