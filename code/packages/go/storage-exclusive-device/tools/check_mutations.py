#!/usr/bin/env python3
"""Run the established exclusive-gate controls and replacement mutations."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "exclusive.go"
RECOVERABLE_SOURCE = ROOT / "recoverable.go"
GO = os.environ.get("GO", "go")


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(test: str, *, passed: bool, marker: str) -> None:
    result = subprocess.run(
        [GO, "test", "-count=1", "-v", "-run", f"^{test}$", "."],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )
    okay = result.returncode == 0 if passed else result.returncode != 0
    if not okay or marker not in result.stdout:
        raise SystemExit(f"{test}: exit={result.returncode}, missing {marker!r}\n{result.stdout}")
    print(f"{'PASS' if passed else 'KILLED'} {test}: {marker}")


def mutant(source: Path, name: str, replacements: list[tuple[str, str]], test: str) -> None:
    original = source.read_bytes()
    text = original.decode("utf-8")
    for old, new in replacements:
        if text.count(old) != 1:
            raise SystemExit(f"{name}: expected one anchor, found {text.count(old)} for {old!r}")
        text = text.replace(old, new, 1)
    with tempfile.NamedTemporaryFile(prefix="db14c3a-source-", dir="/tmp", delete=False) as backup:
        backup.write(original)
        saved = Path(backup.name)
    try:
        source.write_text(text, encoding="utf-8")
        run(test, passed=False, marker=f"--- FAIL: {test}")
    finally:
        source.write_bytes(saved.read_bytes())
        saved.unlink()
    if digest(source.read_bytes()) != digest(original):
        raise SystemExit(f"{name}: source was not restored")
    print(f"RESTORED {name}: sha256={digest(original)}")


def main() -> None:
    baseline = SOURCE.read_bytes()
    run("TestRunHoldsOneExclusiveInterval", passed=True, marker="--- PASS: TestRunHoldsOneExclusiveInterval")
    run("TestRunCancellationWhileWaitingReturnsExactError", passed=True, marker="--- PASS: TestRunCancellationWhileWaitingReturnsExactError")
    run("TestReplacePublishesBeforeNextWaitingRunEnters", passed=True, marker="--- PASS: TestReplacePublishesBeforeNextWaitingRunEnters")
    run("TestReplacePublishesFreshSameGeometryView", passed=True, marker="--- PASS: TestReplacePublishesFreshSameGeometryView")
    run("TestReplaceRefusalsLeaveCurrentDevice", passed=True, marker="--- PASS: TestReplaceRefusalsLeaveCurrentDevice")
    run("TestRecoverableRunReportsSwallowedFirstEffectError", passed=True, marker="--- PASS: TestRecoverableRunReportsSwallowedFirstEffectError")
    run("TestRecoverableFailedRecoveryRemainsFencedAndCanRetry", passed=True, marker="--- PASS: TestRecoverableFailedRecoveryRemainsFencedAndCanRetry")
    mutant(
        SOURCE,
        "run-without-exclusive-permit",
        [
            (
                "func acquirePermit(ctx context.Context, permit chan struct{}) error {\n\tif err := ctx.Err(); err != nil {\n\t\treturn err\n\t}\n\tselect {\n\tcase <-permit:\n\tcase <-ctx.Done():\n\t\treturn ctx.Err()\n\t}\n\tif err := ctx.Err(); err != nil {\n\t\treleasePermit(permit)\n\t\treturn err\n\t}\n\treturn nil\n}\n",
                "func acquirePermit(ctx context.Context, permit chan struct{}) error { return ctx.Err() }\n",
            ),
            ("func releasePermit(permit chan struct{}) {\n\tpermit <- struct{}{}\n}", "func releasePermit(permit chan struct{}) {}"),
        ],
        "TestRunHoldsOneExclusiveInterval",
    )
    mutant(
        SOURCE,
        "ignore-cancellation-while-waiting",
        [
            ("\tcase <-ctx.Done():\n\t\treturn ctx.Err()", "\tcase <-ctx.Done():\n\t\t<-permit"),
            ("\tif err := ctx.Err(); err != nil {\n\t\treleasePermit(permit)\n\t\treturn err\n\t}\n\treturn nil", "\treturn nil"),
        ],
        "TestRunCancellationWhileWaitingReturnsExactError",
    )
    mutant(
        SOURCE,
        "publish-stale-device-binding",
        [("\tgate.device = proposed", "\tcurrent = proposed")],
        "TestReplacePublishesFreshSameGeometryView",
    )
    mutant(
        SOURCE,
        "accept-wrong-replacement-geometry",
        [("\tif actual != geometry {\n\t\treturn ErrReplacementGeometry\n\t}", "\tif false && actual != geometry {\n\t\treturn ErrReplacementGeometry\n\t}")],
        "TestReplaceRefusalsLeaveCurrentDevice",
    )
    recoverable_baseline = RECOVERABLE_SOURCE.read_bytes()
    mutant(
        RECOVERABLE_SOURCE,
        "miss-failed-effect-fence",
        [("if effectErr != nil || (attempted && operationErr != nil) {", "if false && (effectErr != nil || (attempted && operationErr != nil)) {")],
        "TestRecoverableRunReportsSwallowedFirstEffectError",
    )
    mutant(
        RECOVERABLE_SOURCE,
        "release-fence-before-recovery-succeeds",
        [(
            "\tif err := recovery(ctx, proposed); err != nil {\n\t\treturn err\n\t}\n\tgate.device = proposed\n\tgate.fenced = false",
            "\tgate.fenced = false\n\tif err := recovery(ctx, proposed); err != nil {\n\t\treturn err\n\t}\n\tgate.device = proposed",
        )],
        "TestRecoverableFailedRecoveryRemainsFencedAndCanRetry",
    )
    if digest(SOURCE.read_bytes()) != digest(baseline) or digest(RECOVERABLE_SOURCE.read_bytes()) != digest(recoverable_baseline):
        raise SystemExit("final production source hash differs")
    print(f"FINAL SOURCE sha256={digest(baseline)} recoverable={digest(recoverable_baseline)}")


if __name__ == "__main__":
    main()
