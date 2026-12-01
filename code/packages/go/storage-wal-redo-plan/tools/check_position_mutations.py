#!/usr/bin/env python3
"""Require named redo position witnesses and the two requested mutants."""

from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "plan.go"


def witness(selector: str, marker: str, fails: bool, label: str) -> None:
	result = subprocess.run(
		["go", "test", "-count=1", "-run", selector, "-v", "."],
		cwd=ROOT,
		text=True,
		stdout=subprocess.PIPE,
		stderr=subprocess.STDOUT,
		check=False,
	)
	if (result.returncode != 0) != fails or marker not in result.stdout:
		raise SystemExit(f"{label}: expected named {'FAIL' if fails else 'PASS'} witness\n{result.stdout}")
	print(f"{label}: observed {marker}")


def mutate(label: str, old: str, new: str, selector: str, marker: str) -> None:
	original = SOURCE.read_text(encoding="utf-8")
	if old not in original:
		raise SystemExit(f"{label}: source anchor missing")
	SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
	try:
		witness(selector, marker, True, label)
	finally:
		SOURCE.write_text(original, encoding="utf-8")


def main() -> None:
	witness(
		"^TestPlanWithPositionReturnsFirstRefusalAndExactCause$",
		"--- PASS: TestPlanWithPositionReturnsFirstRefusalAndExactCause",
		False,
		"clean zero-based record index",
	)
	witness(
		"^TestPlanKeepsExactLegacyCause$",
		"--- PASS: TestPlanKeepsExactLegacyCause",
		False,
		"clean exact legacy identity",
	)
	mutate(
		"return-last-record-index",
		"return nil, ErrRecordKind, index",
		"return nil, ErrRecordKind, len(records)-1",
		"^TestPlanWithPositionReturnsFirstRefusalAndExactCause$",
		"--- FAIL: TestPlanWithPositionReturnsFirstRefusalAndExactCause",
	)
	mutate(
		"wrap-legacy-cause",
		"plan, err, _ := replayPlan(layout, records)\n\treturn plan, err",
		"plan, err, index := replayPlan(layout, records)\n\tif err != nil && index >= 0 { return nil, RecordError{Index: index, Cause: err} }\n\treturn plan, err",
		"^TestPlanKeepsExactLegacyCause$",
		"--- FAIL: TestPlanKeepsExactLegacyCause",
	)


if __name__ == "__main__":
	main()
