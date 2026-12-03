"""Unit tests for the public-input boundary; no native toolchain is required."""

import importlib.util
import io
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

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
            native.run_native(self.stage, "sample", ["native"], timeout=123)
        self.assertEqual(
            run.call_args.kwargs["env"], {"PATH": "/usr/bin:/bin", "LC_ALL": "C.UTF-8"}
        )
        self.assertEqual(run.call_args.kwargs["timeout"], 123)

    def test_export_only_named_valid_artifacts(self):
        book = self.artifacts()
        (book / "book.aux").write_text("not exported")
        native.export_outputs(self.stage, "sample", self.book, self.repo)
        self.assertEqual((self.book / "book.pdf").read_bytes(), b"%PDF-1.5\nfixture")
        self.assertEqual((self.book / "book.log").read_text(), "native log")
        self.assertFalse((self.book / "book.aux").exists())
        self.assertEqual((self.book / "book.tex").read_text(), "ordinary public book")

    def test_invalid_output_prevents_any_export(self):
        book = self.artifacts()
        (book / "book.pdf").write_text("not PDF")
        with self.assertRaisesRegex(ValueError, "invalid native artifact"):
            native.export_outputs(self.stage, "sample", self.book, self.repo)
        self.assertFalse((self.book / "book.log").exists())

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
            self.assertRaisesRegex(RuntimeError, "no host fallback"),
        ):
            native.run_native(self.stage, "sample", ["/usr/bin/true"])
        self.assertEqual(run.call_count, 1)


if __name__ == "__main__":
    unittest.main()
