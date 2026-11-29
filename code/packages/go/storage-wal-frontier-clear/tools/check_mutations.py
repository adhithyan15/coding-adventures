#!/usr/bin/env python3
"""Run named clean-controlled mutations for suffix clearing."""

from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "clear.go"


def run(test: str, marker: str, failed: bool, label: str) -> None:
	result = subprocess.run(
		["go", "test", "-count=1", "-run", f"^{test}$", "-v", "."],
		cwd=ROOT,
		text=True,
		stdout=subprocess.PIPE,
		stderr=subprocess.STDOUT,
		check=False,
	)
	if (result.returncode != 0) != failed or marker not in result.stdout:
		raise SystemExit(f"{label}: expected named {'FAIL' if failed else 'PASS'} witness\n{result.stdout}")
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
		"clear-final-protected-page",
		"firstPage := int64(lastCommitLSN)",
		"firstPage := int64(lastCommitLSN) - 1",
		"TestClearSuffixWritesExactUnprotectedRange",
	)
	mutate(
		"acknowledge-failed-barrier",
		"if err := pager.Flush(); err != nil {\n\t\treturn receipt, err\n\t}",
		"if err := pager.Flush(); err != nil {\n\t\treceipt.Acknowledged = true\n\t\treturn receipt, err\n\t}",
		"TestClearSuffixPreservesPrefixAndReportsFlushFailure",
	)


if __name__ == "__main__":
	main()
