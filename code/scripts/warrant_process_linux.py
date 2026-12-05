"""Linux supervision for exact generated Warrant controls.

A fresh interpreter becomes the subreaper before forking the executable. Orphans
therefore belong to this run even when they start another session or close both
output pipes. Only ECHILD after reaping can certify that the owned tree is empty.
The caller owns the only writer of the guardian's control pipe. Its death or
cancellation requests cleanup independently of the harness output streams.
"""

from __future__ import annotations

import contextlib
import ctypes
import json
import math
import os
import selectors
import signal
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable, Mapping, Sequence
from pathlib import Path

_MAX_STREAM = 64 * 1024 * 1024
_BLOCK = 64 * 1024
_CLEANUP_GRACE = 5.0
_POLL = 0.025
_WAIT_ALL = 0x40000000  # Linux __WALL includes clone children.
_PR_SET_CHILD_SUBREAPER = 36
_PR_GET_CHILD_SUBREAPER = 37

_Result = tuple[int, bytes, bytes, str | None, bool, bool, bool]


def _enable_subreaper() -> None:
    if not hasattr(os, "pidfd_open") or not hasattr(signal, "pidfd_send_signal"):
        raise OSError("Linux pidfd support is required")
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.prctl(_PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) != 0:
        err = ctypes.get_errno()
        raise OSError(err, os.strerror(err))
    subreaper = ctypes.c_int()
    if (
        libc.prctl(_PR_GET_CHILD_SUBREAPER, ctypes.byref(subreaper), 0, 0, 0) != 0
        or subreaper.value != 1
    ):
        raise OSError("Linux did not confirm guardian subreaper ownership")
    # Verify the cleanup interfaces before starting any target.
    with open("/proc/self/stat", "rb") as stat:
        if _parent_pid(stat.read(4096)) != os.getppid():
            raise OSError("guardian cannot identify processes in procfs")
    fd = os.pidfd_open(os.getpid())
    try:
        signal.pidfd_send_signal(fd, 0)
    finally:
        os.close(fd)


def _empty_tree(deadline: float) -> bool:
    """Reap zombies. False means live children or an exhausted deadline."""
    while time.monotonic() < deadline:
        try:
            pid, _ = os.waitpid(-1, os.WNOHANG | _WAIT_ALL)
        except ChildProcessError:
            return True
        if pid == 0:
            break
    return False


def _parent_pid(stat: bytes) -> int:
    # comm is parenthesized and may itself contain whitespace or closing
    # parentheses; the remaining numeric fields cannot contain parentheses.
    fields = stat.rpartition(b")")[2].split(None, 2)
    if len(fields) < 2 or not fields[1].isdigit():
        return -1
    return int(fields[1])


def _owned_children(deadline: float):
    # The optional CONFIG_PROC_CHILDREN file is absent on some Linux kernels.
    # procfs stat PPid works there too. Enumerate only during failed cleanup,
    # and never signal a process whose direct parent is not this guardian.
    guardian = os.getpid()
    with os.scandir("/proc") as entries:
        for entry in entries:
            if time.monotonic() >= deadline:
                break
            if not entry.name.isdecimal():
                continue
            try:
                with open(entry.path + "/stat", "rb") as stat:
                    parent = _parent_pid(stat.read(4096))
            except (FileNotFoundError, ProcessLookupError, PermissionError):
                continue
            if parent == guardian:
                yield int(entry.name)


def _kill_owned(deadline: float) -> bool:
    """Kill adopted roots repeatedly as their descendants are reparented.

    No other thread reaps this guardian's children. An enumerated PID therefore
    cannot be recycled before pidfd_open. Missing PIDs during exit are harmless.
    """
    while time.monotonic() < deadline:
        if _empty_tree(deadline):
            return True
        for pid in _owned_children(deadline):
            try:
                fd = os.pidfd_open(pid)
            except ProcessLookupError:
                continue
            try:
                try:
                    signal.pidfd_send_signal(fd, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            finally:
                os.close(fd)
        time.sleep(min(_POLL, max(0.0, deadline - time.monotonic())))
    return False


def _launch(
    argv: list[str], env: dict[str, str], outputs: list[int], error_fd: int
) -> int:
    pid = os.fork()  # This interpreter has one thread and no other workloads.
    if pid != 0:
        return pid
    try:
        os.setsid()
        null = os.open(os.devnull, os.O_RDONLY)
        os.dup2(null, 0)
        os.dup2(outputs[0], 1)
        os.dup2(outputs[1], 2)
        for name in ("SIGPIPE", "SIGXFZ", "SIGXFSZ"):
            if hasattr(signal, name):
                signal.signal(getattr(signal, name), signal.SIG_DFL)
        os.execvpe(argv[0], argv, env)
    except (OSError, ValueError, TypeError) as exc:
        # The status pipe is close-on-exec and cannot be written by the harness.
        with contextlib.suppress(OSError):
            os.write(
                error_fd, str(exc).encode("utf-8", "replace")[:1024] or b"exec failed"
            )
    finally:
        os._exit(125)


def _guard(
    argv: list[str],
    env: dict[str, str],
    captures: tuple[int, int],
    deadline: float,
    cap: int,
) -> tuple[int, str | None, bool, bool, bool]:
    code = -1
    problem = None
    overflow = False
    timed_out = False
    clean = True
    started = False
    data_sizes = [0, 0]
    signal.signal(signal.SIGCHLD, signal.SIG_DFL)
    _enable_subreaper()
    with selectors.DefaultSelector() as selector, contextlib.ExitStack() as stack:
        selector.register(0, selectors.EVENT_READ, "cancel")
        writers = []
        for channel in (0, 1, "exec"):
            read_fd, write_fd = os.pipe2(os.O_CLOEXEC)
            writers.append(write_fd)
            stack.callback(os.close, read_fd)
            os.set_blocking(read_fd, False)
            selector.register(read_fd, selectors.EVENT_READ, channel)
        try:
            try:
                if time.monotonic() >= deadline:
                    return -1, None, True, False, True
                if selector.select(0):
                    return -1, "guardian cancelled before launch", False, False, True
                pid = _launch(argv, env, writers[:2], writers[2])
                started = True
            finally:
                for fd in writers:
                    os.close(fd)
            root_done = False
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    timed_out = True
                    break
                if not root_done:
                    found, status = os.waitpid(pid, os.WNOHANG | _WAIT_ALL)
                    if found:
                        code = os.waitstatus_to_exitcode(status)
                        root_done = True
                        if not _empty_tree(deadline):
                            problem = (
                                "a descendant remained after the direct process exited"
                            )
                            clean = False
                            break
                if (
                    root_done and len(selector.get_map()) == 1
                ):  # only cancellation remains
                    break
                for key, _ in selector.select(min(_POLL, remaining)):
                    if key.data == "cancel":
                        problem = "guardian cancelled by its caller"
                        break
                    try:
                        block = os.read(key.fd, _BLOCK)
                    except BlockingIOError:
                        continue
                    if not block:
                        selector.unregister(key.fd)
                        continue
                    if key.data == "exec":
                        problem = "cannot execute target: " + block.decode(
                            "utf-8", "replace"
                        )
                        break
                    channel = key.data
                    retained = block[: cap - data_sizes[channel]]
                    if retained:
                        written = os.write(captures[channel], retained)
                        if written != len(retained):
                            raise OSError("short write to bounded capture")
                        data_sizes[channel] += written
                    if len(retained) != len(block):
                        overflow = True
                        break
                if problem or overflow:
                    break
        finally:
            # Residual children make the control fail even when cleanup succeeds.
            if started and not _kill_owned(time.monotonic() + _CLEANUP_GRACE):
                clean = False
    return code, problem, timed_out or time.monotonic() >= deadline, overflow, clean


def _worker() -> int:
    deadline = float(sys.argv[2])
    cap, env_fd, out_fd, err_fd = map(int, sys.argv[3:7])
    try:
        with os.fdopen(env_fd, "rb") as config:
            env = json.load(config)
        for fd in (out_fd, err_fd):
            os.set_inheritable(fd, False)
        outcome = _guard(sys.argv[7:], env, (out_fd, err_fd), deadline, cap)
    except (OSError, ValueError, TypeError, RuntimeError) as exc:
        outcome = (-1, f"Linux guardian failed: {str(exc)[:512]}", False, False, False)
    sys.stdout.write(json.dumps(outcome, ensure_ascii=True))
    return 0


def _wait_for_guardian(
    proc: subprocess.Popen,
    fd: int,
    deadline: float,
    cap: int,
    on_stdout: Callable[[bytes], None] | None,
) -> None:
    if on_stdout is None:
        proc.wait(timeout=max(0.0, deadline - time.monotonic()))
        return
    offset = 0
    while time.monotonic() < deadline:
        # pread leaves the guardian's shared capture write offset untouched.
        # Sample exit before the read: if it was already final, all writes are
        # visible, otherwise a last chunk might arrive just after this read.
        done = proc.poll() is not None
        block = os.pread(fd, min(_BLOCK, cap - offset + 1), offset)
        if block:
            offset += len(block)
            if offset > cap:
                raise ValueError("live guardian capture exceeds its byte limit")
            on_stdout(block)
        elif done:
            return
        else:
            on_stdout(b"")
            time.sleep(min(_POLL, max(0.0, deadline - time.monotonic())))
    raise subprocess.TimeoutExpired(proc.args, 0)


def run_linux(
    argv: Sequence[str],
    *,
    cwd: str | os.PathLike[str] | None,
    env: Mapping[str, str] | None,
    deadline: float,
    max_stream_bytes: int = _MAX_STREAM,
    on_stdout: Callable[[bytes], None] | None = None,
) -> _Result:
    """Run one native executable under an absolute monotonic deadline.

    Return (exit, stdout, stderr, error, timed_out, overflow, cleanup_complete).
    A residual descendant is a failure even when the guardian later kills it.
    An optional caller-side callback receives bounded stdout chunks as they
    arrive, or empty ticks while waiting (e.g. for a Cargo runner permit).
    Callbacks must honor the same deadline; raising an exception cancels the run.
    """
    if sys.platform != "linux":
        return -1, b"", b"", "Linux process guardian unavailable", False, False, False
    if (
        not argv
        or not math.isfinite(deadline)
        or not 0 <= max_stream_bytes <= _MAX_STREAM
    ):
        return -1, b"", b"", "invalid Linux guardian arguments", False, False, False
    if time.monotonic() >= deadline:
        return -1, b"", b"", None, True, False, True
    try:
        with contextlib.ExitStack() as stack:
            config, out, err, status = [
                stack.enter_context(tempfile.TemporaryFile()) for _ in range(4)
            ]
            # Preserve the target environment exactly, including the empty map;
            # the intermediate Python interpreter can change its own locale.
            config.write(
                json.dumps(dict(os.environ if env is None else env)).encode("ascii")
            )
            config.seek(0)
            passed = tuple(file.fileno() for file in (config, out, err))
            command = [
                sys.executable,
                "-I",
                "-S",
                str(Path(__file__).resolve()),
                "--worker",
                repr(deadline),
                str(max_stream_bytes),
                *(str(fd) for fd in passed),
                *argv,
            ]
            proc = subprocess.Popen(
                command,
                stdin=subprocess.PIPE,
                stdout=status,
                stderr=subprocess.DEVNULL,
                pass_fds=passed,
                cwd=cwd,
                start_new_session=True,
            )
            expired = False
            callback_error = None
            cleanup_expired = False
            try:
                try:
                    _wait_for_guardian(
                        proc, out.fileno(), deadline, max_stream_bytes, on_stdout
                    )
                except subprocess.TimeoutExpired:
                    expired = True
                except Exception as exc:  # noqa: BLE001 - a callback exception cancels this run
                    callback_error = f"guardian live output failed: {str(exc)[:512]}"
            finally:
                # Also runs on KeyboardInterrupt. If the caller dies, the kernel
                # closes the only writer and the independent guardian sees EOF.
                proc.stdin.close()
                if proc.poll() is None:
                    try:
                        proc.wait(timeout=_CLEANUP_GRACE)
                    except subprocess.TimeoutExpired:
                        cleanup_expired = True
            if cleanup_expired:
                return (
                    -1,
                    b"",
                    b"",
                    "guardian cleanup exceeded grace",
                    True,
                    False,
                    False,
                )
            if proc.returncode or os.fstat(status.fileno()).st_size > 4096:
                return (
                    -1,
                    b"",
                    b"",
                    "guardian status unavailable",
                    expired,
                    False,
                    False,
                )
            status.seek(0)
            code, problem, timed, overflow, clean = json.load(status)
            captures = []
            for file in (out, err):
                size = os.fstat(file.fileno()).st_size
                if size > max_stream_bytes:
                    return (
                        -1,
                        b"",
                        b"",
                        "oversized guardian capture",
                        expired,
                        True,
                        False,
                    )
                file.seek(0)
                captures.append(file.read(size))
            return (
                code,
                captures[0],
                captures[1],
                callback_error or problem,
                expired or timed or time.monotonic() >= deadline,
                overflow,
                clean,
            )
    except (OSError, ValueError) as exc:
        return -1, b"", b"", f"Linux guardian unavailable: {exc}", False, False, False


if __name__ == "__main__" and sys.argv[1:2] == ["--worker"]:
    raise SystemExit(_worker())
