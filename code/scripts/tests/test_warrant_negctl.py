"""Tests for code/scripts/warrant_negctl.py (WD-HARN1c).

Every fake sabotage command is a tiny Python child process (``sys.executable
-c ...``), so the suite needs no shell, no ``sed``, no ``grep`` and no CRLF
checkout: it runs unchanged on Linux, macOS and Windows.  That matters because
the Windows ``findstr`` lines this script replaces had never had their
bail-out branch executed on any machine.
"""

from __future__ import annotations

import contextlib
import io
import os
import pathlib
import sys
import tempfile
import time
import unittest
import unittest.mock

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


if __name__ == "__main__":
    unittest.main()
