"""Run clean-controlled named mutations for metadata-fence composition."""

from __future__ import annotations

import os
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
FILES = ("go.mod", "fences.go", "fences_test.go")
MODULE_ROOT = PACKAGE.parent
MODULE_PREFIX = "github.com/adhithyan15/coding-adventures/code/packages/go/"
MUTATIONS = (
    (
        "ignore-block-count-mismatch",
        "TestRefusalOrderAndGeometry",
        "geometry [12 2]",
        "metadataWidth != ledgerWidth || len(metadataMask) != len(ledgerMask)",
        "metadataWidth != ledgerWidth",
    ),
    (
        "omit-metadata-from-data-union",
        "TestSuccessfulUnionIsDetachedFromInputsAndOtherMask",
        "fences =",
        "metadataMask[block] || ledgerMask[block]",
        "ledgerMask[block]",
    ),
    (
        "report-next-conflicting-block",
        "TestMetadataConflictsReportFirstPhysicalBlockAndZeroResult",
        "want first conflict at block 1",
        "MetadataBlockExcluded{Block: int64(block)}",
        "MetadataBlockExcluded{Block: int64(block + 1)}",
    ),
    (
        "alias-result-masks",
        "TestSuccessfulUnionIsDetachedFromInputsAndOtherMask",
        "Metadata:[false true true",
        "combined := make([]bool, len(metadataMask))",
        "combined := metadataMask",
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
        raise RuntimeError(f"expected one mutation anchor in {path.name}: {old!r}")
    path.write_text(source.replace(old, new, 1), encoding="utf-8")


def materialize(destination: Path, dependencies: tuple[Path, ...]) -> Path:
    destination.mkdir(parents=True)
    for name in FILES:
        shutil.copy2(PACKAGE / name, destination / name)
    for dependency in dependencies:
        shutil.copytree(dependency, destination.parent / dependency.name)
    return destination


def sibling_replacements(go: str) -> tuple[Path, ...]:
    """Resolve and validate the main module's complete sibling replacements."""
    result = subprocess.run(
        [go, "mod", "edit", "-json"],
        cwd=PACKAGE,
        env={**os.environ, "GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"},
        text=True,
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        raise RuntimeError("go mod edit -json failed:\n" + result.stdout + result.stderr)
    try:
        manifest = json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise RuntimeError(f"go mod edit -json returned invalid JSON: {error}") from error

    module_root = MODULE_ROOT.resolve()
    targets: dict[Path, None] = {}
    for replacement in manifest.get("Replace") or []:
        old = replacement.get("Old") or {}
        new = replacement.get("New") or {}
        module = old.get("Path", "")
        sibling = new.get("Path", "")
        if new.get("Version") or not sibling.startswith("../"):
            continue
        if not module.startswith(MODULE_PREFIX):
            raise RuntimeError(f"replacement is not a repository Go module: {module}")
        target = (PACKAGE / sibling).resolve()
        if target.parent != module_root or target.name != module[len(MODULE_PREFIX):]:
            raise RuntimeError(f"replacement is not the declared sibling module: {module} => {sibling}")
        if not target.is_dir() or not (target / "go.mod").is_file():
            raise RuntimeError(f"replacement target is missing a module: {target}")
        targets[target] = None
    if not targets:
        raise RuntimeError("main module declares no local sibling replacements")
    return tuple(sorted(targets))


def main() -> int:
    go = os.environ.get("GO", "go")
    dependencies = sibling_replacements(go)
    with tempfile.TemporaryDirectory(prefix="ftl-metadata-fences-mutations-") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean" / PACKAGE.name, dependencies)
        baseline = run(go, clean)
        if baseline.returncode != 0:
            raise RuntimeError("clean control failed:\n" + baseline.stdout + baseline.stderr)
        print("clean control passed")
        for name, test, witness, old, new in MUTATIONS:
            variant = materialize(root / name / PACKAGE.name, dependencies)
            replace_one(variant / "fences.go", old, new)
            result = run(go, variant, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} missed its intended test witness:\n{output}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
