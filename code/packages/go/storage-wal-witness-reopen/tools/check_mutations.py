#!/usr/bin/env python3
"""Verify admission-before-redo and exact lower replay receipts."""

from __future__ import annotations

import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[1]
SOURCE = ROOT / "reopen.go"


def run(name: str, *, fail: bool) -> None:
    result = subprocess.run(
        ["go", "test", "-count=1", "-run", f"^{name}$", "-v", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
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
    run("TestReadyAdmissionRefusalPreventsReplayOfValidPrefix", fail=False)
    run("TestReplayRefusalKeepsExactReceiptAndCanReopenAfterRestart", fail=False)
    mutate(
        "replay-before-complete-admission",
        """\t\tplan, err := storagewalwitnessrecoveryplan.Admit(data, pages)
\t\tif err != nil {
\t\t\treturn result, err
\t\t}
\t\tresult.Reconstructed = plan.Reconstructed""",
        """\t\tplan, err := storagewalwitnessrecoveryplan.Admit(data, pages)
\t\tif err != nil {
\t\t\t_, _ = storagewalredoapply.Replay(device, data, []storagewalrecord.Record{
\t\t\t\t{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 4},
\t\t\t\t{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 4, PageID: 0, Image: make([]byte, 8)},
\t\t\t\t{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 4},
\t\t\t})
\t\t\treturn result, err
\t\t}
\t\tresult.Reconstructed = plan.Reconstructed""",
        "TestReadyAdmissionRefusalPreventsReplayOfValidPrefix",
    )
    mutate(
        "drop-interrupted-replay-receipt",
        """\t\tif err != nil {
\t\t\tresult.Replay = storagewalrecovery.Result{Replay: replay}
\t\t\treturn result, err
\t\t}""",
        """\t\tif err != nil {
\t\t\treturn result, err
\t\t}""",
        "TestReplayRefusalKeepsExactReceiptAndCanReopenAfterRestart",
    )


if __name__ == "__main__":
    main()
