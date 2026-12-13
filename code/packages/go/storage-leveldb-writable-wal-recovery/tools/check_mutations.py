#!/usr/bin/env python3
"""Run focused behavioral mutations against disposable source overlays."""
from pathlib import Path
import json
import os
import subprocess
import tempfile

PACKAGE = Path(__file__).resolve().parents[1]
SOURCE = PACKAGE / "recovery.go"
GO = os.environ.get("GO", "go")

mutations = [
    ("newest-log-selection", 'activeLog := logs[len(logs)-1]', 'activeLog := logs[0]', "TestRecoverReplaysPrefixAndOpensNewestOnce", 'opened "000001.log"'),
    ("restore-failure-close", 'if err != nil {\n\t\t_ = active.Close()\n\t\treturn Recovered{}, receipt, err\n\t}', 'if err != nil {\n\t\treturn Recovered{}, receipt, err\n\t}', "TestRecoverRefusesBeforeIOAndCleansRestoreFailure", "closes=0"),
    ("selected-file-count-precedes-prefix-open", 'if budget != nil && uint64(len(logs)) > budget.MaxSelectedFiles {', 'if false {', "TestRecoverWithBudgetPreflightOrderAndNoOpen", "selected count preflight"),
    ("active-file-size-refuses-before-read", 'if size > budget.MaxFileBytes {', 'if false {', "TestRecoverWithBudgetActiveFileLimitRefusesBeforeRead", "active byte refusal"),
    ("cumulative-size-uses-prefix-held-stat-accounting", 'if size > budget.MaxTotalBytes-prefixUsage.DescriptorBytes {', 'if false {', "TestRecoverWithBudgetCumulativeBytesUsePrefixUsage", "cumulative byte refusal"),
    ("active-run-gets-exact-remaining-entry-budget", 'remainingEntries := budget.MaxRetainedEntries - prefixUsage.RetainedEntries', 'remainingEntries := budget.MaxRetainedEntries', "TestRecoverWithBudgetThreadsRemainingEntriesIntoActiveRestore", "remaining-entry refusal"),
    ("active-run-gets-per-file-operation-budget", 'MaxOperationsPerFile: budget.MaxOperationsPerFile,', 'MaxOperationsPerFile: uint64(limits.MaxOperations),', "TestRecoverWithBudgetActiveOperationLimitRefusesBeforeMutation", "active operation refusal"),
]

def run(test, overlay):
    env = os.environ.copy()
    env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2", "GOMAXPROCS": "2"})
    args = [GO, "test"] + ([f"-overlay={overlay}"] if overlay else []) + ["-count=1", "-run", f"^{test}$", "."]
    return subprocess.run(args, cwd=PACKAGE, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)

for name, old, new, test, marker in mutations:
    source = SOURCE.read_text()
    if source.count(old) != 1:
        raise SystemExit(f"{name}: source anchor is not unique")
    with tempfile.TemporaryDirectory(prefix="writable-wal-mutant-") as tmp:
        mutant = Path(tmp) / "recovery.go"
        overlay = Path(tmp) / "overlay.json"
        mutant.write_text(source.replace(old, new, 1))
        overlay.write_text(json.dumps({"Replace": {str(SOURCE): str(mutant)}}))
        baseline = run(test, "")
        if baseline.returncode != 0:
            raise SystemExit(f"{name}: baseline failed:\n{baseline.stdout}")
        mutant_result = run(test, overlay)
        if mutant_result.returncode == 0 or f"--- FAIL: {test}" not in mutant_result.stdout or marker not in mutant_result.stdout or "build failed" in mutant_result.stdout:
            raise SystemExit(f"{name}: focused behavioral assertion did not kill mutation:\n{mutant_result.stdout}")
    print(f"PASS {name}")
