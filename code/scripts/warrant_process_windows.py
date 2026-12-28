"""Launch a native executable with its initial thread already inside the caller's Job.

The caller owns a private, non-inheritable KILL_ON_JOB_CLOSE Job. It monitors
the Job and drains the returned pipes. A kernel without JOB_LIST support fails
the launch before user code can run.
"""

from __future__ import annotations

import ctypes as ct
import math
import ntpath
import os
import subprocess
import sys
import threading
from contextlib import ExitStack
from functools import cmp_to_key
from pathlib import PureWindowsPath

_HANDLE = ct.c_void_p
_DWORD = ct.c_uint32
_BOOL = ct.c_int32
_WORD = ct.c_uint16
_HANDLE_LIST = 0x00020002
_JOB_LIST = 0x0002000D
_PSEUDOCONSOLE = 0x00020016
_CREATE_NEW_PROCESS_GROUP = 0x00000200
_CREATE_UNICODE_ENVIRONMENT = 0x00000400
_EXTENDED_STARTUPINFO_PRESENT = 0x00080000
_GENERIC_WRITE = 0x40000000
_FILE_SHARE_READ_WRITE = 0x00000003
_OPEN_EXISTING = 3
_INVALID_HANDLE_VALUE = ct.c_void_p(-1).value
_MAX_WCHARS = 32767
_WAIT_TIMEOUT = 258
_INFINITE = 0xFFFFFFFF
_TH32CS_SNAPPROCESS = 0x00000002
_ERROR_NO_MORE_FILES = 18
_SYNCHRONIZE = 0x00100000
_PROCESS_QUERY_LIMITED_INFORMATION = 0x00001000
_MAX_PATH = 260
# The same five-second allowance the supervisor already gives forced cleanup.
# A healthy console host exits within milliseconds of ClosePseudoConsole.
_CONSOLE_HOST_EXIT_MS = 5000
# The new console host is recognised as "the conhost.exe child that was not
# there before". Two overlapping launches in one process would each see the
# other's host in that difference, so only one launch at a time may run from the
# first snapshot until its host is opened and checked. No current caller is
# threaded; the lock keeps that from becoming a hidden requirement.
_CONSOLE_HOST_LOCK = threading.Lock()


class _Coord(ct.Structure):
    _fields_ = [("X", ct.c_short), ("Y", ct.c_short)]


class _StartupInfo(ct.Structure):
    _fields_ = [
        ("cb", _DWORD),
        ("lpReserved", ct.c_void_p),
        ("lpDesktop", ct.c_void_p),
        ("lpTitle", ct.c_void_p),
        ("dwX", _DWORD),
        ("dwY", _DWORD),
        ("dwXSize", _DWORD),
        ("dwYSize", _DWORD),
        ("dwXCountChars", _DWORD),
        ("dwYCountChars", _DWORD),
        ("dwFillAttribute", _DWORD),
        ("dwFlags", _DWORD),
        ("wShowWindow", _WORD),
        ("cbReserved2", _WORD),
        ("lpReserved2", ct.c_void_p),
        ("hStdInput", _HANDLE),
        ("hStdOutput", _HANDLE),
        ("hStdError", _HANDLE),
    ]


class _StartupInfoEx(ct.Structure):
    _fields_ = [("StartupInfo", _StartupInfo), ("lpAttributeList", ct.c_void_p)]


class _ProcessInfo(ct.Structure):
    _fields_ = [
        ("hProcess", _HANDLE),
        ("hThread", _HANDLE),
        ("dwProcessId", _DWORD),
        ("dwThreadId", _DWORD),
    ]


class _ProcessEntry(ct.Structure):
    """PROCESSENTRY32W, one row of a Toolhelp process snapshot."""

    _fields_ = [
        ("dwSize", _DWORD),
        ("cntUsage", _DWORD),
        ("th32ProcessID", _DWORD),
        ("th32DefaultHeapID", ct.c_size_t),
        ("th32ModuleID", _DWORD),
        ("cntThreads", _DWORD),
        ("th32ParentProcessID", _DWORD),
        ("pcPriClassBase", ct.c_int32),
        ("dwFlags", _DWORD),
        ("szExeFile", ct.c_wchar * _MAX_PATH),
    ]


class ConsoleHostError(OSError):
    """The pseudo-console's host process could not be owned or did not exit."""


class _Win32:
    def __init__(self):
        kernel = ct.WinDLL("kernel32", use_last_error=True)
        pointer = ct.c_void_p
        size = ct.c_size_t
        wide = ct.c_wchar_p
        signatures = {
            "CompareStringOrdinal": (ct.c_int, [wide, ct.c_int, wide, ct.c_int, _BOOL]),
            "GetHandleInformation": (_BOOL, [_HANDLE, ct.POINTER(_DWORD)]),
            "CreatePipe": (
                _BOOL,
                [ct.POINTER(_HANDLE), ct.POINTER(_HANDLE), pointer, _DWORD],
            ),
            "CreateFileW": (
                _HANDLE,
                [wide, _DWORD, _DWORD, pointer, _DWORD, _DWORD, _HANDLE],
            ),
            "CreatePseudoConsole": (
                ct.c_int32,
                [_Coord, _HANDLE, _HANDLE, _DWORD, ct.POINTER(_HANDLE)],
            ),
            "ClosePseudoConsole": (None, [_HANDLE]),
            "CreateToolhelp32Snapshot": (_HANDLE, [_DWORD, _DWORD]),
            "Process32FirstW": (_BOOL, [_HANDLE, ct.POINTER(_ProcessEntry)]),
            "Process32NextW": (_BOOL, [_HANDLE, ct.POINTER(_ProcessEntry)]),
            "OpenProcess": (_HANDLE, [_DWORD, _BOOL, _DWORD]),
            "QueryFullProcessImageNameW": (
                _BOOL,
                [_HANDLE, _DWORD, ct.POINTER(ct.c_wchar), ct.POINTER(_DWORD)],
            ),
            "GetSystemDirectoryW": (_DWORD, [ct.POINTER(ct.c_wchar), _DWORD]),
            "InitializeProcThreadAttributeList": (
                _BOOL,
                [pointer, _DWORD, _DWORD, ct.POINTER(size)],
            ),
            "UpdateProcThreadAttribute": (
                _BOOL,
                [pointer, _DWORD, size, pointer, size, pointer, pointer],
            ),
            "DeleteProcThreadAttributeList": (None, [pointer]),
            "CreateProcessW": (
                _BOOL,
                [
                    wide,
                    ct.POINTER(ct.c_wchar),
                    pointer,
                    pointer,
                    _BOOL,
                    _DWORD,
                    pointer,
                    wide,
                    ct.POINTER(_StartupInfoEx),
                    ct.POINTER(_ProcessInfo),
                ],
            ),
            "CloseHandle": (_BOOL, [_HANDLE]),
            "WaitForSingleObject": (_DWORD, [_HANDLE, _DWORD]),
            "GetExitCodeProcess": (_BOOL, [_HANDLE, ct.POINTER(_DWORD)]),
            "TerminateProcess": (_BOOL, [_HANDLE, _DWORD]),
        }
        for name, (result, arguments) in signatures.items():
            function = getattr(kernel, name)
            function.restype, function.argtypes = result, arguments
            setattr(self, name, function)

    @staticmethod
    def last_error():
        return ct.get_last_error()

    def check(self, success, operation):
        if not success:
            error = self.last_error()
            raise OSError(None, f"{operation} failed", None, error)

    def compare_names(self, left, right):
        order = self.CompareStringOrdinal(left, -1, right, -1, True)
        self.check(order != 0, "CompareStringOrdinal")
        return order - 2  # CSTR_EQUAL


def _environment_block(env, compare_names):
    entries = []
    units = 1  # The extra NUL following the last terminated entry.
    for key, value in env.items():
        if not isinstance(key, str) or not isinstance(value, str):
            raise TypeError("Windows environment names and values must be text")
        if units + len(key) + len(value) + 2 > _MAX_WCHARS:
            raise ValueError("Windows environment exceeds 32767 UTF-16 code units")
        drive_key = (
            len(key) == 3
            and key[0] == "="
            and key[1].isascii()
            and key[1].isalpha()
            and key[2] == ":"
        )
        if not key or ("=" in key and not drive_key) or "\0" in key or "\0" in value:
            raise ValueError("invalid Windows environment name or value")
        entry = (key + "=" + value + "\0").encode("utf-16-le", "surrogatepass")
        units += len(entry) // 2
        if units > _MAX_WCHARS:
            raise ValueError("Windows environment exceeds 32767 UTF-16 code units")
        entries.append((key, entry))
    compare_key = cmp_to_key(compare_names)
    entries.sort(key=lambda item: compare_key(item[0]))
    for index in range(1, len(entries)):
        if compare_names(entries[index - 1][0], entries[index][0]) == 0:
            raise ValueError("duplicate case-insensitive Windows environment name")
    return b"".join(entry for _, entry in entries) + (b"\0\0" if entries else b"\0" * 4)


def _launch_text(argv, cwd):
    if isinstance(argv, (str, bytes)) or not argv:
        raise ValueError("Windows launch requires a nonempty argument vector")
    # Bound the unquoted input before constructing the escaped command line.
    units = 0
    for arg in argv:
        if not isinstance(arg, str) or "\0" in arg:
            raise ValueError("Windows argument must be NUL-free text")
        units += len(arg) + 1
        if units > _MAX_WCHARS:
            raise ValueError("Windows command line exceeds 32767 UTF-16 code units")
    app = PureWindowsPath(argv[0])
    cwd = os.fspath(cwd)
    if not app.is_absolute() or app.suffix.lower() != ".exe":
        raise ValueError("Windows launch requires an absolute native .exe path")
    if (
        not isinstance(cwd, str)
        or "\0" in cwd
        or not PureWindowsPath(cwd).is_absolute()
    ):
        raise ValueError("Windows launch requires an absolute working directory")
    cmd = subprocess.list2cmdline(argv)
    if len(cmd.encode("utf-16-le", "surrogatepass")) // 2 + 1 > _MAX_WCHARS:
        raise ValueError("Windows command line exceeds 32767 UTF-16 code units")
    return cmd, cwd


class _Process:
    def __init__(self, api, argv, stdout, stderr):
        self._api = api
        self.args = argv
        self.stdout = stdout
        self.stderr = stderr
        self._handle = None
        self._initial_thread = None
        self._pseudo_console = None
        self._pseudo_console_input = None
        self._console_host = None
        self.pid = None
        self.returncode = None

    def wait(self, timeout=None):
        if self.returncode is not None:
            return self.returncode
        if self._handle is None:
            raise ValueError("process handle is closed")
        if timeout is None:
            milliseconds = _INFINITE
        else:
            milliseconds = max(0, math.ceil(timeout * 1000))
            if milliseconds >= _INFINITE:
                raise ValueError("timeout exceeds maximum finite Windows wait")
        result = self._api.WaitForSingleObject(self._handle, milliseconds)
        if result == _WAIT_TIMEOUT:
            raise subprocess.TimeoutExpired(self.args, timeout)
        self._api.check(result == 0, "WaitForSingleObject")
        code = _DWORD()
        self._api.check(
            self._api.GetExitCodeProcess(self._handle, ct.byref(code)),
            "GetExitCodeProcess",
        )
        self.returncode = code.value
        return self.returncode

    def poll(self):
        try:
            return self.wait(0)
        except subprocess.TimeoutExpired:
            return None

    def kill(self):
        if self.poll() is not None:
            return
        if not self._api.TerminateProcess(self._handle, 1):
            error = self._api.last_error()
            if error == 5 and self.poll() is not None:
                return
            raise OSError(None, "TerminateProcess failed", None, error)

    def release_signalled_process_handle(self):
        """Close only a process handle whose real exit code was already cached.

        Keep stdout and stderr open so the owner can continue draining them and
        query the containing Job after Windows updates its active-process count.
        """
        if self.returncode is None:
            raise ValueError("cannot release an unsignalled process handle")
        if self._handle is None:
            return
        self._api.check(
            self._api.CloseHandle(self._handle),
            "CloseHandle(signalled process)",
        )
        self._handle = None

    def _close_initial_thread(self):
        if self._initial_thread is not None:
            self._api.check(
                self._api.CloseHandle(self._initial_thread),
                "CloseHandle(initial thread)",
            )
            self._initial_thread = None

    def close(self):
        with ExitStack() as releases:
            # ExitStack runs callbacks last-in, first-out, so registering this
            # one first makes it run last: only after the pseudo console and
            # its input pipe are closed can the console host be expected to go.
            if self._console_host is not None:

                def await_console_host():
                    handle = self._console_host
                    self._console_host = None
                    _await_console_host(self._api, handle)

                releases.callback(await_console_host)
            if self._pseudo_console_input is not None:

                def close_pseudo_console_input():
                    handle = self._pseudo_console_input
                    self._api.check(
                        self._api.CloseHandle(handle),
                        "CloseHandle(pseudo console input)",
                    )
                    self._pseudo_console_input = None

                releases.callback(close_pseudo_console_input)
            if self._pseudo_console is not None:

                def close_pseudo_console():
                    handle = self._pseudo_console
                    self._pseudo_console = None
                    self._api.ClosePseudoConsole(handle)

                releases.callback(close_pseudo_console)
            if self._handle is not None:

                def close_process():
                    self._api.check(
                        self._api.CloseHandle(self._handle), "CloseHandle(process)"
                    )
                    self._handle = None

                releases.callback(close_process)
            releases.callback(self._close_initial_thread)
            releases.callback(self.stderr.close)
            releases.callback(self.stdout.close)


def _console_host_children(api):
    """Return the PIDs of the ``conhost.exe`` processes this process created.

    ``CreatePseudoConsole`` returns an opaque HPCON. Behind it, Windows starts a
    ``conhost.exe`` as an ordinary child of the *calling* process, but no
    documented call hands that child back to us. A Toolhelp snapshot lists every
    process with its parent PID and image name, which is enough to find it.
    """
    snapshot = api.CreateToolhelp32Snapshot(_TH32CS_SNAPPROCESS, 0)
    if snapshot is None or snapshot == _INVALID_HANDLE_VALUE:
        api.check(False, "CreateToolhelp32Snapshot")
    try:
        own_pid = os.getpid()
        children = set()
        entry = _ProcessEntry()
        entry.dwSize = ct.sizeof(entry)
        more = api.Process32FirstW(snapshot, ct.byref(entry))
        while more:
            if (
                entry.th32ParentProcessID == own_pid
                and entry.szExeFile.lower() == "conhost.exe"
            ):
                children.add(entry.th32ProcessID)
            more = api.Process32NextW(snapshot, ct.byref(entry))
        # A walk that stopped for any other reason is incomplete, and an
        # incomplete list could make us wait on the wrong process.
        api.check(api.last_error() == _ERROR_NO_MORE_FILES, "Process32NextW")
        return children
    finally:
        api.check(api.CloseHandle(snapshot), "CloseHandle(process snapshot)")


def _require_system_conhost(api, handle):
    """Refuse unless ``handle`` runs ``System32\\conhost.exe``.

    A snapshot row carries only a bare file name, which any program can have.
    The system directory comes from Windows rather than the environment.
    """
    directory = ct.create_unicode_buffer(_MAX_PATH)
    length = api.GetSystemDirectoryW(directory, _MAX_PATH)
    api.check(0 < length < _MAX_PATH, "GetSystemDirectoryW")
    image = ct.create_unicode_buffer(_MAX_WCHARS)
    size = _DWORD(_MAX_WCHARS)
    api.check(
        api.QueryFullProcessImageNameW(handle, 0, image, ct.byref(size)),
        "QueryFullProcessImageNameW(pseudo console host)",
    )
    expected = ntpath.join(directory.value, "conhost.exe")
    # normcase/normpath fold case and separators, as Windows paths compare.
    if ntpath.normcase(ntpath.normpath(image.value)) != ntpath.normcase(
        ntpath.normpath(expected)
    ):
        raise ConsoleHostError(
            "pseudo console host image is not the system conhost.exe"
        )


def _open_console_host(api, before):
    """Own a wait handle to the console host that appeared since ``before``.

    Anything but exactly one new host means we cannot say which process to wait
    for. A snapshot row is also only a PID, which could name a different process
    by the time it is opened. So the opened process must still be listed as our
    ``conhost.exe`` child and must run the system image. Any doubt refuses the
    launch before user code runs, and no handle is kept.

    The caller holds ``_CONSOLE_HOST_LOCK``.
    """
    created = _console_host_children(api) - before
    if len(created) != 1:
        raise ConsoleHostError(
            "cannot identify the pseudo console host: "
            f"{len(created)} new conhost.exe children"
        )
    pid = created.pop()
    handle = api.OpenProcess(
        _SYNCHRONIZE | _PROCESS_QUERY_LIMITED_INFORMATION, False, pid
    )
    api.check(handle, "OpenProcess(pseudo console host)")
    try:
        # Look again now that the handle pins down one particular process.
        if pid not in _console_host_children(api):
            raise ConsoleHostError(
                "pseudo console host PID no longer names our conhost.exe child"
            )
        _require_system_conhost(api, handle)
    except BaseException:
        api.check(api.CloseHandle(handle), "CloseHandle(pseudo console host)")
        raise
    return handle


def _await_console_host(api, console_host):
    """Wait, within a bound, for a closed pseudo console's host to exit.

    ``ClosePseudoConsole`` may return before ``conhost.exe`` exits (observed in
    job 159863079538). In a nested supervision run that straggler belongs to the outer supervisor's Job, which
    rightly refuses any extra live process when its root exits. So the inner
    supervisor waits here instead of the outer one becoming more lenient.

    A host that outlives the bound is a refusal, never a warning.
    """
    try:
        result = api.WaitForSingleObject(console_host, _CONSOLE_HOST_EXIT_MS)
        if result == _WAIT_TIMEOUT:
            raise ConsoleHostError(
                "pseudo console host (conhost.exe) did not exit within "
                f"{_CONSOLE_HOST_EXIT_MS} ms of ClosePseudoConsole"
            )
        api.check(result == 0, "WaitForSingleObject(pseudo console host)")
    finally:
        # A retained handle keeps the dead process object alive, which can
        # delay the containing Job's accounting. Release it either way.
        api.check(
            api.CloseHandle(console_host), "CloseHandle(pseudo console host)"
        )


def _close_pseudo_console(api, h_pc, w_in_handle, console_host=None):
    """Tear down a ConPTY, its supervisor input pipe endpoint, then its host."""
    try:
        try:
            if h_pc is not None:
                api.ClosePseudoConsole(h_pc)
        finally:
            if w_in_handle is not None:
                api.check(
                    api.CloseHandle(w_in_handle),
                    "CloseHandle(pseudo console input write)",
                )
    finally:
        if console_host is not None:
            _await_console_host(api, console_host)


def _create_pseudo_console(api):
    """Create an isolated ConPTY and close its setup endpoints before launch.

    Returns the HPCON, the input pipe's write end, and an owned handle to the
    console host process that teardown must wait for.
    """
    r_in = _HANDLE()
    w_in = _HANDLE()
    api.check(
        api.CreatePipe(ct.byref(r_in), ct.byref(w_in), None, 0),
        "CreatePipe(pseudo console input)",
    )
    r_in_handle = r_in.value
    w_in_handle = w_in.value
    h_pc = _HANDLE()
    h_nul = None
    console_host = None
    try:
        with ExitStack() as endpoints:
            endpoints.callback(
                lambda: api.check(
                    api.CloseHandle(r_in_handle),
                    "CloseHandle(pseudo console input read)",
                )
            )
            h_nul = api.CreateFileW(
                r"\\.\NUL",
                _GENERIC_WRITE,
                _FILE_SHARE_READ_WRITE,
                None,
                _OPEN_EXISTING,
                0,
                None,
            )
            if h_nul is None or h_nul == _INVALID_HANDLE_VALUE:
                api.check(False, "CreateFileW(NUL)")
            endpoints.callback(
                lambda: api.check(
                    api.CloseHandle(h_nul), "CloseHandle(pseudo console nul)"
                )
            )
            with _CONSOLE_HOST_LOCK:
                # Snapshot before creating, so the new host is the difference.
                hosts_before = _console_host_children(api)
                hr = api.CreatePseudoConsole(
                    _Coord(80, 25), r_in_handle, h_nul, 0, ct.byref(h_pc)
                )
                if hr != 0 or not h_pc.value:
                    raise OSError(
                        "CreatePseudoConsole failed "
                        f"(HRESULT=0x{hr & 0xFFFFFFFF:08x})"
                    )
                console_host = _open_console_host(api, hosts_before)
    except BaseException:
        _close_pseudo_console(api, h_pc.value or None, w_in_handle, console_host)
        raise
    return h_pc.value, w_in_handle, console_host


def _create_in_job(api, job, stdio, process, command, cwd, environment):
    """Keep all attribute values alive through creation, including on 64-bit Windows."""
    flags = _DWORD()
    api.check(
        api.GetHandleInformation(job, ct.byref(flags)), "GetHandleInformation(job)"
    )
    if flags.value & 1:
        raise ValueError("supervisor Job handle must not be inheritable")
    h_pc, w_in_handle, console_host = _create_pseudo_console(api)
    try:
        size = ct.c_size_t()
        probe = api.InitializeProcThreadAttributeList(None, 3, 0, ct.byref(size))
        if probe or api.last_error() != 122 or not 0 < size.value <= 1024 * 1024:
            raise OSError("failed to size three process creation attributes")
        storage = ct.create_string_buffer(size.value)
        api.check(
            api.InitializeProcThreadAttributeList(storage, 3, 0, ct.byref(size)),
            "InitializeProcThreadAttributeList",
        )
        try:
            jobs = (_HANDLE * 1)(job)
            handles = (_HANDLE * 3)(*stdio)
            for attribute, value_ptr, value_size in (
                (_JOB_LIST, jobs, ct.sizeof(jobs)),
                (_HANDLE_LIST, handles, ct.sizeof(handles)),
                (_PSEUDOCONSOLE, h_pc, ct.sizeof(_HANDLE)),
            ):
                api.check(
                    api.UpdateProcThreadAttribute(
                        storage, 0, attribute, value_ptr, value_size, None, None
                    ),
                    "UpdateProcThreadAttribute",
                )
            startup = _StartupInfoEx()
            startup.StartupInfo.cb = ct.sizeof(startup)
            startup.StartupInfo.dwFlags = 0x100  # STARTF_USESTDHANDLES
            (
                startup.StartupInfo.hStdInput,
                startup.StartupInfo.hStdOutput,
                startup.StartupInfo.hStdError,
            ) = stdio
            startup.lpAttributeList = ct.addressof(storage)
            info = _ProcessInfo()
            # Isolate console access via the supervisor-owned ConPTY while
            # strictly bounding inherited handles via HANDLE_LIST.
            creation_flags = (
                _EXTENDED_STARTUPINFO_PRESENT
                | _CREATE_UNICODE_ENVIRONMENT
                | _CREATE_NEW_PROCESS_GROUP
            )
            try:
                api.check(
                    api.CreateProcessW(
                        process.args[0],
                        ct.create_unicode_buffer(command),
                        None,
                        None,
                        True,
                        creation_flags,
                        environment,
                        cwd,
                        ct.byref(startup),
                        ct.byref(info),
                    ),
                    "CreateProcessW(JOB_LIST)",
                )
            finally:
                # Transfer ownership even if a Python interrupt arrived on return
                # from the native call. The surrounding rollback then uses the
                # process handle (and the caller retains a live Job).
                process._handle = info.hProcess
                process._initial_thread = info.hThread
                process.pid = info.dwProcessId
                if process._handle is not None:
                    process._pseudo_console = h_pc
                    process._pseudo_console_input = w_in_handle
                    process._console_host = console_host
                    h_pc = None
                    w_in_handle = None
                    console_host = None
                process._close_initial_thread()
        finally:
            api.DeleteProcThreadAttributeList(storage)
    finally:
        _close_pseudo_console(api, h_pc, w_in_handle, console_host)


def _pipe(readers, writers):
    read_fd, write_fd = os.pipe()
    try:
        reader = readers.enter_context(os.fdopen(read_fd, "rb", buffering=0))
    except BaseException:
        os.close(read_fd)
        os.close(write_fd)
        raise
    try:
        writer = writers.enter_context(os.fdopen(write_fd, "wb", buffering=0))
    except BaseException:
        os.close(write_fd)
        raise
    return reader, writer


def spawn_in_job(job_handle, argv, *, cwd, env):
    """Return owned binary pipes and process HANDLE. The caller retains the Job."""
    if sys.platform != "win32":
        raise OSError("atomic Windows Job process creation requires Windows")
    import msvcrt

    command, cwd = _launch_text(argv, cwd)
    api = _Win32()
    encoded = _environment_block(env, api.compare_names)
    environment = (ct.c_uint16 * (len(encoded) // 2)).from_buffer_copy(encoded)
    with ExitStack() as rollback:
        with ExitStack() as writers:
            stdin = writers.enter_context(open(os.devnull, "rb", buffering=0))
            stdout, output = _pipe(rollback, writers)
            stderr, error = _pipe(rollback, writers)
            stdio = []
            for stream in (stdin, output, error):
                handle = msvcrt.get_osfhandle(stream.fileno())
                os.set_handle_inheritable(handle, True)
                stdio.append(handle)
            process = _Process(api, argv, stdout, stderr)

            def abort():
                if process._handle is not None:
                    try:
                        process.kill()
                    finally:
                        process.close()

            rollback.callback(abort)
            _create_in_job(api, job_handle, stdio, process, command, cwd, environment)
        rollback.pop_all()
    return process
