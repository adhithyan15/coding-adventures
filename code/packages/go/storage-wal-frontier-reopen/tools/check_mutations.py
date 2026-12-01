#!/usr/bin/env python3
"""Prove named orchestration controls reject both targeted stage-order mutants."""
from pathlib import Path
import hashlib
import os
import re
import shutil
import subprocess
import tempfile

package = Path(__file__).resolve().parents[1]
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOMAXPROCS": "2", "GOFLAGS": "-p=1", "GOPROXY": "off"})
env.setdefault("GOCACHE", "/workspace/scratch/db-shared-go-compiler-cache.KMKqYD")
env.setdefault("TMPDIR", "/tmp")
env.setdefault("GOTMPDIR", "/tmp")

with tempfile.TemporaryDirectory(prefix="db12d6c7c-mutants-") as scratch:
    scratch_root = Path(scratch)
    root = scratch_root / package.name
    shutil.copytree(package, root, ignore=shutil.ignore_patterns("*.test", "*.out"))
    for relative in re.findall(r"=> \.\./([^\s]+)", (root / "go.mod").read_text()):
        (scratch_root / relative).symlink_to(package.parent / relative, target_is_directory=True)
    source = root / "reopen.go"
    original = source.read_text()
    pristine = hashlib.sha256(original.encode()).hexdigest()

    def run(test: str, should_pass: bool) -> None:
        result = subprocess.run(
            ["go", "test", "-count=1", "-p=1", "-parallel=1", "-run", f"^{test}$", "-v", "."],
            cwd=root, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        )
        marker = ("--- PASS: " if should_pass else "--- FAIL: ") + test
        failed_unexpectedly = result.returncode != 0 if should_pass else result.returncode == 0
        if failed_unexpectedly or marker not in result.stdout:
            outcome = "PASS" if should_pass else "FAIL"
            raise SystemExit(f"expected named {outcome} {test}\n{result.stdout}")

    try:
        run("TestReopenReadyRefusesMalformedProtectedPrefixBeforeAnyEffects", True)
        admission_anchor = """\tsnapshot, err := storagewalfrontieradmission.Capture(device, log, data, checkpoint, frontier)
\tif err != nil {
\t\treturn Result{}, err
\t}
"""
        admission_mutant = """\tsnapshot, err := storagewalfrontieradmission.Capture(device, log, data, checkpoint, frontier)
\tif err != nil {
\t\t_ = device.WriteBlock(frontier.FirstBlock, make([]byte, int(frontier.Geometry.BytesPerBlock)))
\t\treturn Result{}, err
\t}
"""
        if original.count(admission_anchor) != 1:
            raise SystemExit("admission mutation anchor missing or ambiguous")
        source.write_text(original.replace(admission_anchor, admission_mutant))
        run("TestReopenReadyRefusesMalformedProtectedPrefixBeforeAnyEffects", False)
        source.write_text(original)

        run("TestReopenReadyStopsWhenSuffixBarrierFails", True)
        clear_anchor = """\tresult.Cleared, err = storagewalfrontierclear.ClearSuffix(device, log, data, snapshot.Frontier.Record.LastCommitLSN)
\tif err != nil {
\t\treturn result, err
\t}
"""
        clear_mutant = """\tresult.Cleared, err = storagewalfrontierclear.ClearSuffix(device, log, data, snapshot.Frontier.Record.LastCommitLSN)
\tif false && err != nil {
\t\treturn result, err
\t}
"""
        if original.count(clear_anchor) != 1:
            raise SystemExit("clear mutation anchor missing or ambiguous")
        source.write_text(original.replace(clear_anchor, clear_mutant))
        run("TestReopenReadyStopsWhenSuffixBarrierFails", False)
    finally:
        source.write_text(original)

    restored = hashlib.sha256(source.read_bytes()).hexdigest()
    if restored != pristine:
        raise SystemExit("mutation source was not restored exactly")

print("PASS TestReopenReadyRefusesMalformedProtectedPrefixBeforeAnyEffects")
print("PASS mutant rejected: repair before protected admission")
print("PASS TestReopenReadyStopsWhenSuffixBarrierFails")
print("PASS mutant rejected: replay after unacknowledged suffix clear")
print(f"PASS source restored: {pristine}")
