#!/usr/bin/env python3
"""Check dirty-log and four-copy completion requirements with clean controls."""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import tempfile

package = Path(__file__).resolve().parents[1]
env = os.environ.copy()
env.update({"GOWORK": "off", "GOTOOLCHAIN": "local", "GOMAXPROCS": "2", "GOFLAGS": "-p=1", "GOPROXY": "off"})
env.setdefault("GOCACHE", "/workspace/scratch/db-shared-go-compiler-cache.KMKqYD")
env.setdefault("TMPDIR", "/tmp")
env.setdefault("GOTMPDIR", "/tmp")

with tempfile.TemporaryDirectory(prefix="db12d6c9a-mutants-") as scratch:
    scratch_root = Path(scratch)
    root = scratch_root / package.name
    shutil.copytree(package, root, ignore=shutil.ignore_patterns("*.test", "*.out", "__pycache__"))
    mod = json.loads(subprocess.check_output(["go", "mod", "edit", "-json"], cwd=root, env=env, text=True))
    for replace in mod.get("Replace", []):
        old = replace["Old"]["Path"]
        if old == mod["Module"]["Path"]:
            continue
        name = replace["New"]["Path"].removeprefix("../")
        target = package.parent / name
        link = scratch_root / name
        if not link.exists() and not link.is_symlink():
            link.symlink_to(target, target_is_directory=True)

    source = root / "resetting.go"
    original = source.read_text()
    pristine = hashlib.sha256(original.encode()).hexdigest()

    def run(test: str, should_pass: bool) -> None:
        result = subprocess.run(
            ["go", "test", "-count=1", "-p=1", "-parallel=1", "-run", f"^{test}$", "-v", "."],
            cwd=root, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        )
        marker = ("--- PASS: " if should_pass else "--- FAIL: ") + test
        if (result.returncode != 0 if should_pass else result.returncode == 0) or marker not in result.stdout:
            raise SystemExit(f"expected named {'PASS' if should_pass else 'FAIL'} {test}\n{result.stdout}")

    try:
        dirty_test = "TestPrepareRefusalsHaveNoEffectsAndIdentifyFirstDirtyOrUnreadableLogPage"
        run(dirty_test, True)
        clean_test = "TestPrepareWritesZeroRankToFourSlotsAfterWholeClearLog"
        run(clean_test, True)

        dirty_anchor = """		for _, value := range page {
			if value != 0 {
				return Report{}, storagewalfrontierprefix.SlotError{Page: pageID, Cause: ErrLogNotCleared}
			}
		}
"""
        dirty_mutant = """		for _, value := range page {
			if false && value != 0 {
				return Report{}, storagewalfrontierprefix.SlotError{Page: pageID, Cause: ErrLogNotCleared}
			}
		}
"""
        if original.count(dirty_anchor) != 1:
            raise SystemExit("dirty-page mutation anchor missing or ambiguous")
        source.write_text(original.replace(dirty_anchor, dirty_mutant))
        run(dirty_test, False)
        source.write_text(original)

        loop_anchor = "for slot := int64(0); slot < 4; slot++ {"
        if original.count(loop_anchor) != 1:
            raise SystemExit("four-copy mutation anchor missing or ambiguous")
        source.write_text(original.replace(loop_anchor, "for slot := int64(0); slot < 3; slot++ {"))
        run(clean_test, False)
    finally:
        source.write_text(original)

    restored = hashlib.sha256(source.read_bytes()).hexdigest()
    if restored != pristine:
        raise SystemExit("mutation source was not restored exactly")

print("PASS TestPrepareRefusalsHaveNoEffectsAndIdentifyFirstDirtyOrUnreadableLogPage")
print("PASS mutant rejected: nonzero WAL suffix admitted")
print("PASS TestPrepareWritesZeroRankToFourSlotsAfterWholeClearLog")
print("PASS mutant rejected: only three copies acknowledged")
print(f"PASS source restored: {pristine}")
