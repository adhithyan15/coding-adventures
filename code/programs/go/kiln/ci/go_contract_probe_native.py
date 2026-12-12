#!/usr/bin/env python3
"""Selected Linux/amd64 host adapter for KILN09's fixed compiler experiment.

This is trusted developer/CI application code, outside Kiln's sandbox. It is
not an arbitrary-source service or proof of hermetic reads. The pure gate and
runner contract receive bytes; only this named adapter opens host files,
measures time or starts explicitly selected tools and the fixed executable.
"""

import argparse
from dataclasses import dataclass
import io
import json
import os
from pathlib import Path
import selectors
import signal
import stat
import subprocess
import sys
import tarfile
import time

from compiler_contract import CompileContext
from go_contract_probe import (
    CASE_NAMES, ExecutionResult, LinkFailure, ProbeFailure, SplitArtifacts, canonical,
    digest, fact, run_probe, sources,
)

SDK_SHA256 = "031f088e5d955bab8657ede27ad4e3bc5b7c1ba281f05f245bcc304f327c987a"
MAX_ARTIFACT = 64 << 20
MAX_STREAM = 1 << 20
TARGET = ("linux", "amd64", "v1")
TOOL_PATHS = {"go": "bin/go", **{name: f"pkg/tool/linux_amd64/{name}" for name in ("compile", "asm", "link")}}


def require_host():
    if (sys.platform != "linux" or os.uname().machine != "x86_64"
            or any(not hasattr(os, name) for name in ("O_NOFOLLOW", "O_DIRECTORY", "O_CLOEXEC", "O_NONBLOCK"))):
        raise ProbeFailure("unsupported_native_profile")


def directory(path):
    """Walk an explicit absolute directory without following any static link."""
    path = Path(path)
    # POSIX preserves an exactly-double slash anchor lexically, while Linux
    # resolves it like "/". Refuse that alias rather than normalize it through
    # the outside-checkout guard or the descriptor walker.
    if (not path.is_absolute() or path.anchor != "/" or str(path) != os.path.normpath(str(path))
            or any(char.isspace() or ord(char) < 32 or ord(char) == 127 or char in "=,;:\\<>"
                   for char in str(path))):
        raise ProbeFailure("invalid_directory_path")
    fd = os.open("/", os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
    try:
        for part in path.parts[1:]:
            if part in {"", ".", ".."}:
                raise ProbeFailure("invalid_directory_component")
            child = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=fd)
            os.close(fd)
            fd = child
        return fd
    except BaseException:
        os.close(fd)
        raise


def file_identity(value):
    return (value.st_dev, value.st_ino, value.st_size, value.st_mtime_ns, value.st_ctime_ns)


def regular_bytes(path, limit):
    path = Path(path)
    parent = directory(path.parent)
    try:
        fd = os.open(path.name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC, dir_fd=parent)
    finally:
        os.close(parent)
    with os.fdopen(fd, "rb") as stream:
        before = os.fstat(stream.fileno())
        if not stat.S_ISREG(before.st_mode) or before.st_size < 0 or before.st_size > limit:
            raise ProbeFailure("nonregular_or_oversize_file")
        data = stream.read(limit + 1)
        after = os.fstat(stream.fileno())
        if len(data) != before.st_size or len(data) > limit or file_identity(before) != file_identity(after):
            raise ProbeFailure("unstable_file")
    return data


def write_exclusive(path, data, limit=MAX_ARTIFACT, mode=0o600):
    if type(data) is not bytes or len(data) > limit:
        raise ProbeFailure("write_limit")
    path = Path(path)
    parent = directory(path.parent)
    try:
        fd = os.open(path.name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC,
                     mode, dir_fd=parent)
    finally:
        os.close(parent)
    with os.fdopen(fd, "wb") as stream:
        if stream.write(data) != len(data):
            raise ProbeFailure("short_private_write")


def new_session(path, repo):
    path, repo = Path(path), Path(repo)
    if (not path.is_absolute() or path.anchor != "/" or str(path) != os.path.normpath(str(path))
            or not repo.is_absolute() or repo.anchor != "/" or str(repo) != os.path.normpath(str(repo))
            or path == repo or repo in path.parents or path in repo.parents
            or any(char.isspace() or ord(char) < 32 or ord(char) == 127 or char in "=,;:\\<>"
                   for char in str(path) + str(repo))):
        raise ProbeFailure("invalid_session_location")
    parent = directory(path.parent)
    try:
        os.mkdir(path.name, 0o700, dir_fd=parent)
    finally:
        os.close(parent)
    for name in ("work", "sdk", "home", "tmp", "cache", "gopath", "runtime-archives", "commands"):
        (path / name).mkdir(mode=0o700)
    return path


def extract_sdk(archive, destination):
    # Hash the bounded exact bytes BEFORE parsing. Extraction consumes that
    # verified snapshot, not a second pathname read that could have changed.
    data = regular_bytes(archive, 128 << 20)
    if digest(data) != SDK_SHA256:
        raise ProbeFailure("sdk_digest_mismatch")
    count, total, seen = 0, 0, set()
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as bundle:
        for member in bundle:
            count += 1
            name = member.name.rstrip("/")
            parts = name.split("/")
            if (count > 100000 or len(name.encode()) > 1024 or parts[0] != "go"
                    or any(part in {"", ".", ".."} for part in parts)
                    or name in seen or not (member.isfile() or member.isdir())
                    or member.size < 0 or member.size > MAX_ARTIFACT):
                raise ProbeFailure("unsupported_sdk_member")
            seen.add(name)
            total += member.size
            if total > 512 << 20:
                raise ProbeFailure("sdk_expansion_limit")
            out = destination.joinpath(*parts)
            if member.isdir():
                out.mkdir(mode=0o700, parents=True, exist_ok=True)
                continue
            out.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            source = bundle.extractfile(member)
            if source is None:
                raise ProbeFailure("missing_sdk_member")
            # Streaming keeps extraction allocation independent of member size.
            with source, out.open("xb") as target:
                remaining = member.size
                while remaining:
                    chunk = source.read(min(64 << 10, remaining))
                    if not chunk:
                        raise ProbeFailure("short_sdk_member")
                    if target.write(chunk) != len(chunk):
                        raise ProbeFailure("short_sdk_write")
                    remaining -= len(chunk)
            out.chmod(0o500 if member.mode & 0o111 else 0o400)
    return destination / "go"


@dataclass(frozen=True)
class ProcessAttempt:
    result: ExecutionResult
    failure: str | None = None


def bounded_process(argv, cwd, environment, timeout, stream_limit=MAX_STREAM):
    """Read pipes incrementally, enforcing each cap before extending buffers.

    A new owned process group lets this trusted profile stop Go's ordinary
    children on refusal/timeout. This is not hostile-descendant supervision or
    a hard bound on uninterruptible kernel I/O. Every attempted child is waited.
    """
    # Allocate the fallible selector before any child exists. Spawn refusal
    # closes it; every operation after a successful spawn is cleanup-guarded.
    selector = selectors.DefaultSelector()
    try:
        process = subprocess.Popen(argv, cwd=cwd, env=environment, stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                   close_fds=True, start_new_session=True)
    except BaseException:
        selector.close()
        raise
    try:
        buffers = {"stdout": bytearray(), "stderr": bytearray()}
        failure = None
        deadline = time.monotonic() + timeout
        for name, pipe in (("stdout", process.stdout), ("stderr", process.stderr)):
            selector.register(pipe, selectors.EVENT_READ, name)
        while selector.get_map():
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                failure = "process_timeout"
                break
            for key, _ in selector.select(min(remaining, 0.25)):
                data = os.read(key.fileobj.fileno(), 64 << 10)
                if not data:
                    selector.unregister(key.fileobj)
                    continue
                buf = buffers[key.data]
                room = stream_limit - len(buf)
                if len(data) > room:
                    buf.extend(data[:room])
                    failure = "process_stream_limit"
                    break
                buf.extend(data)
            if failure:
                break
        if failure is None:
            try:
                process.wait(timeout=max(0.001, deadline - time.monotonic()))
            except subprocess.TimeoutExpired:
                failure = "process_timeout"
    finally:
        # A failure during setup/reading/waiting must also stop and reap the
        # child. Nested finally blocks ensure one cleanup error cannot skip
        # remaining owned handles, including either pipe.
        try:
            if process.returncode is None:
                try:
                    try:
                        os.killpg(process.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                finally:
                    process.wait()
        finally:
            try:
                selector.close()
            finally:
                try:
                    process.stdout.close()
                finally:
                    process.stderr.close()
    return ProcessAttempt(ExecutionResult(process.returncode, bytes(buffers["stdout"]),
                                         bytes(buffers["stderr"])), failure)


def environment_for(sdk, session):
    return {
        "PATH": str(sdk / "bin"), "GOROOT": str(sdk),
        "GOOS": "linux", "GOARCH": "amd64", "GOAMD64": "v1", "CGO_ENABLED": "0",
        "GOEXPERIMENT": "", "GOFLAGS": "", "GOENV": "off", "GOWORK": "off",
        "GOTOOLCHAIN": "local", "GOPROXY": "off", "GOSUMDB": "off", "GOTELEMETRY": "off",
        "HOME": str(session / "home"), "TMPDIR": str(session / "tmp"),
        "GOPATH": str(session / "gopath"), "GOCACHE": str(session / "cache"),
        "LANG": "C", "LC_ALL": "C", "SOURCE_DATE_EPOCH": "0",
    }


class NativeRunner:
    """One explicit session binding, with stable work paths for all cases."""

    def __init__(self, session, sdk):
        self.session, self.sdk = session, sdk
        self.work = session / "work"
        self.environment = environment_for(sdk, session)
        self.tools = {name: regular_bytes(sdk / relative, MAX_ARTIFACT)
                      for name, relative in TOOL_PATHS.items()}
        self.records, self.owned = [], {}
        self.archives = ()
        self.configs = {}
        self.link_settings = ()

    def _reset(self, name):
        if name not in {"provider.go", "consumer.go", "provider.importcfg", "main.importcfg", "link.importcfg",
                        "provider.compiler.a", "provider.link.a", "main.compiler.a", "main.link.a", "app"}:
            raise ProbeFailure("unknown_workspace_leaf")
        path = self.work / name
        try:
            current = path.lstat()
        except FileNotFoundError:
            if name in self.owned:
                raise ProbeFailure("owned_workspace_leaf_missing") from None
            return path
        if (not stat.S_ISREG(current.st_mode)
                or self.owned.get(name) != (current.st_dev, current.st_ino)):
            raise ProbeFailure("workspace_leaf_replaced")
        path.unlink()
        del self.owned[name]
        return path

    def _write(self, name, data, mode=0o600):
        path = self._reset(name)
        write_exclusive(path, data, mode=mode)
        current = path.lstat()
        self.owned[name] = (current.st_dev, current.st_ino)
        return path

    def _invoke(self, operation, argv, timeout, output_names=()):
        command_id = f"{len(self.records):06d}"
        for name, relative in TOOL_PATHS.items():
            if str(self.sdk / relative) == argv[0] and regular_bytes(self.sdk / relative, MAX_ARTIFACT) != self.tools[name]:
                raise ProbeFailure("selected_tool_changed")
        attempt = bounded_process(tuple(argv), self.work, self.environment, timeout)
        result = attempt.result
        output_facts, admission_failure = {}, None
        # Generated outputs were exclusively reserved by this adapter. Tools
        # may replace their own leaf; remember its observed identity only after
        # the trusted invocation, and refuse any special file or oversized data.
        outputs = {}
        if result.exit_code == 0 and attempt.failure is None:
            for name in output_names:
                try:
                    data = regular_bytes(self.work / name, MAX_ARTIFACT)
                    current = (self.work / name).lstat()
                    self.owned[name] = (current.st_dev, current.st_ino)
                    output_facts[name] = fact(data)
                    outputs[name] = data
                except (OSError, ProbeFailure) as error:
                    admission_failure = error
                    break
        else:
            for name in output_names:
                try:
                    current = (self.work / name).lstat()
                except FileNotFoundError:
                    self.owned.pop(name, None)
                    continue
                if not stat.S_ISREG(current.st_mode):
                    raise ProbeFailure("failed_tool_special_output")
                self.owned[name] = (current.st_dev, current.st_ino)
        record = {"schema": "kiln-go-contract-command/1", "id": command_id,
                  "operation": operation, "argv": list(argv), "environment": self.environment,
                  "exit_code": result.exit_code,
                  "failure": attempt.failure or ("artifact_admission" if admission_failure else None),
                  "stdout_size": len(result.stdout), "stdout_sha256": digest(result.stdout),
                  "stderr_size": len(result.stderr), "stderr_sha256": digest(result.stderr),
                  "outputs": output_facts}
        self.records.append(record)
        base = self.session / "commands" / command_id
        write_exclusive(base.with_suffix(".stdout"), result.stdout, MAX_STREAM)
        write_exclusive(base.with_suffix(".stderr"), result.stderr, MAX_STREAM)
        write_exclusive(base.with_suffix(".json"), canonical(record), MAX_STREAM)
        if outputs:
            artifact_dir = self.session / "commands" / f"{command_id}-artifacts"
            artifact_dir.mkdir(mode=0o700)
            for name, data in outputs.items():
                write_exclusive(artifact_dir / name, data)
        if attempt.failure:
            raise ProbeFailure(attempt.failure)
        if admission_failure:
            raise ProbeFailure("artifact_admission") from admission_failure
        return result, outputs

    def prepare_runtime(self):
        argv = [str(self.sdk / "bin/go"), "list", "-deps", "-export", "-json", "runtime"]
        result, _ = self._invoke("runtime", argv, 600)
        if result.exit_code != 0:
            raise ProbeFailure("runtime_discovery_failed")
        decoder, text, offset, packages = json.JSONDecoder(), result.stdout.decode(), 0, {}
        total = 0
        while offset < len(text):
            if text[offset].isspace():
                offset += 1
                continue
            row, offset = decoder.raw_decode(text, offset)
            if type(row) is not dict or row.get("Standard") is not True or row.get("Error"):
                raise ProbeFailure("nonstandard_runtime_dependency")
            name = row.get("ImportPath")
            if (type(name) is not str or not name or len(name.encode()) > 1024
                    or any(part in {"", ".", ".."} for part in name.split("/"))
                    or any(not (char.isascii() and (char.isalnum() or char in "_./")) for char in name)
                    or name in packages or len(packages) >= 256):
                raise ProbeFailure("invalid_runtime_dependency")
            export = row.get("Export")
            if not export:
                if name != "unsafe":
                    raise ProbeFailure("runtime_archive_missing")
                packages[name] = None
                continue
            if type(export) is not str:
                raise ProbeFailure("invalid_runtime_archive")
            path = Path(export)
            if self.session / "cache" not in path.parents:
                raise ProbeFailure("runtime_archive_outside_private_cache")
            data = regular_bytes(path, min(MAX_ARTIFACT, (256 << 20) - total))
            if not data:
                raise ProbeFailure("runtime_archive_missing")
            total += len(data)
            packages[name] = data
        if "runtime" not in packages or not packages["runtime"]:
            raise ProbeFailure("runtime_archive_missing")
        self.archives = tuple(sorted((name, data) for name, data in packages.items() if data is not None))
        if sum(len(data) for _, data in self.archives) > 256 << 20:
            raise ProbeFailure("runtime_archive_total_limit")
        locations = {}
        for index, (name, data) in enumerate(self.archives):
            path = self.session / "runtime-archives" / f"{index:06d}.a"
            write_exclusive(path, data)
            locations[name] = path
        base = "".join(f"packagefile {name}={path}\n" for name, path in sorted(locations.items()))
        self.configs = {
            "provider": base.encode(),
            "main": (base + f"packagefile kilnfixture/provider={self.work / 'provider.compiler.a'}\n").encode(),
            "link": (base + f"packagefile kilnfixture/provider={self.work / 'provider.link.a'}\n").encode(),
        }
        for role, data in self.configs.items():
            if len(data) > MAX_STREAM:
                raise ProbeFailure("importcfg_limit")
            self._write(f"{role}.importcfg", data)
        self.link_settings = (tuple(self.link_argv()), tuple(sorted(self.environment.items())),
                              self.tools["link"], self.configs["link"])

    def compile_argv(self, role):
        return (str(self.sdk / TOOL_PATHS["compile"]), "-p", "kilnfixture/provider" if role == "provider" else "main",
                "-pack", "-lang=go1.26", "-goversion", "go1.26.1", "-buildid=", "-trimpath",
                f"{self.work}=>/kilnfixture", "-importcfg", str(self.work / f"{role}.importcfg"),
                "-o", str(self.work / f"{role}.compiler.a"), "-linkobj", str(self.work / f"{role}.link.a"),
                str(self.work / ("provider.go" if role == "provider" else "consumer.go")))

    def context(self, role, source):
        return CompileContext(self.tools["compile"], self.compile_argv(role),
                              "kilnfixture/provider" if role == "provider" else "main", TARGET,
                              self.environment, {"provider.go" if role == "provider" else "consumer.go": source},
                              self.configs[role], self.archives)

    def _compile(self, role, source, context):
        if context != self.context(role, source):
            raise ProbeFailure("compile_context_binding_mismatch")
        self._write("provider.go" if role == "provider" else "consumer.go", source)
        names = (f"{role}.compiler.a", f"{role}.link.a")
        for name in names:
            self._write(name, b"")
        result, outputs = self._invoke("provider" if role == "provider" else "consumer",
                                       self.compile_argv(role), 120, names)
        if result.exit_code != 0:
            raise ProbeFailure("compile_failed")
        return SplitArtifacts(outputs[names[0]], outputs[names[1]])

    def compile_provider(self, source, context):
        return self._compile("provider", source, context)

    def compile_consumer(self, source, provider_compiler, context):
        self._write("provider.compiler.a", provider_compiler)
        return self._compile("main", source, context)

    def link_argv(self):
        return (str(self.sdk / TOOL_PATHS["link"]), "-linkmode=internal", "-libgcc=none", "-buildid=",
                "-importcfg", str(self.work / "link.importcfg"), "-o", str(self.work / "app"),
                str(self.work / "main.link.a"))

    def link(self, consumer_linker, provider_linker, runtime_archives, link_settings):
        if runtime_archives != self.archives or link_settings != self.link_settings:
            raise ProbeFailure("link_context_binding_mismatch")
        self._write("main.link.a", consumer_linker)
        self._write("provider.link.a", provider_linker)
        self._write("app", b"")
        result, outputs = self._invoke("link", self.link_argv(), 120, ("app",))
        if result.exit_code != 0:
            raise LinkFailure(result)
        return outputs["app"]

    def execute(self, executable):
        self._write("app", executable, mode=0o500)
        result, _ = self._invoke("execute", (str(self.work / "app"),), 10)
        return result


def load_fixture():
    path = Path(__file__).absolute().parent.parent / "testdata/go-compiler-contract.json"
    fixture = json.loads(regular_bytes(path, 64 << 10))
    sources(fixture)  # Validate all finite edits before invoking a tool.
    return fixture


def retain_case_artifacts(session, report):
    """Fixed local evidence paths for independent whole-byte comparison.

    Command snapshots are already retained on first-obligation failure. These
    final aliases make successful cases straightforward to check without
    trusting arbitrary paths supplied by a report. They are copies, not a CAS.
    """
    root = session / "cases"
    root.mkdir(mode=0o700)
    baseline_consumer = report["cases"][0]["commands"]["consumer"]
    for expected_name, row in zip(CASE_NAMES, report["cases"], strict=True):
        if row["name"] != expected_name:
            raise ProbeFailure("case_evidence_identity")
        case_dir = root / expected_name
        case_dir.mkdir(mode=0o700)
        for role, prefix in (("provider", "provider"), ("consumer", "main")):
            command_id = row["commands"][role] or baseline_consumer
            if (type(command_id) is not str or len(command_id) != 6 or not command_id.isascii()
                    or not command_id.isdigit() or not 1 <= int(command_id) <= 24):
                raise ProbeFailure("case_evidence_command")
            for suffix in ("compiler.a", "link.a"):
                data = regular_bytes(session / "commands" / f"{command_id}-artifacts" / f"{prefix}.{suffix}", MAX_ARTIFACT)
                write_exclusive(case_dir / f"{role}.{suffix}", data)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk-archive", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    session = None
    try:
        require_host()
        fixture = load_fixture()
        repo = Path(__file__).absolute().parents[5]
        session = new_session(args.output, repo)
        sdk = extract_sdk(args.sdk_archive, session / "sdk")
        runner = NativeRunner(session, sdk)
        runner.prepare_runtime()
        variants = sources(fixture)
        contexts = {name: runner.context("provider", data) for name, data in variants.items()}
        consumer_context = runner.context("main", fixture["consumer"].encode())
        report = run_probe(fixture, runner, contexts, consumer_context, runner.archives, runner.link_settings)
        retain_case_artifacts(session, report)
        report.update({"commands": runner.records,
                       "tools": {name: fact(data) for name, data in runner.tools.items()},
                       "sdk_archive_sha256": SDK_SHA256,
                       "runtime": {"command": "000000", "archives": {name: fact(data) for name, data in runner.archives},
                                   "environment": runner.environment},
                       "qualification": "fixed local host compiler experiment; no sandbox, hermetic-read, cache or cutoff claim"})
        encoded = canonical(report)
        write_exclusive(session / "report.json", encoded, MAX_STREAM)
        sys.stdout.buffer.write(encoded + b"\n")
        return 0
    except (OSError, ValueError, UnicodeError, tarfile.TarError) as error:
        code = error.code if isinstance(error, ProbeFailure) else type(error).__name__
        case = error.case if isinstance(error, ProbeFailure) else None
        if session is not None:
            try:
                write_exclusive(session / "failure.json", canonical({"schema": "kiln-go-contract-failure/1",
                                "code": code, "case": case}), MAX_STREAM)
            except OSError:
                pass
        print(f"kiln Go contract probe: {code}" + (f" [{case}]" if case else ""), file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
