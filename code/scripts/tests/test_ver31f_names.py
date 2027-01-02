"""Refusal cases for the npm name and source path trust boundary."""

from __future__ import annotations

import copy
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from check_first_party_names import NAME_MAP, _verify_installed_npm_links
from ver31f_names import MAP_SCHEMA, FirstPartyMapError, verify_names, verify_npm_lock

ENTRY = {
    "lane": "typescript",
    "registry": "npm",
    "name": "@coding-adventures/example-a",
    "path": "code/packages/typescript/example-a",
    "publisher": "example-publisher",
}


def encode(entries: list[dict[str, str]]) -> bytes:
    return json.dumps({"schema": MAP_SCHEMA, "packages": entries}).encode()


class TestNameMap(unittest.TestCase):
    def test_keeps_every_historical_entry_and_accepts_a_new_mapping(self):
        added = {
            **ENTRY,
            "name": "@coding-adventures/example-b",
            "path": "code/packages/typescript/example-b",
        }
        old = encode([ENTRY])
        new = encode([ENTRY, added])
        manifests = {
            entry["path"] + "/package.json": json.dumps(
                {"name": entry["name"]}
            ).encode()
            for entry in (ENTRY, added)
        }
        result = verify_names(new, new, [old], manifests.__getitem__)
        self.assertEqual(set(result), {ENTRY["name"], added["name"]})

    def test_rejects_protected_disagreement_and_json_duplicates_before_reading_manifests(
        self,
    ):
        def unexpected(path: str) -> bytes:
            self.fail(f"unexpected manifest read: {path}")

        names = encode([ENTRY])
        with self.assertRaisesRegex(FirstPartyMapError, "protected main"):
            verify_names(names + b"\n", names, [], unexpected)
        duplicate = names.replace(b'"packages":', b'"packages": [], "packages":', 1)
        with self.assertRaisesRegex(FirstPartyMapError, "unique keys"):
            verify_names(duplicate, duplicate, [], unexpected)

    def test_rejects_historical_removal_publisher_change_and_path_change(self):
        historic = encode([ENTRY])
        for entries in (
            [],
            [{**ENTRY, "publisher": "new"}],
            [{**ENTRY, "path": "code/packages/typescript/renamed"}],
        ):
            with self.subTest(entries=entries):
                current = encode(entries)
                with self.assertRaisesRegex(FirstPartyMapError, "removed or remapped"):
                    verify_names(current, current, [historic], lambda _: b"{}")

    def test_rejects_ambiguous_wrong_scope_and_unbound_mappings(self):
        scenarios = (
            ([ENTRY, {**ENTRY, "name": "@coding-adventures/example-b"}], "one-to-one"),
            (
                [
                    ENTRY,
                    {
                        **ENTRY,
                        "name": "@coding-adventures/example_a",
                        "path": "code/packages/typescript/example-b",
                    },
                ],
                "punctuation removal",
            ),
            ([{**ENTRY, "path": "code/packages/rust/example-a"}], "declared lane"),
            ([{**ENTRY, "name": "@other-org/example-a"}], "scoped TypeScript"),
            ([ENTRY], "mapped package manifest"),
        )
        for entries, diagnostic in scenarios:
            with self.subTest(diagnostic=diagnostic):
                raw = encode(entries)
                with self.assertRaisesRegex(FirstPartyMapError, diagnostic):
                    verify_names(
                        raw, raw, [], lambda _: b'{"name":"@coding-adventures/other"}'
                    )

    def test_cli_uses_the_commit_and_rejects_a_symlink_manifest(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)

            def git(*args: str, input_bytes: bytes | None = None) -> str:
                return (
                    subprocess.run(
                        ["git", "-C", str(repo), *args],
                        input=input_bytes,
                        check=True,
                        capture_output=True,
                    )
                    .stdout.decode()
                    .strip()
                )

            git("init", "--quiet")
            git("config", "user.name", "Test Author")
            git("config", "user.email", "tests@example.invalid")
            git("config", "commit.gpgsign", "false")
            map_path = repo / NAME_MAP
            map_path.parent.mkdir(parents=True)
            map_path.write_bytes(encode([ENTRY]))
            package_rel = ENTRY["path"] + "/package.json"
            manifest = repo / package_rel
            manifest.parent.mkdir(parents=True)
            manifest.write_text(json.dumps({"name": ENTRY["name"]}), encoding="utf-8")
            git("add", ".")
            git("commit", "--quiet", "-m", "source snapshot")
            good = git("rev-parse", "HEAD")
            # A local edit cannot change the committed manifest the judge sees.
            manifest.write_text("{}", encoding="utf-8")
            command = [
                sys.executable,
                str(Path(__file__).resolve().parents[1] / "check_first_party_names.py"),
                "--repo-root",
                str(repo),
                "--protected-main",
                good,
            ]
            passed = subprocess.run(
                [*command, "--candidate", good, "--released", good],
                capture_output=True,
                text=True,
                check=True,
            )
            self.assertIn("verified 1", passed.stdout)

            link = git(
                "hash-object", "-w", "--stdin", input_bytes=b"other-package.json"
            )
            git("update-index", "--cacheinfo", f"120000,{link},{package_rel}")
            git("commit", "--quiet", "-m", "moved authority to a link")
            bad = git("rev-parse", "HEAD")
            refused = subprocess.run(
                [*command, "--candidate", bad],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(refused.returncode, 1)
            self.assertIn("not a regular file", refused.stderr)


class TestNpmSourceLocks(unittest.TestCase):
    def setUp(self):
        self.child = {
            **ENTRY,
            "name": "@coding-adventures/example-b",
            "path": "code/packages/typescript/example-b",
        }
        root_name, child_name = ENTRY["name"], self.child["name"]
        self.specifier = "file:../example-b"
        self.root_doc = {
            "name": root_name,
            "version": "1.0.0",
            "dependencies": {child_name: self.specifier},
        }
        self.child_doc = {
            "name": child_name,
            "version": "2.0.0",
            "devDependencies": {"typescript": "^5.9.3"},
        }
        self.link_path = "node_modules/" + child_name
        self.lock = {
            "name": root_name,
            "version": "1.0.0",
            "lockfileVersion": 3,
            "packages": {
                "": copy.deepcopy(self.root_doc),
                "../example-b": copy.deepcopy(self.child_doc),
                self.link_path: {"resolved": "../example-b", "link": True},
            },
        }

    def read(self, path: str) -> bytes:
        inputs = {
            ENTRY["path"] + "/package.json": self.root_doc,
            ENTRY["path"] + "/package-lock.json": self.lock,
            self.child["path"] + "/package.json": self.child_doc,
        }
        return json.dumps(inputs[path]).encode()

    def verify(self):
        raw = encode([ENTRY, self.child])
        names = verify_names(raw, raw, [], self.read)
        return verify_npm_lock(ENTRY["name"], names, self.read)

    def test_returns_exact_paths_for_runtime_and_development_links(self):
        self.root_doc["devDependencies"] = dict(self.root_doc["dependencies"])
        self.lock["packages"][""] = copy.deepcopy(self.root_doc)
        edges = self.verify()
        self.assertEqual(
            [edge.section for edge in edges], ["dependencies", "devDependencies"]
        )
        for edge in edges:
            self.assertEqual(edge.module_path, self.link_path)
            self.assertEqual(edge.source_path, self.child["path"])

    def test_observes_the_module_link_and_checks_verified_sources(self):
        edges = self.verify()
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp).resolve()
            consumer = repo / ENTRY["path"]
            source = repo / self.child["path"]
            installed = consumer / self.link_path
            for path in (
                ENTRY["path"] + "/package.json",
                ENTRY["path"] + "/package-lock.json",
                self.child["path"] + "/package.json",
            ):
                file = repo / path
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_bytes(self.read(path))
            runtime_source = source / "index.ts"
            runtime_source.write_bytes(b"export const value = 0;\n")

            def git(*args: str) -> str:
                return subprocess.check_output(
                    ["git", "-C", str(repo), *args], text=True
                ).strip()

            git("init", "--quiet")
            git("config", "user.name", "Test Author")
            git("config", "user.email", "tests@example.invalid")
            git("config", "commit.gpgsign", "false")
            git("config", "core.autocrlf", "false")
            git("add", ".")
            git("commit", "--quiet", "-m", "mapped sources")
            candidate = git("rev-parse", "HEAD")
            installed.parent.mkdir(parents=True)
            installed.symlink_to(source, target_is_directory=True)
            _verify_installed_npm_links(repo, candidate, ENTRY["path"], edges)

            with self.assertRaisesRegex(FirstPartyMapError, "HEAD differs"):
                _verify_installed_npm_links(repo, "a" * 40, ENTRY["path"], edges)
            runtime_source.write_bytes(b"export const value = 1;\n")
            with self.assertRaisesRegex(
                FirstPartyMapError, "differs from the verified"
            ):
                _verify_installed_npm_links(repo, candidate, ENTRY["path"], edges)
            runtime_source.write_bytes(b"export const value = 0;\n")
            working_manifest = source / "package.json"

            installed.unlink()
            installed.mkdir()
            (installed / "package.json").write_bytes(working_manifest.read_bytes())
            with self.assertRaisesRegex(FirstPartyMapError, "different source"):
                _verify_installed_npm_links(repo, candidate, ENTRY["path"], edges)
            (installed / "package.json").unlink()
            installed.rmdir()
            installed.symlink_to(repo / "missing", target_is_directory=True)
            with self.assertRaisesRegex(FirstPartyMapError, "missing or unreadable"):
                _verify_installed_npm_links(repo, candidate, ENTRY["path"], edges)

            installed.unlink()
            scope = installed.parent
            scope_alias = scope.with_name("scope-backup")
            scope.rename(scope_alias)
            scope.symlink_to(scope_alias, target_is_directory=True)
            (scope_alias / installed.name).symlink_to(source, target_is_directory=True)
            with self.assertRaisesRegex(FirstPartyMapError, "real directory"):
                _verify_installed_npm_links(repo, candidate, ENTRY["path"], edges)

    def test_refuses_wrong_link_and_stale_source_record(self):
        self.lock["packages"][self.link_path]["resolved"] = "../unused"
        with self.assertRaisesRegex(FirstPartyMapError, "lock link differs"):
            self.verify()
        self.lock["packages"][self.link_path]["resolved"] = "../example-b"
        self.lock["packages"]["../example-b"]["devDependencies"]["typescript"] = (
            "^5.0.0"
        )
        with self.assertRaisesRegex(FirstPartyMapError, "devDependencies differs"):
            self.verify()

    def test_refuses_registry_ranges_and_source_aliases(self):
        for specifier in (
            "^2.0.0",
            "file:../other",
            "workspace:*",
            "npm:@coding-adventures/example-b@2.0.0",
        ):
            with self.subTest(specifier=specifier):
                self.root_doc["dependencies"][self.child["name"]] = specifier
                self.lock["packages"][""] = copy.deepcopy(self.root_doc)
                with self.assertRaisesRegex(
                    FirstPartyMapError, "mapped sibling|protected map path"
                ):
                    self.verify()

    def test_refuses_a_third_party_runtime_dependency_and_first_party_alias(self):
        self.root_doc["dependencies"]["unmapped-library"] = "^1.0.0"
        self.lock["packages"][""] = copy.deepcopy(self.root_doc)
        with self.assertRaisesRegex(FirstPartyMapError, "mapped sibling"):
            self.verify()

        del self.root_doc["dependencies"]["unmapped-library"]
        self.root_doc["devDependencies"] = {
            "alternate-name": "npm:@coding-adventures/example-b@2.0.0"
        }
        self.lock["packages"][""] = copy.deepcopy(self.root_doc)
        with self.assertRaisesRegex(FirstPartyMapError, "mapped package name"):
            self.verify()

    def test_external_development_names_match_the_installed_lock_identity(self):
        self.root_doc["devDependencies"] = {"typescript": "^5.9.3"}
        self.lock["packages"][""] = copy.deepcopy(self.root_doc)
        path = "node_modules/typescript"
        with self.assertRaisesRegex(FirstPartyMapError, "mismatched lock identity"):
            self.verify()
        record = {"version": "5.9.3"}
        self.lock["packages"][path] = record
        with self.assertRaisesRegex(
            FirstPartyMapError, "mismatched registry resolution"
        ):
            self.verify()
        record["resolved"] = (
            "https://registry.npmjs.org/typescript/-/typescript-5.9.3.tgz"
        )
        self.assertEqual(len(self.verify()), 1)
        record["resolved"] = (
            "https://registry.npmjs.org/@coding-adventures/example-b/-/example-b-5.9.3.tgz"
        )
        with self.assertRaisesRegex(
            FirstPartyMapError, "mismatched registry resolution"
        ):
            self.verify()
        record["name"] = self.child["name"]
        with self.assertRaisesRegex(FirstPartyMapError, "mismatched lock identity"):
            self.verify()

    def test_refuses_malformed_dependency_names_before_interpolation(self):
        self.root_doc["dependencies"]["malformed\nname"] = "^1.0.0"
        self.lock["packages"][""] = copy.deepcopy(self.root_doc)
        with self.assertRaisesRegex(FirstPartyMapError, "must map package names"):
            self.verify()


if __name__ == "__main__":
    unittest.main()
