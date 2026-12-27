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
from unittest.mock import patch

import test_public_cli as cli_tests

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


def _wait_probe_without_reaping(process, deadline):
    """Observe child exit while its PID still pins the probe process group."""
    if os.name != "posix" or not hasattr(os, "WNOWAIT"):
        try:
            return process.wait(timeout=max(0, deadline - time.monotonic()))
        except subprocess.TimeoutExpired:
            return None
    while True:
        try:
            result = os.waitid(os.P_PID, process.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT)
        except ChildProcessError as error:
            raise ValueError("selected executable probe child was reaped unexpectedly") from error
        if result is not None and result.si_pid:
            return result
        if time.monotonic() >= deadline:
            return None
        time.sleep(min(0.01, max(0, deadline - time.monotonic())))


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
    context_provider_factory=None,
    context_identity_observer=None,
    mutate_full_run_update=False,
    evidence_retainer=None,
    precleanup_witness=None,
    corrupt_returned_observation=False,
):
    if profile is not None:
        return installed_controller(profile, artifact_reference)
    revision = source_revision if source_revision is not None else os.environ.get("NN59_LOCAL_SOURCE_REVISION")
    if revision is None:
        raise AssertionError("controller must supply exact local source revision")
    original_context = cli_tests._context
    case = cli_tests.PublicLifecycleCliTests(TESTS[0].split(".")[-1])
    owner = _OwnedCaptureEvidence(evidence_retainer) if evidence_retainer is not None else None
    if owner is None:
        case.setUp()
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
        doc = json.loads(original_context(run_id))
        doc["source_revision"] = revision
        raw = compact_bytes(doc).decode()
        contexts[run_id] = raw
        return raw

    if context_identity_observer is not None:
        case.context_identity_observer = context_identity_observer
    provider = real_context if context_provider_factory is None else context_provider_factory(real_context)
    case.bind_context_provider(provider, revision)

    full_context = json.loads(real_context("full-run"))
    sources = list(full_context["source_files"])
    sources.extend({"path": p, "sha256": sha((ROOT / p).read_bytes())} for p in (TEST_PATH, INSTRUMENT_PATH, CONTROLLER_PATH))
    sources.sort(key=lambda row: row["path"])
    origins = [
        {"test_id": TESTS[0], "path": TEST_PATH, "sha256": sha((ROOT / TEST_PATH).read_bytes())},
        {"test_id": "nn59-instrumented-cli", "path": INSTRUMENT_PATH, "sha256": sha((ROOT / INSTRUMENT_PATH).read_bytes())},
        {"test_id": "nn59-local-output-controller", "path": CONTROLLER_PATH, "sha256": sha((ROOT / CONTROLLER_PATH).read_bytes())},
    ]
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
        "inputs": [
            {"name": n, "bytes": len(p.read_bytes()), "sha256": sha(p.read_bytes())}
            for n, p in sorted(
                [
                    ("dataset.jsonl", ROOT / "code/datasets/scalar-threshold-v1/rows.jsonl"),
                    ("graph.json", APP / "graph.json"),
                    ("run-config.json", APP / "run-config.json"),
                ]
            )
        ],
        "test_origins": origins,
        "commands": [{"command_id": name, "argv": argv, "cwd_id": "nn59-root"} for name, argv in zip(names, commands, strict=True)],
    }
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
