"""Subprocess lifecycle checks for the Linux exact-generated Warrant guardian."""

import os
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from warrant_process_linux import run_linux


@unittest.skipUnless(sys.platform == "linux", "Linux subreaper required")
class LinuxGuardian(unittest.TestCase):
    def run_target(self, code, *args, timeout=5, cap=1024, **kwargs):
        return run_linux(
            [sys.executable, "-I", "-S", "-c", code, *args],
            cwd=kwargs.pop("cwd", None),
            env=kwargs.pop("env", {}),
            deadline=time.monotonic() + timeout,
            max_stream_bytes=cap,
            **kwargs,
        )

    def test_exit_cwd_environment_and_separate_streams(self):
        with tempfile.TemporaryDirectory() as work:
            result = self.run_target(
                "import os; os.write(1, os.fsencode(os.getcwd())); "
                "os.write(2, os.environb[b'MARK']); os._exit(1)",
                cwd=work,
                env={"MARK": "environment marker"},
            )
            self.assertEqual(
                result,
                (1, os.fsencode(work), b"environment marker", None, False, False, True),
            )

    def test_missing_executable_and_expired_deadline(self):
        result = run_linux(
            ["/no/such/warrant-harness"],
            cwd=None,
            env={},
            deadline=time.monotonic() + 4,
        )
        self.assertIn("cannot execute", result[3])
        with tempfile.TemporaryDirectory() as work:
            marker = Path(work) / "ran"
            result = run_linux(
                [
                    sys.executable,
                    "-c",
                    "import sys; open(sys.argv[1],'w').close()",
                    str(marker),
                ],
                cwd=work,
                env={},
                deadline=time.monotonic() - 0.1,
            )
            self.assertTrue(result[4])
            self.assertFalse(marker.exists())

    def test_exact_capture_limit_and_overflow(self):
        for fd in (1, 2):
            with self.subTest(fd=fd):
                exact = self.run_target(
                    f"import os; os.write({fd}, b'x'*32); os._exit(1)", cap=32
                )
                self.assertEqual(exact[fd], b"x" * 32)
                self.assertEqual(exact[3:], (None, False, False, True))
                large = self.run_target(
                    f"import os; os.write({fd}, b'x'*33); os._exit(1)", cap=32
                )
                self.assertEqual(large[fd], b"x" * 32)
                self.assertTrue(large[5])

    def test_live_stdout_permit_and_callback_refusal(self):
        with tempfile.TemporaryDirectory() as work:
            permit = Path(work) / "permit"
            chunks = bytearray()

            def callback(block):
                chunks.extend(block)
                if b"artifact\n" in chunks:
                    permit.touch()

            run = self.run_target(
                "import os, sys, time; os.write(1,b'artifact\\n'); "
                "p=sys.argv[1]\nwhile not os.path.exists(p): time.sleep(.01)\n"
                "os.write(1,b'finished\\n')",
                str(permit),
                on_stdout=callback,
            )
            self.assertEqual(
                run, (0, b"artifact\nfinished\n", b"", None, False, False, True)
            )
            self.assertEqual(chunks, run[1])

            def refuse(block):
                if block:
                    raise ValueError("not the approved artifact")

            run = self.run_target(
                "import os,time; os.write(1,b'wrong artifact'); time.sleep(120)",
                on_stdout=refuse,
            )
            self.assertIn("not the approved artifact", run[3])
            self.assertTrue(run[6])

    def test_live_callback_receives_idle_ticks_and_cannot_extend_deadline(self):
        ticks = []

        def callback(block):
            if not block:
                ticks.append(time.monotonic())
                if len(ticks) == 3:
                    time.sleep(0.2)

        run = self.run_target(
            "import time; time.sleep(100)",
            timeout=0.2,
            on_stdout=callback,
        )
        self.assertGreaterEqual(len(ticks), 3)
        self.assertTrue(run[4])
        self.assertTrue(run[6])

    @staticmethod
    def detached_code():
        # The native process waits for its grandchild's readiness before
        # exiting. The grandchild deliberately leaves the process group.
        return """
import os, sys, time
r,w=os.pipe()
if os.fork()==0:
    os.close(r)
    os.setsid()
    if sys.argv[2]=='closed':
        os.close(1)
        os.close(2)
    with open(sys.argv[1], 'w') as marker:
        marker.write(str(os.getpid()))
    os.write(w,b'x')
    os.close(w)
    time.sleep(120)
    os._exit(0)
os.close(w)
os.read(r,1)
os.close(r)
os.write(1,b'parent finished\\n')
os._exit(1)
"""

    def test_tree_is_verified_on_normal_exit_even_for_detached_grandchild(self):
        with tempfile.TemporaryDirectory() as work:
            for mode in ("closed", "inherited"):
                with self.subTest(mode=mode):
                    marker = Path(work) / mode
                    run = self.run_target(self.detached_code(), str(marker), mode)
                    self.assertFalse(run[6], run)
                    self.assertIn("descendant remained", run[3])
                    self.assertFalse(Path("/proc", marker.read_text()).exists())

    def test_timeout_reaps_running_target(self):
        with tempfile.TemporaryDirectory() as work:
            marker = Path(work) / "pid"
            run = self.run_target(
                "import os,pathlib,sys,time; pathlib.Path(sys.argv[1]).write_text(str(os.getpid())); time.sleep(100)",
                str(marker),
                timeout=1,
            )
            self.assertTrue(run[4])
            self.assertTrue(run[6])
            self.assertFalse(Path("/proc", marker.read_text()).exists())

    def test_caller_death_triggers_independent_cleanup(self):
        with tempfile.TemporaryDirectory() as work:
            marker = Path(work) / "pid"
            # This caller will receive SIGKILL. Its private pipe must close and
            # the independent guardian must reap the target without its help.
            wrapper = (
                "import sys, time;sys.path.insert(0,sys.argv[1]);"
                "from warrant_process_linux import run_linux;"
                "run_linux(sys.argv[2:],cwd=None,env={},deadline=time.monotonic()+100)"
            )
            proc = subprocess.Popen(
                [
                    sys.executable,
                    "-I",
                    "-S",
                    "-c",
                    wrapper,
                    str(Path(__file__).resolve().parents[1]),
                    sys.executable,
                    "-I",
                    "-S",
                    "-c",
                    "import os,pathlib,sys,time; pathlib.Path(sys.argv[1]).write_text(str(os.getpid())); time.sleep(100)",
                    str(marker),
                ]
            )
            try:
                end = time.monotonic() + 6
                while not marker.exists() or not marker.read_text():
                    self.assertLess(time.monotonic(), end, "target did not start")
                    time.sleep(0.02)
                target = Path("/proc", marker.read_text())
                proc.send_signal(signal.SIGKILL)
                proc.wait(timeout=3)
                while target.exists():
                    self.assertLess(
                        time.monotonic(), end, "caller death stranded the target"
                    )
                    time.sleep(0.02)
            finally:
                proc.kill()
                proc.wait(timeout=3)


if __name__ == "__main__":
    unittest.main()
