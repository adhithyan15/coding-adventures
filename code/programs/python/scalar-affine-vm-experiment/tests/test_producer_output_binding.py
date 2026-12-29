"""Actual local capture once; immutable returned bytes feed independent controls.

Only this test controller owns paths, processes and environment. The reusable
entry receives one explicit callback, not those ambient services. Cached captures
below are labelled controlled LOCAL fixtures, never fresh producer/public proof.
"""

import base64
import copy
import gc
import hashlib
import json
import math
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
from dataclasses import FrozenInstanceError, dataclass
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


@dataclass(frozen=True, slots=True)
class EvidenceItemV1:
    relative_name: str
    role: str
    raw_bytes: bytes
    byte_length: int
    sha256: str


@dataclass(frozen=True, slots=True)
class CaptureEvidenceV1:
    format: str
    items: tuple[EvidenceItemV1, ...]


class CaptureRetentionError(RuntimeError):
    """A bounded local evidence lifecycle failed closed."""


class _OriginalFailureResult(unittest.TestResult):
    """Keep the first underlying test exception for one owned capture."""

    def __init__(self):
        super().__init__()
        self.first_exc_info = None

    def addFailure(self, test, err):
        if self.first_exc_info is None:
            self.first_exc_info = err
        super().addFailure(test, err)

    def addError(self, test, err):
        if self.first_exc_info is None:
            self.first_exc_info = err
        super().addError(test, err)


def _source_content_roles():
    return (
        *[("context", "", path, 262144) for path in CONTEXT_SOURCE_PATHS],
        *[("test", test_id, path, 262144) for test_id, path in TEST_SOURCE_ROWS],
    )


def _source_roles():
    return (*_source_content_roles(), *[("input", name, path, 4096) for name, path in INPUT_SOURCE_ROWS])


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


def _validate_current_revision_tree(revision, observer):
    """Require the observer's canonical current HEAD/tree to match revision."""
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
    return initial


def _bind_selected_source_rows(root, tree, roles, observer, source_reader=None):
    paths = tuple(row[2] for row in roles)
    tree_entries = observer.selected_tree_entries(tree, paths)
    if type(tree_entries) is not dict or any(
        type(path) is not str or type(entry) is not tuple or len(entry) != 2
        or type(entry[0]) is not str or type(entry[1]) is not str
        for path, entry in tree_entries.items()
    ):
        raise SourceBindingError("source binding Git observer returned invalid selected rows")
    if set(tree_entries) != set(paths) or len(tree_entries) != len(paths):
        raise SourceBindingError("source binding selected tree rows differ from the fixed role/path set")
    reader = _read_bound_file if source_reader is None else source_reader
    if not callable(reader):
        raise SourceBindingError("source binding selected reader is unavailable")
    total = 0
    bound = []
    for role, name, path, limit in roles:
        raw, mode = reader(root, path, limit)
        total += len(raw)
        if total > 1048576:
            raise SourceBindingError("source binding selected bytes exceed the aggregate cap")
        blob_id, committed_mode = tree_entries[path]
        if mode != committed_mode or _git_blob_id(raw, len(blob_id)) != blob_id:
            raise SourceBindingError("source binding selected bytes or mode differ from current tree")
        bound.append(_BoundSource(role, name, path, blob_id, mode, raw, sha(raw)))
    return tuple(bound)


def _bind_current_sources(root, revision, git_observer=None):
    if not cli_tests.HAS_POSIX_PINNED_FILESYSTEM:
        raise UnsupportedControllerBinding("source binding requires pinned no-follow directory reads")
    if type(revision) is not str or len(revision) not in {40, 64} or any(c not in "0123456789abcdef" for c in revision):
        raise SourceBindingError("source binding requires one full lowercase commit ID")
    root_identity = _root_identity(root)
    deadline = time.monotonic() + 8.0
    observer = git_observer if git_observer is not None else _GitSourceObserver(root, deadline)
    initial = _validate_current_revision_tree(revision, observer)
    roles = _source_roles()
    paths = tuple(row[2] for row in roles)
    if len(paths) != 20 or len(set(paths)) != 20:
        raise SourceBindingError("source binding fixed selection is invalid")
    bound = _bind_selected_source_rows(root, initial[1], roles, observer)
    if _root_identity(root) != root_identity or observer.current_commit_tree() != initial:
        raise SourceBindingError("source binding commit, tree, or repository changed during reads")
    return initial[0], initial[1], bound, observer, root_identity



class _OwnedCaptureEvidence:
    """One test-owned root and data-only retainer for one local capture."""

    FORMAT = "NN59-capture-evidence-v1"
    MAX_BYTES = 64 * 1024 * 1024
    MAX_ENTRIES = 1024
    MAX_SECONDS = 10.0
    NAME_BYTES = 1024
    NAME_DEPTH = 16
    ROLE_NAMES = frozenset({"plan", "invocation_ledger", "returned_record", "physical_file"})

    def __init__(
        self,
        retainer,
        *,
        clock=time.monotonic,
        max_bytes=MAX_BYTES,
        max_entries=MAX_ENTRIES,
        checkpoint=None,
    ):
        if not callable(retainer):
            raise TypeError("owned capture retainer must be callable")
        if type(max_bytes) is not int or max_bytes <= 0 or type(max_entries) is not int or max_entries <= 0:
            raise ValueError("owned capture limits must be positive exact integers")
        if not callable(clock):
            raise TypeError("owned capture clock must be callable")
        if checkpoint is not None and not callable(checkpoint):
            raise TypeError("owned capture checkpoint must be callable when present")
        self.root = Path(tempfile.mkdtemp(prefix="nn59-owned-capture-"))
        self._parent_fd = -1
        self._root_fd = -1
        self._root_name = self.root.name
        self._clock = clock
        self._retainer = retainer
        self._checkpoint_callback = checkpoint
        self._finish_active = False
        self._checkpoint_failed = False
        self._max_bytes = max_bytes
        self._max_entries = max_entries
        self._plan_raw = None
        self._ledger_raw = None
        self._ledger_count = 0
        self._returned_items = ()
        self._snapshot = None
        self._state = "PREPARED"
        self._failure = None
        self._secondary = ()
        self._started = None
        self._visited = 0
        self._accounted_bytes = 0
        self._manifest = {}
        flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
        self._parent_fd = os.open(self.root.parent, flags)
        self._root_fd = os.open(self._root_name, flags, dir_fd=self._parent_fd)
        root_stat = os.fstat(self._root_fd)
        if not stat.S_ISDIR(root_stat.st_mode):
            self._close_descriptors()
            raise CaptureRetentionError("owned capture root is not a directory")
        self._root_identity = (root_stat.st_dev, root_stat.st_ino)
        self._verify_root()

    def set_plan(self, raw):
        if type(raw) is not bytes or self._plan_raw is not None:
            raise CaptureRetentionError("owned capture plan must be set once as bytes")
        self._plan_raw = raw

    def set_ledger(self, rows):
        if self._ledger_raw is not None or type(rows) is not list:
            raise CaptureRetentionError("owned invocation ledger must be recorded once")
        self._ledger_raw = compact_bytes(rows)
        self._ledger_count = len(rows)

    def set_returned(self, result):
        if self._returned_items or type(result) is not tuple or len(result) != 5:
            raise CaptureRetentionError("owned returned-record shape is invalid")
        observation, full_files, checkpoint, resumed_files, inference = result
        records = [("returned/observation.json", observation)]
        if type(full_files) is not dict or type(resumed_files) is not dict:
            raise CaptureRetentionError("owned returned file maps are invalid")
        for name, raw in sorted(full_files.items()):
            records.append(("returned/full-run/" + name, raw))
        records.append(("returned/checkpoint-137/resume-checkpoint.json", checkpoint))
        for name, raw in sorted(resumed_files.items()):
            records.append(("returned/resumed-run/" + name, raw))
        records.append(("returned/exact-asset-infer/inference-output.json", inference))
        if any(type(name) is not str or type(raw) is not bytes for name, raw in records):
            raise CaptureRetentionError("owned returned records must contain exact names and bytes")
        self._returned_items = tuple(records)

    def _check_budget(self, stage):
        if self._started is None:
            return
        now = self._clock()
        if type(now) not in (int, float) or isinstance(now, bool) or not math.isfinite(now):
            raise CaptureRetentionError("retention clock returned an invalid value")
        elapsed = now - self._started
        if elapsed < 0 or elapsed > self.MAX_SECONDS:
            raise CaptureRetentionError("retention exceeded cumulative 10 second budget at " + stage)

    def _checkpoint(self, phase):
        """Call one private phase-only hook while a finish is in progress."""
        if self._checkpoint_callback is None or not self._finish_active or self._checkpoint_failed:
            return
        try:
            self._check_budget("before checkpoint " + phase)
        except BaseException:
            self._checkpoint_failed = True
            raise
        callback_error = None
        callback_traceback = None
        callback_result = None
        try:
            callback_result = self._checkpoint_callback(phase)
        except BaseException as error:  # noqa: BLE001 - preserve callback cancellation and its precedence
            callback_error = error
            callback_traceback = error.__traceback__
        budget_error = None
        try:
            self._check_budget("after checkpoint " + phase)
        except BaseException as error:  # noqa: BLE001 - preserve clock cancellation while checking the callback outcome
            budget_error = error
        if callback_error is not None:
            self._checkpoint_failed = True
            if budget_error is not None:
                self.note_secondary(budget_error)
            raise callback_error.with_traceback(callback_traceback)
        if budget_error is not None:
            self._checkpoint_failed = True
            if callback_result is not None:
                self.note_secondary(CaptureRetentionError("finish checkpoint must return exact None"))
            raise budget_error
        if callback_result is not None:
            self._checkpoint_failed = True
            raise CaptureRetentionError("finish checkpoint must return exact None")

    def _close_one(self, descriptor):
        checkpoint_error = None
        checkpoint_traceback = None
        try:
            self._checkpoint("before-descriptor-close")
        except BaseException as error:  # noqa: BLE001 - always attempt the real descriptor close after callback cancellation
            checkpoint_error = error
            checkpoint_traceback = error.__traceback__
        close_error = None
        close_traceback = None
        try:
            os.close(descriptor)
        except BaseException as error:  # noqa: BLE001 - preserve callback failure and continue owned-descriptor cleanup
            close_error = error
            close_traceback = error.__traceback__
        if checkpoint_error is not None:
            if close_error is not None:
                self.note_secondary(close_error)
            raise checkpoint_error.with_traceback(checkpoint_traceback)
        if close_error is not None:
            raise close_error.with_traceback(close_traceback)

    @staticmethod
    def _identity(info):
        return (
            info.st_dev,
            info.st_ino,
            stat.S_IFMT(info.st_mode),
            info.st_nlink,
            info.st_size,
            info.st_mtime_ns,
            info.st_ctime_ns,
        )

    def _verify_root(self):
        if self._parent_fd < 0 or self._root_fd < 0:
            raise CaptureRetentionError("owned root descriptors are unavailable")
        by_name = os.stat(self._root_name, dir_fd=self._parent_fd, follow_symlinks=False)
        by_handle = os.fstat(self._root_fd)
        if (
            not stat.S_ISDIR(by_name.st_mode)
            or not stat.S_ISDIR(by_handle.st_mode)
            or (by_name.st_dev, by_name.st_ino) != self._root_identity
            or (by_handle.st_dev, by_handle.st_ino) != self._root_identity
        ):
            raise CaptureRetentionError("owned root identity changed")

    @classmethod
    def _validate_name(cls, name):
        if type(name) is not str or not name or name.startswith("/") or "\\" in name or "\x00" in name:
            raise CaptureRetentionError("malformed evidence relative name")
        parts = name.split("/")
        if len(parts) > cls.NAME_DEPTH or any(part in ("", ".", "..") for part in parts):
            raise CaptureRetentionError("malformed evidence relative name")
        try:
            encoded = name.encode("utf-8")
            if len(encoded) > cls.NAME_BYTES or any(len(part.encode("utf-8")) > 255 for part in parts):
                raise CaptureRetentionError("evidence relative name exceeds its bound")
        except UnicodeEncodeError as error:
            raise CaptureRetentionError("evidence relative name is not UTF-8") from error
        return parts, encoded

    def _reserve_item(self, name, role, raw, items):
        if role not in self.ROLE_NAMES or type(raw) is not bytes:
            raise CaptureRetentionError("evidence item has an invalid role or payload")
        _, name_bytes = self._validate_name(name)
        if any(item.relative_name == name for item in items):
            raise CaptureRetentionError("duplicate evidence relative name")
        metadata_count = sum(item.role != "physical_file" for item in items)
        used_entries = self._visited + metadata_count
        if role == "physical_file":
            # The file already occupied its visited slot; the snapshot row
            # carries that same entry and must not consume a second slot.
            if sum(item.role == "physical_file" for item in items) >= self._visited:
                raise CaptureRetentionError("physical evidence has no visited entry")
        elif used_entries + 1 > self._max_entries:
            raise CaptureRetentionError("retention exceeded visited-entry and metadata limit")
        digest = sha(raw)
        metadata_bytes = len(name_bytes) + len(role.encode("ascii")) + len(str(len(raw))) + len(digest)
        total = self._accounted_bytes + len(raw) + metadata_bytes
        if total > self._max_bytes:
            raise CaptureRetentionError("retention exceeded cumulative byte and metadata limit")
        self._accounted_bytes = total
        items.append(EvidenceItemV1(name, role, raw, len(raw), digest))

    def _read_regular(self, directory_fd, name, relative_name, expected):
        descriptor = os.open(
            name,
            os.O_RDONLY | os.O_NOFOLLOW | getattr(os, "O_NONBLOCK", 0),
            dir_fd=directory_fd,
        )
        try:
            self._checkpoint("file-opened")
            before = os.fstat(descriptor)
            if not stat.S_ISREG(before.st_mode) or before.st_nlink != 1 or self._identity(before) != self._identity(expected):
                raise CaptureRetentionError("evidence file identity or type changed")
            name_bytes = ("physical/" + relative_name).encode("utf-8")
            overhead = len(name_bytes) + len(b"physical_file") + len(str(before.st_size)) + 64
            remaining = self._max_bytes - self._accounted_bytes - overhead
            if remaining < 0 or before.st_size > remaining:
                raise CaptureRetentionError("evidence file exceeds remaining byte budget")
            chunks = []
            total = 0
            while True:
                self._check_budget("file read")
                block = os.read(descriptor, min(65536, remaining - total + 1))
                if not block:
                    break
                total += len(block)
                if total > remaining:
                    raise CaptureRetentionError("evidence file exceeded byte budget while reading")
                chunks.append(block)
            self._checkpoint("file-read")
            after = os.fstat(descriptor)
            if self._identity(before) != self._identity(after) or total != before.st_size:
                raise CaptureRetentionError("evidence file changed during bounded read")
            return b"".join(chunks)
        finally:
            self._close_one(descriptor)

    def _directory_names(self, directory_fd, stage, remaining):
        names = []
        with os.scandir(directory_fd) as entries:
            for entry in entries:
                self._check_budget(stage)
                if len(names) >= remaining:
                    raise CaptureRetentionError("retention exceeded visited-entry and metadata limit")
                names.append(entry.name)
        return sorted(names)

    def _scan_directory(self, directory_fd, prefix, items):
        metadata_count = sum(item.role != "physical_file" for item in items)
        remaining = self._max_entries - self._visited - metadata_count
        names = self._directory_names(directory_fd, "directory enumeration", remaining)
        self._check_budget("directory enumeration")
        for name in names:
            self._check_budget("directory scan")
            relative = name if not prefix else prefix + "/" + name
            self._validate_name(relative)
            self._visited += 1
            metadata_count = sum(item.role != "physical_file" for item in items)
            if self._visited + metadata_count > self._max_entries:
                raise CaptureRetentionError("retention exceeded visited-entry and metadata limit")
            before = os.stat(name, dir_fd=directory_fd, follow_symlinks=False)
            self._manifest[relative] = self._identity(before)
            if stat.S_ISDIR(before.st_mode):
                child = os.open(name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=directory_fd)
                try:
                    self._checkpoint("scan-directory-opened")
                    child_before = os.fstat(child)
                    if self._identity(child_before) != self._identity(before):
                        raise CaptureRetentionError("evidence directory changed while opening")
                    self._scan_directory(child, relative, items)
                    self._checkpoint("scan-directory-finished")
                    if self._identity(child_before) != self._identity(os.fstat(child)):
                        raise CaptureRetentionError("evidence directory changed while scanning")
                finally:
                    self._close_one(child)
            elif stat.S_ISREG(before.st_mode) and before.st_nlink == 1:
                raw = self._read_regular(directory_fd, name, relative, before)
                self._reserve_item("physical/" + relative, "physical_file", raw, items)
            else:
                raise CaptureRetentionError("evidence tree contains a link or nonregular file")
            self._check_budget("directory entry")

    def _verify_manifest(self):
        seen = set()

        def visit(directory_fd, prefix):
            metadata_count = sum(item.role != "physical_file" for item in self._snapshot.items)
            remaining = self._max_entries - len(seen) - metadata_count
            names = self._directory_names(directory_fd, "manifest verification", remaining)
            for name in names:
                relative = name if not prefix else prefix + "/" + name
                self._validate_name(relative)
                info = os.stat(name, dir_fd=directory_fd, follow_symlinks=False)
                if self._manifest.get(relative) != self._identity(info):
                    raise CaptureRetentionError("owned evidence tree changed after collection")
                seen.add(relative)
                if stat.S_ISDIR(info.st_mode):
                    child = os.open(name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=directory_fd)
                    try:
                        self._checkpoint("verify-directory-opened")
                        if self._identity(os.fstat(child)) != self._identity(info):
                            raise CaptureRetentionError("owned directory changed before cleanup")
                        visit(child, relative)
                    finally:
                        self._close_one(child)
                elif not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
                    raise CaptureRetentionError("owned evidence tree contains a link or nonregular file")

        visit(self._root_fd, "")
        if seen != set(self._manifest):
            raise CaptureRetentionError("owned evidence tree entries changed after collection")

    def _remove_tree(self, directory_fd, prefix):
        names = self._directory_names(directory_fd, "owned cleanup enumeration", len(self._manifest))
        for name in names:
            self._check_budget("owned cleanup")
            relative = name if not prefix else prefix + "/" + name
            self._checkpoint("before-cleanup-entry")
            info = os.stat(name, dir_fd=directory_fd, follow_symlinks=False)
            if self._manifest.get(relative) != self._identity(info):
                raise CaptureRetentionError("owned entry changed during cleanup")
            if stat.S_ISDIR(info.st_mode):
                child = os.open(name, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=directory_fd)
                try:
                    self._checkpoint("cleanup-directory-opened")
                    if self._identity(os.fstat(child)) != self._identity(info):
                        raise CaptureRetentionError("owned directory changed during cleanup open")
                    self._remove_tree(child, relative)
                finally:
                    self._close_one(child)
                os.rmdir(name, dir_fd=directory_fd)
            elif stat.S_ISREG(info.st_mode) and info.st_nlink == 1:
                descriptor = os.open(
                    name,
                    os.O_RDONLY | os.O_NOFOLLOW | getattr(os, "O_NONBLOCK", 0),
                    dir_fd=directory_fd,
                )
                try:
                    self._checkpoint("cleanup-file-opened")
                    if self._identity(os.fstat(descriptor)) != self._identity(info):
                        raise CaptureRetentionError("owned file changed during cleanup")
                finally:
                    self._close_one(descriptor)
                os.unlink(name, dir_fd=directory_fd)
            else:
                raise CaptureRetentionError("owned cleanup refused a link or nonregular file")
            self._check_budget("owned cleanup")

    def _close_descriptors(self):
        first_error = None
        first_traceback = None
        for field in ("_root_fd", "_parent_fd"):
            descriptor = getattr(self, field)
            if descriptor >= 0:
                try:
                    self._close_one(descriptor)
                except BaseException as error:  # noqa: BLE001 - close the other owned descriptor and retain the first failure
                    if first_error is None:
                        first_error = error
                        first_traceback = error.__traceback__
                    else:
                        self.note_secondary(error)
                finally:
                    setattr(self, field, -1)
        if first_error is not None:
            raise first_error.with_traceback(first_traceback)

    def _hold(self, error):
        self._state = "HELD"
        self._failure = error
        self.note_secondary(error)
        try:
            self._close_descriptors()
        except BaseException as close_error:  # noqa: BLE001 - preserve the original lifecycle error over close cancellation
            self.note_secondary(close_error)

    def note_secondary(self, error):
        summary = type(error).__name__ + ": " + str(error)
        self._secondary = (*self._secondary, summary[:512])

    def _make_snapshot(self):
        if type(self._plan_raw) is not bytes or type(self._ledger_raw) is not bytes or self._ledger_count < 1:
            raise CaptureRetentionError("retention plan or invocation ledger is missing")
        items = []
        self._accounted_bytes = len(self.FORMAT.encode("ascii"))
        self._reserve_item("capture/plan.json", "plan", self._plan_raw, items)
        self._reserve_item("capture/invocation-ledger.json", "invocation_ledger", self._ledger_raw, items)
        for name, raw in self._returned_items:
            self._reserve_item(name, "returned_record", raw, items)
        self._verify_root()
        self._scan_directory(self._root_fd, "", items)
        physical = {
            item.relative_name: item.raw_bytes
            for item in items
            if item.role == "physical_file"
        }
        required_physical = {}
        for name, raw in self._returned_items:
            if name == "returned/observation.json":
                continue
            if name.startswith("returned/full-run/"):
                target = "physical/runs/full-run/" + name.removeprefix("returned/full-run/")
            elif name == "returned/checkpoint-137/resume-checkpoint.json":
                target = "physical/runs/checkpoint-137/resume-checkpoint.json"
            elif name.startswith("returned/resumed-run/"):
                target = "physical/runs/resumed-run/" + name.removeprefix("returned/resumed-run/")
            elif name == "returned/exact-asset-infer/inference-output.json":
                target = "physical/exact-asset-infer/inference-output.json"
            else:
                raise CaptureRetentionError("returned evidence name has no physical binding")
            required_physical[target] = raw
        if any(physical.get(name) != raw for name, raw in required_physical.items()):
            raise CaptureRetentionError("returned evidence differs from its physical file")
        return CaptureEvidenceV1(self.FORMAT, tuple(sorted(items, key=lambda item: item.relative_name)))

    def finish(self):
        if self._state == "CLOSED":
            return self._snapshot
        if self._state != "PREPARED":
            raise self._failure or CaptureRetentionError("owned evidence is already held")
        self._finish_active = True
        try:
            self._started = self._clock()
            self._check_budget("start")
            self._verify_root()
            snapshot = self._make_snapshot()
            self._snapshot = snapshot
            self._state = "SNAPSHOT_FROZEN"
            self._verify_root()
            self._verify_manifest()
            self._check_budget("before acknowledgment")
            acknowledgment = self._retainer(snapshot)
            self._check_budget("after acknowledgment")
            if acknowledgment is not True:
                raise CaptureRetentionError("retainer did not return exact True acknowledgment")
            self._state = "ACKNOWLEDGED"
            self._verify_root()
            self._verify_manifest()
            self._remove_tree(self._root_fd, "")
            self._verify_root()
            root_descriptor = self._root_fd
            self._root_fd = -1
            self._close_one(root_descriptor)
            os.rmdir(self._root_name, dir_fd=self._parent_fd)
            self._check_budget("after cleanup")
            self._state = "CLOSED"
            self._close_descriptors()
            return snapshot
        except BaseException as error:
            self._hold(error)
            raise
        finally:
            self._finish_active = False

    def close(self):
        if self._state == "CLOSED":
            return
        if self._state == "HELD":
            raise self._failure or CaptureRetentionError("owned evidence is held")
        raise CaptureRetentionError("owned evidence cannot close before acknowledgment")

    def discard_unexposed_empty_root(self, primary_error):
        """Remove only an unexposed, verified empty staging root.

        A source-binding failure can happen after the owner prepared its root
        but before a plan or producer capture exists. That rollback has a
        narrower authority than acknowledged evidence cleanup.
        """
        if (self._state != "PREPARED" or self._plan_raw is not None
                or self._ledger_raw is not None or self._returned_items):
            self.note_secondary(CaptureRetentionError("unexposed root rollback precondition failed"))
            self._close_descriptors()
            return
        self._failure = primary_error
        try:
            self._verify_root()
            names = self._directory_names(self._root_fd, "unexposed rollback", 1)
            if names != ["runs"]:
                raise CaptureRetentionError("unexposed rollback root is not empty staging")
            runs_info = os.stat("runs", dir_fd=self._root_fd, follow_symlinks=False)
            if not stat.S_ISDIR(runs_info.st_mode):
                raise CaptureRetentionError("unexposed rollback refused non-directory runs")
            runs_fd = os.open("runs", os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=self._root_fd)
            try:
                if self._directory_names(runs_fd, "unexposed rollback runs", 0):
                    raise CaptureRetentionError("unexposed rollback runs directory is not empty")
                if self._identity(os.fstat(runs_fd)) != self._identity(runs_info):
                    raise CaptureRetentionError("unexposed rollback runs directory changed")
            finally:
                os.close(runs_fd)
            os.rmdir("runs", dir_fd=self._root_fd)
            self._verify_root()
            current_root = os.stat(self._root_name, dir_fd=self._parent_fd, follow_symlinks=False)
            if (current_root.st_dev, current_root.st_ino) != self._root_identity:
                raise CaptureRetentionError("unexposed rollback root identity changed")
            root_descriptor = self._root_fd
            self._root_fd = -1
            self._close_one(root_descriptor)
            os.rmdir(self._root_name, dir_fd=self._parent_fd)
            self._state = "CLOSED"
        except BaseException as cleanup_error:  # noqa: BLE001 - source drift remains the primary error
            self.note_secondary(cleanup_error)
        finally:
            try:
                self._close_descriptors()
            except BaseException as close_error:  # noqa: BLE001 - preserve source drift
                self.note_secondary(close_error)


def _run_local_check_and_retain(plan_raw, capture, outer_check=run_local_producer_output_check):
    """Run the outer oracle once, then acknowledge once, preserving its error."""
    owner = capture.evidence_owner
    try:
        admitted = outer_check(plan_raw, capture=capture)
    finally:
        primary = sys.exc_info()
        if primary[0] is not None:
            if isinstance(primary[1], Exception):
                # Finish after an ordinary oracle error, then preserve it even
                # if retention or cleanup raises a secondary exception.
                try:
                    owner.finish()
                finally:
                    raise primary[1].with_traceback(primary[2])
            # Process interruption is not a completed oracle outcome, so it
            # leaves the prepared root held with no partial acknowledgment.
            owner._hold(primary[1])
            raise primary[1].with_traceback(primary[2])
    owner.finish()
    return admitted

def actual_controller(
    profile=None,
    artifact_reference=None,
    *,
    source_revision=None,
    probe_observer=None,
    context_provider_factory=None,
    context_identity_observer=None,
    source_root=None,
    context_source_files=None,
    case_factory=None,
    git_observer=None,
    mutate_full_run_update=False,
    evidence_retainer=None,
    precleanup_witness=None,
    corrupt_returned_observation=False,
):
    revision = source_revision
    if revision is None:
        revision = os.environ.get("NN59_LOCAL_SOURCE_REVISION")
    if revision is None:
        raise AssertionError("controller must supply exact local source revision")
    if profile is not None:
        return installed_controller(
            profile,
            artifact_reference,
            source_revision=revision,
            probe_observer=probe_observer,
            git_observer=git_observer,
        )
    selected_root = Path(source_root if source_root is not None else ROOT)
    bound_head, bound_tree, bound, observer, bound_root_id = _bind_current_sources(
        selected_root, revision, git_observer
    )
    bound_by_path = {record.path: record for record in bound}
    context_source_rows = [
        {"path": path, "sha256": bound_by_path[path].sha256}
        for path in sorted(CONTEXT_SOURCE_PATHS)
    ]
    sources = [
        {"path": record.path, "sha256": record.sha256}
        for record in bound
        if record.role in {"context", "test"}
    ]
    sources.sort(key=lambda row: row["path"])
    origins = [
        {"test_id": test_id, "path": path, "sha256": bound_by_path[path].sha256}
        for test_id, path in TEST_SOURCE_ROWS
    ]
    input_rows = [
        {"name": record.name, "bytes": len(record.raw), "sha256": record.sha256}
        for record in bound if record.role == "input"
    ]
    input_rows.sort(key=lambda row: row["name"])
    package_rows = cli_tests._package_inventory()
    full_context = {
        "format": "NN59-context-v1",
        "run_id": "full-run",
        "source_revision": revision,
        "source_files": context_source_rows,
        "runtime": f"Python {sys.version_info.major}.{sys.version_info.minor}.{sys.version_info.micro}",
        "packages": package_rows,
        "platform": f"{sys.platform}-{cli_tests.platform.machine()}",
    }
    owner = _OwnedCaptureEvidence(evidence_retainer) if evidence_retainer is not None else None
    make_case = case_factory or (lambda: cli_tests.PublicLifecycleCliTests(TESTS[0].split(".")[-1]))
    case = make_case()
    if owner is None:
        try:
            case.setUp()
        except BaseException:
            case.doCleanups()
            raise
        cleanup = case.doCleanups
        case.doCleanups = lambda: None
    else:
        case.root = owner.root
        case.run_root = case.root / "runs"
        case.run_root.mkdir()
        case.physical_invocations = []
        cleanup = owner.close
    case.setUp = lambda: None
    case.tearDown = lambda: None
    contexts = {}

    def real_context(run_id):
        document = {**full_context, "run_id": run_id}
        raw = compact_bytes(document).decode("utf-8")
        contexts[run_id] = raw
        return raw

    if context_identity_observer is not None:
        case.context_identity_observer = context_identity_observer
    provider = real_context if context_provider_factory is None else context_provider_factory(real_context)
    case.bind_context_provider(provider, revision)
    commands = [
        ["train", "--run-root", str(case.run_root), "--context-json", real_context("full-run")],
        ["train", "--run-root", str(case.run_root), "--context-json", real_context("checkpoint-137"), "--checkpoint-at", "137"],
        ["train", "--run-root", str(case.run_root), "--context-json", real_context("prefix-137"), "--checkpoint-at", "137"],
        ["resume", "--run-root", str(case.run_root), "--source-run-id", "checkpoint-137", "--context-json", real_context("resumed-run")],
        ["infer", "--bundle-root", str(case.run_root / "full-run"), "--input-file", str(case.run_root / "full-run/inference-input.json"),
         "--output-root", str(case.root / "exact-asset-infer"), "--expected-inventory-sha256", "<inventory-sha256>"],
    ]
    names = ("full", "checkpoint", "prefix", "resume", "infer")
    plan = {
        "format": "NN59-local-output-plan-v1",
        "mode": "LOCAL_DEVELOPMENT",
        "source_revision": revision,
        "source_files": sources,
        "tool": {"name": "python", "version": ".".join(map(str, sys.version_info[:3])),
                 "abi": sys.implementation.cache_tag, "platform": sys.platform, "sha256": sha(Path(sys.executable).read_bytes())},
        "context": full_context,
        "inputs": input_rows,
        "test_origins": origins,
        "commands": [{"command_id": name, "argv": argv, "cwd_id": "nn59-root"} for name, argv in zip(names, commands, strict=True)],
    }
    try:
        if _root_identity(selected_root) != bound_root_id or observer.current_commit_tree() != (bound_head, bound_tree):
            raise SourceBindingError("source binding commit, tree, or repository changed before plan exposure")
    except BaseException as source_error:
        if owner is None:
            cleanup()
        else:
            owner.discard_unexposed_empty_root(source_error)
        raise
    if owner is not None:
        owner.set_plan(compact_bytes(plan))
    invocations = []

    def emit_precleanup_witness(result=None):
        if precleanup_witness is None or not invocations:
            return
        invocation = invocations[0]
        asset_name = "runs/full-run/vm-state.json"
        asset = case.root / asset_name
        raw_asset = asset.read_bytes()
        physical = []
        for path in sorted(case.root.rglob("*")):
            relative = path.relative_to(case.root).as_posix()
            info = path.lstat()
            if stat.S_ISREG(info.st_mode) and info.st_nlink == 1:
                raw = path.read_bytes()
                physical.append((relative, "regular", len(raw), sha(raw)))
            else:
                physical.append((relative, "nonregular", stat.S_IFMT(info.st_mode), info.st_nlink))
        failure_test_id = ""
        fraction_oracle_failure = False
        if result is not None:
            failure_test_id = (
                result.failures[0][0].id()
                if result.failures
                else result.errors[0][0].id()
                if result.errors
                else "test did not run exactly once"
            )
            failure_text = result.failures[0][1] if result.failures else ""
            fraction_oracle_failure = (
                failure_test_id.endswith("test_train_resume_and_offline_inference_match_independent_oracles")
                and "assertAlmostEqual" in failure_text
            )
        ledger_row = (
            ("command_id", "full"),
            ("returncode", invocation["returncode"]),
            ("step_count", len(invocation["steps"])),
            ("compile_count", len(invocation["compilations"])),
            ("forward_count", len(invocation["forwards"])),
        )
        precleanup_witness(
            (
                ("ledger_row", ledger_row),
                ("ledger_sha256", sha(compact_bytes(invocations))),
                ("asset_name", asset_name),
                ("asset_bytes", len(raw_asset)),
                ("asset_sha256", sha(raw_asset)),
                ("completed_child_return_codes", tuple(row["returncode"] for row in invocations)),
                ("physical_manifest", tuple(physical)),
                ("failure_test_id", failure_test_id),
                ("fraction_oracle_failure", fraction_oracle_failure),
            )
        )

    invoke = case._invoke

    def observe(argv, **options):
        if mutate_full_run_update and argv == commands[0]:
            options = {**options, "mutate_first_update": True}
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
            result = _OriginalFailureResult() if owner is not None else unittest.TestResult()
            case.run(result)
            if result.testsRun != 1 or result.errors or result.failures:
                emit_precleanup_witness(result)
                if owner is not None and result.first_exc_info is not None:
                    _, exception, traceback = result.first_exc_info
                    raise exception.with_traceback(traceback)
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
            if corrupt_returned_observation:
                output = (output[0] + b" ", *output[1:])
            if owner is not None:
                owner.set_returned(output)
            emit_precleanup_witness()
            captured.append(output)
            return output
        finally:
            if owner is None:
                cleanup()
            else:
                owner.set_ledger(invocations)

    capture.close = cleanup
    capture.evidence_retainer = evidence_retainer
    capture.evidence_owner = owner
    return plan, capture, captured


def installed_input_snapshot(profile):
    """Return ordered input identities from one bounded read per binding."""
    rows = sorted(
        zip(
            ("dataset.jsonl", "run-config.json", "graph.json"),
            profile.inputs,
            strict=True,
        ),
        key=lambda row: row[0],
    )
    snapshot = []
    for name, path in rows:
        raw, _mode = _read_bound_file(path.parent, path.name, 4096)
        snapshot.append({"name": name, "bytes": len(raw), "sha256": sha(raw)})
    return snapshot


def installed_controller(
    profile,
    artifact_reference,
    *,
    source_revision=None,
    probe_observer=None,
    case_factory=None,
    context_provider=None,
    source_identity_provider=None,
    git_observer=None,
    source_reader=None,
):
    """Observe final physical records and reuse all three existing oracle bodies.

    Artifact references name external byte qualification, not core ZIP checks.
    The independently selected profile/bindings exist before callback execution.
    """
    revision = source_revision
    if revision is None:
        revision = os.environ.get("NN59_LOCAL_SOURCE_REVISION")
    if type(revision) is not str or not revision or profile.source_revision != revision:
        raise ValueError("installed profile source revision differs from runner revision")
    git_metadata_observer = _GitSourceObserver(ROOT, time.monotonic() + 8.0) if git_observer is None else git_observer
    initial_git_pair = _validate_current_revision_tree(revision, git_metadata_observer)
    source_roles = _source_content_roles()
    source_paths = tuple(row[2] for row in source_roles)
    if len(source_roles) != 17 or len(set(source_paths)) != 17:
        raise SourceBindingError("source binding fixed source-only selection is invalid")
    source_hashes = {row.path: row.sha256 for row in _bind_selected_source_rows(ROOT, initial_git_pair[1], source_roles, git_metadata_observer, source_reader)}
    input_snapshot = installed_input_snapshot(profile)
    probe = _probe_selected_interpreter if probe_observer is None else probe_observer
    runtime = probe(profile.executable, profile.cwd)
    runtime_label = "Python " + runtime["version"]
    if runtime_label != profile.runtime:
        raise ValueError("selected executable runtime does not match profile expectation")
    if (runtime["version"], runtime["abi"], runtime["platform"]) != (
            "3.13.17", "cpython-313", "linux"):
        raise ValueError("selected executable runtime does not match installed profile pin")
    if installed_input_snapshot(profile) != input_snapshot:
        raise ValueError("selected inputs changed during runtime probe")
    profile = cli_tests.InstalledCliProfile(
        Path(runtime["path"]), profile.cwd, profile.inputs,
        profile.source_revision, runtime_label, profile.captures,
    )
    make_case = cli_tests.PublicLifecycleCliTests if case_factory is None else case_factory
    case = make_case(TESTS[0].split(".")[-1])
    cleanup = case.doCleanups
    try:
        case.execution_profile = profile
        case.setUp()
        case.doCleanups = lambda: None
        case.setUp = lambda: None
        original_teardown = case.tearDown
        case.tearDown = lambda: None
        make_context = (lambda run_id: cli_tests._context(run_id, profile)) if context_provider is None else context_provider
        def parse_provider_context(raw, expected_run_id, label):
            if type(raw) is not str:
                raise ValueError(f"{label} context provider must return text")
            if len(raw) > 4096:
                raise ValueError("installed context exceeds 4096-byte context limit")
            encoded = raw.encode("utf-8")
            if len(encoded) > 4096:
                raise ValueError("installed context exceeds 4096-byte context limit")
            document = json.loads(raw)
            if type(document) is not dict:
                raise ValueError(f"{label} context must be a JSON object")
            if raw != compact_bytes(document).decode("utf-8"):
                raise ValueError(f"{label} context must use canonical compact JSON")
            if document.get("run_id") != expected_run_id:
                raise ValueError(f"{label} context run_id mismatch")
            return document

        context = parse_provider_context(make_context("full-run"), "full-run", "installed full-run")
        if context.get("source_revision") != revision:
            raise ValueError("installed full-run context source_revision mismatch")
        paths = (TEST_PATH, INSTRUMENT_PATH, CONTROLLER_PATH)
        origin_specs = [(test, TEST_PATH) for test in TESTS] + [("nn59-instrumented-cli", INSTRUMENT_PATH), ("nn59-local-output-controller", CONTROLLER_PATH)]
        def real_source_identities(selected_context, selected_paths, selected_origins):
            expected_context = [{"path": p, "sha256": source_hashes[p]} for p in sorted(CONTEXT_SOURCE_PATHS)]
            if selected_context.get("source_files") != expected_context:
                raise SourceBindingError("source context inventory differs from selected tree")
            selected_sources = sorted(selected_context["source_files"] + [
                {"path": path, "sha256": source_hashes[path]}
                for path in selected_paths
            ], key=lambda row: row["path"])
            selected_origin_rows = [
                {"test_id": test, "path": path, "sha256": source_hashes[path]}
                for test, path in selected_origins
            ]
            return selected_sources, selected_origin_rows
        source_provider = real_source_identities if source_identity_provider is None else source_identity_provider
        sources, origins = source_provider(context, paths, origin_specs)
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
            context_raw = make_context(run_id)
            command_context = parse_provider_context(context_raw, run_id, "installed command")
            expected_context = dict(context)
            expected_context["run_id"] = run_id
            if compact_bytes(command_context) != compact_bytes(expected_context):
                raise ValueError("installed command context differs from admitted full-run context")
            args += ["--context-json", context_raw]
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
                    "context": context, "inputs": input_snapshot,
                    "test_origins": origins, "commands": commands, "installed": installed}
        if installed_input_snapshot(profile) != input_snapshot:
            raise ValueError("selected inputs changed before installed plan handoff")
        handoff_git_metadata_observer = _GitSourceObserver(ROOT, time.monotonic() + 8.0) if git_observer is None else git_observer
        handoff_git_pair = _validate_current_revision_tree(revision, handoff_git_metadata_observer)
        if handoff_git_pair != initial_git_pair:
            raise SourceBindingError("source binding commit/tree changed before installed plan handoff")
        _bind_selected_source_rows(ROOT, handoff_git_pair[1], source_roles, handoff_git_metadata_observer, source_reader)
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
    except BaseException as handoff_error:
        try:
            cleanup()
        except BaseException as cleanup_error:  # noqa: BLE001 - preserve the original controller failure
            handoff_error.add_note(f"owned-case cleanup also failed: {type(cleanup_error).__name__}")
        raise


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

def _inert_source_binding(revision, tree=None):
    roles = tuple(("context", "", p, 262144) for p in CONTEXT_SOURCE_PATHS) + tuple(
        ("test", test_id, p, 262144) for test_id, p in TEST_SOURCE_ROWS)
    tree = "b" * len(revision) if tree is None else tree
    rows = {p: (f"synthetic-source-{i}:{p}".encode(), "100644") for i, (_r, _n, p, _l) in enumerate(roles)}
    entries = {p: (_git_blob_id(raw, len(revision)), mode) for p, (raw, mode) in rows.items()}
    class Observer:
        def current_commit_tree(self): return revision, tree
        def selected_tree_entries(self, selected_tree, paths):
            if selected_tree != tree or tuple(paths) != tuple(rows): raise AssertionError("synthetic selection changed")
            return {p: entries[p] for p in paths}
    def read(_root, path, limit):
        if path not in rows or limit != 262144: raise AssertionError("unselected synthetic source read")
        return rows[path]
    return Observer(), read, tuple(rows)


class InstalledPostProbeInputGateTests(unittest.TestCase):
    """Test the post-probe gate before case setup or ROOT-backed plan reads."""

    def _profile(self, root):
        inputs = tuple(root / name for name in ("dataset.jsonl", "run-config.json", "graph.json"))
        for path, contents in zip(inputs, (b"opaque dataset\n", b"opaque config\n", b"opaque graph\n"), strict=True):
            path.write_bytes(contents)
        return cli_tests.InstalledCliProfile(
            root / "python",
            root / "cwd",
            inputs,
            "a" * 40,
            "Python 3.13.17",
            root / "captures",
        )

    @staticmethod
    def _runtime(_executable, _cwd):
        return {
            "version": "3.13.17",
            "abi": "cpython-313",
            "platform": "linux",
            "path": "/opaque/python",
            "sha256": "b" * 64,
            "purelib": "/opaque/site-packages",
        }

    def test_changed_selected_bytes_after_probe_do_not_reach_case_factory(self):
        with tempfile.TemporaryDirectory(dir="/dev/shm", prefix="nn59-return-input-") as temporary:
            profile = self._profile(Path(temporary))
            source_binding = _inert_source_binding(profile.source_revision)
            factory_calls = []

            def probe(_executable, _cwd):
                profile.inputs[0].write_bytes(b"opaque changed\n")
                return self._runtime(_executable, _cwd)

            def case_factory(name):
                factory_calls.append(name)
                raise RuntimeError("case factory reached")

            with self.assertRaisesRegex(ValueError, "selected inputs changed during runtime probe"):
                installed_controller(
                    profile,
                    {},
                    source_revision=profile.source_revision,
                    probe_observer=probe,
                    case_factory=case_factory,
                    git_observer=source_binding[0], source_reader=source_binding[1],
                )
            self.assertEqual(factory_calls, [])

    def test_unchanged_selected_bytes_reach_case_factory_once(self):
        with tempfile.TemporaryDirectory(dir="/dev/shm", prefix="nn59-return-input-") as temporary:
            profile = self._profile(Path(temporary))
            source_binding = _inert_source_binding(profile.source_revision)
            factory_calls = []

            def case_factory(name):
                factory_calls.append(name)
                raise RuntimeError("opaque case boundary reached")

            with self.assertRaisesRegex(RuntimeError, "opaque case boundary reached"):
                installed_controller(
                    profile,
                    {},
                    source_revision=profile.source_revision,
                    probe_observer=self._runtime,
                    case_factory=case_factory,
                    git_observer=source_binding[0], source_reader=source_binding[1],
                )
            self.assertEqual(factory_calls, [TESTS[0].split(".")[-1]])



class InstalledFinalInputHandoffTests(unittest.TestCase):
    """Only synthetic selected inputs and an injected inert owned case are used."""

    def _run_controller(self, drift_during_plan, observed, read_failure=False, injected_failure=None, cleanup_failure=False):
        with tempfile.TemporaryDirectory(dir="/dev/shm", prefix="nn59-red-ccbade58-") as temporary:
            root = Path(temporary)
            inputs = tuple(root / name for name in ("dataset.jsonl", "run-config.json", "graph.json"))
            for path, raw in zip(inputs, (b"dataset", b"config", b"graph"), strict=True):
                path.write_bytes(raw)
            profile = cli_tests.InstalledCliProfile(
                root / "python", root / "cwd", inputs, "a" * 40,
                "Python 3.13.17", root / "captures",
            )
            source_binding = _inert_source_binding(profile.source_revision)
            calls = []
            owned_root = root / "owned-case"

            class InertOwnedCase:
                def __init__(self):
                    self.root = owned_root
                    self.run_root = self.root / "runs"
                    self.execution_profile = None

                def setUp(self):
                    self.root.mkdir()
                    calls.append("setup")
                    if injected_failure == "setup":
                        observed["primary"] = RuntimeError("synthetic partial setup failure")
                        raise observed["primary"]
                    self.run_root.mkdir()

                def doCleanups(self):
                    calls.append("cleanup")
                    import shutil
                    shutil.rmtree(self.root)
                    if cleanup_failure:
                        raise RuntimeError("synthetic secondary cleanup failure")

                def tearDown(self):
                    calls.append("teardown")

            def runtime(_executable, _cwd):
                return {"version": "3.13.17", "abi": "cpython-313", "platform": "linux",
                        "path": str(root / "python"), "sha256": "b" * 64,
                        "purelib": str(root / "site-packages")}

            def context(run_id):
                return compact_bytes({"format": "NN59-context-v1", "run_id": run_id,
                    "source_revision": profile.source_revision, "source_files": []}).decode()

            def source_identities(_context, _paths, _origins):
                if injected_failure == "plan":
                    observed["primary"] = RuntimeError("synthetic plan assembly failure")
                    raise observed["primary"]
                if read_failure:
                    inputs[1].unlink()
                elif drift_during_plan:
                    inputs[0].write_bytes(b"dataset!")
                return ([{"path": "synthetic-source.py", "sha256": "c" * 64}],
                        [{"test_id": "synthetic-test", "path": "synthetic-test.py", "sha256": "d" * 64}])

            try:
                result = installed_controller(
                    profile,
                    {"artifact_manifest_sha256": "e" * 64, "qualification_sha256": "f" * 64},
                    source_revision=profile.source_revision,
                    probe_observer=runtime,
                    case_factory=lambda _name: InertOwnedCase(),
                    context_provider=context,
                    source_identity_provider=source_identities,
                    git_observer=source_binding[0], source_reader=source_binding[1],
                )
                observed["returned"] = True
                observed["capture_callable"] = callable(result[1])
            finally:
                observed["cleanup_calls"] = list(calls)
                observed["owned_root_exists"] = owned_root.exists()

    def test_changed_selected_input_during_plan_assembly_refuses_and_cleans_once(self):
        observed = {}
        with self.assertRaisesRegex(ValueError, "selected inputs changed before installed plan handoff"):
            self._run_controller(True, observed)
        self.assertEqual(observed["cleanup_calls"], ["setup", "cleanup"])
        self.assertFalse(observed["owned_root_exists"])

    def test_final_selected_input_read_failure_refuses_and_cleans_once(self):
        observed = {}
        with self.assertRaisesRegex(SourceBindingError, "selected file read failed"):
            self._run_controller(False, observed, read_failure=True)
        self.assertEqual(observed["cleanup_calls"], ["setup", "cleanup"])
        self.assertFalse(observed["owned_root_exists"])

    def test_pre_return_plan_assembly_failure_cleans_owned_case_once(self):
        observed = {}
        with self.assertRaisesRegex(RuntimeError, "synthetic plan assembly failure") as raised:
            self._run_controller(False, observed, injected_failure="plan")
        self.assertIs(raised.exception, observed["primary"])
        self.assertEqual(observed["cleanup_calls"], ["setup", "cleanup"])
        self.assertFalse(observed["owned_root_exists"])
        self.assertNotIn("returned", observed)

    def test_partial_setup_failure_cleans_owned_case_once(self):
        observed = {}
        with self.assertRaisesRegex(RuntimeError, "synthetic partial setup failure") as raised:
            self._run_controller(False, observed, injected_failure="setup")
        self.assertIs(raised.exception, observed["primary"])
        self.assertEqual(observed["cleanup_calls"], ["setup", "cleanup"])
        self.assertFalse(observed["owned_root_exists"])
        self.assertNotIn("returned", observed)

    def test_cleanup_failure_keeps_original_plan_exception(self):
        observed = {}
        with self.assertRaisesRegex(RuntimeError, "synthetic plan assembly failure") as raised:
            self._run_controller(False, observed, injected_failure="plan", cleanup_failure=True)
        self.assertIs(raised.exception, observed["primary"])
        self.assertEqual(observed["cleanup_calls"], ["setup", "cleanup"])
        self.assertFalse(observed["owned_root_exists"])
        self.assertEqual(raised.exception.__notes__, ["owned-case cleanup also failed: RuntimeError"])

    def test_matching_selected_inputs_handoff_without_cleanup(self):
        observed = {}
        self._run_controller(False, observed)
        self.assertTrue(observed["returned"])
        self.assertTrue(observed["capture_callable"])
        self.assertEqual(observed["cleanup_calls"], ["setup"])
        self.assertTrue(observed["owned_root_exists"])


class InstalledReturnedRevisionTreeTests(unittest.TestCase):
    """Require a matching current Git pair immediately before handoff."""

    def _invoke(self, scenario, observed):
        with tempfile.TemporaryDirectory(dir="/dev/shm", prefix="nn59-return-tree-9b3cbb17-") as temporary:
            root = Path(temporary)
            inputs = tuple(root / name for name in ("dataset.jsonl", "run-config.json", "graph.json"))
            for path, raw in zip(inputs, (b"synthetic dataset", b"synthetic config", b"synthetic graph"), strict=True):
                path.write_bytes(raw)
            profile = cli_tests.InstalledCliProfile(
                root / "opaque-python", root, inputs, "a" * 40,
                "Python 3.13.17", root / "captures",
            )
            source_binding = _inert_source_binding(profile.source_revision, "b" * 40)
            events = []
            case_calls = []
            owned_root = root / "owned-case"

            class InertOwnedCase:
                def __init__(self):
                    self.root = owned_root
                    self.run_root = self.root / "runs"
                    self.execution_profile = None

                def setUp(self):
                    self.root.mkdir()
                    self.run_root.mkdir()
                    case_calls.append("setup")

                def doCleanups(self):
                    import shutil
                    case_calls.append("cleanup")
                    shutil.rmtree(self.root)

                def tearDown(self):
                    case_calls.append("teardown")

            class InertObserver:
                def __init__(self):
                    self.calls = 0

                def selected_tree_entries(self, tree, paths):
                    return source_binding[0].selected_tree_entries(tree, paths)

                def current_commit_tree(self):
                    self.calls += 1
                    events.append("metadata")
                    if self.calls == 1 or scenario == "stable":
                        return ("a" * 40, "b" * 40)
                    if scenario == "late_head":
                        return ("f" * 40, "b" * 40)
                    if scenario == "late_tree":
                        return ("a" * 40, "c" * 40)
                    if scenario == "late_malformed":
                        return ("a" * 40, "c" * 39)
                    if scenario == "late_refusal":
                        raise SourceBindingError("synthetic late metadata refusal")
                    raise AssertionError("unknown synthetic observer scenario")

            def runtime(_executable, _cwd):
                events.append("probe")
                return {"version": "3.13.17", "abi": "cpython-313", "platform": "linux",
                        "path": str(root / "opaque-python"), "sha256": "b" * 64,
                        "purelib": str(root / "opaque-site")}

            def context_provider(run_id):
                return compact_bytes({"format": "NN59-context-v1", "run_id": run_id,
                    "source_revision": profile.source_revision, "source_files": []}).decode("utf-8")

            def source_identities(_context, _paths, _origins):
                return ([{"path": "synthetic-source.py", "sha256": "c" * 64}],
                        [{"test_id": "synthetic-test", "path": "synthetic-test.py", "sha256": "d" * 64}])

            try:
                result = installed_controller(
                    profile,
                    {"artifact_manifest_sha256": "e" * 64, "qualification_sha256": "f" * 64},
                    source_revision=profile.source_revision,
                    probe_observer=runtime,
                    case_factory=lambda _name: InertOwnedCase(),
                    context_provider=context_provider,
                    source_identity_provider=source_identities,
                    git_observer=InertObserver(), source_reader=source_binding[1],
                )
                observed["returned"] = True
                observed["capture_callable"] = callable(result[1])
            finally:
                observed["events"] = list(events)
                observed["metadata_calls"] = events.count("metadata")
                observed["case_calls"] = list(case_calls)
                observed["owned_root_exists"] = owned_root.exists()

    def test_matching_pair_hands_off_without_cleaning_owned_case(self):
        observed = {}
        self._invoke("stable", observed)
        self.assertTrue(observed["returned"])
        self.assertTrue(observed["capture_callable"])
        self.assertEqual(observed["events"][:2], ["metadata", "probe"])
        self.assertGreaterEqual(observed["metadata_calls"], 1)
        self.assertEqual(observed["case_calls"], ["setup"])
        self.assertTrue(observed["owned_root_exists"])

    def test_late_metadata_drift_malformed_and_refusal_clean_before_handoff(self):
        cases = (
            ("late_head", "revision does not match current HEAD"),
            ("late_tree", "commit/tree changed before installed plan handoff"),
            ("late_malformed", "invalid commit/tree pair"),
            ("late_refusal", "synthetic late metadata refusal"),
        )
        for scenario, marker in cases:
            observed = {}
            with self.subTest(scenario=scenario), self.assertRaisesRegex(SourceBindingError, marker):
                self._invoke(scenario, observed)
            self.assertNotIn("returned", observed)
            self.assertEqual(observed["events"], ["metadata", "probe", "metadata"])
            self.assertEqual(observed["metadata_calls"], 2)
            self.assertEqual(observed["case_calls"], ["setup", "cleanup"])
            self.assertFalse(observed["owned_root_exists"])


class InstalledPreProbeRevisionTreeTests(unittest.TestCase):
    """Require only a fake canonical Git metadata pair before inert probe."""

    def _invoke(self, pair, create_inputs, observed):
        with tempfile.TemporaryDirectory(dir="/dev/shm", prefix="nn59-preprobe-9da46ede-") as temporary:
            root = Path(temporary)
            inputs = tuple(root / name for name in ("dataset.jsonl", "run-config.json", "graph.json"))
            if create_inputs:
                for path, raw in zip(inputs, (b"synthetic dataset", b"synthetic config", b"synthetic graph"), strict=True):
                    path.write_bytes(raw)
            profile = cli_tests.InstalledCliProfile(
                root / "opaque-python", root, inputs, "a" * 40,
                "Python 3.13.17", root / "captures",
            )
            source_binding = _inert_source_binding(profile.source_revision, pair[1] if len(pair) == 2 else "b" * 40)
            events = []

            class InertObserver:
                def selected_tree_entries(self, tree, paths):
                    return source_binding[0].selected_tree_entries(tree, paths)

                def current_commit_tree(self):
                    events.append("metadata")
                    return pair

            def probe(_executable, _cwd):
                events.append("probe")
                return {"version": "3.13.17", "abi": "cpython-313", "platform": "linux",
                        "path": str(root / "opaque-python"), "sha256": "b" * 64,
                        "purelib": str(root / "opaque-site")}

            def case_factory(_name):
                events.append("case")
                raise RuntimeError("synthetic case boundary")

            try:
                installed_controller(
                    profile,
                    {"artifact_manifest_sha256": "c" * 64, "qualification_sha256": "d" * 64},
                    source_revision=profile.source_revision,
                    probe_observer=probe,
                    case_factory=case_factory,
                    git_observer=InertObserver(), source_reader=source_binding[1],
                )
            finally:
                observed["events"] = list(events)
                observed["metadata_calls"] = events.count("metadata")
                observed["probe_calls"] = events.count("probe")

    def test_valid_pair_reaches_inert_probe_once_after_metadata(self):
        observed = {}
        with self.assertRaisesRegex(RuntimeError, "synthetic case boundary"):
            self._invoke(("a" * 40, "b" * 40), True, observed)
        self.assertEqual(observed["events"], ["metadata", "probe", "case"])
        self.assertEqual(observed["metadata_calls"], 1)
        self.assertEqual(observed["probe_calls"], 1)

    def test_stale_head_refuses_before_input_read_or_probe(self):
        observed = {}
        with self.assertRaisesRegex(SourceBindingError, "revision does not match current HEAD"):
            self._invoke(("f" * 40, "b" * 40), True, observed)
        self.assertEqual(observed["events"], ["metadata"])
        self.assertEqual(observed["metadata_calls"], 1)
        self.assertEqual(observed["probe_calls"], 0)

    def test_malformed_tree_refuses_before_input_read_or_probe(self):
        observed = {}
        with self.assertRaisesRegex(SourceBindingError, "invalid commit/tree pair"):
            self._invoke(("a" * 40, "b" * 39), True, observed)
        self.assertEqual(observed["events"], ["metadata"])
        self.assertEqual(observed["metadata_calls"], 1)
        self.assertEqual(observed["probe_calls"], 0)


class InstalledCommandContextBindingTests(unittest.TestCase):
    """Validate only provider contexts and temporary ordinary input bindings."""

    def _invoke(self, scenario, observed):
        with tempfile.TemporaryDirectory(dir="/dev/shm", prefix="nn59-context-7efab902-") as temporary:
            root = Path(temporary)
            inputs = tuple(root / name for name in ("dataset.jsonl", "run-config.json", "graph.json"))
            for path, raw in zip(inputs, (b"synthetic dataset", b"synthetic config", b"synthetic graph"), strict=True):
                path.write_bytes(raw)
            profile = cli_tests.InstalledCliProfile(
                root / "opaque-python", root, inputs, "a" * 40,
                "Python 3.13.17", root / "captures",
            )
            calls = []
            owned_root = root / "owned-case"
            base = {
                "format": "NN59-context-v1",
                "run_id": "",
                "source_revision": profile.source_revision,
                "source_files": [{"path": "synthetic-source.py", "sha256": "b" * 64}],
                "runtime": "Python 3.13.17",
                "packages": [{"name": "synthetic-package", "version": "1.0"}],
                "platform": "linux-synthetic",
            }
            source_binding = _inert_source_binding(profile.source_revision)
            provider_rows = []
            if scenario == "limit_edge":
                longest_context = {**base, "run_id": "checkpoint-137"}
                longest_raw = json.dumps(longest_context, separators=(",", ":"), ensure_ascii=True, allow_nan=False)
                base["platform"] += "x" * (4096 - len(longest_raw.encode("utf-8")))

            class InertOwnedCase:
                def __init__(self):
                    self.root = owned_root
                    self.run_root = self.root / "runs"
                    self.execution_profile = None

                def setUp(self):
                    self.root.mkdir()
                    self.run_root.mkdir()
                    calls.append("setup")

                def doCleanups(self):
                    calls.append("cleanup")
                    import shutil
                    shutil.rmtree(self.root)

                def tearDown(self):
                    calls.append("teardown")

            def runtime(_executable, _cwd):
                return {"version": "3.13.17", "abi": "cpython-313", "platform": "linux",
                        "path": str(root / "opaque-python"), "sha256": "c" * 64,
                        "purelib": str(root / "opaque-site")}

            def context_provider(run_id):
                document = {**base, "run_id": run_id}
                is_initial = not provider_rows
                if scenario == "initial_wrong_run_id" and is_initial:
                    document["run_id"] = "wrong-full-run"
                elif scenario == "initial_wrong_revision" and is_initial:
                    document["source_revision"] = "f" * 40
                elif run_id == "resumed-run" and scenario.startswith("late_"):
                    field_values = {
                        "late_revision": ("source_revision", "f" * 40),
                        "late_source_inventory": ("source_files", [{"path": "other.py", "sha256": "d" * 64}]),
                        "late_runtime": ("runtime", "Python 3.13.18"),
                        "late_packages": ("packages", [{"name": "synthetic-package", "version": "2.0"}]),
                        "late_platform": ("platform", "linux-other"),
                    }
                    if scenario == "late_wrong_run_id":
                        document["run_id"] = "prefix-137"
                    elif scenario not in {"late_reordered", "late_noncompact"}:
                        field, value = field_values[scenario]
                        document[field] = value
                serialized = dict(reversed(list(document.items()))) if scenario == "late_reordered" and run_id == "resumed-run" else document
                raw = json.dumps(serialized, separators=(",", ":"), ensure_ascii=True, allow_nan=False)
                if run_id == "prefix-137" and scenario == "over_limit":
                    document["platform"] += "x" * (4097 - len(raw.encode("utf-8")))
                    raw = json.dumps(document, separators=(",", ":"), ensure_ascii=True, allow_nan=False)
                if run_id == "resumed-run" and scenario == "late_noncompact":
                    raw += " "
                provider_rows.append((run_id, raw))
                return raw

            def source_identities(_context, _paths, _origins):
                return ([{"path": "synthetic-controller-source.py", "sha256": "e" * 64}], [])

            try:
                result = installed_controller(
                    profile,
                    {"artifact_manifest_sha256": "1" * 64, "qualification_sha256": "2" * 64},
                    source_revision=profile.source_revision,
                    probe_observer=runtime,
                    case_factory=lambda _name: InertOwnedCase(),
                    context_provider=context_provider,
                    source_identity_provider=source_identities,
                    git_observer=source_binding[0], source_reader=source_binding[1],
                )
                observed["returned"] = True
                observed["plan"] = result[0]
                observed["capture_callable"] = callable(result[1])
                observed["capture_close_callable"] = callable(result[1].close)
            finally:
                observed["case_calls"] = list(calls)
                observed["owned_root_exists"] = owned_root.exists()
                observed["provider_rows"] = list(provider_rows)

    def test_valid_compact_contexts_preserve_exact_argv_raw_and_order(self):
        for scenario in ("stable", "limit_edge"):
            observed = {}
            with self.subTest(scenario=scenario):
                self._invoke(scenario, observed)
                self.assertTrue(observed["returned"])
                self.assertTrue(observed["capture_callable"])
                self.assertTrue(observed["capture_close_callable"])
                self.assertEqual(observed["case_calls"], ["setup"])
                self.assertTrue(observed["owned_root_exists"])
                rows = observed["provider_rows"]
                self.assertEqual([row[0] for row in rows], ["full-run", "full-run", "checkpoint-137", "prefix-137", "resumed-run"])
                command_rows = observed["plan"]["commands"][:4]
                for command, (run_id, raw) in zip(command_rows, rows[1:], strict=True):
                    flag_index = command["argv"].index("--context-json")
                    self.assertEqual(command["argv"][flag_index + 1], raw)
                    expected = dict(observed["plan"]["context"])
                    expected["run_id"] = run_id
                    self.assertEqual(json.loads(raw), expected)
                    self.assertEqual(command["argv"][flag_index:flag_index + 2], ["--context-json", raw])
                if scenario == "limit_edge":
                    self.assertEqual(len(rows[2][1].encode("utf-8")), 4096)
                    self.assertEqual(json.loads(rows[2][1])["run_id"], "checkpoint-137")
                    self.assertLessEqual(len(rows[3][1].encode("utf-8")), 4096)

    def test_initial_run_id_and_revision_refuse_before_handoff(self):
        cases = (("initial_wrong_run_id", "full-run context run_id"),
                 ("initial_wrong_revision", "full-run context source_revision"))
        for scenario, marker in cases:
            observed = {}
            with self.subTest(scenario=scenario), self.assertRaisesRegex(ValueError, marker):
                self._invoke(scenario, observed)
            self.assertNotIn("returned", observed)
            self.assertEqual(observed["case_calls"], ["setup", "cleanup"])
            self.assertFalse(observed["owned_root_exists"])

    def test_late_command_context_drift_and_limit_refuse_before_handoff(self):
        cases = (
            ("late_revision", "differs from admitted full-run context"),
            ("late_source_inventory", "differs from admitted full-run context"),
            ("late_runtime", "differs from admitted full-run context"),
            ("late_packages", "differs from admitted full-run context"),
            ("late_platform", "differs from admitted full-run context"),
            ("late_wrong_run_id", "run_id mismatch"),
            ("late_reordered", "differs from admitted full-run context"),
            ("late_noncompact", "canonical compact JSON"),
            ("over_limit", "4096-byte context limit"),
        )
        for scenario, marker in cases:
            observed = {}
            with self.subTest(scenario=scenario), self.assertRaisesRegex(ValueError, marker):
                self._invoke(scenario, observed)
            self.assertNotIn("returned", observed)
            self.assertEqual(observed["case_calls"], ["setup", "cleanup"])
            self.assertFalse(observed["owned_root_exists"])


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

    def test_failed_full_run_has_precleanup_witness_and_retained_snapshot(self):
        if not self.live_capture:
            self.skipTest("fresh source output capture requires the POSIX pinned-directory adapter")

        witnesses = []
        retained = []

        def retain(snapshot):
            retained.append(snapshot)
            return True

        plan, callback, _ = actual_controller(
            mutate_full_run_update=True,
            evidence_retainer=retain,
            precleanup_witness=witnesses.append,
        )
        self.assertIs(callback.evidence_retainer, retain)
        with self.assertRaises(AssertionError):
            _run_local_check_and_retain(compact_bytes(plan), callback)

        self.assertEqual(len(witnesses), 1)
        witness = dict(witnesses[0])
        ledger_row = dict(witness["ledger_row"])
        self.assertEqual(ledger_row["command_id"], "full")
        self.assertEqual(ledger_row["returncode"], 0)
        self.assertEqual(ledger_row["step_count"], 400)
        self.assertTrue(witness["completed_child_return_codes"])
        self.assertTrue(all(type(code) is int for code in witness["completed_child_return_codes"]))
        self.assertTrue(all(code == 0 for code in witness["completed_child_return_codes"]))
        self.assertTrue(witness["failure_test_id"].endswith("test_train_resume_and_offline_inference_match_independent_oracles"))
        self.assertIs(witness["fraction_oracle_failure"], True)
        self.assertEqual(witness["asset_name"], "runs/full-run/vm-state.json")
        self.assertGreater(witness["asset_bytes"], 0)
        self.assertRegex(witness["asset_sha256"], r"^[0-9a-f]{64}$")

        # This is the intended pre-fix failure: the actual Fraction oracle and
        # physical-output witness succeeded, but old cleanup delivered no data.
        self.assertEqual(len(retained), 1, "the failed capture must acknowledge exactly one frozen evidence snapshot")
        snapshot = retained[0]
        self.assertEqual(snapshot.format, "NN59-capture-evidence-v1")
        self.assertIs(type(snapshot.items), tuple)
        items = {item.relative_name: item for item in snapshot.items}
        asset_item = items["physical/runs/full-run/vm-state.json"]
        ledger_item = items["capture/invocation-ledger.json"]
        self.assertEqual(asset_item.role, "physical_file")
        self.assertEqual(len(asset_item.raw_bytes), witness["asset_bytes"])
        self.assertEqual(sha(asset_item.raw_bytes), witness["asset_sha256"])
        self.assertEqual(ledger_item.role, "invocation_ledger")
        self.assertEqual(sha(ledger_item.raw_bytes), witness["ledger_sha256"])

    def test_success_and_outer_checker_failure_retain_exact_snapshot_once(self):
        if not self.live_capture:
            self.skipTest("fresh source output capture requires the POSIX pinned-directory adapter")

        for corrupt in (False, True):
            with self.subTest(corrupt_returned_observation=corrupt):
                witnesses = []
                retained = []

                def retain(snapshot, retained=retained):
                    retained.append(snapshot)
                    return True

                plan, callback, returned = actual_controller(
                    evidence_retainer=retain,
                    precleanup_witness=witnesses.append,
                    corrupt_returned_observation=corrupt,
                )
                if corrupt:
                    with self.assertRaises(ValueError):
                        _run_local_check_and_retain(compact_bytes(plan), callback)
                else:
                    admission = json.loads(_run_local_check_and_retain(compact_bytes(plan), callback))
                    self.assertEqual(admission["status"], "LOCAL_DEVELOPMENT")
                    self.assertIs(admission["publishable"], False)
                self.assertEqual(len(witnesses), 1)
                self.assertEqual(len(returned), 1)
                self.assertEqual(len(retained), 1)
                snapshot = retained[0]
                names = tuple(item.relative_name for item in snapshot.items)
                self.assertEqual(names, tuple(sorted(names)))
                self.assertEqual(len(names), len(set(names)))
                witness = dict(witnesses[0])
                physical_names = {
                    "physical/" + row[0]
                    for row in witness["physical_manifest"]
                    if row[1] == "regular"
                }
                _, full_files, _, resumed_files, _ = returned[0]
                returned_names = {
                    "returned/observation.json",
                    *("returned/full-run/" + name for name in full_files),
                    "returned/checkpoint-137/resume-checkpoint.json",
                    *("returned/resumed-run/" + name for name in resumed_files),
                    "returned/exact-asset-infer/inference-output.json",
                }
                expected = {
                    "capture/plan.json",
                    "capture/invocation-ledger.json",
                    *physical_names,
                    *returned_names,
                }
                self.assertEqual(set(names), expected)
                item_map = {item.relative_name: item for item in snapshot.items}
                self.assertFalse(hasattr(snapshot, "root"))
                expected_ledger = json.loads(item_map["capture/invocation-ledger.json"].raw_bytes)
                self.assertTrue(expected_ledger)
                for row in expected_ledger:
                    self.assertEqual(
                        set(row),
                        {"argv", "returncode", "stdout", "stderr", "steps", "compilations", "forwards"},
                    )
                for relative, kind, byte_count, digest in witness["physical_manifest"]:
                    if kind != "regular":
                        continue
                    item = item_map["physical/" + relative]
                    self.assertEqual(len(item.raw_bytes), byte_count)
                    self.assertEqual(sha(item.raw_bytes), digest)
                output = returned[0]
                exact_returned = {
                    "returned/observation.json": output[0],
                    **{"returned/full-run/" + name: raw for name, raw in output[1].items()},
                    "returned/checkpoint-137/resume-checkpoint.json": output[2],
                    **{"returned/resumed-run/" + name: raw for name, raw in output[3].items()},
                    "returned/exact-asset-infer/inference-output.json": output[4],
                }
                for name, raw in exact_returned.items():
                    self.assertEqual(item_map[name].raw_bytes, raw)
                asset_name = "physical/runs/full-run/vm-state.json"
                observed_asset = next(
                    row for row in witness["physical_manifest"] if row[0] == "runs/full-run/vm-state.json"
                )
                self.assertEqual(len(item_map[asset_name].raw_bytes), observed_asset[2])
                self.assertEqual(item_map[asset_name].sha256, observed_asset[3])
                if corrupt:
                    self.assertTrue(item_map["returned/observation.json"].raw_bytes.endswith(b" "))
                self.assertFalse(callback.evidence_owner.root.exists())
                callback.close()
                self.assertEqual(len(retained), 1)

    def test_fraction_oracle_exception_stays_primary_when_retainer_throws(self):
        if not self.live_capture:
            self.skipTest("fresh source output capture requires the POSIX pinned-directory adapter")

        witnesses = []
        attempted = []

        def broken_retainer(snapshot):
            attempted.append(snapshot)
            raise RuntimeError("retainer refused the snapshot")

        plan, callback, _ = actual_controller(
            mutate_full_run_update=True,
            evidence_retainer=broken_retainer,
            precleanup_witness=witnesses.append,
        )
        with self.assertRaises(AssertionError) as failure:
            _run_local_check_and_retain(compact_bytes(plan), callback)
        self.assertEqual(len(witnesses), 1)
        self.assertIs(dict(witnesses[0])["fraction_oracle_failure"], True)
        self.assertEqual(dict(dict(witnesses[0])["ledger_row"])["returncode"], 0)
        self.assertEqual(len(attempted), 1)
        self.assertEqual(callback.evidence_owner._state, "HELD")
        self.assertTrue(callback.evidence_owner.root.is_dir())
        self.assertEqual(len(callback.evidence_owner._secondary), 1)
        self.assertIn("retainer refused", callback.evidence_owner._secondary[0])
        self.assertIsInstance(failure.exception, AssertionError)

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


class OwnedEvidenceRetentionControlsTests(unittest.TestCase):
    @staticmethod
    def _owner(retainer, *, clock=time.monotonic, max_bytes=_OwnedCaptureEvidence.MAX_BYTES, max_entries=_OwnedCaptureEvidence.MAX_ENTRIES, checkpoint=None):
        owner = _OwnedCaptureEvidence(
            retainer,
            clock=clock,
            max_bytes=max_bytes,
            max_entries=max_entries,
            checkpoint=checkpoint,
        )
        owner.set_plan(b"plan")
        owner.set_ledger([{"command_id": "full", "returncode": 0}])
        return owner

    @staticmethod
    def _required_bytes(plan, ledger, physical, physical_name="physical/payload.bin"):
        format_bytes = len(_OwnedCaptureEvidence.FORMAT.encode("ascii"))
        rows = (
            ("capture/plan.json", "plan", plan),
            ("capture/invocation-ledger.json", "invocation_ledger", ledger),
            (physical_name, "physical_file", physical),
        )
        return format_bytes + sum(
            len(raw) + len(name.encode("utf-8")) + len(role.encode("ascii")) + len(str(len(raw))) + 64
            for name, role, raw in rows
        )

    def test_unexposed_rollback_refuses_nonempty_staging_and_keeps_primary(self):
        retained = []
        owner = _OwnedCaptureEvidence(lambda snapshot: retained.append(snapshot) or True)
        runs = owner.root / "runs"
        runs.mkdir()
        sentinel = runs / "foreign-sentinel"
        sentinel.write_bytes(b"preserve")
        primary = SourceBindingError("source drift primary control")

        owner.discard_unexposed_empty_root(primary)

        self.assertTrue(sentinel.exists())
        self.assertIs(owner._failure, primary)
        self.assertEqual(retained, [])
        self.assertEqual((owner._root_fd, owner._parent_fd), (-1, -1))
        self.assertTrue(any(item.startswith("CaptureRetentionError:") for item in owner._secondary))

        planned = _OwnedCaptureEvidence(lambda snapshot: retained.append(snapshot) or True)
        planned.set_plan(b"private plan")
        planned_root = planned.root
        planned.discard_unexposed_empty_root(primary)
        self.assertTrue(planned_root.exists())
        self.assertEqual((planned._root_fd, planned._parent_fd), (-1, -1))
        self.assertTrue(any("precondition failed" in item for item in planned._secondary))

        ledger_owned = _OwnedCaptureEvidence(lambda snapshot: retained.append(snapshot) or True)
        ledger_owned.set_ledger([])
        ledger_root = ledger_owned.root
        ledger_owned.discard_unexposed_empty_root(primary)
        self.assertTrue(ledger_root.exists())
        self.assertEqual((ledger_owned._root_fd, ledger_owned._parent_fd), (-1, -1))

    def test_unexposed_rollback_preserves_unexpected_root_and_runs_entries(self):
        primary = SourceBindingError("source drift primary control")

        extra = _OwnedCaptureEvidence(lambda _snapshot: self.fail("rollback must not retain"))
        extra_root = extra.root
        (extra_root / "foreign-sentinel").write_bytes(b"keep root member")
        extra.discard_unexposed_empty_root(primary)
        self.assertEqual((extra_root / "foreign-sentinel").read_bytes(), b"keep root member")
        self.assertFalse((extra_root / "runs").exists())
        self.assertEqual((extra._root_fd, extra._parent_fd), (-1, -1))

        non_directory = _OwnedCaptureEvidence(lambda _snapshot: self.fail("rollback must not retain"))
        non_directory_root = non_directory.root
        (non_directory_root / "runs").write_bytes(b"preserve non-directory")
        non_directory.discard_unexposed_empty_root(primary)
        self.assertEqual((non_directory_root / "runs").read_bytes(), b"preserve non-directory")
        self.assertEqual((non_directory._root_fd, non_directory._parent_fd), (-1, -1))

    def test_unexposed_rollback_root_replacement_is_secondary_and_preserved(self):
        primary = SourceBindingError("source drift primary control")

        class SwapAfterStagingRemoval(_OwnedCaptureEvidence):
            def __init__(self):
                self.verify_count = 0
                super().__init__(lambda _snapshot: self.fail("rollback must not retain"))
                self.moved_root = None

            def _verify_root(self):
                super()._verify_root()
                self.verify_count += 1
                if self.verify_count == 3:
                    self.moved_root = self.root.with_name(self.root.name + "-pinned-original")
                    self.root.rename(self.moved_root)
                    self.root.mkdir()
                    (self.root / "foreign-sentinel").write_bytes(b"replacement")

        owner = SwapAfterStagingRemoval()
        root = owner.root
        owner.run_staging = root / "runs"
        owner.run_staging.mkdir()
        owner.discard_unexposed_empty_root(primary)
        self.assertIs(owner._failure, primary)
        self.assertEqual((owner._root_fd, owner._parent_fd), (-1, -1))
        self.assertEqual((root / "foreign-sentinel").read_bytes(), b"replacement")
        self.assertTrue(owner.moved_root.is_dir())
        self.assertTrue(any("root identity changed" in item for item in owner._secondary))

    def test_unexposed_rollback_descriptor_failure_keeps_source_error(self):
        owner = _OwnedCaptureEvidence(lambda _snapshot: self.fail("rollback must not retain"))
        root = owner.root
        (root / "runs").mkdir()
        os.close(owner._root_fd)
        os.close(owner._parent_fd)
        primary = SourceBindingError("source drift primary control")

        owner.discard_unexposed_empty_root(primary)

        self.assertIs(owner._failure, primary)
        self.assertTrue((root / "runs").is_dir())
        self.assertEqual((owner._root_fd, owner._parent_fd), (-1, -1))
        self.assertTrue(any(item.startswith("OSError:") for item in owner._secondary))

    def test_exact_snapshot_and_repeat_close_are_data_only_and_idempotent(self):
        calls = []

        def retain(snapshot):
            calls.append(snapshot)
            return True

        owner = self._owner(retain)
        (owner.root / "runs" / "full-run").mkdir(parents=True)
        asset = owner.root / "runs" / "full-run" / "vm-state.json"
        asset.write_bytes(b"exact physical asset")
        (owner.root / "runs" / "checkpoint-137").mkdir(parents=True)
        (owner.root / "runs" / "checkpoint-137" / "resume-checkpoint.json").write_bytes(b"checkpoint")
        (owner.root / "runs" / "resumed-run").mkdir(parents=True)
        (owner.root / "runs" / "resumed-run" / "report.json").write_bytes(b"resumed")
        (owner.root / "exact-asset-infer").mkdir()
        (owner.root / "exact-asset-infer" / "inference-output.json").write_bytes(b"inference")
        (owner.root / "instrument-sidecar.json").write_bytes(b"sidecar")
        owner.set_returned(
            (
                b"observation",
                {"vm-state.json": b"exact physical asset"},
                b"checkpoint",
                {"report.json": b"resumed"},
                b"inference",
            )
        )
        snapshot = owner.finish()
        expected = {
            "capture/plan.json",
            "capture/invocation-ledger.json",
            "returned/observation.json",
            "returned/full-run/vm-state.json",
            "returned/checkpoint-137/resume-checkpoint.json",
            "returned/resumed-run/report.json",
            "returned/exact-asset-infer/inference-output.json",
            "physical/runs/full-run/vm-state.json",
            "physical/runs/checkpoint-137/resume-checkpoint.json",
            "physical/runs/resumed-run/report.json",
            "physical/exact-asset-infer/inference-output.json",
            "physical/instrument-sidecar.json",
        }
        names = tuple(item.relative_name for item in snapshot.items)
        self.assertEqual(set(names), expected)
        self.assertEqual(names, tuple(sorted(names)))
        self.assertEqual(len(names), len(set(names)))
        physical = next(item for item in snapshot.items if item.relative_name == "physical/runs/full-run/vm-state.json")
        self.assertEqual(physical.raw_bytes, b"exact physical asset")
        self.assertEqual(physical.byte_length, len(physical.raw_bytes))
        self.assertEqual(physical.sha256, sha(physical.raw_bytes))
        with self.assertRaises(FrozenInstanceError):
            snapshot.format = "mutable"
        with self.assertRaises(FrozenInstanceError):
            physical.raw_bytes = b"mutable"
        self.assertFalse(hasattr(snapshot, "root"))
        self.assertFalse(hasattr(snapshot, "path"))
        self.assertFalse(hasattr(snapshot, "fd"))
        self.assertIs(calls[0], snapshot)
        self.assertIs(owner.finish(), snapshot)
        owner.close()
        owner.close()
        self.assertEqual(len(calls), 1)
        self.assertFalse(owner.root.exists())

    def test_bad_acknowledgments_hold_root_without_retry_or_finalizer_cleanup(self):
        for mode in ("false", "integer", "none", "raise"):
            with self.subTest(mode=mode):
                calls = []

                def retain(snapshot, calls=calls, mode=mode):
                    calls.append(snapshot)
                    if mode == "false":
                        return False
                    if mode == "integer":
                        return 1
                    if mode == "raise":
                        raise RuntimeError("retainer unavailable")
                    return None

                owner = self._owner(retain)
                held_path = owner.root
                (held_path / "payload.bin").write_bytes(b"held")
                error_type = RuntimeError if mode == "raise" else CaptureRetentionError
                with self.assertRaises(error_type):
                    owner.finish()
                self.assertTrue(held_path.is_dir())
                self.assertEqual(len(calls), 1)
                with self.assertRaises(error_type):
                    owner.finish()
                with self.assertRaises(error_type):
                    owner.close()
                del owner
                gc.collect()
                self.assertTrue(held_path.is_dir())
                self.assertEqual(len(calls), 1)

    def test_changed_root_links_nonregular_and_malformed_name_hold_without_ack(self):
        for mode in (
            "replacement",
            "symlink",
            "hardlink",
            "fifo",
            "malformed",
            "missing-returned",
            "mismatched-returned",
        ):
            with self.subTest(mode=mode):
                calls = []
                owner = self._owner(lambda snapshot, calls=calls: calls.append(snapshot) or True)
                (owner.root / "payload.bin").write_bytes(b"owned")
                held_path = owner.root
                replacement_marker = None
                if mode == "replacement":
                    original = held_path.with_name(held_path.name + "-original")
                    held_path.rename(original)
                    held_path.mkdir()
                    replacement_marker = held_path / "foreign.txt"
                    replacement_marker.write_bytes(b"foreign")
                elif mode == "symlink":
                    os.symlink("/dev/null", held_path / "link")
                elif mode == "hardlink":
                    os.link(held_path / "payload.bin", held_path / "alias.bin")
                elif mode == "fifo":
                    os.mkfifo(held_path / "pipe")
                elif mode == "malformed":
                    owner.set_returned((b"obs", {"../escape": b"bad"}, b"checkpoint", {}, b"infer"))
                else:
                    full_run = held_path / "runs" / "full-run"
                    full_run.mkdir(parents=True)
                    if mode == "mismatched-returned":
                        (full_run / "vm-state.json").write_bytes(b"different")
                    owner.set_returned((b"obs", {"vm-state.json": b"expected"}, b"checkpoint", {}, b"infer"))
                with self.assertRaises(CaptureRetentionError):
                    owner.finish()
                self.assertEqual(calls, [])
                self.assertTrue(held_path.exists())
                if replacement_marker is not None:
                    self.assertEqual(replacement_marker.read_bytes(), b"foreign")

        invalid_names = (
            "",
            "../escape",
            "nested//empty",
            "nested/./dot",
            "nested\\windows",
            "bad\x00name",
            "é" * 513,
            "x" * 256,
            "\udcff",
            "/absolute",
            "/".join(["part"] * 17),
        )
        for invalid_name in invalid_names:
            with self.subTest(invalid_relative_name=invalid_name[:24]):
                calls = []
                owner = self._owner(lambda snapshot, calls=calls: calls.append(snapshot) or True)
                owner.set_returned((b"obs", {invalid_name: b"bad"}, b"checkpoint", {}, b"infer"))
                with self.assertRaises(CaptureRetentionError):
                    owner.finish()
                self.assertEqual(calls, [])
                self.assertTrue(owner.root.is_dir())

    def test_narrow_byte_entry_and_elapsed_boundaries_are_exact(self):
        plan = b"plan"
        ledger = compact_bytes([{"command_id": "full", "returncode": 0}])
        payload = b"asset"
        byte_limit = self._required_bytes(plan, ledger, payload)

        def exact_owner(max_bytes, max_entries, clock=time.monotonic):
            calls = []
            owner = self._owner(lambda snapshot: calls.append(snapshot) or True, clock=clock, max_bytes=max_bytes, max_entries=max_entries)
            (owner.root / "payload.bin").write_bytes(payload)
            return owner, calls

        exact, exact_calls = exact_owner(byte_limit, 3)
        exact.finish()
        self.assertEqual(len(exact_calls), 1)
        over_bytes, over_byte_calls = exact_owner(byte_limit - 1, 3)
        with self.assertRaises(CaptureRetentionError):
            over_bytes.finish()
        self.assertEqual(over_byte_calls, [])
        self.assertTrue(over_bytes.root.is_dir())
        over_entries, over_entry_calls = exact_owner(byte_limit, 2)
        with self.assertRaises(CaptureRetentionError):
            over_entries.finish()
        self.assertEqual(over_entry_calls, [])
        self.assertTrue(over_entries.root.is_dir())
        nested_byte_limit = self._required_bytes(
            plan, ledger, payload, "physical/nested/payload.bin"
        )
        directory_calls = []
        directory_owner = self._owner(
            lambda snapshot: directory_calls.append(snapshot) or True,
            max_bytes=nested_byte_limit,
            max_entries=4,
        )
        (directory_owner.root / "nested").mkdir()
        (directory_owner.root / "nested" / "payload.bin").write_bytes(payload)
        directory_owner.finish()
        self.assertEqual(len(directory_calls), 1)
        over_directory_calls = []
        over_directory = self._owner(
            lambda snapshot: over_directory_calls.append(snapshot) or True,
            max_bytes=nested_byte_limit,
            max_entries=3,
        )
        (over_directory.root / "nested").mkdir()
        (over_directory.root / "nested" / "payload.bin").write_bytes(payload)
        with self.assertRaises(CaptureRetentionError):
            over_directory.finish()
        self.assertEqual(over_directory_calls, [])
        self.assertTrue(over_directory.root.is_dir())

        class BoundaryClock:
            def __init__(self, final_value):
                self.calls = 0
                self.final_value = final_value

            def __call__(self):
                self.calls += 1
                return self.final_value if self.calls >= 16 else 0.0

        exact_clock = BoundaryClock(10.0)
        exact_time, exact_time_calls = exact_owner(byte_limit, 3, exact_clock)
        exact_time.finish()
        self.assertEqual(len(exact_time_calls), 1)
        self.assertFalse(exact_time.root.exists())
        late_clock = BoundaryClock(10.001)
        late_cleanup, late_calls = exact_owner(byte_limit, 3, late_clock)
        with self.assertRaisesRegex(CaptureRetentionError, "after cleanup"):
            late_cleanup.finish()
        self.assertEqual(len(late_calls), 1)
        self.assertIsNotNone(late_cleanup._snapshot)
        self.assertFalse(late_cleanup.root.exists())
        with self.assertRaises(CaptureRetentionError):
            late_cleanup.finish()
        self.assertEqual(len(late_calls), 1)

    def test_tree_change_after_ack_holds_snapshot_and_skips_cleanup_retry(self):
        for mode in ("addition", "deletion", "replacement"):
            with self.subTest(mode=mode):
                calls = []
                holder = {}

                def mutate_owned_root(snapshot, calls=calls, holder=holder, mode=mode):
                    calls.append(snapshot)
                    root = holder["owner"].root
                    if mode == "addition":
                        (root / "late-file").write_bytes(b"late")
                    elif mode == "deletion":
                        (root / "payload.bin").unlink()
                    else:
                        original = root.with_name(root.name + "-original")
                        root.rename(original)
                        root.mkdir()
                        (root / "foreign.txt").write_bytes(b"foreign")
                        holder["original"] = original
                    return True

                owner = self._owner(mutate_owned_root)
                holder["owner"] = owner
                (owner.root / "payload.bin").write_bytes(b"owned")
                expected_error = "identity changed" if mode == "replacement" else "changed after collection"
                if mode == "deletion":
                    expected_error = "entries changed"
                with self.assertRaisesRegex(CaptureRetentionError, expected_error):
                    owner.finish()
                self.assertEqual(len(calls), 1)
                self.assertEqual(owner._state, "HELD")
                if mode == "addition":
                    self.assertTrue(owner.root.is_dir())
                    self.assertEqual((owner.root / "late-file").read_bytes(), b"late")
                elif mode == "deletion":
                    self.assertTrue(owner.root.is_dir())
                    self.assertFalse((owner.root / "payload.bin").exists())
                else:
                    self.assertEqual((owner.root / "foreign.txt").read_bytes(), b"foreign")
                    self.assertEqual((holder["original"] / "payload.bin").read_bytes(), b"owned")
                with self.assertRaises(CaptureRetentionError):
                    owner.finish()
                self.assertEqual(len(calls), 1)

    def test_outer_process_interruption_holds_root_without_acknowledgment(self):
        calls = []
        owner = self._owner(lambda snapshot: calls.append(snapshot) or True)

        def capture(_raw):
            raise AssertionError("the interrupted oracle does not call capture")

        capture.evidence_owner = owner

        def interrupted_oracle(_raw, *, capture):
            raise KeyboardInterrupt("outer test interrupted")

        with self.assertRaisesRegex(KeyboardInterrupt, "outer test interrupted"):
            _run_local_check_and_retain(b"plan", capture, outer_check=interrupted_oracle)
        self.assertEqual(calls, [])
        self.assertEqual(owner._state, "HELD")
        self.assertIsInstance(owner._failure, KeyboardInterrupt)
        self.assertTrue(owner.root.is_dir())
        self.assertEqual(owner._root_fd, -1)
        self.assertEqual(owner._parent_fd, -1)

    def test_owner_argument_state_and_clock_guards_reject_bad_inputs(self):
        constructor_cases = (
            (lambda: _OwnedCaptureEvidence(None), TypeError),
            (lambda: _OwnedCaptureEvidence(lambda _snapshot: True, max_bytes=True), ValueError),
            (lambda: _OwnedCaptureEvidence(lambda _snapshot: True, max_entries=0), ValueError),
            (lambda: _OwnedCaptureEvidence(lambda _snapshot: True, clock=None), TypeError),
            (lambda: _OwnedCaptureEvidence(lambda _snapshot: True, checkpoint=False), TypeError),
        )
        for construct, error_type in constructor_cases:
            with self.subTest(constructor=error_type.__name__), self.assertRaises(error_type):
                construct()

        owner = self._owner(lambda _snapshot: True)
        owner._check_budget("before finish start")
        with self.assertRaises(CaptureRetentionError):
            owner.set_plan("not bytes")
        with self.assertRaises(CaptureRetentionError):
            owner.set_plan(b"second plan")
        with self.assertRaises(CaptureRetentionError):
            owner.set_ledger(({"command_id": "full"},))
        with self.assertRaises(CaptureRetentionError):
            owner.set_ledger([])
        owner._hold(CaptureRetentionError("unit control complete"))

        uninitialized = _OwnedCaptureEvidence(lambda _snapshot: True)
        uninitialized.set_plan(b"plan")
        with self.assertRaises(CaptureRetentionError):
            uninitialized.set_ledger(({"command_id": "full"},))
        uninitialized._hold(CaptureRetentionError("unit control complete"))

        missing_capture_records = _OwnedCaptureEvidence(lambda _snapshot: True)
        with self.assertRaisesRegex(CaptureRetentionError, "plan or invocation ledger is missing"):
            missing_capture_records.finish()
        self.assertEqual(missing_capture_records._state, "HELD")
        self.assertTrue(missing_capture_records.root.is_dir())

        malformed_returned = (
            "not a tuple",
            (b"one field",),
            (b"observation", [], b"checkpoint", {}, b"inference"),
            (b"observation", {}, b"checkpoint", [], b"inference"),
            ("observation is not bytes", {}, b"checkpoint", {}, b"inference"),
            (b"observation", {"vm-state.json": "not bytes"}, b"checkpoint", {}, b"inference"),
        )
        for returned in malformed_returned:
            with self.subTest(returned_type=type(returned).__name__):
                invalid = self._owner(lambda _snapshot: True)
                with self.assertRaises(CaptureRetentionError):
                    invalid.set_returned(returned)
                invalid._hold(CaptureRetentionError("unit control complete"))

        for clock_value in (True, float("nan"), "not time", -0.01, 10.001):
            with self.subTest(clock_value=repr(clock_value)):
                invalid_clock = self._owner(
                    lambda _snapshot: True,
                    clock=lambda clock_value=clock_value: clock_value,
                )
                invalid_clock._started = 0.0
                with self.assertRaises(CaptureRetentionError):
                    invalid_clock._check_budget("clock negative control")
                invalid_clock._hold(CaptureRetentionError("unit control complete"))

        unavailable = self._owner(lambda _snapshot: True)
        unavailable._close_descriptors()
        with self.assertRaisesRegex(CaptureRetentionError, "descriptors are unavailable"):
            unavailable._verify_root()
        unavailable._hold(CaptureRetentionError("unit control complete"))

        invalid_reservations = self._owner(lambda _snapshot: True)
        for role, raw in (("unknown", b"x"), ("plan", bytearray(b"x"))):
            with self.subTest(reservation_role=role, reservation_type=type(raw).__name__), self.assertRaises(CaptureRetentionError):
                invalid_reservations._reserve_item("capture/extra", role, raw, [])
        existing = EvidenceItemV1("capture/duplicate", "plan", b"x", 1, sha(b"x"))
        with self.assertRaisesRegex(CaptureRetentionError, "duplicate"):
            invalid_reservations._reserve_item("capture/duplicate", "plan", b"x", [existing])
        with self.assertRaisesRegex(CaptureRetentionError, "no visited entry"):
            invalid_reservations._reserve_item("physical/orphan", "physical_file", b"x", [])
        invalid_reservations._max_entries = 1
        with self.assertRaisesRegex(CaptureRetentionError, "entry and metadata"):
            invalid_reservations._reserve_item("capture/limited", "plan", b"x", [existing])
        invalid_reservations._max_entries = _OwnedCaptureEvidence.MAX_ENTRIES
        invalid_reservations._max_bytes = 1
        invalid_reservations._accounted_bytes = 1
        with self.assertRaisesRegex(CaptureRetentionError, "byte and metadata"):
            invalid_reservations._reserve_item("capture/large", "plan", b"x", [])
        invalid_reservations._hold(CaptureRetentionError("unit control complete"))

        unknown_record = self._owner(lambda _snapshot: True)
        unknown_record._returned_items = (("returned/unknown.json", b"x"),)
        with self.assertRaisesRegex(CaptureRetentionError, "no physical binding"):
            unknown_record.finish()
        self.assertEqual(unknown_record._state, "HELD")

        already_closed_fd = self._owner(lambda _snapshot: True)
        os.close(already_closed_fd._root_fd)
        with self.assertRaises(OSError):
            already_closed_fd._close_descriptors()
        self.assertEqual(already_closed_fd._root_fd, -1)
        self.assertEqual(already_closed_fd._parent_fd, -1)

        two_closed_fds = self._owner(lambda _snapshot: True)
        os.close(two_closed_fds._root_fd)
        os.close(two_closed_fds._parent_fd)
        with self.assertRaises(OSError):
            two_closed_fds._close_descriptors()
        self.assertEqual(two_closed_fds._root_fd, -1)
        self.assertEqual(two_closed_fds._parent_fd, -1)
        self.assertTrue(any(item.startswith("OSError:") for item in two_closed_fds._secondary))

        callback_and_os_close_error = RuntimeError("checkpoint failure beside a closed test FD")

        def fail_close_boundary(_phase):
            raise callback_and_os_close_error

        close_with_secondary = _OwnedCaptureEvidence(lambda _snapshot: True, checkpoint=fail_close_boundary)
        descriptor = close_with_secondary._root_fd
        os.close(descriptor)
        close_with_secondary._root_fd = -1
        close_with_secondary._finish_active = True
        with self.assertRaises(RuntimeError) as raised_close_with_secondary:
            close_with_secondary._close_one(descriptor)
        close_with_secondary._finish_active = False
        self.assertIs(raised_close_with_secondary.exception, callback_and_os_close_error)
        self.assertTrue(any(item.startswith("OSError:") for item in close_with_secondary._secondary))
        close_with_secondary._hold(CaptureRetentionError("close boundary control complete"))

        not_ready = self._owner(lambda _snapshot: True)
        with self.assertRaisesRegex(CaptureRetentionError, "cannot close before acknowledgment"):
            not_ready.close()
        not_ready._hold(CaptureRetentionError("unit control complete"))

    def test_bounded_reader_rejects_fifo_identity_and_capacity_controls(self):
        owner = self._owner(lambda _snapshot: True)
        regular = owner.root / "payload.bin"
        regular.write_bytes(b"old bytes")
        expected = regular.stat()
        regular.write_bytes(b"replacement with another size")
        with self.assertRaisesRegex(CaptureRetentionError, "identity or type changed"):
            owner._read_regular(owner._root_fd, "payload.bin", "payload.bin", expected)
        owner._hold(CaptureRetentionError("unit control complete"))

        oversized = self._owner(lambda _snapshot: True, max_bytes=1)
        (oversized.root / "large.bin").write_bytes(b"too large")
        expected = (oversized.root / "large.bin").stat()
        with self.assertRaisesRegex(CaptureRetentionError, "remaining byte budget"):
            oversized._read_regular(oversized._root_fd, "large.bin", "large.bin", expected)
        oversized._hold(CaptureRetentionError("unit control complete"))

        if hasattr(os, "mkfifo") and hasattr(os, "O_NOFOLLOW"):
            fifo_owner = self._owner(lambda _snapshot: True)
            fifo = fifo_owner.root / "stream"
            os.mkfifo(fifo)
            expected = fifo.lstat()
            with self.assertRaisesRegex(CaptureRetentionError, "identity or type changed"):
                fifo_owner._read_regular(fifo_owner._root_fd, "stream", "stream", expected)
            fifo_owner._hold(CaptureRetentionError("unit control complete"))

    def test_finish_checkpoint_absence_none_and_phase_only_contract(self):
        default_retained = []
        default_owner = self._owner(lambda snapshot: default_retained.append(snapshot) or True)
        (default_owner.root / "payload.bin").write_bytes(b"plain")
        default_owner.finish()
        self.assertEqual(len(default_retained), 1)

        calls = []
        retained = []

        def checkpoint(*arguments, **keywords):
            self.assertEqual(keywords, {})
            self.assertEqual(len(arguments), 1)
            self.assertIs(type(arguments[0]), str)
            calls.append(arguments[0])

        owner = self._owner(
            lambda snapshot: retained.append(snapshot) or True,
            checkpoint=checkpoint,
        )
        nested = owner.root / "nested"
        nested.mkdir()
        (nested / "payload.bin").write_bytes(b"phase evidence")
        owner.finish()
        self.assertEqual(len(retained), 1)
        self.assertTrue(calls)
        self.assertEqual(
            set(calls),
            {
                "scan-directory-opened",
                "scan-directory-finished",
                "verify-directory-opened",
                "file-opened",
                "file-read",
                "cleanup-directory-opened",
                "cleanup-file-opened",
                "before-descriptor-close",
                "before-cleanup-entry",
            },
        )

    def test_finish_checkpoint_interleavings_revalidate_owned_entries(self):
        pre_ack_cases = (
            ("scan-directory-opened", "scan-open"),
            ("scan-directory-finished", "scan-finished"),
            ("verify-directory-opened", "verify-open"),
            ("file-opened", "file-open"),
            ("file-read", "file-read"),
        )
        post_ack_cases = (
            ("cleanup-directory-opened", "cleanup-directory"),
            ("cleanup-file-opened", "cleanup-file"),
            ("before-cleanup-entry", "cleanup-entry"),
        )

        def mutate(root, mode):
            nested = root / "nested"
            payload = nested / "payload.bin"
            if mode in ("scan-open", "scan-finished", "verify-open", "cleanup-directory"):
                (nested / (mode + ".late")).write_bytes(b"directory changed")
            else:
                payload.write_bytes((mode + " changed").encode("ascii"))

        for phase, mode in (*pre_ack_cases, *post_ack_cases):
            with self.subTest(phase=phase):
                retained = []
                state = {"fired": False, "phases": []}
                owner_box = {}

                def checkpoint(actual_phase, *, phase=phase, mode=mode, state=state, owner_box=owner_box):
                    state["phases"].append(actual_phase)
                    if actual_phase == phase and not state["fired"]:
                        state["fired"] = True
                        mutate(owner_box["owner"].root, mode)

                owner = self._owner(
                    lambda snapshot, retained=retained: retained.append(snapshot) or True,
                    checkpoint=checkpoint,
                )
                owner_box["owner"] = owner
                nested = owner.root / "nested"
                nested.mkdir()
                (nested / "payload.bin").write_bytes(b"original")
                with self.assertRaises(CaptureRetentionError):
                    owner.finish()
                self.assertTrue(state["fired"])
                self.assertEqual(owner._state, "HELD")
                if (phase, mode) in post_ack_cases:
                    self.assertEqual(len(retained), 1)
                    self.assertIsNotNone(owner._snapshot)
                    physical = next(item for item in retained[0].items if item.role == "physical_file")
                    self.assertEqual(physical.raw_bytes, b"original")
                else:
                    self.assertEqual(retained, [])
                    if phase == "verify-directory-opened":
                        self.assertIsNotNone(owner._snapshot)
                    else:
                        self.assertIsNone(owner._snapshot)
                self.assertTrue(owner.root.exists())
                phase_count = len(state["phases"])
                with self.assertRaises(CaptureRetentionError):
                    owner.finish()
                self.assertEqual(len(state["phases"]), phase_count)
                self.assertEqual(len(retained), 1 if (phase, mode) in post_ack_cases else 0)

    def test_finish_checkpoint_error_and_budget_precedence(self):
        invalid_calls = []
        invalid = self._owner(
            lambda snapshot: invalid_calls.append(snapshot) or True,
            checkpoint=lambda _phase: False,
        )
        (invalid.root / "payload.bin").write_bytes(b"invalid return")
        with self.assertRaisesRegex(CaptureRetentionError, "checkpoint.*None"):
            invalid.finish()
        self.assertEqual(invalid_calls, [])
        self.assertEqual(invalid._state, "HELD")
        self.assertTrue(invalid.root.is_dir())

        pre_callback_calls = []
        pre_deadline = self._owner(
            lambda _snapshot: True,
            clock=lambda: 10.1,
            checkpoint=lambda phase: pre_callback_calls.append(phase),
        )
        pre_deadline._started = 0.0
        pre_deadline._finish_active = True
        with self.assertRaisesRegex(CaptureRetentionError, "before checkpoint"):
            pre_deadline._checkpoint("file-opened")
        pre_deadline._finish_active = False
        self.assertEqual(pre_callback_calls, [])
        pre_deadline._hold(CaptureRetentionError("checkpoint pre-deadline control complete"))

        standalone_error = RuntimeError("checkpoint failure without overrun")

        def standalone_checkpoint(phase):
            if phase == "file-opened":
                raise standalone_error

        standalone = self._owner(lambda _snapshot: True, checkpoint=standalone_checkpoint)
        (standalone.root / "nested").mkdir()
        (standalone.root / "nested" / "payload.bin").write_bytes(b"callback exception")
        with self.assertRaises(RuntimeError) as raised_standalone:
            standalone.finish()
        self.assertIs(raised_standalone.exception, standalone_error)
        self.assertTrue(standalone.root.is_dir())

        close_boundary_error = RuntimeError("synthetic close boundary without OS error")

        def close_boundary_checkpoint(phase):
            if phase == "before-descriptor-close":
                raise close_boundary_error

        close_boundary_retained = []
        close_boundary = self._owner(
            lambda snapshot: close_boundary_retained.append(snapshot) or True,
            checkpoint=close_boundary_checkpoint,
        )
        (close_boundary.root / "payload.bin").write_bytes(b"close succeeds after hook error")
        with self.assertRaises(RuntimeError) as raised_boundary:
            close_boundary.finish()
        self.assertIs(raised_boundary.exception, close_boundary_error)
        self.assertEqual(close_boundary_retained, [])
        self.assertEqual(close_boundary._root_fd, -1)
        self.assertTrue(close_boundary.root.is_dir())
        self.assertFalse(any(item.startswith("OSError:") for item in close_boundary._secondary))

        callback_error = RuntimeError("checkpoint callback failed")
        clock_state = {"value": 0.0}

        def clock():
            return clock_state["value"]

        def raising_checkpoint(phase):
            if phase == "file-opened":
                clock_state["value"] = 10.1
                raise callback_error

        raising = self._owner(lambda _snapshot: True, clock=clock, checkpoint=raising_checkpoint)
        (raising.root / "nested").mkdir()
        (raising.root / "nested" / "payload.bin").write_bytes(b"callback and overrun")
        with self.assertRaises(RuntimeError) as raised:
            raising.finish()
        self.assertIs(raised.exception, callback_error)
        self.assertEqual(raising._state, "HELD")
        self.assertTrue(any("10 second budget" in item for item in raising._secondary))

        late_state = {"value": 0.0}

        def late_clock():
            return late_state["value"]

        def late_invalid(phase):
            if phase == "file-opened":
                late_state["value"] = 10.1
                return False

        late = self._owner(lambda _snapshot: True, clock=late_clock, checkpoint=late_invalid)
        (late.root / "nested").mkdir()
        (late.root / "nested" / "payload.bin").write_bytes(b"overrun and bad return")
        with self.assertRaisesRegex(CaptureRetentionError, "10 second budget"):
            late.finish()
        self.assertEqual(late._state, "HELD")
        self.assertTrue(any("exact None" in item for item in late._secondary))

        none_state = {"value": 0.0}
        none_retained = []

        def none_clock():
            return none_state["value"]

        def late_none(phase):
            if phase == "file-opened":
                none_state["value"] = 10.1

        none_late = self._owner(
            lambda snapshot: none_retained.append(snapshot) or True,
            clock=none_clock,
            checkpoint=late_none,
        )
        (none_late.root / "nested").mkdir()
        (none_late.root / "nested" / "payload.bin").write_bytes(b"overrun with exact none")
        with self.assertRaisesRegex(CaptureRetentionError, "10 second budget"):
            none_late.finish()
        self.assertEqual(none_retained, [])
        self.assertTrue(none_late.root.is_dir())
        self.assertFalse(any("checkpoint must return exact None" in item for item in none_late._secondary))

        exact_state = {"value": 0.0}
        exact_retained = []

        def exact_clock():
            return exact_state["value"]

        def exact_checkpoint(phase):
            if phase == "file-opened":
                exact_state["value"] = 10.0

        exact = self._owner(
            lambda snapshot: exact_retained.append(snapshot) or True,
            clock=exact_clock,
            checkpoint=exact_checkpoint,
        )
        (exact.root / "payload.bin").write_bytes(b"exact callback deadline")
        exact_root = exact.root
        exact.finish()
        self.assertEqual(len(exact_retained), 1)
        self.assertFalse(exact_root.exists())

        close_calls = []
        acknowledged = []
        close_error = RuntimeError("synthetic close-boundary failure")
        after_ack_closes = {"count": 0}

        def close_checkpoint(phase):
            if phase == "before-descriptor-close" and acknowledged:
                after_ack_closes["count"] += 1
                if after_ack_closes["count"] == 2:
                    close_calls.append(phase)
                    raise close_error

        closing = self._owner(
            lambda snapshot: acknowledged.append(snapshot) or True,
            checkpoint=close_checkpoint,
        )
        (closing.root / "payload.bin").write_bytes(b"acknowledged before close")
        closed_root = closing.root
        with self.assertRaises(RuntimeError) as raised_close:
            closing.finish()
        self.assertIs(raised_close.exception, close_error)
        self.assertEqual(len(acknowledged), 1)
        self.assertEqual(close_calls, ["before-descriptor-close"])
        self.assertEqual(closing._root_fd, -1)
        self.assertEqual(closing._parent_fd, -1)
        self.assertTrue(closed_root.is_dir())
        self.assertEqual(tuple(closed_root.iterdir()), ())
        physical = next(item for item in acknowledged[0].items if item.role == "physical_file")
        self.assertEqual(physical.raw_bytes, b"acknowledged before close")

        close_state = {"retainer_refused": False, "fired": False}
        close_secondary_error = RuntimeError("synthetic close during hold")

        def close_multiple_descriptors(phase):
            if phase == "before-descriptor-close" and close_state["retainer_refused"] and not close_state["fired"]:
                close_state["fired"] = True
                raise close_secondary_error

        def refuse(snapshot):
            close_state["retainer_refused"] = True
            return False

        held_close = self._owner(refuse, checkpoint=close_multiple_descriptors)
        (held_close.root / "payload.bin").write_bytes(b"close aggregation")
        with self.assertRaisesRegex(CaptureRetentionError, "exact True"):
            held_close.finish()
        self.assertTrue(close_state["fired"])
        self.assertEqual(held_close._root_fd, -1)
        self.assertEqual(held_close._parent_fd, -1)
        self.assertTrue(held_close.root.is_dir())
        self.assertFalse(any(item.startswith("OSError:") for item in held_close._secondary))

        oracle_error = AssertionError("original oracle failure")
        secondary_error = RuntimeError("checkpoint after oracle failure")

        def secondary_checkpoint(phase):
            if phase == "file-opened":
                raise secondary_error

        primary_owner = self._owner(lambda _snapshot: True, checkpoint=secondary_checkpoint)
        (primary_owner.root / "nested").mkdir()
        (primary_owner.root / "nested" / "payload.bin").write_bytes(b"primary precedence")

        class Capture:
            pass

        capture = Capture()
        capture.evidence_owner = primary_owner

        def failed_outer_check(_raw, *, capture):
            self.assertIsInstance(capture, Capture)
            raise oracle_error

        with self.assertRaises(AssertionError) as raised_oracle:
            _run_local_check_and_retain(b"plan", capture, outer_check=failed_outer_check)
        self.assertIs(raised_oracle.exception, oracle_error)
        self.assertEqual(primary_owner._state, "HELD")
        self.assertTrue(primary_owner.root.is_dir())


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

    def test_controller_refuses_changed_plan_bytes_before_capture(self):
        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-plan-change-") as temporary:
            root, _environment, revision = self._owned_repo(temporary)
            case = self._OwnedCase(Path(temporary) / "plan-change-case")
            plan, capture, captured = actual_controller(
                source_revision=revision,
                source_root=root,
                case_factory=lambda: case,
            )
            with self.assertRaisesRegex(AssertionError, "controller command plan changed"):
                capture(b"changed plan bytes")
            self.assertEqual(captured, [])
            self.assertEqual(case.invoke_count, 0)
            capture.close()
            self.assertEqual(case.cleanup_count, 1)
            self.assertFalse(case.root.exists())
            self.assertEqual(plan["source_revision"], revision)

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

    def test_owned_child_wait_timeout_and_overall_deadline_are_reported_after_cleanup(self):
        class EmptySelector:
            def register(self, *_arguments, **_keywords):
                return None

            def get_map(self):
                return {}

            def close(self):
                return None

        class OverallDeadlineClock:
            def __init__(self):
                self.after_cleanup = False
                self.post_cleanup_calls = 0

            def __call__(self):
                if not self.after_cleanup:
                    return 0.0
                self.post_cleanup_calls += 1
                return 1.0 if self.post_cleanup_calls == 1 else 1.01

        class ExpireAfterCleanupSelector(EmptySelector):
            def __init__(self, clock):
                self.clock = clock

            def close(self):
                self.clock.after_cleanup = True

        with tempfile.TemporaryDirectory(prefix="nn59-source-binding-owned-wait-") as temporary:
            root = Path(temporary)
            slow_git = root / "slow-git"
            slow_git.write_text("#!/bin/sh\nexec /usr/bin/sleep 5\n", encoding="utf-8")
            slow_git.chmod(0o755)
            timed_out_children = []

            def cleanup_child(child):
                timed_out_children.append(child)
                _clean_probe_process_group(child)

            observer = _GitSourceObserver(
                root,
                time.monotonic() + 0.1,
                selector_factory=EmptySelector,
                git_locator=lambda _name: slow_git,
                process_cleanup=cleanup_child,
            )
            with self.assertRaisesRegex(SourceBindingError, "command deadline exceeded"):
                observer._run(["version"])
            self.assertEqual(len(timed_out_children), 1)
            self.assertIsNotNone(timed_out_children[0].returncode)
            self.assertTrue(timed_out_children[0].stdout.closed)
            self.assertTrue(timed_out_children[0].stderr.closed)

            fast_git = root / "fast-git"
            fast_git.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            fast_git.chmod(0o755)
            clock = OverallDeadlineClock()
            cleaned = []

            def cleanup_fast_child(child):
                cleaned.append(child)
                _clean_probe_process_group(child)

            observer = _GitSourceObserver(
                root,
                1.0,
                selector_factory=lambda: ExpireAfterCleanupSelector(clock),
                git_locator=lambda _name: fast_git,
                process_cleanup=cleanup_fast_child,
                monotonic=clock,
            )
            with self.assertRaisesRegex(SourceBindingError, "Git deadline exceeded"):
                observer._run(["version"])
            self.assertEqual(len(cleaned), 1)
            self.assertIsNotNone(cleaned[0].returncode)
            self.assertTrue(cleaned[0].stdout.closed)
            self.assertTrue(cleaned[0].stderr.closed)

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

            retained = []
            owned_case = self._OwnedCase(Path(temporary) / "late-drift-owned")
            with self.assertRaisesRegex(SourceBindingError, "before plan exposure") as caught:
                actual_controller(
                    source_revision=revision,
                    source_root=root,
                    case_factory=lambda: owned_case,
                    evidence_retainer=lambda snapshot: retained.append(snapshot) or True,
                    git_observer=LateDriftObserver(),
                )
            self.assertEqual(retained, [])
            self.assertFalse(owned_case.root.exists())
            self.assertIsInstance(caught.exception, SourceBindingError)
