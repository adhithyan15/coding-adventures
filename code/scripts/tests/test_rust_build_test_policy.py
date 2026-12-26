"""Tests for the CI-S17 Rust BUILD test policy (rust_build_test_policy.py).

Every rule in code/specs/CI-S17-rust-builds-run-their-tests.md gets a case
that must be caught and a case that must not.  The crates are built in
temporary directories, so the tests never depend on the state of the
repository.  The one exception, `RealRepositoryTests`, checks the real
`mosaic-compile` crate: as it is now (clean), and with its old BUILD
restored in a copy (caught), which is the bug that started this (#22275).
"""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import rust_build_test_policy as policy

REPO = Path(__file__).resolve().parents[3]


class Tree:
    """A throwaway repository root with helpers to lay out crates."""

    def __init__(self) -> None:
        self._dir = tempfile.TemporaryDirectory()
        self.root = Path(self._dir.name)

    def close(self) -> None:
        self._dir.cleanup()

    def write(self, relative: str, text: str) -> Path:
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path

    def crate(
        self,
        name: str = "foo",
        *,
        build: str | None = "cargo build -p foo\n",
        unit_test: bool = False,
        integration_test: bool = False,
        base: str = "code/packages/rust",
    ) -> str:
        directory = f"{base}/{name}"
        self.write(f"{directory}/Cargo.toml", f'[package]\nname = "{name}"\nversion = "0.1.0"\n')
        body = "pub fn f() {}\n"
        if unit_test:
            body += "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n"
        self.write(f"{directory}/src/lib.rs", body)
        if integration_test:
            self.write(f"{directory}/tests/it.rs", "#[test]\nfn it() {}\n")
        if build is not None:
            self.write(f"{directory}/BUILD", build)
        return directory

    def findings(self) -> dict[str, policy.Finding]:
        return {f.crate_dir: f for f in policy.scan(self.root)}


class TreeTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tree = Tree()
        self.addCleanup(self.tree.close)

    def assertCaught(self, crate: str, detail: str = "") -> policy.Finding:
        found = self.tree.findings()
        self.assertIn(crate, found, f"expected a finding for {crate}")
        self.assertIn(detail, found[crate].detail)
        return found[crate]

    def assertClean(self, crate: str) -> None:
        self.assertNotIn(crate, self.tree.findings())


class R1R2WhatIsACrateWithTests(TreeTest):
    def test_crate_without_tests_is_not_a_finding(self) -> None:
        self.assertClean(self.tree.crate())

    def test_integration_test_file_counts_as_tests(self) -> None:
        self.assertCaught(self.tree.crate(integration_test=True), "no test command in BUILD")

    def test_test_file_in_a_tests_subdirectory_counts(self) -> None:
        crate = self.tree.crate()
        self.tree.write(f"{crate}/tests/common/mod.rs", "pub fn helper() {}\n")
        self.assertCaught(crate)

    def test_unit_test_attribute_counts_as_tests(self) -> None:
        self.assertCaught(self.tree.crate(unit_test=True))

    def test_path_test_attributes_count(self) -> None:
        for attribute in ("#[tokio::test]", "#[tokio::test(flavor = \"multi_thread\")]",
                          "#[ async_std :: test ]"):
            with self.subTest(attribute=attribute):
                tree = Tree()
                self.addCleanup(tree.close)
                crate = tree.crate()
                tree.write(f"{crate}/src/lib.rs", f"{attribute}\nasync fn t() {{}}\n")
                self.assertIn(crate, {f.crate_dir for f in policy.scan(tree.root)})

    def test_cfg_test_alone_is_not_tests(self) -> None:
        crate = self.tree.crate()
        self.tree.write(f"{crate}/src/lib.rs", "#[cfg(test)]\nmod t {}\n#[testing]\nfn x() {}\n")
        self.assertClean(crate)

    def test_test_generating_macros_count_as_tests(self) -> None:
        # rstest and test-case generate the `#[test]` fn themselves.
        for attribute in ("#[rstest]", "#[test_case(1)]", "#[wasm_bindgen_test]"):
            with self.subTest(attribute=attribute):
                tree = Tree()
                self.addCleanup(tree.close)
                crate = tree.crate()
                tree.write(f"{crate}/src/lib.rs", f"{attribute}\nfn t() {{}}\n")
                self.assertIn(crate, {f.crate_dir for f in policy.scan(tree.root)})

    def test_build_output_is_not_searched(self) -> None:
        crate = self.tree.crate()
        self.tree.write(f"{crate}/src/target/gen.rs", "#[test]\nfn t() {}\n")
        self.tree.write(f"{crate}/tests/target/gen.rs", "#[test]\nfn t() {}\n")
        self.assertClean(crate)

    def test_workspace_only_manifest_is_not_a_crate(self) -> None:
        crate = self.tree.crate(integration_test=True)
        self.tree.write(f"{crate}/Cargo.toml", '[workspace]\nmembers = ["a"]\n')
        self.assertClean(crate)

    def test_crate_without_a_build_file_is_out_of_scope(self) -> None:
        self.assertClean(self.tree.crate(build=None, integration_test=True))

    def test_crates_under_programs_are_scanned(self) -> None:
        crate = self.tree.crate(base="code/programs/rust", integration_test=True)
        self.assertCaught(crate)

    def test_crates_outside_the_scan_roots_are_not(self) -> None:
        self.assertClean(self.tree.crate(base="elsewhere", integration_test=True))

    def test_bad_cargo_toml_is_an_error_not_a_pass(self) -> None:
        crate = self.tree.crate(integration_test=True)
        self.tree.write(f"{crate}/Cargo.toml", "[package\n")
        with self.assertRaises(policy.PolicyError):
            policy.scan(self.tree.root)


class R3R4DoesABuildRunTheseTests(TreeTest):
    def runs(self, build: str, *, name: str = "foo") -> bool:
        tree = Tree()
        self.addCleanup(tree.close)
        crate = tree.crate(name, build=build, integration_test=True)
        return crate not in {f.crate_dir for f in policy.scan(tree.root)}

    def test_test_commands_that_count(self) -> None:
        for build in (
            "cargo test -p foo -- --nocapture\n",
            "cargo test\n",
            "cargo test --locked\n",
            "cargo +nightly test -p foo\n",
            "cargo nextest run -p foo\n",
            "cargo llvm-cov -p foo\n",
            "cargo tarpaulin -p foo\n",
            "wasm-pack test --headless --chrome\n",
            "cargo test -pfoo\n",
            "cargo test --package foo\n",
            "cargo test --package=foo\n",
            "set -e\ncargo build -p foo\ncargo test -p foo\n",
        ):
            with self.subTest(build=build):
                self.assertTrue(self.runs(build))

    def test_commands_that_do_not_count(self) -> None:
        for build in (
            "cargo build -p foo\n",
            "cargo check --locked\n",
            "cargo clippy -p foo\n",
            "# cargo test -p foo\ncargo build -p foo\n",
            "cargo build -p foo  # then cargo test\n",
            "cargo testify -p foo\n",
            "echo cargo-test\n",
            "",
        ):
            with self.subTest(build=build):
                self.assertFalse(self.runs(build))

    def test_r4_tests_of_another_package_do_not_count(self) -> None:
        crate = self.tree.crate(build="cargo test -p bar -p baz\n", integration_test=True)
        finding = self.assertCaught(crate, "run tests only for other packages")
        self.assertIn("bar, baz", finding.detail)
        self.assertIn("cargo test -p foo", policy.compare([finding], {}, None)[0])

    def test_r4_this_package_among_others_counts(self) -> None:
        self.assertTrue(self.runs("cargo test -p bar -p foo -p baz\n"))

    def test_r4_package_name_must_match_exactly(self) -> None:
        self.assertFalse(self.runs("cargo test -p foo-extra\n"))
        self.assertFalse(self.runs("cargo test -p fo\n"))

    def test_starlark_rust_rules_count(self) -> None:
        for rule, call in (
            ("library-rules/rust_library.star", "rust_library"),
            ("program-rules/rust_binary.star", "rust_binary"),
        ):
            with self.subTest(rule=rule):
                build = (
                    f'# comment\n\nload("code/packages/starlark/{rule}", "{call}")\n'
                    f'_targets = [\n    {call}(\n        name = "foo",\n    ),\n]\n'
                )
                self.assertTrue(self.runs(build))

    def test_starlark_without_a_rust_rule_call_does_not_count(self) -> None:
        # Loading the rule is not calling it.
        rust = 'load("code/packages/starlark/library-rules/rust_library.star", "rust_library")\n'
        self.assertFalse(self.runs(rust + 'go_library(name = "foo")\n'))
        self.assertFalse(self.runs('load("code/packages/starlark/library-rules/go_library.star", "g")\n'))

    def test_starlark_is_never_also_read_as_shell(self) -> None:
        # The build tool evaluates this as Starlark; a `cargo test` string in
        # it never runs.
        self.assertFalse(self.runs('load("x.star", "go_library")\ncmd = "cargo test"\n'))

    def test_a_shell_build_with_a_stray_load_line_is_shell(self) -> None:
        # The first real line decides, as in the build tool's IsStarlarkBuild.
        self.assertFalse(self.runs("cargo build\nload(rust_library(\n"))

    def test_review_bypasses_do_not_count(self) -> None:
        # Each passed the first version of the gate (security review).
        for build in (
            "cargo build -p foo && cargo test -p bar\n",
            "mkdir -p foo && cargo test -p bar\n",
            "cargo test -p \"$PKG\"\n",
            "cargo test -p=bar\n",
            "cargo test \\\n  -p bar\n",
            "cargo test -p bar -- -p foo\n",
            "cargo test --no-run -p foo\n",
            "cargo test --doc -p foo\n",
            "cargo test --workspace --exclude foo\n",
            "cargo test --manifest-path ../bar/Cargo.toml\n",
            "cargo test --manifest-path=$M\n",
            "cargo nextest list\n",
            "cargo nextest archive --archive-file a.tar.zst\n",
            "cargo llvm-cov report\n",
            "echo cargo test\n",
            "printf 'cargo test'\n",
            "cargo test 'unclosed\n",
        ):
            with self.subTest(build=build):
                self.assertFalse(self.runs(build))

    def test_statement_forms_that_count(self) -> None:
        for build in (
            "set -e; cargo test -p foo\n",
            "cargo build -p foo && cargo test -p foo\n",
            "RUST_BACKTRACE=1 cargo test\n",
            "if cargo test; then echo ok; fi\n",
            "cargo test \\\n  -p foo\n",
            "cargo test -p foo -- --nocapture\n",
            "cargo test --manifest-path Cargo.toml\n",
            "cargo test --manifest-path=./Cargo.toml -p foo\n",
            "cargo test --locked --manifest-path ../Cargo.toml -p foo\n",
            "cargo llvm-cov nextest -p foo\n",
        ):
            with self.subTest(build=build):
                self.assertTrue(self.runs(build))

    def test_arguments_after_double_dash_are_not_cargos(self) -> None:
        self.assertEqual(
            policy.statement_runs_tests_of(["cargo", "test", "-p", "bar", "--", "-p", "foo"], "foo"),
            "bar",
        )

    def test_only_build_files_the_build_tool_runs_count(self) -> None:
        crate = self.tree.crate(integration_test=True)
        for ignored in ("BUILD_disabled", "BUILD.bak", "BUILD_old"):
            self.tree.write(f"{crate}/{ignored}", "cargo test -p foo\n")
        self.assertCaught(crate)
        for name in ("BUILD_linux", "BUILD_mac", "BUILD_mac_and_linux"):
            with self.subTest(name=name):
                tree = Tree()
                self.addCleanup(tree.close)
                other = tree.crate(integration_test=True)
                tree.write(f"{other}/{name}", "cargo test -p foo\n")
                self.assertNotIn(other, {f.crate_dir for f in policy.scan(tree.root)})

    def test_echoed_script_name_is_not_followed(self) -> None:
        crate = self.tree.crate(build="echo tools/t.sh\n", integration_test=True)
        self.tree.write(f"{crate}/tools/t.sh", "cargo test\n")
        self.assertCaught(crate)

    def test_a_platform_build_file_is_enough(self) -> None:
        crate = self.tree.crate(build='echo "SKIP: Windows only"\n', integration_test=True)
        self.assertCaught(crate)
        self.tree.write(f"{crate}/BUILD_windows", "cargo test -p foo\n")
        self.assertClean(crate)

    def test_script_that_runs_tests_counts(self) -> None:
        for call in ("sh tools/run-tests.sh", "bash ./tools/run-tests.sh", "./tools/run-tests.sh"):
            with self.subTest(call=call):
                tree = Tree()
                self.addCleanup(tree.close)
                crate = tree.crate(build=f"{call}\n", integration_test=True)
                tree.write(f"{crate}/tools/run-tests.sh", "set -e\ncargo test --release\n")
                self.assertNotIn(crate, {f.crate_dir for f in policy.scan(tree.root)})

    def test_script_that_only_builds_does_not_count(self) -> None:
        # The dart/*-native shape: the script builds the cdylib and runs the
        # Dart tests, but never the crate's own Rust tests.
        crate = self.tree.crate(build="sh tools/run-tests.sh\n", unit_test=True)
        self.tree.write(f"{crate}/tools/run-tests.sh", "cargo build --release -q\ndart test\n")
        self.assertCaught(crate)

    def test_scripts_outside_the_crate_are_not_followed(self) -> None:
        crate = self.tree.crate(build="sh ../shared/run.sh\n", integration_test=True)
        self.tree.write("code/packages/rust/shared/run.sh", "cargo test\n")
        self.assertCaught(crate)

    def test_scripts_are_followed_one_level_only(self) -> None:
        crate = self.tree.crate(build="sh a.sh\n", integration_test=True)
        self.tree.write(f"{crate}/a.sh", "sh b.sh\n")
        self.tree.write(f"{crate}/b.sh", "cargo test\n")
        self.assertCaught(crate)

    def test_missing_script_is_not_a_crash(self) -> None:
        self.assertCaught(self.tree.crate(build="sh tools/absent.sh\n", integration_test=True))


class Robustness(TreeTest):
    """Hostile repository content: symlinks, devices, huge or odd files."""

    def test_symlinked_build_outside_the_crate_is_not_read(self) -> None:
        crate = self.tree.crate(build=None, integration_test=True)
        outside = self.tree.write("elsewhere/BUILD", "cargo test -p foo\n")
        (self.tree.root / crate / "BUILD").symlink_to(outside)
        self.assertClean(crate)  # no BUILD the gate will read: out of scope
        self.tree.write(f"{crate}/BUILD_windows", "cargo build\n")
        self.assertCaught(crate)

    def test_symlinked_source_to_a_device_is_not_read(self) -> None:
        crate = self.tree.crate()
        (self.tree.root / crate / "src" / "zero.rs").symlink_to("/dev/zero")
        self.assertClean(crate)  # finishes, and the device is never read

    def test_symlinked_tests_and_src_dirs_are_not_walked(self) -> None:
        crate = self.tree.crate()
        outside = self.tree.root / "elsewhere"
        self.tree.write("elsewhere/t.rs", "#[test]\nfn t() {}\n")
        (self.tree.root / crate / "tests").symlink_to(outside, target_is_directory=True)
        self.assertClean(crate)

    def test_symlinked_scan_root_is_not_walked(self) -> None:
        self.tree.crate(base="real/rust", integration_test=True)
        (self.tree.root / "code").mkdir()
        (self.tree.root / "code/programs").symlink_to(
            self.tree.root / "real", target_is_directory=True
        )
        self.assertEqual(policy.scan(self.tree.root), [])

    def test_oversized_file_is_an_error_not_a_skip(self) -> None:
        crate = self.tree.crate()
        path = self.tree.root / crate / "src" / "big.rs"
        with path.open("wb") as handle:
            handle.truncate(policy.MAX_FILE_BYTES + 1)
        with self.assertRaises(policy.PolicyError):
            policy.scan(self.tree.root)

    def test_non_utf8_cargo_toml_is_a_policy_error(self) -> None:
        crate = self.tree.crate(integration_test=True)
        (self.tree.root / crate / "Cargo.toml").write_bytes(b'[package]\nname = "\xff"\n')
        with self.assertRaises(policy.PolicyError):
            policy.scan(self.tree.root)

    def test_dangling_symlink_is_ignored(self) -> None:
        crate = self.tree.crate(integration_test=True)
        (self.tree.root / crate / "src" / "gone.rs").symlink_to(self.tree.root / "nope.rs")
        self.assertCaught(crate)

    def test_blank_line_flood_is_linear(self) -> None:
        import time

        crate = self.tree.crate(build="\n" * 200_000 + "cargo build\n", integration_test=True)
        started = time.monotonic()
        self.assertCaught(crate)
        self.assertLess(time.monotonic() - started, 5.0)

    def test_missing_allowlist_is_a_policy_error(self) -> None:
        self.assertEqual(policy.main(["check", "--root", str(self.tree.root)]), 2)


ENTRY: dict[str, str] = {"crate": "code/packages/rust/foo", "reason": "r", "reference": "#1"}


class Ratchet(unittest.TestCase):
    finding = policy.Finding("code/packages/rust/foo", "foo", "no test command in BUILD")
    entry = ENTRY

    def test_unlisted_finding_fails(self) -> None:
        problems = policy.compare([self.finding], {}, None)
        self.assertEqual(len(problems), 1)
        self.assertIn("its tests run in no BUILD", problems[0])

    def test_listed_finding_passes(self) -> None:
        self.assertEqual(policy.compare([self.finding], {self.entry["crate"]: self.entry}, None), [])

    def test_stale_entry_fails(self) -> None:
        problems = policy.compare([], {self.entry["crate"]: self.entry}, None)
        self.assertEqual(len(problems), 1)
        self.assertIn("no longer a finding", problems[0])

    def test_growth_against_the_base_fails(self) -> None:
        allowed = {self.entry["crate"]: self.entry}
        problems = policy.compare([self.finding], allowed, {})
        self.assertEqual(len(problems), 1)
        self.assertIn("may only shrink", problems[0])
        self.assertEqual(policy.compare([self.finding], allowed, allowed), [])

    def test_allowlist_must_be_well_formed(self) -> None:
        bad = [
            "not json",
            "[]",
            '{"schema": 2, "entries": []}',
            '{"schema": true, "entries": []}',
            '{"schema": 1.0, "entries": []}',
            '{"schema": 1}',
            '{"schema": 1, "entries": ["x"]}',
            '{"schema": 1, "entries": [{"crate": "a", "reason": "r"}]}',
            '{"schema": 1, "entries": [{"crate": "a", "reason": " ", "reference": "#1"}]}',
            json.dumps({"schema": 1, "entries": [self.entry, self.entry]}),
        ]
        for text in bad:
            with self.subTest(text=text), self.assertRaises(policy.PolicyError):
                policy.parse_allowlist(text, "test")


class BaseRef(unittest.TestCase):
    """`--base-ref` against a real (temporary) git repository."""

    def setUp(self) -> None:
        self.tree = Tree()
        self.addCleanup(self.tree.close)
        self.git("init", "-q")
        self.git("config", "user.email", "test@example.invalid")
        self.git("config", "user.name", "test")
        self.tree.write("README", "x\n")
        self.git("add", ".")
        self.git("commit", "-q", "-m", "first")

    def git(self, *args: str) -> None:
        subprocess.run(["git", *args], cwd=self.tree.root, check=True, capture_output=True)

    def test_allowlist_absent_at_base_means_no_growth_check(self) -> None:
        self.assertIsNone(policy.load_base_allowlist(self.tree.root, "HEAD"))

    def test_allowlist_present_at_base_is_read(self) -> None:
        text = json.dumps({"schema": 1, "entries": [ENTRY]})
        self.tree.write(policy.ALLOWLIST.as_posix(), text)
        self.git("add", ".")
        self.git("commit", "-q", "-m", "allowlist")
        base = policy.load_base_allowlist(self.tree.root, "HEAD")
        self.assertEqual(set(base), {ENTRY["crate"]})

    def test_unreadable_base_blob_is_an_error_not_absence(self) -> None:
        # A blobless CI checkout whose lazy fetch fails looks like this: the
        # tree lists the allowlist, but its blob cannot be read.  That must
        # not switch the growth check off (security review, CWE-636).
        text = json.dumps({"schema": 1, "entries": [ENTRY]})
        self.tree.write(policy.ALLOWLIST.as_posix(), text)
        self.git("add", ".")
        self.git("commit", "-q", "-m", "allowlist")
        blob = subprocess.run(
            ["git", "rev-parse", f"HEAD:{policy.ALLOWLIST.as_posix()}"],
            cwd=self.tree.root, check=True, capture_output=True, text=True,
        ).stdout.strip()
        (self.tree.root / ".git" / "objects" / blob[:2] / blob[2:]).unlink()
        with self.assertRaises(policy.PolicyError):
            policy.load_base_allowlist(self.tree.root, "HEAD")

    def test_unreadable_base_tree_is_an_error_not_absence(self) -> None:
        # The commit resolves but its tree cannot be listed: "git failed" must
        # not be mistaken for "the allowlist did not exist".
        tree = subprocess.run(
            ["git", "rev-parse", "HEAD^{tree}"],
            cwd=self.tree.root, check=True, capture_output=True, text=True,
        ).stdout.strip()
        (self.tree.root / ".git" / "objects" / tree[:2] / tree[2:]).unlink()
        with self.assertRaises(policy.PolicyError):
            policy.load_base_allowlist(self.tree.root, "HEAD")

    def test_unknown_or_option_like_refs_are_errors(self) -> None:
        for ref in ("no-such-ref", "", "--output=/tmp/x", "-p", "HEAD main"):
            with self.subTest(ref=ref), self.assertRaises(policy.PolicyError):
                policy.load_base_allowlist(self.tree.root, ref)

    def test_check_end_to_end(self) -> None:
        crate = self.tree.crate(integration_test=True)
        self.tree.write(policy.ALLOWLIST.as_posix(), '{"schema": 1, "entries": []}\n')
        self.assertEqual(policy.main(["check", "--root", str(self.tree.root)]), 1)
        entry = {"crate": crate, "reason": "r", "reference": "#1"}
        self.tree.write(policy.ALLOWLIST.as_posix(), json.dumps({"schema": 1, "entries": [entry]}))
        self.assertEqual(policy.main(["check", "--root", str(self.tree.root)]), 0)
        self.git("add", ".")
        self.git("commit", "-q", "-m", "base")
        self.tree.write(f"{crate}/BUILD", "cargo test -p foo\n")
        # Fixed, but the entry is still listed: stale.
        self.assertEqual(policy.main(["check", "--root", str(self.tree.root), "--base-ref", "HEAD"]), 1)


class RealRepositoryTests(unittest.TestCase):
    """The crate that motivated CI-S17, as it is and as it was."""

    crate = REPO / "code/packages/rust/mosaic-compile"

    def test_mosaic_compile_runs_its_tests_now(self) -> None:
        self.assertIsNone(policy.judge(self.crate, REPO))

    def test_negative_control_old_mosaic_compile_build_is_caught(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            copy = root / "code/packages/rust/mosaic-compile"
            shutil.copytree(self.crate, copy, ignore=shutil.ignore_patterns("target"))
            (copy / "BUILD").write_text("cargo build -p mosaic-compile\n", encoding="utf-8")
            finding = policy.judge(copy, root)
        self.assertIsNotNone(finding)
        self.assertEqual(finding.crate_dir, "code/packages/rust/mosaic-compile")

    def test_repository_passes_its_own_allowlist(self) -> None:
        allowed = policy.parse_allowlist(
            (REPO / policy.ALLOWLIST).read_text(encoding="utf-8"), "allowlist"
        )
        self.assertEqual(policy.compare(policy.scan(REPO), allowed, None), [])


if __name__ == "__main__":
    unittest.main()
