"""Unit tests for the public-input boundary; no native toolchain is required."""

import importlib.util
import io
import json
import os
import signal
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

ROOT = Path(__file__).resolve().parents[3]
SPEC = importlib.util.spec_from_file_location(
    "book_native_sandbox",
    Path(__file__).resolve().parents[1] / "book_native_sandbox.py",
)
native = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(native)


class NativeSandbox(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        subprocess.run(["git", "init", "-q", str(self.repo)], check=True)
        self.books = self.repo / "books"
        self.book = self.books / "sample/book"
        self.book.mkdir(parents=True)
        rc = self.repo / "code/scripts/latexmk-safe.rc"
        rc.parent.mkdir(parents=True)
        rc.write_text("trusted rc")
        (self.book / "book.tex").write_text("ordinary public book")
        subprocess.run(["git", "-C", str(self.repo), "add", "."], check=True)
        self.stage = self.root / "stage"

    def prepare(self, **kwargs):
        native.prepare(self.stage, self.repo, self.books, "sample", None, **kwargs)

    def artifacts(self):
        self.prepare()
        book = self.stage / "work/sample/book"
        (book / "book.pdf").write_bytes(b"%PDF-1.5\nfixture")
        (book / "book.log").write_bytes(b"native log")
        return book

    def test_only_tracked_public_inputs_are_staged(self):
        (self.book / "private.tex").write_text("untracked private note")
        (self.book / ".env").write_text("secret")
        (self.book / "latexmkrc").write_text("executable")
        (self.book / "book.pdf").write_text("stale output")
        self.prepare()
        output = self.stage / "work/sample/book"
        self.assertEqual(sorted(p.name for p in output.iterdir()), ["book.tex"])
        self.assertEqual(
            (self.stage / "trusted/latexmk-safe.rc").read_text(), "trusted rc"
        )

    def test_explicit_static_fixture_allows_public_untracked_input(self):
        (self.book / "allowed.tex").write_text("static fixture")
        self.prepare(fixture=True)
        self.assertTrue((self.stage / "work/sample/book/allowed.tex").exists())

    def test_generated_tex_overlays_public_inputs(self):
        generated = self.root / "generated"
        generated.mkdir()
        (generated / "book.tex").write_text("derived root")
        (generated / "chapter-modalities.tex").write_text("derived modalities")
        (generated / "latexmkrc").write_text("never copy")
        native.prepare(self.stage, self.repo, self.books, "sample", generated)
        self.assertEqual(
            (self.stage / "work/sample/book/book.tex").read_text(), "derived root"
        )
        self.assertFalse((self.stage / "work/sample/book/latexmkrc").exists())

    def test_symlink_inputs_and_linked_roots_are_refused(self):
        (self.book / "link.tex").symlink_to(self.book / "book.tex")
        with self.assertRaisesRegex(ValueError, "symlink"):
            self.prepare()

    def test_symlink_ancestor_is_refused(self):
        linked = self.root / "linked"
        linked.symlink_to(self.book, target_is_directory=True)
        with self.assertRaisesRegex(ValueError, "symlink"):
            native.regular_bytes(linked / "book.tex")

    def test_special_files_are_refused_without_blocking(self):
        import os

        fifo = self.book / "pipe.tex"
        os.mkfifo(fifo)
        with self.assertRaisesRegex(ValueError, "regular"):
            native.regular_bytes(fifo)

    def test_invalid_tracks_and_figure_paths_are_refused(self):
        for track in ("../sample", "-help", "sample/book", ""):
            with self.subTest(track=track), self.assertRaises(ValueError):
                native.validate_track(track)
        for figure in ("../secret.svg", "/tmp/private.svg", "figures/a.png", ""):
            with self.subTest(figure=figure), self.assertRaises(ValueError):
                native.figure_command("rsvg", figure)

    def test_converter_paths_cannot_be_options_or_decoder_prefixes(self):
        self.assertIn("./-odd.svg", native.figure_command("inkscape", "-odd.svg"))
        self.assertIn(
            "svg:./mvg:odd.svg", native.figure_command("magick", "mvg:odd.svg")
        )
        self.assertIn(
            "--output=./figures/a.pdf", native.figure_command("rsvg", "figures/a.svg")
        )
        with self.assertRaises(ValueError):
            native.figure_command("unknown", "a.svg")

    def test_command_has_private_namespaces_and_no_checkout_mount(self):
        with patch.object(native.shutil, "which", return_value="/usr/bin/bwrap"):
            command = native.sandbox_command(self.stage, "sample", ["/usr/bin/true"])
        for flag in (
            "--unshare-all",
            "--clearenv",
            "--die-with-parent",
            "--new-session",
        ):
            self.assertIn(flag, command)
        self.assertNotIn(str(self.repo), command)
        self.assertNotIn("/home", command)
        self.assertNotIn("/etc", command)
        self.assertIn("/work/_fonts", command)
        self.assertNotIn("--as-pid-1", command)
        self.assertEqual(command[-2:], ["--", "/usr/bin/true"])

    def test_missing_boundary_does_not_fall_back(self):
        with (
            patch.object(native.shutil, "which", return_value=None),
            self.assertRaisesRegex(RuntimeError, "no host fallback"),
        ):
            native.sandbox_command(self.stage, "sample", ["/usr/bin/true"])

    def test_launcher_environment_is_cleared_and_timeout_is_finite(self):
        with (
            patch.object(native, "sandbox_command", return_value=["boundary"]),
            patch.object(native.subprocess, "run") as run,
        ):
            native.execute_boundary(self.stage, "sample", ["native"], timeout=123)
        self.assertEqual(
            run.call_args.kwargs["env"], {"PATH": "/usr/bin:/bin", "LC_ALL": "C.UTF-8"}
        )
        self.assertEqual(run.call_args.kwargs["timeout"], 123)
        self.assertEqual(run.call_args.kwargs["stdin"], subprocess.DEVNULL)

    def test_export_only_named_valid_artifacts(self):
        book = self.artifacts()
        (book / "book.aux").write_text("not exported")
        native.export_outputs(self.stage, "sample", self.book, self.repo)
        self.assertEqual((self.book / "book.pdf").read_bytes(), b"%PDF-1.5\nfixture")
        self.assertEqual((self.book / "book.log").read_text(), "native log")
        self.assertFalse((self.book / "book.aux").exists())
        self.assertEqual((self.book / "book.tex").read_text(), "ordinary public book")

    def test_large_native_artifact_export_has_bounded_host_memory(self):
        book = self.artifacts()
        size = 128 * 1024 * 1024
        with (book / "book.pdf").open("wb") as stream:
            stream.write(b"%PDF-1.7\n")
            stream.truncate(size)
        # Limit only a fresh child, never this test runner or the host. The old
        # whole-file read cannot fit; fixed chunks can copy this sparse output.
        code = """import importlib.util,resource,sys
from pathlib import Path
spec=importlib.util.spec_from_file_location('native',sys.argv[1])
native=importlib.util.module_from_spec(spec); spec.loader.exec_module(native)
resource.setrlimit(resource.RLIMIT_AS,(64*1024*1024,64*1024*1024))
native.export_outputs(Path(sys.argv[2]),'sample',Path(sys.argv[3]),Path(sys.argv[4]))
"""
        result = subprocess.run(
            [
                sys.executable,
                "-c",
                code,
                str(SPEC.origin),
                str(self.stage),
                str(self.book),
                str(ROOT),
            ],
            capture_output=True,
            text=True,
            check=False,
            timeout=60,
        )
        self.assertEqual(result.returncode, 0, result.stderr[-3000:])
        self.assertEqual((self.book / "book.pdf").stat().st_size, size)
        with (self.book / "book.pdf").open("rb") as stream:
            self.assertEqual(stream.read(5), b"%PDF-")
        self.assertEqual((self.book / "book.log").read_text(), "native log")

    def test_invalid_output_prevents_any_export(self):
        book = self.artifacts()
        (book / "book.pdf").write_text("not PDF")
        with self.assertRaisesRegex(ValueError, "invalid native artifact"):
            native.export_outputs(self.stage, "sample", self.book, self.repo)
        self.assertFalse((self.book / "book.log").exists())

    def test_invalid_second_output_prevents_first_output_export(self):
        book = self.artifacts()
        (book / "book.log").write_bytes(b"")
        with self.assertRaisesRegex(ValueError, "invalid native artifact: book.log"):
            native.export_outputs(self.stage, "sample", self.book, self.repo)
        self.assertFalse((self.book / "book.pdf").exists())

    def test_second_copy_failure_preserves_originals_and_cleans_temporary_files(self):
        self.artifacts()
        (self.book / "book.pdf").write_bytes(b"%PDF-previous")
        (self.book / "book.log").write_text("previous log")
        original_copy = native.shutil.copyfileobj
        calls = 0

        def fail_second(source, target, length):
            nonlocal calls
            calls += 1
            if calls == 2:
                raise OSError("test-owned second copy failure")
            return original_copy(source, target, length)

        with (
            patch.object(native.shutil, "copyfileobj", side_effect=fail_second),
            self.assertRaises(OSError),
        ):
            native.export_outputs(self.stage, "sample", self.book, self.repo)
        self.assertEqual((self.book / "book.pdf").read_bytes(), b"%PDF-previous")
        self.assertEqual((self.book / "book.log").read_text(), "previous log")
        self.assertEqual(list(self.book.glob(".books-export-*")), [])

    def test_linked_output_or_destination_is_refused(self):
        book = self.artifacts()
        (self.book / "book.pdf").symlink_to(self.root / "sentinel")
        with self.assertRaisesRegex(ValueError, "symlink export"):
            native.export_outputs(self.stage, "sample", self.book, self.repo)
        (self.book / "book.pdf").unlink()
        (book / "book.log").unlink()
        (book / "book.log").symlink_to(self.book / "book.tex")
        with self.assertRaisesRegex(ValueError, "symlink"):
            native.export_outputs(self.stage, "sample", self.book, self.repo)

    def test_tracked_artifacts_cannot_be_overwritten(self):
        self.artifacts()
        (self.book / "book.log").write_text("authored sentinel")
        subprocess.run(
            ["git", "-C", str(self.repo), "add", "-f", "books/sample/book/book.log"],
            check=True,
        )
        with self.assertRaisesRegex(ValueError, "tracked artifact"):
            native.export_outputs(self.stage, "sample", self.book, self.repo)
        self.assertFalse((self.book / "book.pdf").exists())
        self.assertEqual((self.book / "book.log").read_text(), "authored sentinel")

    def test_cli_dispatches_only_fixed_native_commands(self):
        base = ["sandbox", "compile", "--stage", str(self.stage), "--track", "sample"]
        with (
            patch.object(native.sys, "argv", base),
            patch.object(native, "run_native") as run,
        ):
            native.main()
            self.assertEqual(run.call_args.args[2][0], "/usr/bin/latexmk")
            self.assertIn("-norc", run.call_args.args[2])
        figure = [
            "sandbox",
            "figure",
            "--stage",
            str(self.stage),
            "--track",
            "sample",
            "--converter",
            "rsvg",
            "--figure",
            "figures/a.svg",
        ]
        with (
            patch.object(native.sys, "argv", figure),
            patch.object(native, "run_native") as run,
        ):
            native.main()
            self.assertEqual(run.call_args.args[2][0], "/usr/bin/rsvg-convert")
            self.assertEqual(run.call_args.kwargs["timeout"], 120)
        for action, method, flags in (
            (
                "prepare",
                "prepare",
                ["--repo", str(self.repo), "--books", str(self.books)],
            ),
            (
                "export",
                "export_outputs",
                ["--repo", str(self.repo), "--destination", str(self.book)],
            ),
        ):
            args = [
                "sandbox",
                action,
                "--stage",
                str(self.stage),
                "--track",
                "sample",
                *flags,
            ]
            with (
                self.subTest(action=action),
                patch.object(native.sys, "argv", args),
                patch.object(native, method) as dispatched,
            ):
                native.main()
                dispatched.assert_called_once()

    def test_cli_requires_inputs_for_each_action(self):
        for action in ("prepare", "figure", "export"):
            args = ["sandbox", action, "--stage", str(self.stage), "--track", "sample"]
            with (
                self.subTest(action=action),
                patch.object(native.sys, "argv", args),
                patch.object(native.sys, "stderr", io.StringIO()),
                self.assertRaises(SystemExit),
            ):
                native.main()

    def test_native_failure_cannot_run_a_host_fallback(self):
        failure = subprocess.CalledProcessError(1, ["boundary"])
        with (
            patch.object(native, "sandbox_command", return_value=["boundary"]),
            patch.object(native.subprocess, "run", side_effect=failure) as run,
            self.assertRaises(subprocess.CalledProcessError),
        ):
            native.execute_boundary(self.stage, "sample", ["/usr/bin/true"], 900)
        self.assertEqual(run.call_count, 1)

    def worker_result(self, result, returncode=0, waits=None):
        process = MagicMock()
        process.wait.return_value = returncode
        if waits is not None:
            process.wait.side_effect = waits
        process.poll.return_value = None

        def launch(argv, **kwargs):
            payload = (
                result if isinstance(result, bytes) else json.dumps(result).encode()
            )
            os.write(kwargs["pass_fds"][0], payload)
            return process

        return process, patch.object(native.subprocess, "Popen", side_effect=launch)

    def test_worker_launch_is_isolated_and_has_a_finite_outer_budget(self):
        process, context = self.worker_result({"kind": "success"})
        with context as launch:
            native.run_native(self.stage, "sample", ["/usr/bin/true"], timeout=123)
        argv = launch.call_args.args[0]
        self.assertEqual(argv[1:3], ["-I", "-S"])
        self.assertEqual(argv[argv.index("--expected-parent") + 1], str(os.getpid()))
        self.assertEqual(launch.call_args.kwargs["stdin"], subprocess.DEVNULL)
        self.assertTrue(launch.call_args.kwargs["close_fds"])
        self.assertEqual(
            launch.call_args.kwargs["env"],
            {"PATH": native.SYSTEM_PATH, "LC_ALL": "C.UTF-8"},
        )
        process.wait.assert_called_once_with(
            timeout=123 + native.SUPERVISOR_GRACE_SECONDS
        )

    def test_worker_result_distinguishes_failure_and_timeout(self):
        cases = [
            ({"kind": "timeout"}, 1, subprocess.TimeoutExpired),
            ({"kind": "native_failure", "returncode": 7}, 1, RuntimeError),
            ({"kind": "supervisor_failure"}, 1, RuntimeError),
            ({"kind": "success"}, 1, RuntimeError),
            ({"kind": "timeout"}, 0, RuntimeError),
            ({"kind": "unknown"}, 0, RuntimeError),
            ([], 0, RuntimeError),
            (b"not a complete report", 0, RuntimeError),
        ]
        for result, code, error in cases:
            _, context = self.worker_result(result, code)
            with (
                self.subTest(result=result, code=code),
                context,
                self.assertRaises(error),
            ):
                native.run_native(self.stage, "sample", ["/usr/bin/true"], timeout=1)

    def test_outer_timeout_cancels_and_never_reports_native_success(self):
        expired = subprocess.TimeoutExpired(["worker"], 1)
        process, context = self.worker_result({"kind": "success"}, waits=[expired, 0])
        with context, self.assertRaisesRegex(RuntimeError, "cleanup budget"):
            native.run_native(self.stage, "sample", ["/usr/bin/true"], timeout=1)
        process.terminate.assert_called_once()

    def test_caller_interrupt_requests_worker_cleanup(self):
        process, context = self.worker_result(
            {"kind": "success"}, waits=[KeyboardInterrupt(), 0]
        )
        with context, self.assertRaises(KeyboardInterrupt):
            native.run_native(self.stage, "sample", ["/usr/bin/true"], timeout=1)
        process.terminate.assert_called_once()

    def test_worker_cleanup_has_a_finite_forced_failure_path(self):
        process = MagicMock()
        process.poll.return_value = None
        process.wait.side_effect = subprocess.TimeoutExpired(["worker"], 1)
        with self.assertRaisesRegex(RuntimeError, "cleanup remains unresolved"):
            native.stop_supervisor(process)
        process.terminate.assert_called_once()
        process.kill.assert_called_once()

    def test_finished_worker_needs_no_cancellation(self):
        process = MagicMock()
        process.poll.return_value = 0
        native.stop_supervisor(process)
        process.terminate.assert_not_called()

    def test_invalid_worker_inputs_cannot_start_a_process(self):
        for timeout in (0, -1, float("inf"), float("nan")):
            with self.subTest(timeout=timeout), self.assertRaises(ValueError):
                native.run_native(self.stage, "sample", ["native"], timeout=timeout)
        with self.assertRaises(ValueError):
            native.run_native(self.stage, "sample", [])

    def supervisor_result(
        self, execution_error=None, cleanup_error=None, setup_error=None
    ):
        read_fd, write_fd = os.pipe()
        try:
            with (
                patch.object(native, "configure_supervisor", side_effect=setup_error),
                patch.object(
                    native, "execute_boundary", side_effect=execution_error
                ) as execute,
                patch.object(
                    native, "reap_owned_children", side_effect=cleanup_error
                ) as reap,
                patch.object(native.signal, "signal"),
            ):
                code = native.supervise_native(
                    self.stage, "sample", ["native"], 123, os.getpid(), write_fd
                )
            result = json.loads(os.read(read_fd, 4096))
            reap.assert_called_once()
            if setup_error is not None:
                execute.assert_not_called()
            return code, result
        finally:
            os.close(read_fd)
            os.close(write_fd)

    def test_supervisor_reports_only_after_cleanup(self):
        self.assertEqual(self.supervisor_result(), (0, {"kind": "success"}))
        code, result = self.supervisor_result(cleanup_error=RuntimeError("not reaped"))
        self.assertEqual((code, result["kind"]), (1, "supervisor_failure"))

    def test_supervisor_classifies_native_and_setup_failures(self):
        for error, kind in [
            (subprocess.TimeoutExpired(["native"], 123), "timeout"),
            (subprocess.CalledProcessError(7, ["native"]), "native_failure"),
            (OSError("launch failed"), "supervisor_failure"),
        ]:
            with self.subTest(error=error):
                code, result = self.supervisor_result(execution_error=error)
                self.assertEqual((code, result["kind"]), (1, kind))
        self.assertEqual(
            self.supervisor_result(setup_error=OSError("prctl failed"))[1]["kind"],
            "supervisor_failure",
        )

    def test_supervisor_parent_binding_and_checked_prctl(self):
        with (
            patch.object(native.signal, "signal"),
            patch.object(native, "prctl") as call,
        ):
            native.configure_supervisor(os.getppid())
            self.assertEqual(call.call_args_list[0].args, (36, 1))
            self.assertEqual(call.call_args_list[1].args, (1, signal.SIGTERM))
            with self.assertRaises(InterruptedError):
                native.configure_supervisor(-1)
        libc = MagicMock()
        libc.prctl.return_value = -1
        with (
            patch.object(native.ctypes, "CDLL", return_value=libc),
            self.assertRaises(OSError),
        ):
            native.prctl(36, 1)
        libc.prctl.return_value = 0
        with patch.object(native.ctypes, "CDLL", return_value=libc):
            native.prctl(36, 1)

    def test_reaper_signals_only_unreaped_owned_children(self):
        owned = MagicMock(name="owned")
        owned.name = "123"
        owned.__truediv__.return_value.read_bytes.return_value = (
            b"123 (name)\xff)) R 456 1 1"
        )
        other = MagicMock(name="other")
        other.name = "124"
        other.__truediv__.return_value.read_bytes.return_value = (
            b"124 (other) R 789 1 1"
        )
        transient = MagicMock(name="transient")
        transient.name = "125"
        transient.__truediv__.return_value.read_bytes.side_effect = ProcessLookupError()
        proc = SimpleNamespace(iterdir=lambda: [owned, other, transient])
        with (
            patch.object(native, "Path", return_value=proc),
            patch.object(native.os, "getpid", return_value=456),
            patch.object(
                native.os,
                "waitpid",
                side_effect=[(0, 0), (123, 0), ChildProcessError()],
            ),
            patch.object(native.os, "kill") as kill,
            patch.object(native.time, "sleep"),
        ):
            native.reap_owned_children()
        kill.assert_called_once_with(123, signal.SIGKILL)

    def test_reaper_fails_closed_when_children_do_not_exit(self):
        with (
            patch.object(native, "Path", return_value=SimpleNamespace(iterdir=list)),
            patch.object(native.os, "waitpid", return_value=(0, 0)),
            patch.object(native.time, "monotonic", side_effect=[0, 11]),
            self.assertRaisesRegex(RuntimeError, "could not confirm child cleanup"),
        ):
            native.reap_owned_children()

    def test_cancelled_supervisor_and_closed_report_never_succeed(self):
        with self.assertRaises(InterruptedError):
            native.cancel_supervisor(signal.SIGTERM, None)
        read_fd, write_fd = os.pipe()
        os.close(read_fd)
        try:
            with (
                patch.object(native, "configure_supervisor"),
                patch.object(native, "execute_boundary"),
                patch.object(native, "reap_owned_children") as reap,
                patch.object(native.signal, "signal"),
            ):
                code = native.supervise_native(
                    self.stage, "sample", ["native"], 1, os.getpid(), write_fd
                )
            self.assertEqual(code, 1)
            reap.assert_called_once()
        finally:
            os.close(write_fd)

    def test_private_worker_cli_validates_its_payload(self):
        base = ["sandbox", "supervise", "--stage", str(self.stage), "--track", "sample"]
        options = [
            "--expected-parent",
            str(os.getpid()),
            "--status-fd",
            "99",
            "--command",
        ]
        with (
            patch.object(native.sys, "argv", [*base, *options, '["native"]']),
            patch.object(native, "supervise_native", return_value=0) as supervise,
            self.assertRaises(SystemExit) as result,
        ):
            native.main()
        self.assertEqual(result.exception.code, 0)
        self.assertEqual(supervise.call_args.args[2], ["native"])
        for args in [
            base,
            [*base, *options, "[]"],
            [*base, *options, "{}"],
            [*base, *options, "[1]"],
            [*base, *options, '["native"]', "--timeout", "nan"],
        ]:
            with (
                self.subTest(args=args),
                patch.object(native.sys, "argv", args),
                patch.object(native.sys, "stderr", io.StringIO()),
                patch.object(native, "supervise_native") as supervise,
                self.assertRaises(SystemExit),
            ):
                native.main()
            supervise.assert_not_called()


if __name__ == "__main__":
    unittest.main()
