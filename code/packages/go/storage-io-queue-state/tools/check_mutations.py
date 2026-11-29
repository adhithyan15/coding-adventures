#!/usr/bin/env python3
"""Run named queue controls with private source and portable Go paths."""
from __future__ import annotations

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


def local_replacements(source: Path, package: Path, env: dict[str, str]) -> None:
	module = json.loads(subprocess.check_output([GO, "mod", "edit", "-json"], cwd=source, env=env, text=True))
	arguments = [GO, "mod", "edit"]
	for item in module.get("Replace") or []:
		old = item["Old"]
		new_path = item["New"].get("Path")
		if not new_path:
			continue
		old_spec = old["Path"]
		if old.get("Version"):
			old_spec += "@" + old["Version"]
		arguments.append(f"-replace={old_spec}={(source / new_path).resolve()}")
	if len(arguments) > 3:
		subprocess.run(arguments, cwd=package, env=env, check=True)


def run(test_name: str, package: Path, env: dict[str, str], overlay: Path | None = None) -> subprocess.CompletedProcess[str]:
	command = [GO, "test", "-count=1", "-v", "-run", f"^{test_name}$"]
	if overlay is not None:
		command.extend(["-overlay", str(overlay)])
	return subprocess.run(command + ["."], cwd=package, env=env, text=True, capture_output=True, check=False)


def clean(test_name: str, package: Path, env: dict[str, str]) -> None:
	result = run(test_name, package, env)
	if result.returncode != 0 or f"--- PASS: {test_name}" not in result.stdout:
		raise RuntimeError(f"clean witness {test_name} failed:\n{result.stdout}")
	print(f"CLEAN PASS {test_name}")


def killed(test_name: str, package: Path, env: dict[str, str], source: Path, replacement_text: str, marker: str) -> None:
	with tempfile.TemporaryDirectory(prefix="db07a-mutant-") as scratch:
		directory = Path(scratch)
		replacement = directory / source.name
		replacement.write_text(replacement_text, encoding="utf-8")
		overlay = directory / "overlay.json"
		overlay.write_text(json.dumps({"Replace": {str(source.resolve()): str(replacement.resolve())}}), encoding="utf-8")
		result = run(test_name, package, env, overlay)
		if result.returncode == 0 or marker not in result.stdout:
			raise RuntimeError(f"mutant survived or missed {marker!r}:\n{result.stdout}")
		print(f"MUTANT KILLED {test_name}: {marker}")


def main() -> int:
	env = environment()
	with tempfile.TemporaryDirectory(prefix="storage-io-queue-state-controls-") as scratch:
		package = Path(scratch) / SOURCE_PACKAGE.name
		shutil.copytree(SOURCE_PACKAGE, package, ignore=shutil.ignore_patterns("__pycache__", "*.test", "*.out"))
		local_replacements(SOURCE_PACKAGE, package, env)
		source = package / "queue.go"
		contents = source.read_text(encoding="utf-8")

		selected = "id := state.pending[index]\n\tcopy(next.pending[index:], state.pending[index+1:int(state.pendingCount)])"
		if contents.count(selected) != 1:
			raise RuntimeError("selected-dispatch mutation anchor is not unique")
		clean("TestDispatchesOldestPendingRequestControl", package, env)
		killed(
			"TestDispatchesOldestPendingRequestControl", package, env, source,
			contents.replace(selected, "id := state.pending[int(state.pendingCount)-1]\n\tcopy(next.pending[index:], state.pending[index+1:int(state.pendingCount)])", 1),
			"dispatch selected ID",
		)

		capacity = "if int(state.pendingCount)+int(state.activeCount) >= int(state.depth) {"
		if contents.count(capacity) != 1:
			raise RuntimeError("active-capacity mutation anchor is not unique")
		clean("TestCapacityIncludesActiveRequestsControl", package, env)
		killed(
			"TestCapacityIncludesActiveRequestsControl", package, env, source,
			contents.replace(capacity, "if int(state.pendingCount) >= int(state.depth) {", 1),
			"submit while active returned state",
		)

		clean("TestDispatchAtActivatesSelectedControl", package, env)
		killed(
			"TestDispatchAtActivatesSelectedControl", package, env, source,
			contents.replace(selected, "id := state.pending[0]\n\tcopy(next.pending[index:], state.pending[index+1:int(state.pendingCount)])", 1),
			"selected pending ID",
		)

		remaining = "copy(next.pending[index:], state.pending[index+1:int(state.pendingCount)])"
		if contents.count(remaining) != 1:
			raise RuntimeError("remaining-order mutation anchor is not unique")
		clean("TestDispatchAtPreservesArrivalOrderControl", package, env)
		killed(
			"TestDispatchAtPreservesArrivalOrderControl", package, env, source,
			contents.replace(remaining, "copy(next.pending[index:], state.pending[:int(state.pendingCount)-1])", 1),
			"remaining pending order changed",
		)
	return 0


if __name__ == "__main__":
	try:
		sys.exit(main())
	except (OSError, RuntimeError, subprocess.SubprocessError, ValueError, KeyError) as error:
		print(error, file=sys.stderr)
		sys.exit(1)
