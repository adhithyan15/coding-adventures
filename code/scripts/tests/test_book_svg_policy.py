"""Static SVG grammar, real-corpus preservation and converter dispatch tests."""

import hashlib
import os
import runpy
import subprocess
import tempfile
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
policy = runpy.run_path(str(ROOT / "code/scripts/book_svg_policy.py"))
validate = policy["validate_svg"]
SVG = '<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">{}</svg>'


class StaticSVG(unittest.TestCase):
    def test_all_current_figures_are_accepted_without_rewriting(self):
        files = list(
            (ROOT / "code/learning/human-languages").glob("*/book/figures/*.svg")
        )
        self.assertGreaterEqual(len(files), 1181)
        for path in files:
            with self.subTest(path=path):
                before = hashlib.sha256(path.read_bytes()).digest()
                policy["validate_file"](path)
                self.assertEqual(hashlib.sha256(path.read_bytes()).digest(), before)

    def test_static_shapes_text_and_escaped_citations(self):
        data = SVG.format("""<title>Text &amp; citation</title><desc>&lt;https://example.test/path&gt;</desc>
<rect width="100" height="100" fill="#fff"/><line x1="0" y1="1" x2="2" y2="3" stroke="black"/>
<svg x="1" y="2" width="20" height="20" viewBox="0 0 20 20" overflow="hidden">
<g transform="translate(1 2) scale(0.5) rotate(30 1 2) matrix(1 0 0 1 0 0) skewX(2) skewY(3)">
<circle cx="2" cy="2" r="1" fill="red"/><path d="M0 0 L1 1 H2 V3 C1 1 2 2 3 3 S1 1 2 2 Q1 1 2 2 T3 3 A1 2 0 0 1 3 4 Z" fill="none"/>
</g></svg><text x="0" y="2" font-family="Latin Modern Sans, sans-serif" font-size="12" font-weight="700"><tspan x="0" y="3">Hello</tspan></text>""").encode()
        validate(data)
        validate(
            b'\xef\xbb\xbf<?xml version="1.0" encoding="UTF-8"?>'
            + SVG.format("").encode()
        )

    def test_external_and_active_features_are_rejected(self):
        hostile = [
            '<image href="file:///tmp/owned-probe.png"/>',
            '<image href="https://example.test/probe.png"/>',
            '<use href="#local"/>',
            "<script>alert(1)</script>",
            "<style>path {fill: url(file:///tmp/owned-probe)}</style>",
            '<rect width="1" height="1" fill="url(file:///tmp/owned-probe)"/>',
            '<rect width="1" height="1" fill="u&#114;l(file:///tmp/owned-probe)"/>',
            '<rect onload="alert(1)"/>',
            '<g style="fill:red"/>',
            "<foreignObject/>",
            "<animate/>",
            '<xi:include xmlns:xi="http://www.w3.org/2001/XInclude" href="file:///tmp/owned-probe" parse="text"/>',
            '<g xmlns="http://example.test/foreign"/>',
            '<text font-family="url(file:///tmp/owned-probe)">x</text>',
            '<g xml:base="file:///tmp/"/>',
        ]
        for content in hostile:
            with self.subTest(content=content), self.assertRaises(ValueError):
                validate(SVG.format(content).encode())

    def test_declarations_encodings_and_processing_instructions_are_rejected(self):
        base = SVG.format("")
        hostile = [
            '<!DOCTYPE svg [<!ENTITY x "' + "x" * 100 + '">]>' + base,
            '<!ENTITY x SYSTEM "file:///tmp/owned-probe">' + base,
            '<?xml-stylesheet href="https://example.test/probe.css"?>' + base,
            '<?xml version="1.0" encoding="UTF-16"?>' + base,
        ]
        for text in hostile:
            with self.subTest(text=text[:60]), self.assertRaises(ValueError):
                validate(text.encode())
        with self.assertRaises(UnicodeError):
            validate(base.encode("utf-16"))

    def test_file_size_node_and_depth_budgets(self):
        hostile = [
            SVG.format("x" * policy["MAX_BYTES"]),
            SVG.format("<g/>" * policy["MAX_NODES"]),
            SVG.format("<g>" * policy["MAX_DEPTH"] + "</g>" * policy["MAX_DEPTH"]),
        ]
        for data in hostile:
            with self.assertRaises(ValueError):
                validate(data.encode())

    def test_numeric_path_nesting_and_enum_hazards(self):
        hostile = [
            SVG.format('<circle r="1e999"/>'),
            SVG.format('<circle r="-1"/>'),
            SVG.format('<rect width="1000001"/>'),
            SVG.format('<path d="M0 0 L1"/>'),
            SVG.format('<path d="L0 0"/>'),
            SVG.format('<path d="0 0"/>'),
            SVG.format('<path d="M0 0 Z1"/>'),
            SVG.format('<path d="M0 0 A1 1 0 2 1 4 5"/>'),
            SVG.format('<path d="M0 0 javascript(1)"/>'),
            SVG.format('<path d=""/>'),
            SVG.format('<g transform="scale(1 2 3)"/>'),
            SVG.format('<g transform="url(x)"/>'),
            SVG.format('<g transform="junk scale(1)"/>'),
            SVG.format('<g transform="scale(1) junk"/>'),
            SVG.format('<text text-anchor="url(x)">x</text>'),
            SVG.format('<path class="bad\\escape"/>'),
            SVG.format("<text><g/></text>"),
            SVG.format("<rect><path/></rect>"),
            SVG.format('<svg viewBox="0 0 0 0"/>'),
            '<svg xmlns="http://www.w3.org/2000/svg" width="9999" height="1"/>',
            '<svg xmlns="http://www.w3.org/2000/svg"/>',
            '<g xmlns="http://www.w3.org/2000/svg"/>',
            "<svg/>",
        ]
        for data in hostile:
            with (
                self.subTest(data=data[:100]),
                self.assertRaises((ValueError, ET.ParseError)),
            ):
                validate(data.encode())
        with self.assertRaises(ET.ParseError):
            validate(b"")

    def test_nonregular_files_and_cli_fail_closed(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary)
            with self.assertRaises(ValueError):
                policy["validate_file"](path)
            (path / "link.svg").symlink_to(path / "missing.svg")
            with self.assertRaises(ValueError):
                policy["validate_file"](path / "link.svg")
            target = path / "public"
            target.mkdir()
            (target / "ordinary.svg").write_text(SVG.format(""))
            (path / "linked-parent").symlink_to(target, target_is_directory=True)
            with self.assertRaisesRegex(ValueError, "symlink components"):
                policy["validate_file"](path / "linked-parent/ordinary.svg")
            result = subprocess.run(
                ["python3", str(ROOT / "code/scripts/book_svg_policy.py")],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertNotEqual(result.returncode, 0)

    def test_actual_driver_validates_before_any_converter(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            book = root / "books/sample/book"
            (book / "figures").mkdir(parents=True)
            (book / "book.tex").write_text("static test fixture")
            binary = root / "bin"
            binary.mkdir()
            for name in ("rsvg-convert", "latexmk"):
                script = binary / name
                script.write_text(
                    '#!/bin/sh\nprintf called >> "$BOOKS_CONVERTER_MARKER"\n'
                )
                script.chmod(0o700)
            marker = root / "called"
            manifest = root / "manifest"
            env = dict(
                os.environ,
                PATH=str(binary) + os.pathsep + os.environ["PATH"],
                CHECK_BOOK_COMPILE_SELF_TEST="1",
                CHECK_BOOK_COMPILE_NATIVE_TEST_BYPASS="1",
                BOOKS_CONVERTER_MARKER=str(marker),
            )
            env.pop("CHECK_BOOK_COMPILE_MATERIALIZER", None)
            args = [
                "bash",
                str(ROOT / "code/scripts/check-book-compile.sh"),
                "--strict",
                f"--book-root={root / 'books'}",
                f"--manifest={manifest}",
            ]
            for content in (
                '<image href="file:///tmp/owned-probe"/>',
                '<image href="https://example.test/probe"/>',
                "<script/>",
            ):
                (book / "figures/probe.svg").write_text(SVG.format(content))
                result = subprocess.run(
                    args,
                    env=env,
                    capture_output=True,
                    text=True,
                    check=False,
                    timeout=30,
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("unsupported Books SVG", result.stdout)
                self.assertEqual(manifest.read_bytes(), b"")
                self.assertFalse(
                    marker.exists(), "unsupported SVG reached a native interpreter"
                )
            (book / "figures/probe.svg").write_text(
                SVG.format('<rect width="1" height="1" fill="red"/>')
            )
            positive = subprocess.run(
                args, env=env, capture_output=True, text=True, check=False, timeout=30
            )
            self.assertEqual(positive.returncode, 0, positive.stdout + positive.stderr)
            self.assertTrue(marker.exists())
            self.assertEqual(manifest.read_text().splitlines(), [str(book)])


if __name__ == "__main__":
    unittest.main()
