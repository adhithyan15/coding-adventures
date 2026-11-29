#!/usr/bin/env python3
"""Run named clean-controlled WAL redo-apply mutations."""

from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "apply.go"


def witness(test: str, failed: bool, label: str) -> None:
	result = subprocess.run(
		["go", "test", "-count=1", "-run", f"^{test}$", "-v", "."],
		cwd=ROOT,
		text=True,
		stdout=subprocess.PIPE,
		stderr=subprocess.STDOUT,
		check=False,
	)
	marker = f"--- {'FAIL' if failed else 'PASS'}: {test}"
	if (result.returncode != 0) != failed or marker not in result.stdout:
		raise SystemExit(f"{label}: expected named {'FAIL' if failed else 'PASS'} witness\n{result.stdout}")
	print(f"{label}: observed {marker}")


def mutate(label: str, old: str, new: str, test: str) -> None:
	original = SOURCE.read_text(encoding="utf-8")
	if old not in original:
		raise SystemExit(f"{label}: source anchor missing")
	witness(test, False, f"{label} clean control")
	SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
	try:
		witness(test, True, label)
	finally:
		SOURCE.write_text(original, encoding="utf-8")


def main() -> None:
	mutate(
		"flush-after-failed-page-write",
		"written, err := pager.WritePage(write.Record.PageID, write.Record.Image)\n\t\tif err == nil {\n\t\t\terr = pager.Flush()\n\t\t}",
		"written, err := pager.WritePage(write.Record.PageID, write.Record.Image)\n\t\tif err != nil {\n\t\t\t_ = pager.Flush()\n\t\t}\n\t\tif err == nil {\n\t\t\terr = pager.Flush()\n\t\t}",
		"TestReplayEveryPageWritePrefixStopsBeforeBarrier",
	)
	mutate(
		"reorder-committed-images",
		"for _, write := range plan {",
		"for index := len(plan) - 1; index >= 0; index-- {\n\t\twrite := plan[index]",
		"TestReplayWritesOnePageThenBarrierAndReturnsCompleteCount",
	)
	mutate(
		"write-before-complete-preflight",
		"for _, write := range writes {\n\t\tif write.Record.Kind != storagewalrecord.WritePageImage {",
		"for index, write := range writes {\n\t\tif index == 1 { _, _ = pager.WritePage(writes[0].Record.PageID, writes[0].Record.Image) }\n\t\tif write.Record.Kind != storagewalrecord.WritePageImage {",
		"TestApplyPlanPreflightsEveryImageBeforeEffects",
	)
	mutate(
		"skip-image-barrier",
		"if err == nil {\n\t\t\terr = pager.Flush()\n\t\t}",
		"if err == nil {\n\t\t\terr = nil\n\t\t}",
		"TestApplyPlanFlushesBetweenImages",
	)


if __name__ == "__main__":
	main()
