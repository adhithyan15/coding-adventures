#!/usr/bin/env python3
"""Run exact named clean controls for WAL witness publication."""

from __future__ import annotations

import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "publication.go"


def test_result(test_name: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["go", "test", "-count=1", "-v", "-run", f"^{test_name}$", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def run_mutation(name: str, old: str, new: str, test_name: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if old not in original:
        raise SystemExit(f"{name}: source anchor missing")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        result = test_result(test_name)
        marker = f"--- FAIL: {test_name}"
        if result.returncode == 0 or marker not in result.stdout:
            raise SystemExit(f"{name}: expected named failure {marker!r}\n{result.stdout}")
        print(f"{name}: rejected by named test {test_name}")
        print(result.stdout.rstrip())
    finally:
        SOURCE.write_text(original, encoding="utf-8")


def main() -> int:
    if len(sys.argv) != 1:
        raise SystemExit("usage: python3 tools/check_mutations.py")
    for test_name in (
        "TestPublishWritesAndFlushesEveryPageThenWitness",
        "TestPublishValidatesEntireEncodedPlanBeforeAnyWrite",
    ):
        result = test_result(test_name)
        marker = f"--- PASS: {test_name}"
        if result.returncode != 0 or marker not in result.stdout:
            raise SystemExit(f"clean witness missing {marker!r}\n{result.stdout}")
        print(f"clean witness: observed {marker}")

    flush_old = "\t\tif err := pager.Flush(); err != nil {\n\t\t\treturn result, err\n\t\t}"
    flush_new = "\t\tif index < len(encoded)-1 {\n\t\t\tif err := pager.Flush(); err != nil {\n\t\t\t\treturn result, err\n\t\t\t}\n\t\t}"
    run_mutation(
        "skip-final-witness-durability-barrier",
        flush_old,
        flush_new,
        "TestPublishWritesAndFlushesEveryPageThenWitness",
    )

    plan_old = """\tencoded, err := encodePlan(pageBytes, plan)
\tif err != nil {
\t\treturn Result{}, err
\t}
\treturn publishEncoded(pager, firstPage, encoded, plan)"""
    plan_new = """\tpage, _ := storagewalpageslot.EncodePage(pageBytes, plan.Records[0])
\t_, _ = pager.WritePage(firstPage, page)
\t_ = pager.Flush()
\tencoded, err := encodePlan(pageBytes, plan)
\tif err != nil {
\t\treturn Result{}, err
\t}
\treturn publishEncoded(pager, firstPage, encoded, plan)"""
    run_mutation(
        "write-before-encoding-complete-transaction",
        plan_old,
        plan_new,
        "TestPublishValidatesEntireEncodedPlanBeforeAnyWrite",
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
