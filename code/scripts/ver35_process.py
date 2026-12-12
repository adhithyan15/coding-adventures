"""Bound explicitly trusted host tools; never use this as a candidate sandbox.

The caller owns executable/command/environment admission. This utility grants
host process authority and only supervises resource use. No shell, inherited
environment, stdin or extra descriptors are supplied. Docker resources need
separate scoped orchestration cleanup. Contract: VER35h-bounded-host-tools.md.
"""

from __future__ import annotations

import os
import re
import selectors
import signal
import subprocess
import time
from dataclasses import dataclass

MAX_OUTPUT = 16 * 1024 * 1024
MAX_SECONDS = 300


class ToolError(Exception):
    """Fixed refusal; paths, argv, environment and output never enter errors."""


@dataclass(frozen=True)
class ToolResult:
    returncode: int
    stdout: bytes
    stderr: bytes


def _text(value, maximum):
    if type(value) is not str or "\0" in value:
        raise ToolError("invalid trusted tool text input")
    try:
        size = len(value.encode("utf-8"))
    except UnicodeError:
        raise ToolError("invalid trusted tool text input") from None
    if size > maximum:
        raise ToolError("trusted tool text input exceeds limit")
    return size


def _preflight(argv, environment, cwd, seconds, max_output):
    if type(argv) not in (list, tuple) or not 1 <= len(argv) <= 256:
        raise ToolError("invalid trusted tool arguments")
    if sum(_text(arg, 4096) for arg in argv) > 64 * 1024:
        raise ToolError("trusted tool arguments exceed limit")
    _text(cwd, 4096)
    if not argv[0].startswith("/") or not cwd.startswith("/"):
        raise ToolError("trusted executable and working directory must be absolute")
    if type(environment) is not dict or len(environment) > 128:
        raise ToolError("invalid trusted tool environment")
    size = 0
    for key, value in environment.items():
        size += _text(key, 128) + _text(value, 8192)
        if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", key):
            raise ToolError("invalid trusted tool environment name")
    if size > 64 * 1024:
        raise ToolError("trusted tool environment exceeds limit")
    if type(seconds) not in (int, float) or not 0 < seconds <= MAX_SECONDS:
        raise ToolError("invalid trusted tool deadline")
    if type(max_output) is not int or not 0 <= max_output <= MAX_OUTPUT:
        raise ToolError("invalid trusted tool output budget")
    if (os.name != "posix" or not hasattr(os, "waitid") or not hasattr(os, "WNOWAIT")
            or not hasattr(os, "set_blocking") or not hasattr(os, "killpg")
            or signal.getsignal(signal.SIGCHLD) != signal.SIG_DFL):
        raise ToolError("exclusive POSIX child supervision is unavailable")


def _finish(process):
    """Signal while the leader is still reserved; then reap the direct child.

    A zombie leader still reserves its PID. Waiting without WNOWAIT before this
    signal could free the id and let it identify an unrelated process group.
    The application must not run a competing child reaper.
    """
    signal_failed = False
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    except OSError:
        signal_failed = True
    try:
        status = process.wait(timeout=2)
    except subprocess.TimeoutExpired:
        process.kill()
        try:
            process.wait(timeout=2)
        except subprocess.TimeoutExpired:
            raise ToolError("trusted tool cleanup could not confirm exit") from None
        raise ToolError("trusted tool cleanup exceeded its deadline") from None
    if signal_failed:
        raise ToolError("trusted tool process-group cleanup failed")
    return status


def run_trusted_tool(argv, *, environment, cwd, seconds, max_output):
    """Return complete bounded output/status, or refuse; never truncate success.

    Every argument is explicit. Only trusted host tools that remain in their
    private session are admitted. Candidate tools need a separate isolation
    boundary, and detached daemon resources require caller-owned cleanup.
    """
    _preflight(argv, environment, cwd, seconds, max_output)
    # Copy admitted containers before subprocess setup; later caller mutation
    # must not change the invocation that this supervision session describes.
    argv, environment = list(argv), dict(environment)
    process = None
    owned = True
    finished = False
    deadline = time.monotonic() + seconds
    buffers = {"stdout": bytearray(), "stderr": bytearray()}
    try:
        process = subprocess.Popen(
            argv, cwd=cwd, env=environment, stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, close_fds=True,
            start_new_session=True, bufsize=0,
        )
        with selectors.DefaultSelector() as selector:
            for name in buffers:
                pipe = getattr(process, name)
                os.set_blocking(pipe.fileno(), False)
                selector.register(pipe, selectors.EVENT_READ, name)
            total = 0
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    raise ToolError("trusted tool deadline exceeded")
                try:
                    terminal = os.waitid(os.P_PID, process.pid, os.WEXITED | os.WNOHANG | os.WNOWAIT)
                except ChildProcessError:
                    owned = False
                    raise ToolError("trusted tool child ownership was lost") from None
                if terminal is not None and not selector.get_map():
                    break
                for key, _ in selector.select(min(remaining, 0.05)):
                    try:
                        chunk = os.read(key.fd, min(64 * 1024, max_output - total + 1))
                    except BlockingIOError:
                        continue
                    if not chunk:
                        selector.unregister(key.fileobj)
                        key.fileobj.close()
                        continue
                    total += len(chunk)
                    if total > max_output:
                        raise ToolError("trusted tool output budget exceeded")
                    buffers[key.data].extend(chunk)
        # Output is complete and the direct child is terminal but unreaped.
        # Finish the group before freeing its leader identity.
        finished = True
        status = _finish(process)
        return ToolResult(status, bytes(buffers["stdout"]), bytes(buffers["stderr"]))
    except (OSError, ValueError, subprocess.SubprocessError):
        raise ToolError("trusted tool execution failed") from None
    finally:
        if process is not None:
            try:
                if owned and not finished:
                    _finish(process)
            finally:
                process.stdout.close()
                process.stderr.close()
