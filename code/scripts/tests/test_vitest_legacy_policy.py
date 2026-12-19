"""Tests for the per-manifest legacy test-tooling ratchet (spec B06b)."""

from __future__ import annotations

import contextlib
import io
import json
import subprocess
import sys
import tempfile
import unittest
from collections.abc import Mapping
from pathlib import Path

SCRIPTS_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SCRIPTS_DIR))

import vitest_legacy_policy as legacy

SHARDS = Path("code/specs/data/vitest-legacy")


def git(root: Path, *args: str) -> None:
    subprocess.run(
        ["git", "-c", "user.email=t@t", "-c", "user.name=t", *args],
        cwd=root,
        check=True,
        capture_output=True,
    )


class RatchetTests(unittest.TestCase):
    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        git(self.root, "init", "-q")

    def manifest(self, package: str, dev: Mapping[str, str]) -> str:
        relative = f"code/packages/typescript/{package}/package.json"
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(
            json.dumps({"name": package, "devDependencies": dict(dev)}),
            encoding="utf-8",
        )
        git(self.root, "add", relative)
        return relative

    def shard(self, manifest: str, names: list[str], text: str | None = None) -> Path:
        path = self.root / SHARDS / legacy.shard_name(manifest)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text or legacy.render_shard(manifest, names), encoding="utf-8")
        git(self.root, "add", path.relative_to(self.root).as_posix())
        return path

    def commit(self) -> None:
        git(self.root, "commit", "-q", "-m", "x")

    def problems(
        self,
        base_ref: str | None = None,
        inventory: dict[str, set[str]] | None = None,
    ) -> list[str]:
        return legacy.check(self.root, base_ref, inventory)

    def test_clean_when_every_legacy_manifest_has_its_exact_shard(self) -> None:
        manifest = self.manifest("a", {"vitest": "^3", "typescript": "5"})
        self.shard(manifest, ["vitest"])
        self.assertEqual(self.problems(), [])

    def test_unlisted_manifest_is_rejected_with_a_migration_hint(self) -> None:
        manifest = self.manifest("a", {"vitest": "^3"})
        problems = self.problems()
        self.assertEqual(len(problems), 1)
        self.assertIn(manifest, problems[0])
        self.assertIn("vitest", problems[0])
        self.assertIn("test-bootstrap", problems[0])

    def test_stale_shard_for_a_clean_manifest_is_rejected(self) -> None:
        manifest = self.manifest("a", {"typescript": "5"})
        self.shard(manifest, ["vitest"])
        problems = self.problems()
        self.assertEqual(len(problems), 1)
        self.assertIn("stale", problems[0])
        self.assertIn("git rm", problems[0])

    def test_stale_shard_for_a_deleted_manifest_is_rejected(self) -> None:
        manifest = self.manifest("a", {"vitest": "^3"})
        self.shard(manifest, ["vitest"])
        git(self.root, "rm", "-q", "-f", manifest)
        self.assertTrue(any("stale" in p for p in self.problems()))

    def test_content_mismatch_is_rejected(self) -> None:
        manifest = self.manifest("a", {"vitest": "^3", "jsdom": "^26"})
        self.shard(manifest, ["vitest"])
        problems = self.problems()
        self.assertEqual(len(problems), 1)
        self.assertIn("content differs", problems[0])
        self.assertIn("jsdom", problems[0])

    def test_semantically_equal_but_reformatted_shard_is_rejected(self) -> None:
        manifest = self.manifest("a", {"vitest": "^3"})
        self.shard(
            manifest,
            ["vitest"],
            text=json.dumps(json.loads(legacy.render_shard(manifest, ["vitest"])))
            + "\n",
        )
        self.assertTrue(any("content differs" in p for p in self.problems()))

    def test_testing_library_and_vitest_scopes_match_as_wildcards(self) -> None:
        manifest = self.manifest(
            "a",
            {
                "@testing-library/react": "16",
                "@testing-library/user-event": "14",
                "@vitest/ui": "3",
                "@vitest/coverage-v8": "3",
            },
        )
        problems = self.problems()
        self.assertEqual(len(problems), 1)
        for name in (
            "@testing-library/react",
            "@testing-library/user-event",
            "@vitest/ui",
            "@vitest/coverage-v8",
        ):
            self.assertIn(name, problems[0])
        self.assertIn(manifest, problems[0])

    def test_every_legacy_name_is_recognised(self) -> None:
        names = ["vitest", "jsdom", "happy-dom", "jest", "ts-jest", "@types/jest"]
        for name in names:
            self.assertTrue(legacy.is_legacy_name(name), name)

    def test_non_legacy_dependencies_are_ignored(self) -> None:
        self.manifest("a", {"typescript": "5", "vite": "6", "react": "19"})
        self.manifest("b", {"@testing/other": "1", "vitest-like": "1"})
        self.assertEqual(self.problems(), [])

    def test_local_file_edge_named_like_a_legacy_tool_is_ignored(self) -> None:
        self.manifest("vitest", {})
        # A tracked in-repo package literally named "vitest" is a local edge.
        (self.root / "code/packages/typescript/user").mkdir(parents=True)
        user = "code/packages/typescript/user/package.json"
        (self.root / user).write_text(
            json.dumps(
                {"name": "user", "devDependencies": {"vitest": "file:../vitest"}}
            ),
            encoding="utf-8",
        )
        git(self.root, "add", user)
        self.assertEqual(self.problems(), [])

    def test_npm_alias_to_a_legacy_package_is_detected(self) -> None:
        manifest = self.manifest("a", {"runner": "npm:vitest@3.0.0"})
        self.assertIn(manifest, legacy.legacy_inventory(self.root))

    def test_shard_must_be_named_after_its_manifest(self) -> None:
        manifest = self.manifest("a", {"vitest": "^3"})
        path = self.shard(manifest, ["vitest"])
        renamed = path.with_name("wrong.json")
        path.rename(renamed)
        git(self.root, "add", "-A")
        problems = self.problems()
        self.assertTrue(any("file name must be" in p for p in problems))
        self.assertTrue(any("no shard" in p for p in problems))

    def test_duplicate_shards_and_stray_files_are_rejected(self) -> None:
        manifest = self.manifest("a", {"vitest": "^3"})
        self.shard(manifest, ["vitest"])
        stray = self.root / SHARDS / "notes.txt"
        stray.write_text("x", encoding="utf-8")
        git(self.root, "add", stray.relative_to(self.root).as_posix())
        self.assertTrue(any("only *.json shards" in p for p in self.problems()))

    def test_untracked_shard_is_rejected(self) -> None:
        manifest = self.manifest("a", {"vitest": "^3"})
        path = self.shard(manifest, ["vitest"])
        git(self.root, "rm", "-q", "--cached", path.relative_to(self.root).as_posix())
        problems = self.problems()
        self.assertTrue(any("untracked" in p for p in problems))
        self.assertTrue(any("no shard" in p for p in problems))

    def test_symlinked_shard_is_rejected(self) -> None:
        manifest = self.manifest("a", {"vitest": "^3"})
        target = self.root / "outside.json"
        target.write_text(legacy.render_shard(manifest, ["vitest"]), encoding="utf-8")
        link = self.root / SHARDS / legacy.shard_name(manifest)
        link.parent.mkdir(parents=True)
        link.symlink_to(target)
        git(self.root, "add", link.relative_to(self.root).as_posix())
        self.assertTrue(any("regular file" in p for p in self.problems()))

    def test_malformed_shard_content_is_rejected(self) -> None:
        manifest = self.manifest("a", {"vitest": "^3"})
        for text in (
            "{",
            "[]",
            '{"manifest": "x"}',
            json.dumps({"manifest": manifest, "legacy_names": ["typescript"]}),
        ):
            self.shard(manifest, [], text=text)
            self.assertTrue(self.problems(), text)

    def test_shard_name_rejects_paths_outside_the_repository(self) -> None:
        for bad in ("../x/package.json", "/abs/package.json", "a/Cargo.toml"):
            with self.assertRaises(legacy.LegacyPolicyError):
                legacy.shard_name(bad)

    def test_base_ref_rejects_a_new_shard_and_added_names(self) -> None:
        old = self.manifest("old", {"vitest": "^3"})
        self.shard(old, ["vitest"])
        self.commit()
        git(self.root, "branch", "base")
        self.assertEqual(self.problems("base"), [])
        new = self.manifest("new", {"vitest": "^3"})
        self.shard(new, ["vitest"])
        self.assertTrue(any("shard is new" in p for p in self.problems("base")))
        git(self.root, "rm", "-q", "-f", "--cached", new)
        self.manifest("old", {"vitest": "^3", "jsdom": "^26"})
        self.shard(old, ["jsdom", "vitest"])
        self.assertTrue(any("not present at base" in p for p in self.problems("base")))

    def test_base_ref_allows_shrinking_and_removal(self) -> None:
        a = self.manifest("a", {"vitest": "^3", "jsdom": "^26"})
        b = self.manifest("b", {"vitest": "^3"})
        self.shard(a, ["jsdom", "vitest"])
        self.shard(b, ["vitest"])
        self.commit()
        git(self.root, "branch", "base")
        self.manifest("a", {"vitest": "^3"})
        self.shard(a, ["vitest"])
        self.manifest("b", {})
        git(self.root, "rm", "-q", "-f", f"{SHARDS.as_posix()}/{legacy.shard_name(b)}")
        self.assertEqual(self.problems("base"), [])

    def test_base_ref_predating_the_gate_is_not_a_growth_check(self) -> None:
        self.manifest("x", {})
        self.commit()
        git(self.root, "branch", "base")
        manifest = self.manifest("a", {"vitest": "^3"})
        self.shard(manifest, ["vitest"])
        self.assertEqual(self.problems("base"), [])

    def test_unresolvable_base_ref_is_an_error(self) -> None:
        self.manifest("x", {})
        self.commit()
        with self.assertRaises(legacy.policy.PolicyError):
            self.problems("no-such-ref")

    def test_seed_writes_exact_shards_and_refuses_to_run_twice(self) -> None:
        self.manifest("a", {"vitest": "^3", "@vitest/coverage-v8": "3"})
        self.assertEqual(legacy.seed(self.root), 1)
        git(self.root, "add", "-A")
        self.assertEqual(self.problems(), [])
        with self.assertRaises(legacy.policy.PolicyError):
            legacy.seed(self.root)

    def test_command_line_exit_codes_and_fix_hint(self) -> None:
        self.manifest("a", {"vitest": "^3"})
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            code = legacy.main(["check", "--root", str(self.root)])
        self.assertEqual(code, 1)
        self.assertIn("git rm", err.getvalue())
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(legacy.main(["inventory", "--root", str(self.root)]), 0)
        self.assertIn("vitest", out.getvalue())
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(legacy.main(["seed", "--root", str(self.root)]), 0)
        git(self.root, "add", "-A")
        with contextlib.redirect_stdout(out):
            self.assertEqual(legacy.main(["check", "--root", str(self.root)]), 0)

    def test_negative_control_the_check_must_be_what_fails_the_fixture(self) -> None:
        """With the gate disabled the very same fixture reports nothing, so the
        rejection in the neighbouring tests is produced by the gate itself."""

        self.manifest("a", {"vitest": "^3"})
        self.assertTrue(self.problems())
        # Inject an empty inventory (CI-S16 R2) instead of patching the
        # module: with nothing declared, the gate itself reports nothing.
        self.assertEqual(self.problems(inventory={}), [])


class RepositoryStateTests(unittest.TestCase):
    def test_this_repository_satisfies_its_own_ratchet(self) -> None:
        root = SCRIPTS_DIR.parents[1]
        probe = subprocess.run(
            ["git", "rev-parse", "--git-dir"],
            cwd=root,
            check=False,
            capture_output=True,
        )
        if probe.returncode:
            self.skipTest("not a git checkout")
        self.assertEqual(legacy.check(root), [])


if __name__ == "__main__":
    unittest.main()
