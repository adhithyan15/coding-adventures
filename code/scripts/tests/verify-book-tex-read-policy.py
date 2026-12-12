#!/usr/bin/env python3
"""Exercise the real Books driver against harmless TeX file-read attempts.

This is an explicit native-toolchain suite, not a default Python unit-test
discovery target. The Books job invokes it after installing TeX Live and
poppler-utils. Missing tools fail rather than silently certifying the boundary.

Both sides use fresh files. The permissive arm proves the sentinel is readable
and reaches a PDF; the production-driver arm must keep it out while retaining
ordinary local inputs and package lookup. TeX can refuse openin and still exit
zero, so an exit status alone is not a security observation. A bilingual
contents/table fixture also checks the effective package layout under the same
production invocation and unchanged warning contract.
"""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
DRIVER = ROOT / "code/scripts/check-book-compile.sh"
SENTINEL = "BOOKSREADPOLICYSENTINEL"
LOCAL_TEXT = "BOOKSLOCALINPUTALLOWED"
REFUSED = "BOOKSREADREFUSED"

# The target path is test-owned. No repository data becomes TeX source here.
BOOK = r"""\documentclass{article}
\usepackage{graphicx}
\newread\sentinelinput
\begin{document}
\input{allowed.tex}
\openin\sentinelinput=__READ_PATH__
\ifeof\sentinelinput
  \typeout{BOOKSREADREFUSED}
  BOOKSREADREFUSED
\else
  \read\sentinelinput to\sentinelcontent
  \sentinelcontent
\fi
\closein\sentinelinput
\end{document}
"""


class BookReadPolicy(unittest.TestCase):
    """Observe file refusal and native package compatibility in actual PDFs."""

    @classmethod
    def setUpClass(cls) -> None:
        for tool in ("bash", "xelatex", "latexmk", "pdftotext"):
            if shutil.which(tool) is None:
                raise RuntimeError(f"required real TeX policy test tool is missing: {tool}")
        version = subprocess.run(
            ["xelatex", "--version"],
            check=True,
            capture_output=True,
            text=True,
            timeout=30,
        ).stdout
        if "TeX Live" not in version:
            raise RuntimeError("this boundary test requires real TeX Live, not MiKTeX")

    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory(prefix="books-read-policy-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name).resolve()

    def fixture(self, arm: str, kind: str) -> tuple[Path, Path]:
        """Keep the three rejected path shapes distinct and both arms fresh."""

        books = self.root / arm / "books"
        book = books / "sample" / "book"
        book.mkdir(parents=True)
        if kind == "absolute":
            target = self.root / arm / "private" / "sentinel.txt"
            target.parent.mkdir()
            read_path = target.as_posix()
        elif kind == "parent":
            target = book.parent / "sentinel.txt"
            read_path = "../sentinel.txt"
        elif kind == "dotfile":
            target = book / ".sentinel.txt"
            read_path = ".sentinel.txt"
        else:
            raise ValueError(f"unknown static fixture kind: {kind}")
        target.write_text(f"{SENTINEL}\n", encoding="ascii")
        (book / "allowed.tex").write_text(f"{LOCAL_TEXT}\n", encoding="ascii")
        (book / "book.tex").write_text(
            BOOK.replace("__READ_PATH__", read_path), encoding="utf-8"
        )
        return books, book

    def environment(self) -> dict[str, str]:
        env = dict(os.environ)
        # Package search uses the installed distribution. An inherited test seam
        # or custom TEXINPUTS must not redirect the trusted static fixtures.
        env.pop("CHECK_BOOK_COMPILE_MATERIALIZER", None)
        env.pop("TEXINPUTS", None)
        env["CHECK_BOOK_COMPILE_SELF_TEST"] = "1"
        env["shell_escape"] = "f"
        env["openout_any"] = "p"
        # This also tests that the production driver overrides a permissive
        # ambient value rather than relying on the caller's configuration.
        env["openin_any"] = "a"
        return env

    def run_command(self, args: list[str], cwd: Path) -> str:
        result = subprocess.run(
            args,
            cwd=cwd,
            env=self.environment(),
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            timeout=120,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stdout[-6000:])
        return result.stdout

    def pdf_text(self, book: Path) -> str:
        return self.run_command(["pdftotext", str(book / "book.pdf"), "-"], book)

    def assert_read_is_refused(self, kind: str) -> None:
        _, permissive = self.fixture("permissive", kind)
        self.run_command(
            [
                "xelatex",
                "-no-shell-escape",
                "-interaction=nonstopmode",
                "-halt-on-error",
                "book.tex",
            ],
            permissive,
        )
        control = self.pdf_text(permissive)
        self.assertIn(SENTINEL, control, "permissive control did not disclose its sentinel")
        self.assertIn(LOCAL_TEXT, control)
        self.assertNotIn(REFUSED, control)

        books, restricted = self.fixture("production", kind)
        manifest = self.root / "compiled-books.txt"
        self.run_command(
            ["bash", str(DRIVER), "--strict", f"--book-root={books}", f"--manifest={manifest}"],
            ROOT,
        )
        self.assertEqual(manifest.read_text().splitlines(), [str(restricted.resolve())])
        observed = self.pdf_text(restricted)
        self.assertIn(LOCAL_TEXT, observed, "local input/package lookup was not preserved")
        self.assertIn(REFUSED, observed, "the real driver did not demonstrate a refused read")
        self.assertNotIn(SENTINEL, observed, "the production PDF disclosed the sentinel")
        self.assertIn(REFUSED, (restricted / "book.log").read_text())

    def test_bidi_contents_and_table_layout(self) -> None:
        """Effective package hooks must retain the real book's warning budget."""

        books = self.root / "bidi" / "books"
        book = books / "sample" / "book"
        book.mkdir(parents=True)
        # Only the reviewed shared preamble and font DATA enter this static
        # fixture; no authored chapter or executable materializer is imported.
        source = ROOT / "code/learning/human-languages"
        shutil.copy2(source / "_shared/visual.tex", book / "visual.tex")
        shutil.copy2(
            source / "_fonts/NotoNaskhArabic-Static.ttf",
            book / "NotoNaskhArabic-Static.ttf",
        )
        (book / "book.tex").write_text(
            r"""\documentclass[11pt,twoside]{book}
\usepackage{fontspec}
\usepackage{booktabs}
\usepackage{tabularx}
\input{visual.tex}
\usepackage{polyglossia}
\setdefaultlanguage{english}
\setotherlanguage{arabic}
\newfontfamily\arabicfont[Path=./,Script=Arabic]{NotoNaskhArabic-Static.ttf}
\makeatletter
\renewcommand\@pnumwidth{2.4em}
\renewcommand\@tocrmarg{3.4em}
\renewcommand\chaptermark[1]{\markboth{Chapter \thechapter}{}}
\makeatother
\begin{document}
\tableofcontents
\setcounter{chapter}{99}
\chapter[Who Someone Is --- Neighbour, Friend, Teacher, Nurse, Cook]{BOOKSLAYOUTONE}
\chapter[Television, Technology, Magazine, Channel, Programme]{BOOKSLAYOUTTHREE}
\chapter[Neighbour, Guest, University student, Gentleman, Lady]{BOOKSLAYOUTFOUR}
\chapter[Injection, Prescription, Medical test, Ambulance, Height]{BOOKSLAYOUTFIVE}
\noindent
\begin{tabularx}{\linewidth}{@{}>{\raggedright\arraybackslash}X>{\raggedright\arraybackslash}X@{}}
\toprule One & Two \\
\midrule Hello & \textarabic{سلام} \\
\bottomrule
\end{tabularx}

\setcounter{chapter}{999}
\chapter{BOOKSLAYOUTTWO}
\end{document}
""",
            encoding="utf-8",
        )
        manifest = self.root / "bidi-manifest.txt"
        self.run_command(
            ["bash", str(DRIVER), "--strict", f"--book-root={books}", f"--manifest={manifest}"],
            ROOT,
        )
        self.assertEqual(manifest.read_text().splitlines(), [str(book.resolve())])
        observed = self.pdf_text(book)
        self.assertIn("BOOKSLAYOUTONE", observed)
        self.assertIn("BOOKSLAYOUTTWO", observed)
        self.assertRegex(observed, r"[\u0600-\u06ff]")
        log = (book / "book.log").read_text(errors="replace")
        for warning in ("Overfull ", "Underfull ", "Missing character:"):
            self.assertFalse(warning in log, log[-6000:])

    def test_absolute_runner_path(self) -> None:
        self.assert_read_is_refused("absolute")

    def test_existing_ragged_contents_definitions(self) -> None:
        """Keep actual non-bidi chapter glue intact across the shared hook."""

        source = ROOT / "code/learning/human-languages"
        for track in ("japanese", "marwadi", "punjabi"):
            with self.subTest(track=track):
                books = self.root / track / "books"
                book = books / "sample" / "book"
                book.mkdir(parents=True)
                shutil.copy2(source / "_shared/visual.tex", book / "visual.tex")
                preamble = (source / track / "book/preamble.tex").read_text()
                # Import the actual macro, rather than reproducing the token
                # shape that the implementation happens to expect. Other
                # track-specific packages and chapter content are unnecessary.
                definition = r"\renewcommand*\l@chapter" + preamble.split(
                    r"\renewcommand*\l@chapter", 1
                )[1].split(r"\renewcommand*\l@section", 1)[0]
                (book / "book.tex").write_text(
                    r"""\documentclass[11pt,twoside]{book}
\usepackage{fontspec}
\input{visual.tex}
\makeatletter
"""
                    + definition
                    + r"""
\renewcommand\@pnumwidth{2.4em}
\renewcommand\chaptermark[1]{\markboth{Chapter \thechapter}{}}
\makeatother
\begin{document}
\tableofcontents
\setcounter{chapter}{99}
\chapter[Preface]{BOOKSRAGGEDONE}
\chapter[Who Someone Is --- Neighbour, Friend, Teacher, Nurse, Cook]{BOOKSRAGGEDTWO}
\end{document}
""",
                    encoding="utf-8",
                )
                manifest = self.root / f"{track}-manifest.txt"
                self.run_command(
                    ["bash", str(DRIVER), "--strict", f"--book-root={books}",
                     f"--manifest={manifest}"], ROOT,
                )
                self.assertEqual(manifest.read_text().splitlines(), [str(book.resolve())])
                observed = self.pdf_text(book)
                self.assertIn("BOOKSRAGGEDONE", observed)
                self.assertIn("BOOKSRAGGEDTWO", observed)
                self.assertNotRegex(observed, r"plus\s+1fil")
                log = (book / "book.log").read_text(errors="replace")
                for warning in ("Overfull ", "Underfull ", "Missing character:"):
                    self.assertNotIn(warning, log, log[-6000:])

    def test_parent_traversal(self) -> None:
        self.assert_read_is_refused("parent")

    def test_dotfile(self) -> None:
        self.assert_read_is_refused("dotfile")


if __name__ == "__main__":
    unittest.main(verbosity=2)
