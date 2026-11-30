"""Contract and native lifecycle tests for atomic Windows Job process creation."""

import ctypes as ct
import io
import json
import os
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

SCRIPTS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS))
import warrant_process_windows as wp


class Kernel:
    """Model only the Win32 calls used by the launcher, retaining handle identity."""

    def __init__(self, fail=""):
        self.fail = fail
        self.attributes = {}
        self.deleted = 0
        self.closed = []
        self.launches = []
        self.killed = []
        self.signaled = False
        self.exit_code = 259

    def check(self, success, operation):
        if not success:
            raise OSError(operation)

    def last_error(self):
        return 122

    def GetHandleInformation(self, handle, flags):
        assert handle == 900
        flags._obj.value = int(self.fail == "inheritable")
        return self.fail != "gethandle"

    def InitializeProcThreadAttributeList(self, storage, count, flags, size):
        assert count == 2 and flags == 0
        size._obj.value = 128
        if storage is None:
            return self.fail == "probe"
        return self.fail != "initialize"

    def UpdateProcThreadAttribute(
        self, storage, flags, key, array, size, previous, returned
    ):
        assert flags == 0 and previous is None and returned is None
        assert size == len(array) * ct.sizeof(ct.c_void_p)
        self.attributes[key] = (ct.addressof(storage), list(array))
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
        self.closed.append(handle)
        return True

    def WaitForSingleObject(self, handle, milliseconds):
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
        self.assertEqual(kernel.closed, [30])
        self.assertEqual(process.pid, 50)
        self.assertEqual(
            kernel.launches,
            [
                (
                    process.args[0],
                    subprocess.list2cmdline(process.args),
                    True,
                    0x08080600,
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
        self.assertEqual(kernel.closed, [30, 40])
        self.assertEqual(process.poll(), 259)

    def test_signalled_process_handle_release_keeps_pipe_readers_alive(self):
        kernel = Kernel()
        process = self.launch(kernel)
        with self.assertRaisesRegex(ValueError, "unsignalled"):
            process.release_signalled_process_handle()
        self.assertEqual(kernel.closed, [30])
        kernel.signaled = True
        kernel.exit_code = 0
        self.assertEqual(process.poll(), 0)
        process.release_signalled_process_handle()
        process.release_signalled_process_handle()
        self.assertIsNone(process._handle)
        self.assertEqual(process.poll(), 0)
        self.assertFalse(process.stdout.closed)
        self.assertFalse(process.stderr.closed)
        self.assertEqual(kernel.closed, [30, 40])
        process.close()
        self.assertTrue(process.stdout.closed and process.stderr.closed)
        self.assertEqual(kernel.closed, [30, 40])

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
        self.assertEqual(kernel.closed, [30, 40])

    def test_missing_job_or_attribute_support_refuses_before_launch(self):
        for stage in [
            "gethandle",
            "inheritable",
            "probe",
            "initialize",
            wp._JOB_LIST,
            wp._HANDLE_LIST,
            "create",
        ]:
            with self.subTest(stage=stage):
                kernel = Kernel(stage)
                with self.assertRaises((OSError, ValueError)):
                    self.launch(kernel)
                self.assertEqual(len(kernel.launches), int(stage == "create"))
                self.assertEqual(kernel.closed, [])
                self.assertEqual(
                    kernel.deleted,
                    int(stage in (wp._JOB_LIST, wp._HANDLE_LIST, "create")),
                )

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
        with tempfile.TemporaryDirectory() as folder:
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
