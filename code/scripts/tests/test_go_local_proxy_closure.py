"""Bounded falsification tests for the temporary Go proxy rehearsal."""

from pathlib import Path
import sys
import tempfile
import unittest
import zipfile


sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import go_local_proxy_closure as closure  # noqa: E402


class ManifestRewriteTests(unittest.TestCase):
    def test_known_sibling_is_versioned_and_local_replace_removed(self):
        original = (
            f"module {closure.PREFIX}separate-chaining-hash-map\n\n"
            "go 1.26\n\n"
            f"require {closure.PREFIX}hash-functions v0.0.0\n\n"
            f"replace {closure.PREFIX}hash-functions => ../hash-functions\n"
        ).encode()
        rewritten = closure.rewrite_manifest(
            "separate-chaining-hash-map", original
        ).decode()
        self.assertIn(f"{closure.PREFIX}hash-functions v0.0.1", rewritten)
        self.assertNotIn("replace", rewritten)
        self.assertNotIn("v0.0.0", rewritten)

    def test_rejects_unknown_replacement_target(self):
        original = (
            f"module {closure.PREFIX}concurrent-hash-map\n"
            f"require {closure.PREFIX}hash-map v0.0.0\n"
            f"replace {closure.PREFIX}hash-map => ../../other-tree\n"
        ).encode()
        with self.assertRaisesRegex(ValueError, "unexpected local replacement"):
            closure.rewrite_manifest("concurrent-hash-map", original)

    def test_replacement_set_must_match_requirements(self):
        original = (
            f"module {closure.PREFIX}separate-chaining-hash-map\n"
            f"require {closure.PREFIX}hash-functions v0.0.0\n"
        ).encode()
        with self.assertRaisesRegex(ValueError, "replacement set differs"):
            closure.rewrite_manifest("separate-chaining-hash-map", original)

    def test_rejects_unversioned_or_missing_dependency(self):
        module = f"module {closure.PREFIX}open-addressing-hash-map\n"
        with self.assertRaisesRegex(ValueError, "unexpected sibling requirement"):
            closure.rewrite_manifest(
                "open-addressing-hash-map",
                (module + f"require {closure.PREFIX}hash-functions v1.0.0\n").encode(),
            )
        with self.assertRaisesRegex(ValueError, "incomplete dependency graph"):
            closure.rewrite_manifest("open-addressing-hash-map", module.encode())

    def test_rejects_wrong_module_path_and_external_dependency(self):
        with self.assertRaisesRegex(ValueError, "unexpected module path"):
            closure.rewrite_manifest(
                "hash-map", b"module github.com/example/hash-map\n"
            )
        with self.assertRaisesRegex(ValueError, "external requirement"):
            closure.rewrite_manifest(
                "hash-map",
                (
                    f"module {closure.PREFIX}hash-map\nrequire github.com/example/other v0.0.0\n"
                ).encode(),
            )


class ProxyShapeTests(unittest.TestCase):
    def test_zip_uses_module_at_version_prefix_and_matching_manifest(self):
        files = {
            "go.mod": f"module {closure.PREFIX}hash-map\n\ngo 1.23\n".encode(),
            "hash_map.go": b"package hashmap\n",
        }
        with tempfile.TemporaryDirectory() as temporary:
            proxy = Path(temporary)
            closure.write_proxy_module(proxy, "hash-map", files, "2026-12-28T00:00:00Z")
            version_dir = proxy / (closure.PREFIX + "hash-map") / "@v"
            self.assertEqual((version_dir / "v0.0.1.mod").read_bytes(), files["go.mod"])
            with zipfile.ZipFile(version_dir / "v0.0.1.zip") as archive:
                prefix = closure.PREFIX + "hash-map@v0.0.1/"
                self.assertEqual(
                    sorted(archive.namelist()),
                    [prefix + "go.mod", prefix + "hash_map.go"],
                )
                self.assertEqual(archive.read(prefix + "go.mod"), files["go.mod"])

    def test_json_stream_parses_adjacent_go_objects(self):
        self.assertEqual(
            closure.json_stream('{"Path":"a"}\n{"Path":"b"}\n'),
            [
                {"Path": "a"},
                {"Path": "b"},
            ],
        )


if __name__ == "__main__":
    unittest.main()
