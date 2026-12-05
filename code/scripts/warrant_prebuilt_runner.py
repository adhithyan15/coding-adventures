#!/usr/bin/env python3
"""Positive-only Cargo runner for the VOS-D174 native test artifact."""
from __future__ import annotations

import hashlib
import json
import os
import pathlib
import sys
import time

import warrant_prebuilt as d174


def _fail(message: str) -> int:
    print(f"D174 runner: {message}", file=sys.stderr)
    return 70


def _wait_permit(
    directory: pathlib.Path,
    nonce: str,
    deadline: float,
    executable_size: int,
    executable_sha256: str,
) -> bool:
    ready = directory / "ready.json"
    permit = directory / "permit.json"
    try:
        d174._write_once(
            ready,
            {
                "argv": sys.argv[2:],
                "cwd": str(pathlib.Path.cwd().resolve(strict=True)),
                "environment": d174._env_snapshot(os.environ),
                "executable": str(pathlib.Path(sys.argv[1]).absolute()),
                "executable_size": executable_size,
                "executable_sha256": executable_sha256,
                "nonce": nonce,
                "runner_started_monotonic": time.monotonic(),
            },
        )
    except (OSError, d174.GateError) as error:
        _fail(f"could not create unique ready receipt: {error}")
        return False
    while time.monotonic() < deadline:
        try:
            raw = d174._read_file(permit, 64 * 1024)
        except FileNotFoundError:
            time.sleep(0.025)
            continue
        try:
            value = json.loads(
                raw,
                object_pairs_hook=d174._unique_json,
                parse_constant=d174._reject_json_constant,
            )
        except (json.JSONDecodeError, ValueError):
            return False
        if (
            not isinstance(value, dict)
            or set(value) != {"decision", "executable_size", "executable_sha256", "nonce"}
            or value.get("decision") != "launch"
            or type(value.get("executable_size")) is not int
            or value.get("executable_size") != executable_size
            or type(value.get("executable_sha256")) is not str
            or value.get("executable_sha256") != executable_sha256
            or type(value.get("nonce")) is not str
            or value.get("nonce") != nonce
        ):
            return False
        permit.unlink()
        return True
    return False


def main() -> int:
    if len(sys.argv) < 2:
        return _fail("Cargo did not pass an executable")
    private_text = os.environ.get("VOS_D174_PRIVATE_DIR", "")
    nonce = os.environ.get("VOS_D174_NONCE", "")
    package_text = os.environ.get("VOS_D174_PACKAGE_ROOT", "")
    deadline_text = os.environ.get("VOS_D174_DEADLINE", "")
    target_text = os.environ.get("VOS_D174_TARGET_DIR", "")
    if not private_text or not nonce or not package_text or not deadline_text or not target_text:
        return _fail("orchestrator handshake environment is incomplete")
    try:
        directory = pathlib.Path(private_text)
        package = pathlib.Path(package_text)
        deadline = float(deadline_text)
        target = pathlib.Path(target_text)
        executable = pathlib.Path(sys.argv[1])
        d174._check_path(directory, expect="dir")
        d174._check_path(package, expect="dir")
        size, digest = d174._path_identity(executable, target)
    except (OSError, ValueError, d174.GateError) as error:
        return _fail(f"artifact preflight failed: {error}")
    if len(sys.argv) != 2:
        return _fail("unexpected Cargo runner arguments")
    if not _wait_permit(directory, nonce, deadline, size, digest):
        return _fail("artifact was not authorized before the run deadline")
    try:
        permitted_size, permitted_digest = d174._path_identity(executable, target)
    except (OSError, ValueError, d174.GateError) as error:
        return _fail(f"could not revalidate the permitted artifact: {error}")
    if permitted_size != size or permitted_digest != digest:
        return _fail("test executable changed after permit and before launch")
    child_env = d174._env_snapshot(os.environ)
    if child_env.get("WARRANT_EVIDENCE_OUT") != "evidence/test-manifest.json":
        return _fail("positive manifest output environment is not the fixed expected path")
    for name in ("WARRANT_EVIDENCE_FAULT", "WARRANT_EVIDENCE_FILTER", "WARRANT_EVIDENCE_ATTACK"):
        if name in child_env:
            return _fail(f"positive run inherited sabotage variable {name}")
    try:
        child_started = time.monotonic()
        code, stdout, stderr, error, timed_out, overflow, clean = d174._run_guarded(
            [str(executable)],
            cwd=package,
            env=child_env,
            deadline=deadline,
            max_bytes=64 * 1024 * 1024,
        )
        if error:
            return _fail(error)
        if timed_out or overflow or not clean:
            return _fail("positive harness timed out, exceeded capture cap, or left a process")
        after_size, after_digest = d174._path_identity(executable, target)
        if after_size != size or after_digest != digest:
            return _fail("test executable identity changed during the positive run")
        child_finished = time.monotonic()
        for name, data in (("stdout.tap", stdout), ("stderr.bin", stderr)):
            path = directory / name
            fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, "wb") as stream:
                stream.write(data)
                stream.flush()
                os.fsync(stream.fileno())
        result = {
            "argv": sys.argv[2:],
            "child_exit": code,
            "child_started_monotonic": child_started,
            "child_finished_monotonic": child_finished,
            "cwd": str(pathlib.Path.cwd().resolve(strict=True)),
            "environment": child_env,
            "executable": str(executable.absolute()),
            "nonce": nonce,
            "stderr_bytes": len(stderr),
            "stderr_sha256": hashlib.sha256(stderr).hexdigest(),
            "stdout_bytes": len(stdout),
            "stdout_sha256": hashlib.sha256(stdout).hexdigest(),
            "executable_size": after_size,
            "executable_sha256": after_digest,
        }
        d174._write_once(directory / "result.json", result)
        return code
    except (OSError, ValueError, d174.GateError) as error:
        return _fail(f"positive capture failed: {error}")


if __name__ == "__main__":
    raise SystemExit(main())
