#!/usr/bin/env python3
"""Run isolated commit-order and frontier-rank semantic mutations."""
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

with tempfile.TemporaryDirectory(prefix="db12d6c8b-mutants-") as scratch:
    scratch_root = Path(scratch)
    root = scratch_root / package.name
    shutil.copytree(package, root, ignore=shutil.ignore_patterns("*.test", "*.out", "__pycache__"))
    for relative in re.findall(r"=> \.\./([^\s]+)", (root / "go.mod").read_text()):
        if relative != package.name:
            (scratch_root / relative).symlink_to(package.parent / relative, target_is_directory=True)
    source = root / "commit.go"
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
        run("TestCommitDoesNotApplyBeforeAllFrontierCopiesAcknowledge", True)
        publish_anchor = """\tresult.Log, err = storagewalpublishcommit.Publish(device, log, data, txID, images)
\tif err != nil {
\t\treturn result, err
\t}

\tresult.Frontier, err = storagewalfrontierbankpublication.Publish(
"""
        publish_mutant = """\tresult.Log, err = storagewalpublishcommit.Publish(device, log, data, txID, images)
\tif err != nil {
\t\treturn result, err
\t}
\tresult.Data, err = storagewalredoapply.Replay(device, data, result.Log.Committed)
\tif err != nil {
\t\treturn result, err
\t}

\tresult.Frontier, err = storagewalfrontierbankpublication.Publish(
"""
        if original.count(publish_anchor) != 1:
            raise SystemExit("early-data mutation anchor missing or ambiguous")
        source.write_text(original.replace(publish_anchor, publish_mutant))
        run("TestCommitDoesNotApplyBeforeAllFrontierCopiesAcknowledge", False)
        source.write_text(original)

        run("TestCommitPublishesWALThenAllFrontiersThenData", True)
        rank_anchor = "device, log, data, checkpoint, frontier, snapshot.Frontier.Record, result.Log.LastLSN,"
        rank_mutant = "device, log, data, checkpoint, frontier, snapshot.Frontier.Record, snapshot.Frontier.Record.LastCommitLSN+1,"
        if original.count(rank_anchor) != 1:
            raise SystemExit("frontier-rank mutation anchor missing or ambiguous")
        source.write_text(original.replace(rank_anchor, rank_mutant))
        run("TestCommitPublishesWALThenAllFrontiersThenData", False)
    finally:
        source.write_text(original)

    restored = hashlib.sha256(source.read_bytes()).hexdigest()
    if restored != pristine:
        raise SystemExit("mutation source was not restored exactly")

print("PASS TestCommitDoesNotApplyBeforeAllFrontierCopiesAcknowledge")
print("PASS mutant rejected: data replay before frontier publication")
print("PASS TestCommitPublishesWALThenAllFrontiersThenData")
print("PASS mutant rejected: frontier advances by wrong rank")
print(f"PASS source restored: {pristine}")
