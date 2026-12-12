"""Kill named held-writer frozen-run snapshot mutations with focused tests."""
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "writer.go"
GO = os.environ.get("GO", "go")


def mutation(name: str, old: str, new: str, test: str, marker: str) -> None:
    source = SOURCE.read_text(encoding="utf-8")
    if source.count(old) != 1:
        raise SystemExit(f"{name}: runtime anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="held-wal-freeze-mutant-") as temporary:
        root = Path(temporary)
        mutated = root / "writer.go"
        overlay = root / "overlay.json"
        mutated.write_text(source.replace(old, new, 1), encoding="utf-8")
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutated)}}), encoding="utf-8")
        result = subprocess.run(
            [GO, "test", f"-overlay={overlay}", "-count=1", "-run", f"^{test}$", "."],
            cwd=PACKAGE,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            check=False,
        )
        if result.returncode == 0 or f"--- FAIL: {test}" not in result.stdout or marker not in result.stdout or "build failed" in result.stdout:
            print(result.stdout, file=sys.stderr)
            raise SystemExit(f"{name}: focused witness did not kill mutant")
        print(f"PASS {name}")


mutation(
    "freeze-includes-recovered-prefix",
    "Recovered:    writer.recovered,",
    "Recovered:    storagelsmversionedmemtable.FrozenRun{},",
    "TestFreezeRunsRetainsRecoveredAndActiveDetachedSegments",
    "first snapshot recovered=0 active=0 cutoff=5",
)
mutation(
    "freeze-drains-in-flight-append",
    "\twriter.writerMu.Lock()\n\tdefer writer.writerMu.Unlock()\n\tif !writer.initialized {",
    "\tif !writer.initialized {",
    "TestFreezeRunsDrainsCompetingWriteAndCapturesItsAcknowledgedBatch",
    "FreezeRuns returned during physical Sync:",
)
mutation(
    "freeze-refuses-uncertain-poisoned-writer",
    "if writer.poisoned != nil {\n\t\treturn FrozenRuns{}, writer.poisoned\n\t}",
    "if false {\n\t\treturn FrozenRuns{}, writer.poisoned\n\t}",
    "TestFreezeRunsRefusesNilUninitializedAndPoisonedWriters",
    "poisoned FreezeRuns=",
)
