#!/usr/bin/env python3
"""Require named clean witnesses and targeted frontier-admission mutants."""

from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "admission.go"


def run(test: str, marker: str, should_fail: bool, label: str) -> None:
	result = subprocess.run(
		["go", "test", "-count=1", "-run", f"^{test}$", "-v", "."],
		cwd=ROOT,
		text=True,
		stdout=subprocess.PIPE,
		stderr=subprocess.STDOUT,
		check=False,
	)
	if (result.returncode != 0) != should_fail or marker not in result.stdout:
		raise SystemExit(f"{label}: expected named {'FAIL' if should_fail else 'PASS'} witness\n{result.stdout}")
	print(f"{label}: observed {marker}")


def mutate(label: str, old: str, new: str, test: str) -> None:
	original = SOURCE.read_text(encoding="utf-8")
	if old not in original:
		raise SystemExit(f"{label}: source anchor missing")
	SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
	try:
		run(test, f"--- FAIL: {test}", True, label)
	finally:
		SOURCE.write_text(original, encoding="utf-8")


def main() -> None:
	mutate(
		"read-beyond-protected-frontier",
		"capturedFrontier.Record.LastCommitLSN)",
		"capturedFrontier.Record.LastCommitLSN+1)",
		"TestCaptureOrdersReadsAndPlansSelectedEpochPrefix",
	)
	mutate(
		"skip-transaction-admission",
		"\twrites, err := storagewalredoplan.PlanWithPosition(data, records)\n\tif err != nil {",
		"\twrites, err := storagewalredoplan.PlanWithPosition(data, records)\n\tif false && err != nil {",
		"TestCaptureRejectsMalformedTransactionWithPosition",
	)


if __name__ == "__main__":
	main()
