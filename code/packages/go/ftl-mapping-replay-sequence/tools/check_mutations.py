"""Run clean-controlled mutants against sequence-admission assertions."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
DEPENDENCY = PACKAGE.parent / "ftl-mapping-record"
FILES = ("go.mod", "replay.go", "replay_test.go")
DEPENDENCY_FILES = ("go.mod", "record.go")
MUTATIONS = (
    (
        "accept-forward-gaps",
        "TestSequenceOutcomeAndRefusalKinds",
        "gap: got cursor=",
        "case cursor.last.Sequence < ^uint64(0) && record.Sequence == cursor.last.Sequence+1:",
        "case cursor.last.Sequence < ^uint64(0):",
    ),
    (
        "treat-conflict-as-duplicate",
        "TestSequenceOutcomeAndRefusalKinds",
        "conflict: got cursor=",
        "if record == cursor.last {",
        "if true {",
    ),
    (
        "skip-codec-validation",
        "TestCodecRefusalPrecedesSequenceClassification",
        "codec error precedence",
        "if _, err := ftlmappingrecord.Encode(record); err != nil {\n\t\treturn cursor, Outcome{}, err\n\t}",
        "if false {\n\t\t_, err := ftlmappingrecord.Encode(record)\n\t\treturn cursor, Outcome{}, err\n\t}",
    ),
    (
        "advance-on-exact-duplicate",
        "TestSequenceOutcomeAndRefusalKinds",
        "exact duplicate: got",
        "return cursor, Outcome{Kind: Duplicate}, nil",
        "return Cursor{last: record, hasLast: true}, Outcome{Kind: Accepted}, nil",
    ),
)


def replace_one(path: Path, old: str, new: str) -> None:
    source = path.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise RuntimeError(f"expected one mutation anchor in {path.name}: {old!r}")
    path.write_text(source.replace(old, new, 1), encoding="utf-8")


def materialize(root: Path, name: str) -> Path:
    package = root / name / PACKAGE.name
    dependency = root / name / DEPENDENCY.name
    package.mkdir(parents=True)
    dependency.mkdir(parents=True)
    for filename in FILES:
        shutil.copy2(PACKAGE / filename, package / filename)
    for filename in DEPENDENCY_FILES:
        shutil.copy2(DEPENDENCY / filename, dependency / filename)
    return package


def run(go: str, package: Path, test: str | None = None) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if test is not None:
        command.extend(("-run", f"^{test}$"))
    command.append("./...")
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(command, cwd=package, env=environment, text=True, capture_output=True, timeout=60, check=False)


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="ftl-mapping-replay-sequence-mutations-") as temporary:
        root = Path(temporary)
        clean = materialize(root, "clean")
        baseline = run(go, clean)
        if baseline.returncode != 0:
            raise RuntimeError("clean control failed:\n" + baseline.stdout + baseline.stderr)
        print("clean control passed")
        for name, test, witness, old, new in MUTATIONS:
            package = materialize(root, name)
            replace_one(package / "replay.go", old, new)
            result = run(go, package, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} did not fail at its intended assertion:\n{output}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
