#!/usr/bin/env python3
"""Run named clean session controls and prove the gate is not bypassed."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "session.go"
GATE_SOURCE = ROOT.parent / "storage-exclusive-device" / "recoverable.go"
GO = os.environ.get("GO", "go")


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(test: str, passed: bool, marker: str) -> None:
    result = subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{test}$", "."],
        cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, check=False,
    )
    okay = result.returncode == 0 if passed else result.returncode != 0
    if not okay or marker not in result.stdout:
        raise SystemExit(f"{test}: exit={result.returncode}, missing {marker!r}\n{result.stdout}")
    print(f"{'PASS' if passed else 'KILLED'} {test}: {marker}")


def mutate(source: Path, name: str, old: str, new: str, test: str) -> None:
    original = source.read_bytes()
    text = original.decode("utf-8")
    if text.count(old) != 1:
        raise SystemExit(f"{name}: expected one source anchor, found {text.count(old)}")
    text = text.replace(old, new, 1)
    with tempfile.NamedTemporaryFile(prefix="db12c10c-session-", dir="/tmp", delete=False) as backup:
        backup.write(original)
        saved = Path(backup.name)
    try:
        source.write_text(text, encoding="utf-8")
        run(test, False, f"--- FAIL: {test}")
    finally:
        source.write_bytes(saved.read_bytes())
        saved.unlink()
    if sha(source.read_bytes()) != sha(original):
        raise SystemExit(f"{name}: source was not restored")
    print(f"RESTORED {name}: sha256={sha(original)}")


def main() -> None:
    original = SOURCE.read_bytes()
    gate_original = GATE_SOURCE.read_bytes()
    run("TestSessionFencesAfterFailedCommitAndRecovers", True, "--- PASS: TestSessionFencesAfterFailedCommitAndRecovers")
    run("TestSessionRecoveryDoesNotPublishBeforeRecoveryFinishes", True, "--- PASS: TestSessionRecoveryDoesNotPublishBeforeRecoveryFinishes")
    mutate(
        GATE_SOURCE,
        "bypass-exclusive-gate",
        "\tif err := acquirePermit(ctx, gate.permit); err != nil {\n\t\treturn err\n\t}\n\tdefer releasePermit(gate.permit)\n\n\tcurrent := gate.device",
        "\t// permit bypassed by mutation\n\n\tcurrent := gate.device",
        "TestSessionRecoveryDoesNotPublishBeforeRecoveryFinishes",
    )
    mutate(
        SOURCE,
        "publish-before-recovery-finishes",
        "\t\tvar recoverErr error\n\t\treport, recoverErr = storagewalfrontierrecovery.Recover(\n\t\t\tfresh, session.layouts.Log, session.layouts.Data, session.layouts.Checkpoint, session.layouts.Frontier,\n\t\t)\n\t\treturn recoverErr",
        "\t\treturn nil",
        "TestSessionRecoveryDoesNotPublishBeforeRecoveryFinishes",
    )
    if sha(SOURCE.read_bytes()) != sha(original) or sha(GATE_SOURCE.read_bytes()) != sha(gate_original):
        raise SystemExit("final session source hash differs")
    print(f"FINAL SOURCE sha256={sha(original)} gate={sha(gate_original)}")


if __name__ == "__main__":
    main()
