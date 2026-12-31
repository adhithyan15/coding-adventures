"""Compiled JavaScript and declaration exports in VER31f manifests."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from inline_manifest import InlineManifestError, checked_npm_entry_points

FILES = {
    "dist/index.js": b"export {};",
    "dist/index.d.ts": b"export {};",
    "dist/api.mjs": b"export {};",
    "dist/api.d.mts": b"export {};",
}


class NpmEntryPointTests(unittest.TestCase):
    def test_compiled_root_and_subpath_exports(self):
        source = {
            "type": "module",
            "main": "dist/index.js",
            "types": "./dist/index.d.ts",
            "exports": {
                "./private": None,
                "./api": {"import": "./dist/api.mjs", "types": "./dist/api.d.mts"},
                ".": "./dist/index.js",
            },
        }
        result = checked_npm_entry_points(source, FILES)
        self.assertEqual(result["main"], "./dist/index.js")
        self.assertEqual(result["types"], "./dist/index.d.ts")
        self.assertEqual(list(result["exports"]), [".", "./api", "./private"])
        self.assertEqual(list(result["exports"]["./api"]), ["types", "import"])
        self.assertIsNone(result["exports"]["./private"])

    def test_accepts_root_condition_map_and_root_string(self):
        for form in (
            {"import": "./dist/index.js", "types": "./dist/index.d.ts"},
            {"types": "./dist/api.d.mts"},
            "./dist/index.js",
        ):
            with self.subTest(form=form):
                self.assertEqual(
                    checked_npm_entry_points(
                        {"type": "module", "exports": form}, FILES
                    )["exports"],
                    form,
                )

    def test_program_can_close_its_exports(self):
        self.assertEqual(checked_npm_entry_points({"type": "module"}, FILES), {})
        self.assertEqual(
            checked_npm_entry_points({"type": "module", "exports": {}}, FILES),
            {"exports": {}},
        )

    def test_requires_esm_type(self):
        for source in ({}, {"type": "commonjs"}):
            with (
                self.subTest(source=source),
                self.assertRaisesRegex(InlineManifestError, "module"),
            ):
                checked_npm_entry_points(source, FILES)

    def test_refuses_source_stubs_missing_and_noncanonical_paths(self):
        for field, bad in (
            ("main", "src/index.ts"),
            ("types", "./src/index.ts"),
            ("main", "./dist/index.d.ts"),
            ("types", "./dist/index.js"),
            ("main", "./dist/INDEX.js"),
            ("main", "./dist/missing.js"),
            ("main", "./dist//index.js"),
            ("main", "./dist/../index.js"),
            ("main", "/dist/index.js"),
            ("main", "./dist/%69ndex.js"),
            ("main", "./dist/index.js?mode"),
            ("main", ".\\dist\\index.js"),
            ("main", None),
            ("types", ["./dist/index.d.ts"]),
            ("exports", "dist/index.js"),
        ):
            with (
                self.subTest(field=field, bad=bad),
                self.assertRaisesRegex(InlineManifestError, "F8b"),
            ):
                checked_npm_entry_points({"type": "module", field: bad}, FILES)

    def test_refuses_a_compiled_target_under_a_dependency_directory(self):
        for target in (
            "dist/node_modules/entry.js",
            "dist/Node_Modules/entry.js",
            "dist/node_moduleſ/entry.js",
        ):
            with (
                self.subTest(target=target),
                self.assertRaisesRegex(InlineManifestError, "F8b"),
            ):
                checked_npm_entry_points(
                    {"type": "module", "exports": "./" + target}, {target: b""}
                )

    def test_refuses_nfc_and_case_aliases_to_a_declared_entry(self):
        for alias in ("dist/INK.js", "dist/inK.js"):
            with (
                self.subTest(alias=alias),
                self.assertRaisesRegex(InlineManifestError, "alias"),
            ):
                checked_npm_entry_points(
                    {"type": "module", "main": "./dist/ink.js"},
                    {"dist/ink.js": b"export {};", alias: b""},
                )

    def test_refuses_nonliteral_or_mixed_package_exports(self):
        for bad in (
            None,
            ["./dist/index.js"],
            {"./*": "./dist/index.js"},
            {"./../a": "./dist/index.js"},
            {"./bad/": "./dist/index.js"},
            {"./bad#": "./dist/index.js"},
            {"./bad": ["./dist/index.js"]},
            {"./api": {"node": "./dist/api.mjs"}},
            {"import": "./dist/index.js", "./api": "./dist/api.mjs"},
            {"./api": {"types": None}},
            {"./api": {}},
            {"./api": {"types": "./dist/api.mjs"}},
        ):
            with (
                self.subTest(bad=bad),
                self.assertRaisesRegex(InlineManifestError, "F8b"),
            ):
                checked_npm_entry_points({"type": "module", "exports": bad}, FILES)


if __name__ == "__main__":
    unittest.main()
