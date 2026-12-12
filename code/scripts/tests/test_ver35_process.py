"""Harmless resource supervision fixtures, never candidate host execution."""

from __future__ import annotations

import os
import signal
import subprocess
import sys
import time
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_process as tools


@unittest.skipUnless(os.name == "posix" and hasattr(os, "WNOWAIT"), "requires POSIX WNOWAIT")
class ProcessTests(unittest.TestCase):
    def run_tool(self, program, **changes):
        arguments = {"environment": {}, "cwd": "/", "seconds": 2, "max_output": 1024}
        arguments.update(changes)
        return tools.run_trusted_tool([sys.executable, "-I", "-c", program], **arguments)

    def test_exact_distinct_output_actual_nonzero_exit_and_closed_stdin(self):
        result = self.run_tool(
            "import sys;assert sys.stdin.read()=='';"
            "sys.stdout.buffer.write(b'out\\x00');sys.stderr.buffer.write(b'err');sys.exit(7)"
        )
        self.assertEqual(result, tools.ToolResult(7, b"out\x00", b"err"))

    def test_no_inherited_environment(self):
        with patch.dict(os.environ, {"VER35_SYNTHETIC_MARKER": "must not inherit"}):
            result = self.run_tool(
                "import os;assert 'VER35_SYNTHETIC_MARKER' not in os.environ;"
                "assert os.environ['ADMITTED']=='value'",
                environment={"ADMITTED": "value"}, max_output=0,
            )
        self.assertEqual(result.returncode, 0)

    def test_output_budget_is_aggregate_and_zero_budget_requires_empty(self):
        self.assertEqual(self.run_tool("pass", max_output=0).stdout, b"")
        for program in ["print('x')", "import os;os.write(1,b'xx');os.write(2,b'yy')"]:
            with self.subTest(program=program), self.assertRaisesRegex(tools.ToolError, "budget"):
                self.run_tool(program, max_output=3 if "os.write" in program else 0)
        self.assertEqual(self.run_tool("import os;os.write(1,b'xx');os.write(2,b'yy')", max_output=4).stdout, b"xx")

    def test_deadline_and_output_overflow_reap_and_close(self):
        original = subprocess.Popen
        children = []

        def capture(*args, **kwargs):
            child = original(*args, **kwargs)
            children.append(child)
            return child

        cases = [
            ("import time;time.sleep(10)", {"seconds": 0.05}, "deadline"),
            ("import os\nwhile True: os.write(1,b'x'*4096)", {"max_output": 16}, "budget"),
        ]
        for program, changes, error in cases:
            start = time.monotonic()
            with patch.object(tools.subprocess, "Popen", capture), self.assertRaisesRegex(tools.ToolError, error):
                self.run_tool(program, **changes)
            child = children[-1]
            self.assertEqual(child.returncode, -signal.SIGKILL)
            self.assertTrue(child.stdout.closed)
            self.assertTrue(child.stderr.closed)
            with self.assertRaises(ChildProcessError):
                os.waitpid(child.pid, os.WNOHANG)
            self.assertLess(time.monotonic() - start, 3)

    def test_signal_status_and_normal_cleanup_precede_reaping(self):
        events = []
        real_kill = os.killpg
        real_waitid = os.waitid

        def kill_group(pid, signal_number):
            # The child still belongs to this test when its group is signaled.
            self.assertIsNotNone(real_waitid(os.P_PID, pid, os.WEXITED | os.WNOHANG | os.WNOWAIT))
            events.append("group-before-reap")
            return real_kill(pid, signal_number)

        with patch.object(tools.os, "killpg", kill_group):
            result = self.run_tool("import os,signal;os.kill(os.getpid(),signal.SIGTERM)")
        self.assertEqual(result.returncode, -signal.SIGTERM)
        self.assertEqual(events, ["group-before-reap"])

    def test_invalid_preflight_never_starts_a_tool(self):
        valid = {"argv": [sys.executable, "-I", "-c", "pass"], "environment": {}, "cwd": "/", "seconds": 1, "max_output": 0}
        mutations = [
            {"argv": []}, {"argv": "not argv"}, {"argv": ["relative"]},
            {"argv": [sys.executable, "\0"]}, {"argv": [sys.executable, "x" * 4097]},
            {"argv": [sys.executable] + ["x" * 4096] * 20}, {"argv": [sys.executable] * 257},
            {"argv": [sys.executable, "\ud800"]},
            {"cwd": "relative"}, {"cwd": None},
            {"environment": []}, {"environment": {"BAD=NAME": "x"}},
            {"environment": {"OK": "x" * 8193}},
            {"environment": {f"K{i}": "x" for i in range(129)}},
            {"environment": {f"K{i}": "x" * 8192 for i in range(9)}},
        ]
        mutations += [{"seconds": seconds} for seconds in [0, -1, True, None, float("nan"), float("inf"), 301, 10**1000]]
        mutations += [{"max_output": value} for value in [-1, True, None, tools.MAX_OUTPUT + 1]]
        for mutation in mutations:
            with self.subTest(mutation=mutation), patch.object(tools.subprocess, "Popen", side_effect=AssertionError("preflight must refuse")), self.assertRaises(tools.ToolError):
                tools.run_trusted_tool(**(valid | mutation))

    def test_unsupported_supervision_or_startup_fails_with_fixed_messages(self):
        with patch.object(tools.signal, "getsignal", return_value=signal.SIG_IGN), self.assertRaisesRegex(tools.ToolError, "unavailable"):
            self.run_tool("pass")
        with patch.object(tools.os, "name", "unsupported"), self.assertRaisesRegex(tools.ToolError, "unavailable"):
            self.run_tool("pass")
        with self.assertRaises(tools.ToolError) as error:
            tools.run_trusted_tool(["/nonexistent-private-path"], environment={}, cwd="/", seconds=1, max_output=0)
        self.assertEqual(str(error.exception), "trusted tool execution failed")

    def test_nonblocking_read_race_is_retried(self):
        original = os.read
        count = 0

        def once_blocked(descriptor, size):
            nonlocal count
            # Popen itself reads its exec-error pipe before returning. Only
            # simulate a readiness race on the supervised stdout data read.
            if size <= 1025:
                count += 1
                if count == 1:
                    raise BlockingIOError
            return original(descriptor, size)

        with patch.object(tools.os, "read", once_blocked):
            self.assertEqual(self.run_tool("print('value')").stdout, b"value\n")
        self.assertGreater(count, 1)

    def test_lost_child_ownership_never_signals_a_reusable_id(self):
        original = subprocess.Popen
        children = []

        def capture(*args, **kwargs):
            child = original(*args, **kwargs)
            children.append(child)
            return child

        def external_reaper(kind, pid, flags):
            _, status = os.waitpid(pid, 0)
            children[0].returncode = os.waitstatus_to_exitcode(status)
            raise ChildProcessError

        with patch.object(tools.subprocess, "Popen", capture), patch.object(tools.os, "waitid", external_reaper), patch.object(
            tools.os, "killpg", side_effect=AssertionError("id is no longer reserved")
        ), self.assertRaisesRegex(tools.ToolError, "ownership"):
            self.run_tool("pass")

    def test_process_group_cleanup_failure_never_returns_success(self):
        with patch.object(tools.os, "killpg", side_effect=PermissionError), self.assertRaisesRegex(tools.ToolError, "cleanup failed"):
            self.run_tool("pass")

    def test_unconfirmed_cleanup_is_refused_and_recovery_still_reaps(self):
        original_wait = subprocess.Popen.wait
        for failures, message in [(1, "exceeded"), (2, "confirm")]:
            count = 0
            children = []

            def delayed_wait(child, *args, failures=failures, children=children, **kwargs):
                nonlocal count
                children.append(child)
                count += 1
                if count <= failures:
                    raise subprocess.TimeoutExpired("synthetic trusted tool", 2)
                return original_wait(child, *args, **kwargs)

            try:
                with patch.object(subprocess.Popen, "wait", delayed_wait), self.assertRaisesRegex(tools.ToolError, message):
                    self.run_tool("pass")
            finally:
                # Fault injection may have claimed a kernel wait never
                # completed. The fixture must reap its real killed child.
                for child in children:
                    original_wait(child, timeout=2)


if __name__ == "__main__":
    unittest.main()
