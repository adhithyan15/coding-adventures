"""Tests for code/scripts/warrant_negctl.py (WD-HARN1c).

Every fake sabotage command is a tiny Python child process (``sys.executable
-c ...``), so the suite needs no shell, no ``sed``, no ``grep`` and no CRLF
checkout: it runs unchanged on Linux, macOS and Windows.  That matters because
the Windows ``findstr`` lines this script replaces had never had their
bail-out branch executed on any machine.
"""

from __future__ import annotations

import contextlib
import errno
import io
import os
import pathlib
import sys
import tempfile
import time
import unittest
import unittest.mock
from dataclasses import replace

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))

import warrant_negctl as negctl


def child(code: str, *args: str) -> list:
    """argv for a Python child that runs ``code``."""
    return [sys.executable, "-c", code, *args]


def emit(text: bytes, exit_code: int, stderr: bytes = b"") -> list:
    """argv for a child that writes the exact bytes ``text`` and exits ``exit_code``."""
    code = (
        "import sys\n"
        f"sys.stdout.buffer.write({text!r})\n"
        "sys.stdout.buffer.flush()\n"
        f"sys.stderr.buffer.write({stderr!r})\n"
        f"sys.exit({exit_code})\n"
    )
    return child(code)


GOOD = b"TAP version 14\n1..2\nok 1 - a\nnot ok 2 - b\n  ---\n  failure_id: x\n  ...\n"


def run(argv: list, *extra: str):
    """Run the script's main() in-process; return (exit status, captured stdout)."""
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        status = negctl.main([*extra, "--", *argv])
    return status, buf.getvalue()


class JudgeRule(unittest.TestCase):
    """The pass rule as a pure function."""

    def test_fault_caught_passes(self):
        self.assertEqual(negctl.judge(101, GOOD.decode()), [])

    def test_exit_zero_with_not_ok_fails(self):
        problems = negctl.judge(0, GOOD.decode())
        self.assertEqual(len(problems), 1)
        self.assertIn("non-zero", problems[0])

    def test_negative_signal_status_counts_as_nonzero(self):
        self.assertEqual(negctl.judge(-9, GOOD.decode()), [])

    def test_no_not_ok_fails(self):
        problems = negctl.judge(101, "TAP version 14\n1..1\nok 1 - a\n")
        self.assertEqual(len(problems), 1)
        self.assertIn("not ok", problems[0])

    def test_bail_out_after_not_ok_fails(self):
        text = "TAP version 14\n1..2\nnot ok 1 - a\nBail out! hung\n"
        problems = negctl.judge(70, text)
        self.assertTrue(any("Bail out!" in p for p in problems))

    def test_bail_out_is_unanchored(self):
        text = "TAP version 14\n1..1\nnot ok 1 - a\nstray text Bail out! mid-line\n"
        self.assertTrue(any("Bail out!" in p for p in negctl.judge(1, text)))

    def test_crash_after_not_ok_without_plan_fails(self):
        problems = negctl.judge(101, "TAP version 14\nnot ok 1 - a\n")
        self.assertTrue(any("plan" in p for p in problems))

    def test_two_plans_fail(self):
        text = "1..1\n1..1\nnot ok 1 - a\n"
        self.assertTrue(any("exactly one" in p for p in negctl.judge(1, text)))

    def test_plan_larger_than_points_fails(self):
        text = "TAP version 14\n1..3\nnot ok 1 - a\n"
        self.assertTrue(any("plan says 3" in p for p in negctl.judge(1, text)))

    def test_zero_plan_has_no_sequence_error_but_cannot_catch_a_fault(self):
        problems = negctl.judge(1, "TAP version 14\n1..0\n")
        self.assertTrue(any("no 'not ok'" in problem for problem in problems))
        self.assertFalse(any("plan says" in problem for problem in problems))
        too_many = negctl.judge(1, "TAP version 14\n1..0\nnot ok 1 - a\n")
        self.assertTrue(any("plan says 0" in problem for problem in too_many))

    def test_plan_value_does_not_allocate_a_declared_sequence(self):
        # This numeral is well below Python's integer-string limit but too large
        # to be represented as a Python range length; validation must use the
        # one observed point rather than constructing the declared range.
        huge_count = "9" * 100
        text = f"TAP version 14\n1..{huge_count}\nnot ok 1 - caught\n"
        problems = negctl.judge(1, text)
        self.assertTrue(any("100-digit decimal" in problem for problem in problems))

    def test_large_decimal_tokens_do_not_use_python_integer_string_limit(self):
        huge_count = "9" * 5000
        text = f"TAP version 14\n1..{huge_count}\nnot ok 1 - caught\n"
        problems = negctl.judge(1, text)
        self.assertTrue(any("5000-digit decimal" in problem for problem in problems))

        zero_prefix = "0" * 5000
        accepted = (
            f"TAP version 14\n1..{zero_prefix}2\n"
            f"not ok {zero_prefix}1 - caught\nok {zero_prefix}2 - pass\n"
        )
        self.assertEqual(negctl.judge(1, accepted), [])

    def test_unicode_and_mixed_decimal_digits_keep_their_values(self):
        text = "TAP version 14\n1..٠2\nnot ok 0١ - caught\nok ٢ - pass\n"
        self.assertEqual(negctl.judge(1, text), [])

    def test_plan_smaller_than_points_fails(self):
        text = "TAP version 14\n1..1\nnot ok 1 - a\nok 2 - b\n"
        self.assertTrue(any("plan says 1" in p for p in negctl.judge(1, text)))

    def test_indented_diagnostics_are_not_test_points(self):
        text = '1..1\nnot ok 1 - a\n  ---\n  message: "not ok 9 and ok 8"\n  ...\n'
        self.assertEqual(negctl.judge(1, text), [])

    def test_prose_without_a_number_is_not_a_point(self):
        text = "1..1\nnot ok - a\nok so\n"
        self.assertTrue(any("plan says 1" in p for p in negctl.judge(1, text)))

    def test_gap_in_numbers_fails(self):
        text = "1..3\nnot ok 1 - a\nok 2 - b\nok 4 - c\n"
        self.assertTrue(any("numbered 1..3" in p for p in negctl.judge(1, text)))

    def test_duplicate_number_fails(self):
        text = "1..3\nnot ok 1 - a\nok 2 - b\nok 2 - c\n"
        self.assertTrue(any("numbered 1..3" in p for p in negctl.judge(1, text)))

    def test_out_of_order_numbers_fail(self):
        text = "1..3\nnot ok 1 - a\nok 3 - b\nok 2 - c\n"
        self.assertTrue(any("numbered 1..3" in p for p in negctl.judge(1, text)))

    def test_stray_point_balancing_a_short_run_fails(self):
        # Three points for a plan of three, but 2 is missing and 9 is stray.
        text = "1..3\nnot ok 1 - a\nok 3 - b\nok 9 - c\n"
        self.assertTrue(any("numbered 1..3" in p for p in negctl.judge(1, text)))

    def test_todo_not_ok_is_not_a_catch(self):
        text = "1..2\nok 1 - a\nnot ok 2 - b # TODO known\n"
        problems = negctl.judge(1, text)
        self.assertEqual(len(problems), 1)
        self.assertIn("other than TODO", problems[0])
        # lowercase directive too
        self.assertTrue(negctl.judge(1, "1..1\nnot ok 1 - b # todo\n"))

    def test_todo_point_still_counts_toward_the_plan(self):
        text = "1..2\nnot ok 1 - a\nnot ok 2 - b # TODO\n"
        self.assertEqual(negctl.judge(1, text), [])

    def test_bail_out_on_stderr_fails(self):
        problems = negctl.judge(1, GOOD.decode(), "Bail out! observer-timeout\n")
        self.assertTrue(any("Bail out!" in p for p in problems))

    def test_crlf_output(self):
        text = GOOD.decode().replace("\n", "\r\n")
        self.assertEqual(negctl.judge(1, text), [])

    def test_plan_with_trailing_space(self):
        self.assertEqual(negctl.judge(1, "1..1 \nnot ok 1 - a\n"), [])

    def test_skip_directive_still_counts(self):
        text = "1..3\nnot ok 1 - a\nnot ok 2 - b # TODO later\nok 3 - c # SKIP no\n"
        self.assertEqual(negctl.judge(1, text), [])


class ExactFailureTarget(unittest.TestCase):
    """VOS-D165 pins the positive claim/example point, not an internal negctl row."""

    target = "warrant/vos_pool_any/exhaustive/free_oracle_32"

    def judge(self, text: str, target: str | None = None):
        return negctl.judge(101, text, expected_failure_id=target or self.target)

    def test_exact_named_failure_passes(self):
        text = f"1..1\nnot ok 1 - {self.target}\n"
        self.assertEqual(self.judge(text), [])

    def test_passing_target_is_not_masked_by_failed_prefix_sibling(self):
        sibling = f"{self.target}_sibling"
        text = f"1..2\nok 1 - {self.target}\nnot ok 2 - {sibling}\n"
        problems = self.judge(text)
        self.assertTrue(any("non-TODO/non-SKIP" in p for p in problems))

    def test_missing_target_fails_even_when_sibling_fails(self):
        text = f"1..1\nnot ok 1 - {self.target}_sibling\n"
        problems = self.judge(text)
        self.assertTrue(any("found 0" in p for p in problems))

    def test_duplicate_exact_target_fails(self):
        text = f"1..2\nnot ok 1 - {self.target}\nnot ok 2 - {self.target}\n"
        problems = self.judge(text)
        self.assertTrue(any("found 2" in p for p in problems))

    def test_todo_target_is_not_a_failure_target(self):
        text = f"1..1\nnot ok 1 - {self.target} # TODO known\n"
        problems = self.judge(text)
        self.assertTrue(any("non-TODO/non-SKIP" in p for p in problems))

    def test_skip_target_is_not_a_failure_target(self):
        text = f"1..1\nnot ok 1 - {self.target} # SKIP disabled\n"
        problems = self.judge(text)
        self.assertTrue(any("non-TODO/non-SKIP" in p for p in problems))

    def test_wrong_module_failure_does_not_match_target(self):
        wrong_module = self.target.replace("vos_pool_any", "vos_pool_bitmap")
        text = f"1..1\nnot ok 1 - {wrong_module}\n"
        problems = self.judge(text)
        self.assertTrue(any("found 0" in p for p in problems))

    def test_internal_negctl_id_is_not_a_vos_expected_target(self):
        internal = "warrant/vos_pool_any/negctl/exhaustive/alloc_img/field-zero"
        text = f"1..1\nnot ok 1 - {internal}\n"
        problems = self.judge(text, internal)
        self.assertTrue(any("invalid expected failure ID" in p for p in problems))

    def test_other_failure_does_not_invalidate_exact_failure(self):
        text = f"1..2\nnot ok 1 - {self.target}\nnot ok 2 - a sibling\n"
        self.assertEqual(self.judge(text), [])

    def test_target_validation_rejects_controls_unicode_and_overlong_ids(self):
        for invalid in (
            self.target + "\nnot ok 9",
            self.target + "# TODO",
            "warrant/vös_pool_any/exhaustive/free_oracle_32",
            "warrant/" + "m" * 240 + "/exhaustive/c",
        ):
            with self.subTest(invalid=repr(invalid)):
                self.assertFalse(negctl._valid_expected_id(invalid))

    def test_invalid_or_repeated_target_options_fail_before_execution(self):
        for args in (
            ["--expect-failure-id", "warrant/vos_pool_any/negctl/exhaustive/f/f", "--", "true"],
            ["--expect-failure-id", self.target + "\n", "--", "true"],
            ["--expect-failure-id", self.target, "--expect-failure-id", self.target, "--", "true"],
            ["--expect-failure-i", self.target, "--", "true"],
        ):
            with self.subTest(args=args), unittest.mock.patch.object(negctl, "run_command") as run_command:
                with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                    negctl.main(args)
                run_command.assert_not_called()

    def test_standalone_help_does_not_require_command_separator(self):
        with unittest.mock.patch.object(negctl, "run_command") as run_command:
            with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as raised:
                negctl.main(["--help"])
            self.assertEqual(raised.exception.code, 0)
            run_command.assert_not_called()


class EndToEnd(unittest.TestCase):
    """The script against real child processes."""

    def test_pass(self):
        status, out = run(emit(GOOD, 101))
        self.assertEqual(status, 0)
        self.assertIn("fault caught", out)

    def test_exact_target_rejects_a_failing_prefix_sibling(self):
        target = "warrant/vos_pool_any/exhaustive/free_oracle_32"
        sibling = target + "_sibling"
        text = f"TAP version 14\n1..2\nok 1 - {target}\nnot ok 2 - {sibling}\n".encode()
        status, out = run(
            emit(text, 101), "--expect-failure-id", target
        )
        self.assertEqual(status, 1)
        self.assertIn("expected TAP point", out)

    def test_no_not_ok(self):
        status, out = run(emit(b"TAP version 14\n1..1\nok 1 - a\n", 101))
        self.assertEqual(status, 1)
        self.assertIn("NEGATIVE CONTROL FAILED", out)
        self.assertIn("ok 1 - a", out)  # the captured output is shown

    def test_bail_out_on_stderr(self):
        status, out = run(emit(GOOD, 70, stderr=b"Bail out! hung\n"))
        self.assertEqual(status, 1)
        self.assertIn("Bail out!", out)

    def test_bail_out(self):
        status, out = run(
            emit(b"TAP version 14\n1..2\nnot ok 1 - a\nBail out! hung\n", 70)
        )
        self.assertEqual(status, 1)
        self.assertIn("Bail out!", out)

    def test_crash_after_not_ok_without_plan(self):
        status, out = run(
            emit(b"TAP version 14\nnot ok 1 - a\n", 101, stderr=b"segfault\n")
        )
        self.assertEqual(status, 1)
        self.assertIn("segfault", out)  # stderr is shown on failure

    def test_plan_count_mismatch(self):
        status, out = run(emit(b"TAP version 14\n1..4\nnot ok 1 - a\nok 2 - b\n", 101))
        self.assertEqual(status, 1)
        self.assertIn("plan says 4", out)

    def test_exit_zero_with_not_ok(self):
        status, out = run(emit(GOOD, 0))
        self.assertEqual(status, 1)
        self.assertIn("exit status: 0", out)

    def test_unrunnable_command(self):
        missing = os.path.join(
            tempfile.gettempdir(), "warrant-negctl-no-such-program-x1"
        )
        status, out = run([missing, "--flag"])
        self.assertEqual(status, 1)
        self.assertIn("cannot run", out)

    def test_crlf_output(self):
        status, _ = run(emit(GOOD.replace(b"\n", b"\r\n"), 1))
        self.assertEqual(status, 0)

    def test_non_utf8_output(self):
        noisy = b"TAP version 14\n1..1\nnot ok 1 - caf\xe9 \xff\xfe\n"
        status, _ = run(emit(noisy, 1))
        self.assertEqual(status, 0)
        # ... and it cannot hide a marker either.
        status, _ = run(
            emit(b"TAP version 14\n1..1\nnot ok 1 - a\n\xff Bail out!\n", 1)
        )
        self.assertEqual(status, 1)

    def test_very_large_output(self):
        # 200,000 passing points plus one failure is about 6 MB of stdout, and
        # far more than a pipe buffer: a reader that does not drain would hang.
        code = (
            "import sys\n"
            "n = 200000\n"
            "w = sys.stdout.write\n"
            "w('TAP version 14\\n1..%d\\n' % (n + 1))\n"
            "for i in range(1, n + 1):\n"
            "    w('ok %d - some reasonably long test identifier\\n' % i)\n"
            "w('not ok %d - last\\n' % (n + 1))\n"
            "sys.exit(1)\n"
        )
        status, out = run(child(code))
        self.assertEqual(status, 0, out[-500:])

    def test_very_large_failure_output_is_clipped(self):
        code = "import sys\nsys.stdout.write('x' * 1000000)\nsys.exit(1)\n"
        status, out = run(child(code))
        self.assertEqual(status, 1)
        self.assertIn("characters omitted", out)
        self.assertLess(len(out), 300000)

    def test_environment_reaches_the_child(self):
        code = (
            "import os, sys\n"
            "f = os.environ.get('WARRANT_EVIDENCE_FAULT')\n"
            "k = os.environ.get('WARRANT_EVIDENCE_FILTER')\n"
            "print('TAP version 14'); print('1..1')\n"
            "print('not ok 1 - %s %s' % (f, k))\n"
            "sys.exit(1)\n"
        )
        old = {
            k: os.environ.get(k)
            for k in ("WARRANT_EVIDENCE_FAULT", "WARRANT_EVIDENCE_FILTER")
        }
        os.environ["WARRANT_EVIDENCE_FAULT"] = "flip-result-bit"
        os.environ["WARRANT_EVIDENCE_FILTER"] = "/exhaustive/x"
        try:
            # A failing control prints the capture, so force a failure by exit 0
            # to read the child's line back.
            status, out = run(child(code.replace("sys.exit(1)", "sys.exit(0)")))
        finally:
            for k, v in old.items():
                if v is None:
                    os.environ.pop(k, None)
                else:
                    os.environ[k] = v
        self.assertEqual(status, 1)
        self.assertIn("not ok 1 - flip-result-bit /exhaustive/x", out)

    def test_argument_with_spaces_and_quotes_is_passed_verbatim(self):
        # No shell: an argument is one argv entry on every OS.
        code = (
            "import sys\n"
            "print('TAP version 14'); print('1..1')\n"
            "print('not ok 1 - ' + sys.argv[1])\n"
            "sys.exit(0 if sys.argv[1] != 'a b \"c\" &|' else 1)\n"
        )
        status, _out = run(child(code, 'a b "c" &|'))
        self.assertEqual(status, 0)

    def test_command_after_double_dash_is_required(self):
        with (
            self.assertRaises(SystemExit) as caught,
            contextlib.redirect_stderr(io.StringIO()),
        ):
            negctl.main(["--"])
        self.assertEqual(caught.exception.code, 2)
        with (
            self.assertRaises(SystemExit) as caught,
            contextlib.redirect_stderr(io.StringIO()),
        ):
            negctl.main([sys.executable])
        self.assertEqual(caught.exception.code, 2)

    def test_command_line_entry_point(self):
        # The real `python warrant_negctl.py -- CMD` invocation a BUILD line makes.
        import subprocess

        script = pathlib.Path(negctl.__file__)
        done = subprocess.run(
            [sys.executable, str(script), "--", *emit(GOOD, 101)],
            capture_output=True,
            check=False,
            stdin=subprocess.DEVNULL,
        )
        self.assertEqual(done.returncode, 0, done.stdout)
        done = subprocess.run(
            [sys.executable, str(script), "--", *emit(GOOD, 0)],
            capture_output=True,
            check=False,
            stdin=subprocess.DEVNULL,
        )
        self.assertEqual(done.returncode, 1)

    def test_command_line_reports_a_huge_plan_without_traceback(self):
        import subprocess

        script = pathlib.Path(negctl.__file__)
        huge_count = "9" * 100
        output = f"TAP version 14\n1..{huge_count}\nnot ok 1 - caught\n".encode()
        done = subprocess.run(
            [sys.executable, str(script), "--", *emit(output, 101)],
            capture_output=True,
            check=False,
            stdin=subprocess.DEVNULL,
        )
        self.assertEqual(done.returncode, 1)
        self.assertIn(b"100-digit decimal", done.stdout)
        self.assertNotIn(b"Traceback", done.stdout + done.stderr)


class Hang(unittest.TestCase):
    """A hung command is killed with its tree and fails loudly (VOS-038b)."""

    def test_timeout_var_is_parsed_and_defaults(self):
        d = float(negctl.DEFAULT_TIMEOUT_SECS)
        self.assertEqual(negctl.timeout_secs(None), d)
        self.assertEqual(negctl.timeout_secs("junk"), d)
        self.assertEqual(negctl.timeout_secs("0"), d)
        self.assertEqual(negctl.timeout_secs("-3"), d)
        self.assertEqual(negctl.timeout_secs("inf"), d)
        self.assertEqual(negctl.timeout_secs("nan"), d)
        self.assertEqual(negctl.timeout_secs(" 2.5 "), 2.5)
        self.assertEqual(negctl.timeout_secs("1e300"), 86400.0)
        self.assertEqual(negctl.timeout_secs("86401"), 86400.0)

    def test_a_huge_timeout_does_not_overflow_the_wait(self):
        _, _, _, launch, timed_out = negctl.run_command(
            child("pass"), negctl.timeout_secs("1e300")
        )
        self.assertIsNone(launch)
        self.assertFalse(timed_out)


    def test_partial_output_appears_exactly_once_after_a_timeout(self):
        code = (
            "import time\n"
            "print('TAP version 14\\n1..1\\nnot ok 1 - a', flush=True)\n"
            "time.sleep(600)\n"
        )
        _, out, _, _, timed_out = negctl.run_command(child(code), 1)
        self.assertTrue(timed_out)
        self.assertEqual(out.count("TAP version 14"), 1, out)
        self.assertEqual(out.count("1..1"), 1, out)
        self.assertEqual(negctl.judge(-9, out).count(
            "expected exactly one TAP plan line '1..N', found 2 "
            "(a crash before or without a plan is not a detection)"), 0)

    @unittest.skipIf(os.name == "nt", "SIGTERM semantics are Unix-only")
    def test_sigterm_to_the_checker_kills_the_command_tree(self):
        import signal
        import subprocess
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            pidfile = os.path.join(tmp, "grandchild.pid")
            grand = (
                "import os, time\n"
                f"open({pidfile!r}, 'w').write(str(os.getpid()))\n"
                "time.sleep(600)\n"
            )
            top = (
                "import subprocess, sys, time\n"
                f"subprocess.Popen([sys.executable, '-c', {grand!r}])\n"
                "time.sleep(600)\n"
            )
            checker = subprocess.Popen(
                [sys.executable, str(pathlib.Path(negctl.__file__)), "--", *child(top)],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            try:
                deadline = time.monotonic() + 30
                while not pathlib.Path(pidfile).exists() or not pathlib.Path(pidfile).read_text():
                    self.assertLess(time.monotonic() - deadline, 0, "grandchild never started")
                    time.sleep(0.05)
                pid = int(pathlib.Path(pidfile).read_text())
                checker.send_signal(signal.SIGTERM)
                checker.wait(timeout=30)
                gone = False
                for _ in range(100):
                    try:
                        os.kill(pid, 0)
                    except ProcessLookupError:
                        gone = True
                        break
                    # A killed orphan can remain as a zombie until the
                    # container's init reaps it. It no longer runs or owns
                    # output handles, so count that as successfully stopped.
                    stat = pathlib.Path(f"/proc/{pid}/stat")
                    if stat.exists() and stat.read_text().split()[2] == "Z":
                        gone = True
                        break
                    time.sleep(0.1)
                if not gone:
                    os.kill(pid, signal.SIGKILL)
                self.assertTrue(gone, "the grandchild outlived the checker")
            finally:
                checker.kill()

    def test_a_hang_is_killed_and_reports_what_it_printed(self):
        # The child prints a valid TAP prefix, then spawns a grandchild that
        # inherits the pipes and sleeps, and sleeps itself: only a tree kill
        # frees the pipes.
        code = (
            "import subprocess, sys, time\n"
            "print('TAP version 14\\n1..2\\nnot ok 1 - a', flush=True)\n"
            "subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(600)'])\n"
            "time.sleep(600)\n"
        )
        started = time.monotonic()
        with unittest.mock.patch.dict(os.environ, {"WARRANT_NEGCTL_TIMEOUT_SECS": "2"}):
            status, out = run(child(code))
        self.assertLess(time.monotonic() - started, 60, "the hang was not bounded")
        self.assertEqual(status, 1)
        self.assertIn("direct command did not exit within 2 s", out)
        self.assertIn("not ok 1 - a", out)  # the partial output is shown

    def test_exited_parent_with_inherited_output_handle_is_not_a_timeout(self):
        # On Windows, communicate() may wait for its stdout/stderr reader
        # threads after the direct parent has exited. A grandchild that
        # inherited those handles keeps pipe EOF open even though the command
        # produced a complete TAP stream and returned nonzero.
        with tempfile.TemporaryDirectory() as tmp:
            pidfile = pathlib.Path(tmp) / "grandchild.pid"
            release = pathlib.Path(tmp) / "release"
            grandchild = (
                "import os, time\n"
                f"open({str(pidfile)!r}, 'w').write(str(os.getpid()))\n"
                f"while not os.path.exists({str(release)!r}): time.sleep(.01)\n"
            )
            parent = (
                "import os, subprocess, sys, time\n"
                f"subprocess.Popen([sys.executable, '-c', {grandchild!r}])\n"
                f"pidfile = {str(pidfile)!r}\n"
                "deadline = time.monotonic() + 5\n"
                "while not os.path.exists(pidfile) and time.monotonic() < deadline:\n"
                "    time.sleep(.01)\n"
                "print('TAP version 14\\n1..1\\nnot ok 1 - detected', flush=True)\n"
                "sys.exit(1)\n"
            )
            started = time.monotonic()
            try:
                code, stdout, stderr, launch, timed_out = negctl.run_command(
                    child(parent), 2
                )
                self.assertIsNone(launch)
                self.assertFalse(timed_out, stderr)
                self.assertEqual(code, 1)
                self.assertEqual(negctl.judge(code, stdout, stderr), [])
                self.assertLess(time.monotonic() - started, 2)
                self.assertTrue(pidfile.exists(), "the handle-owning child did not start")
                self.assertIn("not ok 1 - detected", stdout)
            finally:
                # Let the handle-owning grandchild exit, even if an assertion
                # fails. It holds no pipes after this path's temp files close.
                release.touch()
                if pidfile.exists():
                    try:
                        pid = int(pidfile.read_text())
                        os.kill(pid, 15)
                    except (OSError, ValueError):
                        pass

    def test_run_command_reports_timed_out(self):
        code, _, _, launch, timed_out = negctl.run_command(
            child("import time; time.sleep(600)"), 1
        )
        self.assertTrue(timed_out)
        self.assertIsNone(launch)
        self.assertNotEqual(code, 0)
        _, _, _, _, timed_out = negctl.run_command(child("pass"), 30)
        self.assertFalse(timed_out)


class RunCommandContext(unittest.TestCase):
    def test_optional_cwd_and_child_env_are_scoped(self):
        with tempfile.TemporaryDirectory(prefix="negctl-context-") as tmp, tempfile.TemporaryDirectory(
            prefix="negctl-other-cwd-"
        ) as other:
            env = os.environ.copy()
            key = "WARRANT_NEGCTL_CONTEXT_TEST"
            parent_value = os.environ.get(key)
            env[key] = "child-only"
            code, stdout, stderr, launch, timed_out = negctl.run_command(
                child("import os; print(os.getcwd()); print(os.environ['WARRANT_NEGCTL_CONTEXT_TEST'])"),
                5,
                cwd=tmp,
                env=env,
            )
            self.assertIsNone(launch)
            self.assertFalse(timed_out, stderr)
            self.assertEqual(code, 0, stderr)
            child_cwd, child_value = stdout.splitlines()
            self.assertTrue(os.path.samefile(child_cwd, tmp))
            self.assertFalse(os.path.samefile(child_cwd, other))
            self.assertEqual(child_value, "child-only")
            self.assertEqual(os.environ.get(key), parent_value)

    def test_cwd_symlink_alias_preserves_directory_identity(self):
        with tempfile.TemporaryDirectory(prefix="negctl-cwd-alias-") as tmp, tempfile.TemporaryDirectory(
            prefix="negctl-cwd-distinct-"
        ) as other:
            target = pathlib.Path(tmp) / "target"
            target.mkdir()
            alias = pathlib.Path(tmp) / "alias"
            try:
                alias.symlink_to(target, target_is_directory=True)
            except (NotImplementedError, OSError) as error:
                self.skipTest(f"directory symlinks unavailable: {error}")

            code, stdout, stderr, launch, timed_out = negctl.run_command(
                child("import os; print(os.getcwd())"), 5, cwd=alias
            )

            self.assertIsNone(launch, stderr)
            self.assertFalse(timed_out, stderr)
            self.assertEqual(code, 0, stderr)
            child_cwd = stdout.strip()
            self.assertTrue(os.path.samefile(child_cwd, target))
            self.assertFalse(os.path.samefile(child_cwd, other))

    def test_short_timeout_kills_grandchild_before_temp_cleanup(self):
        with tempfile.TemporaryDirectory(prefix="negctl-grandchild-") as tmp:
            marker = pathlib.Path(tmp) / "escaped-child.txt"
            grandchild = (
                "import pathlib,time; time.sleep(.5); pathlib.Path("
                + repr(str(marker))
                + ").write_text('alive')"
            )
            parent = (
                "import subprocess,sys,time; subprocess.Popen([sys.executable,'-c',"
                + repr(grandchild)
                + "]); time.sleep(600)"
            )
            code, _, stderr, launch, timed_out = negctl.run_command(
                child(parent), 0.2, cwd=tmp, env=os.environ.copy()
            )
            self.assertIsNone(launch, stderr)
            self.assertTrue(timed_out)
            self.assertNotEqual(code, 0)
            time.sleep(0.7)
            self.assertFalse(marker.exists(), "grandchild survived process-tree timeout cleanup")


class ByteCaptureCapabilityTests(unittest.TestCase):
    """Contract tests only; fake providers do not establish native custody."""

    def request(self, **changes):
        values = {
            "role": negctl.CaptureRole.ORACLE_VERIFY_V2,
            "argv": (sys.executable, "-c", "print('unused')"),
            "cwd": os.path.abspath(os.curdir),
            "env": (("LANG", "C"),),
            "stdout_resource_id": "run.verifier.stdout",
            "stderr_resource_id": "run.verifier.stderr",
            "max_stdout_bytes": 8,
            "max_stderr_bytes": 8,
            "max_total_bytes": 12,
            "timeout_seconds": 5.0,
        }
        values.update(changes)
        return negctl.CaptureRequest(**values)

    def attempt(self, request, **changes):
        values = {
            "role": request.role,
            "argv": request.argv,
            "cwd": request.cwd,
            "env": request.env,
            "stdout_resource_id": request.stdout_resource_id,
            "stderr_resource_id": request.stderr_resource_id,
            "stdout": b"\xff\x00",
            "stderr": b"\xfe",
            "termination": negctl.ChildTermination.EXITED,
            "exit_code": 7,
            "signal_name": None,
            "platform_status": None,
            "launch_error": None,
            "timed_out": False,
            "stdout_complete": True,
            "stderr_complete": True,
            "aggregate_complete": True,
            "child_reaped": True,
            "cleanup_error": None,
            "limit_breach": None,
        }
        values.update(changes)
        return negctl.CaptureAttempt(**values)

    class FakeCapability:
        def __init__(self, attempt=None, error=None):
            self.attempt = attempt
            self.error = error
            self.requests = []

        def capture(self, request):
            self.requests.append(request)
            if self.error is not None:
                raise self.error
            return self.attempt

    def test_fixed_role_grant_denies_modified_request_before_fake_start(self):
        granted = self.request()
        attempt = self.attempt(granted)

        class FixedGrantFake:
            def __init__(self):
                self.starts = 0

            def capture(self, request):
                if request != granted:
                    raise negctl.CaptureDenied("request differs from fixed role grant")
                self.starts += 1
                return attempt

        for changes in (
            {"argv": (sys.executable, "-c", "changed")},
            {"cwd": os.path.abspath(os.path.join(os.curdir, ".."))},
            {"env": (("LANG", "C.UTF-8"),)},
            {"stdout_resource_id": "run.other.stdout"},
        ):
            with self.subTest(changes=changes):
                provider = FixedGrantFake()
                changed = replace(granted, **changes)
                with self.assertRaises(negctl.CaptureRefused):
                    negctl.capture_command_bytes(changed, capability=provider)
                self.assertEqual(provider.starts, 0)

    def test_missing_capability_refuses_without_launch_or_fallback(self):
        request = self.request()
        with self.assertRaises(TypeError):
            negctl.capture_command_bytes(object(), capability=self.FakeCapability())
        with self.assertRaises(negctl.CaptureRefused) as raised:
            negctl.capture_command_bytes(request, capability=None)
        self.assertEqual(raised.exception.request, request)
        self.assertIsNone(raised.exception.attempt)
        self.assertIn("missing injected", raised.exception.reason)

    def test_injected_result_preserves_bytes_and_exact_request_even_nonzero(self):
        request = self.request()
        attempt = self.attempt(request)
        provider = self.FakeCapability(attempt=attempt)
        result = negctl.capture_command_bytes(request, capability=provider)
        self.assertEqual(provider.requests, [request])
        self.assertEqual(result.stdout, b"\xff\x00")
        self.assertEqual(result.stderr, b"\xfe")
        self.assertEqual(result.exit_code, 7)
        self.assertEqual(result.stdout_resource_id, request.stdout_resource_id)
        self.assertEqual(result.stderr_resource_id, request.stderr_resource_id)

    def test_provider_neutral_signaled_completion_is_reported_for_outer_judgment(self):
        request = self.request()
        attempt = self.attempt(
            request,
            termination=negctl.ChildTermination.SIGNALED,
            exit_code=None,
            signal_name="SIGTERM",
        )
        result = negctl.capture_command_bytes(
            request, capability=self.FakeCapability(attempt=attempt)
        )
        self.assertEqual(result.termination, negctl.ChildTermination.SIGNALED)
        self.assertEqual(result.signal_name, "SIGTERM")

    def test_denied_or_raising_capability_fails_closed_before_any_result(self):
        request = self.request()
        for error in (negctl.CaptureDenied("role not granted"), RuntimeError("provider failed")):
            with self.subTest(error=type(error).__name__):
                provider = self.FakeCapability(error=error)
                with self.assertRaises(negctl.CaptureRefused) as raised:
                    negctl.capture_command_bytes(request, capability=provider)
                self.assertEqual(provider.requests, [request])
                self.assertIsNone(raised.exception.attempt)

    def test_untyped_provider_result_refuses(self):
        request = self.request()
        with self.assertRaises(negctl.CaptureRefused) as raised:
            negctl.capture_command_bytes(
                request, capability=self.FakeCapability(attempt={"stdout": b"ok"})
            )
        self.assertIsNone(raised.exception.attempt)

    def test_partial_timeout_limit_and_cleanup_outcomes_refuse_with_receipt(self):
        request = self.request()
        complete = self.attempt(request)
        incomplete = (
            {"launch_error": "not found", "termination": None, "exit_code": None},
            {"termination": negctl.ChildTermination.TERMINATED},
            {"timed_out": True},
            {"limit_breach": "stdout"},
            {"stdout_complete": False},
            {"stderr_complete": False},
            {"aggregate_complete": False},
            {"child_reaped": False},
            {"cleanup_error": "child still alive"},
            {"termination": None},
            {"termination": "signal"},
            {"termination": negctl.ChildTermination.SIGNALED, "signal_name": None, "exit_code": None},
            {"termination": negctl.ChildTermination.SIGNALED, "signal_name": "TERM", "exit_code": 7},
            {"timed_out": 1},
            {"stdout_complete": 1},
        )
        for changes in incomplete:
            attempt = replace(complete, **changes)
            with self.subTest(changes=changes):
                with self.assertRaises(negctl.CaptureRefused) as raised:
                    negctl.capture_command_bytes(
                        request, capability=self.FakeCapability(attempt=attempt)
                    )
                self.assertIs(raised.exception.attempt, attempt)
                self.assertIs(raised.exception.request, request)
                self.assertTrue(raised.exception.reason)
                if changes.get("cleanup_error") is not None:
                    self.assertIn("child cleanup failed", raised.exception.reason)

    def test_inconsistent_child_and_platform_statuses_have_specific_refusals(self):
        request = self.request()
        complete = self.attempt(request)
        malformed = (
            ({"exit_code": None}, "normal child exit code is missing or malformed"),
            ({"exit_code": True}, "normal child exit code is missing or malformed"),
            ({"signal_name": "TERM"}, "normal child exit cannot carry a signal name"),
            (
                {"launch_error": "spawn failed", "termination": negctl.ChildTermination.EXITED},
                "failed launch cannot carry child termination status",
            ),
            ({"platform_status": 17}, "platform status must be opaque text or absent"),
        )
        for changes, expected_reason in malformed:
            attempt = replace(complete, **changes)
            with self.subTest(changes=changes):
                with self.assertRaises(negctl.CaptureRefused) as raised:
                    negctl.capture_command_bytes(
                        request, capability=self.FakeCapability(attempt=attempt)
                    )
                self.assertIs(raised.exception.attempt, attempt)
                self.assertIs(raised.exception.request, request)
                self.assertIn(expected_reason, raised.exception.reason)
                if changes.get("launch_error") is not None:
                    self.assertIn("child launch failed", raised.exception.reason)

    def test_request_rejects_malformed_argv_env_stream_ids_and_aggregate_cap(self):
        request = self.request()
        invalid = (
            ({"argv": ()}, ValueError, "argv must be a non-empty tuple"),
            ({"argv": ("",)}, ValueError, "argv must be a non-empty tuple"),
            ({"argv": ("tool", "bad\x00arg")}, ValueError, "argv must be a non-empty tuple"),
            ({"env": [("LANG", "C")]}, TypeError, "env must be an explicit tuple"),
            ({"env": (("LANG", "bad\x00value"),)}, ValueError, "env entries must be NUL-free"),
            ({"env": (("bad\x00key", "value"),)}, ValueError, "env entries must be NUL-free"),
            (
                {"stdout_resource_id": "run.same", "stderr_resource_id": "run.same"},
                ValueError,
                "stdout and stderr require distinct resource IDs",
            ),
            (
                {"max_stdout_bytes": 1, "max_stderr_bytes": 1, "max_total_bytes": 3},
                ValueError,
                "aggregate cap cannot exceed the sum of the stream caps",
            ),
        )
        for changes, error_type, expected_reason in invalid:
            with self.subTest(changes=changes), self.assertRaisesRegex(
                error_type, expected_reason
            ):
                replace(request, **changes)

    def test_each_stream_and_aggregate_caps_are_checked(self):
        request = self.request(max_stdout_bytes=1, max_stderr_bytes=1, max_total_bytes=1)
        for changes, expected_reason in (
            ({"stdout": b"ab", "stderr": b""}, "stdout exceeded its byte cap"),
            ({"stdout": b"", "stderr": b"ab"}, "stderr exceeded its byte cap"),
            ({"stdout": b"a", "stderr": b"b"}, "aggregate output exceeded its byte cap"),
            ({"stdout": bytearray(b"x")}, "exact built-in bytes objects"),
        ):
            with self.subTest(changes=changes):
                attempt = self.attempt(request, **changes)
                with self.assertRaises(negctl.CaptureRefused) as raised:
                    negctl.capture_command_bytes(
                        request, capability=self.FakeCapability(attempt=attempt)
                    )
                self.assertIs(raised.exception.attempt, attempt)
                self.assertIs(raised.exception.request, request)
                self.assertIn(expected_reason, raised.exception.reason)

    def test_bytes_subclass_cannot_hide_oversized_buffer_with_len_override(self):
        class LyingLengthBytes(bytes):
            def __len__(self):
                return 0

        stdout = LyingLengthBytes(b"xy")
        self.assertEqual(len(stdout), 0)
        self.assertEqual(memoryview(stdout).nbytes, 2)
        for streams in (
            {"stdout": stdout, "stderr": b""},
            {"stdout": b"", "stderr": stdout},
        ):
            with self.subTest(streams=tuple(streams)):
                request = self.request(
                    max_stdout_bytes=1, max_stderr_bytes=1, max_total_bytes=1
                )
                attempt = self.attempt(request, **streams)
                with self.assertRaises(negctl.CaptureRefused):
                    negctl.capture_command_bytes(
                        request, capability=self.FakeCapability(attempt=attempt)
                    )

    def test_returned_role_command_environment_and_resource_ids_must_match(self):
        request = self.request()
        base = self.attempt(request)
        mutations = (
            {"role": negctl.CaptureRole.RUST_MANIFEST_SUBJECT},
            {"role": "oracle_verify_v2"},
            {"argv": (sys.executable, "-c", "changed")},
            {"cwd": os.path.abspath(os.path.join(os.curdir, ".."))},
            {"env": (("LANG", "C.UTF-8"),)},
            {"stdout_resource_id": "run/other/stdout"},
            {"stderr_resource_id": "run/other/stderr"},
        )
        for changes in mutations:
            attempt = replace(base, **changes)
            with self.subTest(changes=changes):
                with self.assertRaises(negctl.CaptureRefused) as raised:
                    negctl.capture_command_bytes(
                        request, capability=self.FakeCapability(attempt=attempt)
                    )
                self.assertIs(raised.exception.attempt, attempt)
                self.assertIn("differ from the request", raised.exception.reason)

    def test_request_rejects_unclosed_role_bad_env_and_unbounded_caps(self):
        request = self.request()
        invalid = (
            ({"role": "arbitrary-command"}, TypeError, "closed CaptureRole"),
            ({"cwd": "relative/path"}, ValueError, "absolute path"),
            ({"env": (("Z", "1"), ("A", "2"))}, ValueError, "unique and sorted"),
            ({"env": (("PATH", "one"), ("path", "two"))}, ValueError, "unique and sorted"),
            ({"stdout_resource_id": "../outside"}, ValueError, "safe identifiers"),
            ({"stdout_resource_id": "run/invocations/verifier/stdout"}, ValueError, "safe identifiers"),
            ({"max_total_bytes": negctl._MAX_CAPTURE_BYTES + 1}, ValueError, "between 1 and"),
            ({"timeout_seconds": float("inf")}, ValueError, "finite and bounded"),
            ({"timeout_seconds": 10**1000}, ValueError, "finite and bounded"),
        )
        for changes, error_type, reason in invalid:
            with self.subTest(changes=changes), self.assertRaisesRegex(error_type, reason):
                replace(request, **changes)

    def test_capability_instances_have_no_shared_provider_state(self):
        request = self.request()
        first = self.FakeCapability(attempt=self.attempt(request, stdout=b"first"))
        second = self.FakeCapability(attempt=self.attempt(request, stdout=b"second"))
        self.assertEqual(
            negctl.capture_command_bytes(request, capability=first).stdout, b"first"
        )
        self.assertEqual(
            negctl.capture_command_bytes(request, capability=second).stdout, b"second"
        )
        self.assertEqual(first.requests, [request])
        self.assertEqual(second.requests, [request])



class WorkflowIntegration(unittest.TestCase):
    """The Windows workflow runs this suite for the package that owns it."""

    def test_ci_windows_hook_is_narrow_and_invokes_this_suite(self):
        repo = pathlib.Path(__file__).resolve().parents[3]
        workflow = (repo / ".github" / "workflows" / "ci.yml").read_text(
            encoding="utf-8"
        )
        start = workflow.index("- name: Test Warrant negative-control wrapper on Windows")
        end = workflow.find("\n      - name:", start + 1)
        step = workflow[start : end if end >= 0 else None]
        self.assertIn("if: runner.os == 'Windows'", step)
        self.assertIn("full_build", step)
        self.assertIn("affected_packages", step)
        self.assertIn("rust/warrant-grammar", step)
        self.assertIn("python -m unittest discover -s code/scripts/tests", step)
        self.assertIn("test_warrant_negctl.py", step)

    def test_affected_package_step_only_gets_extended_timeout_on_windows(self):
        repo = pathlib.Path(__file__).resolve().parents[3]
        workflow = (repo / ".github" / "workflows" / "ci.yml").read_text(
            encoding="utf-8"
        )
        start = workflow.index("- name: Build and test affected packages")
        end = workflow.find("\n      - name:", start + 1)
        step = workflow[start : end if end >= 0 else None]
        self.assertIn("matrix.os == 'windows-2025' && 360 || 300", step)
        self.assertIn("timeout-minutes:", step)
        self.assertIn("needs.detect.outputs.run_build_windows_recipes == 'true'", step)

    def test_affected_package_build_prunes_leaf_outputs_without_full_build(self):
        repo = pathlib.Path(__file__).resolve().parents[3]
        workflow = (repo / ".github" / "workflows" / "ci.yml").read_text(
            encoding="utf-8"
        )
        start = workflow.index("- name: Build and test affected packages")
        end = workflow.find("\n      - name:", start + 1)
        step = workflow[start : end if end >= 0 else None]
        self.assertIn("if: needs.detect.outputs.full_build != 'true'", step)
        self.assertIn("PLAN_FLAG", step)
        self.assertIn("-validate-build-files", step)
        self.assertIn("-clippy", step)
        self.assertIn("-prune-leaf-targets", step)
        self.assertIn("-language all", step)
        self.assertNotIn("-force", step)
        # The exact same package-local leaf pruning remains enabled on full builds.
        full_start = workflow.index("- name: Full build on main merge")
        full_end = workflow.find("\n      - name:", full_start + 1)
        full_step = workflow[full_start : full_end if full_end >= 0 else None]
        self.assertIn("-prune-leaf-targets", full_step)


class CaptureReadAccountingTests(unittest.TestCase):
    """Pure parent-side accounting controls; no real reader is qualified."""

    def accounting(self, stdout=8, stderr=8, total=12):
        return negctl._CaptureReadAccounting(stdout, stderr, total)

    def assert_rejected_without_change(self, accounting, **event):
        before = accounting.snapshot()
        with self.assertRaises((TypeError, ValueError)):
            accounting.record_read(**event)
        self.assertEqual(accounting.snapshot(), before)

    def test_invalid_limits_are_rejected_before_any_accounting_value_exists(self):
        class IntSubclass(int):
            pass

        invalid = (
            ((True, 2, 2), TypeError),
            ((IntSubclass(2), 2, 2), TypeError),
            ((2, 2, False), TypeError),
            ((0, 2, 2), ValueError),
            ((2, -1, 1), ValueError),
            ((2, 2, 5), ValueError),
            ((64 * 1024 * 1024 + 1, 2, 2), ValueError),
        )
        for arguments, error_type in invalid:
            with self.subTest(arguments=arguments), self.assertRaises(error_type):
                negctl._CaptureReadAccounting(*arguments)

    def test_binary_prefixes_literal_hashes_exact_caps_and_eof(self):
        accounting = self.accounting(3, 3, 6)
        self.assertEqual(accounting.record_read("stdout", 3, data=b"\x00\xffA"), "data")
        self.assertEqual(accounting.record_read("stderr", 3, data=b"\x80\x00z"), "data")
        before_eof = accounting.snapshot()
        self.assertEqual(before_eof.stdout.captured_prefix, b"\x00\xffA")
        self.assertEqual(
            before_eof.stdout.prefix_sha256,
            "a90a10503fbfc95789ff38a1bb5039cb71869ab9c0eb1cb51c4a9099f2933c6b",
        )
        self.assertEqual(before_eof.stderr.captured_prefix, b"\x80\x00z")
        self.assertEqual(
            before_eof.stderr.prefix_sha256,
            "5f238765157993ba02732e16fb83de0de5343e7ce63c82a9fb5a04c4917c6529",
        )
        self.assertEqual(before_eof.observed_total_bytes, 6)
        self.assertEqual(before_eof.captured_total_bytes, 6)
        self.assertEqual(accounting.max_request_size("stdout"), 1)
        self.assertEqual(accounting.record_read("stdout", 1, data=b""), "eof")
        self.assertTrue(accounting.snapshot().stdout.eof)
        self.assertFalse(before_eof.stdout.eof)
        self.assertEqual(before_eof.stdout.captured_prefix, b"\x00\xffA")

    def test_stdout_and_stderr_stream_caps_keep_exact_prefix(self):
        for stream in ("stdout", "stderr"):
            with self.subTest(stream=stream):
                accounting = self.accounting(2, 2, 4)
                self.assertEqual(accounting.record_read(stream, 3, data=b"abc"), "data")
                snapshot = accounting.snapshot()
                selected = getattr(snapshot, stream)
                self.assertEqual(selected.observed_bytes, 3)
                self.assertEqual(selected.captured_prefix, b"ab")
                self.assertEqual(
                    selected.prefix_sha256,
                    "fb8e20fc2e4c3f248c60c39bd652f3c1347298bb977b8b4d5903b85055620603",
                )
                self.assertTrue(selected.limit_breached)
                self.assertFalse(snapshot.aggregate_limit_breached)
                self.assertEqual(snapshot.primary_failure, f"{stream}_limit")

    def test_aggregate_overflow_counts_discarded_bytes_and_keeps_both_facts(self):
        accounting = self.accounting(2, 4, 4)
        accounting.record_read("stdout", 3, data=b"abc")
        accounting.record_read("stderr", 2, data=b"xy")
        snapshot = accounting.snapshot()
        self.assertEqual(snapshot.stdout.observed_bytes, 3)
        self.assertEqual(snapshot.stdout.captured_prefix, b"ab")
        self.assertEqual(snapshot.stderr.observed_bytes, 2)
        self.assertEqual(snapshot.stderr.captured_prefix, b"xy")
        self.assertEqual(snapshot.observed_total_bytes, 5)
        self.assertEqual(snapshot.captured_total_bytes, 4)
        self.assertTrue(snapshot.stdout.limit_breached)
        self.assertTrue(snapshot.aggregate_limit_breached)
        self.assertEqual(snapshot.primary_failure, "stdout_limit")
        self.assertEqual(snapshot.secondary_failures, frozenset({"aggregate_limit"}))

    def test_aggregate_only_overflow_and_first_failure_order_are_sticky(self):
        aggregate_only = self.accounting(4, 4, 3)
        aggregate_only.record_read("stdout", 3, data=b"ab")
        self.assertEqual(aggregate_only.max_request_size("stderr"), 2)
        aggregate_only.record_read("stderr", 1, data=b"c")
        snapshot = aggregate_only.snapshot()
        self.assertEqual(snapshot.captured_total_bytes, 3)
        self.assertEqual(snapshot.observed_total_bytes, 3)
        self.assertFalse(snapshot.stdout.limit_breached)
        self.assertFalse(snapshot.stderr.limit_breached)
        self.assertFalse(snapshot.aggregate_limit_breached)
        # Reaching the cap is legal; the next one-byte observation crosses it.
        aggregate_only.record_read("stderr", 1, data=b"d")
        snapshot = aggregate_only.snapshot()
        self.assertEqual(snapshot.observed_total_bytes, 4)
        self.assertEqual(snapshot.captured_total_bytes, 3)
        self.assertTrue(snapshot.aggregate_limit_breached)
        self.assertEqual(snapshot.primary_failure, "aggregate_limit")

        # Reverse the event order: aggregate failure is primary before stdout
        # later crosses its own cap, even though that final read crosses both.
        reverse = self.accounting(2, 4, 4)
        reverse.record_read("stdout", 3, data=b"ab")
        reverse.record_read("stderr", 2, data=b"xy")
        reverse.record_read("stderr", 1, data=b"z")
        reverse.record_read("stdout", 1, data=b"c")
        snapshot = reverse.snapshot()
        self.assertEqual(snapshot.primary_failure, "aggregate_limit")
        self.assertEqual(
            snapshot.secondary_failures,
            frozenset({"stdout_limit"}),
        )
        self.assertEqual(snapshot.observed_total_bytes, 6)
        self.assertEqual(snapshot.captured_total_bytes, 4)

    def test_same_event_tie_and_unequal_remaining_budget(self):
        tied = self.accounting(2, 2, 2)
        self.assertEqual(tied.max_request_size("stdout"), 3)
        tied.record_read("stdout", 3, data=b"abc")
        snapshot = tied.snapshot()
        self.assertTrue(snapshot.stdout.limit_breached)
        self.assertTrue(snapshot.aggregate_limit_breached)
        self.assertEqual(snapshot.primary_failure, "stdout_limit")
        self.assertEqual(snapshot.secondary_failures, frozenset({"aggregate_limit"}))

        unequal = self.accounting(4, 4, 3)
        self.assertEqual(unequal.max_request_size("stdout"), 4)
        # A valid smaller request is accepted. The aggregate budget has the
        # smaller remaining allowance, and a later one-byte read crosses only it.
        unequal.record_read("stdout", 2, data=b"ab")
        self.assertEqual(unequal.max_request_size("stdout"), 2)
        unequal.record_read("stdout", 1, data=b"c")
        self.assertEqual(unequal.max_request_size("stdout"), 1)
        unequal.record_read("stdout", 1, data=b"d")
        snapshot = unequal.snapshot()
        self.assertEqual(snapshot.primary_failure, "aggregate_limit")
        self.assertFalse(snapshot.stdout.limit_breached)
        self.assertTrue(snapshot.aggregate_limit_breached)

    def test_invalid_read_events_do_not_mutate_any_snapshot_field(self):
        accounting = self.accounting(2, 2, 3)

        class StrSubclass(str):
            pass

        class BytesSubclass(bytes):
            def __len__(self):
                return 1

        invalid = (
            {"stream": "stdin", "requested_size": 1, "data": b"x"},
            {"stream": StrSubclass("stdout"), "requested_size": 1, "data": b"x"},
            {"stream": None, "requested_size": 1, "data": b"x"},
            {"stream": "stdout", "requested_size": True, "data": b"x"},
            {"stream": "stdout", "requested_size": 0, "data": b""},
            {"stream": "stdout", "requested_size": -1, "data": b"x"},
            {"stream": "stdout", "requested_size": 4, "data": b"x"},
            {"stream": "stdout", "requested_size": 1},
            {"stream": "stdout", "requested_size": 1, "data": None},
            {"stream": "stdout", "requested_size": 1, "data": 1},
            {"stream": "stdout", "requested_size": 1, "data": bytearray(b"x")},
            {"stream": "stdout", "requested_size": 1, "data": memoryview(b"x")},
            {"stream": "stdout", "requested_size": 1, "data": BytesSubclass(b"xy")},
            {"stream": "stdout", "requested_size": 1, "data": b"xy"},
            {"stream": "stdout", "requested_size": 1, "error_number": None},
            {"stream": "stdout", "requested_size": 1, "error_number": True},
            {"stream": "stdout", "requested_size": 1, "error_number": 0},
            {"stream": "stdout", "requested_size": 1, "error_number": -5},
            {
                "stream": "stdout",
                "requested_size": 1,
                "data": b"x",
                "error_number": 5,
            },
        )
        class IntSubclass(int):
            pass

        invalid = invalid + (
            {"stream": "stdout", "requested_size": IntSubclass(1), "data": b"x"},
            {"stream": "stdout", "requested_size": 1, "error_number": IntSubclass(5)},
        )
        for event in invalid:
            with self.subTest(event=event):
                self.assert_rejected_without_change(accounting, **event)

    def test_exact_64k_read_cap_and_oversized_request_refusal(self):
        exact = self.accounting(65536, 65536, 65536)
        self.assertEqual(exact.max_request_size("stdout"), 65536)
        self.assertEqual(exact.record_read("stdout", 65536, data=b"x" * 65536), "data")
        snapshot = exact.snapshot()
        self.assertEqual(snapshot.stdout.observed_bytes, 65536)
        self.assertEqual(snapshot.stdout.captured_prefix, b"x" * 65536)
        self.assertEqual(
            snapshot.stdout.prefix_sha256,
            "1f8745f0d2d1387ec1af2211a3cf417b2e9e885e853472649c1d979d0e9370e3",
        )
        too_large = self.accounting(65536, 65536, 65536)
        self.assert_rejected_without_change(
            too_large, stream="stdout", requested_size=65537, data=b"x"
        )

    def test_retry_errno_is_noop_and_eio_is_terminal_not_eof(self):
        accounting = self.accounting(3, 3, 6)
        accounting.record_read("stdout", 2, data=b"\x00\xff")
        before_retry = accounting.snapshot()
        for error_number in (errno.EINTR, errno.EAGAIN, errno.EWOULDBLOCK):
            with self.subTest(error_number=error_number):
                self.assertEqual(
                    accounting.record_read("stdout", 2, error_number=error_number),
                    "retry",
                )
                self.assertEqual(accounting.snapshot(), before_retry)
        self.assertEqual(accounting.record_read("stdout", 2, error_number=errno.EIO), "error")
        after_error = accounting.snapshot()
        self.assertEqual(after_error.stdout.captured_prefix, b"\x00\xff")
        self.assertEqual(after_error.stdout.error_number, errno.EIO)
        self.assertFalse(after_error.stdout.eof)
        self.assertEqual(after_error.primary_failure, "stdout_read_error")
        self.assert_rejected_without_change(
            accounting, stream="stdout", requested_size=1, data=b"x"
        )
        accounting.record_read("stderr", 1, data=b"")
        after_sibling_eof = accounting.snapshot()
        self.assertTrue(after_sibling_eof.stderr.eof)
        self.assertEqual(after_sibling_eof.primary_failure, "stdout_read_error")

    def test_earlier_prefix_snapshot_is_stable_after_more_data(self):
        accounting = self.accounting(4, 4, 8)
        accounting.record_read("stdout", 2, data=b"a")
        earlier = accounting.snapshot()
        self.assertEqual(earlier.stdout.captured_prefix, b"a")
        self.assertEqual(
            earlier.stdout.prefix_sha256,
            "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb",
        )
        accounting.record_read("stdout", 2, data=b"bc")
        current = accounting.snapshot()
        self.assertEqual(earlier.stdout.captured_prefix, b"a")
        self.assertEqual(
            earlier.stdout.prefix_sha256,
            "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb",
        )
        self.assertEqual(current.stdout.captured_prefix, b"abc")
        self.assertEqual(
            current.stdout.prefix_sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        )

    def test_terminal_duplicates_and_sibling_terminal_events_preserve_first_failure(self):
        accounting = self.accounting(4, 4, 6)
        accounting.record_read("stdout", 1, error_number=errno.EIO)
        before = accounting.snapshot()
        self.assert_rejected_without_change(
            accounting, stream="stdout", requested_size=1, data=b""
        )
        self.assertEqual(accounting.snapshot(), before)
        self.assert_rejected_without_change(
            accounting, stream="stdout", requested_size=1, error_number=errno.EAGAIN
        )
        accounting.record_read("stderr", 1, data=b"")
        after_eof = accounting.snapshot()
        self.assertTrue(after_eof.stderr.eof)
        self.assert_rejected_without_change(
            accounting, stream="stderr", requested_size=1, data=b""
        )
        self.assertEqual(after_eof.primary_failure, "stdout_read_error")

        sibling_error = self.accounting(4, 4, 6)
        sibling_error.record_read("stdout", 1, error_number=errno.EIO)
        sibling_error.record_read("stderr", 1, error_number=errno.EBADF)
        snapshot = sibling_error.snapshot()
        self.assertEqual(snapshot.primary_failure, "stdout_read_error")
        self.assertEqual(snapshot.secondary_failures, frozenset({"stderr_read_error"}))


if __name__ == "__main__":
    unittest.main()
