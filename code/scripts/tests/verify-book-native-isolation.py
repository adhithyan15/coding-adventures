#!/usr/bin/env python3
"""Observe Linux Books isolation using real native tools and owned sentinels.

This explicit suite is intentionally separate from lightweight unit discovery.
The unrestricted PDF control establishes the native read that paranoid TeX
alone cannot stop. Its sentinel is in an attached stream, not visible text.
"""

import importlib.util
import json
import os
import re
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import zlib
from contextlib import nullcontext
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[3]
DRIVER = ROOT / "code/scripts/check-book-compile.sh"
SPEC = importlib.util.spec_from_file_location(
    "book_native_sandbox", DRIVER.with_name("book_native_sandbox.py")
)
native = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(native)
SENTINEL = b"BOOKSNATIVESTREAMPRIVATEPROBE"


def pdf_streams(path):
    """Inspect compressed and uncompressed streams, including invisible ones."""
    data = path.read_bytes()
    result = data
    for match in re.finditer(rb"stream\r?\n(.*?)\r?\nendstream", data, re.DOTALL):
        try:
            result += zlib.decompress(match[1])
        except zlib.error:
            result += match[1]
    return result


class NativeIsolation(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="books-native-test-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.books = self.root / "books"
        self.book = self.books / "sample/book"
        self.book.mkdir(parents=True)
        self.private = self.root / "private/sentinel.txt"
        self.private.parent.mkdir()
        self.private.write_bytes(SENTINEL)
        (self.book / "book.tex").write_text(
            r"\documentclass{article}\begin{document}BOOKSORDINARYPOSITIVE\end{document}"
        )
        self.env = dict(os.environ)
        for name in (
            "CHECK_BOOK_COMPILE_NATIVE_TEST_BYPASS",
            "CHECK_BOOK_COMPILE_MATERIALIZER",
            "TEXINPUTS",
        ):
            self.env.pop(name, None)
        self.env.update(
            CHECK_BOOK_COMPILE_SELF_TEST="1",
            openin_any="p",
            openout_any="p",
            shell_escape="f",
        )

    def driver(self, stdin=None):
        return subprocess.run(
            [
                "bash",
                str(DRIVER),
                "--strict",
                f"--book-root={self.books}",
                f"--manifest={self.root / 'manifest'}",
            ],
            env=self.env,
            stdin=stdin,
            capture_output=True,
            text=True,
            timeout=120,
            check=False,
        )

    def stage(self):
        stage = self.root / "stage"
        native.prepare(stage, ROOT, self.books, "sample", None, fixture=True)
        return stage

    def test_ordinary_book_positive_control(self):
        result = self.driver()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        text = subprocess.check_output(
            ["/usr/bin/pdftotext", str(self.book / "book.pdf"), "-"]
        )
        self.assertIn(b"BOOKSORDINARYPOSITIVE", text)
        self.assertEqual(
            (self.root / "manifest").read_text().splitlines(), [str(self.book)]
        )

    def test_invisible_native_pdf_stream_read_is_refused(self):
        # No actual credentials are read. The native special bypasses TeX's
        # openin_any check in the unrestricted control, embedding an owned file.
        (self.book / "book.tex").write_text(
            r"\documentclass{article}\begin{document}Ordinary visible page"
            + "\\special{pdf:fstream @probe ("
            + str(self.private)
            + ")}"
            + r"\special{pdf:put @catalog << /BooksProbe @probe >>}\end{document}"
        )
        control = subprocess.run(
            [
                "/usr/bin/xelatex",
                "-no-shell-escape",
                "-interaction=nonstopmode",
                "-halt-on-error",
                "book.tex",
            ],
            cwd=self.book,
            env=self.env,
            capture_output=True,
            text=True,
            timeout=120,
            check=False,
        )
        self.assertEqual(control.returncode, 0, control.stdout[-4000:])
        self.assertIn(
            SENTINEL,
            pdf_streams(self.book / "book.pdf"),
            "native disclosure control was not effective",
        )
        (self.book / "book.pdf").unlink()
        result = self.driver()
        if result.returncode == 0:
            self.assertNotIn(SENTINEL, pdf_streams(self.book / "book.pdf"))
            visible = subprocess.check_output(
                ["/usr/bin/pdftotext", str(self.book / "book.pdf"), "-"]
            )
            self.assertIn(b"Ordinary visible page", visible)
        else:
            self.assertEqual((self.root / "manifest").read_bytes(), b"")
            self.assertFalse((self.book / "book.pdf").exists())
            # A failed toolchain is not evidence of this particular refusal.
            self.assertIn("sentinel.txt", result.stdout + result.stderr)

    def test_native_pdf_stream_cannot_read_callers_stdin(self):
        (self.book / "book.tex").write_text(
            r"\documentclass{article}\begin{document}Ordinary page"
            r"\special{pdf:fstream @probe (/proc/self/fd/0)}"
            r"\special{pdf:put @catalog << /BooksProbe @probe >>}\end{document}"
        )
        # The unrestricted control proves a real native read of the test-owned
        # descriptor. Reopen it for production so EOF cannot fake a refusal.
        with self.private.open("rb") as stream:
            control = subprocess.run(
                [
                    "/usr/bin/latexmk",
                    "-norc",
                    "-r",
                    str(ROOT / "code/scripts/latexmk-safe.rc"),
                    "-xelatex",
                    "-interaction=nonstopmode",
                    "-halt-on-error",
                    "book.tex",
                ],
                cwd=self.book,
                env=self.env,
                stdin=stream,
                capture_output=True,
                text=True,
                timeout=120,
                check=False,
            )
        self.assertEqual(
            control.returncode, 0, control.stdout[-4000:] + control.stderr[-1000:]
        )
        self.assertIn(SENTINEL, pdf_streams(self.book / "book.pdf"))
        (self.book / "book.pdf").unlink()
        with self.private.open("rb") as stream:
            result = self.driver(stdin=stream)
        if result.returncode == 0:
            self.assertFalse(
                SENTINEL in pdf_streams(self.book / "book.pdf"),
                "native PDF must not include test-owned caller stdin",
            )
            visible = subprocess.check_output(
                ["/usr/bin/pdftotext", str(self.book / "book.pdf"), "-"]
            )
            self.assertIn(b"Ordinary page", visible)
            self.assertEqual(
                (self.root / "manifest").read_text().splitlines(), [str(self.book)]
            )
        else:
            self.assertIn("/proc/self/fd/0", result.stdout + result.stderr)
            self.assertEqual((self.root / "manifest").read_bytes(), b"")
            self.assertFalse((self.book / "book.pdf").exists())

    def test_host_files_credentials_and_loopback_are_unavailable(self):
        stage = self.stage()
        listener = socket.socket()
        self.addCleanup(listener.close)
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        port = listener.getsockname()[1]
        code = "\n".join(
            [
                "import os,pathlib,socket",
                f"assert not pathlib.Path({str(self.private)!r}).exists()",
                "assert 'BOOKS_TEST_CREDENTIAL' not in os.environ",
                "pathlib.Path('native-output.txt').write_text('private output allowed')",
                "s=socket.socket(); s.settimeout(2)",
                f"assert s.connect_ex(('127.0.0.1',{port})) != 0",
                "assert not pathlib.Path('/workspace').exists()",
                "assert not pathlib.Path('/home').exists()",
            ]
        )
        env = dict(os.environ, BOOKS_TEST_CREDENTIAL="owned-test-secret")
        result = subprocess.run(
            native.sandbox_command(stage, "sample", ["/usr/bin/python3", "-c", code]),
            env=env,
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            (stage / "work/sample/book/native-output.txt").read_text(),
            "private output allowed",
        )
        self.assertEqual(self.private.read_bytes(), SENTINEL)

    def test_public_shared_resources_are_read_only(self):
        shared = self.books / "_shared"
        shared.mkdir()
        (shared / "public.tex").write_text("ordinary public resource")
        stage = self.stage()
        code = """import pathlib
p=pathlib.Path('/work/_shared/public.tex')
assert p.read_text() == 'ordinary public resource'
try: p.write_text('bad')
except OSError: pass
else: raise AssertionError('shared resource was writable')
"""
        native.run_native(stage, "sample", ["/usr/bin/python3", "-c", code], timeout=30)
        self.assertEqual(
            (shared / "public.tex").read_text(), "ordinary public resource"
        )

    def timeout_fixture(self, reset_parent_death=False):
        """Only a host release after timeout may let the child write its marker."""
        stage = self.stage()
        book = stage / "work/sample/book"
        child = """import time,pathlib
pathlib.Path('child-ready').write_text('ready')
while not pathlib.Path('release-child').exists(): time.sleep(0.01)
pathlib.Path('escaped-child').write_text('bad')
"""
        parent = (
            "import subprocess; subprocess.Popen(['/usr/bin/python3','-c',"
            + repr(child)
            + "]).wait()"
        )
        if reset_parent_death:
            parent = (
                "import ctypes; assert ctypes.CDLL(None).prctl(1,0,0,0,0)==0; " + parent
            )
        return stage, book, ["/usr/bin/python3", "-c", parent]

    def wait_for_child_ready(self, process, book):
        deadline = time.monotonic() + 10
        while not (book / "child-ready").exists():
            self.assertIsNone(process.poll(), "native fixture exited before readiness")
            self.assertLess(
                time.monotonic(), deadline, "native fixture never became ready"
            )
            time.sleep(0.01)

    @staticmethod
    def reap_fixture(process):
        if process.poll() is None:
            process.kill()
        process.wait(timeout=10)

    def start_live_fixture(self, stage, book, command, runner):
        errors = []

        def run():
            try:
                runner(stage, "sample", command, timeout=30)
            except BaseException as error:  # noqa: BLE001 - re-raised in the test thread
                errors.append(error)

        thread = threading.Thread(target=run, daemon=True)
        thread.start()

        def finish():
            (book / "release-child").write_text("release owned fixture during cleanup")
            thread.join(timeout=10)
            self.assertFalse(thread.is_alive(), "live fixture did not finish")
            if errors:
                raise errors.pop(0)

        self.addCleanup(finish)
        return SimpleNamespace(poll=lambda: None if thread.is_alive() else 0), finish

    def assert_timeout_children_terminated(
        self, host_wait_delay=0, omit_cleanup=False, reset_parent_death=False
    ):
        stage, book, command = self.timeout_fixture(reset_parent_death)
        real_popen = subprocess.Popen
        real_runner = native.run_native
        test = self

        class ReadyProcess(real_popen):
            def wait(self, timeout=None):
                # Arm this fixture's short deadline only after a real descendant
                # starts. Model a descheduled host too: the child must stay
                # unable to write until the host observes timeout cleanup.
                if timeout is not None and not getattr(self, "deadline_armed", False):
                    self.deadline_armed = True
                    test.wait_for_child_ready(self, book)
                    time.sleep(host_wait_delay)
                return super().wait(timeout=timeout)

        def leak_child(stage, track, argv, timeout):
            # A fault control, never a production path: prove that this probe
            # rejects a descendant left alive after TimeoutExpired is reported.
            process, _ = self.start_live_fixture(stage, book, argv, real_runner)
            self.wait_for_child_ready(process, book)
            raise subprocess.TimeoutExpired(argv, timeout)

        with (
            patch.object(native.subprocess, "Popen", ReadyProcess),
            patch.object(native, "run_native", side_effect=leak_child)
            if omit_cleanup
            else nullcontext(),
            self.assertRaises(subprocess.TimeoutExpired),
        ):
            native.run_native(stage, "sample", command, timeout=0.5)

        self.assertTrue((book / "child-ready").exists())
        self.assertFalse(
            (book / "escaped-child").exists(), "fixture wrote before release"
        )
        (book / "release-child").write_text("release only after timeout cleanup")
        deadline = time.monotonic() + 1.5
        while time.monotonic() < deadline and not (book / "escaped-child").exists():
            time.sleep(0.01)
        self.assertFalse(
            (book / "escaped-child").exists(),
            "native descendant survived timeout cleanup",
        )

    def test_timeout_release_control_allows_live_child_output(self):
        stage, book, command = self.timeout_fixture()
        process, finish = self.start_live_fixture(
            stage, book, command, native.run_native
        )
        self.wait_for_child_ready(process, book)
        self.assertFalse((book / "escaped-child").exists())
        (book / "release-child").write_text("positive live-child release")
        finish()
        self.assertEqual((book / "escaped-child").read_text(), "bad")

    def test_timeout_terminates_native_children(self):
        self.assert_timeout_children_terminated()

    def test_timeout_terminates_children_after_delayed_host_wait(self):
        self.assert_timeout_children_terminated(host_wait_delay=2)

    def test_timeout_survives_native_parent_death_signal_reset(self):
        self.assert_timeout_children_terminated(reset_parent_death=True)

    def test_timeout_probe_detects_omitted_cleanup(self):
        with self.assertRaisesRegex(
            AssertionError, "native descendant survived timeout cleanup"
        ):
            self.assert_timeout_children_terminated(omit_cleanup=True)

    def lifecycle_probe(self, cancel):
        stage, _book, command = self.timeout_fixture(reset_parent_death=True)
        # This outer test process deliberately adopts orphans. Any child left
        # behind by the production worker is therefore observable, even on a
        # minimal host whose own PID 1 does not reap zombies.
        code = r"""
import importlib.util,json,os,select,subprocess,sys,time
from pathlib import Path
spec=importlib.util.spec_from_file_location('owned_native',sys.argv[1])
n=importlib.util.module_from_spec(spec);spec.loader.exec_module(n)
stage=Path(sys.argv[2]);book=stage/'work/sample/book';command=json.loads(sys.argv[3])
n.prctl(36,1)
caller=None
try:
    if sys.argv[4]=='cancel':
        worker_file=stage/'worker-pid'
        bootstrap='import importlib.util,subprocess;from pathlib import Path;'
        bootstrap+=f"s=importlib.util.spec_from_file_location('n',{sys.argv[1]!r});n=importlib.util.module_from_spec(s);s.loader.exec_module(n);"
        bootstrap+='base=subprocess.Popen\n'
        bootstrap+='class Recorded(base):\n def __init__(self,*a,**kw):\n  super().__init__(*a,**kw)\n  Path('+repr(str(worker_file))+').write_text(str(self.pid))\n'
        bootstrap+='subprocess.Popen=Recorded\n'
        bootstrap+=f'n.run_native(Path({str(stage)!r}),"sample",{command!r},timeout=30)'
        caller=subprocess.Popen([sys.executable,'-I','-S','-c',bootstrap],stdin=subprocess.DEVNULL)
        deadline=time.monotonic()+10
        while not (book/'child-ready').exists():
            assert caller.poll() is None, 'caller exited before descendant readiness'
            assert time.monotonic()<deadline, 'descendant never started'
            time.sleep(.01)
        worker=int(worker_file.read_text());pidfd=os.pidfd_open(worker)
        try:
            caller.terminate();caller.wait(timeout=10)
            assert select.select([pidfd],[],[],10)[0], 'worker did not finish cancellation'
            os.waitpid(worker,0)
        finally:os.close(pidfd)
        (book/'release-child').write_text('release after caller and worker exit')
        time.sleep(.5)
        assert not (book/'escaped-child').exists(), 'descendant survived caller cancellation'
    else:
        for _ in range(3):n.run_native(stage,'sample',['/usr/bin/true'],timeout=10)
    try:os.waitpid(-1,os.WNOHANG)
    except ChildProcessError:pass
    else:raise AssertionError('supervisor left an adopted child or zombie')
finally:
    if caller is not None and caller.poll() is None:
        caller.terminate();caller.wait(timeout=10)
    n.reap_owned_children()
"""
        result = subprocess.run(
            [
                sys.executable,
                "-I",
                "-S",
                "-c",
                code,
                str(DRIVER.with_name("book_native_sandbox.py")),
                str(stage),
                json.dumps(command),
                "cancel" if cancel else "success",
            ],
            capture_output=True,
            text=True,
            timeout=40,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_successful_calls_leave_no_adopted_zombies(self):
        self.lifecycle_probe(cancel=False)

    def test_caller_cancellation_reaps_the_native_tree(self):
        self.lifecycle_probe(cancel=True)

    def test_native_svg_conversion_preserves_geometry(self):
        figure = self.book / "figures/ordinary.svg"
        figure.parent.mkdir()
        figure.write_text(
            '<svg xmlns="http://www.w3.org/2000/svg" width="96" height="48"><rect width="96" height="48" fill="red"/></svg>'
        )
        stage = self.stage()
        converter = "rsvg" if Path("/usr/bin/rsvg-convert").exists() else "inkscape"
        native.run_native(
            stage,
            "sample",
            native.figure_command(converter, "figures/ordinary.svg"),
            timeout=120,
        )
        output = stage / "work/sample/book/figures/ordinary.pdf"
        self.assertTrue(output.read_bytes().startswith(b"%PDF-"))
        self.assertFalse((self.book / "figures/ordinary.pdf").exists())
        # Compare page geometry with a fresh host control using the same tool.
        subprocess.run(
            native.figure_command(converter, "figures/ordinary.svg"),
            cwd=self.book,
            check=True,
            capture_output=True,
            timeout=120,
        )
        for path in (output, self.book / "figures/ordinary.pdf"):
            info = subprocess.check_output(["/usr/bin/pdfinfo", str(path)], text=True)
            self.assertRegex(info, r"Page size:\s+72 x 36 pts")

    def test_driver_converts_static_svg_and_builds_pdf(self):
        figure = self.book / "figures/ordinary.svg"
        figure.parent.mkdir()
        figure.write_text(
            '<svg xmlns="http://www.w3.org/2000/svg" width="96" height="48"><rect width="96" height="48" fill="red"/></svg>'
        )
        (self.book / "book.tex").write_text(
            r"\documentclass{article}\usepackage{graphicx}\begin{document}BOOKSFIGUREPOSITIVE\includegraphics{figures/ordinary.pdf}\end{document}"
        )
        result = self.driver()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertTrue((self.book / "book.pdf").read_bytes().startswith(b"%PDF-"))
        self.assertFalse((self.book / "figures/ordinary.pdf").exists())
        self.assertEqual(
            (self.root / "manifest").read_text().splitlines(), [str(self.book)]
        )

    def test_production_driver_rejects_svg_resource_inclusion(self):
        figure = self.book / "figures/probe.svg"
        figure.parent.mkdir()
        for content in (
            f'<image href="{self.private.as_uri()}"/>',
            '<image href="https://example.test/owned-probe"/>',
            f'<xi:include xmlns:xi="http://www.w3.org/2001/XInclude" href="{self.private.as_uri()}" parse="text"/>',
        ):
            with self.subTest(content=content):
                figure.write_text(
                    '<svg xmlns="http://www.w3.org/2000/svg" width="96" height="48">'
                    + content
                    + "</svg>"
                )
                result = self.driver()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("unsupported Books SVG", result.stdout)
                self.assertEqual((self.root / "manifest").read_bytes(), b"")
                self.assertFalse((self.book / "book.pdf").exists())
        self.assertEqual(self.private.read_bytes(), SENTINEL)

    def test_production_cannot_enable_the_stub_bypass(self):
        env = dict(self.env, CHECK_BOOK_COMPILE_NATIVE_TEST_BYPASS="1")
        result = subprocess.run(
            ["bash", str(DRIVER), "--strict"],
            env=env,
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("bypass requires", result.stderr)


if __name__ == "__main__":
    unittest.main()
