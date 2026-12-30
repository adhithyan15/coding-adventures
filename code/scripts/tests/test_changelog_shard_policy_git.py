"""CI-S20 dual-format controls through ordinary commits and the Git adapter."""

from __future__ import annotations

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import changelog_shard_core as core
import changelog_shard_policy as policy


DUAL = (
    "code/packages/go/bitset",
    "code/packages/go/graph",
    "code/packages/ocaml/historical-web",
    "code/packages/rust/hw-proof",
)


class GitDualFormatTests(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.git("init", "-q")
        self.git("config", "user.name", "CI-S20 Test")
        self.git("config", "user.email", "ci-s20@example.invalid")
        for package in DUAL:
            self.put(f"{package}/CHANGELOG.md", "# Original\n")
            self.put(f"{package}/CHANGELOG.d/_meta.md", "# Shards\n")
        self.put("code/packages/go/mono/CHANGELOG.md", "# Old mono\n")
        for path in core.BASELINES:
            entries = ["code/packages/go/mono"] if path == core.MONOLITHS_BASELINE else []
            self.put(path, core.format_baseline(path, entries))
        self.commit("base")
        self.base = self.git("rev-parse", "HEAD").strip()

    def git(self, *args: str) -> str:
        return subprocess.run(
            ["git", "-C", str(self.root), *args], check=True,
            capture_output=True, text=True,
        ).stdout

    def put(self, relative: str, body: str) -> None:
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body)

    def commit(self, message: str) -> None:
        self.git("add", "-A")
        self.git("commit", "-qm", message)

    def check(self, *, base: bool = True) -> tuple[int, list[str], list[str]]:
        out: list[str] = []
        err: list[str] = []
        args = ["check", "--rev", "HEAD"]
        if base:
            args += ["--base-ref", self.base]
        code = policy.main(
            args, repo=policy.GitRepo(policy.git_runner(self.root)),
            info=out.append, problem=err.append,
        )
        return code, out, err

    def test_append_to_each_inherited_dual_is_rejected(self) -> None:
        for package in DUAL:
            with self.subTest(package=package):
                path = self.root / package / "CHANGELOG.md"
                path.write_text("# Original\n- appended\n")
                self.commit("append")
                code, _, errors = self.check()
                self.assertEqual(code, 1, errors)
                self.assertTrue(any(f"R6 {package}" in e for e in errors), errors)
                self.git("reset", "--hard", self.base)

    def test_new_dual_and_case_only_rename_are_rejected(self) -> None:
        self.put("code/packages/go/new/CHANGELOG.md", "# New\n")
        self.put("code/packages/go/new/CHANGELOG.d/_meta.md", "# Shards\n")
        self.commit("new dual")
        code, _, errors = self.check()
        self.assertEqual(code, 1, errors)
        self.assertTrue(any("new dual-format" in e for e in errors), errors)

        self.git("reset", "--hard", self.base)
        self.put("code/packages/go/mono/CHANGELOG.d/_meta.md", "# Shards\n")
        self.commit("shards beside old monolith")
        code, _, errors = self.check()
        self.assertEqual(code, 1, errors)
        self.assertTrue(any("new dual-format" in e for e in errors), errors)

        self.git("reset", "--hard", self.base)
        path = self.root / DUAL[1] / "CHANGELOG.md"
        path.rename(path.with_name("changelog.md"))
        self.commit("case rename")
        code, _, errors = self.check()
        self.assertEqual(code, 1, errors)
        self.assertTrue(any("changed path, mode, or blob" in e for e in errors), errors)

    def test_changed_readd_and_symlink_replacement_are_rejected(self) -> None:
        path = self.root / DUAL[1] / "CHANGELOG.md"
        path.unlink()
        self.commit("delete monolith")
        path.write_text("# Re-added changed bytes\n")
        self.commit("re-add monolith")
        code, _, errors = self.check()
        self.assertEqual(code, 1, errors)
        self.assertTrue(any("changed path, mode, or blob" in e for e in errors), errors)

        self.git("reset", "--hard", self.base)
        path.unlink()
        path.symlink_to("../target")
        self.commit("symlink monolith")
        code, _, errors = self.check()
        self.assertEqual(code, 1, errors)
        self.assertTrue(any("merged regular file" in e for e in errors), errors)

    def test_removed_shards_use_r3_and_shard_only_passes(self) -> None:
        (self.root / DUAL[1] / "CHANGELOG.d/_meta.md").unlink()
        self.commit("remove shard directory")
        code, _, errors = self.check()
        self.assertEqual(code, 1, errors)
        self.assertTrue(any(f"R3 {DUAL[1]}" in e for e in errors), errors)
        self.assertFalse(any(f"R6 {DUAL[1]}" in e for e in errors), errors)

        self.git("reset", "--hard", self.base)
        (self.root / DUAL[1] / "CHANGELOG.md").unlink()
        self.commit("shard only")
        code, _, errors = self.check()
        self.assertEqual(code, 0, errors)

    def test_baseline_edit_cannot_authorize_append(self) -> None:
        (self.root / DUAL[1] / "CHANGELOG.md").write_text("# Changed\n")
        self.put(
            core.MONOLITHS_BASELINE,
            core.format_baseline(core.MONOLITHS_BASELINE,
                                 ["code/packages/go/mono", DUAL[1]]),
        )
        self.commit("attempt self authorization")
        code, _, errors = self.check()
        self.assertEqual(code, 1, errors)
        self.assertTrue(any(f"R6 {DUAL[1]}" in e for e in errors), errors)

    def test_no_base_names_limitation_and_monolith_only_passes(self) -> None:
        code, notes, errors = self.check(base=False)
        self.assertEqual(code, 0, errors)
        self.assertEqual(len([n for n in notes if "cannot be checked" in n]), 4)
        code, _, errors = self.check()
        self.assertEqual(code, 0, errors)


if __name__ == "__main__":
    unittest.main()
