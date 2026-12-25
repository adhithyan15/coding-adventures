"""Contract and native lifecycle tests for atomic Windows Job process creation."""

import ctypes as ct
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
import uuid
from pathlib import Path
from unittest import mock

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
import warrant_process_windows as wp


def _d215_payload_live_member(report: str, payload_pid: int) -> str:
    """Return a fully checked live member record from the bounded D174 snapshot."""
    if "diagnostic_handle_close=failed" in report:
        raise ValueError("diagnostic handle did not close")
    if "truncated=true" in report or "omitted(deadline)" in report:
        raise ValueError("member snapshot is incomplete")
    prefix = "Job member snapshot=["
    if not report.startswith("root_pid=") or prefix not in report or not report.endswith("]"):
        raise ValueError("member snapshot framing is invalid")
    records_text = report.split(prefix, 1)[1][:-1]
    records = []
    for record in records_text.split(" ; "):
        match = re.fullmatch(r"pid=([0-9]+) member=([^ ]+)(?: (.*))?", record)
        if match is not None:
            records.append(match.groups())
    payload_records = [row for row in records if int(row[0]) == payload_pid]
    if len(payload_records) != 1:
        raise ValueError("payload PID is absent or duplicated in the member snapshot")
    _pid, member, detail = payload_records[0]
    if member != "yes" or detail is None or "state=running" not in detail:
        raise ValueError("payload PID is not confirmed live in the owned Job")
    return f"pid={payload_pid} member={member} {detail}"


class D215SnapshotParsing(unittest.TestCase):
    def test_first_member_is_framed_and_diagnostic_handle_failure_refuses(self):
        good = (
            "root_pid=401; truncated=false; Job member snapshot=["
            "pid=402 member=yes image=python.exe image_status=ok state=running"
            " ; pid=403 member=no image=unavailable state=unavailable]"
        )
        self.assertEqual(
            _d215_payload_live_member(good, 402),
            "pid=402 member=yes image=python.exe image_status=ok state=running",
        )
        failed_close = good[:-1] + " ; pid=404 diagnostic_handle_close=failed]"
        with self.assertRaisesRegex(ValueError, "diagnostic handle did not close"):
            _d215_payload_live_member(failed_close, 402)


class Kernel:
    """Model only the Win32 calls used by the launcher, retaining handle identity."""

    def __init__(self, fail=""):
        self.fail = fail
        self.attributes = {}
        self.deleted = 0
        self.closed = []
        self.closed_pseudo_consoles = []
        self.launches = []
        self.killed = []
        self.signaled = False
        self.exit_code = 259
        # The console host that CreatePseudoConsole starts as our child.
        self.hosts = []
        self.host_exits = True
        self.host_running = False
        self.host_waits = []
        self.events = []
        self._rows = iter(())
        self.opened = False
        self.closed_snapshots = []
        self.lock_states = []  # Was the launch lock held at each identity step?
        self.error = 122

    def check(self, success, operation):
        if not success:
            raise OSError(operation)

    def last_error(self):
        return self.error

    def CreateToolhelp32Snapshot(self, flags, pid):
        assert flags == wp._TH32CS_SNAPPROCESS and pid == 0
        if self.fail == "snapshot":
            return wp._INVALID_HANDLE_VALUE
        self.lock_states.append(wp._CONSOLE_HOST_LOCK.locked())
        # An unrelated process's console host must never be chosen.
        parent = os.getpid()
        if self.fail == "stale" and self.opened:
            parent = 1  # The PID now belongs to somebody else's process.
        self._rows = iter(
            [(7, 1, "conhost.exe")]
            + [(host, parent, "Conhost.exe") for host in self.hosts]
        )
        return 90

    def Process32FirstW(self, snapshot, entry):
        return self.Process32NextW(snapshot, entry)

    def Process32NextW(self, snapshot, entry):
        assert snapshot == 90
        row = next(self._rows, None)
        if row is None:
            self.error = 5 if self.fail == "walk" else wp._ERROR_NO_MORE_FILES
            return False
        record = entry._obj
        record.th32ProcessID, record.th32ParentProcessID, record.szExeFile = row
        return True

    def OpenProcess(self, access, inherit, pid):
        assert access == wp._SYNCHRONIZE | wp._PROCESS_QUERY_LIMITED_INFORMATION
        assert not inherit and pid == 71
        self.lock_states.append(wp._CONSOLE_HOST_LOCK.locked())
        self.opened = True
        return None if self.fail == "openhost" else 80

    def GetSystemDirectoryW(self, buffer, size):
        if self.fail == "systemdir":
            return 0
        buffer.value = r"C:\Windows\system32"
        return len(buffer.value)

    def QueryFullProcessImageNameW(self, handle, flags, buffer, length):
        assert handle == 80 and flags == 0
        self.lock_states.append(wp._CONSOLE_HOST_LOCK.locked())
        if self.fail == "imagequery":
            return False
        folder = r"C:\Temp" if self.fail == "wrongimage" else r"C:\WINDOWS\System32"
        buffer.value = folder + r"\conhost.exe"
        length._obj.value = len(buffer.value)
        return True

    def GetHandleInformation(self, handle, flags):
        assert handle == 900
        flags._obj.value = int(self.fail == "inheritable")
        return self.fail != "gethandle"

    def CreatePipe(self, read_handle, write_handle, attributes, buffer_size):
        assert attributes is None and buffer_size == 0
        if self.fail == "pipe":
            return False
        read_handle._obj.value = 60
        write_handle._obj.value = 61
        return True

    def CreateFileW(
        self, path, access, share, security, creation, flags, template
    ):
        assert path == r"\\.\NUL" and security is None
        if self.fail == "nul":
            return wp._INVALID_HANDLE_VALUE
        return 62

    def CreatePseudoConsole(self, size, h_input, h_output, flags, pseudo_console):
        assert (size.X, size.Y) == (80, 25)
        assert h_input == 60 and h_output == 62 and flags == 0
        if self.fail == "pseudoconsole":
            return -2147467259  # E_FAIL
        self.lock_states.append(wp._CONSOLE_HOST_LOCK.locked())
        pseudo_console._obj.value = 70
        if self.fail != "nohost":
            self.hosts = [71]
            self.host_running = True
        return 0

    def ClosePseudoConsole(self, pseudo_console):
        self.closed_pseudo_consoles.append(pseudo_console)
        self.events.append("close_pseudo_console")

    def InitializeProcThreadAttributeList(self, storage, count, flags, size):
        assert count == 3 and flags == 0
        size._obj.value = 128
        if storage is None:
            self.error = 122  # ERROR_INSUFFICIENT_BUFFER from the size probe.
            return self.fail == "probe"
        return self.fail != "initialize"

    def UpdateProcThreadAttribute(
        self, storage, flags, key, value, size, previous, returned
    ):
        assert flags == 0 and previous is None and returned is None
        if key == wp._PSEUDOCONSOLE:
            assert size == ct.sizeof(wp._HANDLE)
            self.attributes[key] = (ct.addressof(storage), value)
        else:
            assert size == len(value) * ct.sizeof(ct.c_void_p)
            self.attributes[key] = (ct.addressof(storage), list(value))
        return self.fail != key

    def DeleteProcThreadAttributeList(self, storage):
        self.deleted += 1

    def CreateProcessW(
        self,
        app,
        cmd,
        process_attrs,
        thread_attrs,
        inherit,
        flags,
        env,
        cwd,
        startup,
        output,
    ):
        assert process_attrs is None and thread_attrs is None
        view = startup._obj
        self.launches.append((app, cmd.value, inherit, flags, cwd, env))
        assert view.StartupInfo.cb == ct.sizeof(wp._StartupInfoEx)
        assert view.StartupInfo.dwFlags == 0x100
        assert self.attributes == {
            0x2000D: (view.lpAttributeList, [900]),
            0x20002: (view.lpAttributeList, [10, 11, 12]),
            0x20016: (view.lpAttributeList, 70),
        }
        assert [
            view.StartupInfo.hStdInput,
            view.StartupInfo.hStdOutput,
            view.StartupInfo.hStdError,
        ] == [10, 11, 12]
        if self.fail == "create":
            return False
        output._obj.hThread, output._obj.hProcess, output._obj.dwProcessId = 30, 40, 50
        return True

    def CloseHandle(self, handle):
        # Snapshot handles are recorded apart, so that the launch-handle order
        # stays readable in the ownership contracts.
        if handle == 90:
            self.closed_snapshots.append(handle)
            return self.fail != "closesnapshot"
        self.closed.append(handle)
        return True

    def WaitForSingleObject(self, handle, milliseconds):
        if handle == 80:
            assert milliseconds == wp._CONSOLE_HOST_EXIT_MS
            self.host_waits.append(milliseconds)
            self.events.append("wait_console_host")
            if not self.host_exits:
                return 258
            self.host_running = False
            return 0
        assert handle == 40
        return 0 if self.signaled else 258

    def GetExitCodeProcess(self, handle, code):
        assert handle == 40 and self.signaled
        code._obj.value = self.exit_code  # 259 is legal despite the STILL_ACTIVE alias.
        return True

    def TerminateProcess(self, handle, code):
        self.killed.append(handle)
        self.signaled = True
        return True


def compare_ascii(left, right):
    return (left.lower() > right.lower()) - (left.lower() < right.lower())


class CreationContract(unittest.TestCase):
    def launch(self, kernel):
        argv = [r"C:\program files\host.exe", 'argument "quote"', ""]
        command, cwd = wp._launch_text(argv, r"D:\working dir")
        process = wp._Process(kernel, argv, io.BytesIO(), io.BytesIO())
        wp._create_in_job(kernel, 900, [10, 11, 12], process, command, cwd, b"env")
        return process

    def test_attribute_call_and_handle_ownership(self):
        kernel = Kernel()
        process = self.launch(kernel)
        self.assertEqual(kernel.deleted, 1)
        self.assertEqual(kernel.closed, [62, 60, 30])
        self.assertEqual(kernel.closed_pseudo_consoles, [])
        self.assertEqual(process.pid, 50)
        self.assertEqual(
            kernel.launches,
            [
                (
                    process.args[0],
                    subprocess.list2cmdline(process.args),
                    True,
                    0x00080600,  # Extended startup, Unicode, new group (ConPTY via attributes).
                    r"D:\working dir",
                    b"env",
                )
            ],
        )
        self.assertIsNone(process.poll())
        with self.assertRaises(subprocess.TimeoutExpired):
            process.wait(timeout=0.001)
        process.kill()
        self.assertEqual(kernel.killed, [40])
        self.assertEqual(process.wait(0), 259)
        process.close()
        process.close()
        self.assertTrue(process.stdout.closed and process.stderr.closed)
        self.assertEqual(kernel.closed, [62, 60, 30, 40, 61, 80])
        self.assertEqual(kernel.closed_pseudo_consoles, [70])
        self.assertEqual(
            kernel.events, ["close_pseudo_console", "wait_console_host"]
        )
        self.assertEqual(process.poll(), 259)

    def test_signalled_process_handle_release_keeps_pipe_readers_alive(self):
        kernel = Kernel()
        process = self.launch(kernel)
        with self.assertRaisesRegex(ValueError, "unsignalled"):
            process.release_signalled_process_handle()
        self.assertEqual(kernel.closed, [62, 60, 30])
        kernel.signaled = True
        kernel.exit_code = 0
        self.assertEqual(process.poll(), 0)
        process.release_signalled_process_handle()
        process.release_signalled_process_handle()
        self.assertIsNone(process._handle)
        self.assertEqual(process.poll(), 0)
        self.assertFalse(process.stdout.closed)
        self.assertFalse(process.stderr.closed)
        self.assertEqual(kernel.closed, [62, 60, 30, 40])
        self.assertEqual(kernel.closed_pseudo_consoles, [])
        process.close()
        self.assertTrue(process.stdout.closed and process.stderr.closed)
        self.assertEqual(kernel.closed, [62, 60, 30, 40, 61, 80])
        self.assertEqual(kernel.closed_pseudo_consoles, [70])

    def test_signalled_process_handle_close_failure_preserves_ownership(self):
        kernel = Kernel()
        process = self.launch(kernel)
        kernel.signaled = True
        self.assertEqual(process.poll(), 259)
        close = kernel.CloseHandle

        def fail_process(handle):
            if handle == 40:
                return False
            return close(handle)

        kernel.CloseHandle = fail_process
        with self.assertRaisesRegex(OSError, "CloseHandle\\(signalled process\\)"):
            process.release_signalled_process_handle()
        self.assertEqual(process._handle, 40)
        self.assertFalse(process.stdout.closed)
        self.assertFalse(process.stderr.closed)
        kernel.CloseHandle = close
        process.close()
        self.assertEqual(kernel.closed, [62, 60, 30, 40, 61, 80])
        self.assertEqual(kernel.closed_pseudo_consoles, [70])

    def test_missing_job_or_attribute_support_refuses_before_launch(self):
        expected_closed = {
            "gethandle": [],
            "inheritable": [],
            "pipe": [],
            "nul": [60, 61],
            "snapshot": [62, 60, 61],
            "walk": [62, 60, 61],
            "pseudoconsole": [62, 60, 61],
            "nohost": [62, 60, 61],
            "openhost": [62, 60, 61],
            "probe": [62, 60, 61, 80],
            "initialize": [62, 60, 61, 80],
            wp._JOB_LIST: [62, 60, 61, 80],
            wp._HANDLE_LIST: [62, 60, 61, 80],
            wp._PSEUDOCONSOLE: [62, 60, 61, 80],
            "create": [62, 60, 61, 80],
        }
        for stage in expected_closed:
            with self.subTest(stage=stage):
                kernel = Kernel(stage)
                with self.assertRaises((OSError, ValueError)):
                    self.launch(kernel)
                self.assertEqual(len(kernel.launches), int(stage == "create"))
                self.assertEqual(kernel.closed, expected_closed[stage])
                self.assertEqual(
                    kernel.closed_pseudo_consoles,
                    [70]
                    if stage
                    in (
                        "nohost",
                        "openhost",
                        "probe",
                        "initialize",
                        wp._JOB_LIST,
                        wp._HANDLE_LIST,
                        wp._PSEUDOCONSOLE,
                        "create",
                    )
                    else [],
                )
                self.assertEqual(
                    kernel.deleted,
                    int(
                        stage
                        in (wp._JOB_LIST, wp._HANDLE_LIST, wp._PSEUDOCONSOLE, "create")
                    ),
                )

    def test_console_host_that_never_exits_is_a_bounded_refusal(self):
        kernel = Kernel()
        kernel.host_exits = False
        process = self.launch(kernel)
        with self.assertRaisesRegex(
            wp.ConsoleHostError, "did not exit within 5000 ms"
        ):
            process.close()
        self.assertEqual(kernel.host_waits, [5000])  # one bounded wait, no retry
        self.assertEqual(kernel.closed, [62, 60, 30, 40, 61, 80])
        self.assertTrue(process.stdout.closed and process.stderr.closed)

    def test_unverified_console_host_is_refused_and_its_handle_closed(self):
        for stage, message in (
            ("stale", "no longer names our conhost.exe child"),
            ("wrongimage", "not the system conhost.exe"),
            ("imagequery", "QueryFullProcessImageNameW"),
            ("systemdir", "GetSystemDirectoryW"),
        ):
            with self.subTest(stage=stage):
                kernel = Kernel(stage)
                with self.assertRaisesRegex(OSError, message):
                    self.launch(kernel)
                self.assertEqual(kernel.launches, [])
                # Host handle first, then the ConPTY's own setup endpoints.
                self.assertEqual(kernel.closed, [80, 62, 60, 61])
                self.assertEqual(kernel.closed_pseudo_consoles, [70])
                self.assertEqual(kernel.host_waits, [])
                self.assertFalse(wp._CONSOLE_HOST_LOCK.locked())

    def test_launch_lock_spans_the_snapshot_to_checked_handle_window(self):
        kernel = Kernel()
        self.launch(kernel)
        # before-snapshot, create, after-snapshot, open, re-check, image query
        self.assertEqual(kernel.lock_states, [True] * 6)
        self.assertFalse(wp._CONSOLE_HOST_LOCK.locked())

    def test_process_snapshot_close_failure_is_surfaced(self):
        kernel = Kernel("closesnapshot")
        with self.assertRaisesRegex(OSError, r"CloseHandle\(process snapshot\)"):
            self.launch(kernel)
        self.assertEqual(kernel.closed_snapshots, [90])
        self.assertEqual(kernel.launches, [])
        self.assertEqual(kernel.closed, [62, 60, 61])
        self.assertFalse(wp._CONSOLE_HOST_LOCK.locked())

    def test_respects_native_env_order_and_utf16_limit(self):
        block = lambda env: wp._environment_block(env, compare_ascii)
        self.assertEqual(block({}).decode("utf-16-le"), "\0\0")
        self.assertEqual(
            block({"z": "last", "A": "first", "=C:": r"C:\cwd"}).decode("utf-16-le"),
            "=C:=C:\\cwd\0A=first\0z=last\0\0",
        )
        self.assertEqual(len(block({"X": "a" * 32763})), 2 * 32767)
        for env in (
            {"X": "a" * 32764},
            {"X": "\U0001f600" * 16382},
            {"Path": "", "PATH": ""},
            {"B=ad": ""},
            {"": ""},
            {"K": "\0"},
            {"\0": ""},
        ):
            with self.assertRaises(ValueError):
                block(env)

    def test_rejects_implicit_shell_lookup_and_invalid_launch_text(self):
        for exe in ["cargo.exe", r"C:relative.exe", r"C:\some.cmd", r"\single.exe"]:
            with self.subTest(exe=exe), self.assertRaises(ValueError):
                wp._launch_text([exe], "C:\\")
        for args, cwd in [
            (["x\0x"], r"C:\work"),
            (["test"], "relative"),
            (["\U0001f600" * 16384], r"C:\work"),
        ]:
            with self.assertRaises(ValueError):
                wp._launch_text([r"C:\valid.exe", *args], cwd)

    @unittest.skipIf(sys.platform == "win32", "requires a non-Windows host")
    def test_unavailable_platform_has_no_launch_fallback(self):
        with self.assertRaisesRegex(OSError, "requires Windows"):
            wp.spawn_in_job(1, [], cwd="", env={})

    def test_fds_released_if_process_setup_fails(self):
        real_pipe = os.pipe
        fds = []

        def pipe():
            pair = real_pipe()
            fds.extend(pair)
            return pair

        # Fake only the platform boundary so the real fd stacks and rollback run.
        dummy_msvcrt = mock.Mock(get_osfhandle=lambda fd: fd)
        kernel = Kernel()
        kernel.compare_names = compare_ascii

        def fail_after_creation(api, job, stdio, process, command, cwd, env):
            process._handle = 40
            raise OSError("post-create error")

        with (
            mock.patch.object(wp.sys, "platform", "win32"),
            mock.patch.dict(sys.modules, {"msvcrt": dummy_msvcrt}),
            mock.patch.object(wp, "_Win32", return_value=kernel),
            mock.patch.object(wp.os, "pipe", side_effect=pipe),
            mock.patch.object(wp.os, "set_handle_inheritable", create=True),
            mock.patch.object(wp, "_create_in_job", side_effect=fail_after_creation),
            self.assertRaisesRegex(OSError, "post-create"),
        ):
            wp.spawn_in_job(900, [r"C:\program.exe"], cwd=r"C:\work", env={})
        self.assertEqual(kernel.killed, [40])
        self.assertEqual(kernel.closed, [40])
        self.assertEqual(len(fds), 4)
        for fd in fds:
            with self.assertRaises(OSError):
                os.fstat(fd)


@unittest.skipUnless(sys.platform == "win32", "requires native Windows Job support")
class NativeWindows(unittest.TestCase):
    def test_direct_interpreter_pid_relation_is_reported_with_live_job_member(self):
        """Classify direct Python PID identity under the existing Job launcher."""
        import msvcrt

        import warrant_negctl as negctl
        import warrant_prebuilt as d174
        from adj_stdlib_provenance import _WindowsKillJob

        started = time.monotonic()
        deadline = started + 12.0
        probe_deadline = deadline - 4.0
        kernel = ct.WinDLL("kernel32", use_last_error=True)
        kernel.CreateEventW.argtypes = [ct.c_void_p, wp._BOOL, wp._BOOL, ct.c_wchar_p]
        kernel.CreateEventW.restype = wp._HANDLE
        kernel.OpenEventW.argtypes = [wp._DWORD, wp._BOOL, ct.c_wchar_p]
        kernel.OpenEventW.restype = wp._HANDLE
        kernel.SetEvent.argtypes = [wp._HANDLE]
        kernel.SetEvent.restype = wp._BOOL
        kernel.WaitForSingleObject.argtypes = [wp._HANDLE, wp._DWORD]
        kernel.WaitForSingleObject.restype = wp._DWORD
        kernel.CloseHandle.argtypes = [wp._HANDLE]
        kernel.CloseHandle.restype = wp._BOOL
        kernel.PeekNamedPipe.argtypes = [
            wp._HANDLE,
            ct.c_void_p,
            wp._DWORD,
            ct.c_void_p,
            ct.POINTER(wp._DWORD),
            ct.c_void_p,
        ]
        kernel.PeekNamedPipe.restype = wp._BOOL

        suffix = uuid.uuid4().hex
        ready_name = rf"Local\vos-d215-ready-{suffix}"
        release_name = rf"Local\vos-d215-release-{suffix}"
        ready_event = kernel.CreateEventW(None, True, False, ready_name)
        self.assertTrue(ready_event, "D215 ready event creation failed")
        release_event = kernel.CreateEventW(None, True, False, release_name)
        if not release_event:
            kernel.CloseHandle(ready_event)
            self.fail("D215 release event creation failed")

        job = None
        child = None
        cleanup_ok = True
        relation = "unavailable"
        payload_pid = None
        total_active = "unavailable"
        member_report = "Job members=unavailable"
        try:
            job = _WindowsKillJob()
            child_env = negctl._exact_child_environment(dict(os.environ))
            script = """import ctypes, os, sys
k = ctypes.WinDLL('kernel32', use_last_error=True)
k.OpenEventW.argtypes = [ctypes.c_uint32, ctypes.c_int, ctypes.c_wchar_p]
k.OpenEventW.restype = ctypes.c_void_p
k.SetEvent.argtypes = [ctypes.c_void_p]
k.SetEvent.restype = ctypes.c_int
k.WaitForSingleObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
k.WaitForSingleObject.restype = ctypes.c_uint32
k.CloseHandle.argtypes = [ctypes.c_void_p]
k.CloseHandle.restype = ctypes.c_int
ready = None
release = None
try:
    ready = k.OpenEventW(0x0002, False, sys.argv[1])
    release = k.OpenEventW(0x00100000, False, sys.argv[2])
    if not ready or not release:
        raise SystemExit(71)
    os.write(1, str(os.getpid()).encode('ascii') + b'\\n')
    if not k.SetEvent(ready):
        raise SystemExit(72)
    if k.WaitForSingleObject(release, 10000) != 0:
        raise SystemExit(73)
finally:
    if release:
        k.CloseHandle(release)
    if ready:
        k.CloseHandle(ready)
            """
            child = wp.spawn_in_job(
                job._handle,
                [
                    sys.executable,
                    "-c",
                    script,
                    ready_name,
                    release_name,
                ],
                cwd=Path.cwd(),
                env=child_env,
            )
            remaining_ms = max(
                0, int((probe_deadline - time.monotonic()) * 1000)
            )
            ready_result = kernel.WaitForSingleObject(ready_event, remaining_ms)
            self.assertEqual(
                ready_result,
                0,
                "D215 child did not complete its bounded PID handshake",
            )

            available = wp._DWORD()
            self.assertTrue(
                kernel.PeekNamedPipe(
                    msvcrt.get_osfhandle(child.stdout.fileno()),
                    None,
                    0,
                    None,
                    ct.byref(available),
                    None,
                ),
                "D215 stdout pipe query failed",
            )
            self.assertGreater(available.value, 0, "D215 PID line was not readable")
            self.assertLessEqual(available.value, 64, "D215 PID frame exceeded 64 bytes")
            frame = os.read(child.stdout.fileno(), available.value)
            self.assertIsNotNone(
                re.fullmatch(rb"[1-9][0-9]{0,9}\n", frame),
                "D215 PID frame was not one canonical decimal line",
            )
            self.assertEqual(
                frame.count(b"\n"), 1, "D215 expected exactly one PID frame"
            )
            self.assertTrue(frame.endswith(b"\n"), "D215 PID frame was incomplete")
            payload_pid = int(frame[:-1])
            self.assertLessEqual(payload_pid, 0xFFFFFFFF, "D215 PID exceeds DWORD")
            self.assertIsNotNone(child.pid, "D215 CreateProcessW PID is unavailable")

            total, active = d174._job_process_counts(job)
            total_active = f"total={total} active={active}"
            self.assertGreaterEqual(active, 1, f"D215 live Job has no active member: {total_active}")
            self.assertGreaterEqual(total, active, f"D215 Job counts are inconsistent: {total_active}")
            member_report = d174._job_process_diagnostic(
                job,
                root_pid=child.pid,
                deadline=probe_deadline,
            )
            self.assertLess(
                time.monotonic(), probe_deadline, "D215 probe deadline expired"
            )
            try:
                _d215_payload_live_member(member_report, payload_pid)
            except ValueError as error:
                self.fail(
                    f"D215 {error}: payload_pid={payload_pid}; "
                    f"create_pid={child.pid}; {total_active}; {member_report}"
                )
            relation = "equal" if payload_pid == child.pid else "unequal"
        finally:
            # The teardown reserve is part of the same absolute test deadline.
            if kernel.SetEvent(release_event) == 0:
                cleanup_ok = False
            if job is not None:
                try:
                    job.terminate()
                except OSError:
                    cleanup_ok = False
            if child is not None:
                try:
                    child.wait(timeout=max(0.0, deadline - time.monotonic()))
                    if child.returncode is None:
                        cleanup_ok = False
                    else:
                        child.release_signalled_process_handle()
                except (OSError, subprocess.TimeoutExpired, ValueError):
                    cleanup_ok = False
                try:
                    child.close()
                except OSError:
                    cleanup_ok = False
            if job is not None:
                while cleanup_ok and time.monotonic() < deadline:
                    try:
                        _total, active = d174._job_process_counts(job)
                    except OSError:
                        cleanup_ok = False
                        break
                    if active == 0:
                        break
                    time.sleep(min(0.01, max(0.0, deadline - time.monotonic())))
                else:
                    if job is not None and time.monotonic() >= deadline:
                        cleanup_ok = False
                try:
                    job.close()
                except OSError:
                    cleanup_ok = False
            for handle in (release_event, ready_event):
                if not kernel.CloseHandle(handle):
                    cleanup_ok = False
            if time.monotonic() >= deadline:
                cleanup_ok = False
            if not cleanup_ok:
                self.fail(
                    "D215 cleanup could not be verified within its original deadline; "
                    f"relation={relation}; payload_pid={payload_pid}; "
                    f"total_active={total_active}; {member_report}"
                )
        print(
            f"D215 relation={relation} payload_pid={payload_pid} "
            f"create_pid={child.pid} {total_active}; {member_report}"
        )

    def test_signalled_process_handle_release_preserves_streams_and_exit_code(self):
        from adj_stdlib_provenance import _WindowsKillJob

        job = _WindowsKillJob()
        self.addCleanup(job.close)
        with tempfile.TemporaryDirectory() as work:
            child = wp.spawn_in_job(
                job._handle,
                [sys.executable, "-I", "-S", "-c", "import sys; print('out'); print('err', file=sys.stderr)"],
                cwd=work,
                env={"SystemRoot": os.environ["SystemRoot"]},
            )
            try:
                self.assertEqual(child.wait(10), 0)
                child.release_signalled_process_handle()
                self.assertEqual(child.poll(), 0)
                self.assertEqual(child.stdout.read().strip(), b"out")
                self.assertEqual(child.stderr.read().strip(), b"err")
            finally:
                job.terminate()
                child.close()

    def test_child_job_membership_streams_argv_and_environment(self):
        from adj_stdlib_provenance import _WindowsKillJob

        job = _WindowsKillJob()
        self.addCleanup(job.close)
        kernel = ct.WinDLL("kernel32", use_last_error=True)
        kernel.CreateEventW.argtypes = [ct.c_void_p, wp._BOOL, wp._BOOL, ct.c_wchar_p]
        kernel.CreateEventW.restype = wp._HANDLE
        sentinel = kernel.CreateEventW(None, True, False, None)
        self.assertTrue(sentinel)
        api = wp._Win32()
        self.addCleanup(api.CloseHandle, sentinel)
        os.set_handle_inheritable(sentinel, True)
        with tempfile.TemporaryDirectory() as work:
            child = wp.spawn_in_job(
                job._handle,
                [
                    sys.executable,
                    "-I",
                    "-S",
                    "-c",
                    """import ctypes, json, os, sys, time
from pathlib import Path
signal_event = ctypes.WinDLL('kernel32').SetEvent
signal_event.argtypes = [ctypes.c_void_p]
signal_event(int(os.environ['TEST_FOREIGN_HANDLE']))
while not Path('proceed').exists(): time.sleep(0.01)
assert sys.stdin.buffer.read() == b''
print(json.dumps([sys.argv[1:], os.environ['Mark'], os.getcwd()]))
print('stderr', file=sys.stderr)
""",
                    'space quote " tail\\',
                    "",
                ],
                cwd=work,
                env={
                    "SystemRoot": os.environ["SystemRoot"],
                    "Mark": "alive",
                    "TEST_FOREIGN_HANDLE": str(sentinel),
                },
            )
            try:
                query = ct.WinDLL("kernel32", use_last_error=True).IsProcessInJob
                query.argtypes = [wp._HANDLE, wp._HANDLE, ct.POINTER(wp._BOOL)]
                query.restype = wp._BOOL
                member = wp._BOOL()
                self.assertTrue(query(child._handle, job._handle, ct.byref(member)))
                self.assertTrue(member.value)
                (Path(work) / "proceed").touch()
                self.assertEqual(child.wait(10), 0)
                self.assertEqual(
                    json.loads(child.stdout.read()),
                    [['space quote " tail\\', ""], "alive", work],
                )
                self.assertEqual(child.stderr.read().strip(), b"stderr")
                self.assertEqual(api.WaitForSingleObject(sentinel, 0), 258)
            finally:
                job.terminate()
                child.close()

    def test_abrupt_owner_death_at_creation_reaps_child_and_descendant(self):
        # Freeze the owner inside the launcher immediately after atomic creation,
        # before the process wrapper reaches the caller or the monitor starts.
        owner_script = """
import os, sys, time
from pathlib import Path
sys.path.insert(0, sys.argv[1])
import warrant_process_windows as w
from adj_stdlib_provenance import _WindowsKillJob
job = _WindowsKillJob()
create = w._create_in_job
def paused(*args):
    create(*args)
    Path('created').touch()
    time.sleep(90)
w._create_in_job = paused
w.spawn_in_job(job._handle, [sys.executable, '-I', '-S', '-c', sys.argv[2]], cwd=os.getcwd(), env={'SystemRoot': os.environ['SystemRoot']})
"""
        child_script = """
import json, os, subprocess, sys, time
from pathlib import Path
p = subprocess.Popen([sys.executable, '-I', '-S', '-c', 'import time; time.sleep(90)'])
Path('ids.tmp').write_text(json.dumps([os.getpid(), p.pid]))
Path('ids.tmp').replace('ids')
time.sleep(90)
"""
        kernel = ct.WinDLL("kernel32", use_last_error=True)
        kernel.OpenProcess.argtypes = [wp._DWORD, wp._BOOL, wp._DWORD]
        kernel.OpenProcess.restype = wp._HANDLE
        api = wp._Win32()
        folder = tempfile.mkdtemp()
        try:
            owner = subprocess.Popen(
                [sys.executable, "-I", "-c", owner_script, str(SCRIPTS), child_script],
                cwd=folder,
            )
            handles = []
            try:
                deadline = time.monotonic() + 12
                while not all(
                    (Path(folder) / name).exists() for name in ("created", "ids")
                ):
                    self.assertIsNone(
                        owner.poll(), "Job owner exited before creation checkpoint"
                    )
                    self.assertLess(
                        time.monotonic(), deadline, "Job owner never reported creation"
                    )
                    time.sleep(0.025)
                for pid in json.loads((Path(folder) / "ids").read_text()):
                    handle = kernel.OpenProcess(0x100000 | 0x1, False, pid)
                    self.assertTrue(handle)
                    handles.append(handle)
                    self.assertEqual(api.WaitForSingleObject(handle, 0), 258)
                owner.kill()
                owner.wait(timeout=10)
                for handle in handles:
                    self.assertEqual(
                        api.WaitForSingleObject(handle, 5000),
                        0,
                        "process survived last Job handle close",
                    )
            finally:
                if owner.poll() is None:
                    owner.kill()
                owner.wait(timeout=10)
                for handle in handles:
                    if api.WaitForSingleObject(handle, 0) == 258:
                        api.TerminateProcess(handle, 1)
                    api.CloseHandle(handle)
        finally:
            cleanup_deadline = time.monotonic() + 2.0
            while True:
                try:
                    shutil.rmtree(folder)
                    break
                except PermissionError:
                    if time.monotonic() >= cleanup_deadline:
                        raise
                    time.sleep(0.02)

    def test_two_level_cui_chain_completes_without_job_conhost_and_preserves_raw_pipes(self):
        import warrant_prebuilt as d174

        child_code = (
            "import subprocess, sys; "
            "subprocess.check_call([sys.executable, '-I', '-S', '-c', "
            "\"import sys; sys.stdout.buffer.write(b'raw\\\\n\\\\r\\\\n'); "
            "sys.stderr.buffer.write(b'err\\\\n')\"])"
        )
        observed_counts = []
        orig_counts = d174._job_process_counts

        def record_counts(job):
            counts = orig_counts(job)
            observed_counts.append(counts)
            return counts

        env = {"SystemRoot": os.environ["SystemRoot"]}
        with (
            tempfile.TemporaryDirectory() as work,
            mock.patch.object(d174, "_job_process_counts", side_effect=record_counts),
        ):
            code, stdout, stderr, error, timed_out, overflow, clean = d174._run_windows(
                [sys.executable, "-I", "-S", "-c", child_code],
                cwd=Path(work),
                env=env,
                deadline=time.monotonic() + 15.0,
            )
        self.assertEqual(code, 0)
        self.assertEqual(stdout, b"raw\n\r\n")
        self.assertEqual(stderr, b"err\n")
        self.assertIsNone(error)
        self.assertFalse(timed_out)
        self.assertFalse(overflow)
        self.assertTrue(clean)
        self.assertEqual(observed_counts, [(2, 0)])

    def test_conout_flood_does_not_block_and_parent_console_is_isolated(self):
        import warrant_prebuilt as d174

        parent_win = ct.WinDLL("kernel32", use_last_error=True).GetConsoleWindow()
        child_code = (
            "import ctypes; "
            "f = open('CONOUT$', 'w'); f.write('X' * 262144); f.close(); "
            "print(ctypes.WinDLL('kernel32').GetConsoleWindow() or 0)"
        )
        env = {"SystemRoot": os.environ["SystemRoot"]}
        with tempfile.TemporaryDirectory() as work:
            code, stdout, _stderr, error, timed_out, overflow, clean = d174._run_windows(
                [sys.executable, "-I", "-S", "-c", child_code],
                cwd=Path(work),
                env=env,
                deadline=time.monotonic() + 15.0,
            )
        self.assertEqual(code, 0)
        self.assertIsNone(error)
        self.assertFalse(timed_out)
        self.assertFalse(overflow)
        self.assertTrue(clean)
        child_win = int(stdout.decode("ascii").strip())
        self.assertNotEqual(child_win, 0)
        if parent_win:
            self.assertNotEqual(child_win, parent_win)

    def test_console_host_has_exited_when_supervision_returns(self):
        import warrant_prebuilt as d174

        api = wp._Win32()
        before = wp._console_host_children(api)
        _code, _stdout, _stderr, error, timed_out, overflow, clean = d174._run_windows(
            [sys.executable, "-I", "-S", "-c", "pass"],
            cwd=Path.cwd(),
            env={"SystemRoot": os.environ["SystemRoot"]},
            deadline=time.monotonic() + 15.0,
        )
        self.assertEqual((error, timed_out, overflow, clean), (None, False, False, True))
        # No snapshot retry: the host must already be gone on return.
        self.assertEqual(wp._console_host_children(api) - before, set())

    def test_escaped_background_child_is_still_refused(self):
        import warrant_prebuilt as d174

        child_code = (
            "import subprocess, sys; "
            "subprocess.Popen([sys.executable, '-I', '-S', '-c', 'import time; time.sleep(30)'])"
        )
        env = {"SystemRoot": os.environ["SystemRoot"]}
        _code, _stdout, _stderr, error, timed_out, overflow, clean = d174._run_windows(
            [sys.executable, "-I", "-S", "-c", child_code],
            cwd=Path.cwd(),
            env=env,
            deadline=time.monotonic() + 15.0,
        )
        self.assertFalse(timed_out)
        self.assertFalse(overflow)
        self.assertFalse(clean)
        self.assertIn("total=2 active=1", error or "")
        self.assertIn("image=python.exe state=running", error or "")
