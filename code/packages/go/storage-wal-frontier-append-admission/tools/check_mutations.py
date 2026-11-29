#!/usr/bin/env python3
"""Run isolated semantic mutants for suffix content and page ordering."""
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

with tempfile.TemporaryDirectory(prefix="db12d6c8a-mutants-") as scratch:
    scratch_root = Path(scratch)
    root = scratch_root / package.name
    shutil.copytree(package, root, ignore=shutil.ignore_patterns("*.test", "*.out", "__pycache__"))
    for relative in re.findall(r"=> \.\./([^\s]+)", (root / "go.mod").read_text()):
        if relative != package.name:
            (scratch_root / relative).symlink_to(package.parent / relative, target_is_directory=True)
    source = root / "append_admission.go"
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
        run("TestCaptureRejectsCompleteUnauthorizedSuffixTransaction", True)
        uncleared_anchor = """\t\tfor _, value := range page {
\t\t\tif value != 0 {
\t\t\t\treturn storagewalfrontieradmission.Snapshot{}, storagewalfrontierprefix.SlotError{Page: pageID, Cause: ErrUnclearedSuffix}
\t\t\t}
\t\t}
"""
        uncleared_mutant = uncleared_anchor.replace("if value != 0", "if false && value != 0")
        if original.count(uncleared_anchor) != 1:
            raise SystemExit("uncleared suffix mutation anchor missing or ambiguous")
        source.write_text(original.replace(uncleared_anchor, uncleared_mutant))
        run("TestCaptureRejectsCompleteUnauthorizedSuffixTransaction", False)
        source.write_text(original)

        run("TestCaptureWrapsSuffixReadAndWidthFailuresAtExactPage", True)
        read_anchor = """\t\tpage, err := pager.ReadPage(pageID)
\t\tif err != nil {
\t\t\treturn storagewalfrontieradmission.Snapshot{}, storagewalfrontierprefix.SlotError{Page: pageID, Cause: err}
\t\t}
"""
        read_mutant = """\t\tpage, err := pager.ReadPage(pageID)
\t\tif err != nil {
\t\t\tcontinue
\t\t}
"""
        if original.count(read_anchor) != 1:
            raise SystemExit("suffix read mutation anchor missing or ambiguous")
        source.write_text(original.replace(read_anchor, read_mutant))
        run("TestCaptureWrapsSuffixReadAndWidthFailuresAtExactPage", False)
    finally:
        source.write_text(original)

    restored = hashlib.sha256(source.read_bytes()).hexdigest()
    if restored != pristine:
        raise SystemExit("mutation source was not restored exactly")

print("PASS TestCaptureRejectsCompleteUnauthorizedSuffixTransaction")
print("PASS mutant rejected: complete unauthorized suffix accepted")
print("PASS TestCaptureWrapsSuffixReadAndWidthFailuresAtExactPage")
print("PASS mutant rejected: read continues past first refused suffix page")
print(f"PASS source restored: {pristine}")
