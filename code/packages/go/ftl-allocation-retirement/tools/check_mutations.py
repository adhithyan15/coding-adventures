"""Run a clean control and four targeted allocation-retirement mutations."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parent.parent
REPO = PACKAGE.parents[3]
MODULES = (
    "ftl-allocation-retirement",
    "ftl-erase-budget",
    "ftl-erase-role-evidence",
    "ftl-page-map",
    "nand-factory-bad-blocks",
    "ftl-erase-victim",
    "ftl-evacuation-plan",
    "ftl-nand-relocation",
    "nand-block-erase-cuts",
    "nand-page-program-cuts",
    "nand-flash",
    "nand-read-fault-schedule",
)
FIXTURES = (
    "ftl-allocation-retirement.json",
    "nand-factory-bad-blocks.json",
)
MUTANTS = {
    "omit one page from every excluded extent": (
        "for page := first; page < first+ledger.pagesPerBlock; page++ {",
        "for page := first; page < first+ledger.pagesPerBlock-1; page++ {",
        "TestExcludedMaskCoversEveryPageInEachExcludedBlock",
        "factory exclusion mask",
    ),
    "reopen retired pages": (
        "return status != Available",
        "return status != Available && status != Retired",
        "TestRetiredPagesStayExcluded",
        "retired pages reopened",
    ),
    "allow live pages at completion": (
        "if occupancy.LivePages != 0 || occupancy.ReservedPages != 0 {",
        "if occupancy.ReservedPages != 0 {",
        "TestCompletionRequiresEmptyBlock",
        "live occupancy accepted or refusal changed state",
    ),
    "change predecessor after occupied refusal": (
        "return ledger, ErrBlockOccupied",
        "result := ledger.clone()\n\t\t\tresult.blocks[int(block)] = Retired\n\t\t\treturn result, ErrBlockOccupied",
        "TestRefusalLeavesPredecessorUnchanged",
        "occupied refusal changed predecessor",
    ),
    "omit draining and retired statuses from block fence": (
        "mask[block] = statusExcluded(status)",
        "mask[block] = status == FactoryBad",
        "TestExhaustiveReachableTwoAndThreeBlockGraphs",
        "block fence width=",
    ),
    "return the physical page count as block width": (
        "return ledger.pagesPerBlock, mask, nil",
        "return ledger.physicalPages, mask, nil",
        "TestBlockFenceWidthOrderAndDetachedNontrivialExpansion",
        "block fence width=15",
    ),
    "reverse the block mask during page expansion": (
        "first := int64(block) * ledger.pagesPerBlock",
        "first := int64(len(ledger.blocks)-1-block) * ledger.pagesPerBlock",
        "TestDrainPlanRetiresReadableBlockWithLedgerFencesAndZeroBudget",
        "block mask expansion differs",
    ),
}


def run(go: str, cwd: Path, cache: Path, test: str | None = None) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if test:
        command += ["-run", f"^{test}$"]
    command.append("./...")
    environment = os.environ.copy()
    environment.update(
        {
            "GOTOOLCHAIN": "local",
            "GOCACHE": str(cache / "build-cache"),
            "GOMODCACHE": str(cache / "module-cache"),
            "GOPROXY": "off",
        }
    )
    return subprocess.run(command, cwd=cwd, env=environment, text=True, capture_output=True, check=False)


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="ftl-allocation-retirement-mutants-") as temporary:
        temporary_root = Path(temporary)
        module_root = temporary_root / "code/packages/go"
        for module in MODULES:
            source = REPO / "code/packages/go" / module
            destination = module_root / module
            shutil.copytree(
                source,
                destination,
                ignore=shutil.ignore_patterns("tools", "README.md", "CHANGELOG.md", "BUILD", "BUILD_windows"),
            )
        fixture_root = temporary_root / "code/specs/fixtures/database-media-v1"
        fixture_root.mkdir(parents=True)
        for fixture in FIXTURES:
            shutil.copy2(REPO / "code/specs/fixtures/database-media-v1" / fixture, fixture_root / fixture)
        package = module_root / "ftl-allocation-retirement"
        source = package / "ledger.go"
        original = source.read_text(encoding="utf-8")
        clean = run(go, package, temporary_root / "cache")
        if clean.returncode:
            print(clean.stdout, clean.stderr)
            return 1
        print("clean control passed")

        for name, (anchor, replacement, selected, witness) in MUTANTS.items():
            if original.count(anchor) != 1:
                raise RuntimeError(f"expected one exact mutation anchor for {name}")
            mutant = original.replace(anchor, replacement, 1)
            try:
                source.write_text(mutant, encoding="utf-8")
                result = run(go, package, temporary_root / "cache", selected)
            finally:
                source.write_text(original, encoding="utf-8")
            output = result.stdout + result.stderr
            if result.returncode == 0 or f"--- FAIL: {selected}" not in output or witness not in output:
                print(f"mutant survived or failed for another reason: {name}\n{output}")
                return 1
            print(f"killed {name}: {selected} / {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
