#!/usr/bin/env python3
"""Run separate clean controls and anchored workload mutations."""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

SOURCE_PACKAGE = Path(__file__).resolve().parents[1]
GO = os.environ.get("GO") or "go"


def environment() -> dict[str, str]:
	return dict(os.environ, GOTOOLCHAIN="local", GOWORK="off", GOPROXY="off", GOMAXPROCS="2", GOFLAGS="-p=1")


def local_replacements(source: Path, package: Path, env: dict[str, str]) -> dict[str, Path]:
	module = json.loads(subprocess.check_output([GO, "mod", "edit", "-json"], cwd=source, env=env, text=True))
	arguments = [GO, "mod", "edit"]
	resolved: dict[str, Path] = {}
	for item in module.get("Replace") or []:
		old = item["Old"]
		new_path = item["New"].get("Path")
		if not new_path:
			continue
		old_spec = old["Path"]
		if old.get("Version"):
			old_spec += "@" + old["Version"]
		target = (source / new_path).resolve()
		arguments.append(f"-replace={old_spec}={target}")
		resolved[old["Path"]] = target
	if len(arguments) > 3:
		subprocess.run(arguments, cwd=package, env=env, check=True)
	return resolved


def run(name: str, test: str, package: Path, env: dict[str, str], overlay: Path | None = None, mutant: bool = False) -> None:
	args = [GO, "test", "-count=1", "-v", "-run", f"^{test}$"]
	if overlay is not None:
		args += ["-overlay", str(overlay)]
	args.append(".")
	result = subprocess.run(args, cwd=package, env=env, text=True, capture_output=True, check=False)
	marker = ("--- FAIL: " if mutant else "--- PASS: ") + test
	if mutant:
		good = result.returncode != 0 and marker in result.stdout and "shortest" in result.stdout.lower()
	else:
		good = result.returncode == 0 and marker in result.stdout
	if not good:
		raise RuntimeError(f"{name}: expected {marker!r}, status={result.returncode}\n{result.stdout}")
	print(f"{name}: PASS ({marker}; exit {result.returncode})")


def main() -> int:
	env = environment()
	with tempfile.TemporaryDirectory(prefix="hdd-workload-mutants-") as temporary:
		temp = Path(temporary)
		package = temp / SOURCE_PACKAGE.name
		shutil.copytree(SOURCE_PACKAGE, package, ignore=shutil.ignore_patterns("*.test", "*.out", "__pycache__"))
		resolved = local_replacements(SOURCE_PACKAGE, package, env)
		dispatch_path = next(path for module, path in resolved.items() if module.endswith("/hdd-dispatch-selection")) / "selection.go"
		workload_path = package / "workload.go"
		anchors = {
			SOURCE_PACKAGE / "workload.go": hashlib.sha256((SOURCE_PACKAGE / "workload.go").read_bytes()).hexdigest(),
			dispatch_path: hashlib.sha256(dispatch_path.read_bytes()).hexdigest(),
		}

		run("clean-selected-index", "TestShortestServiceDispatchesChosenIndexControl", package, env)
		source = workload_path.read_text()
		old = "storageioqueuestate.DispatchAt(queue, decision.Index)"
		new = "storageioqueuestate.DispatchAt(queue, 0)"
		if source.count(old) != 1:
			raise RuntimeError("selected-index mutation anchor count mismatch")
		replacement = temp / "workload-mut.go"
		replacement.write_text(source.replace(old, new))
		overlay = temp / "overlay.json"
		overlay.write_text(json.dumps({"Replace": {str(workload_path.resolve()): str(replacement.resolve())}}))
		run("mutant-selected-index", "TestShortestServiceDispatchesChosenIndexControl", package, env, overlay, mutant=True)

		run("clean-rotation-cost", "TestShortestServiceUsesRotationControl", package, env)
		source = dispatch_path.read_text()
		old = "plan.TotalTicks < selected.Timing.TotalTicks"
		new = "plan.SeekTicks < selected.Timing.SeekTicks"
		if source.count(old) != 1:
			raise RuntimeError("rotation-cost mutation anchor count mismatch")
		replacement = temp / "selection-mut.go"
		replacement.write_text(source.replace(old, new))
		overlay = temp / "overlay-lower.json"
		overlay.write_text(json.dumps({"Replace": {str(dispatch_path.resolve()): str(replacement.resolve())}}))
		run("mutant-rotation-cost", "TestShortestServiceUsesRotationControl", package, env, overlay, mutant=True)

	for path, expected in anchors.items():
		if hashlib.sha256(path.read_bytes()).hexdigest() != expected:
			raise RuntimeError(f"production source changed during controls: {path}")
	print("restored-production-digests: PASS")
	return 0


if __name__ == "__main__":
	try:
		sys.exit(main())
	except (OSError, RuntimeError, subprocess.SubprocessError, ValueError, KeyError, StopIteration) as error:
		print(error, file=sys.stderr)
		sys.exit(1)
