#!/usr/bin/env python3
"""Reject skipping old redo or advancing before all four frontier acks."""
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

with tempfile.TemporaryDirectory(prefix="db12d6c9b-mutants-") as scratch:
	root = Path(scratch) / package.name
	shutil.copytree(package, root, ignore=shutil.ignore_patterns("*.test", "*.out", "__pycache__"))
	mod = json.loads(subprocess.check_output(["go", "mod", "edit", "-json"], cwd=root, env=env, text=True))
	for replacement in mod.get("Replace", []):
		module = replacement["Old"]["Path"]
		if module == mod["Module"]["Path"]:
			continue
		name = replacement["New"]["Path"].removeprefix("../")
		link = Path(scratch) / name
		if not link.exists() and not link.is_symlink():
			link.symlink_to(package.parent / name, target_is_directory=True)

	source = root / "advance.go"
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
		reopen_test = "TestAdvanceEmptyReadyPredecessorUsesZeroFrontierRank"
		run(reopen_test, True)
		reopen_anchor = "report.Reopen, err = storagewalfrontierreopen.ReopenReady(device, log, data, checkpoint, frontier)"
		if original.count(reopen_anchor) != 1:
			raise SystemExit("old-redo mutation anchor missing or ambiguous")
		source.write_text(original.replace(reopen_anchor, "report.Reopen, err = storagewalfrontierreopen.Result{}, nil"))
		run(reopen_test, False)
		source.write_text(original)

		bank_test = "TestAdvanceRequiresFourBankAcknowledgementsBeforeReady"
		run(bank_test, True)
		prepare_anchor = "report.Prepared, err = storagewalfrontierresetting.Prepare(device, log, data, checkpoint, frontier, target)"
		if original.count(prepare_anchor) != 1:
			raise SystemExit("four-bank mutation anchor missing or ambiguous")
		source.write_text(original.replace(prepare_anchor, "report.Prepared = storagewalfrontierresetting.Report{Prepared: true, ConfirmedCopies: 3}; err = nil"))
		run(bank_test, False)
	finally:
		source.write_text(original)

	if hashlib.sha256(source.read_bytes()).hexdigest() != pristine:
		raise SystemExit("mutation source was not restored exactly")

print("PASS TestAdvanceEmptyReadyPredecessorUsesZeroFrontierRank")
print("PASS mutant rejected: skip old Ready redo/reopen")
print("PASS TestAdvanceRequiresFourBankAcknowledgementsBeforeReady")
print("PASS mutant rejected: Ready after only three bank acknowledgements")
print(f"PASS source restored: {pristine}")
