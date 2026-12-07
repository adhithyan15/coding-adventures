#!/usr/bin/env python3
"""Run named behavioral mutations in disposable, buildable Go copies."""
from pathlib import Path
import os
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parents[1]
SIBLING = HERE.parent / "storage-leveldb-file-name"
GO = os.environ.get("GO", "go")

mutations = {
    "no-create": ("TestOpenRootMissingDoesNotCreate", "return root.OpenFile(name, os.O_RDWR, 0)", "return root.OpenFile(name, os.O_RDWR|os.O_CREATE, 0o600)"),
    "close-after-refusal": ("TestOpenStatFailureClosesOnceAndReturnsFirstError", "return nil, closeAfterRefusal(opened, err)", "return nil, err"),
    "close-sharing": ("TestOpenMethodsSnapshotAndSharedClose", "state.closeOne.Do(func() {\n\t\tstate.mu.Lock()\n\t\tstate.closed = true\n\t\t// Holding the write lock drains every in-flight operation before\n\t\t// closing the borrowed descriptor, and prevents a new operation from\n\t\t// starting. Keep the lock through Close so descriptor use and close\n\t\t// cannot overlap even for unusual File implementations.\n\t\tstate.closeErr = state.closer.Close()\n\t\tstate.mu.Unlock()\n\t})", "func() {\n\t\tstate.mu.Lock()\n\t\tstate.closed = true\n\t\t// Holding the write lock drains every in-flight operation before\n\t\t// closing the borrowed descriptor, and prevents a new operation from\n\t\t// starting. Keep the lock through Close so descriptor use and close\n\t\t// cannot overlap even for unusual File implementations.\n\t\tstate.closeErr = state.closer.Close()\n\t\tstate.mu.Unlock()\n\t}()"),
}

def run(pkg, test):
    env = os.environ.copy()
    env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOFLAGS": "-p=2", "GOMAXPROCS": "2"})
    return subprocess.run([GO, "test", "-count=1", "-run", "^" + test + "$", "."], cwd=pkg, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)

for name, (test, old, new) in mutations.items():
    with tempfile.TemporaryDirectory(prefix="writable-wal-mutation-") as tmp:
        root = Path(tmp) / "go"
        shutil.copytree(HERE, root / HERE.name)
        shutil.copytree(SIBLING, root / SIBLING.name)
        pkg = root / HERE.name
        baseline = run(pkg, test)
        if baseline.returncode != 0:
            raise SystemExit(f"{name}: baseline failed:\n{baseline.stdout}")
        source = (pkg / "open.go").read_text()
        if source.count(old) != 1:
            raise SystemExit(f"{name}: targeted source arm not found exactly once")
        (pkg / "open.go").write_text(source.replace(old, new, 1))
        mutated = run(pkg, test)
        if mutated.returncode == 0 or f"--- FAIL: {test}" not in mutated.stdout or "build failed" in mutated.stdout:
            raise SystemExit(f"{name}: mutation did not produce a test failure:\n{mutated.stdout}")
        print(f"{name}: baseline pass; behavioral assertion killed mutation")
