"""Run clean-controlled named mutations for metadata-fence composition."""

from __future__ import annotations

import os
import re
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


def materialize(destination: Path) -> Path:
    destination.mkdir(parents=True)
    for name in FILES:
        shutil.copy2(PACKAGE / name, destination / name)
    for dependency in dependency_closure(PACKAGE):
        shutil.copytree(MODULE_ROOT / dependency, destination.parent / dependency)
    return destination


def dependency_closure(root: Path) -> tuple[str, ...]:
    """Copy each local module in the full require/replace closure."""
    pending = [root]
    seen: set[str] = set()
    while pending:
        module_dir = pending.pop()
        if module_dir != root:
            relative = module_dir.name
            if relative in seen:
                continue
            seen.add(relative)
        go_mod = module_dir / "go.mod"
        if not go_mod.is_file():
            raise RuntimeError(f"dependency module is missing go.mod: {module_dir}")
        text = go_mod.read_text(encoding="utf-8")
        for match in re.finditer(r"^\s*" + re.escape(MODULE_PREFIX) + r"([A-Za-z0-9-]+)\s+v\S+", text, re.MULTILINE):
            name = match.group(1)
            if name not in seen:
                pending.append(MODULE_ROOT / name)
        for match in re.finditer(r"^replace\s+" + re.escape(MODULE_PREFIX) + r"([A-Za-z0-9-]+)\s*=>\s*\.\./([A-Za-z0-9-]+)\s*$", text, re.MULTILINE):
            name, target = match.groups()
            if name != target:
                raise RuntimeError(f"unexpected local module replacement: {name} => {target}")
            if name not in seen:
                pending.append(MODULE_ROOT / target)
    return tuple(sorted(seen))


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="ftl-metadata-fences-mutations-") as temporary:
        root = Path(temporary)
        clean = materialize(root / "clean" / PACKAGE.name)
        baseline = run(go, clean)
        if baseline.returncode != 0:
            raise RuntimeError("clean control failed:\n" + baseline.stdout + baseline.stderr)
        print("clean control passed")
        for name, test, witness, old, new in MUTATIONS:
            variant = materialize(root / name / PACKAGE.name)
            replace_one(variant / "fences.go", old, new)
            result = run(go, variant, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} missed its intended test witness:\n{output}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
