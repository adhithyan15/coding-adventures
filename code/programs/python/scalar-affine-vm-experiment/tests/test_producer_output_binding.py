"""Actual local capture once; immutable returned bytes feed independent controls.

Only this test controller owns paths, processes and environment. The reusable
entry receives one explicit callback, not those ambient services. Cached captures
below are labelled controlled LOCAL fixtures, never fresh producer/public proof.
"""

import base64
import copy
import hashlib
import json
import os
import random
import selectors
import shlex
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import time
import tracemalloc
import unittest
from dataclasses import dataclass
from pathlib import Path, PurePosixPath, PureWindowsPath
from typing import ClassVar
from unittest.mock import patch

import test_public_cli as cli_tests

from scalar_affine_vm_experiment import cli as app_cli
from scalar_affine_vm_experiment.lifecycle import compact_bytes
from scalar_affine_vm_experiment.producer_qualification import (
    CONTROLLER_PATH,
    INSTRUMENT_PATH,
    TEST_PATH,
    TESTS,
    run_local_producer_output_check,
)
from scalar_affine_vm_experiment.release_descriptor import CAPS

ROOT = Path(__file__).resolve().parents[5]
APP = Path(__file__).resolve().parents[1]
CONTEXT_SOURCE_PATHS = (
    "code/datasets/scalar-threshold-v1/generate.py",
    "code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py",
    "code/packages/python/neural-network/src/neural_network/__init__.py",
    "code/packages/python/multi-directed-graph/src/multi_directed_graph/__init__.py",
    "code/packages/python/multi-directed-graph/src/multi_directed_graph/multi_directed_graph.py",
    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/__init__.py",
    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/__main__.py",
    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/cli.py",
    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/lifecycle.py",
    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/producer_qualification.py",
    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_descriptor.py",
    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_read.py",
    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_read_http.py",
    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_state.py",
)
TEST_SOURCE_ROWS = (
    (TESTS[0], TEST_PATH),
    ("nn59-instrumented-cli", INSTRUMENT_PATH),
    ("nn59-local-output-controller", CONTROLLER_PATH),
)
INPUT_SOURCE_ROWS = (
    ("dataset.jsonl", "code/datasets/scalar-threshold-v1/rows.jsonl"),
    ("graph.json", "code/programs/python/scalar-affine-vm-experiment/graph.json"),
    ("run-config.json", "code/programs/python/scalar-affine-vm-experiment/run-config.json"),
)


class SourceBindingError(ValueError):
    """The selected worktree bytes did not match the current committed tree."""


class UnsupportedControllerBinding(SourceBindingError):
    """The host could not provide the narrow local source-binding operations."""


@dataclass(frozen=True)
class _BoundSource:
    role: str
    name: str
    path: str
    blob_id: str
    mode: str
    raw: bytes
    sha256: str


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


FROZEN_CAPTURE_PATH = Path(__file__).parent / "fixtures/local-output-capture-a70.json"
FROZEN_CAPTURE_SHA256 = "37597e367f4ec5d0ca6fd08992a61691e51b44dff8b01ac7e8230899336c7ea8"
FROZEN_CAPTURE_REVISION = "a70f4e6fbd218c012ea368e079b044dff337ad60"
FROZEN_PLAN_PATH = Path(__file__).parent / "fixtures/installed-plan-control-85c.json"
FROZEN_PLAN_SHA256 = "46ace093f7d589c303eb9d612609c3961dd1f89c3b395309ac491d3aaa593064"
FROZEN_PLAN_REVISION = "85c2fa8872967ec0de9981bc7b5e0b7377e9496d"


def frozen_output_capture():
    """Load recorded old-head bytes for pure validator controls only."""
    raw = FROZEN_CAPTURE_PATH.read_bytes()
    if sha(raw) != FROZEN_CAPTURE_SHA256:
        raise AssertionError("frozen output-control fixture identity changed")
    fixture = json.loads(raw)
    if (fixture["format"] != "NN59-frozen-local-output-control-v1"
            or fixture["capture_source_revision"] != FROZEN_CAPTURE_REVISION):
        raise AssertionError("frozen output-control source identity changed")
    plan = json.loads(base64.b64decode(fixture["plan_b64"], validate=True))
    if plan["source_revision"] != FROZEN_CAPTURE_REVISION:
        raise AssertionError("frozen output-control inner revision changed")
    actual = (
        base64.b64decode(fixture["observation_b64"], validate=True),
        {name: base64.b64decode(value, validate=True) for name, value in fixture["full_files_b64"].items()},
        base64.b64decode(fixture["checkpoint137_b64"], validate=True),
        {name: base64.b64decode(value, validate=True) for name, value in fixture["resumed_files_b64"].items()},
        base64.b64decode(fixture["fresh_inference_b64"], validate=True),
    )
    if json.loads(actual[0])["source_revision"] != FROZEN_CAPTURE_REVISION:
        raise AssertionError("frozen output-control observation revision changed")
    return plan, actual


def frozen_installed_plan():
    """Load prior Linux-profile plan bytes for pure preflight controls."""
    return frozen_installed_plan_from_bytes(FROZEN_PLAN_PATH.read_bytes())


def frozen_installed_plan_from_bytes(raw):
    """Validate a copied fixture's full and nested historical identities."""
    if sha(raw) != FROZEN_PLAN_SHA256:
        raise AssertionError("frozen installed-plan fixture identity changed")
    fixture = json.loads(raw)
    plan_raw = base64.b64decode(fixture["plan_b64"], validate=True)
    if (fixture["format"] != "NN59-frozen-installed-plan-control-v1"
            or fixture["capture_source_revision"] != FROZEN_PLAN_REVISION
            or sha(plan_raw) != fixture["plan_sha256"]):
        raise AssertionError("frozen installed-plan source identity changed")
    plan = json.loads(plan_raw)
    if plan["source_revision"] != FROZEN_PLAN_REVISION:
        raise AssertionError("frozen installed-plan inner revision changed")
    return plan


def read_ten(path):
    """Selected exact reads, capped before accepting each application byte map."""
    result = {}
    for name, limit in CAPS.items():
        with (path / name).open("rb") as handle:
            raw = handle.read(limit + 1)
        if not 0 < len(raw) <= limit:
            raise AssertionError("actual CLI member cap: " + name)
        result[name] = raw
    return result


_RUNTIME_PROBE = (
    "import json,sys,sysconfig; "
    "print(json.dumps({'name':sys.implementation.name,"
    "'version':'.'.join(map(str,sys.version_info[:3])),"
    "'abi':sys.implementation.cache_tag,'platform':sys.platform,"
    "'purelib':sysconfig.get_path('purelib')},sort_keys=True,separators=(',',':')))"
)


def _wait_probe_without_reaping(process, deadline, *, monotonic=time.monotonic):
    """Observe child exit while its PID still pins the probe process group."""
    if os.name != "posix" or not hasattr(os, "WNOWAIT"):
        try:
            return process.wait(timeout=max(0, deadline - monotonic()))
        except subprocess.TimeoutExpired:
            return None
    while True:
        try:
            result = os.waitid(os.P_PID, process.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT)
        except ChildProcessError as error:
            raise ValueError("selected executable probe child was reaped unexpectedly") from error
        if result is not None and result.si_pid:
            return result
        if monotonic() >= deadline:
            return None
        time.sleep(min(0.01, max(0, deadline - monotonic())))


def _probe_group_has_live_members(group_id):
    """Check Linux process-group members without mistaking a zombie for work."""
    proc = Path("/proc")
    if not proc.is_dir():
        return True
    try:
        entries = list(proc.iterdir())
    except OSError:
        return True
    for entry in entries:
        if not entry.name.isdecimal():
            continue
        try:
            record = (entry / "stat").read_text()
            tail = record[record.rfind(")") + 2:].split()
            if len(tail) >= 3 and tail[0] not in {"Z", "X"} and int(tail[2]) == group_id:
                return True
        except (OSError, ValueError):
            continue
    return False


def _wait_probe_group_empty(group_id, timeout):
    deadline = time.monotonic() + timeout
    while _probe_group_has_live_members(group_id):
        if time.monotonic() >= deadline:
            return False
        time.sleep(min(0.01, max(0, deadline - time.monotonic())))
    return True


def _clean_probe_process_group(process):
    """Stop same-group descendants while the unreaped leader pins its PGID."""
    if os.name != "posix":
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=0.25)
            except subprocess.TimeoutExpired:
                process.kill()
        try:
            process.wait(timeout=1)
        except subprocess.TimeoutExpired as error:
            raise ValueError("selected executable probe process did not stop") from error
        return

    exited = _wait_probe_without_reaping(process, time.monotonic() + 0.25)
    if exited is None or _probe_group_has_live_members(process.pid):
        try:
            os.killpg(process.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        exited = _wait_probe_without_reaping(process, time.monotonic() + 0.25)
        time.sleep(0.05)
        if exited is None or _probe_group_has_live_members(process.pid):
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            exited = _wait_probe_without_reaping(process, time.monotonic() + 1)
            if not _wait_probe_group_empty(process.pid, 1):
                try:
                    process.wait(timeout=1)
                except subprocess.TimeoutExpired as error:
                    raise ValueError("selected executable probe child did not exit after bounded kill") from error
                raise ValueError("selected executable probe process group did not stop")
    if exited is None:
        raise ValueError("selected executable probe process did not stop within cleanup bound")
    try:
        process.wait(timeout=1)
    except subprocess.TimeoutExpired as error:
        raise ValueError("selected executable probe child could not be reaped") from error


def _probe_selected_interpreter(executable, cwd):
    """Bind runtime fields to the exact file later used for installed commands."""
    if sys.platform != "linux":
        raise ValueError("installed runtime probing is supported only on Linux")
    selected = Path(executable)
    resolved = selected.resolve(strict=True)
    before = resolved.stat()
    if not stat.S_ISREG(before.st_mode) or not before.st_mode & 0o111:
        raise ValueError("selected executable is not a regular executable")
    before_bytes = resolved.read_bytes()
    identity = {
        "path": str(resolved),
        "mode": stat.S_IMODE(before.st_mode),
        "sha256": sha(before_bytes),
    }
    process = subprocess.Popen(
        [str(resolved), "-I", "-B", "-c", _RUNTIME_PROBE],
        cwd=str(Path(cwd).resolve(strict=True)),
        env={"PATH": "/usr/bin:/bin", "LC_ALL": "C.UTF-8"},
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
        shell=False,
        start_new_session=os.name == "posix",
    )
    selector = selectors.DefaultSelector()
    streams = {process.stdout: (4096, bytearray()), process.stderr: (1024, bytearray())}
    deadline = time.monotonic() + 5
    try:
        for stream in streams:
            selector.register(stream, selectors.EVENT_READ)
        while selector.get_map():
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise ValueError("selected executable runtime probe timed out")
            events = selector.select(remaining)
            if not events:
                raise ValueError("selected executable runtime probe timed out")
            for key, _ in events:
                limit, captured = streams[key.fileobj]
                chunk = os.read(key.fd, limit + 1 - len(captured))
                if not chunk:
                    selector.unregister(key.fileobj)
                    key.fileobj.close()
                    continue
                captured.extend(chunk)
                if len(captured) > limit:
                    raise ValueError("selected executable runtime probe exceeded bounds")
        exit_observation = _wait_probe_without_reaping(process, deadline)
        if exit_observation is None:
            raise ValueError("selected executable runtime probe timed out")
        if os.name == "posix" and hasattr(os, "WNOWAIT"):
            returncode = 0 if exit_observation.si_code == os.CLD_EXITED and exit_observation.si_status == 0 else 1
        else:
            returncode = exit_observation
    except (OSError, subprocess.TimeoutExpired) as error:
        raise ValueError("selected executable runtime probe failed") from error
    finally:
        selector.close()
        try:
            _clean_probe_process_group(process)
        finally:
            for stream in streams:
                if not stream.closed:
                    stream.close()
    stdout = bytes(streams[process.stdout][1])
    if returncode != 0:
        raise ValueError("selected executable runtime probe failed")
    try:
        def unique_object(pairs):
            result = {}
            for key, value in pairs:
                if key in result:
                    raise ValueError("duplicate probe field")
                result[key] = value
            return result
        observed = json.loads(stdout, object_pairs_hook=unique_object)
    except (UnicodeDecodeError, ValueError) as error:
        raise ValueError("selected executable runtime probe was malformed") from error
    if (not isinstance(observed, dict)
            or set(observed) != {"abi", "name", "platform", "purelib", "version"}
            or observed["name"] != "cpython"
            or not isinstance(observed["version"], str)
            or not isinstance(observed["abi"], str)
            or not isinstance(observed["platform"], str)
            or not isinstance(observed["purelib"], str)
            or not Path(observed["purelib"]).is_absolute()
            or not observed["version"]
            or not observed["abi"]
            or not observed["platform"]):
        raise ValueError("selected executable runtime probe schema was invalid")
    after = resolved.stat()
    after_bytes = resolved.read_bytes()
    if (str(selected.resolve(strict=True)) != identity["path"]
            or stat.S_IMODE(after.st_mode) != identity["mode"]
            or sha(after_bytes) != identity["sha256"]
            or len(after_bytes) != len(before_bytes)):
        raise ValueError("selected executable path or bytes changed during runtime probe")
    return {**identity, **observed}


def _assert_selected_executable_identity(runtime):
    executable = Path(runtime["path"]).resolve(strict=True)
    if str(executable) != runtime["path"]:
        raise ValueError("selected executable path changed during installed capture")
    metadata = executable.stat()
    raw = executable.read_bytes()
    if (not stat.S_ISREG(metadata.st_mode)
            or not metadata.st_mode & 0o111
            or stat.S_IMODE(metadata.st_mode) != runtime["mode"]
            or sha(raw) != runtime["sha256"]):
        raise ValueError("selected executable identity changed during installed capture")


def _source_roles():
    return (
        *[("context", "", path, 262144) for path in CONTEXT_SOURCE_PATHS],
        *[("test", test_id, path, 262144) for test_id, path in TEST_SOURCE_ROWS],
        *[("input", name, path, 4096) for name, path in INPUT_SOURCE_ROWS],
    )


def _root_identity(root):
    if not root.is_absolute():
        raise SourceBindingError("source binding root must be absolute")
    try:
        descriptor = app_cli._open_directory(root)
    except (OSError, ValueError) as error:
        raise SourceBindingError("source binding root is not a pinned directory") from error
    try:
        metadata = os.fstat(descriptor)
        if not stat.S_ISDIR(metadata.st_mode):
            raise SourceBindingError("source binding root is not a directory")
        return metadata.st_dev, metadata.st_ino
    finally:
        os.close(descriptor)


class _GitSourceObserver:
    """Fixed local Git queries; no shell, remote, or mutable generic command API."""

    def __init__(
            self,
            root,
            deadline,
            *,
            selector_factory=None,
            process_factory=None,
            git_locator=None,
            process_cleanup=None,
            monotonic=time.monotonic,
    ):
        self.root = root
        self.deadline = deadline
        if selector_factory is not None and not callable(selector_factory):
            raise TypeError("source binding selector factory must be callable")
        if process_factory is not None and not callable(process_factory):
            raise TypeError("source binding process factory must be callable")
        if git_locator is not None and not callable(git_locator):
            raise TypeError("source binding Git locator must be callable")
        if process_cleanup is not None and not callable(process_cleanup):
            raise TypeError("source binding process cleanup must be callable")
        if not callable(monotonic):
            raise TypeError("source binding monotonic clock must be callable")
        self._selector_factory = selectors.DefaultSelector if selector_factory is None else selector_factory
        self._process_factory = subprocess.Popen if process_factory is None else process_factory
        self._process_cleanup = _clean_probe_process_group if process_cleanup is None else process_cleanup
        self._monotonic = monotonic
        selected_git = (shutil.which if git_locator is None else git_locator)("git")
        if selected_git is None:
            raise UnsupportedControllerBinding("source binding Git is unavailable")
        self.git = str(Path(selected_git).absolute())
        try:
            binary = Path(self.git).stat()
        except OSError as error:
            raise UnsupportedControllerBinding("source binding Git executable is unavailable") from error
        if not stat.S_ISREG(binary.st_mode) or not binary.st_mode & 0o111:
            raise UnsupportedControllerBinding("source binding Git executable is not regular and executable")
        self.root_id = _root_identity(root)
        self.environment = {
            "PATH": str(Path(self.git).parent),
            "HOME": os.devnull,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_NO_LAZY_FETCH": "1",
            "GIT_ALLOW_PROTOCOL": "",
            "GIT_TERMINAL_PROMPT": "0",
            "GIT_NO_REPLACE_OBJECTS": "1",
            "GIT_GRAFT_FILE": os.devnull,
            "GIT_OPTIONAL_LOCKS": "0",
            "GIT_TEST_COMMIT_GRAPH": "0",
        }

    def _run(self, args, output_limit=65536):
        if type(output_limit) is not int or output_limit < 0:
            raise SourceBindingError("source binding Git output cap is invalid")
        start = self._monotonic()
        command_deadline = min(self.deadline, start + 1.5)
        if command_deadline <= start:
            raise SourceBindingError("source binding Git deadline exceeded")
        prefix = [
            self.git,
            "--no-pager",
            "--no-replace-objects",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.commitGraph=false",
            "-c",
            "core.alternateRefsCommand=",
            "-c",
            "credential.helper=",
            "-C",
            str(self.root),
            f"--work-tree={self.root}",
        ]
        process = None
        selector = None
        stream_limits = {}
        captured = {}
        primary = None
        returncode = None
        try:
            process = self._process_factory(
                [*prefix, *args],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                env=self.environment,
                shell=False,
                bufsize=0,
                start_new_session=(os.name == "posix"),
            )
            selector = self._selector_factory()
            stream_limits = {process.stdout: output_limit, process.stderr: 8192}
            captured = {stream: bytearray() for stream in stream_limits}
            for stream in stream_limits:
                selector.register(stream, selectors.EVENT_READ)
            while selector.get_map():
                remaining = command_deadline - self._monotonic()
                if remaining <= 0:
                    raise SourceBindingError("source binding Git command deadline exceeded")
                events = selector.select(remaining)
                if not events:
                    raise SourceBindingError("source binding Git command deadline exceeded")
                for key, _ in events:
                    stream = key.fileobj
                    limit = stream_limits[stream]
                    buffer = captured[stream]
                    chunk = os.read(key.fd, min(65536, limit - len(buffer) + 1))
                    if not chunk:
                        selector.unregister(stream)
                        stream.close()
                        continue
                    buffer.extend(chunk)
                    if len(buffer) > limit:
                        raise SourceBindingError("source binding Git output exceeded its cap")
            observed = _wait_probe_without_reaping(process, command_deadline, monotonic=self._monotonic)
            if observed is None:
                raise SourceBindingError("source binding Git command deadline exceeded")
            if os.name == "posix" and hasattr(os, "WNOWAIT"):
                returncode = 0 if observed.si_code == os.CLD_EXITED and observed.si_status == 0 else 1
            else:
                returncode = observed
        except BaseException as error:  # noqa: BLE001 - retain interruption until the owned process group is cleaned
            primary = error
        finally:
            if selector is not None:
                try:
                    selector.close()
                except BaseException as selector_error:  # noqa: BLE001 - preserve the first selector/query error and continue owned cleanup
                    if primary is None:
                        primary = selector_error
            if process is not None:
                try:
                    self._process_cleanup(process)
                except BaseException as cleanup_error:  # noqa: BLE001 - record cleanup interruption without masking the primary error
                    if primary is None:
                        primary = cleanup_error
                for stream in (process.stdout, process.stderr):
                    if stream is not None and not stream.closed:
                        try:
                            stream.close()
                        except BaseException as close_error:  # noqa: BLE001 - attempt both owned pipe closes without replacing the first error
                            if primary is None:
                                primary = close_error
        if primary is not None:
            if isinstance(primary, (OSError, subprocess.TimeoutExpired)):
                raise UnsupportedControllerBinding("source binding Git operation was unavailable or timed out") from primary
            raise primary
        if self._monotonic() > command_deadline:
            raise SourceBindingError("source binding Git command deadline exceeded")
        if self._monotonic() > self.deadline:
            raise SourceBindingError("source binding Git deadline exceeded")
        if returncode != 0:
            raise SourceBindingError("source binding Git observation failed")
        if _root_identity(self.root) != self.root_id:
            raise SourceBindingError("source binding repository directory changed")
        return bytes(captured[process.stdout])

    def current_commit_tree(self):
        try:
            head = self._run(["rev-parse", "--verify", "HEAD"], 256).strip().decode("ascii", "strict")
        except UnicodeDecodeError as error:
            raise SourceBindingError("source binding Git returned a malformed commit ID") from error
        if len(head) not in {40, 64} or any(character not in "0123456789abcdef" for character in head):
            raise SourceBindingError("source binding Git returned a noncanonical commit ID")
        try:
            tree = self._run(["rev-parse", "--verify", f"{head}^{{tree}}"], 256).strip().decode("ascii", "strict")
        except UnicodeDecodeError as error:
            raise SourceBindingError("source binding Git returned a malformed tree ID") from error
        if len(tree) != len(head) or any(character not in "0123456789abcdef" for character in tree):
            raise SourceBindingError("source binding Git returned a noncanonical tree ID")
        return head, tree

    def selected_tree_entries(self, tree, paths):
        output = self._run(["ls-tree", "-z", "--full-tree", tree, "--", *paths], output_limit=16384)
        entries = {}
        for row in output.split(b"\0"):
            if not row:
                continue
            try:
                metadata, raw_path = row.split(b"\t", 1)
                mode, kind, blob_id = metadata.decode("ascii").split(" ")
                path = raw_path.decode("ascii")
            except (ValueError, UnicodeDecodeError) as error:
                raise SourceBindingError("source binding Git returned a malformed tree row") from error
            if path in entries or kind != "blob" or mode not in {"100644", "100755"}:
                raise SourceBindingError("source binding tree has a duplicate or unsupported selected entry")
            if len(blob_id) != len(tree) or any(character not in "0123456789abcdef" for character in blob_id):
                raise SourceBindingError("source binding Git returned a noncanonical blob ID")
            entries[path] = (blob_id, mode)
        return entries


def _read_bound_file(root, relative_path, limit, *, read_at=None):
    path = root / relative_path
    selected_reader = app_cli._read_at if read_at is None else read_at
    if not callable(selected_reader):
        raise SourceBindingError("source binding selected reader is unavailable")
    try:
        parent = app_cli._open_directory(path.parent)
    except (OSError, ValueError) as error:
        raise SourceBindingError("source binding selected parent is not pinned") from error
    try:
        before = os.stat(path.name, dir_fd=parent, follow_symlinks=False)
        if not stat.S_ISREG(before.st_mode) or before.st_size < 0 or before.st_size > limit:
            raise SourceBindingError("source binding selected file type or size is invalid")
        raw = selected_reader(parent, path.name, limit)
        after = os.stat(path.name, dir_fd=parent, follow_symlinks=False)
    except (OSError, ValueError) as error:
        if isinstance(error, SourceBindingError):
            raise
        raise SourceBindingError("source binding selected file read failed") from error
    finally:
        os.close(parent)
    before_identity = (before.st_dev, before.st_ino, before.st_mode, before.st_size)
    after_identity = (after.st_dev, after.st_ino, after.st_mode, after.st_size)
    if not stat.S_ISREG(after.st_mode) or before_identity != after_identity or len(raw) != before.st_size:
        raise SourceBindingError("source binding selected file identity changed during read")
    mode = "100755" if before.st_mode & 0o111 else "100644"
    return raw, mode


def _git_blob_id(raw, object_id_length):
    algorithm = "sha1" if object_id_length == 40 else "sha256"
    digest = hashlib.new(algorithm)
    digest.update(b"blob " + str(len(raw)).encode("ascii") + b"\0")
    digest.update(raw)
    return digest.hexdigest()


def _bind_current_sources(root, revision, git_observer=None):
    if not cli_tests.HAS_POSIX_PINNED_FILESYSTEM:
        raise UnsupportedControllerBinding("source binding requires pinned no-follow directory reads")
    if type(revision) is not str or len(revision) not in {40, 64} or any(c not in "0123456789abcdef" for c in revision):
        raise SourceBindingError("source binding requires one full lowercase commit ID")
    root_identity = _root_identity(root)
    deadline = time.monotonic() + 8.0
    observer = git_observer if git_observer is not None else _GitSourceObserver(root, deadline)
    initial = observer.current_commit_tree()
    if (
        type(initial) is not tuple
        or len(initial) != 2
        or type(initial[0]) is not str
        or type(initial[1]) is not str
        or len(initial[0]) not in {40, 64}
        or len(initial[1]) != len(initial[0])
        or any(character not in "0123456789abcdef" for part in initial for character in part)
    ):
        raise SourceBindingError("source binding Git observer returned an invalid commit/tree pair")
    if initial[0] != revision:
        raise SourceBindingError("source binding revision does not match current HEAD")
    roles = _source_roles()
    paths = tuple(row[2] for row in roles)
    if len(paths) != 20 or len(set(paths)) != 20:
        raise SourceBindingError("source binding fixed selection is invalid")
    tree_entries = observer.selected_tree_entries(initial[1], paths)
    if type(tree_entries) is not dict or any(
        type(path) is not str
        or type(entry) is not tuple
        or len(entry) != 2
        or type(entry[0]) is not str
        or type(entry[1]) is not str
        for path, entry in tree_entries.items()
    ):
        raise SourceBindingError("source binding Git observer returned invalid selected rows")
    if set(tree_entries) != set(paths) or len(tree_entries) != len(paths):
        raise SourceBindingError("source binding selected tree rows differ from the fixed role/path set")
    total = 0
    bound = []
    for role, name, path, limit in roles:
        raw, actual_mode = _read_bound_file(root, path, limit)
        total += len(raw)
        if total > 1048576:
            raise SourceBindingError("source binding selected bytes exceed the aggregate cap")
        blob_id, committed_mode = tree_entries[path]
        if actual_mode != committed_mode or _git_blob_id(raw, len(blob_id)) != blob_id:
            raise SourceBindingError("source binding selected bytes or mode differ from current tree")
        bound.append(_BoundSource(role, name, path, blob_id, actual_mode, raw, sha(raw)))
    if _root_identity(root) != root_identity or observer.current_commit_tree() != initial:
        raise SourceBindingError("source binding commit, tree, or repository changed during reads")
    return initial[0], initial[1], tuple(bound), observer, root_identity


def actual_controller(
        profile=None,
        artifact_reference=None,
        *,
        source_revision=None,
        context_provider_factory=None,
        context_identity_observer=None,
        source_root=None,
        case_factory=None,
        git_observer=None,
):
    if profile is not None:
        return installed_controller(profile, artifact_reference)
    selected_root = ROOT if source_root is None else Path(source_root)
    revision = source_revision if source_revision is not None else os.environ.get("NN59_LOCAL_SOURCE_REVISION")
    if revision is None:
        raise AssertionError("controller must supply exact local source revision")
    bound_head, bound_tree, bound, observer, bound_root_id = _bind_current_sources(
        selected_root,
        revision,
        git_observer,
    )
    bound_by_path = {record.path: record for record in bound}
    context_source_rows = [
        {"path": path, "sha256": bound_by_path[path].sha256}
        for path in sorted(CONTEXT_SOURCE_PATHS)
    ]
    source_rows = [
        {"path": record.path, "sha256": record.sha256}
        for record in bound
        if record.role in {"context", "test"}
    ]
    source_rows.sort(key=lambda row: row["path"])
    origins = [
        {
            "test_id": test_id,
            "path": path,
            "sha256": bound_by_path[path].sha256,
        }
        for test_id, path in TEST_SOURCE_ROWS
    ]
    input_rows = [
        {"name": record.name, "bytes": len(record.raw), "sha256": record.sha256}
        for record in bound
        if record.role == "input"
    ]
    input_rows.sort(key=lambda row: row["name"])
    package_rows = cli_tests._package_inventory()

    def real_context(run_id):
        document = {
            "format": "NN59-context-v1",
            "run_id": run_id,
            "source_revision": revision,
            "source_files": context_source_rows,
            "runtime": f"Python {sys.version_info.major}.{sys.version_info.minor}.{sys.version_info.micro}",
            "packages": package_rows,
            "platform": f"{sys.platform}-{cli_tests.platform.machine()}",
        }
        raw = compact_bytes(document).decode("utf-8")
        if len(raw.encode("utf-8")) > 4096:
            raise SourceBindingError("source binding context exceeded its byte cap")
        return raw

    full_context = json.loads(real_context("full-run"))
    make_case = case_factory or (lambda: cli_tests.PublicLifecycleCliTests(TESTS[0].split(".")[-1]))
    case = make_case()
    try:
        case.setUp()
    except BaseException:
        case.doCleanups()
        raise
    cleanup = case.doCleanups
    case.doCleanups = lambda: None
    case.setUp = lambda: None
    case.tearDown = lambda: None

    if context_identity_observer is not None:
        case.context_identity_observer = context_identity_observer
    provider = real_context if context_provider_factory is None else context_provider_factory(real_context)
    case.bind_context_provider(provider, revision)

    sources = source_rows
    commands = [
        ["train", "--run-root", str(case.run_root), "--context-json", real_context("full-run")],
        ["train", "--run-root", str(case.run_root), "--context-json", real_context("checkpoint-137"), "--checkpoint-at", "137"],
        ["train", "--run-root", str(case.run_root), "--context-json", real_context("prefix-137"), "--checkpoint-at", "137"],
        ["resume", "--run-root", str(case.run_root), "--source-run-id", "checkpoint-137", "--context-json", real_context("resumed-run")],
        [
            "infer",
            "--bundle-root",
            str(case.run_root / "full-run"),
            "--input-file",
            str(case.run_root / "full-run/inference-input.json"),
            "--output-root",
            str(case.root / "exact-asset-infer"),
            "--expected-inventory-sha256",
            "<inventory-sha256>",
        ],
    ]
    names = ("full", "checkpoint", "prefix", "resume", "infer")
    plan = {
        "format": "NN59-local-output-plan-v1",
        "mode": "LOCAL_DEVELOPMENT",
        "source_revision": revision,
        "source_files": sources,
        "tool": {
            "name": "python",
            "version": ".".join(map(str, sys.version_info[:3])),
            "abi": sys.implementation.cache_tag,
            "platform": sys.platform,
            "sha256": sha(Path(sys.executable).read_bytes()),
        },
        "context": full_context,
        "inputs": input_rows,
        "test_origins": origins,
        "commands": [{"command_id": name, "argv": argv, "cwd_id": "nn59-root"} for name, argv in zip(names, commands, strict=True)],
    }
    invocations = []
    invoke = case._invoke

    def observe(argv, **options):
        process, steps = invoke(argv, **options)
        invocations.append(
            {
                "argv": argv,
                "returncode": process.returncode,
                "stdout": process.stdout,
                "stderr": process.stderr,
                "steps": steps,
                "compilations": case.last_compilations,
                "forwards": case.last_forwards,
            }
        )
        return process, steps

    case._invoke = observe
    captured = []

    def capture(raw):
        if raw != compact_bytes(plan):
            raise AssertionError("controller command plan changed")
        try:
            result = unittest.TestResult()
            case.run(result)
            if result.testsRun != 1 or result.errors or result.failures:
                raise AssertionError((result.testsRun, result.errors, result.failures))
            full = case.run_root / "full-run"
            process, _ = case._invoke([*commands[-1][:-1], sha((full / "inventory.json").read_bytes())], instrumented=True)
            case._require_success(process, "exact captured-asset inference")
            selected = [invocations[i] for i in (0, 1, 2, 3, 7)]
            records = [
                {
                    "command_id": name,
                    "argv": row["argv"],
                    "cwd_id": "nn59-root",
                    **{key: row[key] for key in ("returncode", "stdout", "stderr", "steps", "compilations", "forwards")},
                }
                for name, row in zip(names, selected, strict=True)
            ]
            observation = {
                "format": "NN59-local-output-observation-v1",
                **{k: plan[k] for k in ("source_revision", "source_files", "tool", "test_origins")},
                "tests": [{"id": case.id(), "outcome": "pass"}],
                "commands": records,
            }
            output = (
                compact_bytes(observation),
                read_ten(full),
                (case.run_root / "checkpoint-137/resume-checkpoint.json").read_bytes(),
                read_ten(case.run_root / "resumed-run"),
                (case.root / "exact-asset-infer/inference-output.json").read_bytes(),
            )
            captured.append(output)
            return output
        finally:
            cleanup()

    capture.close = cleanup
    try:
        if _root_identity(selected_root) != bound_root_id or observer.current_commit_tree() != (bound_head, bound_tree):
            raise SourceBindingError("source binding commit, tree, or repository changed before plan exposure")
    except BaseException:
        cleanup()
        raise
    return plan, capture, captured


def installed_controller(profile, artifact_reference):
    """Observe final physical records and reuse all three existing oracle bodies.

    Artifact references name external byte qualification, not core ZIP checks.
    The independently selected profile/bindings exist before callback execution.
    """
    revision = os.environ["NN59_LOCAL_SOURCE_REVISION"]
    runtime = _probe_selected_interpreter(profile.executable, profile.cwd)
    runtime_label = "Python " + runtime["version"]
    if runtime_label != profile.runtime:
        raise ValueError("selected executable runtime does not match profile expectation")
    if (runtime["version"], runtime["abi"], runtime["platform"]) != (
            "3.13.17", "cpython-313", "linux"):
        raise ValueError("selected executable runtime does not match installed profile pin")
    profile = cli_tests.InstalledCliProfile(
        Path(runtime["path"]), profile.cwd, profile.inputs,
        profile.source_revision, runtime_label, profile.captures,
    )
    case = cli_tests.PublicLifecycleCliTests(TESTS[0].split(".")[-1])
    case.execution_profile = profile
    case.setUp()
    cleanup = case.doCleanups
    case.doCleanups = lambda: None
    case.setUp = lambda: None
    original_teardown = case.tearDown
    case.tearDown = lambda: None
    context = json.loads(cli_tests._context("full-run", profile))
    assert context["source_revision"] == revision
    paths = (TEST_PATH, INSTRUMENT_PATH, CONTROLLER_PATH)
    sources = sorted(context["source_files"] + [{"path": p, "sha256": sha((ROOT / p).read_bytes())} for p in paths], key=lambda r: r["path"])
    origin_specs = [(test, TEST_PATH) for test in TESTS] + [("nn59-instrumented-cli", INSTRUMENT_PATH), ("nn59-local-output-controller", CONTROLLER_PATH)]
    origins = [{"test_id": test, "path": path, "sha256": sha((ROOT / path).read_bytes())} for test, path in origin_specs]
    installed = {"format": "NN59-installed-zip-profile-v1", "executable": str(profile.executable), "cwd": str(profile.cwd),
                     "site_root": runtime["purelib"],
                     "instrumenter": str(cli_tests.TEST_ROOT / "instrumented_cli.py"), "log_root": str(case.root),
                     "input_files": [{"name": n, "path": str(p)} for n, p in sorted(zip(("dataset.jsonl", "run-config.json", "graph.json"), profile.inputs, strict=True))],
                     "artifact_manifest_sha256": artifact_reference["artifact_manifest_sha256"], "qualification_sha256": artifact_reference["qualification_sha256"]}
    input_flags = [token for flag, path in zip(("--dataset-file", "--config-file", "--graph-file"), profile.inputs, strict=True) for token in (flag, str(path))]
    purposes = ("train-full-run", "train-checkpoint-137", "train-prefix-137", "resume-resumed-run", "infer-exact-asset-infer")
    argv_rows = []
    for index, run_id in enumerate(("full-run", "checkpoint-137", "prefix-137", "resumed-run")):
        prefix = [str(profile.executable), "-B", "-I"]
        prefix += ["-m", "scalar_affine_vm_experiment"] if index == 1 else [installed["instrumenter"]]
        args = ["resume" if index == 3 else "train", "--run-root", str(case.run_root)]
        if index == 3:
            args += ["--source-run-id", "checkpoint-137"]
        args += ["--context-json", cli_tests._context(run_id, profile)]
        if index in (1, 2):
            args += ["--checkpoint-at", "137"]
        argv_rows.append(prefix + args + input_flags)
    argv_rows.append([str(profile.executable), "-B", "-I", installed["instrumenter"], "infer", "--bundle-root", str(case.run_root / "full-run"),
                      "--input-file", str(case.run_root / "full-run/inference-input.json"), "--output-root", str(case.root / "exact-asset-infer"),
                      "--expected-inventory-sha256", "<inventory-sha256>"])
    def environment(purpose):
        return {"PATH": "/usr/bin:/bin", "LC_ALL": "C.UTF-8", "NN59_TEST_STEP_LOG": str(case.root / ("steps-" + purpose + ".json")),
                    "NN59_TEST_FORWARD_LOG": str(case.root / ("forwards-" + purpose + ".json")),
                    "NN59_TEST_COMPILE_LOG": str(case.root / ("compiles-" + purpose + ".json")),
                    "NN59_TEST_ORIGIN_LOG": str(case.root / ("origins-" + purpose + ".json"))}
    names = ("full", "checkpoint", "prefix", "resume", "infer")
    commands = [{"command_id": name, "test_id": TESTS[0], "purpose": purpose, "argv": argv, "cwd": str(profile.cwd), "env": environment(purpose)}
                for name, purpose, argv in zip(names, purposes, argv_rows, strict=True)]
    plan = {"format": "NN59-local-installed-output-plan-v1", "mode": "LOCAL_DEVELOPMENT", "source_revision": revision, "source_files": sources,
                "tool": {"name": "python", "version": runtime["version"], "abi": runtime["abi"], "platform": runtime["platform"], "sha256": runtime["sha256"]},
                "context": context, "inputs": [{"name": r["name"], "bytes": len(Path(r["path"]).read_bytes()), "sha256": sha(Path(r["path"]).read_bytes())} for r in installed["input_files"]],
                "test_origins": origins, "commands": commands, "installed": installed}
    captured = []
    def capture(raw):
        assert raw == compact_bytes(plan), "independently selected installed plan changed"
        outcomes = []
        try:
            for test_id in TESTS:
                selected = case if test_id == TESTS[0] else cli_tests.PublicLifecycleCliTests(test_id.split(".")[-1])
                selected.execution_profile = profile
                original_invoke = selected._invoke
                def identity_checked_invoke(*args, _invoke=original_invoke, **kwargs):
                    _assert_selected_executable_identity(runtime)
                    result = _invoke(*args, **kwargs)
                    _assert_selected_executable_identity(runtime)
                    return result
                selected._invoke = identity_checked_invoke
                result = unittest.TestResult()
                selected.run(result)
                outcome = "pass" if result.testsRun == 1 and not any((result.failures, result.errors, result.skipped, result.expectedFailures, result.unexpectedSuccesses)) else "fail"
                outcomes.append({"id": test_id, "outcome": outcome})
                assert outcome == "pass", (test_id, result.failures, result.errors)
            full = case.run_root / "full-run"
            result, _ = case._invoke(["infer", "--bundle-root", str(full), "--input-file", str(full / "inference-input.json"),
                                     "--output-root", str(case.root / "exact-asset-infer"), "--expected-inventory-sha256", sha((full / "inventory.json").read_bytes())], instrumented=True)
            case._require_success(result, "installed exact captured-asset inference")
            _assert_selected_executable_identity(runtime)
            original_teardown()
            records = []
            for command in commands:
                matches = [r for r in case.physical_invocations if (r["test_id"], r["purpose"]) == (command["test_id"], command["purpose"])]
                assert len(matches) == 1, "stable installed purpose must occur once"
                row = matches[0]
                records.append({"command_id": command["command_id"], "test_id": row["test_id"], "purpose": row["purpose"], "argv": row["argv"], "cwd": row["cwd"], "env": row["env"],
                                    "returncode": row["returncode"], "stdout": row["stdout"], "stderr": row["stderr"], "steps": row["steps"], "compilations": row["compilations"],
                                    "forwards": row["forwards"], "module_origins": row["module_origins"]})
            observation = dict(format="NN59-local-installed-output-observation-v1", **{k: plan[k] for k in ("source_revision", "source_files", "tool", "test_origins")},
                               tests=outcomes, commands=records, installed=installed,
                               events={"format": "NN59-local-test-events-v1", "collected_tests": list(TESTS), "tests": outcomes})
            output = (compact_bytes(observation), read_ten(full), (case.run_root / "checkpoint-137/resume-checkpoint.json").read_bytes(),
                      read_ten(case.run_root / "resumed-run"), (case.root / "exact-asset-infer/inference-output.json").read_bytes())
            captured.append(output)
            return output
        finally:
            cleanup()
    capture.close = cleanup
    return plan, capture, captured


@unittest.skipUnless("NN59_INSTALLED_PROFILE" in os.environ, "installed artifact profile unselected: UNQUALIFIED")
class InstalledProducerOutputTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # The caller supplies a concrete qualified installed runtime profile.
        config = json.loads(Path(os.environ["NN59_INSTALLED_PROFILE"]).read_text())
        profile = cli_tests.InstalledCliProfile(Path(config["executable"]), Path(config["cwd"]), tuple(Path(p) for p in config["inputs"]),
                                                os.environ["NN59_LOCAL_SOURCE_REVISION"], "Python 3.13.17", Path(config["captures"]))
        cls.plan, callback, cls.captures = actual_controller(profile, config)
        # Retain pre-code complete canonical measurement, without claiming admission.
        cls.actual = callback(compact_bytes(cls.plan))
        cls.measure = {"plan_bytes": len(compact_bytes(cls.plan)), "observation_bytes": len(cls.actual[0]),
                           "command_identity_bytes": [len(compact_bytes(r)) for r in cls.plan["commands"]]}
        assert cls.measure["plan_bytes"] <= 65536 and cls.measure["observation_bytes"] <= 1048576
        assert max(cls.measure["command_identity_bytes"]) <= 8192
        print("NN59_INSTALLED_OUTPUT_MEASURES " + json.dumps(cls.measure))
        destination = Path(config["captures"])
        (destination / "installed-plan.json").write_bytes(compact_bytes(cls.plan))
        (destination / "installed-observation.json").write_bytes(cls.actual[0])
        for label, payloads in (("accepted-full", cls.actual[1]), ("accepted-resumed", cls.actual[3])):
            (destination / label).mkdir()
            for name, raw in payloads.items():
                (destination / label / name).write_bytes(raw)
        (destination / "checkpoint137.json").write_bytes(cls.actual[2])
        (destination / "fresh-inference.json").write_bytes(cls.actual[4])

    def test_actual_installed_entry_accepts_physical_capture_and_keeps_local(self):
        calls = []
        result = json.loads(run_local_producer_output_check(compact_bytes(self.plan), capture=lambda raw: (calls.append(raw), self.actual)[1]))
        self.assertEqual(calls, [compact_bytes(self.plan)])
        self.assertEqual(result["format"], "NN59-local-installed-output-admission-v1")
        self.assertFalse(result["publishable"])
        self.assertFalse(result["producer_qualified"])
        self.assertFalse(result["descriptor_admitted"])
        self.assertIsNone(result["evidence_commit"])
        self.assertEqual(result["artifact_manifest_sha256"], self.plan["installed"]["artifact_manifest_sha256"])


    def _changed(self, edit):
        observation = json.loads(self.actual[0])
        edit(observation)
        return (compact_bytes(observation), *self.actual[1:])

    def _refuse(self, edit, marker):
        with self.assertRaisesRegex(ValueError, marker):
            run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _: self._changed(edit))

    def _bad_plan(self, edit, marker):
        plan = copy.deepcopy(self.plan)
        edit(plan)
        called = []
        with self.assertRaisesRegex(ValueError, marker):
            run_local_producer_output_check(compact_bytes(plan), capture=lambda _: called.append(1))
        self.assertEqual(called, [])

    def test_old_v1_still_refuses_unstripped_physical_argv(self):
        plan = copy.deepcopy(self.plan)
        plan["format"] = "NN59-local-output-plan-v1"
        plan.pop("installed")
        plan["test_origins"] = [plan["test_origins"][i] for i in (0, 3, 4)]
        plan["commands"] = [{"command_id": r["command_id"], "argv": r["argv"], "cwd_id": "nn59-root"} for r in plan["commands"]]
        with self.assertRaisesRegex(ValueError, "fixed full command profile"):
            run_local_producer_output_check(compact_bytes(plan), capture=lambda _: self.fail("must not capture"))

    def test_each_primary_selector_and_isolation_token_is_bound_before_capture(self):
        for index in range(4):
            for flag in ("--dataset-file", "--config-file", "--graph-file", "-B", "-I"):
                def edit(plan, index=index, flag=flag):
                    plan["commands"][index]["argv"].remove(flag)
                with self.subTest(command=index, flag=flag):
                    self._bad_plan(edit, "installed physical argv/cwd")
        for index in range(5):
            with self.subTest(observed=index):
                self._refuse(lambda obs, index=index: obs["commands"][index]["argv"].remove("-I"), "captured command/argv/cwd")
        self._bad_plan(lambda p: p["commands"][0]["argv"].append("--repo-root"), "installed physical argv/cwd")
        self._bad_plan(lambda p: p["commands"][0]["argv"].append("x" * 4097), "output JSON string cap")

    def test_stable_purpose_cwd_environment_and_profile_refusals(self):
        for field, value, marker in (("purpose", "infer-inference-results", "installed stable purpose"),
                                     ("test_id", TESTS[1], "installed stable purpose"), ("cwd", "/wrong", "installed physical argv/cwd")):
            with self.subTest(field=field):
                self._bad_plan(lambda p, field=field, value=value: p["commands"][0].update({field: value}), marker)
                self._refuse(lambda o, field=field, value=value: o["commands"][0].update({field: value}), "installed observed " + field)
        self._bad_plan(lambda p: p["commands"][0]["env"].update(NN59_TEST_MUTATE_FIRST_TARGET="1"), "record type/count")
        self._bad_plan(lambda p: p["commands"][0]["env"].update(PATH="/other"), "installed environment")
        self._refuse(lambda o: o["commands"][0]["env"].update(PYTHONPATH="/checkout"), "record type/count")
        for field, value in (("artifact_manifest_sha256", "a" * 64), ("qualification_sha256", "b" * 64), ("site_root", "/foreign")):
            with self.subTest(binding=field):
                self._refuse(lambda o, field=field, value=value: o["installed"].update({field: value}), "installed binding/reference mismatch")
        self._bad_plan(lambda p: p["installed"].update(executable="../python"), "installed absolute path")
        self._bad_plan(lambda p: p["installed"].update(qualification_sha256="0" * 64), "installed external reference")
        self._bad_plan(lambda p: p["tool"].update(abi="other"), "installed runtime profile")
        self._bad_plan(lambda p: p["installed"]["input_files"].reverse(), "installed input binding name/order")

    def test_consumed_outcome_events_and_origin_bytes_are_crosschecked(self):
        self._refuse(lambda o: o["events"].update(collected_tests=[]), "installed collected tests")
        self._refuse(lambda o: o["events"].update(tests=[]), "installed event count")
        self._refuse(lambda o: o["events"]["tests"][1].update(outcome="fail"), "installed event outcome contradiction")
        self._refuse(lambda o: o["tests"].pop(), "output test observation count")
        for index in (0, 2, 3, 4):
            for field, value in (("file", "/checkout/cli.py"), ("sha256", "0" * 64), ("module", "foreign")):
                with self.subTest(command=index, field=field):
                    self._refuse(lambda o, index=index, field=field, value=value: o["commands"][index]["module_origins"][0].update({field: value}), "installed origin/source identity")
            self._refuse(lambda o, index=index: o["commands"][index].update(module_origins=None), "installed origin count")
        self._refuse(lambda o: o["commands"][1].update(module_origins=[{}]), "installed origin count")
        self._refuse(lambda o: o["commands"][1].update(steps=[{}]), "plain checkpoint diagnostics")

    def test_observed_nested_environment_and_input_field_order_are_closed(self):
        self._refuse(lambda o: o["commands"][0].update(env=dict(reversed(list(o["commands"][0]["env"].items())))), "unknown/missing/unordered fields")
        self._refuse(lambda o: o["installed"]["input_files"].__setitem__(0, dict(reversed(list(o["installed"]["input_files"][0].items())))), "unknown/missing/unordered fields")

    def test_six_numeric_tampers_still_reach_shared_transition_observer(self):
        for field, parameter in (("prediction", None), ("loss", None), ("before_parameters", "weight"), ("before_parameters", "bias"),
                                 ("after_parameters", "weight"), ("after_parameters", "bias")):
            def edit(obs, field=field, parameter=parameter):
                step = obs["commands"][0]["steps"][0]
                if parameter is None:
                    step[field] += 0.125
                else:
                    step[field][parameter] += 0.125
            with self.subTest(field=field, parameter=parameter):
                self._refuse(edit, "full")
        self._refuse(lambda o: o["commands"][4]["forwards"][0]["inputs"].update(x=-3.0), "frozen observed input")
        self._refuse(lambda o: o["commands"].reverse(), "installed observed command_id")
        self._refuse(lambda o: o["commands"][0].update(returncode=True), "captured command failed")

    def test_command_identity_cap_exact_and_one_over_excludes_trace_arrays(self):
        def boundary(plan, extra):
            largest = max(len(compact_bytes(row)) for row in plan["commands"])
            new_length = len(plan["installed"]["cwd"]) + 8192 - largest + extra
            self.assertLessEqual(new_length, 4096)
            path = "/" + "n" * (new_length - 1)
            plan["installed"]["cwd"] = path
            for row in plan["commands"]:
                row["cwd"] = path
            self.assertEqual(max(len(compact_bytes(row)) for row in plan["commands"]), 8192 + extra)
        exact = copy.deepcopy(self.plan)
        boundary(exact, 0)
        called = []
        def observed(_):
            called.append(1)
            raise RuntimeError("exact identity admitted to capture")
        with self.assertRaisesRegex(RuntimeError, "exact identity admitted to capture"):
            run_local_producer_output_check(compact_bytes(exact), capture=observed)
        self.assertEqual(called, [1])
        self._bad_plan(lambda plan: boundary(plan, 1), "installed command identity cap")

    def test_seeded_physical_profile_property_and_bounded_parser_fuzz(self):
        rng = random.Random(590068)
        for case in range(64):
            index = rng.randrange(5)
            token = rng.randrange(len(self.plan["commands"][index]["argv"]))
            with self.subTest(case=case):
                self._bad_plan(lambda p, index=index, token=token, case=case: p["commands"][index]["argv"].__setitem__(token, "tampered-" + str(case)), "installed physical argv/cwd")
        raw = compact_bytes(self.plan)
        for case in range(64):
            damaged = b"\xff" + raw[rng.randrange(len(raw)):]
            with self.subTest(fuzz=case), self.assertRaises(ValueError):
                run_local_producer_output_check(damaged, capture=lambda _: self.fail("malformed plan must not capture"))
        with self.assertRaisesRegex(ValueError, "byte/type cap"):
            run_local_producer_output_check(b" " * 65537, capture=lambda _: None)
        with self.assertRaisesRegex(ValueError, "byte/type cap"):
            run_local_producer_output_check(raw, capture=lambda _: (b" " * 1048577, *self.actual[1:]))


@unittest.skipUnless("NN59_INSTALLED_PROFILE" in os.environ, "installed artifact profile unselected: UNQUALIFIED")
class InstalledControllerSkipTests(unittest.TestCase):
    def test_real_skipped_target_oracle_is_not_reported_pass(self):
        config = json.loads(Path(os.environ["NN59_INSTALLED_PROFILE"]).read_text())
        profile = cli_tests.InstalledCliProfile(Path(config["executable"]), Path(config["cwd"]), tuple(Path(p) for p in config["inputs"]),
                                               os.environ["NN59_LOCAL_SOURCE_REVISION"], "Python 3.13.17", Path(config["captures"] + "-skip-control"))
        plan, callback, _ = actual_controller(profile, config)
        def skipped(case):
            case.skipTest("actual skip negative control")
        with patch.object(cli_tests.PublicLifecycleCliTests, TESTS[1].split(".")[-1], skipped), self.assertRaisesRegex(AssertionError, "wrong_vm_target"):
            callback(compact_bytes(plan))


class InstalledPlanPreflightTests(unittest.TestCase):
    """Cheap pure boundary fixtures, always selected without private artifacts.

    Paths/version/reference hashes below are controlled expected identity data.
    No process runs and no admitted installed result is produced from them.
    """

    @classmethod
    def setUpClass(cls):
        cls.plan = frozen_installed_plan()

    def test_host_profile_bindings_use_host_absolute_paths(self):
        with tempfile.TemporaryDirectory(prefix="nn59-plan-binding-") as temporary:
            root = Path(temporary).resolve()
            profile = cli_tests.InstalledCliProfile(
                Path(sys.executable).absolute(), root / "cwd",
                (root / "dataset.jsonl", root / "run-config.json", root / "graph.json"),
                "a" * 40, "Python 3.13.17", root / "captures")
            self.assertTrue(all(path.is_absolute() for path in (profile.executable, profile.cwd, *profile.inputs, profile.captures)))

    def test_copied_fixture_revision_mutation_rejects(self):
        fixture = json.loads(FROZEN_PLAN_PATH.read_bytes())
        plan = json.loads(base64.b64decode(fixture["plan_b64"], validate=True))
        plan["source_revision"] = "0" * 40
        fixture["plan_b64"] = base64.b64encode(compact_bytes(plan)).decode()
        with self.assertRaisesRegex(AssertionError, "fixture identity changed"):
            frozen_installed_plan_from_bytes(json.dumps(fixture, separators=(",", ":")).encode())

    def test_serialized_linux_bindings_are_absolute_posix_paths(self):
        installed = self.plan["installed"]
        for field in ("executable", "cwd", "site_root", "instrumenter", "log_root"):
            with self.subTest(field=field):
                self.assertTrue(PurePosixPath(installed[field]).is_absolute())
        for item in installed["input_files"]:
            with self.subTest(path=item["path"]):
                self.assertTrue(PurePosixPath(item["path"]).is_absolute())

    def test_root_relative_posix_fixture_is_not_absolute_on_windows(self):
        old_fixture = PureWindowsPath("/fixture/neutral")
        self.assertFalse(old_fixture.is_absolute())
        with self.assertRaisesRegex(ValueError, "absolute explicit bindings"):
            cli_tests.InstalledCliProfile(
                PureWindowsPath("/fixture/python"), old_fixture,
                (PureWindowsPath("/fixture/data"), PureWindowsPath("/fixture/config"), PureWindowsPath("/fixture/graph")),
                "a" * 40, "Python 3.13.17", PureWindowsPath("/fixture/captures"))

    def test_serialized_windows_drive_and_relative_paths_reject(self):
        for value in ("relative/path", "C:/fixture/python", "C:\\fixture\\python", "\\fixture\\python"):
            with self.subTest(path=value):
                self._bad_plan(lambda p, value=value: p["installed"].update(executable=value), "installed absolute path")


    def _bad_plan(self, edit, marker):
        plan = copy.deepcopy(self.plan)
        edit(plan)
        called = []
        with self.assertRaisesRegex(ValueError, marker):
            run_local_producer_output_check(compact_bytes(plan), capture=lambda _: called.append(1))
        self.assertEqual(called, [])

    def test_structural_fixture_reaches_one_capture_without_execution(self):
        calls = []
        def stop(raw):
            calls.append(raw)
            raise RuntimeError("structurally admitted fixture; no execution")
        with self.assertRaisesRegex(RuntimeError, "structurally admitted fixture"):
            run_local_producer_output_check(compact_bytes(self.plan), capture=stop)
        self.assertEqual(calls, [compact_bytes(self.plan)])

    def test_source_default_checks_physical_and_environment_denials(self):
        for index in range(5):
            with self.subTest(index=index):
                self._bad_plan(lambda p, index=index: p["commands"][index]["argv"].remove("-I"), "installed physical argv/cwd")
        self._bad_plan(lambda p: p["installed"].update(executable=""), "installed absolute path")
        self._bad_plan(lambda p: p["commands"][0]["env"].update(PYTHONPATH="/checkout"), "record type/count")
        self._bad_plan(lambda p: p["installed"].update(artifact_manifest_sha256="0" * 64), "installed external reference")

    def test_source_default_seeded_plan_property_and_parser_fuzz(self):
        rng = random.Random(590069)
        for case in range(32):
            index = rng.randrange(5)
            token = rng.randrange(len(self.plan["commands"][index]["argv"]))
            with self.subTest(case=case):
                self._bad_plan(lambda p, index=index, token=token: p["commands"][index]["argv"].__setitem__(token, "mutated"), "installed physical argv/cwd")
        raw = compact_bytes(self.plan)
        for case in range(32):
            with self.subTest(fuzz=case), self.assertRaises(ValueError):
                run_local_producer_output_check(b"\xff" + raw[rng.randrange(len(raw)):], capture=lambda _: self.fail("invalid bytes must not capture"))

    def test_unsupported_controller_host_refuses_before_subprocess_creation(self):
        with patch("test_producer_output_binding.sys.platform", "darwin"), patch("test_producer_output_binding.subprocess.Popen") as spawn:
            refusal = None
            try:
                _probe_selected_interpreter(sys.executable, ROOT)
            except ValueError as error:
                refusal = str(error)
            self.assertFalse(spawn.called, "unsupported host created a runtime probe process")
            self.assertEqual(refusal, "installed runtime probing is supported only on Linux")



@unittest.skipUnless(
    sys.platform == "linux",
    "installed profile runtime probe requires Linux process-group controls",
)
class InstalledRuntimeProbeRegressionTests(unittest.TestCase):
    def test_clean_probe_does_not_signal_an_unowned_or_empty_process_group(self):
        with tempfile.TemporaryDirectory(prefix="nn59-probe-clean-group-") as directory:
            executable = Path(directory) / "quiet-python"
            runtime = {"abi": "cpython-313", "name": "cpython", "platform": "linux",
                       "purelib": "/tmp/site-packages", "version": "3.13.17"}
            executable.write_text(
                "#!/bin/sh\nprintf '%s\\n' " + shlex.quote(json.dumps(runtime)) + "\n"
            )
            executable.chmod(0o755)
            with patch("test_producer_output_binding.os.killpg") as kill_group:
                _probe_selected_interpreter(executable, ROOT)
            kill_group.assert_not_called()

    @unittest.skipUnless(sys.platform == "linux", "installed profile pin is Linux")
    def test_timed_out_probe_terminates_same_group_descendant(self):
        with tempfile.TemporaryDirectory(prefix="nn59-probe-timeout-") as directory:
            marker = Path(directory) / "child-state"
            child = (
                "import pathlib,signal,sys,time; "
                f"p=pathlib.Path({str(marker)!r}); "
                "p.write_text('started:'+str(__import__('os').getpid())); "
                "signal.signal(signal.SIGTERM,lambda *_:(p.write_text('terminated'),sys.exit(0))); "
                "time.sleep(60)"
            )
            executable = Path(directory) / "python-wrapper"
            executable.write_text(
                "#!/bin/sh\n"
                + shlex.quote(sys.executable) + " -c " + shlex.quote(child) + " &\nwait\n"
            )
            executable.chmod(0o755)
            try:
                with self.assertRaisesRegex(ValueError, "timed out"):
                    _probe_selected_interpreter(executable, ROOT)
                state = marker.read_text() if marker.exists() else "missing"
                self.assertEqual(state, "terminated", "timed-out probe left a same-group child running")
            finally:
                if marker.exists() and marker.read_text().startswith("started:"):
                    try:
                        os.kill(int(marker.read_text().split(":", 1)[1]), 15)
                    except ProcessLookupError:
                        pass

    def test_probe_rejects_malformed_json_output(self):
        with tempfile.TemporaryDirectory(prefix="nn59-probe-malformed-") as directory:
            executable = Path(directory) / "malformed-python"
            executable.write_text("#!/bin/sh\nprintf '%s\\n' 'not-json'\n")
            executable.chmod(0o755)
            with self.assertRaisesRegex(ValueError, "malformed"):
                _probe_selected_interpreter(executable, ROOT)

    def test_captured_runtime_binding_detects_resolved_path_change(self):
        with tempfile.TemporaryDirectory(prefix="nn59-probe-path-") as directory:
            selected = Path(directory) / "selected-python"
            replacement = Path(directory) / "replacement-python"
            source = "#!/bin/sh\nprintf '%s\\n' '{\"abi\":\"cpython-313\",\"name\":\"cpython\",\"platform\":\"linux\",\"purelib\":\"/tmp/site-packages\",\"version\":\"3.13.17\"}'\n"
            selected.write_text(source)
            replacement.write_text(source)
            selected.chmod(0o755)
            replacement.chmod(0o755)
            runtime = _probe_selected_interpreter(selected, ROOT)
            selected.unlink()
            selected.symlink_to(replacement)
            with self.assertRaisesRegex(ValueError, "path changed"):
                _assert_selected_executable_identity(runtime)

    def test_probe_rejects_output_overflow_with_a_fixed_limit(self):
        with tempfile.TemporaryDirectory(prefix="nn59-probe-overflow-") as directory:
            executable = Path(directory) / "noisy-python"
            executable.write_text("#!/bin/sh\nprintf '%05000d' 1\n")
            executable.chmod(0o755)
            with self.assertRaisesRegex(ValueError, "exceeded bounds"):
                _probe_selected_interpreter(executable, ROOT)

    def test_captured_runtime_binding_detects_selected_file_change(self):
        with tempfile.TemporaryDirectory(prefix="nn59-probe-identity-") as directory:
            executable = Path(directory) / "reported-python"
            executable.write_text(
                "#!/bin/sh\nprintf '%s\\n' '{\"abi\":\"cpython-313\",\"name\":\"cpython\","
                "\"platform\":\"linux\",\"purelib\":\"/tmp/site-packages\",\"version\":\"3.13.17\"}'\n"
            )
            executable.chmod(0o755)
            runtime = _probe_selected_interpreter(executable, ROOT)
            _assert_selected_executable_identity(runtime)
            executable.write_text(executable.read_text() + "# changed after probe\n")
            with self.assertRaisesRegex(ValueError, "identity changed"):
                _assert_selected_executable_identity(runtime)

    def test_controller_obeys_the_selected_runtime_profile_pin(self):
        executable = Path(sys.executable).resolve(strict=True)
        direct = subprocess.run(
            [str(executable), "-I", "-B", "-c",
             "import json,sys; print(json.dumps({'name':sys.implementation.name,'version':'.'.join(map(str,sys.version_info[:3])),'abi':sys.implementation.cache_tag,'platform':sys.platform},sort_keys=True))"],
            cwd=ROOT, env={"PATH": "/usr/bin:/bin", "LC_ALL": "C.UTF-8"},
            stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=5,
            check=True, shell=False,
        )
        observed = json.loads(direct.stdout)
        self.assertEqual(observed["name"], "cpython")
        expected_profile = ("3.13.17", "cpython-313", "linux")
        observed_profile = (
            observed["version"], observed["abi"], observed["platform"])
        profile = cli_tests.InstalledCliProfile(
            executable, ROOT,
            (ROOT / "code/datasets/scalar-threshold-v1/rows.jsonl",
             APP / "run-config.json", APP / "graph.json"),
            os.environ["NN59_LOCAL_SOURCE_REVISION"], "Python 3.13.17",
            Path("/tmp/nn59-runtime-probe-negative/captures"),
        )
        if observed_profile == expected_profile:
            # The real selected executable is the pinned runtime. Check the
            # controller's probe against an independent direct invocation;
            # the full installed profile exercises the acceptance path.
            runtime = _probe_selected_interpreter(executable, ROOT)
            self.assertEqual(runtime["version"], observed["version"])
            self.assertEqual(runtime["abi"], observed["abi"])
            self.assertEqual(runtime["platform"], observed["platform"])
            self.assertEqual(runtime["name"], observed["name"])
            _assert_selected_executable_identity(runtime)
        else:
            # A genuinely different selected runtime must be refused even
            # when the profile's reported label claims the pinned version.
            self.assertNotEqual(observed_profile, expected_profile)
            result = None
            try:
                with self.assertRaisesRegex(ValueError, "selected executable runtime"):
                    result = installed_controller(
                        profile,
                        {"artifact_manifest_sha256": "a" * 64,
                         "qualification_sha256": "b" * 64},
                    )
            finally:
                if result is not None:
                    result[1].close()


class CapturedProducerOutputTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.live_capture = cli_tests.HAS_POSIX_PINNED_FILESYSTEM
        if cls.live_capture:
            cls.plan, callback, cls.captures = actual_controller()
            cls.admission = json.loads(run_local_producer_output_check(compact_bytes(cls.plan), capture=callback))
            cls.actual = cls.captures[0]
            cls.addClassCleanup(callback.close)
            evidence = os.environ.get("NN59_LOCAL_OUTPUT_EVIDENCE")
            if evidence:
                destination = Path(evidence)
                destination.mkdir(parents=True, exist_ok=False)
                (destination / "plan.json").write_bytes(compact_bytes(cls.plan))
                (destination / "observations.json").write_bytes(cls.actual[0])
                (destination / "checkpoint137.json").write_bytes(cls.actual[2])
                (destination / "fresh-inference.json").write_bytes(cls.actual[4])
                for kind, payloads in (("full", cls.actual[1]), ("resumed", cls.actual[3])):
                    (destination / kind).mkdir()
                    for name, raw in payloads.items():
                        (destination / kind / name).write_bytes(raw)
                for record in json.loads(cls.actual[0])["commands"]:
                    for stream in ("stdout", "stderr"):
                        (destination / (record["command_id"] + "-" + stream + ".bin")).write_bytes(record[stream].encode())
        else:
            # Frozen prior-head bytes feed only deterministic validator
            # mutations; they are not fresh capture or current-source evidence.
            cls.plan, cls.actual = frozen_output_capture()
            cls.captures = [cls.actual]
            cls.admission = json.loads(run_local_producer_output_check(compact_bytes(cls.plan), capture=lambda _raw: cls.actual))
        print(
            "NN59_LOCAL_OUTPUT_MEASURES "
            + json.dumps(
                {
                    "source_records": len(cls.plan["source_files"]),
                    "context_records": len(cls.plan["context"]["source_files"]),
                    "context_bytes": len(compact_bytes(cls.plan["context"])),
                    "plan_bytes": len(compact_bytes(cls.plan)),
                    "observation_bytes": len(cls.actual[0]),
                    "ten_bytes": sum(map(len, cls.actual[1].values())),
                }
            )
        )

    def changed(self, edit=None, files=None, prefix=None, resumed=None, inference=None):
        obs = json.loads(self.actual[0])
        if edit:
            edit(obs)
        return (
            compact_bytes(obs),
            self.actual[1] if files is None else files,
            self.actual[2] if prefix is None else prefix,
            self.actual[3] if resumed is None else resumed,
            self.actual[4] if inference is None else inference,
        )

    def refuse(self, result, marker):
        with self.assertRaisesRegex(ValueError, marker):
            run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _: result)

    def test_actual_entry_keeps_local_flags_and_only_one_capture(self):
        if not self.live_capture:
            self.skipTest("fresh source output capture requires the POSIX pinned-directory adapter")
        self.assertEqual(len(self.captures), 1)
        self.assertEqual(self.admission["status"], "LOCAL_DEVELOPMENT")
        for name in ("producer_qualified", "descriptor_admitted", "publishable"):
            self.assertIs(self.admission[name], False)
        self.assertIsNone(self.admission["evidence_commit"])
        self.assertEqual(len(self.admission["payloads"]), 10)

    def test_every_observed_arithmetic_field_matches_independent_fraction_oracle(self):
        actual = json.loads(self.actual[0])["commands"][0]["steps"]
        expected = cli_tests._fraction_steps(400)
        for row, rational in zip(actual, expected, strict=True):
            for field in ("prediction", "loss"):
                self.assertAlmostEqual(row[field], float(rational[field]), delta=1e-12)
            for field in ("before_parameters", "after_parameters"):
                for parameter in ("weight", "bias"):
                    self.assertAlmostEqual(row[field][parameter], float(rational[field][parameter]), delta=1e-12)

    def test_six_single_field_tampers_reach_named_numeric_observer(self):
        fields = [
            ("prediction",),
            ("loss",),
            ("before_parameters", "weight"),
            ("before_parameters", "bias"),
            ("after_parameters", "weight"),
            ("after_parameters", "bias"),
        ]
        for path in fields:

            def edit(obs, path=path):
                row = obs["commands"][0]["steps"][17]
                target = row if len(path) == 1 else row[path[0]]
                target[path[-1]] += 0.125

            with self.subTest(field=path):
                self.refuse(self.changed(edit), "full " + r"\.".join(path))

    def test_target_update_call_resume_and_inference_semantic_controls(self):
        def wrong_target(obs):
            obs["commands"][0]["steps"][0]["target"] = 0.0

        def wrong_update(obs):
            obs["commands"][0]["steps"][0]["after_parameters"]["weight"] += 0.125

        def missing(obs):
            obs["commands"][0]["steps"].pop()

        def reordered(obs):
            rows = obs["commands"][0]["steps"]
            rows[0], rows[1] = rows[1], rows[0]

        def wrong_resume(obs):
            obs["commands"][3]["steps"][0]["before_parameters"]["weight"] += 0.125

        for edit, marker in [
            (wrong_target, "full input/target"),
            (wrong_update, "full after_parameters.weight"),
            (missing, "full call count"),
            (reordered, "full cursor"),
            (wrong_resume, "resume before_parameters.weight"),
        ]:
            with self.subTest(control=marker):
                self.refuse(self.changed(edit), marker)
        inference = json.loads(self.actual[4])
        inference["results"][0]["score"] += 0.125
        self.refuse(self.changed(inference=compact_bytes(inference)), "fresh frozen inference")

    def test_capture_substitution_and_each_byte_position_reject(self):
        self.refuse(self.changed(files=self.actual[3]), "receipt identity/status")
        files = dict(self.actual[1])
        receipt = json.loads(files["run_receipt.json"])
        receipt["context"]["platform"] += "-unrelated"
        receipt["context_sha256"] = sha(compact_bytes(receipt["context"]))
        files["run_receipt.json"] = compact_bytes(receipt)
        self.refuse(self.changed(files=files), "captured context")
        for name in CAPS:
            files = dict(self.actual[1])
            files[name] += b" "
            with self.subTest(member=name), self.assertRaises(ValueError):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _, files=files: self.changed(files=files))

    def test_bad_plans_refuse_before_capture_and_bounded_caps(self):
        for key, value in [("mode", "PUBLIC"), ("source_revision", "0" * 40), ("source_files", []), ("test_origins", [])]:
            plan = copy.deepcopy(self.plan)
            plan[key] = value
            calls = []
            with self.subTest(field=key), self.assertRaises(ValueError):
                run_local_producer_output_check(compact_bytes(plan), capture=lambda _, calls=calls: calls.append(1))
            self.assertEqual(calls, [])
        for i, value in [(0, b" " * 1048577), (1, {str(i): b"x" for i in range(10000)}), (2, b"x" * 32769), (4, b"x" * 4097)]:
            result = list(self.actual)
            result[i] = value
            with self.subTest(slot=i), self.assertRaises(ValueError):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _, result=result: tuple(result))

    def test_fixed_argv_profile_and_nested_identity_order_reject(self):
        plan = copy.deepcopy(self.plan)
        plan["commands"][0]["argv"] = ["true"]
        changed = self.changed(lambda obs: obs["commands"][0].update(argv=["true"]))
        with self.subTest(control="redirected expected command"), self.assertRaises(ValueError):
            run_local_producer_output_check(compact_bytes(plan), capture=lambda _: changed)
        for field in ("tool", "source_files", "test_origins"):

            def edit(obs, field=field):
                if field == "tool":
                    obs[field] = dict(reversed(list(obs[field].items())))
                else:
                    obs[field][0] = dict(reversed(list(obs[field][0].items())))

            with self.subTest(control=field), self.assertRaises(ValueError):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _, edit=edit: self.changed(edit))

    def test_internally_rehashed_online_and_frozen_metric_drift_rejects(self):
        for field in ("training_curve", "test_metrics"):
            files, resumed = dict(self.actual[1]), dict(self.actual[3])
            for bundle in (files, resumed):
                receipt = json.loads(bundle["run_receipt.json"])
                if field == "training_curve":
                    receipt[field][0]["pre_update_metrics"]["mean_squared_error"] += 0.125
                else:
                    receipt[field]["accuracy"] = 0.5
                bundle["run_receipt.json"] = compact_bytes(receipt)
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "observed online metrics|frozen metrics"):
                run_local_producer_output_check(
                    compact_bytes(self.plan), capture=lambda _, files=files, resumed=resumed: self.changed(files=files, resumed=resumed)
                )

    def test_frozen_observation_records_and_test_event_are_closed(self):
        def projection_extra(obs):
            obs["commands"][4]["compilations"][0]["unreviewed"] = False

        def forward_identity(obs):
            obs["commands"][4]["forwards"][0]["model_id"] = "forged-model"

        def test_event_order(obs):
            obs["tests"][0] = dict(reversed(list(obs["tests"][0].items())))

        for edit in (projection_extra, forward_identity, test_event_order):
            with self.subTest(control=edit.__name__), self.assertRaises(ValueError):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _, edit=edit: self.changed(edit))

    def test_receipt_dataset_and_generator_identities_are_bound(self):
        for field in ("dataset_id", "generator_id"):
            files = dict(self.actual[1])
            receipt = json.loads(files["run_receipt.json"])
            receipt[field] = "unrelated-id"
            files["run_receipt.json"] = compact_bytes(receipt)
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "dataset/generator identity"):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _, files=files: self.changed(files=files))

    def test_new_json_profile_boundaries_do_not_widen_old_parser(self):
        from scalar_affine_vm_experiment.lifecycle import parse_json_bytes
        from scalar_affine_vm_experiment.producer_qualification import _output_parse

        for value in ({"x": "s" * 4096}, {"k" * 128: "x"}, [[[[[[[[]]]]]]]]):
            raw = compact_bytes(value)
            self.assertEqual(_output_parse(raw, 1048576), value)
        for raw in (
            compact_bytes({"x": "s" * 4097}),
            compact_bytes({"k" * 129: "x"}),
            b"[" * 9 + b"]" * 9,
            b'{"x":1,"x":2}',
            b'{"x":NaN}',
            b'{"x":1e400}',
            b'{"x":' + b"1" * 25 + b"}",
            b'"\xff"',
            b'"\\ud800"',
            b' {"x":1}',
            b"{",
            b"[]]",
        ):
            with self.subTest(raw=raw[:20]), self.assertRaises(ValueError):
                _output_parse(raw, 1048576)
        with self.assertRaises(ValueError):
            parse_json_bytes(compact_bytes({"x": "s" * 129}))
        with self.assertRaises(ValueError):
            _output_parse(b"[]", 1)

    def test_context_exact_4096_and_4097_caps_are_real_closed_schema_cases(self):
        from scalar_affine_vm_experiment.lifecycle import validate_context

        context = copy.deepcopy(self.plan["context"])
        required = [
            r
            for r in context["source_files"]
            if not any(
                r["path"].endswith("/" + name)
                for name in ("producer_qualification.py", "release_descriptor.py", "release_read.py", "release_read_http.py", "release_state.py")
            )
        ]
        self.assertEqual(len(required), 9)
        context.update(
            packages=[{"name": f"p{i}" + "x" * 46, "version": "1" * 32} for i in range(8)],
            runtime="r" * 32,
            platform="p" * 64,
            run_id="r" * 32,
            source_files=sorted(required + [{"path": "z" + str(i) + "x" * 126, "sha256": "a" * 64} for i in range(7)], key=lambda r: r["path"]),
        )
        excess = len(compact_bytes(context)) - 4096
        for record in context["packages"]:
            trim = min(excess, len(record["version"]))
            record["version"] = record["version"][trim:]
            excess -= trim
        self.assertEqual(excess, 0)
        self.assertEqual(len(compact_bytes(context)), 4096)
        self.assertEqual(validate_context(compact_bytes(context)), context)
        context["packages"][0]["version"] += "1"
        self.assertEqual(len(compact_bytes(context)), 4097)
        with self.assertRaisesRegex(ValueError, "context exceeds"):
            validate_context(compact_bytes(context))
        # This is a controlled context-boundary fixture, not an actual source
        # inventory or a new full-plan positive (which also needs test origins).

    def test_seeded_file_order_property_and_parser_fuzz(self):
        from scalar_affine_vm_experiment.producer_qualification import _output_parse

        rng = random.Random(590067)
        names = list(CAPS)
        for _ in range(32):
            rng.shuffle(names)
            files = {name: self.actual[1][name] for name in names}
            out = json.loads(run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _, files=files: self.changed(files=files)))
            self.assertEqual(out["payloads"], self.admission["payloads"])
        for _ in range(64):
            text = "a" * rng.randrange(1, 32)
            raw = ('{"x":"' + text + '","x":0}').encode()
            with self.assertRaises(ValueError):
                _output_parse(raw, 1048576)

    def test_record_source_tool_status_and_frozen_boundary_controls(self):
        controls = [
            (lambda o: o.update(tests=[]), "output test observation count"),
            (lambda o: o["tool"].update(sha256="0" * 64), "captured tool differs"),
            (lambda o: o["commands"][0].update(returncode=True), "captured command failed"),
            (lambda o: o["commands"][0].update(cwd_id="unrelated"), "captured command/argv/cwd"),
            (lambda o: o["commands"][4]["forwards"][0]["outputs"].update(y=0.125), "frozen observed score"),
        ]
        for edit, marker in controls:
            with self.subTest(marker=marker):
                self.refuse(self.changed(edit), marker)
        calls = []
        with self.assertRaisesRegex(RuntimeError, "backend unavailable"):

            def broken(raw):
                calls.append(raw)
                raise RuntimeError("backend unavailable")

            run_local_producer_output_check(compact_bytes(self.plan), capture=broken)
        self.assertEqual(len(calls), 1)

    def test_preallocated_oversized_map_refuses_without_inventory_copy(self):
        payloads = {str(i): b"x" for i in range(100000)}
        result = list(self.actual)
        result[1] = payloads
        tracemalloc.start()
        try:
            with self.assertRaises(ValueError):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _, result=result: tuple(result))
            _, peak = tracemalloc.get_traced_memory()
        finally:
            tracemalloc.stop()
        self.assertLess(peak, 1048576)

    def test_controller_origin_omission_redirect_and_digest_change_reject_at_origin(self):
        plan = copy.deepcopy(self.plan)
        plan["source_files"] = [r for r in plan["source_files"] if r["path"] != CONTROLLER_PATH]
        calls = []
        with self.assertRaisesRegex(ValueError, "missing output test sources"):
            run_local_producer_output_check(compact_bytes(plan), capture=lambda raw: calls.append(raw))
        self.assertEqual(calls, [])
        for key, value in (("path", "unrelated/controller.py"), ("sha256", "0" * 64)):

            def edit(obs, key=key, value=value):
                obs["test_origins"][2][key] = value

            self.refuse(self.changed(edit), "redirected test origins")

    def test_frozen_projection_edge_endpoints_match_the_fixed_graph(self):
        def edit(obs):
            obs["commands"][4]["compilations"][0]["edges"][0]["from_node"] = "one"

        self.refuse(self.changed(edit), "frozen compiled projection")

    def test_infer_scalar_containers_raise_declared_contract_error(self):
        from scalar_affine_vm_experiment.lifecycle import ContractError

        for field in ("compilations", "forwards"):
            for value in (None, True, 0):

                def edit(obs, field=field, value=value):
                    obs["commands"][4][field] = value

                with self.subTest(field=field, value=value), self.assertRaisesRegex(ContractError, "frozen diagnostic cardinality"):
                    run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _, edit=edit: self.changed(edit))

    def test_boolean_unit_edges_reject_at_numeric_projection(self):
        from scalar_affine_vm_experiment.lifecycle import ContractError

        for field in ("compilations", "forwards"):

            def edit(obs, field=field):
                obs["commands"][4][field][0]["edges"][2]["weight"] = True

            marker = "frozen compiled projection" if field == "compilations" else "frozen forward observation"
            with self.subTest(field=field), self.assertRaisesRegex(ContractError, marker):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _, edit=edit: self.changed(edit))

    def test_integer_and_float_unit_edges_are_numeric_compatibility_positives(self):
        for field in ("compilations", "forwards"):

            def edit(obs, field=field):
                obs["commands"][4][field][0]["edges"][2]["weight"] = 1

            out = json.loads(run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _, edit=edit: self.changed(edit)))
            self.assertEqual(out["status"], "LOCAL_DEVELOPMENT")
            self.assertFalse(out["producer_qualified"])


class SourceCapturePlatformSelectionTests(unittest.TestCase):
    def test_macos_with_posix_adapter_selects_live_source_capture(self):
        actual = (b"{}", {}, b"x", {}, b"x")

        def callback(_raw):
            return actual

        callback.close = lambda: None
        plan = {"source_files": [{}], "context": {"source_files": []}}
        with (
            patch.object(sys, "platform", "darwin"),
            patch.object(cli_tests, "HAS_POSIX_PINNED_FILESYSTEM", True),
            patch.dict(os.environ, {"NN59_LOCAL_OUTPUT_EVIDENCE": ""}),
            patch(__name__ + ".actual_controller", return_value=(plan, callback, [actual])) as controller,
            patch(__name__ + ".run_local_producer_output_check", return_value=b'{"status":"LOCAL_DEVELOPMENT"}'),
        ):
            CapturedProducerOutputTests.setUpClass()
            try:
                self.assertTrue(CapturedProducerOutputTests.live_capture)
                controller.assert_called_once_with()
            finally:
                CapturedProducerOutputTests.doClassCleanups()


class CurrentCommitSourceBindingRegressionTests(unittest.TestCase):
    """Owned-repository controls for current-commit source binding.

    The dirty case intentionally reaches planning before the binding fix. Its
    failure witness includes the exact selected path and plan identities.
    """

    context_paths = (
        "code/datasets/scalar-threshold-v1/generate.py",
        "code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py",
        "code/packages/python/neural-network/src/neural_network/__init__.py",
        "code/packages/python/multi-directed-graph/src/multi_directed_graph/__init__.py",
        "code/packages/python/multi-directed-graph/src/multi_directed_graph/multi_directed_graph.py",
        "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/__init__.py",
        "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/__main__.py",
        "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/cli.py",
        "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/lifecycle.py",
        "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/producer_qualification.py",
        "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_descriptor.py",
        "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_read.py",
        "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_read_http.py",
        "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/release_state.py",
    )
    test_paths = (TEST_PATH, INSTRUMENT_PATH, CONTROLLER_PATH)
    input_paths: ClassVar[dict[str, str]] = {
        "dataset.jsonl": "code/datasets/scalar-threshold-v1/rows.jsonl",
        "graph.json": "code/programs/python/scalar-affine-vm-experiment/graph.json",
        "run-config.json": "code/programs/python/scalar-affine-vm-experiment/run-config.json",
    }

    class _OwnedCase:
        def __init__(self, case_root):
            self.root = case_root
            self.run_root = case_root / "runs"
            self.setup_count = 0
            self.cleanup_count = 0
            self.invoke_count = 0

        def setUp(self):
            self.setup_count += 1
            self.root.mkdir()
            self.run_root.mkdir()

        def doCleanups(self):
            if not self.root.exists():
                return
            self.cleanup_count += 1
            if self.run_root.exists():
                self.run_root.rmdir()
            self.root.rmdir()

        def bind_context_provider(self, _provider, _revision):
            pass

        def _invoke(self, *_args, **_kwargs):
            self.invoke_count += 1
            raise AssertionError("planning regression must not capture")

    def _git_environment(self, home):
        self.git_executable = shutil.which("git")
        if self.git_executable is None:
            raise RuntimeError("owned source-binding fixture requires Git")
        self.git_executable = str(Path(self.git_executable).resolve())
        return {
            "PATH": str(Path(self.git_executable).parent),
            "HOME": str(home),
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_NO_LAZY_FETCH": "1",
            "GIT_ALLOW_PROTOCOL": "",
            "GIT_TERMINAL_PROMPT": "0",
        }

    def _git_prefix(self, repo):
        return [
            self.git_executable,
            "-C",
            str(repo),
            "-c",
            "core.fsmonitor=false",
            "-c",
            f"core.hooksPath={self.hooks_path}",
        ]

    def _run_git(self, repo, environment, *args):
        return subprocess.run(
            [*self._git_prefix(repo), *args],
            check=True,
            capture_output=True,
            text=True,
            timeout=5,
            env=environment,
        ).stdout.strip()

    def _owned_repo(self, temporary, payloads=None):
        root = Path(temporary) / "repository"
        root.mkdir()
        environment = self._git_environment(temporary)
        template_root = Path(temporary) / "empty-template"
        self.hooks_path = str(Path(temporary) / "empty-hooks")
        template_root.mkdir()
        Path(self.hooks_path).mkdir()
        subprocess.run(
            [self.git_executable, "-c", "core.fsmonitor=false", "-c", f"core.hooksPath={self.hooks_path}", "init", "--quiet", f"--template={template_root}", str(root)],
            check=True,
            capture_output=True,
            timeout=5,
            env=environment,
        )
        for path in (*self.context_paths, *self.test_paths, *self.input_paths.values()):
            selected = root / path
            selected.parent.mkdir(parents=True, exist_ok=True)
            selected.write_bytes((payloads or {}).get(path, b"owned-source-control:" + path.encode("utf-8")))
        self._run_git(root, environment, "add", "--", *self.context_paths, *self.test_paths, *self.input_paths.values())
        subprocess.run(
            [*self._git_prefix(root), "-c", "user.name=NN59 test fixture", "-c", "user.email=nn59-fixture@example.invalid", "commit", "--no-verify", "--no-gpg-sign", "--quiet", "-m", "owned source-binding fixture"],
            check=True,
            capture_output=True,
            timeout=5,
            env=environment,
        )
        revision = self._run_git(root, environment, "rev-parse", "--verify", "HEAD")
        return root, environment, revision

    def _controller(self, root, revision, case_parent, made_cases):
        def make_case():
            case = self._OwnedCase(case_parent / "owned-case")
            made_cases.append(case)
            self.addCleanup(case.doCleanups)
            return case

        return actual_controller(
            source_revision=revision,
            source_root=root,
            case_factory=make_case,
        )

    def test_clean_current_commit_reaches_plan_without_capture(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-clean-") as temporary:
            root, _environment, revision = self._owned_repo(temporary)
            made_cases = []
            plan, capture, captured = self._controller(root, revision, Path(temporary), made_cases)
            try:
                self.assertEqual(plan["source_revision"], revision)
                self.assertEqual(
                    {row["path"] for row in plan["source_files"]},
                    set(self.context_paths) | set(self.test_paths),
                )
                self.assertEqual({row["name"] for row in plan["inputs"]}, set(self.input_paths))
                self.assertEqual(len(plan["source_files"]) + len(plan["inputs"]), 20)
                self.assertEqual(len(made_cases), 1)
                self.assertEqual(made_cases[0].setup_count, 1)
                self.assertEqual(made_cases[0].invoke_count, 0)
                self.assertEqual(captured, [])
            finally:
                capture.close()
            self.assertEqual(made_cases[0].cleanup_count, 1)
            self.assertFalse(made_cases[0].root.exists())

    def test_selected_reads_keep_one_parent_scope_and_git_output_is_bounded(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-read-scope-") as temporary:
            root = Path(temporary) / "repository"
            root.mkdir()
            selected = root / "selected.py"
            selected.write_bytes(b"selected committed bytes")
            observed = []
            def read_at_same_scope(directory_fd, name, limit):
                identity = os.fstat(directory_fd)
                observed.append((identity.st_dev, identity.st_ino, name, limit))
                return app_cli._read_at(directory_fd, name, limit)

            raw, mode = _read_bound_file(root, "selected.py", 64, read_at=read_at_same_scope)
            self.assertEqual(raw, b"selected committed bytes")
            self.assertEqual(mode, "100644")
            root_identity = root.stat()
            self.assertEqual(observed, [(root_identity.st_dev, root_identity.st_ino, "selected.py", 64)])

            observer = _GitSourceObserver(root, time.monotonic() + 5)
            with self.assertRaisesRegex(SourceBindingError, "output exceeded its cap"):
                observer._run(["version"], output_limit=1)

            expired = _GitSourceObserver(root, time.monotonic() - 1)
            with self.assertRaisesRegex(SourceBindingError, "deadline exceeded"):
                expired._run(["version"])

            with self.assertRaisesRegex(SourceBindingError, "output cap is invalid"):
                observer._run(["version"], output_limit=-1)

            class NoEventSelector:
                def __init__(self):
                    self.streams = []

                def register(self, stream, _events):
                    self.streams.append(stream)

                def get_map(self):
                    return {index: stream for index, stream in enumerate(self.streams)}

                def select(self, _timeout=None):
                    return []

                def close(self):
                    pass

            with self.assertRaisesRegex(SourceBindingError, "command deadline exceeded"):
                _GitSourceObserver(root, time.monotonic() + 5, selector_factory=NoEventSelector)._run(["version"])

    def test_selector_close_failure_does_not_skip_owned_pipe_cleanup(self):
        query_error = RuntimeError("selector query control")
        close_error = RuntimeError("selector close control")
        selectors_created = []
        children = []

        def record_real_process(*arguments, **keywords):
            child = subprocess.Popen(*arguments, **keywords)
            children.append(child)
            return child

        class CloseFailingSelector:
            def __init__(self):
                self.streams = []
                self.close_called = False

            def register(self, fileobj, events, data=None):
                self.streams.append(fileobj)

            def get_map(self):
                return {index: stream for index, stream in enumerate(self.streams)}

            def select(self, timeout=None):
                raise query_error

            def close(self):
                self.close_called = True
                raise close_error

        def make_selector():
            selected = CloseFailingSelector()
            selectors_created.append(selected)
            return selected

        with tempfile.TemporaryDirectory(prefix="nn59-git-selector-close-") as temporary:
            root = Path(temporary)
            positive = _GitSourceObserver(root, time.monotonic() + 5, process_factory=record_real_process)
            positive_output = positive._run(["version"])
            positive_child = children[-1]
            self.assertTrue(positive_output.startswith(b"git version "))
            self.assertEqual(positive_child.returncode, 0)
            self.assertTrue(positive_child.stdout.closed)
            self.assertTrue(positive_child.stderr.closed)

            observer = _GitSourceObserver(
                root,
                time.monotonic() + 5,
                selector_factory=make_selector,
                process_factory=record_real_process,
            )
            observed_error = None
            try:
                try:
                    observer._run(["version"])
                except BaseException as error:  # noqa: BLE001 - retain the exact query/cleanup error for the pre-cleanup witness
                    observed_error = error
                selected = selectors_created[0]
                child = children[-1]
                pipe_closed = tuple(stream.closed for stream in selected.streams)
                witness = {
                    "query_error_preserved": observed_error is query_error,
                    "close_error_observed": observed_error is close_error,
                    "selector_close_called": selected.close_called,
                    "registered_stream_count": len(selected.streams),
                    "pipes_closed_before_test_cleanup": pipe_closed,
                    "child_reaped_before_test_cleanup": child.returncode is not None,
                }
                if (
                    observed_error is not query_error
                    or not selected.close_called
                    or len(selected.streams) != 2
                    or not all(pipe_closed)
                    or child.returncode is None
                ):
                    self.fail("owned Git cleanup failed after selector.close error: " + json.dumps(witness, sort_keys=True))
            finally:
                for child in children:
                    if child.returncode is None:
                        _clean_probe_process_group(child)
                    for stream in (child.stdout, child.stderr):
                        if stream is not None and not stream.closed:
                            stream.close()

    def test_dirty_selected_source_must_refuse_before_setup_or_capture(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-dirty-") as temporary:
            root, environment, revision = self._owned_repo(temporary)
            current_tree = self._run_git(root, environment, "rev-parse", f"{revision}^{{tree}}")
            dirty_path = self.context_paths[7]
            selected = root / dirty_path
            committed_bytes = selected.read_bytes()
            committed_blob = self._run_git(root, environment, "rev-parse", f"{revision}:{dirty_path}")
            selected.write_bytes(committed_bytes + b"\nowned dirty selection\n")
            made_cases = []
            try:
                result = self._controller(root, revision, Path(temporary), made_cases)
            except ValueError as error:
                self.assertRegex(str(error), "source binding")
                self.assertTrue(all(case.setup_count == 0 and not case.root.exists() for case in made_cases))
                self.assertTrue(all(case.invoke_count == 0 for case in made_cases))
                return

            plan, capture, captured = result
            row = next(item for item in plan["source_files"] if item["path"] == dirty_path)
            self.assertEqual(plan["source_revision"], revision)
            self.assertEqual(row["sha256"], sha(selected.read_bytes()))
            self.assertNotEqual(row["sha256"], sha(committed_bytes))
            self.assertEqual(len(made_cases), 1)
            self.assertEqual(made_cases[0].setup_count, 1)
            self.assertEqual(len(captured), 0)
            self.assertEqual(made_cases[0].invoke_count, 0)
            witness = {
                "false_admission": "dirty selected bytes reached source planning",
                "revision": revision,
                "current_tree": current_tree,
                "committed_blob": committed_blob,
                "dirty_path": dirty_path,
                "planned_sha256": row["sha256"],
                "plan_sha256": sha(compact_bytes(plan)),
                "setup_count": made_cases[0].setup_count if made_cases else None,
                "capture_count": len(captured),
                "invoke_count": made_cases[0].invoke_count if made_cases else None,
            }
            capture.close()
            self.assertEqual(made_cases[0].cleanup_count, 1)
            self.assertFalse(made_cases[0].root.exists())
            witness["cleanup_count"] = made_cases[0].cleanup_count if made_cases else None
            witness["owned_root_after_cleanup"] = made_cases[0].root.exists() if made_cases else None
            self.fail("source-binding denial missing: " + json.dumps(witness, sort_keys=True))

    def test_wrong_current_revision_refuses_before_setup_or_capture(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-revision-") as temporary:
            root, _environment, revision = self._owned_repo(temporary)
            wrong_revision = "0" * 40
            self.assertNotEqual(wrong_revision, revision)
            made_cases = []
            with self.assertRaisesRegex(SourceBindingError, "revision"):
                self._controller(root, wrong_revision, Path(temporary), made_cases)
            self.assertEqual(made_cases, [])

    def test_fixed_seed_mutation_of_every_selected_path_refuses_before_setup(self):
        paths = (*self.context_paths, *self.test_paths, *self.input_paths.values())
        ordered = list(paths)
        random.Random(23762).shuffle(ordered)
        for index, dirty_path in enumerate(ordered):
            with self.subTest(path=dirty_path), tempfile.TemporaryDirectory(
                prefix=f"nn59-source-binding-path-{index:02d}-"
            ) as temporary:
                root, _environment, revision = self._owned_repo(temporary)
                selected = root / dirty_path
                selected.write_bytes(selected.read_bytes() + b"\nselected path drift\n")
                made_cases = []
                with self.assertRaisesRegex(SourceBindingError, "source binding"):
                    self._controller(root, revision, Path(temporary), made_cases)
                self.assertEqual(made_cases, [])

    def test_tree_selection_rejects_missing_extra_duplicate_and_substitution(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-map-") as temporary:
            root, _environment, revision = self._owned_repo(temporary)
            real = _GitSourceObserver(root, time.monotonic() + 8)

            class MutatingObserver:
                def __init__(self, mutation):
                    self.mutation = mutation

                def current_commit_tree(self):
                    return real.current_commit_tree()

                def selected_tree_entries(self, tree, paths):
                    entries = real.selected_tree_entries(tree, paths)
                    if self.mutation == "missing":
                        entries.pop(paths[0])
                    elif self.mutation == "extra":
                        entries["unselected.py"] = next(iter(entries.values()))
                    elif self.mutation == "duplicate":
                        entries[paths[0] + " "] = entries[paths[0]]
                    elif self.mutation == "substitution":
                        entries.pop(paths[0])
                        entries["unselected.py"] = next(iter(entries.values()))
                    return entries

            for mutation in ("missing", "extra", "duplicate", "substitution"):
                with self.subTest(mutation=mutation), self.assertRaisesRegex(
                    SourceBindingError, "selected tree rows"
                ):
                    _bind_current_sources(root, revision, MutatingObserver(mutation))

            class DuplicateRowObserver(_GitSourceObserver):
                def _run(self, args, output_limit=65536):
                    output = super()._run(args, output_limit)
                    if args and args[0] == "ls-tree":
                        first = output.split(b"\0", 1)[0]
                        return output + first + b"\0"
                    return output

            duplicate_rows = DuplicateRowObserver(root, time.monotonic() + 8)
            _head, tree = duplicate_rows.current_commit_tree()
            with self.assertRaisesRegex(SourceBindingError, "duplicate or unsupported"):
                duplicate_rows.selected_tree_entries(tree, tuple(self.context_paths))

    def test_source_and_input_caps_accept_exact_limit_and_refuse_one_over(self):
        source_path = self.context_paths[0]
        input_path = self.input_paths["dataset.jsonl"]
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-caps-exact-") as temporary:
            payloads = {source_path: b"s" * 262144, input_path: b"i" * 4096}
            root, _environment, revision = self._owned_repo(temporary, payloads)
            _head, _tree, bound, _observer, _root_id = _bind_current_sources(root, revision)
            by_path = {record.path: record for record in bound}
            self.assertEqual(len(by_path[source_path].raw), 262144)
            self.assertEqual(len(by_path[input_path].raw), 4096)

        for selected_path, size in ((source_path, 262145), (input_path, 4097)):
            with self.subTest(path=selected_path), tempfile.TemporaryDirectory(
                prefix="nn59-source-binding-caps-over-"
            ) as temporary:
                root, _environment, revision = self._owned_repo(
                    temporary, {selected_path: b"x" * size}
                )
                with self.assertRaisesRegex(SourceBindingError, "size|aggregate"):
                    _bind_current_sources(root, revision)

    def test_aggregate_cap_accepts_exact_limit_and_refuses_one_over(self):
        source_paths = self.context_paths[:5]
        all_paths = (*self.context_paths, *self.test_paths, *self.input_paths.values())
        exact = {path: b"" for path in all_paths}
        exact.update({path: b"a" * 262144 for path in source_paths[:4]})
        over = {**exact, source_paths[4]: b"b"}
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-aggregate-exact-") as temporary:
            root, _environment, revision = self._owned_repo(temporary, exact)
            _bind_current_sources(root, revision)
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-aggregate-over-") as temporary:
            root, _environment, revision = self._owned_repo(temporary, over)
            with self.assertRaisesRegex(SourceBindingError, "aggregate cap"):
                _bind_current_sources(root, revision)

    def test_symlink_and_mode_drift_refuse_selected_file(self):
        selected_path = self.context_paths[0]
        for drift in ("symlink", "mode"):
            with self.subTest(drift=drift), tempfile.TemporaryDirectory(
                prefix="nn59-source-binding-file-drift-"
            ) as temporary:
                root, _environment, revision = self._owned_repo(temporary)
                selected = root / selected_path
                if drift == "symlink":
                    target = selected.with_name("target.py")
                    target.write_bytes(selected.read_bytes())
                    selected.unlink()
                    selected.symlink_to(target.name)
                else:
                    selected.chmod(0o755)
                with self.assertRaisesRegex(SourceBindingError, "source binding"):
                    _bind_current_sources(root, revision)

    def test_inode_replacement_during_bounded_read_refuses(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-inode-") as temporary:
            root = Path(temporary)
            selected = root / "selected.py"
            selected.write_bytes(b"before")

            def replace_during_read(directory_fd, name, limit):
                original = os.open(name, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0), dir_fd=directory_fd)
                try:
                    raw = os.read(original, limit + 1)
                finally:
                    os.close(original)
                replacement = root / "replacement.py"
                replacement.write_bytes(raw)
                os.replace(replacement, root / name)
                return raw

            with self.assertRaisesRegex(SourceBindingError, "identity changed"):
                _read_bound_file(root, "selected.py", 64, read_at=replace_during_read)

    def test_tree_drift_after_selected_reads_refuses(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-tree-drift-") as temporary:
            root, _environment, revision = self._owned_repo(temporary)
            real = _GitSourceObserver(root, time.monotonic() + 8)

            class DriftingObserver:
                def __init__(self):
                    self.observations = 0

                def current_commit_tree(self):
                    self.observations += 1
                    current = real.current_commit_tree()
                    return current if self.observations == 1 else (current[0], "0" * len(current[1]))

                def selected_tree_entries(self, tree, paths):
                    return real.selected_tree_entries(tree, paths)

            with self.assertRaisesRegex(SourceBindingError, "changed during reads"):
                _bind_current_sources(root, revision, DriftingObserver())

    def test_invalid_revision_and_observer_records_refuse_before_file_reads(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-records-") as temporary:
            root, _environment, revision = self._owned_repo(temporary)
            for invalid in (None, "A" * 40, "0" * 39, 7):
                with self.subTest(revision=invalid), self.assertRaisesRegex(
                    SourceBindingError, "full lowercase commit ID"
                ):
                    _bind_current_sources(root, invalid)

            class InvalidObserver:
                def __init__(self, current):
                    self.current = current

                def current_commit_tree(self):
                    return self.current

            for invalid in (None, (revision, "bad"), (revision.upper(), "0" * 40)):
                with self.subTest(current=invalid), self.assertRaisesRegex(
                    SourceBindingError, "invalid commit/tree pair"
                ):
                    _bind_current_sources(root, revision, InvalidObserver(invalid))

    def test_tree_parser_rejects_malformed_nonblob_and_bad_blob_ids(self):
        class RawTreeObserver(_GitSourceObserver):
            def __init__(self, raw):
                self.raw = raw

            def _run(self, _args, output_limit=65536):
                return self.raw

        for raw, message in (
            (b"not a tree row\0", "malformed tree row"),
            (b"100644 tree " + b"a" * 40 + b"\tpath\0", "duplicate or unsupported"),
            (b"100644 blob " + b"z" * 40 + b"\tpath\0", "noncanonical blob ID"),
        ):
            with self.subTest(raw=raw), self.assertRaisesRegex(SourceBindingError, message):
                RawTreeObserver(raw).selected_tree_entries("a" * 40, ("path",))

        class RawCommitObserver(_GitSourceObserver):
            def __init__(self, rows):
                self.rows = iter(rows)

            def _run(self, _args, output_limit=65536):
                return next(self.rows)

        for rows, message in (
            ((b"\xff",), "malformed commit ID"),
            ((b"A" * 40,), "noncanonical commit ID"),
            ((b"a" * 40, b"\xff"), "malformed tree ID"),
            ((b"a" * 40, b"b" * 39), "noncanonical tree ID"),
        ):
            with self.subTest(rows=rows), self.assertRaisesRegex(SourceBindingError, message):
                RawCommitObserver(rows).current_commit_tree()

    def test_bound_file_reports_reader_failures_without_replacing_primary_error(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-reader-error-") as temporary:
            root = Path(temporary)
            (root / "selected.py").write_bytes(b"selected")
            with self.assertRaisesRegex(SourceBindingError, "reader is unavailable"):
                _read_bound_file(root, "selected.py", 64, read_at=7)

            def fail_read(_directory_fd, _name, _limit):
                raise OSError("owned reader failure")

            with self.assertRaisesRegex(SourceBindingError, "selected file read failed"):
                _read_bound_file(root, "selected.py", 64, read_at=fail_read)
            with self.assertRaisesRegex(SourceBindingError, "selected parent is not pinned"):
                _read_bound_file(root, "missing/selected.py", 64)

    def test_observer_refuses_malformed_selected_tree_records(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-row-type-") as temporary:
            root, _environment, revision = self._owned_repo(temporary)

            class BadRowsObserver:
                def current_commit_tree(self):
                    return revision, "a" * 40

                def selected_tree_entries(self, _tree, paths):
                    return {paths[0]: "not-an-entry"}

            with self.assertRaisesRegex(SourceBindingError, "invalid selected rows"):
                _bind_current_sources(root, revision, BadRowsObserver())

    def test_root_and_factory_validation_refuse_invalid_bindings(self):
        with self.assertRaisesRegex(SourceBindingError, "root must be absolute"):
            _root_identity(Path("relative-root"))
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-root-errors-") as temporary:
            root = Path(temporary)
            non_directory = root / "file"
            non_directory.write_bytes(b"file")
            with self.assertRaisesRegex(SourceBindingError, "not a pinned directory"):
                _root_identity(non_directory)
            with self.assertRaisesRegex(TypeError, "selector factory"):
                _GitSourceObserver(root, time.monotonic() + 1, selector_factory=7)
            with self.assertRaisesRegex(TypeError, "process factory"):
                _GitSourceObserver(root, time.monotonic() + 1, process_factory=7)

    def test_git_missing_from_child_path_is_an_unsupported_control(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-no-git-") as temporary:
            empty_path = Path(temporary) / "empty-bin"
            empty_path.mkdir()
            dependencies = (
                ROOT / "code/packages/python/multi-directed-graph/src",
                ROOT / "code/packages/python/neural-network/src",
                ROOT / "code/packages/python/neural-graph-vm/src",
            )
            child_path = os.pathsep.join((str(APP / "src"), str(APP / "tests"), *(str(path) for path in dependencies)))
            child_code = """import time
from pathlib import Path
from test_producer_output_binding import _GitSourceObserver, UnsupportedControllerBinding
try:
    _GitSourceObserver(Path('.').resolve(), time.monotonic() + 1)
except UnsupportedControllerBinding:
    raise SystemExit(0)
raise SystemExit(9)
"""
            result = subprocess.run(
                [sys.executable, "-c", child_code],
                cwd=APP,
                check=False,
                env={"PATH": str(empty_path), "HOME": temporary, "PYTHONPATH": child_path, "PYTHONNOUSERSITE": "1"},
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                timeout=5,
            )
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_git_locator_is_narrow_and_revalidates_each_result(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-git-locator-") as temporary:
            root = Path(temporary)
            for keyword in ("git_locator", "process_cleanup", "monotonic"):
                with self.subTest(noncallable=keyword), self.assertRaisesRegex(
                    TypeError, "must be callable"
                ):
                    _GitSourceObserver(root, time.monotonic() + 5, **{keyword: 7})
            selected_git = shutil.which("git")
            self.assertIsNotNone(selected_git)
            calls = []

            def locate_git(name):
                calls.append(name)
                return selected_git

            observer = _GitSourceObserver(
                root,
                time.monotonic() + 5,
                git_locator=locate_git,
            )
            self.assertEqual(calls, ["git"])
            self.assertTrue(Path(observer.git).is_file())
            self.assertTrue(Path(observer.git).stat().st_mode & 0o111)
            self.assertTrue(observer._run(["version"]).startswith(b"git version "))

            for locator, message in (
                (lambda _name: None, "Git is unavailable"),
                (lambda _name: str(root / "missing-git"), "Git executable is unavailable"),
                (lambda _name: str(root), "not regular and executable"),
            ):
                with self.subTest(message=message), self.assertRaisesRegex(
                    UnsupportedControllerBinding, message
                ):
                    _GitSourceObserver(root, time.monotonic() + 5, git_locator=locator)

    def test_process_cleanup_is_owned_bounded_and_error_ordered(self):
        query_error = RuntimeError("query primary control")
        cleanup_error = RuntimeError("cleanup secondary control")
        children = []
        cleaned = []

        def spawn_real_git(*arguments, **keywords):
            child = subprocess.Popen(*arguments, **keywords)
            children.append(child)
            return child

        def cleanup_then_fail(child):
            cleaned.append(child)
            _clean_probe_process_group(child)
            raise cleanup_error

        class QueryFailingSelector:
            def __init__(self):
                self.streams = []

            def register(self, stream, _events):
                self.streams.append(stream)

            def get_map(self):
                return {index: stream for index, stream in enumerate(self.streams)}

            def select(self, _timeout=None):
                raise query_error

            def close(self):
                pass

        class EmptySelector:
            def register(self, _stream, _events):
                pass

            def get_map(self):
                return {}

            def close(self):
                pass

        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-process-cleanup-") as temporary:
            root = Path(temporary)
            positive = _GitSourceObserver(
                root,
                time.monotonic() + 5,
                process_factory=spawn_real_git,
                process_cleanup=lambda child: (cleaned.append(child), _clean_probe_process_group(child)),
            )
            self.assertTrue(positive._run(["version"]).startswith(b"git version "))
            self.assertIs(cleaned[-1], children[-1])
            self.assertEqual(children[-1].returncode, 0)
            self.assertTrue(children[-1].stdout.closed and children[-1].stderr.closed)

            primary = _GitSourceObserver(
                root,
                time.monotonic() + 5,
                selector_factory=QueryFailingSelector,
                process_factory=spawn_real_git,
                process_cleanup=cleanup_then_fail,
            )
            with self.assertRaisesRegex(RuntimeError, "query primary control") as observed:
                primary._run(["version"])
            failed_child = children[-1]
            self.assertIsNot(observed.exception, cleanup_error)
            self.assertIs(cleaned[-1], failed_child)
            self.assertEqual(failed_child.returncode, 0)
            self.assertTrue(failed_child.stdout.closed and failed_child.stderr.closed)

            first_cleanup = _GitSourceObserver(
                root,
                time.monotonic() + 5,
                selector_factory=EmptySelector,
                process_factory=spawn_real_git,
                process_cleanup=cleanup_then_fail,
            )
            with self.assertRaisesRegex(RuntimeError, "cleanup secondary control"):
                first_cleanup._run(["version"])
            cleanup_child = children[-1]
            self.assertIs(cleaned[-1], cleanup_child)
            self.assertEqual(cleanup_child.returncode, 0)
            self.assertTrue(cleanup_child.stdout.closed and cleanup_child.stderr.closed)

    def test_owned_pipe_close_errors_attempt_both_streams_and_keep_first(self):
        close_errors = (RuntimeError("stdout close control"), RuntimeError("stderr close control"))
        children = []

        class CloseFailingPipe:
            def __init__(self, stream, error):
                self.stream = stream
                self.error = error
                self.close_calls = 0

            @property
            def closed(self):
                return self.stream.closed

            def fileno(self):
                return self.stream.fileno()

            def close(self):
                self.close_calls += 1
                self.stream.close()
                raise self.error

        class EmptySelector:
            def register(self, _stream, _events):
                pass

            def get_map(self):
                return {}

            def close(self):
                pass

        def spawn_wrapped_child(*arguments, **keywords):
            child = subprocess.Popen(*arguments, **keywords)
            child.stdout = CloseFailingPipe(child.stdout, close_errors[0])
            child.stderr = CloseFailingPipe(child.stderr, close_errors[1])
            children.append(child)
            return child

        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-pipe-errors-") as temporary:
            observer = _GitSourceObserver(
                Path(temporary),
                time.monotonic() + 5,
                selector_factory=EmptySelector,
                process_factory=spawn_wrapped_child,
                process_cleanup=_clean_probe_process_group,
            )
            with self.assertRaisesRegex(RuntimeError, "stdout close control") as observed:
                observer._run(["version"])
            self.assertIs(observed.exception, close_errors[0])
            self.assertEqual(children[0].returncode, 0)
            self.assertEqual(children[0].stdout.close_calls, 1)
            self.assertEqual(children[0].stderr.close_calls, 1)
            self.assertTrue(children[0].stdout.closed and children[0].stderr.closed)

    def test_injected_monotonic_clock_bounds_selector_and_post_cleanup_paths(self):
        class Clock:
            def __init__(self):
                self.expired = False
                self.calls = 0

            def __call__(self):
                self.calls += 1
                return 2.0 if self.expired or self.calls > 1 else 0.0

        class ExpireOnCloseSelector:
            def __init__(self, clock):
                self.inner = selectors.DefaultSelector()
                self.clock = clock

            def register(self, *arguments, **keywords):
                return self.inner.register(*arguments, **keywords)

            def unregister(self, *arguments, **keywords):
                return self.inner.unregister(*arguments, **keywords)

            def get_map(self):
                return self.inner.get_map()

            def select(self, timeout=None):
                return self.inner.select(timeout)

            def close(self):
                self.inner.close()
                self.clock.expired = True

        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-clock-") as temporary:
            root = Path(temporary)
            early_expiry = Clock()
            with self.assertRaisesRegex(SourceBindingError, "command deadline exceeded"):
                _GitSourceObserver(
                    root,
                    100.0,
                    monotonic=early_expiry,
                )._run(["version"])
            self.assertGreaterEqual(early_expiry.calls, 2)

            after_cleanup = Clock()
            observer = _GitSourceObserver(
                root,
                100.0,
                selector_factory=lambda: ExpireOnCloseSelector(after_cleanup),
                monotonic=after_cleanup,
            )
            with self.assertRaisesRegex(SourceBindingError, "command deadline exceeded"):
                observer._run(["version"])
            self.assertTrue(after_cleanup.expired)

    def test_git_spawn_and_nonzero_controls_refuse_without_fallback(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-git-errors-") as temporary:
            root = Path(temporary)

            def fail_spawn(*_arguments, **_keywords):
                raise OSError("owned Git spawn failure")

            observer = _GitSourceObserver(root, time.monotonic() + 5, process_factory=fail_spawn)
            with self.assertRaisesRegex(UnsupportedControllerBinding, "Git operation"):
                observer._run(["version"])

            real = _GitSourceObserver(root, time.monotonic() + 5)
            with self.assertRaisesRegex(SourceBindingError, "Git observation failed"):
                real._run(["nn59-command-that-does-not-exist"])

    def test_selector_close_as_first_error_still_reaps_real_git_child(self):
        close_error = RuntimeError("selector close primary control")
        children = []

        def record_real_process(*arguments, **keywords):
            child = subprocess.Popen(*arguments, **keywords)
            children.append(child)
            return child

        class CloseFailingSelector:
            def __init__(self):
                self.inner = selectors.DefaultSelector()

            def register(self, *arguments, **keywords):
                return self.inner.register(*arguments, **keywords)

            def unregister(self, *arguments, **keywords):
                return self.inner.unregister(*arguments, **keywords)

            def get_map(self):
                return self.inner.get_map()

            def select(self, timeout=None):
                return self.inner.select(timeout)

            def close(self):
                self.inner.close()
                raise close_error

        with tempfile.TemporaryDirectory(prefix="nn59-git-selector-close-primary-") as temporary:
            observer = _GitSourceObserver(
                Path(temporary),
                time.monotonic() + 5,
                selector_factory=CloseFailingSelector,
                process_factory=record_real_process,
            )
            with self.assertRaisesRegex(RuntimeError, "selector close primary control"):
                observer._run(["version"])
            self.assertEqual(children[0].returncode, 0)
            self.assertTrue(children[0].stdout.closed)
            self.assertTrue(children[0].stderr.closed)

    def test_slow_selector_cleanup_cannot_extend_git_command_deadline(self):
        class SlowClosingSelector:
            def __init__(self):
                self.inner = selectors.DefaultSelector()

            def register(self, *arguments, **keywords):
                return self.inner.register(*arguments, **keywords)

            def unregister(self, *arguments, **keywords):
                return self.inner.unregister(*arguments, **keywords)

            def get_map(self):
                return self.inner.get_map()

            def select(self, timeout=None):
                return self.inner.select(timeout)

            def close(self):
                self.inner.close()
                time.sleep(1.6)

        with tempfile.TemporaryDirectory(prefix="nn59-git-slow-selector-close-") as temporary:
            observer = _GitSourceObserver(
                Path(temporary), time.monotonic() + 5, selector_factory=SlowClosingSelector
            )
            with self.assertRaisesRegex(SourceBindingError, "command deadline exceeded"):
                observer._run(["version"])

    def test_git_query_detects_test_owned_repository_replacement(self):
        with tempfile.TemporaryDirectory(prefix="nn59-git-repository-replacement-") as temporary:
            root = Path(temporary) / "repository"
            root.mkdir()
            moved = Path(temporary) / "moved-repository"

            def replace_root_after_spawn(*arguments, **keywords):
                child = subprocess.Popen(*arguments, **keywords)
                root.rename(moved)
                root.mkdir()
                return child

            observer = _GitSourceObserver(
                root,
                time.monotonic() + 5,
                process_factory=replace_root_after_spawn,
            )
            with self.assertRaisesRegex(SourceBindingError, "repository directory changed"):
                observer._run(["version"])

    def test_actual_controller_cleans_setup_and_late_tree_drift(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-controller-refusals-") as temporary:
            root, _environment, revision = self._owned_repo(temporary)

            class SetupFailCase(self._OwnedCase):
                def setUp(self):
                    self.root.mkdir()
                    raise RuntimeError("setup control")

            failed_setup = SetupFailCase(Path(temporary) / "setup-failure")
            with self.assertRaisesRegex(RuntimeError, "setup control"):
                actual_controller(
                    source_revision=revision,
                    source_root=root,
                    case_factory=lambda: failed_setup,
                )
            self.assertFalse(failed_setup.root.exists())

            real = _GitSourceObserver(root, time.monotonic() + 8)

            class LateDriftObserver:
                def __init__(self):
                    self.observations = 0

                def current_commit_tree(self):
                    self.observations += 1
                    current = real.current_commit_tree()
                    return current if self.observations < 3 else (current[0], "0" * len(current[1]))

                def selected_tree_entries(self, tree, paths):
                    return real.selected_tree_entries(tree, paths)

            cases = []

            def make_late_drift_case():
                case = self._OwnedCase(Path(temporary) / "late-drift")
                cases.append(case)
                return case

            with self.assertRaisesRegex(SourceBindingError, "before plan exposure"):
                actual_controller(
                    source_revision=revision,
                    source_root=root,
                    case_factory=make_late_drift_case,
                    git_observer=LateDriftObserver(),
                )
            self.assertEqual(cases[0].cleanup_count, 1)
            self.assertFalse(cases[0].root.exists())
