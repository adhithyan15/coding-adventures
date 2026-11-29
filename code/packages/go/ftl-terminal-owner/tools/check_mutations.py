"""Run clean-controlled DB05e3b2 source mutations in disposable Go mirrors."""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
GO = os.environ.get("GO", "go")
DEPENDENCIES = (
	"ftl-erase-role-evidence",
	"ftl-erase-victim",
	"ftl-evacuation-plan",
	"ftl-mapping-record",
	"ftl-mapping-replay-owners",
	"ftl-mapping-replay-sequence",
	"ftl-metadata-layout",
	"ftl-nand-relocation",
	"ftl-page-map",
	"nand-block-erase-cuts",
	"nand-in-service-read-faults",
	"nand-page-program-cuts",
)
MUTATIONS = (
	(
		"admit-metadata-block-owner",
		"TestValidationOrderAndTypedRefusals",
		"refusal got=",
		"if metadataBlocks[int(block)] {\n\t\treturn QualifiedOwner{}, ErrMetadataOwner\n\t}",
		"if metadataBlocks[int(block)] && owner.Logical < 0 {\n\t\treturn QualifiedOwner{}, ErrMetadataOwner\n\t}",
	),
	(
		"ignore-owner-erase-generation",
		"TestSelectedEvidencePrecedenceAndNonselectedIsolation",
		"refusal got=",
		"if owner.CompletedErases != selected.CompletedErases {\n\t\treturn QualifiedOwner{}, ErrEraseGenerationMismatch\n\t}",
		"if owner.CompletedErases != selected.CompletedErases && owner.Logical < 0 {\n\t\treturn QualifiedOwner{}, ErrEraseGenerationMismatch\n\t}",
	),
	(
		"treat-permanent-unreadability-as-readable",
		"TestPermanentUnreadabilityIsAnOwnerResult",
		"permanent unreadability=",
		"if errors.Is(readErr, nandinservicereadfaults.ErrBlockUnavailable) {",
		"if false && errors.Is(readErr, nandinservicereadfaults.ErrBlockUnavailable) {",
	),
	(
		"return-aliased-page-bytes",
		"TestAllOnesProgrammedPageQualifiesAndReturnsDetachedBytes",
		"returned page bytes alias the captured media",
		"Bytes: append([]byte(nil), selectedPage.Bytes...),",
		"Bytes: selectedPage.Bytes,",
	),
)
IMAGE_MUTATIONS = (
	(
		"image-admit-malformed-erased-page",
		"TestQualifyImageValidatesWholeMediaBeforeOwners",
		"unrelated malformed row precedence",
		"if !page.Programmed && !allErased(page.Bytes) {",
		"if false && !page.Programmed && !allErased(page.Bytes) {",
	),
	(
		"image-collapse-erased-page-role",
		"TestQualifyImageEmptyReplayClassifiesEveryPhysicalPage",
		"empty replay roles",
		"case !page.Programmed:",
		"case false && !page.Programmed:",
	),
	(
		"image-drop-page-incomplete-evidence",
		"TestQualifyImageRetainsMultipleBlockFences",
		"simultaneous block evidence lost",
		"role := PageRoles{\n\t\t\t\tIncompleteErase:        block.IncompleteErase,\n\t\t\t\tPermanentlyUnavailable: unavailable[blockIndex],\n\t\t\t}",
		"role := PageRoles{\n\t\t\t\tIncompleteErase:        false,\n\t\t\t\tPermanentlyUnavailable: unavailable[blockIndex],\n\t\t\t}",
	),
)
ALL_MUTATIONS = MUTATIONS + IMAGE_MUTATIONS


def mirror(root: Path) -> Path:
	root.mkdir(parents=True)
	package = root / "code/packages/go/ftl-terminal-owner"
	shutil.copytree(PACKAGE, package, ignore=shutil.ignore_patterns("__pycache__", "coverage.out"))
	for dependency in DEPENDENCIES:
		shutil.copytree(
			PACKAGE.parent / dependency,
			root / "code/packages/go" / dependency,
			ignore=shutil.ignore_patterns(".git", "coverage.out"),
		)
	return package


def replace_once(path: Path, old: str, new: str) -> bool:
	text = path.read_text(encoding="utf-8")
	if text.count(old) != 1:
		return False
	path.write_text(text.replace(old, new, 1), encoding="utf-8")
	return True


def run_test(package: Path, target: str) -> subprocess.CompletedProcess[str]:
	return subprocess.run(
		[GO, "test", "-count=1", "-run", f"^{target}$", "."],
		cwd=package,
		capture_output=True,
		text=True,
		timeout=60,
		check=False,
		env={**os.environ, "GOTOOLCHAIN": "local", "GOWORK": "off", "GOPROXY": "off"},
	)


def main() -> int:
	with tempfile.TemporaryDirectory(prefix="db05e3b2-go-mutations-") as temporary:
		root = Path(temporary)
		control = mirror(root / "control")
		for _, target, _, _, _ in ALL_MUTATIONS:
			result = run_test(control, target)
			if result.returncode != 0:
				print("INCONCLUSIVE: clean control failed")
				print(result.stdout[-4_000:])
				print(result.stderr[-4_000:])
				return 2
		print(f"clean control passed ({len(ALL_MUTATIONS)} witness tests)")
		for index, (name, target, witness, old, new) in enumerate(ALL_MUTATIONS):
			package = mirror(root / f"mutant-{index}")
			source = "image.go" if name.startswith("image-") else "owner.go"
			if not replace_once(package / source, old, new):
				print(f"INCONCLUSIVE: mutation anchor for {name} did not match once")
				return 2
			result = run_test(package, target)
			output = result.stdout + result.stderr
			if result.returncode != 1 or f"--- FAIL: {target}" not in output or witness not in output or "build failed" in output.lower():
				print(f"SURVIVED/INCONCLUSIVE: {name}")
				print(output[-4_000:])
				return 1
			print(f"killed {name}: {witness}")
	return 0


if __name__ == "__main__":
	raise SystemExit(main())
