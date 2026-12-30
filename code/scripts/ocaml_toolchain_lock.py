#!/usr/bin/env python3
"""Validate the checked OCaml CI toolchain and transitive solver evidence."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import stat
import subprocess  # nosec B404
import sys
from collections.abc import Mapping, Sequence
from pathlib import Path, PurePosixPath
from typing import Any

MANIFEST_RELATIVE_PATH = Path("code/specs/fixtures/ocaml-toolchain/toolchain-lock.json")
FIXTURE_ROOT_RELATIVE_PATH = Path("code/specs/fixtures/ocaml-toolchain")
SCAFFOLD_ROOT_RELATIVE_PATH = Path("code/specs/fixtures/scaffold-generator")
WORKFLOW_RELATIVE_PATH = Path(".github/workflows/build-ocaml.yml")
GENERIC_WORKFLOW_RELATIVE_PATH = Path(".github/workflows/ci.yml")
OCAML_BUILD_ROOT_RELATIVE_PATHS = (
    Path("code/packages/ocaml"),
    Path("code/programs/ocaml"),
)

DIRECT_VERSIONS = {
    "ocaml": "5.2.1",
    "opam": "2.5.2",
    "dune": "3.17.2",
    "alcotest": "1.9.0",
    "bisect_ppx": "2.8.3",
    "ocamlformat": "0.27.0",
}
ACTIONS = {
    "checkout": "3d3c42e5aac5ba805825da76410c181273ba90b1",
    "setup_ocaml": "15d660006c1d3110d77c34b7faa3bddefe8b82f0",
    "upload_artifact": "cf430e030ddbb5b0abf93d22962f4752f3646cd9",
}
GIT_MAINTENANCE_ENVIRONMENT = {
    "GIT_CONFIG_COUNT": "1",
    "GIT_CONFIG_KEY_0": "maintenance.auto",
    "GIT_CONFIG_VALUE_0": "false",
}
OPAM_REPOSITORY_COMMIT = "ba8cc66eb9e5baae7ebc88cf77f4c488d63d87ff"
TARGETS = {
    "linux-x64": {
        "runner": "ubuntu-24.04",
        "runner_os": "Linux",
        "runner_arch": "X64",
        "windows_compiler": None,
    },
    "macos-arm64": {
        "runner": "macos-15",
        "runner_os": "macOS",
        "runner_arch": "ARM64",
        "windows_compiler": None,
    },
    "windows-x64": {
        "runner": "windows-2022",
        "runner_os": "Windows",
        "runner_arch": "X64",
        "windows_compiler": "mingw",
    },
}

# ── Which targets run on every change, and which only on the daily run ──
#
# Hosted macOS runners are scarce. When every OCaml pull request queued a
# `macos-15` row, those rows waited hours and were usually cancelled before a
# runner ever picked them up, while also taking runners from the required
# macOS legs elsewhere. So the macOS row runs only on the daily `schedule` (and
# on a manual `workflow_dispatch`); Linux and Windows still run on every
# change. The rows themselves are unchanged: the daily run is the same
# three-target matrix the workflow always ran.
#
#   event                 targets in the matrix
#   -------------------   ------------------------------------
#   pull_request, push    linux-x64, windows-x64
#   schedule, dispatch    linux-x64, macos-arm64, windows-x64
SCHEDULED_ONLY_TARGETS = ("macos-arm64",)
# Daily times, as the restricted parser reads them (quotes removed). Off the hour,
# and clear of ci.yml's 00:00 UTC cross-OS run, which takes its own macOS
# runners. The representative workflow runs half an hour later.
OCAML03_DAILY_CRON = "37 7 * * *"
OCAML07_DAILY_CRON = "7 8 * * *"
DAILY_SCHEDULE_EVENTS = ("schedule", "workflow_dispatch")


def scheduled_matrix_include_expression(rows: Sequence[Mapping[str, str]]) -> str:
    """Return the exact `matrix.include` expression a workflow must carry.

    `rows` are the reviewed matrix rows in order, each with a "target" key.
    The expression picks every row on a scheduled or dispatched run and drops
    SCHEDULED_ONLY_TARGETS otherwise. Both lists are compact JSON built from
    the same rows, so a validator comparing the workflow text against this
    string pins the target set for both kinds of run at once; it cannot drift
    to, say, Linux-only on pull requests without the comparison failing.
    """

    every_row = [dict(row) for row in rows]
    per_change = [row for row in every_row if row["target"] not in SCHEDULED_ONLY_TARGETS]
    for listed in (every_row, per_change):
        for row in listed:
            for value in row.values():
                # JSON inside a single-quoted expression literal: a quote in a
                # value would end the literal early.
                if "'" in value:
                    raise ContractError("matrix values must not contain single quotes")
    is_daily = " || ".join(
        f"github.event_name == '{event}'" for event in DAILY_SCHEDULE_EVENTS
    )

    def as_json(listed: list[dict[str, str]]) -> str:
        return json.dumps(listed, separators=(",", ":"))

    return (
        f"${{{{ fromJSON(({is_daily}) && '{as_json(every_row)}' "
        f"|| '{as_json(per_change)}') }}}}"
    )


TOP_LEVEL_KEYS = {
    "schema_version",
    "direct_versions",
    "actions",
    "opam_repository_commit",
    "fixture_input_sha256",
    "targets",
}
TARGET_KEYS = {
    "runner",
    "runner_os",
    "runner_arch",
    "windows_compiler",
    "lock_file",
    "lock_sha256",
    "receipt_file",
    "receipt_sha256",
    "runner_image",
}
RUNNER_IMAGE_KEYS = {"image_os", "image_version"}
HEX_40 = re.compile(r"^[0-9a-f]{40}$")
HEX_64 = re.compile(r"^[0-9a-f]{64}$")
SEMVER = re.compile(r"^\d+\.\d+\.\d+$")
YAML_MAPPING_ENTRY = re.compile(r"^([A-Za-z0-9_-]+):(.*)$")
YAML_BLOCK_SENTINEL = "\0BLOCK\0"

EXPECTED_BUILD_LINES = {
    "BUILD": (
        "opam install . --deps-only --with-test --with-dev-setup -y",
        "opam exec -- dune build @fmt",
        (
            'BISECT_FILE="$PWD/bisect" opam exec -- dune runtest --force '
            "--instrument-with bisect_ppx"
        ),
        (
            "opam exec -- bisect-ppx-report summary --per-file "
            "--expect src/coding_adventures_my_pkg.ml bisect*.coverage"
        ),
    ),
    "BUILD_windows": (
        "opam install . --deps-only --with-test --with-dev-setup -y",
        "opam exec -- dune build @fmt",
        (
            "set BISECT_FILE=%CD%\\bisect&& opam exec -- dune runtest --force "
            "--instrument-with bisect_ppx"
        ),
        (
            "for %f in (bisect*.coverage) do opam exec -- "
            "bisect-ppx-report summary --per-file "
            "--expect src/coding_adventures_my_pkg.ml %f"
        ),
    ),
}
EXPECTED_RUN_SHA256 = {
    "contract.validate": "6e77be232d50974d1de5d950993e830f46792e4241804fbedf43fa75875c8ec7",
    "fresh.bootstrap": "240997bd7eff9f98a529c7410b2f8849a9f1dcfccc4edfafb8f8801db054f9ed",
    "fresh.generate": "1db0d48f6e40cf98a1b93dc9acaa5db9b84035be22c494d5483423b35ca45d26",
    "fresh.compare": "c5380cbbe8df09fc05e09d15f0c275e64d30f7d782e50a3fd771fab8b59cfb6b",
    "locked.bootstrap": "5c6306a2240b83375adf154cd035a4ad73f48288b4ee93ea97aaae6948f71eed",
    "locked.install": "83aaefbc943f71a9be36cd9cfa8ac70919040de0d0e71748f93999b84023172c",
    "locked.run": "68cdbecd8ce825ae00f1f1516f3ab73bd06198ac9e3f1c238f06518a00353929",
}
GENERIC_BOOTSTRAP_RUN_SHA256 = (
    "592a8dfd36c7464f64e485308c00c58eed94b9a48db01d40072522553995f817"
)
GENERIC_MATRIX_PLAN_RUN_SHA256 = (
    # S0 adds adaptive Linux PR shards; B1 adds the selected VOS native-Windows
    # owner. W1 (build-plan-sharding.md, "Adaptive Windows pull-request
    # sharding") adds adaptive Windows PR shard rows and the primary-Windows-row
    # assertion. Review confirms OCaml routing (NEEDS_OCAML in needs_windows
    # and in WINDOWS_PACKAGE_BUILD_FLAGS) and full-build behavior are unchanged.
    # Pull requests never get a macOS leg (the macOS-only suites gate is gone
    # too); OCaml's generic-CI macOS coverage is the daily cross-OS full build
    # (unchanged).
    "4f48fb7b925fc719b6e2cd9be5070f75141bac39d9bf4a232bf939ce64329744"
)
# The build job's checkout: shallow (depth 1, the build runs from the detect
# job's build-plan.json and only the plan-less fallback deepens history), and
# credentials are not persisted. The three sparse inputs leave
# the ~740 MB human-languages corpus out of the working tree unless the
# human-language-corpus gate or a full build asks for it, and `filter: blob:none`
# keeps the excluded blobs from being downloaded at all. Nothing here touches
# what the OCaml legs build or bootstrap; the exact strings are pinned so a later
# edit to the expression must update this reviewed contract.
GENERIC_BUILD_CHECKOUT_INPUTS = {
    "fetch-depth": "1",
    "persist-credentials": "false",
    "filter": "blob:none",
    "sparse-checkout-cone-mode": "false",
    "sparse-checkout": (
        "${{ !(needs.detect.outputs.run_human_language_corpus == 'true' || "
        "needs.detect.outputs.full_build == 'true') && "
        "env.LEAN_SPARSE_PATTERNS || '' }}"
    ),
}
EXPECTED_RUN_METADATA = {
    "contract.validate": {"shell": None, "env": None},
    "fresh.bootstrap": {
        "shell": "bash",
        "env": {
            "EXPECTED_OS": "${{ matrix.runner-os }}",
            "EXPECTED_ARCH": "${{ matrix.runner-arch }}",
        },
    },
    "fresh.generate": {
        "shell": "bash",
        "env": {"TARGET": "${{ matrix.target }}"},
    },
    "fresh.compare": {
        "shell": "bash",
        "env": {"TARGET": "${{ matrix.target }}"},
    },
    "locked.bootstrap": {
        "shell": "bash",
        "env": {
            "EXPECTED_OS": "${{ matrix.runner-os }}",
            "EXPECTED_ARCH": "${{ matrix.runner-arch }}",
        },
    },
    "locked.install": {
        "shell": "bash",
        "env": {"TARGET": "${{ matrix.target }}"},
    },
    "locked.run": {
        "shell": "bash",
        "env": {"TARGET": "${{ matrix.target }}"},
    },
}


class ContractError(ValueError):
    """Raised when toolchain evidence violates OCAML03."""


def _yaml_scalar(value: str) -> str:
    value = value.strip()
    if len(value) >= 2 and value[0] == value[-1] and value[0] in {"'", '"'}:
        return value[1:-1]
    return value


def _tokenize_restricted_yaml(text: str) -> list[tuple[int, str, str | None, int]]:
    """Tokenize the workflow subset while keeping block scalars opaque."""

    physical_lines = text.splitlines()
    tokens: list[tuple[int, str, str | None, int]] = []
    index = 0
    while index < len(physical_lines):
        raw = physical_lines[index]
        line_number = index + 1
        if "\t" in raw:
            raise ContractError(f"workflow line {line_number} contains a tab")
        content = raw.lstrip(" ")
        if not content or content.startswith("#"):
            index += 1
            continue
        indent = len(raw) - len(content)
        if indent % 2:
            raise ContractError(
                f"workflow line {line_number} uses unsupported indentation"
            )

        mapping_text = content.removeprefix("- ")
        match = YAML_MAPPING_ENTRY.fullmatch(mapping_text)
        if match is not None and match.group(2).strip() == ">":
            raise ContractError(
                f"workflow line {line_number} uses unsupported folded block scalar"
            )
        if match is not None and match.group(2).strip() == "|":
            block_lines: list[str] = []
            index += 1
            while index < len(physical_lines):
                candidate = physical_lines[index]
                if not candidate.strip():
                    block_lines.append("")
                    index += 1
                    continue
                candidate_indent = len(candidate) - len(candidate.lstrip(" "))
                if candidate_indent <= indent:
                    break
                block_lines.append(candidate)
                index += 1
            nonblank_indents = [
                len(line) - len(line.lstrip(" "))
                for line in block_lines
                if line.strip()
            ]
            block_indent = min(nonblank_indents, default=indent + 2)
            block_value = "\n".join(
                line[block_indent:] if line else "" for line in block_lines
            ).rstrip()
            prefix = "- " if content.startswith("- ") else ""
            tokens.append(
                (
                    indent,
                    f"{prefix}{match.group(1)}: {YAML_BLOCK_SENTINEL}",
                    block_value,
                    line_number,
                )
            )
            continue

        tokens.append((indent, content, None, line_number))
        index += 1
    return tokens


def _split_yaml_mapping(content: str, line_number: int) -> tuple[str, str]:
    match = YAML_MAPPING_ENTRY.fullmatch(content)
    if match is None:
        raise ContractError(
            f"workflow line {line_number} is not a supported mapping entry"
        )
    return match.group(1), match.group(2).strip()


def _parse_restricted_yaml_block(
    tokens: Sequence[tuple[int, str, str | None, int]],
    position: int,
    indent: int,
) -> tuple[object, int]:
    if position >= len(tokens) or tokens[position][0] != indent:
        raise ContractError("workflow has malformed indentation")
    is_sequence = tokens[position][1].startswith("- ")

    if is_sequence:
        result: list[object] = []
        while position < len(tokens):
            token_indent, content, block_value, line_number = tokens[position]
            if token_indent < indent:
                break
            if token_indent != indent or not content.startswith("- "):
                raise ContractError(
                    f"workflow line {line_number} has malformed sequence indentation"
                )
            remainder = content[2:].strip()
            position += 1
            if not remainder:
                if position >= len(tokens) or tokens[position][0] <= indent:
                    raise ContractError(
                        f"workflow line {line_number} has an empty sequence item"
                    )
                item, position = _parse_restricted_yaml_block(
                    tokens, position, tokens[position][0]
                )
                result.append(item)
                continue

            if YAML_MAPPING_ENTRY.fullmatch(remainder) is None:
                result.append(_yaml_scalar(remainder))
                continue

            key, scalar = _split_yaml_mapping(remainder, line_number)
            item_mapping: dict[str, object] = {}
            if scalar == YAML_BLOCK_SENTINEL:
                item_mapping[key] = block_value or ""
            elif scalar:
                item_mapping[key] = _yaml_scalar(scalar)
            elif position < len(tokens) and tokens[position][0] > indent:
                item_mapping[key], position = _parse_restricted_yaml_block(
                    tokens, position, tokens[position][0]
                )
            else:
                item_mapping[key] = None

            if position < len(tokens) and tokens[position][0] > indent:
                continuation_indent = tokens[position][0]
                continuation, position = _parse_restricted_yaml_block(
                    tokens, position, continuation_indent
                )
                if not isinstance(continuation, dict):
                    raise ContractError(
                        f"workflow line {line_number} has a non-mapping continuation"
                    )
                overlap = set(item_mapping) & set(continuation)
                if overlap:
                    raise ContractError(
                        f"workflow line {line_number} duplicates keys {sorted(overlap)}"
                    )
                item_mapping.update(continuation)
            result.append(item_mapping)
        return result, position

    result_mapping: dict[str, object] = {}
    while position < len(tokens):
        token_indent, content, block_value, line_number = tokens[position]
        if token_indent < indent:
            break
        if token_indent != indent or content.startswith("- "):
            raise ContractError(
                f"workflow line {line_number} has malformed mapping indentation"
            )
        key, scalar = _split_yaml_mapping(content, line_number)
        if key in result_mapping:
            raise ContractError(f"workflow line {line_number} duplicates {key!r}")
        position += 1
        if scalar == YAML_BLOCK_SENTINEL:
            result_mapping[key] = block_value or ""
        elif scalar:
            result_mapping[key] = _yaml_scalar(scalar)
        elif position < len(tokens) and tokens[position][0] > indent:
            result_mapping[key], position = _parse_restricted_yaml_block(
                tokens, position, tokens[position][0]
            )
        else:
            result_mapping[key] = None
    return result_mapping, position


def parse_restricted_workflow_yaml(text: str) -> dict[str, object]:
    """Parse the deliberately small YAML subset used by build-ocaml.yml."""

    tokens = _tokenize_restricted_yaml(text)
    if not tokens:
        raise ContractError("workflow is empty")
    if tokens[0][0] != 0:
        raise ContractError("workflow root must start at indentation zero")
    document, position = _parse_restricted_yaml_block(tokens, 0, 0)
    if position != len(tokens) or not isinstance(document, dict):
        raise ContractError("workflow root must be one closed mapping")
    return document


def _require_closed_mapping(
    value: object,
    expected_keys: set[str],
    label: str,
) -> Mapping[str, Any]:
    if not isinstance(value, dict):
        raise ContractError(f"{label} must be an object")
    keys = set(value)
    missing = expected_keys - keys
    unknown = keys - expected_keys
    if missing or unknown:
        details = []
        if missing:
            details.append(f"missing keys {sorted(missing)}")
        if unknown:
            details.append(f"unknown keys {sorted(unknown)}")
        raise ContractError(f"{label} has {' and '.join(details)}")
    return value


def _require_commit(value: object, label: str) -> str:
    if not isinstance(value, str) or HEX_40.fullmatch(value) is None:
        raise ContractError(f"{label} must be 40 lowercase hexadecimal characters")
    return value


def _require_digest(value: object, label: str) -> str:
    if not isinstance(value, str) or HEX_64.fullmatch(value) is None:
        raise ContractError(f"{label} must be a lowercase SHA-256 digest")
    return value


def _safe_relative_path(value: object, label: str) -> PurePosixPath:
    if not isinstance(value, str) or not value or "\\" in value:
        raise ContractError(f"{label} must be a safe relative path")
    path = PurePosixPath(value)
    if (
        path.is_absolute()
        or path.as_posix() != value
        or any(part in {"", ".", ".."} for part in path.parts)
    ):
        raise ContractError(f"{label} must be a safe relative path")
    return path


def _sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def load_manifest(repo_root: Path) -> dict[str, Any]:
    """Load, parse, and shape-check the OCAML03 manifest."""

    path = repo_root / MANIFEST_RELATIVE_PATH
    if not path.exists():
        raise ContractError(f"missing manifest: {path}")
    _require_regular_file(path, "manifest", boundary=repo_root)
    try:
        document = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, json.JSONDecodeError) as exc:
        raise ContractError(f"cannot read manifest {path}: {exc}") from exc
    validate_manifest_shape(document)
    return document


def validate_manifest_shape(document: object) -> None:
    """Reject any open, malformed, or version-drifting manifest."""

    manifest = _require_closed_mapping(document, TOP_LEVEL_KEYS, "manifest")
    if manifest["schema_version"] != 1:
        raise ContractError("schema_version must equal 1")

    versions = _require_closed_mapping(
        manifest["direct_versions"], set(DIRECT_VERSIONS), "direct_versions"
    )
    for name, expected in DIRECT_VERSIONS.items():
        value = versions[name]
        if not isinstance(value, str) or SEMVER.fullmatch(value) is None:
            raise ContractError(f"direct_versions.{name} must be a semantic version")
        if value != expected:
            raise ContractError(
                f"direct_versions.{name} must equal reviewed version {expected}"
            )

    actions = _require_closed_mapping(manifest["actions"], set(ACTIONS), "actions")
    for name, expected in ACTIONS.items():
        value = _require_commit(actions[name], f"actions.{name}")
        if value != expected:
            raise ContractError(f"actions.{name} must equal reviewed commit {expected}")

    repository_commit = _require_commit(
        manifest["opam_repository_commit"], "opam_repository_commit"
    )
    if repository_commit != OPAM_REPOSITORY_COMMIT:
        raise ContractError(
            "opam_repository_commit must equal reviewed commit "
            f"{OPAM_REPOSITORY_COMMIT}"
        )
    _require_digest(manifest["fixture_input_sha256"], "fixture_input_sha256")

    targets = _require_closed_mapping(manifest["targets"], set(TARGETS), "targets")
    for target_name, expected in TARGETS.items():
        target = _require_closed_mapping(
            targets[target_name], TARGET_KEYS, f"targets.{target_name}"
        )
        for key, expected_value in expected.items():
            if target[key] != expected_value:
                raise ContractError(
                    f"targets.{target_name}.{key} must equal {expected_value!r}"
                )

        lock_path = _safe_relative_path(
            target["lock_file"], f"targets.{target_name}.lock_file"
        )
        receipt_path = _safe_relative_path(
            target["receipt_file"], f"targets.{target_name}.receipt_file"
        )
        if (
            lock_path.parts[0] != target_name
            or lock_path.name != "coding-adventures-my-pkg.opam.locked"
        ):
            raise ContractError(
                f"targets.{target_name}.lock_file must use its target directory"
            )
        if (
            receipt_path.parts[0] != target_name
            or receipt_path.name != "installed-packages.txt"
        ):
            raise ContractError(
                f"targets.{target_name}.receipt_file must use its target directory"
            )

        _require_digest(target["lock_sha256"], f"targets.{target_name}.lock_sha256")
        _require_digest(
            target["receipt_sha256"], f"targets.{target_name}.receipt_sha256"
        )
        runner_image = _require_closed_mapping(
            target["runner_image"],
            RUNNER_IMAGE_KEYS,
            f"targets.{target_name}.runner_image",
        )
        for key in RUNNER_IMAGE_KEYS:
            if not isinstance(runner_image[key], str) or not runner_image[key]:
                raise ContractError(
                    f"targets.{target_name}.runner_image.{key} must be nonempty"
                )


def _is_link_or_reparse_point(path: Path) -> bool:
    try:
        details = path.lstat()
    except OSError as exc:
        raise ContractError(f"cannot inspect path component {path}: {exc}") from exc
    attributes = getattr(details, "st_file_attributes", 0)
    reparse_flag = getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0x400)
    return path.is_symlink() or bool(attributes & reparse_flag)


def _require_regular_file(path: Path, label: str, *, boundary: Path) -> None:
    if not path.exists() and not path.is_symlink():
        raise ContractError(f"{label} must be a regular file: {path}")
    try:
        relative = path.relative_to(boundary)
    except ValueError as exc:
        raise ContractError(f"{label} escapes its reviewed boundary: {path}") from exc

    current = boundary
    for part in relative.parts:
        current /= part
        if _is_link_or_reparse_point(current):
            raise ContractError(f"{label} contains a linked path component: {current}")

    try:
        boundary_resolved = boundary.resolve(strict=True)
        resolved = path.resolve(strict=True)
        resolved.relative_to(boundary_resolved)
    except (OSError, ValueError) as exc:
        raise ContractError(f"{label} escapes its reviewed boundary: {path}") from exc
    if not stat.S_ISREG(path.stat().st_mode):
        raise ContractError(f"{label} must be a regular file: {path}")


def _verify_digest(path: Path, expected: str, label: str) -> None:
    actual = _sha256(path)
    if actual != expected:
        raise ContractError(
            f"{label} digest mismatch: expected {expected}, found {actual}"
        )


def _verify_lock_direct_versions(
    path: Path, versions: Mapping[str, str], target_name: str
) -> None:
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeError) as exc:
        raise ContractError(f"cannot read {target_name} lock: {exc}") from exc
    for name, version in versions.items():
        if name == "opam":
            continue
        pattern = re.compile(
            rf'"{re.escape(name)}"\s*\{{[^}}]*=\s*"{re.escape(version)}"[^}}]*\}}'
        )
        if pattern.search(text) is None:
            raise ContractError(
                f"{target_name} lock omits exact direct dependency {name} {version}"
            )


def _validate_scaffold_build_files(repo_root: Path) -> None:
    for kind in ("ocaml-library", "ocaml-program"):
        for filename, expected_lines in EXPECTED_BUILD_LINES.items():
            path = repo_root / SCAFFOLD_ROOT_RELATIVE_PATH / kind / filename
            label = f"{kind} {filename}"
            _require_regular_file(path, label, boundary=repo_root)
            try:
                actual_lines = tuple(path.read_text(encoding="utf-8").splitlines())
            except (OSError, UnicodeError) as exc:
                raise ContractError(f"cannot read {label}: {exc}") from exc
            if actual_lines != expected_lines:
                raise ContractError(
                    f"{label} must equal the reviewed format, test, and coverage commands"
                )


def _validate_local_package_pins(repo_root: Path) -> None:
    for root_index, relative_root in enumerate(OCAML_BUILD_ROOT_RELATIVE_PATHS):
        build_root = repo_root / relative_root
        if not build_root.exists():
            if root_index == 0:
                raise ContractError(f"OCaml package root is missing: {build_root}")
            continue
        if not build_root.is_dir():
            raise ContractError(f"OCaml build root is not a directory: {build_root}")
        paths = [
            *build_root.glob("*/BUILD"),
            *build_root.glob("*/BUILD_windows"),
        ]
        for path in sorted(paths):
            _require_regular_file(path, "OCaml package BUILD file", boundary=repo_root)
            try:
                lines = path.read_text(encoding="utf-8").splitlines()
            except (OSError, UnicodeError) as exc:
                raise ContractError(
                    f"cannot read OCaml package BUILD file {path}: {exc}"
                ) from exc
            for line_number, line in enumerate(lines, start=1):
                command = line.strip()
                is_local_pin = command.startswith("opam pin add ") and re.search(
                    r"(?:^|\s)(?:\.\.?[/\\]|file:)", command
                )
                command_tokens = command.split()
                required_flags = {"--working-dir", "--no-checksums"}
                missing_flags = sorted(required_flags.difference(command_tokens))
                if is_local_pin and missing_flags:
                    relative_path = path.relative_to(repo_root)
                    raise ContractError(
                        f"{relative_path}:{line_number} local opam pin omits required "
                        f"flags {missing_flags}"
                    )


def _workflow_mapping(value: object, label: str) -> Mapping[str, object]:
    if not isinstance(value, dict):
        raise ContractError(f"workflow {label} must be a mapping")
    return value


def _workflow_sequence(value: object, label: str) -> Sequence[object]:
    if not isinstance(value, list):
        raise ContractError(f"workflow {label} must be a sequence")
    return value


def _workflow_string(value: object, label: str) -> str:
    if not isinstance(value, str):
        raise ContractError(f"workflow {label} must be a string")
    return value


def _require_workflow_keys(
    value: Mapping[str, object], expected: set[str], label: str
) -> None:
    actual = set(value)
    if actual != expected:
        raise ContractError(
            f"workflow {label} keys must equal {sorted(expected)}, "
            f"found {sorted(actual)}"
        )


def _steps_by_name(job: Mapping[str, object], job_name: str) -> dict[str, object]:
    steps = _workflow_sequence(job.get("steps"), f"jobs.{job_name}.steps")
    result: dict[str, object] = {}
    for index, value in enumerate(steps):
        step = _workflow_mapping(value, f"jobs.{job_name}.steps[{index}]")
        name = _workflow_string(
            step.get("name"), f"jobs.{job_name}.steps[{index}].name"
        )
        if name in result:
            raise ContractError(f"workflow jobs.{job_name} duplicates step {name!r}")
        result[name] = step
    return result


def _validate_matrix(
    manifest: Mapping[str, Any], job: Mapping[str, object], job_name: str
) -> None:
    strategy = _workflow_mapping(job.get("strategy"), f"jobs.{job_name}.strategy")
    _require_workflow_keys(
        strategy, {"fail-fast", "matrix"}, f"jobs.{job_name}.strategy"
    )
    if strategy["fail-fast"] != "false":
        raise ContractError(f"workflow jobs.{job_name} must disable fail-fast")
    matrix = _workflow_mapping(strategy["matrix"], f"jobs.{job_name}.strategy.matrix")
    _require_workflow_keys(matrix, {"include"}, f"jobs.{job_name}.strategy.matrix")
    rows = [
        {
            "target": target_name,
            "runner": target["runner"],
            "runner-os": target["runner_os"],
            "runner-arch": target["runner_arch"],
        }
        for target_name, target in manifest["targets"].items()
    ]
    # The include list is one expression: every target on the daily run, all
    # but SCHEDULED_ONLY_TARGETS on each change (see the table above).
    if matrix["include"] != scheduled_matrix_include_expression(rows):
        raise ContractError(
            f"workflow jobs.{job_name} matrix must equal the reviewed target matrix"
        )


def _validate_checkout_step(
    step: Mapping[str, object], manifest: Mapping[str, Any], label: str
) -> None:
    _require_workflow_keys(step, {"name", "uses", "with"}, label)
    expected = f"actions/checkout@{manifest['actions']['checkout']}"
    if step["uses"] != expected:
        raise ContractError(f"workflow {label} must use {expected}")
    inputs = _workflow_mapping(step["with"], f"{label}.with")
    if inputs != {"persist-credentials": "false"}:
        raise ContractError(
            f"workflow {label} must disable persisted checkout credentials"
        )


def _validate_setup_step(
    step: Mapping[str, object],
    manifest: Mapping[str, Any],
    label: str,
    phase: str,
) -> None:
    _require_workflow_keys(step, {"name", "uses", "env", "with"}, label)
    expected_action = f"ocaml/setup-ocaml@{manifest['actions']['setup_ocaml']}"
    if step["uses"] != expected_action:
        raise ContractError(f"workflow {label} must use {expected_action}")
    environment = _workflow_mapping(step["env"], f"{label}.env")
    if environment != GIT_MAINTENANCE_ENVIRONMENT:
        raise ContractError(
            f"workflow {label} must disable automatic Git maintenance"
        )
    inputs = _workflow_mapping(step["with"], f"{label}.with")
    expected_inputs = {
        "ocaml-compiler": (
            f"ocaml-base-compiler.{manifest['direct_versions']['ocaml']}"
        ),
        "opam-repositories": (
            "default: git+https://github.com/ocaml/opam-repository.git"
            f"#{manifest['opam_repository_commit']}"
        ),
        "opam-pin": "false",
        "dune-cache": "false",
        "cache-prefix": (
            f"ocaml03-${{{{ github.sha }}}}-${{{{ github.run_id }}}}-"
            f"${{{{ github.run_attempt }}}}-{phase}-${{{{ matrix.target }}}}"
        ),
        "windows-compiler": "mingw",
        "windows-environment": "cygwin",
        "github-token": "${{ github.token }}",
    }
    if inputs != expected_inputs:
        raise ContractError(
            f"workflow {label} inputs must equal the reviewed setup inputs"
        )


def _validate_upload_step(
    step: Mapping[str, object],
    manifest: Mapping[str, Any],
    label: str,
    artifact_kind: str,
) -> None:
    _require_workflow_keys(step, {"name", "uses", "with"}, label)
    expected = f"actions/upload-artifact@{manifest['actions']['upload_artifact']}"
    if step["uses"] != expected:
        raise ContractError(f"workflow {label} must use {expected}")
    inputs = _workflow_mapping(step["with"], f"{label}.with")
    expected_inputs = {
        "name": f"ocaml03-{artifact_kind}-${{{{ matrix.target }}}}",
        "path": (
            f"${{{{ runner.temp }}}}/ocaml03-"
            f"{'evidence' if artifact_kind == 'fresh' else 'coverage'}/"
            "${{ matrix.target }}"
        ),
        "if-no-files-found": "error",
        "retention-days": "7",
    }
    if inputs != expected_inputs:
        raise ContractError(
            f"workflow {label} inputs must equal the reviewed artifact inputs"
        )


def _require_run_fragments(
    step: Mapping[str, object],
    label: str,
    fragments: Sequence[str],
    expected_digest_name: str,
) -> None:
    allowed = {"name", "run", "shell", "env"}
    if not set(step).issubset(allowed) or not {"name", "run"}.issubset(step):
        raise ContractError(f"workflow {label} has unreviewed run-step keys")
    run = _workflow_string(step["run"], f"{label}.run")
    metadata = EXPECTED_RUN_METADATA[expected_digest_name]
    expected_keys = {"name", "run"}
    if metadata["shell"] is not None:
        expected_keys.add("shell")
    if metadata["env"] is not None:
        expected_keys.add("env")
    _require_workflow_keys(step, expected_keys, label)
    if metadata["shell"] is not None and step["shell"] != metadata["shell"]:
        raise ContractError(f"workflow {label} shell must equal {metadata['shell']!r}")
    if metadata["env"] is not None:
        env = _workflow_mapping(step["env"], f"{label}.env")
        if env != metadata["env"]:
            raise ContractError(f"workflow {label} environment drifted")
    for fragment in fragments:
        if fragment not in run:
            raise ContractError(
                f"workflow {label} omits required fragment {fragment!r}"
            )
    actual_digest = hashlib.sha256(run.encode("utf-8")).hexdigest()
    expected_digest = EXPECTED_RUN_SHA256[expected_digest_name]
    if actual_digest != expected_digest:
        raise ContractError(
            f"workflow {label} run block must equal reviewed digest "
            f"{expected_digest}, found {actual_digest}"
        )


def _collect_uses(value: object) -> list[str]:
    references: list[str] = []
    if isinstance(value, dict):
        for key, child in value.items():
            if key == "uses":
                references.append(_workflow_string(child, "uses"))
            references.extend(_collect_uses(child))
    elif isinstance(value, list):
        for child in value:
            references.extend(_collect_uses(child))
    return references


# The one reviewed "Add the opam archive mirror" run body.  Compared whole (up to
# trailing whitespace) so no extra command can ride along in that step.
EXPECTED_ARCHIVE_MIRROR_RUN = r'''set -euo pipefail
# Upstream hosts (e.g. gitlab.inria.fr for menhir and fix) regenerate
# their release tarballs, so the checksums pinned in the reviewed
# opam-repository commit stop matching the live URLs. opam.ocaml.org
# serves a content-addressed cache of the original archives; opam
# falls back to it and still verifies every checksum
# (--require-checksums stays on).
opam_config="$(opam var root --global | tr -d '\r')/config"
if command -v cygpath >/dev/null 2>&1; then
  opam_config="$(cygpath -u "$opam_config")"
fi
test -f "$opam_config"
if grep -Eq '^[[:space:]]*archive-mirrors:' "$opam_config"; then
  echo "unexpected preconfigured opam archive mirror" >&2
  exit 1
fi
printf 'archive-mirrors: "https://opam.ocaml.org/cache"\n' >> "$opam_config"'''

# Integrity bypasses that are denied in every OCaml workflow step.  Each is a
# regex searched over the raw workflow text.  `--no-checksums` is deliberately
# absent here because OCAML07 legitimately pins its own local packages with it;
# that workflow checks it separately (see ocaml_representative_ci.py).
CHECKSUM_BYPASS_PATTERNS = (
    r"--skip-updates",
    r"OPAMNOCHECKSUMS",
    r"OPAMREQUIRECHECKSUMS\s*[=:]\s*['\"]?(?:0|false|no)\b",
    r"--assume-depexts",
    r"--no-depexts",
)


def require_no_checksum_bypass(workflow_text: str, *, allow_no_checksums: int = 0) -> None:
    """Reject integrity-bypass flags anywhere in a workflow's text."""

    for pattern in CHECKSUM_BYPASS_PATTERNS:
        if re.search(pattern, workflow_text, re.IGNORECASE):
            raise ContractError(f"workflow contains forbidden checksum bypass {pattern}")
    if workflow_text.count("--no-checksums") != allow_no_checksums:
        raise ContractError("workflow contains forbidden checksum bypass --no-checksums")


def validate_workflow_text(manifest: Mapping[str, Any], workflow_text: str) -> None:
    """Structurally validate the closed OCAML03 workflow offline."""

    document = parse_restricted_workflow_yaml(workflow_text)
    expected_uses = sorted(
        [f"actions/checkout@{manifest['actions']['checkout']}"] * 3
        + [f"ocaml/setup-ocaml@{manifest['actions']['setup_ocaml']}"] * 2
        + [f"actions/upload-artifact@{manifest['actions']['upload_artifact']}"] * 2
    )
    if sorted(_collect_uses(document)) != expected_uses:
        raise ContractError("workflow actions must equal the reviewed action allowlist")

    _require_workflow_keys(
        document, {"name", "on", "permissions", "env", "jobs"}, "root"
    )
    if document["name"] != "OCaml toolchain":
        raise ContractError("workflow name must equal the reviewed identity")
    triggers = _workflow_mapping(document["on"], "on")
    _require_workflow_keys(
        triggers, {"push", "pull_request", "schedule", "workflow_dispatch"}, "on"
    )
    # The daily run is the only place the macOS target runs on its own (see
    # SCHEDULED_ONLY_TARGETS), so it is pinned too: dropping it would leave
    # macOS covered only by manual dispatch.
    if triggers["schedule"] != [{"cron": OCAML03_DAILY_CRON}]:
        raise ContractError("workflow on.schedule must equal the reviewed daily run")
    # OCaml sources, the toolchain contract and this workflow -- not ci.yml.
    # A ci.yml edit is validated by ci.yml itself: its ungated contracts job
    # runs test_ocaml_toolchain_lock.py, which checks ci.yml's OCaml bootstrap,
    # and _require_generic_ci_runs_lock_tests keeps that step in place. Listing
    # ci.yml here ran the whole three-OS matrix for unrelated CI changes
    # (OCAML03 "Triggers").
    expected_paths = [
        ".github/workflows/build-ocaml.yml",
        "code/scripts/ocaml_toolchain_lock.py",
        "code/scripts/tests/test_ocaml_toolchain_lock.py",
        "code/specs/OCAML0*.md",
        "code/specs/fixtures/ocaml-toolchain/**",
        "code/specs/fixtures/scaffold-generator/ocaml-*/**",
        "code/packages/ocaml/**",
        "code/programs/ocaml/**",
    ]
    # Pushes to main and pull requests into it: a push trigger on every branch
    # ran each pull request's matrix twice.
    for trigger_name, expected_branches in (
        ("push", "[main]"),
        ("pull_request", "[main]"),
    ):
        trigger = _workflow_mapping(triggers[trigger_name], f"on.{trigger_name}")
        _require_workflow_keys(trigger, {"branches", "paths"}, f"on.{trigger_name}")
        if (
            trigger["branches"] != expected_branches
            or trigger["paths"] != expected_paths
        ):
            raise ContractError(
                f"workflow on.{trigger_name} must equal the reviewed trigger"
            )
    if triggers["workflow_dispatch"] is not None:
        raise ContractError("workflow_dispatch must not accept unreviewed inputs")

    permissions = _workflow_mapping(document.get("permissions"), "permissions")
    if permissions != {"contents": "read"}:
        raise ContractError("workflow permissions must equal read-only contents")

    env = _workflow_mapping(document.get("env"), "env")
    expected_env = {
        "OCAML_VERSION": manifest["direct_versions"]["ocaml"],
        "OPAM_VERSION": manifest["direct_versions"]["opam"],
        "DUNE_VERSION": manifest["direct_versions"]["dune"],
        "ALCOTEST_VERSION": manifest["direct_versions"]["alcotest"],
        "BISECT_PPX_VERSION": manifest["direct_versions"]["bisect_ppx"],
        "OCAMLFORMAT_VERSION": manifest["direct_versions"]["ocamlformat"],
        "OPAM_REPOSITORY_COMMIT": manifest["opam_repository_commit"],
    }
    if env != expected_env:
        raise ContractError("workflow environment must equal reviewed identities")

    jobs = _workflow_mapping(document.get("jobs"), "jobs")
    _require_workflow_keys(jobs, {"contract", "fresh-solve", "locked-fixtures"}, "jobs")
    contract = _workflow_mapping(jobs["contract"], "jobs.contract")
    fresh = _workflow_mapping(jobs["fresh-solve"], "jobs.fresh-solve")
    locked = _workflow_mapping(jobs["locked-fixtures"], "jobs.locked-fixtures")
    _require_workflow_keys(contract, {"name", "runs-on", "steps"}, "jobs.contract")
    _require_workflow_keys(
        fresh, {"name", "needs", "runs-on", "strategy", "steps"}, "jobs.fresh-solve"
    )
    _require_workflow_keys(
        locked,
        {"name", "needs", "runs-on", "strategy", "steps"},
        "jobs.locked-fixtures",
    )
    if contract["runs-on"] != "ubuntu-24.04":
        raise ContractError("workflow contract job must use ubuntu-24.04")
    if (
        fresh["needs"] != "contract"
        or fresh["runs-on"] != "${{ matrix.runner }}"
        or locked["needs"] != "fresh-solve"
        or locked["runs-on"] != "${{ matrix.runner }}"
    ):
        raise ContractError("workflow job dependency chain or runner binding drifted")
    _validate_matrix(manifest, fresh, "fresh-solve")
    _validate_matrix(manifest, locked, "locked-fixtures")

    contract_steps = _steps_by_name(contract, "contract")
    fresh_steps = _steps_by_name(fresh, "fresh-solve")
    locked_steps = _steps_by_name(locked, "locked-fixtures")
    if list(contract_steps) != [
        "Checkout reviewed source",
        "Validate closed manifest, evidence, and workflow",
    ]:
        raise ContractError("workflow contract steps must equal the reviewed sequence")
    if list(fresh_steps) != [
        "Checkout reviewed source",
        "Set up the reviewed OCaml compiler and repository",
        "Add the opam archive mirror",
        "Require the reviewed runner and opam bootstrap",
        "Generate fresh solver evidence",
        "Upload fresh solver evidence",
        "Compare fresh solve with reviewed evidence",
    ]:
        raise ContractError(
            "workflow fresh-solve steps must equal the reviewed sequence"
        )
    if list(locked_steps) != [
        "Checkout reviewed source",
        "Set up the reviewed OCaml compiler and repository",
        "Add the opam archive mirror",
        "Require the reviewed runner and opam bootstrap",
        "Install the reviewed transitive lock",
        "Run both scaffold kinds line by line",
        "Upload measured coverage",
    ]:
        raise ContractError(
            "workflow locked-fixtures steps must equal the reviewed sequence"
        )

    for job_name, steps in (
        ("contract", contract_steps),
        ("fresh-solve", fresh_steps),
        ("locked-fixtures", locked_steps),
    ):
        _validate_checkout_step(
            _workflow_mapping(
                steps["Checkout reviewed source"],
                f"jobs.{job_name}.checkout",
            ),
            manifest,
            f"jobs.{job_name}.checkout",
        )
    _validate_setup_step(
        _workflow_mapping(
            fresh_steps["Set up the reviewed OCaml compiler and repository"],
            "jobs.fresh-solve.setup",
        ),
        manifest,
        "jobs.fresh-solve.setup",
        "fresh",
    )
    _validate_setup_step(
        _workflow_mapping(
            locked_steps["Set up the reviewed OCaml compiler and repository"],
            "jobs.locked-fixtures.setup",
        ),
        manifest,
        "jobs.locked-fixtures.setup",
        "locked",
    )
    _validate_upload_step(
        _workflow_mapping(
            fresh_steps["Upload fresh solver evidence"],
            "jobs.fresh-solve.upload",
        ),
        manifest,
        "jobs.fresh-solve.upload",
        "fresh",
    )
    _validate_upload_step(
        _workflow_mapping(
            locked_steps["Upload measured coverage"],
            "jobs.locked-fixtures.upload",
        ),
        manifest,
        "jobs.locked-fixtures.upload",
        "coverage",
    )

    _require_run_fragments(
        _workflow_mapping(
            contract_steps["Validate closed manifest, evidence, and workflow"],
            "jobs.contract.validate",
        ),
        "jobs.contract.validate",
        ("validate-repository", "test_ocaml_toolchain_lock.py"),
        "contract.validate",
    )
    for job_name, steps in (
        ("fresh-solve", fresh_steps),
        ("locked-fixtures", locked_steps),
    ):
        # Upstream archives (menhir, fix on gitlab.inria.fr) get regenerated,
        # so the pinned repository's checksums stop matching live URLs. The
        # content-addressed opam.ocaml.org cache is the only reviewed fallback.
        mirror_step = _workflow_mapping(
            steps["Add the opam archive mirror"], f"jobs.{job_name}.mirror"
        )
        mirror_run = mirror_step.get("run")
        if (
            mirror_step.get("shell") != "bash"
            or not isinstance(mirror_run, str)
            or mirror_run.rstrip() != EXPECTED_ARCHIVE_MIRROR_RUN.rstrip()
        ):
            raise ContractError(
                f"workflow jobs.{job_name} must configure only the reviewed "
                "opam archive mirror"
            )
        _require_run_fragments(
            _workflow_mapping(
                steps["Require the reviewed runner and opam bootstrap"],
                f"jobs.{job_name}.bootstrap",
            ),
            f"jobs.{job_name}.bootstrap",
            (
                'test "$RUNNER_OS" = "$EXPECTED_OS"',
                'test "$RUNNER_ARCH" = "$EXPECTED_ARCH"',
                'test "$actual" = "$OPAM_VERSION"',
                "opam repository list --all --short --color=never",
                "opam repository list --all --color=never",
                'test "$repository_names" = "default"',
                "validate-repository-report",
                '--names "$repository_names"',
                '--listing "$repository_listing"',
                "dune alcotest bisect_ppx ocamlformat",
            ),
            f"{'fresh' if job_name == 'fresh-solve' else 'locked'}.bootstrap",
        )
    _require_run_fragments(
        _workflow_mapping(
            fresh_steps["Generate fresh solver evidence"],
            "jobs.fresh-solve.generate",
        ),
        "jobs.fresh-solve.generate",
        (
            "--require-checksums",
            "opam lock .",
            "installed-packages.txt",
            "validate-runtime",
        ),
        "fresh.generate",
    )
    _require_run_fragments(
        _workflow_mapping(
            fresh_steps["Compare fresh solve with reviewed evidence"],
            "jobs.fresh-solve.compare",
        ),
        "jobs.fresh-solve.compare",
        ("diff -u", "coding-adventures-my-pkg.opam.locked", "installed-packages.txt"),
        "fresh.compare",
    )
    _require_run_fragments(
        _workflow_mapping(
            locked_steps["Install the reviewed transitive lock"],
            "jobs.locked-fixtures.install",
        ),
        "jobs.locked-fixtures.install",
        ("--locked", "--require-checksums", "validate-runtime"),
        "locked.install",
    )
    _require_run_fragments(
        _workflow_mapping(
            locked_steps["Run both scaffold kinds line by line"],
            "jobs.locked-fixtures.run",
        ),
        "jobs.locked-fixtures.run",
        (
            "export OPAMLOCKED=true",
            "export OPAMREQUIRECHECKSUMS=true",
            "coding-adventures-my-pkg.opam.locked",
            "ocaml-library ocaml-program",
            "BUILD_windows",
            'read -r command || [ -n "$command" ]',
            'cmd.exe /D /S /C "$command"',
            'sh -c "$command"',
            "bisect*.coverage",
            'diff -u "$expected_receipt"',
        ),
        "locked.run",
    )

    forbidden = {
        "continue-on-error:": "continue-on-error",
        "|| true": "conditional success",
        "secrets.": "repository secret use",
        "dune-cache: true": "project dependency cache",
        "opam-pin: true": "package pinning",
    }
    for text, label in forbidden.items():
        if text in workflow_text:
            raise ContractError(f"workflow contains forbidden {label}")
    require_no_checksum_bypass(workflow_text)
    if workflow_text.count("${{ github.token }}") != 2:
        raise ContractError(
            "workflow automatic GitHub token use must be limited to the two "
            "reviewed setup inputs"
        )


def _extract_workflow_job(workflow_text: str, job_name: str) -> Mapping[str, object]:
    """Parse one top-level job without accepting the generic workflow wholesale."""

    lines = workflow_text.splitlines()
    header = f"  {job_name}:"
    try:
        start = lines.index(header)
    except ValueError as exc:
        raise ContractError(f"generic CI omits jobs.{job_name}") from exc
    end = len(lines)
    for index in range(start + 1, len(lines)):
        line = lines[index]
        if re.fullmatch(r"  [A-Za-z0-9_-]+:", line):
            end = index
            break
    fragment = "jobs:\n" + "\n".join(f"  {line}" for line in lines[start:end]) + "\n"
    document = parse_restricted_workflow_yaml(fragment)
    jobs = _workflow_mapping(document.get("jobs"), "jobs")
    return _workflow_mapping(jobs.get(job_name), f"jobs.{job_name}")


GENERIC_CI_LOCK_TEST_COMMAND = (
    "python3 -m unittest discover -s code/scripts/tests -p 'test_ocaml_toolchain_lock.py'"
)
GENERIC_CI_WINDOWS_PROBE_TEST_COMMAND = (
    "python3 -m unittest discover -s code/scripts/tests -p "
    "'test_ocaml_windows_bootstrap_probe.py'"
)
GENERIC_CI_LOCK_TEST_STEP = "Verify repo-wide metadata contracts"


def _require_generic_ci_runs_lock_tests(workflow_text: str) -> None:
    """ci.yml must keep validating itself (OCAML03 "Triggers").

    build-ocaml.yml no longer runs when ci.yml changes, so the only check of
    ci.yml's OCaml bootstrap on such a change is this test, run by ci.yml's own
    ``contracts`` job. The workflow-extracted Windows probe regression is also
    scheduled there. The metadata selector includes all workflow edits. The
    metadata step must use that selector inside an unconditional contracts
    job; ci-gate checks both the job and selected step outcomes.
    The contracts job uses YAML the restricted parser does not accept.
    """

    lines = workflow_text.splitlines()
    try:
        start = lines.index("  contracts:")
    except ValueError as exc:
        raise ContractError("generic CI omits jobs.contracts") from exc
    end = next(
        (
            index
            for index in range(start + 1, len(lines))
            if re.fullmatch(r"  [A-Za-z0-9_-]+:", lines[index])
        ),
        len(lines),
    )
    job = lines[start + 1 : end]
    steps_at = next(
        (index for index, line in enumerate(job) if line == "    steps:"), None
    )
    if steps_at is None:
        raise ContractError("generic CI jobs.contracts has no steps")
    # Scan the entire job because YAML job keys can appear after the steps.
    if any(line.startswith("    if:") for line in job):
        raise ContractError("generic CI jobs.contracts must not set a job-level if")
    if any(line.startswith("    env:") for line in job):
        raise ContractError("generic CI jobs.contracts must not set a job-level env")
    if any(line.startswith("    continue-on-error:") for line in job):
        raise ContractError("generic CI jobs.contracts must not set continue-on-error")

    step_header = f"      - name: {GENERIC_CI_LOCK_TEST_STEP}"
    try:
        step_start = job.index(step_header, steps_at)
    except ValueError as exc:
        raise ContractError(
            f"generic CI jobs.contracts omits the {GENERIC_CI_LOCK_TEST_STEP!r} step"
        ) from exc
    step_end = next(
        (
            index
            for index in range(step_start + 1, len(job))
            if job[index].startswith("      - ")
        ),
        len(job),
    )
    step = job[step_start:step_end]
    # Only the exact package-local selector may skip the test;
    # continue-on-error ignores its failure; a
    # custom shell (e.g. `bash {0}`) drops `-e`, so a failing command no longer
    # fails the step.
    selectors = [line for line in step if line.startswith("        if:")]
    if selectors != ["        if: needs.detect.outputs.contracts_required == 'true'"]:
        raise ContractError(
            f"generic CI {GENERIC_CI_LOCK_TEST_STEP!r} step must use the metadata selector"
        )
    if any(line.startswith("        continue-on-error:") for line in step):
        raise ContractError(
            f"generic CI {GENERIC_CI_LOCK_TEST_STEP!r} step must not set continue-on-error"
        )
    for key in ("shell:",):
        if any(line.startswith(f"        {key}") for line in step):
            raise ContractError(
                f"generic CI {GENERIC_CI_LOCK_TEST_STEP!r} step must not set {key[:-1]}"
            )
    for command, test_name in (
        (GENERIC_CI_LOCK_TEST_COMMAND, "test_ocaml_toolchain_lock.py"),
        (
            GENERIC_CI_WINDOWS_PROBE_TEST_COMMAND,
            "test_ocaml_windows_bootstrap_probe.py",
        ),
    ):
        if not any(line.strip() == command for line in step):
            raise ContractError(
                f"generic CI contracts step must run {test_name}"
            )


def validate_generic_ci_workflow_text(
    manifest: Mapping[str, Any], workflow_text: str
) -> None:
    """Validate the narrowly reviewed OCaml bootstrap in generic CI."""

    _require_generic_ci_runs_lock_tests(workflow_text)

    detect = _extract_workflow_job(workflow_text, "detect")
    detect_steps = _steps_by_name(detect, "detect")
    plan_step = _workflow_mapping(
        detect_steps.get("Plan build matrix"), "jobs.detect.plan-build-matrix"
    )
    plan_env = _workflow_mapping(
        plan_step.get("env"), "jobs.detect.plan-build-matrix.env"
    )
    if plan_env.get("NEEDS_OCAML") != "${{ steps.toolchains.outputs.needs_ocaml }}":
        raise ContractError("generic CI matrix planner must receive exact NEEDS_OCAML")
    plan_run = _workflow_string(
        plan_step.get("run"), "jobs.detect.plan-build-matrix.run"
    )
    # Generic CI no longer adds a macOS leg to OCaml pull requests (hosted
    # macOS runners are too scarce to gate every PR on). OCaml's macOS
    # coverage in generic CI is the daily cross-OS full build, which repeats
    # every shard on macOS and Windows; the dedicated OCaml workflows keep
    # their own exact macOS rows. Pin that daily repetition, and the per-PR
    # Windows selection, so neither can silently drop OCaml.
    required_plan_fragments = (
        "for platform in (MACOS, WINDOWS):",
        'or flag("NEEDS_OCAML")',
    )
    for fragment in required_plan_fragments:
        if fragment not in plan_run:
            raise ContractError(
                f"generic CI matrix planner omits OCaml fragment {fragment!r}"
            )
    actual_plan_digest = hashlib.sha256(plan_run.encode("utf-8")).hexdigest()
    if actual_plan_digest != GENERIC_MATRIX_PLAN_RUN_SHA256:
        raise ContractError(
            "generic CI matrix planner must equal reviewed digest "
            f"{GENERIC_MATRIX_PLAN_RUN_SHA256}, found {actual_plan_digest}"
        )

    capability_gate = _extract_workflow_job(workflow_text, "ocaml-capability-gate")
    capability_steps = _steps_by_name(capability_gate, "ocaml-capability-gate")
    capability_setup = _workflow_mapping(
        capability_steps.get("Set up reviewed OCaml compiler and repository"),
        "jobs.ocaml-capability-gate.setup-ocaml",
    )
    capability_environment = _workflow_mapping(
        capability_setup.get("env"),
        "jobs.ocaml-capability-gate.setup-ocaml.env",
    )
    if capability_environment != GIT_MAINTENANCE_ENVIRONMENT:
        raise ContractError(
            "generic CI OCaml capability setup must disable automatic Git maintenance"
        )

    build = _extract_workflow_job(workflow_text, "build")
    build_steps = _steps_by_name(build, "build")
    checkout = _workflow_mapping(build_steps.get("Checkout"), "jobs.build.checkout")
    if set(checkout) != {"name", "uses", "with"}:
        raise ContractError("generic CI checkout has unreviewed step keys")
    expected_checkout = f"actions/checkout@{manifest['actions']['checkout']}"
    if checkout.get("uses") != expected_checkout:
        raise ContractError(f"generic CI checkout must use {expected_checkout}")
    checkout_inputs = _workflow_mapping(
        checkout.get("with"), "jobs.build.checkout.with"
    )
    if checkout_inputs != GENERIC_BUILD_CHECKOUT_INPUTS:
        raise ContractError(
            "generic CI checkout must use shallow history without persisting credentials"
        )

    setup = _workflow_mapping(
        build_steps.get("Set up reviewed OCaml compiler and repository"),
        "jobs.build.setup-ocaml",
    )
    expected_guard = (
        "needs.detect.outputs.needs_ocaml == 'true' && "
        "(matrix.sharded != true || contains(matrix.languages, 'ocaml'))"
    )
    expected_setup = {
        "name": "Set up reviewed OCaml compiler and repository",
        "id": "setup-ocaml",
        "if": expected_guard,
        "uses": f"ocaml/setup-ocaml@{manifest['actions']['setup_ocaml']}",
        "env": GIT_MAINTENANCE_ENVIRONMENT,
        "with": {
            "ocaml-compiler": (
                f"ocaml-base-compiler.{manifest['direct_versions']['ocaml']}"
            ),
            "opam-repositories": (
                "default: git+https://github.com/ocaml/opam-repository.git"
                f"#{manifest['opam_repository_commit']}"
            ),
            "opam-pin": "false",
            "dune-cache": "false",
            "cache-prefix": (
                "ocaml03-${{ github.sha }}-${{ github.run_id }}-"
                "${{ github.run_attempt }}-build-${{ matrix.label }}"
            ),
            "windows-compiler": "mingw",
            "windows-environment": "cygwin",
            "github-token": "${{ github.token }}",
        },
    }
    if setup != expected_setup:
        raise ContractError("generic CI OCaml setup must equal the reviewed identity")

    bootstrap = _workflow_mapping(
        build_steps.get("Require reviewed OCaml bootstrap"),
        "jobs.build.require-ocaml-bootstrap",
    )
    if set(bootstrap) != {"name", "if", "shell", "run"}:
        raise ContractError("generic CI OCaml bootstrap has unreviewed step keys")
    if (
        bootstrap.get("if") != "steps.setup-ocaml.outcome == 'success'"
        or bootstrap.get("shell") != "bash"
    ):
        raise ContractError("generic CI OCaml bootstrap guard or shell drifted")
    bootstrap_run = _workflow_string(
        bootstrap.get("run"), "jobs.build.require-ocaml-bootstrap.run"
    )
    required_bootstrap_fragments = (
        "set -euo pipefail",
        "opam exec -- bash -s <<'OCAML_MINGW_PROBE'",
        "command -v x86_64-w64-mingw32-gcc",
        "command -v x86_64-w64-mingw32-ar",
        "cmd.exe /c where x86_64-w64-mingw32-gcc",
        'test "$(x86_64-w64-mingw32-gcc -dumpmachine)" = "x86_64-w64-mingw32"',
        "trap 'rm -rf -- \"$tmpdir\"' EXIT",
        "x86_64-w64-mingw32-gcc -c \"$tmpdir/probe.c\" -o \"$tmpdir/probe.o\"",
        "x86_64-w64-mingw32-ar rcs \"$tmpdir/libprobe.a\" \"$tmpdir/probe.o\"",
        f'test "$(opam --version)" = "{manifest["direct_versions"]["opam"]}"',
        f'test "$(opam exec -- ocamlc -version | tr -d \'\\r\')" = "{manifest["direct_versions"]["ocaml"]}"',
        "opam repository list --all --short --color=never",
        "opam repository list --all --color=never",
        "validate-repository-report \\",
        'test "$repository_names" = "default"',
        "export OPAMREQUIRECHECKSUMS=true",
        f"dune.{manifest['direct_versions']['dune']}",
        f"alcotest.{manifest['direct_versions']['alcotest']}",
        f"bisect_ppx.{manifest['direct_versions']['bisect_ppx']}",
        f"ocamlformat.{manifest['direct_versions']['ocamlformat']}",
        "--yes --require-checksums",
        "validate-runtime",
        "printf 'OPAMREQUIRECHECKSUMS=true\\n' >> \"$GITHUB_ENV\"",
    )
    for fragment in required_bootstrap_fragments:
        if fragment not in bootstrap_run:
            raise ContractError(
                f"generic CI OCaml bootstrap omits required fragment {fragment!r}"
            )
    actual_bootstrap_digest = hashlib.sha256(bootstrap_run.encode("utf-8")).hexdigest()
    if actual_bootstrap_digest != GENERIC_BOOTSTRAP_RUN_SHA256:
        raise ContractError(
            "generic CI OCaml bootstrap must equal reviewed digest "
            f"{GENERIC_BOOTSTRAP_RUN_SHA256}, found {actual_bootstrap_digest}"
        )
    for forbidden in (
        "continue-on-error:",
        "|| true",
        "opam-pin: true",
        "dune-cache: true",
    ):
        if forbidden in bootstrap_run:
            raise ContractError(
                f"generic CI OCaml bootstrap contains forbidden {forbidden!r}"
            )

    incremental = _workflow_mapping(
        build_steps.get("Build and test affected packages"),
        "jobs.build.incremental",
    )
    incremental_if = _workflow_string(
        incremental.get("if"), "jobs.build.incremental.if"
    )
    if "needs.detect.outputs.needs_ocaml == 'true'" not in incremental_if:
        raise ContractError("generic Windows build must be eligible for OCaml")
    full = _workflow_mapping(
        build_steps.get("Full build on main merge"), "jobs.build.full"
    )
    incremental_run = _workflow_string(
        incremental.get("run"), "jobs.build.incremental.run"
    )
    full_run = _workflow_string(full.get("run"), "jobs.build.full.run")
    # OCaml builds share one opam switch, so they must not run concurrently.
    # That used to be enforced here as `-jobs 1` for the whole invocation
    # whenever an OCaml switch was active, which serialized every other
    # package on the runner too: five main shards ran ~1,000 packages on one
    # worker and three of them hit the 150-minute ceiling (#17631). The
    # executor now owns the lock (validate_executor_opam_lock), so the
    # workflow must invoke the build tool WITHOUT a worker override -- a
    # `-jobs` here would quietly bring the whole-shard serialization back.
    for label, run, invocation in (
        ("incremental", incremental_run, "$BT \\\n  -root ."),
        ("full", full_run, "$BT -root ."),
    ):
        if invocation not in run:
            raise ContractError(f"generic CI {label} build must invoke the build tool")
        if re.search(r"(^|\s)-jobs(\s|=|$)", run) or "job_flags" in run:
            raise ContractError(
                f"generic CI {label} build must not override build-tool workers; "
                "OCaml is serialized by the executor's global:opam-switch lock"
            )


EXECUTOR_RELATIVE_PATH = Path("code/programs/go/build-tool/internal/executor/executor.go")
OPAM_LOCK_DECLARATION = 'const OpamSwitchLockKey = "global:opam-switch"'
OPAM_LOCK_GUARD = re.compile(
    r'if pkg\.Language == "ocaml" \|\| opamCommandRe\.MatchString\(command\) \{'
    r"[^}]*keys\[OpamSwitchLockKey\] = true",
    re.DOTALL,
)


def validate_executor_opam_lock_text(source: str) -> None:
    """Require the Go executor to serialize every OCaml build on one lock.

    This is the guarantee CI's old `-jobs 1` provided, moved to where it can
    be scoped: the executor takes `global:opam-switch` for every OCaml
    package and every BUILD that runs opam, and nothing else waits on it.
    """

    if OPAM_LOCK_DECLARATION not in source:
        raise ContractError("build-tool executor must declare the global:opam-switch lock")
    if not OPAM_LOCK_GUARD.search(source):
        raise ContractError(
            "build-tool executor must take the opam-switch lock for every OCaml package"
        )


def validate_executor_opam_lock(repo_root: Path) -> None:
    path = repo_root / EXECUTOR_RELATIVE_PATH
    _require_regular_file(path, "build-tool executor", boundary=repo_root)
    try:
        source = path.read_text(encoding="utf-8")
    except (OSError, UnicodeError) as exc:
        raise ContractError(f"cannot read executor {path}: {exc}") from exc
    validate_executor_opam_lock_text(source)


def validate_repository(
    repo_root: Path, *, check_workflow: bool = True
) -> dict[str, Any]:
    """Validate all checked OCAML03 evidence without network access."""

    manifest = load_manifest(repo_root)
    fixture_root = repo_root / FIXTURE_ROOT_RELATIVE_PATH
    library_input = (
        repo_root
        / SCAFFOLD_ROOT_RELATIVE_PATH
        / "ocaml-library/coding-adventures-my-pkg.opam"
    )
    program_input = (
        repo_root
        / SCAFFOLD_ROOT_RELATIVE_PATH
        / "ocaml-program/coding-adventures-my-pkg.opam"
    )
    _require_regular_file(library_input, "library fixture input", boundary=repo_root)
    _require_regular_file(program_input, "program fixture input", boundary=repo_root)
    if library_input.read_bytes() != program_input.read_bytes():
        raise ContractError("library and program fixture opam inputs differ")
    _verify_digest(
        library_input,
        manifest["fixture_input_sha256"],
        "fixture input",
    )

    for target_name, target in manifest["targets"].items():
        lock_path = fixture_root / PurePosixPath(target["lock_file"])
        receipt_path = fixture_root / PurePosixPath(target["receipt_file"])
        _require_regular_file(lock_path, f"{target_name} lock", boundary=repo_root)
        _require_regular_file(
            receipt_path, f"{target_name} receipt", boundary=repo_root
        )
        _verify_digest(lock_path, target["lock_sha256"], f"{target_name} lock")
        _verify_digest(
            receipt_path,
            target["receipt_sha256"],
            f"{target_name} receipt",
        )
        _verify_lock_direct_versions(
            lock_path, manifest["direct_versions"], target_name
        )

    _validate_scaffold_build_files(repo_root)
    _validate_local_package_pins(repo_root)

    if check_workflow:
        workflow_path = repo_root / WORKFLOW_RELATIVE_PATH
        _require_regular_file(workflow_path, "OCaml workflow", boundary=repo_root)
        try:
            workflow_text = workflow_path.read_text(encoding="utf-8")
        except (OSError, UnicodeError) as exc:
            raise ContractError(f"cannot read workflow {workflow_path}: {exc}") from exc
        validate_workflow_text(manifest, workflow_text)
        generic_workflow_path = repo_root / GENERIC_WORKFLOW_RELATIVE_PATH
        _require_regular_file(
            generic_workflow_path, "generic CI workflow", boundary=repo_root
        )
        try:
            generic_workflow_text = generic_workflow_path.read_text(encoding="utf-8")
        except (OSError, UnicodeError) as exc:
            raise ContractError(
                f"cannot read workflow {generic_workflow_path}: {exc}"
            ) from exc
        validate_generic_ci_workflow_text(manifest, generic_workflow_text)
        validate_executor_opam_lock(repo_root)
    return manifest


def validate_tool_version_outputs(
    manifest: Mapping[str, Any], outputs: Mapping[str, str]
) -> None:
    """Require each runtime probe output to equal its exact reviewed version."""

    expected_names = set(manifest["direct_versions"])
    if set(outputs) != expected_names:
        raise ContractError(
            "tool output keys must equal "
            f"{sorted(expected_names)}, found {sorted(outputs)}"
        )
    for name, expected in manifest["direct_versions"].items():
        value = outputs[name].strip()
        if value != expected:
            raise ContractError(
                f"{name} must report exact version {expected}, found {value!r}"
            )


def validate_repository_report(
    manifest: Mapping[str, Any], names: str, listing: str
) -> None:
    """Validate opam's color-disabled configured-repository report."""

    if names.splitlines() != ["default"]:
        raise ContractError("opam must report exactly the default repository")
    expected_source = (
        "git+https://github.com/ocaml/opam-repository.git"
        f"#{manifest['opam_repository_commit']}"
    )
    default_rows = [
        fields
        for line in listing.splitlines()
        if (fields := line.split()) and fields[0] == "default"
    ]
    if (
        len(default_rows) != 1
        or len(default_rows[0]) < 2
        or default_rows[0][1] != expected_source
        or listing.count(expected_source) != 1
    ):
        raise ContractError(
            "opam default repository must equal the reviewed commit-qualified source"
        )


RUNTIME_COMMANDS: Mapping[str, Sequence[str]] = {
    "opam": ("opam", "--version"),
    "ocaml": ("opam", "exec", "--", "ocamlc", "-version"),
    "dune": ("opam", "exec", "--", "dune", "--version"),
    "alcotest": (
        "opam",
        "list",
        "--installed",
        "--short",
        "--color=never",
        "--columns=version",
        "alcotest",
    ),
    "bisect_ppx": (
        "opam",
        "list",
        "--installed",
        "--short",
        "--color=never",
        "--columns=version",
        "bisect_ppx",
    ),
    "ocamlformat": (
        "opam",
        "list",
        "--installed",
        "--short",
        "--color=never",
        "--columns=version",
        "ocamlformat",
    ),
}


def validate_runtime(manifest: Mapping[str, Any]) -> None:
    """Run the closed read-only version probes for the current switch."""

    outputs: dict[str, str] = {}
    for name, command in RUNTIME_COMMANDS.items():
        # Every command is a fixed tuple from RUNTIME_COMMANDS.
        completed = subprocess.run(  # nosec B603
            list(command),
            check=True,
            shell=False,
            text=True,
            capture_output=True,
        )
        outputs[name] = completed.stdout
    validate_tool_version_outputs(manifest, outputs)


def _repo_root_from_script() -> Path:
    return Path(__file__).resolve().parents[2]


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="command", required=True)
    validate_parser = subparsers.add_parser(
        "validate-repository", help="validate checked evidence offline"
    )
    validate_parser.add_argument(
        "--repo-root", type=Path, default=_repo_root_from_script()
    )
    runtime_parser = subparsers.add_parser(
        "validate-runtime", help="validate exact tools in the current switch"
    )
    runtime_parser.add_argument(
        "--repo-root", type=Path, default=_repo_root_from_script()
    )
    report_parser = subparsers.add_parser(
        "validate-repository-report",
        help="validate opam's configured-repository report",
    )
    report_parser.add_argument(
        "--repo-root", type=Path, default=_repo_root_from_script()
    )
    report_parser.add_argument("--names", required=True)
    report_parser.add_argument("--listing", required=True)
    args = parser.parse_args(argv)

    try:
        if args.command == "validate-repository":
            validate_repository(args.repo_root.resolve())
        elif args.command == "validate-runtime":
            manifest = load_manifest(args.repo_root.resolve())
            validate_runtime(manifest)
        else:
            manifest = load_manifest(args.repo_root.resolve())
            validate_repository_report(manifest, args.names, args.listing)
    except (ContractError, OSError, subprocess.CalledProcessError) as exc:
        print(f"OCAML03 validation failed: {exc}", file=sys.stderr)
        return 1
    print(f"OCAML03 {args.command} passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
