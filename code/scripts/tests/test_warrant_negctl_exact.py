"""Tests for D174's opt-in strict direct-executable TAP mode."""

from __future__ import annotations

import contextlib
import io
import pathlib
import sys
import tempfile
import types
import unittest
import unittest.mock

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))

import warrant_negctl as negctl

TARGET = "warrant/vos_sched_fp_bitmap/exhaustive/canon_init"
GOOD = f"TAP version 14\n1..2\nok 1 - sibling\nnot ok 2 - {TARGET}\n".encode()
NATIVE_SUPERVISION_HOST = sys.platform == "linux" or sys.platform == "win32"


class ExactGeneratedJudge(unittest.TestCase):
    def judge(
        self,
        text: bytes = GOOD,
        code: int = 1,
        stderr: bytes = b"",
        expected_failure_id: str = TARGET,
    ):
        return negctl.judge_exact_generated(code, text, stderr, expected_failure_id)

    def test_exact_failure_with_complete_plan_passes(self):
        self.assertEqual(self.judge(), [])

    def test_only_normal_tf01_failure_exit_is_accepted(self):
        for code in (0, 2, 70, -9, 101):
            with self.subTest(code=code):
                self.assertTrue(any("exit status 1" in p for p in self.judge(code=code)))

    def test_expected_point_must_be_exact_non_todo_failure(self):
        for text in (
            f"1..1\nok 1 - {TARGET}\n".encode(),
            f"1..1\nnot ok 1 - {TARGET} # TODO\n".encode(),
            f"1..1\nnot ok 1 - {TARGET} # SKIP unavailable\n".encode(),
            b"1..1\nnot ok 1 - sibling\n",
        ):
            with self.subTest(text=text):
                self.assertTrue(self.judge(text))

    def test_rejects_bailout_in_either_stream(self):
        self.assertTrue(self.judge(stderr=b"diagnostic Bail out!\n"))
        self.assertTrue(self.judge(text=GOOD + b"Bail out!\n"))

    def test_rejects_incomplete_duplicate_and_misnumbered_points(self):
        cases = (
            b"1..2\nnot ok 1 - x\n",
            b"1..2\nnot ok 1 - x\nok 1 - y\n",
            f"1..2\nnot ok 1 - x\nnot ok 2 - {TARGET}\nok 3 - extra\n".encode(),
        )
        for text in cases:
            with self.subTest(text=text):
                self.assertTrue(self.judge(text))

    def test_unbounded_or_noncanonical_numbers_are_rejected_before_integer_work(self):
        huge = b"9" * 20_000
        self.assertTrue(self.judge(b"1.." + huge + b"\n"))
        self.assertTrue(self.judge(b"1..1\nnot ok 0001 - " + TARGET.encode() + b"\n"))
        self.assertTrue(self.judge(b"1..1\nnot ok +1 - " + TARGET.encode() + b"\n"))

    def test_malformed_non_ascii_plan_or_point_cannot_hide_beside_valid_target(self):
        expected = GOOD + "1..\u0661\nok \u0662 - hidden\n".encode()
        problems = self.judge(expected)
        self.assertTrue(any("non-ASCII plan" in p for p in problems))
        self.assertTrue(any("non-ASCII point" in p for p in problems))

    def test_malformed_numeric_suffix_cannot_hide_beside_valid_target(self):
        problems = self.judge(GOOD + b"ok 3garbage - stray\n")
        self.assertTrue(any("malformed numeric token" in p for p in problems))

    def test_judge_revalidates_expected_id(self):
        self.assertTrue(self.judge(expected_failure_id="warrant/雪/exhaustive/x"))

    def test_line_and_count_caps_precede_parsing(self):
        too_long = b"x" * (negctl._EXACT_LINE_MAX_BYTES + 1)
        self.assertTrue(any("line exceeds" in p for p in self.judge(b"1..1\n" + too_long)))
        too_many = b"\n" * (negctl._EXACT_LINE_MAX_COUNT + 1)
        self.assertTrue(any("65,536 lines" in p for p in self.judge(too_many)))


class ExactGeneratedRunner(unittest.TestCase):
    def main(self, output: bytes, code: int = 1):
        child = [
            sys.executable,
            "-c",
            "import sys; sys.stdout.buffer.write(" + repr(output) + "); sys.exit(" + str(code) + ")",
        ]
        stdout = io.StringIO()
        with contextlib.redirect_stdout(stdout):
            status = negctl.main(["--exact-generated", "--expect-failure-id", TARGET, "--", *child])
        return status, stdout.getvalue()

    @unittest.skipUnless(
        NATIVE_SUPERVISION_HOST,
        "exact child supervision is supported only on native Linux and Windows",
    )
    def test_direct_child_and_exact_mode_succeed(self):
        status, output = self.main(GOOD)
        self.assertEqual(status, 0, output)

    @unittest.skipUnless(
        NATIVE_SUPERVISION_HOST,
        "exact child supervision is supported only on native Linux and Windows",
    )
    def test_exit_zero_is_not_a_detection(self):
        status, output = self.main(GOOD, 0)
        self.assertEqual(status, 1)
        self.assertIn("exit status 1", output)

    @unittest.skipUnless(
        NATIVE_SUPERVISION_HOST,
        "exact child supervision is supported only on native Linux and Windows",
    )
    def test_capture_limit_kills_and_rejects_child(self):
        old_limit = negctl._EXACT_STREAM_MAX_BYTES
        negctl._EXACT_STREAM_MAX_BYTES = 128
        try:
            status, output = self.main(b"x" * 4096)
        finally:
            negctl._EXACT_STREAM_MAX_BYTES = old_limit
        self.assertEqual(status, 1)
        self.assertIn("captured TAP stream exceeds", output)

    @unittest.skipUnless(
        NATIVE_SUPERVISION_HOST,
        "exact child supervision is supported only on native Linux and Windows",
    )
    def test_bounded_supervisor_stops_child_on_stream_overflow(self):
        child = [
            sys.executable,
            "-c",
            "import sys, time; sys.stdout.buffer.write(b'x' * 4096); sys.stdout.flush(); time.sleep(30)",
        ]
        result = negctl.run_command_bounded(child, 5, max_stream_bytes=128)
        self.assertTrue(result[5], result)
        self.assertTrue(result[6], result)

    def test_exact_mode_does_not_claim_exit_status_after_spawn_failure(self):
        with unittest.mock.patch.object(
            negctl,
            "run_command_bounded",
            return_value=(-1, GOOD, b"", "supervisor lost reliable exit status", False, False, True, None),
        ):
            stdout = io.StringIO()
            with contextlib.redirect_stdout(stdout):
                status = negctl.main(
                    ["--exact-generated", "--expect-failure-id", TARGET, "--", sys.executable, "-c", "pass"]
                )
        self.assertEqual(status, 1)
        self.assertIn("negctl: exit status: unavailable", stdout.getvalue())
        self.assertNotIn("none (not started)", stdout.getvalue())
        self.assertIn("---- captured stdout ----", stdout.getvalue())

    def test_exact_mode_requires_expected_id(self):
        with self.assertRaises(SystemExit) as caught:
            negctl.main(["--exact-generated", "--", sys.executable, "-c", "pass"])
        self.assertEqual(caught.exception.code, 2)

    @unittest.skipUnless(
        NATIVE_SUPERVISION_HOST,
        "exact child supervision is supported only on native Linux and Windows",
    )
    def test_exact_mode_ignores_legacy_timeout_override(self):
        with unittest.mock.patch.dict("os.environ", {"WARRANT_NEGCTL_TIMEOUT_SECS": "0.01"}):
            status, output = self.main(GOOD)
        self.assertEqual(status, 0, output)

    @unittest.skipUnless(
        NATIVE_SUPERVISION_HOST,
        "exact child supervision is supported only on native Linux and Windows",
    )
    def test_exact_mode_writes_raw_capture_only_to_named_private_run_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            private = pathlib.Path(temporary).resolve(strict=True)
            tap = private / "control-01.tap"
            stderr = private / "control-01.stderr"
            environment = {
                "VOS_D174_PRIVATE_DIR": str(private),
                "VOS_D174_CONTROL_TAP_FILE": str(tap),
                "VOS_D174_CONTROL_STDERR_FILE": str(stderr),
            }
            with unittest.mock.patch.dict("os.environ", environment):
                status, output = self.main(GOOD)
            self.assertEqual(status, 0, output)
            self.assertEqual(tap.read_bytes(), GOOD)
            self.assertEqual(stderr.read_bytes(), b"")

    def test_unsupported_host_refuses_without_starting_a_child(self):
        child = [sys.executable, "-c", "raise SystemExit(99)"]
        with (
            unittest.mock.patch.object(
                negctl, "sys", types.SimpleNamespace(platform="darwin")
            ),
            unittest.mock.patch.object(
                negctl, "os", types.SimpleNamespace(name="posix")
            ),
            unittest.mock.patch.object(negctl.subprocess, "Popen") as popen,
        ):
            result = negctl.run_command_bounded(child, 5)
        self.assertEqual(
            result,
            (
                -1,
                b"",
                b"",
                "exact-generated process supervision supports Linux and Windows",
                False,
                False,
                False,
                None,
            ),
        )
        popen.assert_not_called()

    def test_exact_mode_refuses_partial_capture_configuration(self):
        with tempfile.TemporaryDirectory() as temporary:
            private = pathlib.Path(temporary).resolve(strict=True)
            with unittest.mock.patch.dict(
                "os.environ",
                {
                    "VOS_D174_PRIVATE_DIR": str(private),
                    "VOS_D174_CONTROL_TAP_FILE": str(private / "control-01.tap"),
                },
            ):
                status, output = self.main(GOOD)
            self.assertEqual(status, 1)
            self.assertIn("raw control capture", output)


if __name__ == "__main__":
    unittest.main()
