"""VER31f command manifest checks for directly installed npm CLIs."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from inline_manifest import InlineManifestError, checked_npm_bin

CLI = "dist/bin.js"
CONTENTS = b"#!/usr/bin/env node\nexport {};\n"


class NpmBinTests(unittest.TestCase):
    def test_doc_shard_installed_command_target(self):
        expected = {"doc-shard-cli": CLI}
        for declared in (CLI, "./" + CLI):
            self.assertEqual(
                checked_npm_bin(
                    {"bin": {"doc-shard-cli": declared}},
                    {CLI: CONTENTS},
                    {CLI: 0o755},
                    {"doc-shard-cli"},
                ),
                expected,
            )

    def test_a_library_can_omit_the_bin_map(self):
        self.assertEqual(checked_npm_bin({}, {}, {}, set()), {})
        self.assertEqual(checked_npm_bin({"bin": {}}, {}, {}, set()), {})

    def test_bin_map_must_be_a_literal_object_with_profile_commands(self):
        for value in (
            None,
            CLI,
            [CLI],
            {},
            {"different": CLI},
            {"doc-shard-cli": CLI, "another": CLI},
        ):
            with (
                self.subTest(value=value),
                self.assertRaisesRegex(InlineManifestError, "F8b"),
            ):
                checked_npm_bin(
                    {"bin": value}, {CLI: CONTENTS}, {CLI: 0o755}, {"doc-shard-cli"}
                )
        with self.assertRaisesRegex(InlineManifestError, "profile"):
            checked_npm_bin({}, {}, {}, {"doc-shard-cli"})

    def test_bad_command_name_is_refused(self):
        for name in (1, "", "Doc-Shard", "doc_shard", "a/b", "con", "com1"):
            with (
                self.subTest(name=name),
                self.assertRaisesRegex(InlineManifestError, "name"),
            ):
                checked_npm_bin(
                    {"bin": {name: CLI}}, {CLI: CONTENTS}, {CLI: 0o755}, {name}
                )

    def test_refuses_aliases_and_non_runtime_targets_even_if_looked_up(self):
        for target in (
            None,
            "/dist/cli.js",
            "../dist/cli.js",
            "node_modules/example.js",
            "dist/Node_Modules/example.js",
            "file:/dist/cli.js",
            "dist//cli.js",
            "dist/./cli.js",
            "dist/sub/../cli.js",
            "dist\\cli.js",
            "dist/cli.cjs",
            "dist/cli.d.ts",
            "dist/cli.js?x",
            "dist/%61.js",
            "dist/dollar$.js",
            "dist/accent`.js",
            "dist/exclamation!.js",
            "dist/caret^.js",
            "dist/quote“.js",
            "dist/quote”.js",
            "dist/CON/cli.js",
            "dist/CON.js",
            "dist/sub./cli.js",
            "dist/sub /cli.js",
            "dist/ leading/cli.js",
            "dist/ leading.js",
            "dist/quote„.js",
        ):
            with (
                self.subTest(target=target),
                self.assertRaisesRegex(InlineManifestError, "F8b"),
            ):
                checked_npm_bin(
                    {"bin": {"doc-shard-cli": target}},
                    {target: CONTENTS},
                    {target: 0o755},
                    {"doc-shard-cli"},
                )

    def test_requires_exact_regular_member_and_executable_mode(self):
        for bodies, modes in (
            ({}, {}),
            ({"dist/CLI.js": CONTENTS}, {"dist/CLI.js": 0o755}),
            ({CLI: CONTENTS}, {}),
            ({CLI: CONTENTS}, {CLI: 0o644}),
            ({CLI: CONTENTS}, {CLI: 0o611}),
            ({CLI: CONTENTS}, {CLI: 0o4755}),
        ):
            with (
                self.subTest(bodies=bodies, modes=modes),
                self.assertRaisesRegex(InlineManifestError, "F8b"),
            ):
                checked_npm_bin(
                    {"bin": {"doc-shard-cli": CLI}}, bodies, modes, {"doc-shard-cli"}
                )

    def test_refuses_a_packed_path_that_aliases_the_bin_file_or_its_directory(self):
        for other in ("dist/BIN.js", "dist/bin.js.", "dist/ bin.js", "DIST/extra.js"):
            with (
                self.subTest(other=other),
                self.assertRaisesRegex(InlineManifestError, "alias"),
            ):
                checked_npm_bin(
                    {"bin": {"doc-shard-cli": CLI}},
                    {CLI: CONTENTS, other: b"export {};"},
                    {CLI: 0o755, other: 0o644},
                    {"doc-shard-cli"},
                )

    def test_declared_command_requires_the_exact_node_shebang(self):
        for payload in (
            b"",
            b"export {};",
            CONTENTS.replace(b"node", b"node --flag"),
            CONTENTS.replace(b"\n", b"\r\n"),
        ):
            with (
                self.subTest(payload=payload),
                self.assertRaisesRegex(InlineManifestError, "shebang"),
            ):
                checked_npm_bin(
                    {"bin": {"doc-shard-cli": CLI}},
                    {CLI: payload},
                    {CLI: 0o755},
                    {"doc-shard-cli"},
                )

    def test_accepts_a_compiled_module_for_each_profile_command(self):
        paths = {"make": "dist/sub folder/make.mjs", "copy": "dist/bin/copy.js"}
        self.assertEqual(
            checked_npm_bin(
                {"bin": paths},
                dict.fromkeys(paths.values(), CONTENTS),
                dict.fromkeys(paths.values(), 0o755),
                set(paths),
            ),
            paths,
        )


if __name__ == "__main__":
    unittest.main()
