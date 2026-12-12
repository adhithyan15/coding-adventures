"""Run clean-controlled mutations against replay-owner assertions."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
ROOT = PACKAGE.parent
DEPENDENCIES = {
    "ftl-mapping-record": ("go.mod", "record.go"),
    "ftl-mapping-replay-sequence": ("go.mod", "replay.go"),
    "ftl-page-map": ("go.mod", "page_map.go"),
}
FILES = ("go.mod", "owners.go", "owners_test.go", "projection.go", "projection_test.go", "suffix.go", "suffix_test.go")
MUTATIONS = (
    (
        "allow-occupied-publication-target",
        "TestPublishRejectsOccupiedPhysicalAfterPriorSequenceCheck",
        "occupied target outcome=",
        "if owner.Physical == record.Physical {\n\t\t\t\treturn nil, ErrTargetOccupied\n\t\t\t}",
        "if owner.Physical == record.Physical && record.Sequence == 0 {\n\t\t\t\treturn nil, ErrTargetOccupied\n\t\t\t}",
        "owners.go",
    ),
    (
        "ignore-loss-generation",
        "TestLoseRequiresExactPhysicalAndGeneration",
        "wrong loss generation outcome=",
        "if record.Physical != owner.Physical || record.CompletedErases != owner.CompletedErases {",
        "if record.Physical != owner.Physical {",
        "owners.go",
    ),
    (
        "advance-cursor-on-semantic-refusal",
        "TestPublishRejectsOccupiedPhysicalAfterPriorSequenceCheck",
        "prior sequence must precede target occupancy:",
        "owners, err := applyOwnerTransition(state, record)\n\tif err != nil {\n\t\treturn state, ftlmappingreplaysequence.Outcome{}, err\n\t}",
        "owners, err := applyOwnerTransition(state, record)\n\tif err != nil {\n\t\treturn State{cursor: nextCursor}, ftlmappingreplaysequence.Outcome{}, err\n\t}",
        "owners.go",
    ),
    (
        "reapply-exact-duplicate",
        "TestExactDuplicatePreservesEntireState",
        "duplicate next/outcome/err=",
        "if outcome.Kind == ftlmappingreplaysequence.Duplicate {\n\t\treturn state, outcome, nil\n\t}",
        "if outcome.Kind == ftlmappingreplaysequence.Duplicate {\n\t\treturn state, ftlmappingreplaysequence.Outcome{Kind: ftlmappingreplaysequence.Accepted}, nil\n\t}",
        "owners.go",
    ),
    (
        "renumber-projection-publications",
        "TestReplayMappingProjectionPreservesMixedRanksAndRankThreeLoss",
        "rank-preserving projection=",
        "owners, err := applyOwnerTransition(state, record)",
        "renumbered := record\n\t\trenumbered.Sequence = uint64(index + 1)\n\t\towners, err := applyOwnerTransition(state, renumbered)",
        "projection.go",
    ),
    (
        "allow-equal-projection-ranks",
        "TestReplayMappingProjectionRejectsRepeatedRank",
        "H3D2B1_WITNESS_EQUAL",
        "record.Sequence <= previous",
        "record.Sequence < previous",
        "projection.go",
    ),
    (
        "allow-descending-projection-ranks",
        "TestReplayMappingProjectionRejectsDescendingRank",
        "H3D2B1_WITNESS_DESCENDING",
        "record.Sequence <= previous",
        "record.Sequence == previous",
        "projection.go",
    ),
    (
        "lose-checkpoint-publication-identity",
        "TestReplayMappingSuffixPreservesCheckpointPublicationIdentity",
        "suffix replacement/loss/republish owners=",
        "state.owners = nextOwners",
        "for index := range nextOwners {\n\t\t\t nextOwners[index].PublicationSequence = 0\n\t\t }\n\t\t state.owners = nextOwners",
        "suffix.go",
    ),
    (
        "retain-owner-after-loss",
        "TestReplayMappingSuffixLossClearsOwnerForLaterReuse",
        "loss must clear checkpoint owner:",
        "state.owners = nextOwners",
        "if record.Kind == ftlmappingrecord.Lose {\n\t\t\t nextOwners = state.owners\n\t\t }\n\t\t state.owners = nextOwners",
        "suffix.go",
    ),
)


def copy_files(source: Path, target: Path, names: tuple[str, ...]) -> None:
    for name in names:
        shutil.copy2(source / name, target / name)


def materialize(root: Path, variant: str) -> Path:
    package = root / variant / PACKAGE.name
    package.mkdir(parents=True)
    copy_files(PACKAGE, package, FILES)
    for name, filenames in DEPENDENCIES.items():
        dependency = ROOT / name
        destination = package.parent / name
        destination.mkdir()
        copy_files(dependency, destination, filenames)
    return package


def replace_one(path: Path, old: str, new: str) -> None:
    source = path.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise RuntimeError(f"expected one anchor in {path.name}: {old!r}")
    path.write_text(source.replace(old, new, 1), encoding="utf-8")


def run(go: str, package: Path, witness_test: str | None = None) -> subprocess.CompletedProcess[str]:
    command = [go, "test", "-count=1"]
    if witness_test:
        command.extend(("-v", "-run", f"^{witness_test}$"))
    command.append("./...")
    environment = os.environ.copy()
    environment.update({"GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"})
    return subprocess.run(command, cwd=package, env=environment, text=True, capture_output=True, timeout=60, check=False)


def main() -> int:
    go = os.environ.get("GO", "go")
    with tempfile.TemporaryDirectory(prefix="ftl-mapping-replay-owners-mutations-") as temporary:
        root = Path(temporary)
        clean = materialize(root, "clean")
        baseline = run(go, clean)
        if baseline.returncode != 0:
            raise RuntimeError("clean control failed:\n" + baseline.stdout + baseline.stderr)
        print("clean control passed: package suite")
        for test in (
            "TestReplayMappingSuffixMatchesEveryMixedCheckpointBoundary",
            "TestReplayMappingSuffixLossClearsOwnerForLaterReuse",
        ):
            result = run(go, clean, test)
            marker = f"--- PASS: {test}"
            if result.returncode or marker not in result.stdout:
                raise RuntimeError(f"clean named control missed {marker!r}:\n{result.stdout}{result.stderr}")
            print(f"clean control passed: {marker}")
        for name, test, witness, old, new, target in MUTATIONS:
            package = materialize(root, name)
            replace_one(package / target, old, new)
            result = run(go, package, test)
            output = result.stdout + result.stderr
            if result.returncode != 1 or f"--- FAIL: {test}" not in output or witness not in output:
                raise RuntimeError(f"{name} did not fail at its intended assertion:\n{output}")
            print(f"killed {name}: {witness}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
