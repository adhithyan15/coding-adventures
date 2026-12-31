"""Exercise the VER31f §5.2 layout over an admitted npm file view."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from inline_manifest import InlineManifestError, check_npm_artifact_layout


def archive(*paths: str) -> dict[str, bytes]:
    return dict.fromkeys(("package.json", *paths), b"")


class NpmArtifactLayoutTests(unittest.TestCase):
    def test_accepts_exact_names_and_the_reviewed_file_types(self) -> None:
        check_npm_artifact_layout(
            archive(
                "LICENSE",
                "README.md",
                "docs/Why # works.md",
                "dist/index.js",
                "dist/index.d.ts",
                "dist/flags.json",
                "inlined/leaf/dist/index.mjs",
                "inlined/leaf/dist/index.d.mts",
            ),
            packed_directories=(),
        )

    def test_requires_the_exact_root_manifest(self) -> None:
        with self.assertRaisesRegex(InlineManifestError, "root manifest is missing"):
            check_npm_artifact_layout({"Package.json": b""}, packed_directories=())
        for member in ("Package.json", "dist/package.json", "nested/PACKAGE.JSON/index.js"):
            with self.subTest(member=member), self.assertRaisesRegex(
                InlineManifestError, "only the root package manifest"
            ):
                check_npm_artifact_layout(archive(member), packed_directories=())

    def test_refuses_installer_directories_and_unsupported_types(self) -> None:
        for member in ("node_modules/a/index.js", "nested/NoDe_MoDuLeS/index.js"):
            with self.subTest(member=member), self.assertRaisesRegex(
                InlineManifestError, "must not name node_modules"
            ):
                check_npm_artifact_layout(archive(member), packed_directories=())
        for member in (
            "nested/defs.gyp", "dist/bin.node", "dist/index.cjs",
            "dist/index.js.map", "dist/index.ts", "dist/setup.sh", "dist/tool",
            "dist/module.wasm",
        ):
            with self.subTest(member=member), self.assertRaisesRegex(
                InlineManifestError, "file type is outside"
            ):
                check_npm_artifact_layout(archive(member), packed_directories=())

    def test_refuses_root_installer_metadata(self) -> None:
        for path in ("binding.gyp", "npm-shrinkwrap.json", "NPM-SHRINKWRAP.JSON"):
            with self.subTest(path=path), self.assertRaisesRegex(
                InlineManifestError, "installer metadata"
            ):
                check_npm_artifact_layout(archive(path), packed_directories=())

    def test_refuses_nonportable_paths_and_short_name_spellings(self) -> None:
        for member in (
            "/dist/index.js", "dist//index.js", "dist/../index.js", "dist/index.js.",
            "dist/ index.js", "dist/LPT².txt/index.js", "dist/CON .json",
            "dist/notes:old.md", "dist/line\nfeed.js",
        ):
            with self.subTest(member=member), self.assertRaisesRegex(
                InlineManifestError, "noncanonical path"
            ):
                check_npm_artifact_layout(archive(member), packed_directories=())
        for member in ("inlined/LEAF~1/index.js", "dist/ENTRY~5.JS/notes.md"):
            with self.subTest(member=member), self.assertRaisesRegex(
                InlineManifestError, "short-name spelling"
            ):
                check_npm_artifact_layout(archive(member), packed_directories=())

    def test_refuses_file_and_ancestor_aliases_without_folding_grants(self) -> None:
        for paths in (
            ("dist/index.js", "dist/INDEX.js"),
            ("dist/one.md", "DIST/two.md"),
            ("dist/café.js", "dist/cafe\u0301.js"),
            ("dist/Straße.js", "dist/STRASSE.js"),
        ):
            with self.subTest(paths=paths), self.assertRaisesRegex(
                InlineManifestError, "alias during extraction"
            ):
                check_npm_artifact_layout(archive(*paths), packed_directories=())

    def test_validates_explicit_directories_as_well_as_inferred_ancestors(self) -> None:
        files = archive("dist/index.js")
        check_npm_artifact_layout(files, packed_directories=("dist", "empty"))
        for directory, detail in (
            ("DIST", "alias during extraction"),
            ("node_modules", "must not name node_modules"),
            ("nested/package.json", "only the root package manifest"),
            ("package.json", "only the root package manifest"),
            ("binding.gyp", "installer metadata"),
            ("NPM-SHRINKWRAP.JSON", "installer metadata"),
            ("AUX", "noncanonical path"),
        ):
            with (
                self.subTest(directory=directory),
                self.assertRaisesRegex(InlineManifestError, detail),
            ):
                check_npm_artifact_layout(files, packed_directories=(directory,))
