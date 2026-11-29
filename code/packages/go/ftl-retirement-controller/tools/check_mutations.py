"""Run a clean control and named FTL retirement-controller faults."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO_ROOT = PACKAGE.parent
REPO = PACKAGE.parents[3]
MODULES = (
    "ftl-retirement-controller",
    "ftl-allocation-retirement",
    "ftl-read-faults",
    "nand-in-service-read-faults",
    "ftl-erase-budget",
    "ftl-erase-role-evidence",
    "ftl-evacuation-plan",
    "ftl-page-map",
    "nand-factory-bad-blocks",
    "ftl-nand-relocation",
    "ftl-erase-victim",
    "nand-block-erase-cuts",
    "nand-page-program-cuts",
    "nand-flash",
    "nand-read-fault-schedule",
)
MUTATIONS = (
    (
        "ignore-ledger-destination-fence",
        "TestCopyNextUsesExactLedgerFenceAndReplansAfterSpentAllOnesPrefix",
        "CopyNext receipt=",
        "geometry.go",
        "return blockFence, nil",
        "return nil, nil",
    ),
    (
        "copy-last-planned-source-first",
        "TestCopyNextMultipleSourcesAndTargetStatusRefusals",
        "CopyNext receipt=",
        "controller.go",
        "move := plan.Copies[0]",
        "move := plan.Copies[len(plan.Copies)-1]",
    ),
    (
        "allow-available-ledger-target",
        "TestCopyNextMultipleSourcesAndTargetStatusRefusals",
        "available target accepted",
        "controller.go",
        "if status != ftlallocationretirement.Draining {",
        "if false && status != ftlallocationretirement.Draining {",
    ),
    (
        "ignore-ledger-width-mismatch",
        "TestCopyNextPrecedenceGeometryEmptyAndCapacityRefusals",
        "same block count with different width accepted",
        "geometry.go",
        "geometry.PagesPerBlock != width ||",
        "width < 0 ||",
    ),
    (
        "replace-device-on-geometry-refusal",
        "TestCopyNextPrecedenceGeometryEmptyAndCapacityRefusals",
        "same page extent with different block width accepted",
        "controller.go",
        "return copyRefusal(device, err)",
        "return copyRefusal(ftlnandrelocation.Device{}, err)",
    ),
    (
        "ignore-observed-live-occupancy",
        "TestCompletePrecedenceAndTypedRefusals",
        "draining block with a live page",
        "completion.go",
        "LivePages: live,",
        "LivePages: live - live,",
    ),
    (
        "misclassify-factory-bad-completion",
        "TestCompletePrecedenceAndTypedRefusals",
        "factory bad precedes occupancy",
        "completion.go",
        "case ftlallocationretirement.FactoryBad:\n\t\treturn ledger, ErrFactoryBad",
        "case ftlallocationretirement.FactoryBad:\n\t\treturn ledger, ErrNotDraining",
    ),
    (
        "skip-occupied-check-for-retired-block",
        "TestCompleteRetiredOccupiedBlockStillRefuses",
        "retired block with a newly observed live page",
        "completion.go",
        "case ftlallocationretirement.Draining, ftlallocationretirement.Retired:",
        "case ftlallocationretirement.Draining:\n\tcase ftlallocationretirement.Retired:\n\t\treturn ledger, nil",
    ),
    (
        "allow-available-loss",
        "TestApplyFencedLossUsesExactPrecedenceAndZeroRefusals",
        "available status precedence",
        "loss.go",
        "if status != ftlallocationretirement.Draining {",
        "if false && status != ftlallocationretirement.Draining {",
    ),
    (
        "misclassify-factory-bad-loss",
        "TestApplyFencedLossUsesExactPrecedenceAndZeroRefusals",
        "factory status refusal",
        "loss.go",
        "if status == ftlallocationretirement.FactoryBad {",
        "if false && status == ftlallocationretirement.FactoryBad {",
    ),
    (
        "omit-completed-erase-count",
        "TestApplyFencedLossRecordsProgressAndKeepsAllocationFence",
        "ApplyFencedLoss record=",
        "loss.go",
        "CompletedErases: geometry.Blocks[int(block)].CompletedErases,",
        "CompletedErases: 0,",
    ),
    (
        "apply-loss-without-the-claim",
        "TestApplyFencedLossRecordsProgressAndKeepsAllocationFence",
        "unexpected error: loss claim no longer identifies the current owner",
        "loss.go",
        "ftlreadfaults.ApplyLoss(device, profile, claim)",
        "ftlreadfaults.ApplyLoss(device, profile, ftlreadfaults.LossClaim{})",
    ),
    (
        "ignore-external-destination-mask",
        "TestExternalFenceCombinesWithLedgerAndExcludesEveryDestination",
        "did not exhaust destination",
        "controller.go",
        "if excluded {",
        "if false && excluded {",
    ),
    (
        "replace-ledger-fence-with-external-mask",
        "TestExternalFenceCombinesWithLedgerAndExcludesEveryDestination",
        "lost ledger exclusions",
        "controller.go",
        "for index, excluded := range excludedBlocks {",
        "blockFence = append([]bool(nil), excludedBlocks...)\n\tfor index, excluded := range excludedBlocks {",
    ),
    (
        "accept-wrong-mask-width",
        "TestCopyNextExcludingPrecedenceAndShape",
        "wrong nonempty mask refused",
        "controller.go",
        "if len(excludedBlocks) != 0 && len(excludedBlocks) != len(blockFence) {",
        "if false && len(excludedBlocks) != 0 && len(excludedBlocks) != len(blockFence) {",
    ),
    (
        "forward-default-program-cut",
        "TestCopyNextExcludingMatchesEverySmallMaskAndCut",
        "physical 2 map=",
        "controller.go",
        "device.CopyLivePage(block, move, cut)",
        "device.CopyLivePage(block, move, ftlnandrelocation.Cut{})",
    ),
    (
        "mutate-borrowed-external-mask",
        "TestCopyNextExcludingMatchesEverySmallMaskAndCut",
        "copy changed borrowed ledger or caller mask",
        "controller.go",
        "blockFence[index] = true",
        "excludedBlocks[index] = false",
    ),
)


def run(go: str, cwd: Path, cache: Path, test: str | None = None) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if test:
        command.extend(("-run", f"^{test}$"))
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


def copy_module(name: str, module_root: Path) -> Path:
    source = GO_ROOT / name
    destination = module_root / name
    shutil.copytree(
        source,
        destination,
        ignore=shutil.ignore_patterns("tools", "README.md", "CHANGELOG.md", "BUILD", "BUILD_windows"),
    )
    return destination


def mutate(source: Path, old: str, replacement: str) -> None:
    text = source.read_text(encoding="utf-8")
    if text.count(old) != 1:
        raise RuntimeError(f"expected one exact source anchor; found {text.count(old)}: {old!r}")
    source.write_text(text.replace(old, replacement, 1), encoding="utf-8")


def materialize(destination: Path) -> Path:
    module_root = destination / "code/packages/go"
    module_root.mkdir(parents=True)
    for module in MODULES:
        copy_module(module, module_root)
    return module_root / "ftl-retirement-controller"


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="ftl-retirement-controller-mutations-") as temporary:
        root = Path(temporary)
        clean_root = materialize(root / "clean")
        clean = run(go, clean_root, root / "cache")
        if clean.returncode:
            print(clean.stdout, end="")
            print(clean.stderr, end="", file=os.sys.stderr)
            raise RuntimeError("clean control failed")
        print("clean control passed")

        for name, test, witness, relative, old, replacement in MUTATIONS:
            package = materialize(root / name)
            source = package / relative
            mutate(source, old, replacement)
            result = run(go, package, root / "cache", test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                print(output, end="")
                raise RuntimeError(f"mutant failed outside its intended witness: {name}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
