#!/usr/bin/env python3
"""Check commit-before-replay ordering and withheld retirement success."""
from __future__ import annotations
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "owned_retirement_commit.go"


def run(name: str, *, fail: bool) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", f"^{name}$", "-v", "."],
        cwd=ROOT, text=True, stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, check=False,
    )
    marker = f"--- {'FAIL' if fail else 'PASS'}: {name}"
    if (result.returncode != 0) != fail or marker not in result.stdout:
        raise SystemExit(f"expected named {marker}\n{result.stdout}")
    print(f"observed {marker}")


def mutate(label: str, old: str, new: str, witness: str) -> None:
    original = SOURCE.read_text(encoding="utf-8")
    if old not in original:
        raise SystemExit(f"{label}: source anchor missing")
    SOURCE.write_text(original.replace(old, new, 1), encoding="utf-8")
    try:
        run(witness, fail=True)
    finally:
        SOURCE.write_text(original, encoding="utf-8")
    print(f"restored {label}")


def main() -> None:
    run("TestRetirePreservesAppendPrefixAndWithholdsSuccessOnLogFailure", fail=False)
    run("TestRetirePreservesCommitWhenDataReplayFails", fail=False)
    mutate(
        "replay-before-commit-acknowledgement",
        "published.AcknowledgedRecords++",
        "published.AcknowledgedRecords++\n\t\tif published.AcknowledgedRecords == 1 { _, _ = storagewalredoapply.Replay(device, data, plan.Records) }",
        "TestRetirePreservesAppendPrefixAndWithholdsSuccessOnLogFailure",
    )
    mutate(
        "premature-retirement-success",
        "if replayErr != nil {\n\t\treturn result, replayErr\n\t}",
        "if replayErr != nil {\n\t\tresult.Retired = true\n\t\tresult.RetiredPage = plan.RetiredPage\n\t\tresult.Ownership = plan.Ownership\n\t\treturn result, replayErr\n\t}",
        "TestRetirePreservesCommitWhenDataReplayFails",
    )


if __name__ == "__main__":
    main()
