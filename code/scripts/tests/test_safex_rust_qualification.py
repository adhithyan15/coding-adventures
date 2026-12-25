"""Negative controls for SafeX profile selection and completion verification."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

REPO = Path(__file__).resolve().parents[3]
PROFILE_PATH = REPO / "code/scripts/safex_rust_qualification.py"
PROFILE_SPEC = importlib.util.spec_from_file_location(
    "safex_rust_qualification", PROFILE_PATH
)
assert PROFILE_SPEC is not None and PROFILE_SPEC.loader is not None
profile = importlib.util.module_from_spec(PROFILE_SPEC)
sys.modules[PROFILE_SPEC.name] = profile
PROFILE_SPEC.loader.exec_module(profile)


def libtest_event_lines(names: set[str], ignored: set[str] | None = None) -> str:
    ignored = ignored or set()
    return "\n".join(
        f"test {name}{' - should panic' if name.endswith('reference_work_counter_rejects_overflow') else ''} ... "
        f"{'ignored, full domain' if name in ignored else 'ok'}"
        for name in sorted(names)
    )


def target_log(
    target: str,
    names: set[str],
    passed: int,
    ignored: int = 0,
    filtered: int = 0,
    ignored_names: set[str] | None = None,
) -> str:
    running = {
        "safex_source_language": "     Running tests/safex_source_language.rs (target/debug/deps/safex_source_language-test)",
        "safex_language_conformance": "     Running tests/safex_language_conformance.rs (target/debug/deps/safex_language_conformance-test)",
        "safex_unicode_qualification": "     Running tests/safex_unicode_qualification.rs (target/debug/deps/safex_unicode_qualification-test)",
        "safex_diagnostic_compatibility": "     Running tests/safex_diagnostic_compatibility.rs (target/debug/deps/safex_diagnostic_compatibility-test)",
    }[target]
    return (
        f"{running}\nrunning {len(names)} tests\n"
        f"{libtest_event_lines(names, ignored_names)}\n"
        f"test result: ok. {passed} passed; 0 failed; {ignored} ignored; 0 measured; "
        f"{filtered} filtered out; finished in 0.01s\n"
    )


def valid_source_log() -> str:
    values = (
        "attempts=65641, unique_sources=65641, accepted=4204, unsupported=42563, "
        "invalid=18874, valid_but_resource_limited=0, recognizer_limits=0, "
        "compiler_comparisons=65641, semantic_comparisons=479256"
    )
    return target_log("safex_source_language", profile.SOURCE_TESTS, 13) + (
        f"SafeX source domain: {values}, "
        "rejection_counts={UnsupportedConstruct: 42563, InvalidSyntax: 18874}\n"
    )


def valid_api_log() -> str:
    return target_log("safex_language_conformance", profile.API_TESTS, 13)


def valid_ordinary_unicode_log() -> str:
    return target_log(
        "safex_unicode_qualification",
        {profile.UNICODE_CONTROL, profile.UNICODE_FULL},
        1,
        ignored=1,
        ignored_names={profile.UNICODE_FULL},
    )


def valid_full_unicode_log() -> str:
    report = (
        "SafeX Unicode scalar qualifier: scalars_visited=1112064 "
        "scalars_complete=1112064 utf8_widths=[128, 1920, 61440, 1048576] "
        "compile_attempts=4448257 compile_successes=3336193 diagnostic_errors=1112064 "
        "resource_errors=0 unexpected_compile_errors=0 boolean_calls=14456832 "
        "boolean_completed=14456832 offset_cases=1112064 offset_passes=1112064 "
        "mismatches=0 elapsed_ms=14\nEXHAUSTIVE PASS: full scalar domain\n"
    )
    return (
        "     Running tests/safex_unicode_qualification.rs (target/debug/deps/safex_unicode_qualification-test)\n"
        "running 1 test\n"
        f"test {profile.UNICODE_FULL} ... ok\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.01s\n"
        + report
    )


def valid_compatibility_log() -> str:
    return target_log(
        "safex_diagnostic_compatibility", profile.COMPATIBILITY_TESTS, 1
    )


def valid_program_log() -> str:
    lines = [
        "     Running unittests src/lib.rs (target/debug/deps/regex_engine-test)",
        f"running {len(profile.PROGRAM_TESTS)} tests",
        libtest_event_lines(profile.PROGRAM_TESTS),
        "bounded VM work boundaries: nullable-cycle FullMatch measured steps for aab/aaa=[27, 31]; exact limits completed and one-under limits returned MatchLimitExceeded.",
        "bounded VM live-state boundary: a|a on a peak-per-list=2; exact limit completed and one-under returned MatchStateLimitExceeded.",
        "bounded VM workspace boundary: literal a instructions=4, logical bytes=168; exact limit completed and one-byte-under returned WorkingMemoryLimitExceeded.",
        "bounded VM model check: tuples=90 graphs=3 inputs=15 modes=2; checked.",
        "test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 60 filtered out; finished in 0.01s",
    ]
    return "\n".join(lines) + "\n"


def profile_environment(
    runner_temp: Path, run_id: str = "local", attempt: str = "1"
) -> dict[str, str]:
    return {
        "RUNNER_TEMP": str(runner_temp),
        "GITHUB_RUN_ID": run_id,
        "GITHUB_RUN_ATTEMPT": attempt,
        "SAFEX_ARTIFACT_DIR": str(
            runner_temp / "safex-rust-qualification" / f"{run_id}-{attempt}"
        ),
        "CARGO_HOME": str(runner_temp / "safex-cargo-home" / f"{run_id}-{attempt}"),
        "CARGO_TARGET_DIR": str(
            runner_temp / "safex-rust-target" / f"{run_id}-{attempt}"
        ),
        "CARGO_INCREMENTAL": "0",
        "CARGO_TERM_COLOR": "never",
        "RUST_TEST_THREADS": "1",
        "SAFEX_PROFILE_SELECTED": "true",
        "PATH": os.environ.get("PATH", ""),
        "RUSTUP_HOME": os.environ.get("RUSTUP_HOME", ""),
    }


def write_valid_run(root: Path, env: dict[str, str]) -> Path:
    artifact_dir = Path(env["SAFEX_ARTIFACT_DIR"])
    artifact_dir.mkdir(parents=True, exist_ok=True)
    (Path(env["CARGO_HOME"])).mkdir(parents=True, exist_ok=True)
    profile.write_json(
        artifact_dir / "preflight.json", profile.initial_summary(root, env)
    )
    logs = {
        "1": valid_program_log(),
        "2": (
            valid_source_log()
            + valid_api_log()
            + valid_ordinary_unicode_log()
            + valid_compatibility_log()
        ),
        "3": valid_full_unicode_log(),
    }
    for command_id, log in logs.items():
        (artifact_dir / f"command-{command_id}.log").write_text(log, encoding="utf-8")
        (artifact_dir / f"command-{command_id}.exit").write_text(
            "0\n", encoding="ascii"
        )
        (artifact_dir / f"command-{command_id}.capture.exit").write_text(
            "0\n", encoding="ascii"
        )
    return artifact_dir


def git(root: Path, *args: str) -> None:
    """Run Git in a throwaway repository with a fixed, unsigned identity."""
    subprocess.run(
        [
            "git",
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            *args,
        ],
        cwd=root,
        check=True,
        capture_output=True,
    )


def commit_all(root: Path) -> None:
    git(root, "add", "--all", "--force")
    git(root, "commit", "--quiet", "--message", "fixture")


def make_checkout(root: Path) -> Path:
    """Commit a copy of just the profile inputs, so tests may edit them freely."""
    for relative in profile.PROFILE_INPUTS:
        target = root / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(REPO / relative, target)
    git(root, "init", "--quiet")
    commit_all(root)
    return root


def append(path: Path, text: str) -> None:
    with path.open("a", encoding="utf-8") as handle:
        handle.write(text)


def input_errors(errors: list[str]) -> list[str]:
    """Keep input-identity errors, ignoring e.g. a different local toolchain."""
    return [error for error in errors if "profile input" in error]


class InputIdentityTests(unittest.TestCase):
    """SAFEX16 "Input identity": computed per run, never pinned in the helper."""

    LOCK = "code/packages/rust/Cargo.lock"
    FIXTURE = "code/specs/fixtures/safex-v0/source_tokens.json"

    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        base = Path(temporary.name)
        self.root = make_checkout(base / "checkout")
        self.env = profile_environment(base / "runner")

    def test_committed_lockfile_change_needs_no_edit_to_the_helper(self) -> None:
        before = profile.initial_summary(self.root, self.env)
        append(self.root / self.LOCK, "\n# a dependency edge added elsewhere\n")
        commit_all(self.root)
        after = profile.initial_summary(self.root, self.env)
        self.assertEqual(input_errors(after["errors"]), [])
        self.assertEqual(after["errors"], before["errors"])
        self.assertNotEqual(after["inputs"][self.LOCK], before["inputs"][self.LOCK])
        self.assertEqual(
            after["inputs"][self.LOCK],
            profile.file_identity(self.root, self.LOCK),
        )

    def test_uncommitted_edit_is_refused(self) -> None:
        append(self.root / self.FIXTURE, "\n")
        summary = profile.initial_summary(self.root, self.env)
        self.assertEqual(
            input_errors(summary["errors"]),
            [f"profile input differs from the source commit: {self.FIXTURE}"],
        )

    def test_untracked_input_is_refused(self) -> None:
        git(self.root, "rm", "--quiet", "--cached", self.FIXTURE)
        git(self.root, "commit", "--quiet", "--message", "untrack")
        summary = profile.initial_summary(self.root, self.env)
        self.assertIn(
            f"profile input is not a file in the source commit: {self.FIXTURE}",
            summary["errors"],
        )

    def test_missing_listed_input_is_refused(self) -> None:
        (self.root / self.FIXTURE).unlink()
        summary = profile.initial_summary(self.root, self.env)
        self.assertIn(
            f"preflight: required profile input is missing: {self.FIXTURE}",
            summary["errors"],
        )

    def link_outside(self, relative: str) -> str:
        """Move a file or directory out of the checkout and link back to it.

        The bytes stay identical, so only the path check can notice.
        """
        inside = self.root / relative
        outside = self.root.parent / "outside" / inside.name
        outside.parent.mkdir()
        shutil.move(inside, outside)
        inside.symlink_to(outside, target_is_directory=outside.is_dir())
        return "preflight: profile input is reached through a symlink: "

    def test_symlinked_input_file_is_refused(self) -> None:
        prefix = self.link_outside(self.FIXTURE)
        summary = profile.initial_summary(self.root, self.env)
        self.assertIn(prefix + self.FIXTURE, summary["errors"])

    def test_symlinked_parent_directory_is_refused(self) -> None:
        source = "code/packages/rust/regex-engine/src"
        prefix = self.link_outside(source)
        summary = profile.initial_summary(self.root, self.env)
        self.assertTrue(
            any(error.startswith(prefix + source) for error in summary["errors"]),
            summary["errors"],
        )

    def test_swap_to_symlink_after_preflight_fails_verification(self) -> None:
        artifact_dir = write_valid_run(self.root, self.env)
        prefix = self.link_outside(self.FIXTURE)
        _, errors = profile.validate_preflight_document(
            artifact_dir / "preflight.json", self.root, self.env
        )
        self.assertIn(prefix + self.FIXTURE, errors)
        with contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(profile.verify(self.root, self.env), 1)

    def test_replace_ref_does_not_change_the_recorded_tree(self) -> None:
        def rev_parse(*args: str) -> str:
            return subprocess.run(
                ["git", "--no-replace-objects", "rev-parse", *args],
                cwd=self.root,
                check=True,
                capture_output=True,
                text=True,
            ).stdout.strip()

        head, tree = rev_parse("HEAD"), rev_parse("HEAD^{tree}")
        (self.root / "unrelated.txt").write_text("other tree\n", encoding="utf-8")
        commit_all(self.root)
        other = rev_parse("HEAD")
        git(self.root, "reset", "--quiet", "--hard", head)
        git(self.root, "replace", head, other)

        summary = profile.initial_summary(self.root, self.env)
        self.assertEqual(summary["source"], {"commit": head, "tree": tree})
        self.assertEqual(input_errors(summary["errors"]), [])

    def test_change_during_the_run_fails_verification(self) -> None:
        for committed in (False, True):
            with self.subTest(committed=committed):
                artifact_dir = write_valid_run(self.root, self.env)
                append(self.root / self.LOCK, "\n# changed mid-run\n")
                if committed:
                    commit_all(self.root)
                _, errors = profile.validate_preflight_document(
                    artifact_dir / "preflight.json", self.root, self.env
                )
                self.assertIn(
                    f"preflight.inputs.{self.LOCK}.sha256 does not match "
                    "current expected value",
                    errors,
                )

    def test_locked_refuses_a_lockfile_that_does_not_match_the_manifests(
        self,
    ) -> None:
        """Lockfile integrity is delegated to Cargo, so check the delegation."""
        for command_id in profile.COMMANDS:
            self.assertIn("--locked", profile.profile_argv(command_id))

        workspace = self.root.parent / "cargo-workspace"
        for name in ("app", "dependency"):
            (workspace / name / "src").mkdir(parents=True)
            (workspace / name / "src/lib.rs").write_text("", encoding="utf-8")
            (workspace / name / "Cargo.toml").write_text(
                f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2021"\n',
                encoding="utf-8",
            )
        (workspace / "Cargo.toml").write_text(
            '[workspace]\nmembers = ["app", "dependency"]\nresolver = "2"\n',
            encoding="utf-8",
        )

        def cargo(*args: str) -> subprocess.CompletedProcess[str]:
            return subprocess.run(
                ["cargo", *args, "--offline"],
                cwd=workspace,
                capture_output=True,
                text=True,
                timeout=60,
                check=False,
            )

        self.assertEqual(cargo("generate-lockfile").returncode, 0)
        locked = ("metadata", "--locked", "--format-version", "1")
        self.assertEqual(cargo(*locked).returncode, 0)
        append(
            workspace / "app/Cargo.toml",
            '[dependencies]\ndependency = { path = "../dependency" }\n',
        )
        refused = cargo(*locked)
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("--locked", refused.stderr)


class SafeXProfileTests(unittest.TestCase):
    def test_receipt_inputs_and_complete_test_inventories_are_closed(self) -> None:
        receipt_inputs = {
            "code/packages/rust/regex-engine/tests/support/safex_receipt.rs",
            "code/specs/SAFEX12-bounded-conformance-run-receipts.md",
        }
        self.assertEqual(len(profile.PROFILE_INPUTS), 48)
        self.assertTrue(receipt_inputs.issubset(profile.PROFILE_INPUTS))
        self.assertEqual(len(profile.SOURCE_TESTS), 13)
        self.assertEqual(len(profile.API_TESTS), 13)
        self.assertEqual(len(profile.COMPATIBILITY_TESTS), 1)
        self.assertIn(
            "code/packages/rust/regex-engine/tests/safex_diagnostic_compatibility.rs",
            profile.PROFILE_INPUTS,
        )
        self.assertIn(
            "code/packages/rust/regex-engine/tests/safex_scalar_receipt.rs",
            profile.PROFILE_INPUTS,
        )
        self.assertIn(
            "code/specs/SAFEX09-source-bound-helper-receipts.md",
            profile.PROFILE_INPUTS,
        )
        helper_tests = {
            "safex_receipt::tests::bounded_json_rejects_duplicate_keys_and_limits",
            "safex_receipt::tests::row_identity_and_outcome_digests_are_separate_domains",
        }
        self.assertTrue(helper_tests.issubset(profile.SOURCE_TESTS))
        self.assertTrue(helper_tests.issubset(profile.API_TESTS))
        self.assertIn(
            "fixed_semantic_mutants_have_public_api_discriminators", profile.API_TESTS
        )
        self.assertTrue(
            (
                REPO / "code/packages/rust/regex-engine/tests/support/safex_receipt.rs"
            ).is_file()
        )
        self.assertTrue(
            (REPO / "code/specs/SAFEX12-bounded-conformance-run-receipts.md").is_file()
        )

    def test_all_tracked_engine_rust_sources_are_profile_inputs(self) -> None:
        tracked, errors = profile.tracked_regex_engine_sources(REPO)
        self.assertEqual(errors, [])
        self.assertTrue(tracked)
        self.assertEqual(profile.regex_engine_source_inventory_errors(tracked), [])

        omitted = tracked[-1]
        incomplete_inputs = [path for path in profile.PROFILE_INPUTS if path != omitted]
        self.assertTrue(
            any(
                omitted in error
                for error in profile.regex_engine_source_inventory_errors(
                    tracked, incomplete_inputs
                )
            )
        )

        future_source = "code/packages/rust/regex-engine/src/future_module.rs"
        self.assertTrue(
            any(
                future_source in error
                for error in profile.regex_engine_source_inventory_errors(
                    [*tracked, future_source]
                )
            )
        )

        with tempfile.TemporaryDirectory() as temporary:
            env = profile_environment(Path(temporary))
            with mock.patch.object(
                profile,
                "tracked_regex_engine_sources",
                return_value=([*tracked, future_source], []),
            ):
                summary = profile.initial_summary(REPO, env)
        self.assertTrue(
            any(future_source in error for error in summary["errors"]),
            "preflight must reject a newly tracked Rust source before Cargo runs",
        )

    def test_fixed_argv_selects_the_explicit_ignored_unicode_test_only_in_command_three(
        self,
    ) -> None:
        first, second, third = (profile.profile_argv(key) for key in ("1", "2", "3"))
        self.assertEqual(first[:5], ["cargo", "test", "--locked", "-p", "regex-engine"])
        self.assertIn("program::", first)
        self.assertEqual(first[-1], "--show-output")
        self.assertIn("safex_source_language", second)
        self.assertIn("safex_language_conformance", second)
        self.assertIn("safex_unicode_qualification", second)
        self.assertIn("safex_diagnostic_compatibility", second)
        self.assertEqual(second.count("safex_diagnostic_compatibility"), 1)
        self.assertEqual(second[-1], "--show-output")
        self.assertNotIn("--ignored", second)
        self.assertIn("--ignored", third)
        self.assertIn("--exact", third)
        self.assertEqual(third[-1], "--show-output")
        self.assertEqual(third.count(profile.UNICODE_FULL), 1)
        self.assertEqual(
            profile.TARGETS_BY_COMMAND["2"]["safex_diagnostic_compatibility"],
            {
                "curated_diagnostics_follow_the_public_safex13_discriminators"
            },
        )
        self.assertNotIn(
            "curated_diagnostics_follow_the_public_safex13_discriminators",
            profile.SOURCE_TESTS | profile.API_TESTS,
        )

    def test_ansi_target_heading_is_not_normalized(self) -> None:
        colored = valid_program_log().replace(
            "     Running unittests src/lib.rs",
            "\x1b[1m\x1b[92m     Running\x1b[0m unittests src/lib.rs",
            1,
        )
        _, errors = profile.parse_log_text("1", colored)
        self.assertTrue(
            any("test result outside a registered target" in error for error in errors),
            errors,
        )
        self.assertTrue(
            any("inventory mismatch for program_tests" in error for error in errors),
            errors,
        )

    def test_forbidden_overrides_and_incremental_build_setting_fail_closed(
        self,
    ) -> None:
        clean = {
            "CARGO_INCREMENTAL": "0",
            "CARGO_TERM_COLOR": "never",
            "RUST_TEST_THREADS": "1",
        }
        self.assertEqual(profile.validate_environment(clean), [])
        for color_mode in ("always", "auto", ""):
            with self.subTest(color_mode=color_mode):
                self.assertIn(
                    "CARGO_TERM_COLOR must equal never",
                    profile.validate_environment(clean | {"CARGO_TERM_COLOR": color_mode}),
                )
        missing_color = clean.copy()
        del missing_color["CARGO_TERM_COLOR"]
        self.assertIn(
            "CARGO_TERM_COLOR must equal never",
            profile.validate_environment(missing_color),
        )
        self.assertIn(
            "RUSTFLAGS",
            profile.validate_environment(clean | {"RUSTFLAGS": "-C opt-level=0"}),
        )
        self.assertIn(
            "CARGO_ENCODED_RUSTFLAGS",
            profile.validate_environment(clean | {"CARGO_ENCODED_RUSTFLAGS": ""}),
        )
        self.assertIn(
            "CARGO_PROFILE_TEST_OPT_LEVEL",
            profile.validate_environment(clean | {"CARGO_PROFILE_TEST_OPT_LEVEL": "0"}),
        )
        self.assertIn(
            "CARGO_INCREMENTAL must equal 0", profile.validate_environment({})
        )
        self.assertIn(
            "RUST_TEST_THREADS must equal 1",
            profile.validate_environment(clean | {"RUST_TEST_THREADS": "8"}),
        )
        self.assertIn(
            "RUST_TEST_THREADS must equal 1",
            profile.validate_environment({"CARGO_INCREMENTAL": "0"}),
        )

    def test_cargo_config_ancestor_and_home_states_are_part_of_preflight(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            cargo_home = root / "isolated-cargo-home"
            cargo_home.mkdir()
            for relative in (
                ".cargo/config.toml",
                "code/packages/rust/.cargo/config.toml",
            ):
                target = root / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes((REPO / relative).read_bytes())
            states, errors = profile.capture_config_state(root, cargo_home)
            self.assertEqual(errors, [])
            self.assertTrue(states[".cargo/config.toml"]["present"])
            self.assertTrue(states["code/packages/rust/.cargo/config.toml"]["present"])
            self.assertFalse(states["code/.cargo/config"]["present"])
            self.assertFalse(states["CARGO_HOME"]["config.toml"]["present"])

            (root / "code/.cargo").mkdir(parents=True)
            (root / "code/.cargo/config").write_text(
                "unexpected = true\n", encoding="utf-8"
            )
            _, errors = profile.capture_config_state(root, cargo_home)
            self.assertTrue(
                any(
                    "unexpected Cargo config is present: code/.cargo/config" in item
                    for item in errors
                )
            )

            (cargo_home / "config.toml").write_text(
                "[build]\ntarget = 'bad'\n", encoding="utf-8"
            )
            _, errors = profile.capture_config_state(root, cargo_home)
            self.assertTrue(
                any("CARGO_HOME Cargo config must be absent" in item for item in errors)
            )

    def test_bounded_source_and_api_target_inventories_and_provenance(self) -> None:
        source, source_errors = profile.parse_log_text(
            "2",
            valid_source_log()
            + valid_api_log()
            + valid_ordinary_unicode_log()
            + valid_compatibility_log(),
        )
        self.assertEqual(source_errors, [])
        self.assertEqual(source["observed_source"]["attempts"], 65641)
        self.assertEqual(
            source["api_miter"]["compile_attempts"],
            {"value": 4329, "provenance": "asserted_by_test"},
        )
        self.assertEqual(source["api_miter"]["status"], "passed")
        self.assertEqual(
            source["safex_diagnostic_compatibility"]["tests"],
            [
                {
                    "name": "curated_diagnostics_follow_the_public_safex13_discriminators",
                    "status": "ok",
                }
            ],
        )
        self.assertEqual(
            source["api_miter"]["constructor_id_counts"]["provenance"],
            "asserted_by_test",
        )
        self.assertEqual(
            sum(source["api_miter"]["cost_counts"]["value"].values()), 4329
        )

    def test_program_filter_requires_all_twelve_tests_and_completed_tuple_domain(
        self,
    ) -> None:
        observation, errors = profile.parse_log_text("1", valid_program_log())
        self.assertEqual(errors, [])
        self.assertEqual(len(observation["program_tests"]["tests"]), 12)
        self.assertEqual(observation["checked_program_validation"]["test_count"], 8)
        self.assertEqual(observation["checked_program_validation"]["status"], "passed")
        self.assertEqual(len(observation["observed_vm_summaries"]), 4)

        missing_validator = next(iter(profile.PROGRAM_VALIDATION_TESTS))
        incomplete_log = valid_program_log().replace(
            f"test {missing_validator} ... ok\n", ""
        )
        _, errors = profile.parse_log_text("1", incomplete_log)
        self.assertTrue(any("inventory mismatch" in error for error in errors))

    def test_full_unicode_requires_counts_offsets_and_completion_marker(self) -> None:
        observation, errors = profile.parse_log_text("3", valid_full_unicode_log())
        self.assertEqual(errors, [])
        self.assertEqual(
            observation["observed_unicode"]["utf8_widths"], [128, 1920, 61440, 1048576]
        )
        missing_marker = valid_full_unicode_log().replace(
            "EXHAUSTIVE PASS:", "INCOMPLETE:"
        )
        _, errors = profile.parse_log_text("3", missing_marker)
        self.assertTrue(any("EXHAUSTIVE PASS" in item for item in errors))

    def test_numeric_metric_records_reject_duplicates_unknown_and_missing_fields(
        self,
    ) -> None:
        source_line = next(
            line
            for line in valid_source_log().splitlines()
            if line.startswith("SafeX source domain:")
        )
        source_values, errors = profile.parse_source_summary(source_line)
        self.assertEqual(errors, [])
        self.assertEqual(source_values["attempts"], 65641)
        self.assertEqual(source_values["rejection_unsupported"], 42563)
        malformed_source_lines = (
            source_line.replace("attempts=65641", "attempts=garbage attempts=65641", 1),
            source_line.replace(
                "semantic_comparisons=479256", "semantic_comparisons=bad", 1
            ),
            source_line + " extra=non_numeric",
            source_line + " unexpected=1",
            source_line.replace("accepted=4204", "accepted=4204 accepted=4203", 1),
            source_line.replace(", unique_sources", "  unique_sources", 1),
            source_line + " trailing garbage",
        )
        for line in malformed_source_lines:
            with self.subTest(line=line):
                _, errors = profile.parse_source_summary(line)
                self.assertTrue(errors)

        unicode_line = next(
            line
            for line in valid_full_unicode_log().splitlines()
            if line.startswith("SafeX Unicode scalar qualifier:")
        )
        unicode_values, widths, errors = profile.parse_unicode_summary(unicode_line)
        self.assertEqual(errors, [])
        self.assertEqual(unicode_values["compile_attempts"], 4448257)
        self.assertEqual(widths, [128, 1920, 61440, 1048576])
        malformed_unicode_lines = (
            unicode_line.replace(
                "scalars_visited=1112064",
                "scalars_visited=bad scalars_visited=1112064",
                1,
            ),
            unicode_line + " extra=value",
            unicode_line + " unexpected=1",
            unicode_line.replace("utf8_widths=[", "utf8_widths=[")
            + " utf8_widths=[128, 1920, 61440, 1048576]",
            unicode_line.replace(
                "compile_attempts=4448257", "compile_attempts=04448257", 1
            ),
            unicode_line.replace(
                "scalars_complete=1112064", "scalars_complete=1112064  ", 1
            ),
        )
        for line in malformed_unicode_lines:
            with self.subTest(line=line):
                _, _, errors = profile.parse_unicode_summary(line)
                self.assertTrue(errors)

    def test_bounded_capture_preserves_cargo_and_head_statuses(self) -> None:
        self.assertEqual(profile.MAX_CAPTURE_BYTES, profile.MAX_LOG_BYTES + 1)
        self.assertEqual(
            profile.MAX_CAPTURE_BYTES,
            int(
                subprocess.check_output(
                    [sys.executable, str(PROFILE_PATH), "capture-limit"], text=True
                ).strip()
            ),
        )
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "capture.log"
            command = (
                "set +e; bash -c 'printf 0123456789; exit 7' "
                f'| head -c 6 > {str(output)!r}; statuses=("${{PIPESTATUS[@]}}"); '
                'printf \'%s %s\\n\' "${statuses[0]}" "${statuses[1]}"'
            )
            result = subprocess.run(
                ["bash", "-c", command], check=True, capture_output=True, text=True
            )
            self.assertEqual(result.stdout.strip(), "7 0")
            self.assertEqual(output.read_bytes(), b"012345")
        with mock.patch.object(profile, "MAX_LOG_BYTES", 5):
            _, errors = profile.parse_log_text("1", "x" * 6)
        self.assertTrue(any("log exceeds" in error for error in errors))

    def test_valid_preflight_and_all_three_verified_records_complete(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            env = profile_environment(Path(temporary))
            artifact_dir = write_valid_run(REPO, env)
            recorded, errors = profile.validate_preflight_document(
                artifact_dir / "preflight.json", REPO, env
            )
            self.assertEqual(errors, [])
            self.assertEqual(recorded["profile_id"], profile.PROFILE_ID)
            self.assertEqual(recorded["limits"]["log_bytes"], profile.MAX_LOG_BYTES)
            self.assertEqual(
                recorded["limits"]["capture_bytes"], profile.MAX_LOG_BYTES + 1
            )
            self.assertEqual(recorded["environment"]["cargo_term_color"], "never")
            self.assertEqual(recorded["environment"]["rust_test_threads"], "1")
            with contextlib.redirect_stdout(io.StringIO()):
                result = profile.verify(REPO, env)
            self.assertEqual(result, 0)
            summary = json.loads(
                (artifact_dir / "summary.json").read_text(encoding="utf-8")
            )
            self.assertTrue(summary["complete"])
            self.assertTrue(
                all(
                    command["capture_exit_status"] == 0
                    for command in summary["commands"]
                )
            )

    def test_capture_sentinel_byte_prevents_an_oversized_log_from_completing(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            env = profile_environment(Path(temporary))
            artifact_dir = write_valid_run(REPO, env)
            log_path = artifact_dir / "command-1.log"
            with mock.patch.object(profile, "MAX_LOG_BYTES", 64):
                log_path.write_bytes(b"x" * 65)
                with contextlib.redirect_stderr(io.StringIO()):
                    result = profile.verify(REPO, env)
            self.assertEqual(result, 1)
            summary = json.loads(
                (artifact_dir / "summary.json").read_text(encoding="utf-8")
            )
            self.assertFalse(summary["complete"])
            self.assertEqual(summary["commands"][0]["completion"], "log_limit_exceeded")
            self.assertTrue(
                any(
                    "log exceeded the verifier limit" in error
                    for error in summary["errors"]
                )
            )

    def test_missing_capture_status_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            env = profile_environment(Path(temporary))
            artifact_dir = write_valid_run(REPO, env)
            (artifact_dir / "command-3.capture.exit").unlink()
            with contextlib.redirect_stderr(io.StringIO()):
                result = profile.verify(REPO, env)
            self.assertEqual(result, 1)
            summary = json.loads(
                (artifact_dir / "summary.json").read_text(encoding="utf-8")
            )
            self.assertFalse(summary["complete"])
            self.assertTrue(
                any(
                    "command 3 has no Cargo status, capture status or log" in error
                    for error in summary["errors"]
                )
            )

    def test_malformed_process_status_is_reported_as_profile_failure(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            env = profile_environment(Path(temporary))
            artifact_dir = write_valid_run(REPO, env)
            (artifact_dir / "command-1.capture.exit").write_bytes(b"not-a-status\n")
            with contextlib.redirect_stderr(io.StringIO()):
                result = profile.verify(REPO, env)
            self.assertEqual(result, 1)
            summary = json.loads(
                (artifact_dir / "summary.json").read_text(encoding="utf-8")
            )
            self.assertFalse(summary["complete"])
            self.assertTrue(
                any(
                    "command 1 record is invalid" in error
                    for error in summary["errors"]
                )
            )

    def test_empty_stale_or_modified_preflight_never_completes(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            env = profile_environment(Path(temporary))
            artifact_dir = write_valid_run(REPO, env)
            expected = profile.initial_summary(REPO, env)
            self.assertEqual(expected["errors"], [])
            mutations = [
                {},
                {"errors": []},
                {key: value for key, value in expected.items() if key != "profile_id"},
                {key: value for key, value in expected.items() if key != "source"},
                {
                    key: value
                    for key, value in expected.items()
                    if key != "cargo_config"
                },
                expected | {"profile_id": "wrong-profile"},
                expected | {"source": {**expected["source"], "commit": "0" * 40}},
                expected
                | {
                    "cargo_config": {
                        **expected["cargo_config"],
                        ".cargo/config.toml": {"present": False},
                    }
                },
                expected
                | {
                    "environment": {**expected["environment"], "cargo_incremental": "1"}
                },
                expected | {"selection": {"gate_boolean": 1}},
                expected
                | {
                    "inputs": {
                        **expected["inputs"],
                        "code/specs/fixtures/safex-v0/source_tokens.json": {
                            "git_blob": "0" * 40,
                            "sha256": "0" * 64,
                        },
                    }
                },
                expected | {"tooling": {**expected["tooling"], "cargo": "cargo 0.0"}},
                expected
                | {
                    "commands_registry": {
                        **expected["commands_registry"],
                        "1": ["cargo", "test"],
                    }
                },
                expected | {"unrecognized": True},
            ]
            for mutant in mutations:
                with self.subTest(mutant=mutant):
                    self.assertTrue(profile.record_differences(expected, mutant))
            preflight_path = artifact_dir / "preflight.json"
            for malformed in ({}, {"errors": []}):
                profile.write_json(preflight_path, malformed)
                with contextlib.redirect_stderr(io.StringIO()):
                    result = profile.verify(REPO, env)
                self.assertEqual(result, 1)
                summary = json.loads(
                    (artifact_dir / "summary.json").read_text(encoding="utf-8")
                )
                self.assertFalse(summary["complete"])
                self.assertEqual(summary["schema"], "safex-rust-qualification-v1")
                self.assertEqual(summary["profile_id"], profile.PROFILE_ID)
                self.assertTrue(
                    any("preflight" in error.lower() for error in summary["errors"])
                )
            preflight_path.write_text(
                '{"schema":"wrong","schema":"safex-rust-qualification-v1"}',
                encoding="utf-8",
            )
            with contextlib.redirect_stderr(io.StringIO()):
                result = profile.verify(REPO, env)
            self.assertEqual(result, 1)

    def test_wrong_test_set_count_or_domain_count_is_rejected(self) -> None:
        wrong_inventory = valid_full_unicode_log().replace(
            profile.UNICODE_FULL, "renamed_full_test"
        )
        _, errors = profile.parse_log_text("3", wrong_inventory)
        self.assertTrue(any("inventory mismatch" in item for item in errors))
        wrong_count = valid_source_log().replace("accepted=4204", "accepted=4203")
        _, errors = profile.parse_log_text(
            "2",
            wrong_count
            + valid_api_log()
            + valid_ordinary_unicode_log()
            + valid_compatibility_log(),
        )
        self.assertTrue(
            any("source-language domain summary mismatch" in item for item in errors)
        )
        wrong_compatibility = valid_compatibility_log().replace(
            "curated_diagnostics_follow_the_public_safex13_discriminators",
            "unexpected_compatibility_test",
        )
        _, errors = profile.parse_log_text(
            "2",
            valid_source_log()
            + valid_api_log()
            + valid_ordinary_unicode_log()
            + wrong_compatibility,
        )
        self.assertTrue(
            any(
                "inventory mismatch for safex_diagnostic_compatibility" in item
                for item in errors
            ),
            errors,
        )

    def test_failed_job_status_and_missing_command_are_not_a_profile_pass(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            runner_temp = Path(temporary)
            run_id, attempt = "local", "1"
            artifact_dir = (
                runner_temp / "safex-rust-qualification" / f"{run_id}-{attempt}"
            )
            artifact_dir.mkdir(parents=True)
            (artifact_dir / "preflight.json").write_text(
                json.dumps({"errors": []}), encoding="utf-8"
            )
            (artifact_dir / "command-1.exit").write_text("1\n", encoding="ascii")
            (artifact_dir / "command-1.capture.exit").write_text(
                "0\n", encoding="ascii"
            )
            (artifact_dir / "command-1.log").write_text(
                "failed command\n", encoding="utf-8"
            )
            env = {
                "RUNNER_TEMP": str(runner_temp),
                "GITHUB_RUN_ID": run_id,
                "GITHUB_RUN_ATTEMPT": attempt,
                "SAFEX_ARTIFACT_DIR": str(artifact_dir),
                "CARGO_HOME": str(
                    runner_temp / "safex-cargo-home" / f"{run_id}-{attempt}"
                ),
                "CARGO_TARGET_DIR": str(
                    runner_temp / "safex-rust-target" / f"{run_id}-{attempt}"
                ),
            }
            with contextlib.redirect_stderr(io.StringIO()):
                result = profile.verify(REPO, env)
            self.assertEqual(result, 1)
            summary = json.loads(
                (artifact_dir / "summary.json").read_text(encoding="utf-8")
            )
            self.assertFalse(summary["complete"])
            self.assertTrue(
                any("exited with status 1" in item for item in summary["errors"])
            )
            self.assertTrue(
                any(
                    "command 2 has no Cargo status, capture status or log" in item
                    for item in summary["errors"]
                )
            )

    def test_registered_gate_includes_fixture_and_helper_paths(self) -> None:
        registry = json.loads(
            (REPO / "code/specs/data/ci-gates.json").read_text(encoding="utf-8")
        )
        gate = registry["gates"]["safex-rust-qualification"]
        self.assertEqual(gate["scope"], "job")
        self.assertIn("rust/regex-engine", gate["packages"])
        for path in (
            "code/packages/rust/regex-engine/**",
            "code/packages/rust/Cargo.toml",
            "code/packages/rust/Cargo.lock",
            ".cargo/config",
            ".cargo/config.toml",
            "code/.cargo/config",
            "code/.cargo/config.toml",
            "code/packages/.cargo/config",
            "code/packages/.cargo/config.toml",
            "code/packages/rust/.cargo/config",
            "code/packages/rust/.cargo/config.toml",
            "code/.cargo/.gitkeep",
            "code/packages/.cargo/.gitkeep",
            "mise.toml",
            "code/specs/data/toolchain-pins.json",
            "code/specs/data/ci-gates.json",
            "code/specs/ci-gate-registry.md",
            "code/programs/go/build-tool/**",
            ".github/workflows/ci.yml",
            "code/specs/fixtures/safex-v0/source_tokens.json",
            "code/scripts/safex_rust_qualification.py",
            "code/scripts/tests/test_safex_rust_qualification.py",
            "code/scripts/toolchain_pins.py",
            "code/scripts/tests/test_toolchain_pins.py",
            "code/specs/SAFEX00-checked-pattern-language.md",
            "code/specs/SAFEX03-rust-checked-compilation.md",
            "code/specs/SAFEX04-rust-boolean-execution.md",
            "code/specs/SAFEX05-rust-language-evidence.md",
            "code/specs/SAFEX10-independent-source-language-oracle.md",
            "code/specs/SAFEX12-bounded-conformance-run-receipts.md",
            "code/specs/SAFEX13-rust-compile-diagnostics.md",
            "code/specs/SAFEX14-rust-unicode-scalar-qualification.md",
            "code/specs/SAFEX15-rust-bounded-vm-model-checks.md",
            "code/specs/SAFEX18-rust-emitted-program-validation.md",
            "code/specs/SAFEX16-rust-qualification-ci-profiles.md",
            "code/packages/rust/regex-engine/tests/support/safex_source.rs",
            "code/packages/rust/regex-engine/tests/support/safex_model.rs",
            "code/packages/rust/regex-engine/tests/support/safex_receipt.rs",
            "code/packages/rust/regex-engine/tests/safex_source_language.rs",
            "code/packages/rust/regex-engine/tests/safex_language_conformance.rs",
            "code/packages/rust/regex-engine/tests/safex_unicode_qualification.rs",
        ):
            self.assertIn(path, gate["paths"])

        workflow = (REPO / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        self.assertIn("run_safex_rust_qualification:", workflow)
        self.assertIn(
            "if: needs.detect.outputs.run_safex_rust_qualification == 'true'", workflow
        )
        gate_job = workflow.split("  ci-gate:\n", 1)[1]
        self.assertIn("safex-rust-qualification", gate_job)
        self.assertIn("SAFEX_PROFILE_REQUIRED:", gate_job)
        self.assertIn("true:success|false:success|false:skipped", gate_job)
        self.assertIn("timeout-minutes: 30", workflow)
        self.assertIn('RUST_TEST_THREADS: "1"', workflow)
        self.assertIn('argv "$command_id"', workflow)
        self.assertIn('"${cargo_argv[@]}"', workflow)
        self.assertIn('"${cargo_argv[@]}" 2>&1 | head -c "$capture_limit"', workflow)
        self.assertIn('pipeline_status=("${PIPESTATUS[@]}")', workflow)
        self.assertIn("command-${command_id}.capture.exit", workflow)
        self.assertIn("capture-limit", workflow)
        self.assertIn("if: always()", gate_job)


if __name__ == "__main__":
    unittest.main()
