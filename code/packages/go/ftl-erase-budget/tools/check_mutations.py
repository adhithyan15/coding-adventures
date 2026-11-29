"""Run clean and three targeted DB05d1 policy mutations in scratch copies."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parent.parent
REPO = PACKAGE.parents[3]
MODULES = (
    "ftl-erase-budget", "ftl-erase-role-evidence", "ftl-nand-relocation", "ftl-erase-victim",
    "ftl-evacuation-plan", "ftl-page-map", "nand-block-erase-cuts",
    "nand-page-program-cuts",
)
MUTANTS = {
    "off-by-one exhaustion": (
        "remaining := ceiling - block.CompletedErases",
        "remaining := ceiling - block.CompletedErases - 1",
        "TestFinalPermittedEraseIsExhausted",
        "final permitted erase must leave the block exhausted",
    ),
    "ignore incomplete marker": (
        "} else if block.IncompleteErase {",
        "} else if false {",
        "TestIncompleteWithBudgetIsResumeOnly",
        "incomplete erase with budget must be resume only",
    ),
    "read neighbor count": (
        "CompletedErases: block.CompletedErases,",
        "CompletedErases: blocks[0].CompletedErases,",
        "TestBlockCountsRemainIndependent",
        "block counts must remain independent",
    ),
}


def run(go: str, cwd: Path, test: str | None = None) -> subprocess.CompletedProcess[str]:
    args = [go, "test", "-count=1"]
    if test:
        args += ["-run", f"^{test}$"]
    args.append("./...")
    return subprocess.run(args, cwd=cwd, text=True, capture_output=True, check=False)


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="ftl-erase-budget-mutants-") as tmp:
        root = Path(tmp) / "code/packages/go"
        for module in MODULES:
            source = REPO / "code/packages/go" / module
            destination = root / module
            shutil.copytree(source, destination, ignore=shutil.ignore_patterns("tools", "README.md", "CHANGELOG.md", "BUILD*"))
        fixture_dir = Path(tmp) / "code/specs/fixtures/database-media-v1"
        fixture_dir.mkdir(parents=True)
        shutil.copy2(REPO / "code/specs/fixtures/database-media-v1/ftl-erase-budget.json", fixture_dir)
        package = root / "ftl-erase-budget"
        source = package / "budget.go"
        original = source.read_text()
        clean = run(go, package)
        if clean.returncode:
            print(clean.stdout, clean.stderr)
            return 1
        print("clean control passed")
        for label, (needle, replacement, selected, witness) in MUTANTS.items():
            if needle not in original:
                raise RuntimeError(f"missing mutation anchor: {label}")
            source.write_text(original.replace(needle, replacement, 1))
            result = run(go, package, selected)
            source.write_text(original)
            output = result.stdout + result.stderr
            if result.returncode == 0 or f"--- FAIL: {selected}" not in output or witness not in output:
                print(f"mutant survived or failed for another reason: {label}\n{output}")
                return 1
            print(f"killed {label}: {selected} / {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
