"""Outer frame capture and a fixed trusted-tool observer selftest.

Host tool/configuration provenance and immutability are caller preconditions.
ldd is used only on these fixed trusted tools. The public selftest accepts no
candidate path; a separate native admission entry reuses the private lifecycle.
Neither frame capture nor fixture recognition grants eligibility.
Contract: VER35g-outer-container-observer.md; F13 remains unavailable.
"""

from __future__ import annotations

import base64
import binascii
import hashlib
import io
import json
import os
import re
import tarfile
import tempfile
import time
import uuid
from pathlib import Path, PurePosixPath

from ver35_candidate import CandidateError, _read_identity
from ver35_process import ToolError, run_trusted_tool

TOOLS = ("strace", "env", "dash", "cat", "id", "kill", "base64", "ls")
FIXTURES = {
    "uid": ("/usr/bin/id", "-u"),
    "status": ("/usr/bin/cat", "/proc/self/status"),
    "environment": ("/usr/bin/env",),
    "descriptors": ("/usr/bin/ls", "-1", "/proc/self/fd"),
    "trace-denial": ("/usr/bin/cat", "/trace/attempts"),
    "signal-denial": ("/usr/bin/kill", "-0", "1"),
}
MAX_SPOOL = 1024 * 1024
MAX_FRAME = 2 * MAX_SPOOL
MAX_BUNDLE = 64 * 1024 * 1024
LABEL = "org.coding-adventures.ver35-probe"
PROXIES = ("HTTP_PROXY", "HTTPS_PROXY", "FTP_PROXY", "ALL_PROXY", "NO_PROXY",
           "http_proxy", "https_proxy", "ftp_proxy", "all_proxy", "no_proxy")
SUPERVISOR = r'''
status=0
/usr/bin/env -i /usr/bin/strace -f -v --kill-on-exit -s 4096 -o /trace/attempts -u 65534:65534 -- "$@" > /trace/stdout 2> /trace/stderr || status=$?
printf 'ver35-observer-fixture-v1\n%s\n' "$status" || exit 125
for file in stdout stderr attempts; do
  /usr/bin/base64 -w 0 "/trace/$file" || exit 125
  printf '\n' || exit 125
done
'''


class ProbeError(Exception):
    """Fixed refusal; no tool output, paths or environment interpolation."""


def decode_frame(payload):
    """Bounded root export, not an arbitrary trace parser."""
    if type(payload) is not bytes or len(payload) > MAX_FRAME:
        raise ProbeError("observer export exceeds transport limit")
    fields = payload.split(b"\n")
    if (len(fields) != 6 or fields[0] != b"ver35-observer-fixture-v1" or fields[-1]
            or not re.fullmatch(rb"0|[1-9][0-9]{0,2}", fields[1]) or int(fields[1]) > 255):
        raise ProbeError("observer export framing is invalid")
    decoded, total = [], 0
    for field in fields[2:5]:
        try:
            value = base64.b64decode(field, validate=True)
        except (ValueError, binascii.Error):
            raise ProbeError("observer export encoding is invalid") from None
        total += len(value)
        if base64.b64encode(value) != field or total > MAX_SPOOL:
            raise ProbeError("observer export is noncanonical or oversized")
        decoded.append(value)
    if not decoded[2]:
        raise ProbeError("observer trace is empty")
    return int(fields[1]), *decoded


def _image_path(path):
    if (type(path) is not str or not path.startswith("/") or len(path) > 4096
            or any(ord(char) < 32 for char in path)):
        raise ProbeError("trusted runtime path is unsupported")
    parts = path.split("/")[1:]
    if not parts or len(parts) > 32 or any(part in ("", ".", "..") for part in parts):
        raise ProbeError("trusted runtime path is unsupported")
    return path[1:]


def _bundle(run):
    paths = {"/usr/bin/" + tool for tool in TOOLS}
    for tool in TOOLS:
        result = run(["/usr/bin/ldd", "/usr/bin/" + tool], 128 * 1024)
        if result.returncode:
            raise ProbeError("trusted fixture runtime discovery failed")
        try:
            output = result.stdout.decode("utf-8")
        except UnicodeError:
            raise ProbeError("trusted fixture runtime metadata is invalid") from None
        if "not found" in output:
            raise ProbeError("trusted fixture runtime dependency is unavailable")
        for line in output.splitlines():
            match = re.search(r"(?:=>\s+)?(/[^\s]+)\s+\(", line)
            if match:
                _image_path(match[1])
                paths.add(match[1])
        if len(paths) > 64:
            raise ProbeError("trusted fixture runtime closure exceeds limit")
    payloads, identities, total = {}, {}, 0
    try:
        for path in sorted(paths):
            name = _image_path(path)
            # Resolution is confined to the already trusted immutable tool
            # tree. The final component walk/read is descriptor-hardened.
            identity, payload = _read_identity(Path(path).resolve(strict=True), min(16 * 1024 * 1024, MAX_BUNDLE - total), collect=True)
            total += identity["length"]
            if total > MAX_BUNDLE:
                raise ProbeError("trusted fixture bundle exceeds limit")
            payloads[name], identities[path] = payload, identity
    except (OSError, RuntimeError, CandidateError):
        raise ProbeError("trusted fixture tool bytes are unavailable") from None
    return payloads, identities


def _write_tar(path, payloads):
    directories = {"trace"}
    for name in payloads:
        directories.update(str(parent) for parent in PurePosixPath(name).parents if str(parent) != ".")
    with tarfile.open(path, "w", format=tarfile.USTAR_FORMAT) as archive:
        for name in sorted(directories):
            info = tarfile.TarInfo(name)
            info.type = tarfile.DIRTYPE
            info.mode = 0o700 if name == "trace" else 0o755
            archive.addfile(info)
        for name, payload in sorted(payloads.items()):
            info = tarfile.TarInfo(name)
            info.mode, info.size = 0o555, len(payload)
            archive.addfile(info, io.BytesIO(payload))


def _arguments(name, image, fixture):
    arguments = [
        "run", "--rm", "--pull", "never", "--name", name, "--user", "0:0",
        "--network", "none", "--ipc", "private", "--read-only", "--cap-drop", "ALL",
        "--cap-add", "SYS_PTRACE", "--cap-add", "SETUID", "--cap-add", "SETGID",
        "--security-opt", "no-new-privileges", "--pids-limit", "32", "--memory", "128m",
        "--cpus", "1", "--tmpfs", "/trace:rw,nosuid,nodev,noexec,mode=0700,size=1048576",
    ]
    for key in PROXIES:
        arguments.extend(["--env", key])
    return arguments + [image, "/usr/bin/dash", "-c", SUPERVISOR, "observer", *fixture]


def _status_facts(payload):
    try:
        fields = {}
        for line in payload.decode("ascii").splitlines():
            key, separator, value = line.partition(":")
            if separator:
                if key in fields:
                    raise ProbeError("subject status metadata is ambiguous")
                fields[key] = value.strip()
        return (
            fields["Uid"].split() == ["65534"] * 4
            and fields["Gid"].split() == ["65534"] * 4
            and fields["Groups"] == ""
            and fields["NoNewPrivs"] == "1"
            and all(fields[key] == "0000000000000000" for key in ("CapInh", "CapPrm", "CapEff", "CapAmb"))
        )
    except (UnicodeError, KeyError):
        raise ProbeError("subject status metadata is incomplete") from None


def _digest(payload):
    return {"length": len(payload), "sha256": hashlib.sha256(payload).hexdigest()}


def _observe(kind, frame):
    status, stdout, stderr, trace = frame
    expected = 1 if kind.endswith("denial") else 0
    # Narrow fixture recognition only. Candidate validation must use the
    # independently reviewed strict grammar reader, never this recognizer.
    observed = (
        status == expected
        and re.search(rb'execve\("' + re.escape(FIXTURES[kind][0].encode()) + rb'",[^\n]* = 0\n', trace) is not None
        and (f"+++ exited with {expected} +++".encode() in trace)
    )
    if kind == "uid":
        observed &= stdout == b"65534\n"
    elif kind == "status":
        observed &= _status_facts(stdout)
    elif kind == "environment":
        observed &= stdout == b""
    elif kind == "descriptors":
        # ls opens one directory descriptor while enumerating its own fds.
        # A leaked saved shell/export fd would force a fifth visible entry.
        observed &= stdout.splitlines() == [b"0", b"1", b"2", b"3"]
    elif kind == "trace-denial":
        observed &= re.search(rb'openat\(AT_FDCWD, "/trace/attempts", O_RDONLY\)\s+= -1 EACCES\b', trace) is not None
    elif kind == "signal-denial":
        observed &= re.search(rb'kill\(1, 0\)\s+= -1 EPERM\b', trace) is not None
    if not observed:
        raise ProbeError("trusted observer fixture boundary was not observed")
    return {"subject_returncode": status, "stdout": _digest(stdout),
            "stderr": _digest(stderr), "trace": _digest(trace)}


def cleanup_container(name, cli):
    if type(name) is not str or not re.fullmatch(
        r"ver35-observer-[0-9a-f]{32}-(?:uid|status|environment|descriptors|trace-denial|signal-denial|pilot)", name
    ):
        raise ProbeError("observer cleanup name is outside the fixture scope")
    cli(["rm", "-f", name], 64 * 1024, cleanup=True)
    result = cli(["ps", "-a", "--filter", f"name=^/{name}$", "--format", "{{.ID}}"], 4096, cleanup=True)
    if result.returncode or result.stdout.strip():
        raise ProbeError("outer observer container cleanup is unconfirmed")


def _capture_outer(bundle, fixtures, *, docker=None):
    """Shared trusted application boundary; capture frames, never grade subjects.

    The caller admits immutable payloads and fixed invocations before entering
    here. `bundle` is a trusted assembler, never candidate-supplied executable
    code. Public native admission is a separate, narrower entry.
    """
    if not fixtures or not set(fixtures) <= set(FIXTURES) | {"pilot"}:
        raise ProbeError("outer capture scope is unsupported")
    if os.name != "posix" or not Path("/proc/self/status").is_file():
        raise ProbeError("outer observer fixture requires Linux")
    if docker is None:
        docker = next((path for path in ("/usr/local/bin/docker", "/usr/bin/docker") if Path(path).is_file()), None)
        if docker is None:
            raise ProbeError("trusted Docker fixture client is unavailable")
    nonce = "ver35-observer-" + uuid.uuid4().hex
    base = [docker, "--host=unix:///var/run/docker.sock"]
    deadline = time.monotonic() + 120
    image, active, imported = None, None, False

    def run(argv, cap=MAX_FRAME, *, cleanup=False):
        remaining = 5 if cleanup else min(30, deadline - time.monotonic())
        if remaining <= 0:
            raise ProbeError("outer observer fixture deadline exceeded")
        return run_trusted_tool(argv, environment={"PATH": "/usr/bin:/bin", "LC_ALL": "C"},
                                cwd="/", seconds=remaining, max_output=cap)

    def cli(args, cap=MAX_FRAME, *, cleanup=False):
        return run(base + args, cap, cleanup=cleanup)

    def inspect_tag(*, cleanup=False):
        result = cli(["image", "inspect", nonce, "--format", "{{json .}}"], 64 * 1024, cleanup=cleanup)
        if result.returncode:
            raise ProbeError("fixture image identity cannot be confirmed")
        try:
            metadata = json.loads(result.stdout)
            ident = metadata["Id"]
            if (not re.fullmatch(r"sha256:[0-9a-f]{64}", ident)
                    or metadata["Config"]["Labels"].get(LABEL) != nonce
                    or image is not None and ident != image):
                raise ProbeError("fixture image identity differs from import")
            return ident
        except (ValueError, TypeError, KeyError, AttributeError):
            raise ProbeError("fixture image metadata is invalid") from None

    try:
        if cli(["version", "--format", "{{.Server.Version}}"], 4096).returncode:
            raise ProbeError("Docker observer daemon is unavailable")
        payloads, identities = bundle(run)
        observations = {}
        with tempfile.TemporaryDirectory(prefix="ver35-outer-") as work:
            archive = Path(work) / "root.tar"
            _write_tar(archive, payloads)
            imported = True  # a failed client may complete its daemon request
            result = cli(["import", "--change", f"LABEL {LABEL}={nonce}", str(archive), nonce], 4096)
            if result.returncode:
                raise ProbeError("trusted fixture image import failed")
            claimed_image = result.stdout.decode("ascii").strip()
            if not re.fullmatch(r"sha256:[0-9a-f]{64}", claimed_image):
                raise ProbeError("trusted fixture image identity is invalid")
            image = claimed_image
            inspect_tag()
            for kind, fixture in fixtures.items():
                active = nonce + "-" + kind
                result = cli(_arguments(active, image, fixture))
                if result.returncode:
                    raise ProbeError("trusted observer export failed")
                observations[kind] = decode_frame(result.stdout)
                cleanup_container(active, cli)
                active = None
        return {"image": image, "tools": identities, "frames": observations}
    except (ToolError, UnicodeError, OSError, ValueError, tarfile.TarError):
        raise ProbeError("outer observer fixture execution failed") from None
    finally:
        problems = []
        if active is not None:
            try:
                cleanup_container(active, cli)
            except (ToolError, ProbeError):
                problems.append(True)
        if imported:
            try:
                inspect_tag(cleanup=True)
                if cli(["image", "rm", nonce], 64 * 1024, cleanup=True).returncode:
                    problems.append(True)
            except (ToolError, ProbeError):
                problems.append(True)
        if problems:
            raise ProbeError("outer observer resource cleanup is unconfirmed")


def probe_outer_observer(*, docker=None):
    """No candidate path/command argument exists in this fixed-tool selftest."""
    captured = _capture_outer(_bundle, FIXTURES, docker=docker)
    return {"schema": "ver35-outer-observer-probe-v1", "diagnostic_only": True,
            "image": captured["image"], "tools": captured["tools"],
            "fixtures": {kind: _observe(kind, frame) for kind, frame in captured["frames"].items()}}


if __name__ == "__main__":
    try:
        print(json.dumps(probe_outer_observer(), sort_keys=True))
    except ProbeError as error:
        print(json.dumps({"schema": "ver35-outer-observer-probe-v1", "diagnostic_only": True,
                          "status": "unavailable-or-failed", "reason": str(error)}, sort_keys=True))
        raise SystemExit(1) from None
