#!/usr/bin/env python3
"""Run the fixed SafeX Rust profile argv and verify its bounded CI evidence.

Cargo execution stays in the Actions shell so the job timeout owns it. This
script supplies immutable argv, performs a preflight, then checks bounded logs
and writes a small unsigned run summary. It does not create receipt entries.

Input identity (SAFEX16, "Input identity")
------------------------------------------
This file lists *which* files the profile depends on (``PROFILE_INPUTS``), not
what their bytes should hash to. Think of a lab notebook: we do not decide in
advance what the sample weighs, we weigh it, write the number down, and check
at the end that it is still the same sample.

    preflight   hash each listed file   -> must equal the source commit's blob
    cargo test  run with --locked       -> Cargo rejects a stale Cargo.lock
    verify      hash each file again    -> must equal what preflight wrote

A hand-written hash here would have to change whenever a shared file such as
``Cargo.lock`` changed, and two pull requests doing that always conflict. The
exception is the pair of Cargo config files below: they can change which
programs Cargo runs, so their exact reviewed digests stay.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
from pathlib import Path
from typing import Any

PROFILE_ID = "safex-rust-full-v1"
EXPECTED_RUST_TEST_THREADS = "1"
MAX_LOG_BYTES = 16 * 1024 * 1024
MAX_CAPTURE_BYTES = MAX_LOG_BYTES + 1  # one byte detects truncation
MAX_PREFLIGHT_BYTES = 256 * 1024
MAX_VERSION_OUTPUT = 64 * 1024

CARGO_PREFIX = ["cargo", "test", "--locked", "-p", "regex-engine"]
PROFILE_ARGS = [
    "--config",
    "profile.test.package.regex-engine.opt-level=2",
    "--config",
    "profile.test.package.regex-engine.debug-assertions=true",
    "--config",
    "profile.test.package.regex-engine.overflow-checks=true",
    "--config",
    "profile.test.package.regex.opt-level=2",
    "--config",
    "profile.test.package.regex.debug-assertions=true",
    "--config",
    "profile.test.package.regex.overflow-checks=true",
    "--config",
    "profile.test.package.regex-automata.opt-level=2",
    "--config",
    "profile.test.package.regex-automata.debug-assertions=true",
    "--config",
    "profile.test.package.regex-automata.overflow-checks=true",
    "--config",
    "profile.test.package.regex-syntax.opt-level=2",
    "--config",
    "profile.test.package.regex-syntax.debug-assertions=true",
    "--config",
    "profile.test.package.regex-syntax.overflow-checks=true",
    "--config",
    "profile.test.package.aho-corasick.opt-level=2",
    "--config",
    "profile.test.package.aho-corasick.debug-assertions=true",
    "--config",
    "profile.test.package.aho-corasick.overflow-checks=true",
    "--config",
    "profile.test.package.memchr.opt-level=2",
    "--config",
    "profile.test.package.memchr.debug-assertions=true",
    "--config",
    "profile.test.package.memchr.overflow-checks=true",
]
TARGET_ARGS = {
    "1": ["--lib", "program::", "--", "--show-output"],
    "2": [
        "--test",
        "safex_source_language",
        "--test",
        "safex_language_conformance",
        "--test",
        "safex_unicode_qualification",
        "--test",
        "safex_diagnostic_compatibility",
        "--",
        "--show-output",
    ],
    "3": [
        "--test",
        "safex_unicode_qualification",
        "--",
        "--ignored",
        "--exact",
        "full_unicode_scalar_primitive_and_utf8_offset_qualification",
        "--show-output",
    ],
}

COMMANDS = {
    key: CARGO_PREFIX + PROFILE_ARGS + args for key, args in TARGET_ARGS.items()
}

MICRO_TESTS = {
    "program::micro_nfa_model_tests::finite_checked_graphs_agree_with_product_state_fixed_point_oracle",
    "program::micro_nfa_model_tests::epsilon_cycle_work_budget_has_exact_and_one_under_boundaries",
    "program::micro_nfa_model_tests::converged_split_states_have_exact_and_one_under_live_state_limits",
    "program::micro_nfa_model_tests::workspace_bound_has_exact_and_one_under_boundaries",
}
PROGRAM_VALIDATION_TESTS = {
    "program::checked_program_validation_tests::validates_minimal_program_and_epsilon_cycles",
    "program::checked_program_validation_tests::rejects_program_framing_and_each_control_edge_kind",
    "program::checked_program_validation_tests::rejects_slot_and_class_payload_invariants",
    "program::checked_program_validation_tests::checks_unreachable_instructions_assertions_and_closed_flags",
    "program::checked_program_validation_tests::checks_group_slot_count_and_allows_valid_group_saves",
    "program::checked_program_validation_tests::count_guards_stop_before_scanning_unprecharged_output",
    "program::checked_program_validation_tests::checked_emitter_failure_maps_without_a_legacy_string",
    "program::checked_program_validation_tests::public_group_limit_short_circuits_anchor_derivation",
}
PROGRAM_TESTS = MICRO_TESTS | PROGRAM_VALIDATION_TESTS
MODEL_TESTS = {
    "safex_model::tests::denotation_covers_sequence_alternation_classes_anchors_and_dot",
    "safex_model::tests::nullable_star_reaches_a_finite_fixed_point",
    "safex_model::tests::reference_work_counter_rejects_overflow",
    "safex_model::tests::source_rendering_escapes_the_finite_subset_without_losing_literals",
    "safex_model::tests::finite_domain_is_pinned_and_includes_all_cost_three_ast_shapes",
    "safex_model::tests::negative_controls_are_killed_by_required_model_cases",
}
SOURCE_TESTS = MODEL_TESTS | {
    "independent_grammar_agrees_on_every_token_sequence",
    "escaped_literals_remain_atoms_before_every_greedy_quantifier",
    "class_escapes_are_single_items_and_raw_bracket_carets_follow_grammar",
    "directed_source_mutations_keep_independent_error_precedence",
    "recognizer_resource_limits_are_independent_and_preallocation_bounded",
    "safex_receipt::tests::bounded_json_rejects_duplicate_keys_and_limits",
    "safex_receipt::tests::row_identity_and_outcome_digests_are_separate_domains",
}
API_TESTS = MODEL_TESTS | {
    "checked_api_matches_the_pinned_bounded_domain",
    "checked_parser_corpus_pins_supported_and_rejected_constructs",
    "comparison_control_rejects_a_mutated_candidate_and_lf_is_raw_source",
    "checked_compile_limits_remain_typed_rejections",
    "fixed_semantic_mutants_have_public_api_discriminators",
    "safex_receipt::tests::bounded_json_rejects_duplicate_keys_and_limits",
    "safex_receipt::tests::row_identity_and_outcome_digests_are_separate_domains",
}
COMPATIBILITY_TESTS = {
    "curated_diagnostics_follow_the_public_safex13_discriminators",
}
API_COST_COUNTS = {"1": 13, "2": 221, "3": 4095}
API_CONSTRUCTOR_COUNTS = {
    "SFX-ALT-001": 169,
    "SFX-ANC-001": 710,
    "SFX-CLS-001": 710,
    "SFX-DOT-001": 357,
    "SFX-GRP-001": 442,
    "SFX-GRP-002": 442,
    "SFX-LIT-001": 2415,
    "SFX-REP-001": 1248,
    "SFX-REP-002": 3588,
    "SFX-STR-001": 169,
}
UNICODE_CONTROL = "unicode_scalar_negative_controls_and_boundary_witnesses"
UNICODE_FULL = "full_unicode_scalar_primitive_and_utf8_offset_qualification"

# Exact reviewed digests, deliberately: Cargo config can name a compiler wrapper,
# linker, runner or extra flags, none of which ``--locked`` constrains.
EXPECTED_CONFIG_SHA256 = {
    ".cargo/config.toml": "81dad96badab5e1bfa86cf4961fd8236f03c5d0659621e6d3d4d7a0b62743e5a",
    "code/packages/rust/.cargo/config.toml": "335950d0f4365ccbedb8ed0b6ebd9f6166f127bf5bec2bf09196d163deba4684",
}
CONFIG_RELATIVE_PATHS = [
    f"{prefix}.cargo/{name}"
    for prefix in ("", "code/", "code/packages/", "code/packages/rust/")
    for name in ("config", "config.toml")
]
FORBIDDEN_ENV_NAMES = {
    "RUSTFLAGS",
    "CARGO_ENCODED_RUSTFLAGS",
    "RUSTDOCFLAGS",
    "CARGO_BUILD_TARGET",
    "RUSTC",
    "RUSTC_WRAPPER",
    "RUSTC_WORKSPACE_WRAPPER",
}

PROFILE_INPUTS = [
    ".github/workflows/ci.yml",
    "mise.toml",
    ".cargo/config.toml",
    "code/packages/rust/.cargo/config.toml",
    "code/.cargo/.gitkeep",
    "code/packages/.cargo/.gitkeep",
    "code/packages/rust/Cargo.toml",
    "code/packages/rust/Cargo.lock",
    "code/packages/rust/regex-engine/Cargo.toml",
    "code/packages/rust/regex-engine/BUILD",
    "code/packages/rust/regex-engine/src/lib.rs",
    "code/packages/rust/regex-engine/src/ast.rs",
    "code/packages/rust/regex-engine/src/casefold.rs",
    "code/packages/rust/regex-engine/src/checked.rs",
    "code/packages/rust/regex-engine/src/checked/runtime.rs",
    "code/packages/rust/regex-engine/src/program.rs",
    "code/packages/rust/regex-engine/src/scalar.rs",
    "code/packages/rust/regex-engine/src/unicode_tables.rs",
    "code/packages/rust/regex-engine/tests/support/safex_model.rs",
    "code/packages/rust/regex-engine/tests/support/safex_receipt.rs",
    "code/packages/rust/regex-engine/tests/support/safex_source.rs",
    "code/packages/rust/regex-engine/tests/safex_source_language.rs",
    "code/packages/rust/regex-engine/tests/safex_language_conformance.rs",
    "code/packages/rust/regex-engine/tests/safex_unicode_qualification.rs",
    "code/packages/rust/regex-engine/tests/safex_diagnostic_compatibility.rs",
    "code/packages/rust/regex-engine/tests/safex_scalar_receipt.rs",
    "code/specs/SAFEX00-checked-pattern-language.md",
    "code/specs/SAFEX03-rust-checked-compilation.md",
    "code/specs/SAFEX04-rust-boolean-execution.md",
    "code/specs/SAFEX05-rust-language-evidence.md",
    "code/specs/SAFEX09-source-bound-helper-receipts.md",
    "code/specs/SAFEX10-independent-source-language-oracle.md",
    "code/specs/SAFEX12-bounded-conformance-run-receipts.md",
    "code/specs/SAFEX13-rust-compile-diagnostics.md",
    "code/specs/SAFEX14-rust-unicode-scalar-qualification.md",
    "code/specs/SAFEX15-rust-bounded-vm-model-checks.md",
    "code/specs/SAFEX18-rust-emitted-program-validation.md",
    "code/specs/SAFEX16-rust-qualification-ci-profiles.md",
    "code/specs/data/ci-gates.json",
    "code/specs/data/toolchain-pins.json",
    "code/specs/ci-gate-registry.md",
    "code/specs/fixtures/safex-v0/source_tokens.json",
    "code/programs/go/build-tool/internal/cigates/cigates.go",
    "code/programs/go/build-tool/internal/cigates/cigates_test.go",
    "code/scripts/toolchain_pins.py",
    "code/scripts/tests/test_toolchain_pins.py",
    "code/scripts/safex_rust_qualification.py",
    "code/scripts/tests/test_safex_rust_qualification.py",
]
REGEX_ENGINE_SOURCE_PREFIX = "code/packages/rust/regex-engine/src/"
MAX_TRACKED_SOURCE_LIST_BYTES = 64 * 1024

TARGETS_BY_COMMAND = {
    "1": {"program_tests": PROGRAM_TESTS},
    "2": {
        "safex_source_language": SOURCE_TESTS,
        "safex_language_conformance": API_TESTS,
        "safex_unicode_qualification": {UNICODE_CONTROL, UNICODE_FULL},
        "safex_diagnostic_compatibility": COMPATIBILITY_TESTS,
    },
    "3": {"safex_unicode_qualification": {UNICODE_FULL}},
}

RUNNING_TARGETS = {
    "Running unittests src/lib.rs": "program_tests",
    "Running tests/safex_source_language.rs": "safex_source_language",
    "Running tests/safex_language_conformance.rs": "safex_language_conformance",
    "Running tests/safex_unicode_qualification.rs": "safex_unicode_qualification",
    "Running tests/safex_diagnostic_compatibility.rs": "safex_diagnostic_compatibility",
}
TEST_LINE = re.compile(
    r"(?:^|[\s\[(])test ([^\s]+)(?: - should panic)? \.\.\. (ok|ignored|FAILED)(?:,.*)?$"
)
RESULT_LINE = re.compile(
    r"(?:^|[\s\[(])test result: (ok|FAILED)\. (?:(\d+) passed; )?(?:(\d+) failed; )?"
    r"(?:(\d+) ignored; )?(?:(\d+) measured; )?(\d+) filtered out;"
)
DECIMAL = r"(?:0|[1-9][0-9]*)"
SOURCE_SUMMARY_RE = re.compile(
    rf"SafeX source domain: attempts=(?P<attempts>{DECIMAL}), "
    rf"unique_sources=(?P<unique_sources>{DECIMAL}), "
    rf"accepted=(?P<accepted>{DECIMAL}), unsupported=(?P<unsupported>{DECIMAL}), "
    rf"invalid=(?P<invalid>{DECIMAL}), "
    rf"valid_but_resource_limited=(?P<valid_but_resource_limited>{DECIMAL}), "
    rf"recognizer_limits=(?P<recognizer_limits>{DECIMAL}), "
    rf"compiler_comparisons=(?P<compiler_comparisons>{DECIMAL}), "
    rf"semantic_comparisons=(?P<semantic_comparisons>{DECIMAL}), "
    rf"rejection_counts=\{{UnsupportedConstruct: (?P<rejection_unsupported>{DECIMAL}), "
    rf"InvalidSyntax: (?P<rejection_invalid>{DECIMAL})\}}"
)
UNICODE_SUMMARY_RE = re.compile(
    rf"SafeX Unicode scalar qualifier: scalars_visited=(?P<scalars_visited>{DECIMAL}) "
    rf"scalars_complete=(?P<scalars_complete>{DECIMAL}) "
    rf"utf8_widths=\[(?P<width_1>{DECIMAL}), (?P<width_2>{DECIMAL}), "
    rf"(?P<width_3>{DECIMAL}), (?P<width_4>{DECIMAL})\] "
    rf"compile_attempts=(?P<compile_attempts>{DECIMAL}) "
    rf"compile_successes=(?P<compile_successes>{DECIMAL}) "
    rf"diagnostic_errors=(?P<diagnostic_errors>{DECIMAL}) "
    rf"resource_errors=(?P<resource_errors>{DECIMAL}) "
    rf"unexpected_compile_errors=(?P<unexpected_compile_errors>{DECIMAL}) "
    rf"boolean_calls=(?P<boolean_calls>{DECIMAL}) "
    rf"boolean_completed=(?P<boolean_completed>{DECIMAL}) "
    rf"offset_cases=(?P<offset_cases>{DECIMAL}) "
    rf"offset_passes=(?P<offset_passes>{DECIMAL}) "
    rf"mismatches=(?P<mismatches>{DECIMAL}) "
    rf"elapsed_ms=(?P<elapsed_ms>{DECIMAL})"
)


class ProfileError(Exception):
    """A profile input, invocation or completion invariant was violated."""


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def git_blob_id(data: bytes) -> str:
    header = f"blob {len(data)}\0".encode("ascii")
    return hashlib.sha1(header + data).hexdigest()


def profile_argv(command_id: str) -> list[str]:
    try:
        return list(COMMANDS[command_id])
    except KeyError as exc:
        raise ProfileError(f"unknown fixed command ID {command_id!r}") from exc


def validate_environment(env: dict[str, str]) -> list[str]:
    errors = sorted(name for name in FORBIDDEN_ENV_NAMES if name in env)
    errors.extend(sorted(name for name in env if name.startswith("CARGO_PROFILE_")))
    if env.get("CARGO_INCREMENTAL") != "0":
        errors.append("CARGO_INCREMENTAL must equal 0")
    if env.get("CARGO_TERM_COLOR") != "never":
        errors.append("CARGO_TERM_COLOR must equal never")
    if env.get("RUST_TEST_THREADS") != EXPECTED_RUST_TEST_THREADS:
        errors.append(f"RUST_TEST_THREADS must equal {EXPECTED_RUST_TEST_THREADS}")
    return errors


def capture_config_state(
    root: Path, cargo_home: Path
) -> tuple[dict[str, Any], list[str]]:
    states: dict[str, Any] = {}
    errors: list[str] = []
    for relative in CONFIG_RELATIVE_PATHS:
        path = root / relative
        expected = EXPECTED_CONFIG_SHA256.get(relative)
        if not path.is_file():
            states[relative] = {"present": False}
            if expected is not None:
                errors.append(f"required Cargo config is absent: {relative}")
            continue
        data = path.read_bytes()
        digest = sha256(data)
        states[relative] = {
            "present": True,
            "git_blob": git_blob_id(data),
            "sha256": digest,
        }
        if expected is None:
            errors.append(f"unexpected Cargo config is present: {relative}")
        elif digest != expected:
            errors.append(f"Cargo config digest mismatch: {relative}")

    cargo_home_states: dict[str, Any] = {}
    for name in ("config", "config.toml"):
        path = cargo_home / name
        cargo_home_states[name] = {"present": path.is_file()}
        if path.exists():
            if path.is_file():
                data = path.read_bytes()
                cargo_home_states[name].update(
                    git_blob=git_blob_id(data), sha256=sha256(data)
                )
            errors.append(f"CARGO_HOME Cargo config must be absent: {path}")
    states["CARGO_HOME"] = cargo_home_states
    return states, errors


def reached_through_symlink(root: Path, relative: str) -> bool:
    """Say whether ``relative`` is anything but its own path under ``root``.

    ``is_file`` and ``read_bytes`` follow links, so a link to an identical copy
    elsewhere would hash correctly while Cargo read a file the commit never
    named (and which can change at any moment). Every component is checked,
    because linking a parent directory has the same effect as linking the file:

        root/code/packages/rust/regex-engine/src -> /elsewhere/src

    ``root`` itself is resolved first; where the checkout lives is not at issue.
    """
    base = root.resolve()
    current = base
    for part in Path(relative).parts:
        current = current / part
        if current.is_symlink():
            return True
    return current.resolve() != current


def file_identity(root: Path, relative: str) -> dict[str, str]:
    path = root / relative
    if reached_through_symlink(root, relative):
        raise ProfileError(f"profile input is reached through a symlink: {relative}")
    if not path.is_file():
        raise ProfileError(f"required profile input is missing: {relative}")
    data = path.read_bytes()
    return {"git_blob": git_blob_id(data), "sha256": sha256(data)}


def committed_input_errors(
    root: Path, commit: str, inputs: dict[str, dict[str, str]]
) -> list[str]:
    """Require every observed input to be the file ``commit`` actually holds.

    The run record claims "these results belong to commit C". That is only true
    if the bytes we hashed are the bytes in C. Git's tree for C already knows the
    blob ID of every path, so it is the expected value and nobody has to copy it
    into this file by hand:

    ====================  ===========================
    checkout state        outcome
    ====================  ===========================
    same bytes as C       accepted
    edited, not in C      differs from the commit
    untracked             not a file in the commit
    symlink in C          not a file in the commit
    ====================  ===========================

    ``--no-replace-objects`` stops a local ``refs/replace`` entry from
    substituting another tree for the recorded commit.
    """
    completed = subprocess.run(
        ["git", "--no-replace-objects", "ls-tree", "-z", commit, "--", *inputs],
        cwd=root,
        check=True,
        capture_output=True,
        timeout=15,
    )
    # Each NUL-terminated entry is "<mode> <type> <object-id>\t<path>".
    committed: dict[str, str] = {}
    for entry in completed.stdout.split(b"\0"):
        metadata, separator, path = entry.partition(b"\t")
        if not separator:
            continue
        mode, kind, blob = metadata.split()
        if kind == b"blob" and mode in (b"100644", b"100755"):
            committed[path.decode("utf-8")] = blob.decode("ascii")

    errors: list[str] = []
    for relative, observed in inputs.items():
        if relative not in committed:
            errors.append(
                f"profile input is not a file in the source commit: {relative}"
            )
        elif observed["git_blob"] != committed[relative]:
            errors.append(f"profile input differs from the source commit: {relative}")
    return errors


def tracked_regex_engine_sources(root: Path) -> tuple[list[str], list[str]]:
    """List tracked Rust sources under the one profiled engine prefix."""
    try:
        completed = subprocess.run(
            ["git", "ls-files", "-z", "--", REGEX_ENGINE_SOURCE_PREFIX.rstrip("/")],
            cwd=root,
            check=True,
            capture_output=True,
            timeout=15,
        )
    except (OSError, subprocess.SubprocessError) as exc:
        return [], [f"could not list tracked regex-engine Rust sources: {exc}"]
    if len(completed.stdout) > MAX_TRACKED_SOURCE_LIST_BYTES:
        return [], [
            f"tracked regex-engine source path list exceeds {MAX_TRACKED_SOURCE_LIST_BYTES} bytes"
        ]
    if completed.stdout and not completed.stdout.endswith(b"\0"):
        return [], ["tracked regex-engine source path list is not NUL-terminated"]
    try:
        paths = (
            completed.stdout[:-1].decode("utf-8").split("\0")
            if completed.stdout
            else []
        )
    except UnicodeDecodeError:
        return [], ["tracked regex-engine source path list is not UTF-8"]
    if any(not path.startswith(REGEX_ENGINE_SOURCE_PREFIX) for path in paths):
        return [], ["tracked regex-engine source path list escaped its fixed prefix"]
    return sorted(path for path in paths if path.endswith(".rs")), []


def regex_engine_source_inventory_errors(
    tracked_sources: list[str], profile_inputs: list[str] = PROFILE_INPUTS
) -> list[str]:
    tracked = set(tracked_sources)
    listed = {
        path
        for path in profile_inputs
        if path.startswith(REGEX_ENGINE_SOURCE_PREFIX) and path.endswith(".rs")
    }
    missing = sorted(tracked - listed)
    extra = sorted(listed - tracked)
    errors = [
        f"tracked regex-engine Rust source is missing from PROFILE_INPUTS: {path}"
        for path in missing
    ]
    errors.extend(
        f"PROFILE_INPUTS names a nontracked regex-engine Rust source: {path}"
        for path in extra
    )
    return errors


def profile_source_inventory_errors(root: Path) -> list[str]:
    tracked, errors = tracked_regex_engine_sources(root)
    if errors:
        return errors
    return regex_engine_source_inventory_errors(tracked)


def record_differences(
    expected: Any, actual: Any, path: str = "preflight"
) -> list[str]:
    """Compare JSON-shaped records with exact types, keys, and values."""
    if type(actual) is not type(expected):
        return [f"{path} has wrong type: expected {type(expected).__name__}"]
    if isinstance(expected, dict):
        missing = sorted(expected.keys() - actual.keys())
        extra = sorted(actual.keys() - expected.keys())
        differences = [f"{path} is missing fields: {missing}"] if missing else []
        if extra:
            differences.append(f"{path} has unknown fields: {extra}")
        for key in sorted(expected.keys() & actual.keys()):
            differences.extend(
                record_differences(expected[key], actual[key], f"{path}.{key}")
            )
        return differences
    if isinstance(expected, list):
        if len(expected) != len(actual):
            return [f"{path} has wrong list length"]
        differences: list[str] = []
        for index, (wanted, observed) in enumerate(zip(expected, actual)):
            differences.extend(record_differences(wanted, observed, f"{path}[{index}]"))
        return differences
    return (
        [] if actual == expected else [f"{path} does not match current expected value"]
    )


def reject_duplicate_json_fields(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    record: dict[str, Any] = {}
    for key, value in pairs:
        if key in record:
            raise ProfileError(f"duplicate JSON field: {key}")
        record[key] = value
    return record


def load_strict_json(path: Path, max_bytes: int) -> dict[str, Any]:
    with path.open("rb") as source:
        data = source.read(max_bytes + 1)
    if len(data) > max_bytes:
        raise ProfileError(f"JSON record exceeds its {max_bytes}-byte limit")
    value = json.loads(
        data.decode("utf-8"), object_pairs_hook=reject_duplicate_json_fields
    )
    if type(value) is not dict:
        raise ProfileError("JSON record root must be an object")
    return value


def parse_source_summary(line: str) -> tuple[dict[str, int], list[str]]:
    match = SOURCE_SUMMARY_RE.fullmatch(line)
    if match is None:
        return {}, ["source-language domain summary does not match its exact grammar"]
    return {key: int(value) for key, value in match.groupdict().items()}, []


def parse_unicode_summary(
    line: str,
) -> tuple[dict[str, int], list[int] | None, list[str]]:
    match = UNICODE_SUMMARY_RE.fullmatch(line)
    if match is None:
        return (
            {},
            None,
            ["full Unicode domain summary does not match its exact grammar"],
        )
    groups = match.groupdict()
    widths = [int(groups.pop(f"width_{index}")) for index in range(1, 5)]
    return {key: int(value) for key, value in groups.items()}, widths, []


def bounded_command(argv: list[str], cwd: Path, env: dict[str, str]) -> str:
    completed = subprocess.run(
        argv,
        cwd=cwd,
        env=env,
        check=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        timeout=15,
    )
    if len(completed.stdout) > MAX_VERSION_OUTPUT:
        raise ProfileError(
            f"version command output exceeded {MAX_VERSION_OUTPUT} bytes"
        )
    return completed.stdout.decode("utf-8", errors="replace").strip()


def exact_job_paths(env: dict[str, str]) -> tuple[Path, Path, Path]:
    runner_temp = Path(env["RUNNER_TEMP"]).resolve()
    run_id = env.get("GITHUB_RUN_ID", "local")
    attempt = env.get("GITHUB_RUN_ATTEMPT", "1")
    expected_home = runner_temp / "safex-cargo-home" / f"{run_id}-{attempt}"
    expected_target = runner_temp / "safex-rust-target" / f"{run_id}-{attempt}"
    cargo_home = Path(env.get("CARGO_HOME", "")).resolve()
    target_dir = Path(env.get("CARGO_TARGET_DIR", "")).resolve()
    artifact_dir = Path(env.get("SAFEX_ARTIFACT_DIR", "")).resolve()
    if cargo_home != expected_home:
        raise ProfileError("CARGO_HOME is not the unique RUNNER_TEMP profile path")
    if target_dir != expected_target:
        raise ProfileError(
            "CARGO_TARGET_DIR is not the unique RUNNER_TEMP profile path"
        )
    if artifact_dir != runner_temp / "safex-rust-qualification" / f"{run_id}-{attempt}":
        raise ProfileError(
            "SAFEX_ARTIFACT_DIR is not the unique RUNNER_TEMP profile path"
        )
    return cargo_home, target_dir, artifact_dir


def initial_summary(root: Path, env: dict[str, str]) -> dict[str, Any]:
    summary: dict[str, Any] = {
        "schema": "safex-rust-qualification-v1",
        "profile_id": PROFILE_ID,
        "complete": False,
        "errors": [],
        "commands": [],
        "expected": {
            "program_tests": {
                "passed_names": len(PROGRAM_TESTS),
                "micro_vm_assertion_tests": len(MICRO_TESTS),
                "checked_program_validation_tests": {
                    "count": len(PROGRAM_VALIDATION_TESTS),
                    "provenance": "asserted_by_test_status",
                },
                "microvm_tuples": 90,
            },
            "source": {
                "attempts": 65641,
                "unique_sources": 65641,
                "accepted": 4204,
                "unsupported": 42563,
                "invalid": 18874,
                "compiler_comparisons": 65641,
                "semantic_comparisons": 479256,
                "rejection_unsupported": 42563,
                "rejection_invalid": 18874,
                "resource_outcomes": 0,
                "mismatches": 0,
            },
            "api_miter": {
                "compile_attempts": 4329,
                "model_evaluations": 493506,
                "comparisons": 493506,
                "cost_counts": API_COST_COUNTS,
                "constructor_id_counts": API_CONSTRUCTOR_COUNTS,
                "provenance": "asserted_by_test",
                "test": "checked_api_matches_the_pinned_bounded_domain",
            },
            "unicode": {
                "scalars": 1112064,
                "scalars_complete": 1112064,
                "utf8_widths": [128, 1920, 61440, 1048576],
                "compile_attempts": 4448257,
                "compile_successes": 3336193,
                "diagnostic_errors": 1112064,
                "resource_errors": 0,
                "unexpected_compile_errors": 0,
                "boolean_calls": 14456832,
                "boolean_completed": 14456832,
                "offset_checks": 1112064,
                "offset_passes": 1112064,
                "mismatches": 0,
                "completion_marker": "EXHAUSTIVE PASS",
            },
        },
    }
    selected = env.get("SAFEX_PROFILE_SELECTED", "")
    summary["selection"] = {"gate_boolean": selected}
    summary["limits"] = {
        "preflight_bytes": MAX_PREFLIGHT_BYTES,
        "tracked_source_list_bytes": MAX_TRACKED_SOURCE_LIST_BYTES,
        "log_bytes": MAX_LOG_BYTES,
        "capture_bytes": MAX_CAPTURE_BYTES,
    }
    if selected != "true":
        summary["errors"].append("profile job ran without a true validated selector")

    summary["run"] = {
        key: env.get(key, "")
        for key in (
            "GITHUB_REPOSITORY",
            "GITHUB_WORKFLOW",
            "GITHUB_JOB",
            "GITHUB_EVENT_NAME",
            "GITHUB_RUN_ID",
            "GITHUB_RUN_ATTEMPT",
            "GITHUB_SHA",
            "GITHUB_REF",
            "RUNNER_OS",
            "RUNNER_ARCH",
            "ImageOS",
            "ImageVersion",
        )
    }
    summary["tooling"] = {
        "python_executable": sys.executable,
        "python_version": sys.version,
        "platform": platform.platform(),
    }
    env_errors = validate_environment(env)
    if env_errors:
        summary["errors"].extend(env_errors)

    try:
        cargo_home, target_dir, artifact_dir = exact_job_paths(env)
        artifact_dir.mkdir(parents=True, exist_ok=True)
        config_state, config_errors = capture_config_state(root, cargo_home)
        summary["cargo_config"] = config_state
        summary["errors"].extend(config_errors)
        summary["environment"] = {
            "cargo_incremental": env.get("CARGO_INCREMENTAL"),
            "cargo_term_color": env.get("CARGO_TERM_COLOR"),
            "rust_test_threads": env.get("RUST_TEST_THREADS"),
            "cargo_home": str(cargo_home),
            "cargo_target_dir": str(target_dir),
            "cargo_home_config_absence": config_state["CARGO_HOME"],
            "rust_override_absence": {
                name: name not in env for name in sorted(FORBIDDEN_ENV_NAMES)
            },
            "cargo_profile_namespace_empty": not any(
                name.startswith("CARGO_PROFILE_") for name in env
            ),
        }
        summary["commands_registry"] = {
            key: profile_argv(key) for key in sorted(COMMANDS)
        }
        summary["working_directory"] = "code/packages/rust"
        summary["inputs"] = {
            relative: file_identity(root, relative) for relative in PROFILE_INPUTS
        }
        summary["errors"].extend(profile_source_inventory_errors(root))
        head = (
            subprocess.run(
                ["git", "--no-replace-objects", "rev-parse", "HEAD"],
                cwd=root,
                check=True,
                capture_output=True,
                timeout=15,
            )
            .stdout.decode("ascii")
            .strip()
        )
        tree = (
            subprocess.run(
                ["git", "--no-replace-objects", "rev-parse", "HEAD^{tree}"],
                cwd=root,
                check=True,
                capture_output=True,
                timeout=15,
            )
            .stdout.decode("ascii")
            .strip()
        )
        summary["source"] = {"commit": head, "tree": tree}
        summary["errors"].extend(committed_input_errors(root, head, summary["inputs"]))
        workflow_sha = summary["run"]["GITHUB_SHA"]
        if workflow_sha and workflow_sha != head:
            summary["errors"].append(
                "checked-out source commit differs from GITHUB_SHA"
            )
        for version_argv, key in (
            (["rustc", "--version", "--verbose"], "rustc"),
            (["cargo", "--version"], "cargo"),
        ):
            summary.setdefault("tooling", {})[key] = bounded_command(
                version_argv, root / "code/packages/rust", env
            )
        rustc_text = summary["tooling"]["rustc"]
        cargo_text = summary["tooling"]["cargo"]
        if not rustc_text.startswith("rustc 1.100.0 "):
            summary["errors"].append("rustc is not the pinned 1.100.0 toolchain")
        if not cargo_text.startswith("cargo 1.100.0 "):
            summary["errors"].append("cargo is not the pinned 1.100.0 toolchain")
        host = re.search(r"^host: (\S+)$", rustc_text, re.MULTILINE)
        if not host:
            summary["errors"].append("rustc version output has no host target triple")
        else:
            summary["tooling"]["target_triple"] = host.group(1)
    except (OSError, KeyError, ProfileError, subprocess.SubprocessError) as exc:
        summary["errors"].append(f"preflight: {exc}")
    return summary


def write_json(path: Path, value: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(
        json.dumps(value, sort_keys=True, indent=2) + "\n", encoding="utf-8"
    )
    temporary.replace(path)


def read_exit_status(path: Path) -> int:
    with path.open("rb") as source:
        data = source.read(65)
    if len(data) > 64:
        raise ProfileError("command status record exceeds 64 bytes")
    try:
        text = data.decode("ascii").strip()
    except UnicodeDecodeError as exc:
        raise ProfileError("command status record is not ASCII") from exc
    if not text.isdecimal():
        raise ProfileError("command status record must be a nonnegative integer")
    value = int(text)
    if value > 255:
        raise ProfileError("command status record exceeds the process status range")
    return value


def preflight(root: Path, env: dict[str, str]) -> int:
    try:
        _, _, artifact_dir = exact_job_paths(env)
    except (OSError, KeyError, ProfileError) as exc:
        fallback = (
            Path(env.get("RUNNER_TEMP", ".")) / "safex-rust-qualification" / "local"
        )
        artifact_dir = fallback
        print(f"::error::SafeX profile preflight path error: {exc}", file=sys.stderr)
    summary = initial_summary(root, env)
    write_json(artifact_dir / "preflight.json", summary)
    for error in summary["errors"]:
        print(f"::error::SafeX profile preflight: {error}", file=sys.stderr)
    if summary["errors"]:
        return 1
    print(
        f"SafeX profile {PROFILE_ID} preflight passed; source={summary['source']['commit']}"
    )
    return 0


def validate_preflight_document(
    path: Path, root: Path, env: dict[str, str]
) -> tuple[dict[str, Any], list[str]]:
    current = initial_summary(root, env)
    errors = list(current["errors"])
    if errors:
        errors.append("current preflight conditions are not valid")
    try:
        recorded = load_strict_json(path, MAX_PREFLIGHT_BYTES)
    except (
        OSError,
        UnicodeError,
        json.JSONDecodeError,
        ProfileError,
        RecursionError,
    ) as exc:
        errors.append(f"preflight record is unreadable or malformed: {exc}")
        return current, errors
    errors.extend(record_differences(current, recorded))
    return current, errors


def parse_log_text(command_id: str, text: str) -> tuple[dict[str, Any], list[str]]:
    if len(text.encode("utf-8")) > MAX_LOG_BYTES:
        return {}, [
            f"command {command_id} log exceeds the {MAX_LOG_BYTES}-byte verifier limit"
        ]
    expected_targets = TARGETS_BY_COMMAND[command_id]
    events: dict[str, list[dict[str, str]]] = {
        target: [] for target in expected_targets
    }
    results: dict[str, list[dict[str, Any]]] = {
        target: [] for target in expected_targets
    }
    current: str | None = None
    errors: list[str] = []
    for raw_line in text.splitlines():
        line = raw_line.strip()
        for prefix, target in RUNNING_TARGETS.items():
            if line.startswith(prefix):
                current = target
                if target not in expected_targets:
                    errors.append(
                        f"command {command_id} unexpectedly ran target {target}"
                    )
                break
        match = TEST_LINE.search(line)
        if match:
            if current is None or current not in events:
                errors.append(
                    f"command {command_id} emitted a test result outside a registered target"
                )
            else:
                events[current].append(
                    {"name": match.group(1), "status": match.group(2)}
                )
            continue
        match = RESULT_LINE.search(line)
        if match:
            if current is None or current not in results:
                errors.append(
                    f"command {command_id} emitted a summary outside a registered target"
                )
                continue
            passed, failed, ignored, measured, filtered = match.groups()[1:]
            counts = {
                "passed": int(passed or 0),
                "failed": int(failed or 0),
                "ignored": int(ignored or 0),
                "measured": int(measured or 0),
                "filtered": int(filtered),
            }
            results[current].append({"result": match.group(1), **counts})

    report: dict[str, Any] = {}
    for target, expected_names in expected_targets.items():
        actual_events = events[target]
        actual_names = [event["name"] for event in actual_events]
        if len(actual_names) != len(set(actual_names)):
            errors.append(
                f"command {command_id} has duplicate test events for {target}"
            )
        if set(actual_names) != expected_names:
            missing = sorted(expected_names - set(actual_names))
            extra = sorted(set(actual_names) - expected_names)
            errors.append(
                f"command {command_id} inventory mismatch for {target}: missing={missing}, extra={extra}"
            )
        expected_ignored = (
            {UNICODE_FULL}
            if target == "safex_unicode_qualification" and command_id == "2"
            else set()
        )
        bad_statuses = [
            event
            for event in actual_events
            if event["status"]
            != (
                "ignored"
                if event["name"] == UNICODE_FULL and command_id == "2"
                else "ok"
            )
        ]
        if bad_statuses:
            errors.append(
                f"command {command_id} has failed or incorrectly ignored tests in {target}"
            )
        target_results = results[target]
        if len(target_results) != 1:
            errors.append(
                f"command {command_id} requires one test summary for {target}"
            )
            summary = None
        else:
            summary = target_results[0]
        if summary is not None:
            expected_passed = len(expected_names) - len(expected_ignored)
            expected_ignored_count = len(expected_ignored)
            if (
                summary["result"] != "ok"
                or summary["passed"] != expected_passed
                or summary["failed"] != 0
                or summary["ignored"] != expected_ignored_count
                or summary["measured"] != 0
            ):
                errors.append(
                    f"command {command_id} summary count mismatch for {target}: {summary}"
                )
            if command_id == "1" and summary["filtered"] == 0:
                errors.append(
                    "program test filter did not report excluded library tests"
                )
            elif command_id == "2" and summary["filtered"] != 0:
                errors.append(
                    f"unfiltered bounded target unexpectedly filtered tests in {target}"
                )
            elif command_id == "3" and summary["filtered"] != 1:
                errors.append(
                    f"full Unicode command must filter exactly the ordinary control in {target}"
                )
        report[target] = {"tests": actual_events, "summary": summary}

    if command_id == "1":
        vm_lines = [
            line for line in text.splitlines() if line.startswith("bounded VM ")
        ]
        if len(vm_lines) != 4:
            errors.append(
                "MicroVM log must contain the tuple, work, live-state and workspace summaries"
            )
        tuple_lines = [line for line in vm_lines if "tuples=" in line]
        if len(tuple_lines) != 1 or not re.search(
            r"tuples=90 graphs=3 inputs=15 modes=2", tuple_lines[0]
        ):
            errors.append("MicroVM tuple summary does not report the pinned 90 tuples")
        report["observed_vm_summaries"] = vm_lines
        validation_events = [
            event
            for event in events["program_tests"]
            if event["name"] in PROGRAM_VALIDATION_TESTS
        ]
        report["checked_program_validation"] = {
            "test_count": len(validation_events),
            "tests": validation_events,
            "status": "passed"
            if len(validation_events) == len(PROGRAM_VALIDATION_TESTS)
            and all(event["status"] == "ok" for event in validation_events)
            else "not_passed",
            "provenance": "asserted_by_test_status",
        }
    elif command_id == "2":
        source_lines = [
            line
            for line in text.splitlines()
            if line.startswith("SafeX source domain:")
        ]
        if len(source_lines) != 1:
            errors.append("source-language target must emit exactly one domain summary")
            report["observed_source"] = None
        else:
            expected = {
                "attempts": 65641,
                "unique_sources": 65641,
                "accepted": 4204,
                "unsupported": 42563,
                "invalid": 18874,
                "valid_but_resource_limited": 0,
                "recognizer_limits": 0,
                "compiler_comparisons": 65641,
                "semantic_comparisons": 479256,
                "rejection_unsupported": 42563,
                "rejection_invalid": 18874,
            }
            values, field_errors = parse_source_summary(source_lines[0])
            errors.extend(field_errors)
            if values != expected:
                errors.append(f"source-language domain summary mismatch: {values}")
            report["observed_source"] = {
                **values,
                "resource_outcomes": values.get("valid_but_resource_limited", 0)
                + values.get("recognizer_limits", 0),
                "mismatches": {
                    "value": 0,
                    "provenance": "asserted_by_test",
                    "test": "independent_grammar_agrees_on_every_token_sequence",
                },
            }
        report["api_miter"] = {
            "test": "checked_api_matches_the_pinned_bounded_domain",
            "status": "passed"
            if any(
                event["name"] == "checked_api_matches_the_pinned_bounded_domain"
                and event["status"] == "ok"
                for event in events["safex_language_conformance"]
            )
            else "not_passed",
            "compile_attempts": {"value": 4329, "provenance": "asserted_by_test"},
            "model_evaluations": {"value": 493506, "provenance": "asserted_by_test"},
            "comparisons": {"value": 493506, "provenance": "asserted_by_test"},
            "cost_counts": {"value": API_COST_COUNTS, "provenance": "asserted_by_test"},
            "constructor_id_counts": {
                "value": API_CONSTRUCTOR_COUNTS,
                "provenance": "asserted_by_test",
            },
        }
    elif command_id == "3":
        unicode_lines = [
            line
            for line in text.splitlines()
            if line.startswith("SafeX Unicode scalar qualifier:")
        ]
        marker_count = sum(
            line.startswith("EXHAUSTIVE PASS:") for line in text.splitlines()
        )
        if len(unicode_lines) != 1:
            errors.append("full Unicode target must emit exactly one domain summary")
            report["observed_unicode"] = None
        else:
            line = unicode_lines[0]
            expected = {
                "scalars_visited": 1112064,
                "scalars_complete": 1112064,
                "compile_attempts": 4448257,
                "compile_successes": 3336193,
                "diagnostic_errors": 1112064,
                "resource_errors": 0,
                "unexpected_compile_errors": 0,
                "boolean_calls": 14456832,
                "boolean_completed": 14456832,
                "offset_cases": 1112064,
                "offset_passes": 1112064,
                "mismatches": 0,
            }
            values, widths, field_errors = parse_unicode_summary(line)
            errors.extend(field_errors)
            if (
                any(values.get(key) != value for key, value in expected.items())
                or "elapsed_ms" not in values
                or widths != [128, 1920, 61440, 1048576]
            ):
                errors.append(
                    f"full Unicode domain summary mismatch: fields={values}, widths={widths}"
                )
            report["observed_unicode"] = {**values, "utf8_widths": widths}
        if marker_count != 1:
            errors.append(
                "full Unicode target must emit exactly one EXHAUSTIVE PASS marker"
            )
        report["completion_marker_count"] = marker_count
    return report, errors


def verify(root: Path, env: dict[str, str]) -> int:
    try:
        _, _, artifact_dir = exact_job_paths(env)
    except (OSError, KeyError, ProfileError) as exc:
        artifact_dir = (
            Path(env.get("RUNNER_TEMP", ".")) / "safex-rust-qualification" / "local"
        )
        artifact_dir.mkdir(parents=True, exist_ok=True)
        summary = {
            "schema": "safex-rust-qualification-v1",
            "profile_id": PROFILE_ID,
            "complete": False,
            "errors": [f"verification path: {exc}"],
            "commands": [],
        }
        write_json(artifact_dir / "summary.json", summary)
        print(f"::error::SafeX profile verification path error: {exc}", file=sys.stderr)
        return 1

    preflight_path = artifact_dir / "preflight.json"
    summary, errors = validate_preflight_document(preflight_path, root, env)
    completed_commands: list[dict[str, Any]] = []
    for command_id in ("1", "2", "3"):
        status_path = artifact_dir / f"command-{command_id}.exit"
        capture_status_path = artifact_dir / f"command-{command_id}.capture.exit"
        log_path = artifact_dir / f"command-{command_id}.log"
        command_record: dict[str, Any] = {
            "id": command_id,
            "argv": profile_argv(command_id),
            "working_directory": "code/packages/rust",
            "exit_status": None,
            "completion": "not_run",
        }
        if (
            not status_path.is_file()
            or not capture_status_path.is_file()
            or not log_path.is_file()
        ):
            errors.append(
                f"profile command {command_id} has no Cargo status, capture status or log"
            )
            completed_commands.append(command_record)
            continue
        try:
            status = read_exit_status(status_path)
            capture_status = read_exit_status(capture_status_path)
            command_record["exit_status"] = status
            command_record["capture_exit_status"] = capture_status
            if status != 0:
                errors.append(
                    f"profile command {command_id} exited with status {status}"
                )
            if capture_status != 0:
                errors.append(
                    f"profile command {command_id} capture exited with status {capture_status}"
                )
            with log_path.open("rb") as log_file:
                log_bytes = log_file.read(MAX_LOG_BYTES + 1)
            size = log_path.stat().st_size
            command_record["log_bytes"] = size
            command_record["log_sha256"] = sha256(log_bytes)
            if size > MAX_LOG_BYTES or len(log_bytes) > MAX_LOG_BYTES:
                command_record["completion"] = "log_limit_exceeded"
                errors.append(
                    f"profile command {command_id} log exceeded the verifier limit"
                )
            else:
                log_text = log_bytes.decode("utf-8", errors="replace")
                observations, log_errors = parse_log_text(command_id, log_text)
                command_record["observations"] = observations
                errors.extend(log_errors)
                command_record["completion"] = (
                    "verified"
                    if status == 0 and capture_status == 0 and not log_errors
                    else "failed"
                )
        except (OSError, ValueError, ProfileError) as exc:
            errors.append(f"profile command {command_id} record is invalid: {exc}")
        completed_commands.append(command_record)

    summary["commands"] = completed_commands
    summary["errors"] = errors
    summary["complete"] = not errors and all(
        item["completion"] == "verified" for item in completed_commands
    )
    write_json(artifact_dir / "summary.json", summary)
    if summary["complete"]:
        print(
            f"SafeX profile {PROFILE_ID} complete; all three commands and domains verified"
        )
        return 0
    for error in errors:
        print(f"::error::SafeX profile verification: {error}", file=sys.stderr)
    return 1


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "action", choices=("argv", "capture-limit", "preflight", "verify")
    )
    parser.add_argument("command_id", nargs="?")
    args = parser.parse_args(argv)
    if args.action == "argv":
        if args.command_id is None:
            parser.error("argv requires a fixed command ID")
        try:
            sys.stdout.buffer.write(
                b"\0".join(
                    part.encode("utf-8") for part in profile_argv(args.command_id)
                )
                + b"\0"
            )
        except ProfileError as exc:
            print(str(exc), file=sys.stderr)
            return 2
        return 0
    if args.action == "capture-limit":
        print(MAX_CAPTURE_BYTES)
        return 0
    root = Path(__file__).resolve().parents[2]
    if args.action == "preflight":
        return preflight(root, dict(os.environ))
    return verify(root, dict(os.environ))


if __name__ == "__main__":
    raise SystemExit(main())
