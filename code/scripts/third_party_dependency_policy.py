#!/usr/bin/env python3
"""Enforce the repository's monotone third-party dependency inventory.

The gate blocks what *ships* to customers (B06, "What the gate blocks: only
what ships").  A third-party name is exempt only when **every** declaration of
it is positively recognised as test scope::

    declared in            test scope?   allowlist needed?
    ---------------------  -----------   -----------------
    a test table only      yes           no (record file)
    a shipping table only  no            yes
    both                   no            yes
    a syntax we don't know no            yes
"""

from __future__ import annotations

import argparse
import bisect
import json
import os
import posixpath
import re
import shlex
import subprocess
import sys
import unicodedata
from collections.abc import Iterable, Mapping
from pathlib import Path, PurePosixPath
from typing import Any

import tomllib

# The underscore spellings are deprecated but Cargo still reads them, so a gate
# that did not would let a runtime edge through under the old name.
DEPENDENCY_TABLES = (
    "dependencies",
    "dev-dependencies",
    "dev_dependencies",
    "build-dependencies",
    "build_dependencies",
)
CARGO_TEST_TABLES = frozenset({"dev-dependencies", "dev_dependencies"})
NPM_DEPENDENCY_TABLES = (
    "dependencies",
    "devDependencies",
    "peerDependencies",
    "optionalDependencies",
)
DEFAULT_ALLOWLISTS = {
    "cargo": Path("code/specs/data/third-party-dependencies/rust-allowlist.json"),
    "npm": Path("code/specs/data/third-party-dependencies/npm-allowlist.json"),
    "npm-tools": Path(
        "code/specs/data/third-party-dependencies/npm-tool-allowlist.json"
    ),
    "python": Path("code/specs/data/third-party-dependencies/python-allowlist.json"),
    "python-tools": Path(
        "code/specs/data/third-party-dependencies/python-tool-allowlist.json"
    ),
    "ruby": Path("code/specs/data/third-party-dependencies/ruby-allowlist.json"),
    "go": Path("code/specs/data/third-party-dependencies/go-allowlist.json"),
    "go-tools": Path("code/specs/data/third-party-dependencies/go-tool-allowlist.json"),
    "elixir": Path("code/specs/data/third-party-dependencies/elixir-allowlist.json"),
    "elixir-tools": Path(
        "code/specs/data/third-party-dependencies/elixir-tool-allowlist.json"
    ),
    "maven": Path("code/specs/data/third-party-dependencies/maven-allowlist.json"),
}
PYTHON_NAME = re.compile(
    r"([A-Za-z0-9](?:[A-Za-z0-9._-]*[A-Za-z0-9])?)"
    r"(?=\s*(?:\[|@|[<>=!~;(]|$))"
)
EXACT_NPM_VERSION = re.compile(
    r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\Z"
)
RUBY_GEM_NAME = r"[A-Za-z0-9](?:[A-Za-z0-9._-]*[A-Za-z0-9])?"
RUBY_GEM_DECLARATION = re.compile(
    rf"^\s*gem\s+(?P<quote>['\"])(?P<name>{RUBY_GEM_NAME})(?P=quote)(?P<tail>.*)$"
)
RUBY_DEPENDENCY_DECLARATION = re.compile(
    rf"^\s*(?:[A-Za-z_]\w*\.)?add_(?:runtime_|development_)?dependency\s+"
    rf"(?P<quote>['\"])(?P<name>{RUBY_GEM_NAME})(?P=quote)(?P<tail>.*)$"
)
RUBY_GEMSPEC_NAME = re.compile(
    rf"^\s*(?:[A-Za-z_]\w*\.)?name\s*=\s*"
    rf"(?P<quote>['\"])(?P<name>{RUBY_GEM_NAME})(?P=quote)\s*(?:#.*)?$"
)
RUBY_PATH_OPTION = re.compile(
    r"\bpath\s*:\s*(?P<quote>['\"])(?P<path>[^'\"]+)(?P=quote)"
)
GO_TOOL_COMMAND_START = re.compile(
    r"(?:^|[;&|()]|[ \t-]run:[ \t]|=[ \t]*[\"'])[ \t]*(?:-[ \t]+)?"
    r"(?:(?:if|then|do|sudo|command|exec|time|env)[ \t]+|![ \t]*)*"
    r"(?:[A-Za-z_][A-Za-z0-9_]*=[^ \t]+[ \t]+)*"
    r"(?:[A-Za-z0-9_.\\/-]+[\\/])?go[ \t]+(?P<action>install|get|run)\b"
)
MIX_APP_DECLARATION = re.compile(r"\bapp\s*:\s*:(?P<name>[A-Za-z_]\w*)")
MIX_DEPENDENCY_DECLARATION = re.compile(
    r"\{\s*:(?P<name>[A-Za-z_]\w*)\s*,(?P<body>.*?)\}", re.DOTALL
)
MIX_PATH_OPTION = re.compile(
    r"\bpath\s*:\s*(?P<quote>['\"])(?P<path>[^'\"]+)(?P=quote)"
)
MIX_TOOL_COMMAND_START = re.compile(
    r"(?:^|[;&|()]|[ \t-]run:[ \t]|=[ \t]*[\"'])[ \t]*(?:-[ \t]+)?"
    r"(?:(?:if|then|do|sudo|command|exec|time|env)[ \t]+|![ \t]*)*"
    r"(?:[A-Za-z_][A-Za-z0-9_]*=[^ \t]+[ \t]+)*"
    r"(?:[A-Za-z0-9_.\\/-]+[\\/])?mix[ \t]+"
    r"(?P<action>archive\.install|escript\.install|local\.hex|local\.rebar)\b"
)
AUTOMATION_TOOL_SOURCE_PATHS = (
    ":(glob).github/**/*.yml",
    ":(glob).github/**/*.yaml",
    ":(glob)**/BUILD",
    ":(glob)**/BUILD_*",
    ":(glob)**/*.sh",
    ":(glob)**/*.bash",
    ":(glob)**/*.zsh",
    ":(glob)**/*.ps1",
    ":(glob)**/*.bat",
    ":(glob)**/*.cmd",
    ":(glob)**/Makefile",
    ":(glob)**/*.mk",
    ":(glob)**/Dockerfile",
    ":(glob)**/Dockerfile.*",
)
NPM_COMMAND_START = re.compile(
    r"(?:^|[;&|()]|[ \t-]run:[ \t]|=[ \t]*[\"'])[ \t]*(?:-[ \t]+)?"
    r"(?:(?:if|then|do|sudo|command|exec|time|env)[ \t]+|![ \t]*)*"
    r"(?:[A-Za-z_][A-Za-z0-9_]*=[^ \t]+[ \t]+)*"
    r"(?P<command>npx|npm)\b"
)
PYTHON_TOOL_COMMAND_START = re.compile(
    r"(?:^|[;&|()]|[ \t-]run:[ \t]|=[ \t]*[\"'])[ \t]*(?:-[ \t]+)?"
    r"(?:(?:if|then|do|sudo|command|exec|time|env)[ \t]+|![ \t]*)*"
    r"(?:[A-Za-z_][A-Za-z0-9_]*=[^ \t]+[ \t]+)*"
    r"(?:"
    r"(?:(?:[A-Za-z0-9_.\\/-]+[\\/])?(?:python3?|py))[ \t]+-m[ \t]+pip"
    r"[ \t]+(?P<module_pip>install)"
    r"|(?:(?:[A-Za-z0-9_.\\/-]+[\\/])?pip3?)[ \t]+(?P<pip>install)"
    r"|uv[ \t]+pip[ \t]+(?P<uv_pip>install)"
    r"|uv[ \t]+tool[ \t]+(?P<uv_tool>install|run)"
    r"|(?P<uvx>uvx)"
    r"|pipx[ \t]+(?P<pipx>install|run)"
    r")\b"
)
SHELL_SEPARATOR = re.compile(r"[ \t]*(?:&&|\|\||[;|()]|\n)")
SHELL_REDIRECTION = re.compile(r"^(?:\d*>>?|\d*<<?)")
NPM_OPTIONS_WITH_VALUES = {
    "--cache",
    "--call",
    "--include",
    "--install-strategy",
    "--loglevel",
    "--omit",
    "--prefix",
    "--registry",
    "--tag",
    "--userconfig",
    "--workspace",
    "-c",
    "-w",
}
NPX_PACKAGE_OPTIONS = {"--package", "-p"}
PYTHON_INSTALL_OPTIONS_WITH_VALUES = {
    "--abi",
    "--cache-dir",
    "--cert",
    "--client-cert",
    "--constraint",
    "--extra-index-url",
    "--find-links",
    "--implementation",
    "--index-url",
    "--platform",
    "--prefix",
    "--proxy",
    "--python",
    "--python-version",
    "--retries",
    "--root",
    "--src",
    "--target",
    "--timeout",
    "--trusted-host",
    "-c",
    "-f",
    "-t",
}
PYTHON_REQUIREMENT_FILE_OPTIONS = {"--requirement", "-r"}
PYTHON_EDITABLE_OPTIONS = {"--editable", "-e"}
PYTHON_RUNNER_OPTIONS_WITH_VALUES = {
    "--index-url",
    "--python",
    "--python-platform",
    "--python-version",
}
PYTHON_RUNNER_PACKAGE_OPTIONS = {"--from", "--spec", "--with"}
GO_OPTIONS_WITH_VALUES = {
    "-C",
    "-coverpkg",
    "-exec",
    "-mod",
    "-modfile",
    "-overlay",
    "-p",
    "-pkgdir",
    "-tags",
    "-toolexec",
}


class PolicyError(ValueError):
    """Raised when an inventory or allowlist violates the policy contract."""


class ScopeLedger:
    """What the inventory builders learned about each declaration's scope.

    The builders fill it in the same loop that fills the inventory, so the two
    can never disagree about which declarations exist.  A name is exempt only
    if something positively said "test" and nothing said otherwise; a name the
    ledger never heard of stays gated.
    """

    def __init__(self) -> None:
        self.gated: set[str] = set()
        self.tested: set[str] = set()
        # npm only: the strings source code may import a name by, and the
        # manifests that declare it in test scope.
        self.spellings: dict[str, set[str]] = {}
        self.declarers: dict[str, set[Path]] = {}

    def note(self, name: str, *, test_scope: bool) -> None:
        (self.tested if test_scope else self.gated).add(name)

    def test_only(self) -> set[str]:
        return self.tested - self.gated


def unique_json_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    """Build a JSON object while rejecting ambiguous duplicate keys."""

    document: dict[str, Any] = {}
    for key, value in pairs:
        if key in document:
            raise PolicyError(f"duplicate JSON key {key!r}")
        document[key] = value
    return document


def git_cargo_manifests(root: Path) -> list[Path]:
    """Return every tracked Cargo manifest, excluding generated files."""

    result = subprocess.run(
        ["git", "ls-files", "-z", "--", ":(glob)**/Cargo.toml"],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return sorted(
        root / raw_path.decode("utf-8", errors="surrogateescape")
        for raw_path in result.stdout.split(b"\0")
        if raw_path
    )


def git_npm_manifests(root: Path) -> list[Path]:
    """Return every tracked npm manifest, excluding generated files."""

    result = subprocess.run(
        ["git", "ls-files", "-z", "--", ":(glob)**/package.json"],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return sorted(
        root / raw_path.decode("utf-8", errors="surrogateescape")
        for raw_path in result.stdout.split(b"\0")
        if raw_path
    )


def git_npm_lockfiles(root: Path) -> set[Path]:
    """Return tracked npm lockfiles, including absent sparse-checkout paths."""

    result = subprocess.run(
        ["git", "ls-files", "-z", "--", ":(glob)**/package-lock.json"],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return {
        root / raw_path.decode("utf-8", errors="surrogateescape")
        for raw_path in result.stdout.split(b"\0")
        if raw_path
    }


def git_npm_shrinkwraps(root: Path) -> set[Path]:
    """Return tracked npm shrinkwraps, including absent sparse-checkout paths."""

    result = subprocess.run(
        ["git", "ls-files", "-z", "--", ":(glob)**/npm-shrinkwrap.json"],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return {
        root / raw_path.decode("utf-8", errors="surrogateescape")
        for raw_path in result.stdout.split(b"\0")
        if raw_path
    }


def git_npm_index_entries(root: Path) -> dict[Path, set[tuple[bytes, bytes]]]:
    """Read index mode/stage pairs for npm manifests and locks in one call."""

    result = subprocess.run(
        [
            "git",
            "ls-files",
            "--stage",
            "-z",
            "--",
            ":(glob)**/package.json",
            ":(glob)**/package-lock.json",
            ":(glob)**/npm-shrinkwrap.json",
        ],
        cwd=root,
        check=True,
        capture_output=True,
    )
    entries: dict[Path, set[tuple[bytes, bytes]]] = {}
    for record in result.stdout.split(b"\0"):
        if not record:
            continue
        header, separator, indexed_path = record.partition(b"\t")
        if separator:
            fields = header.split()
            if len(fields) != 3:
                continue
            path = root / indexed_path.decode("utf-8", errors="surrogateescape")
            mode, _, stage = fields
            entries.setdefault(path, set()).add((mode, stage))
    return entries


def git_index_regular_stage0(
    index_entries: Mapping[Path, set[tuple[bytes, bytes]]], path: Path
) -> bool:
    """Require exactly one regular stage-0 entry, rejecting merge conflicts."""

    return index_entries.get(path) in (
        {(b"100644", b"0")},
        {(b"100755", b"0")},
    )


def is_regular_repository_path(path: Path, repository_root: Path) -> bool:
    """Check a materialized file is regular and resolves within the checkout."""

    if path.is_symlink():
        return False
    try:
        path.resolve().relative_to(repository_root.resolve())
    except (OSError, ValueError):
        return False
    return not path.exists() or path.is_file()


def git_python_manifests(root: Path) -> list[Path]:
    """Return every tracked Python project manifest."""

    result = subprocess.run(
        ["git", "ls-files", "-z", "--", ":(glob)**/pyproject.toml"],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return sorted(
        root / raw_path.decode("utf-8", errors="surrogateescape")
        for raw_path in result.stdout.split(b"\0")
        if raw_path
    )


def git_ruby_manifests(root: Path) -> list[Path]:
    """Return every tracked Ruby Gemfile and gemspec."""

    result = subprocess.run(
        [
            "git",
            "ls-files",
            "-z",
            "--",
            ":(glob)**/Gemfile",
            ":(glob)**/Gemfile.*",
            ":(glob)**/*.gemspec",
        ],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return sorted(
        root / raw_path.decode("utf-8", errors="surrogateescape")
        for raw_path in result.stdout.split(b"\0")
        if raw_path and not raw_path.endswith(b".lock")
    )


def git_go_manifests(root: Path) -> list[Path]:
    """Return every tracked Go module manifest."""

    result = subprocess.run(
        ["git", "ls-files", "-z", "--", ":(glob)**/go.mod"],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return sorted(
        root / raw_path.decode("utf-8", errors="surrogateescape")
        for raw_path in result.stdout.split(b"\0")
        if raw_path
    )


def git_elixir_manifests(root: Path) -> list[Path]:
    """Return every tracked Elixir Mix manifest."""

    result = subprocess.run(
        ["git", "ls-files", "-z", "--", ":(glob)**/mix.exs"],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return sorted(
        root / raw_path.decode("utf-8", errors="surrogateescape")
        for raw_path in result.stdout.split(b"\0")
        if raw_path
    )


def git_npm_tool_sources(root: Path) -> list[Path]:
    """Return tracked automation files that can acquire npm tools."""

    result = subprocess.run(
        ["git", "ls-files", "-z", "--", *AUTOMATION_TOOL_SOURCE_PATHS],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return sorted(
        root / raw_path.decode("utf-8", errors="surrogateescape")
        for raw_path in result.stdout.split(b"\0")
        if raw_path
    )


def git_python_tool_sources(root: Path) -> list[Path]:
    """Return tracked automation files that can acquire Python tools."""

    return git_npm_tool_sources(root)


def git_go_tool_sources(root: Path) -> list[Path]:
    """Return tracked automation and go:generate sources."""

    result = subprocess.run(
        [
            "git",
            "ls-files",
            "-z",
            "--",
            *AUTOMATION_TOOL_SOURCE_PATHS,
            ":(glob)**/*.go",
        ],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return sorted(
        root / raw_path.decode("utf-8", errors="surrogateescape")
        for raw_path in result.stdout.split(b"\0")
        if raw_path
    )


def git_elixir_tool_sources(root: Path) -> list[Path]:
    """Return tracked automation files that can acquire Mix tools."""

    return git_npm_tool_sources(root)


def tracked_text_document(path: Path, repository_root: Path) -> str:
    """Read tracked text from disk or, in a sparse checkout, Git's index."""

    return tracked_text_documents([path], repository_root)[path]


def tracked_text_documents(
    paths: Iterable[Path], repository_root: Path
) -> dict[Path, str]:
    """Batch-read tracked text, including files absent from sparse checkouts."""

    documents: dict[Path, str] = {}
    missing: list[Path] = []
    try:
        for path in paths:
            if path.is_file():
                documents[path] = path.read_text(encoding="utf-8")
            else:
                missing.append(path)
        if not missing:
            return documents
        queries = "".join(
            f":{path.relative_to(repository_root).as_posix()}\n" for path in missing
        ).encode()
        result = subprocess.run(
            ["git", "cat-file", "--batch"],
            cwd=repository_root,
            check=True,
            input=queries,
            capture_output=True,
        )
        output = result.stdout
        offset = 0
        for path in missing:
            header_end = output.find(b"\n", offset)
            if header_end == -1:
                raise PolicyError(f"cannot read {path}: truncated Git object header")
            header = output[offset:header_end].split()
            if len(header) != 3 or header[1] != b"blob":
                raise PolicyError(f"cannot read {path}: invalid Git object header")
            size = int(header[2])
            start = header_end + 1
            end = start + size
            if end >= len(output) or output[end : end + 1] != b"\n":
                raise PolicyError(f"cannot read {path}: truncated Git object")
            documents[path] = output[start:end].decode("utf-8")
            offset = end + 1
        return documents
    except (OSError, UnicodeDecodeError, subprocess.CalledProcessError) as error:
        raise PolicyError(f"cannot batch-read tracked text: {error}") from error


def parse_json_manifest_text(text: str, path: Path) -> Mapping[str, Any]:
    """Parse one package manifest while rejecting duplicate keys."""

    try:
        document = json.loads(text, object_pairs_hook=unique_json_object)
    except json.JSONDecodeError as error:
        raise PolicyError(f"cannot parse {path}: {error}") from error
    if not isinstance(document, Mapping):
        raise PolicyError(f"cannot parse {path}: top level must be a JSON object")
    return document


def json_manifest_document(path: Path, repository_root: Path) -> Mapping[str, Any]:
    """Read a JSON manifest from disk or, in a sparse checkout, Git's index."""

    try:
        if path.is_file():
            text = path.read_text(encoding="utf-8")
        else:
            relative_path = path.relative_to(repository_root).as_posix()
            result = subprocess.run(
                ["git", "show", f":{relative_path}"],
                cwd=repository_root,
                check=True,
                capture_output=True,
            )
            text = result.stdout.decode("utf-8")
    except (
        OSError,
        UnicodeDecodeError,
        subprocess.CalledProcessError,
    ) as error:
        raise PolicyError(f"cannot parse {path}: {error}") from error
    return parse_json_manifest_text(text, path)


def npm_alias_target(specifier: str) -> str | None:
    """Return the package targeted by an npm: alias, if present."""

    if not specifier.startswith("npm:"):
        return None
    target = specifier.removeprefix("npm:")
    separator = target.find("@", 1 if target.startswith("@") else 0)
    package = target if separator == -1 else target[:separator]
    if not package:
        raise PolicyError(f"invalid npm alias specifier {specifier!r}")
    return package


def npm_package_name(specifier: str) -> str | None:
    """Normalize an npm install specifier to its exact package name."""

    alias_marker = specifier.find("@npm:", 1)
    if alias_marker != -1:
        specifier = specifier[alias_marker + 1 :]
    if specifier.startswith("npm:"):
        return npm_alias_target(specifier)
    if (
        not specifier
        or specifier in {"(", ")", "{", "}"}
        or ">" in specifier
        or "<" in specifier
        or specifier.startswith((".", "/", "file:"))
    ):
        return None
    if specifier.startswith(
        ("git+", "git:", "http:", "https:", "github:", "gitlab:", "bitbucket:")
    ):
        raise PolicyError(
            f"remote npm tool specifier {specifier!r} must use a package name"
        )
    if specifier.startswith("@"):
        separator = specifier.find("@", 1)
        package = specifier if separator == -1 else specifier[:separator]
    else:
        package = specifier.split("@", 1)[0]
    if not package or (package.startswith("@") and "/" not in package):
        raise PolicyError(f"invalid npm package specifier {specifier!r}")
    return package


def command_arguments(command: str, end: int) -> list[str]:
    """Tokenize one tool command up to the next shell command separator."""

    remainder = command[end:]
    separator = SHELL_SEPARATOR.search(remainder)
    if separator is not None:
        remainder = remainder[: separator.start()]
    remainder = remainder.strip()
    try:
        return shlex.split(remainder, comments=True, posix=True)
    except ValueError as error:
        if remainder.endswith(("'", '"')):
            try:
                return shlex.split(remainder[:-1], comments=True, posix=True)
            except ValueError:
                pass
        raise PolicyError(f"cannot parse tool command: {error}") from error


def npx_package_names(arguments: list[str]) -> set[str]:
    """Return packages acquired by npx or npm exec arguments."""

    explicit: set[str] = set()
    command_name: str | None = None
    index = 0
    while index < len(arguments):
        argument = arguments[index]
        if argument == "--":
            index += 1
            if index < len(arguments):
                command_name = arguments[index]
            break
        if argument in NPX_PACKAGE_OPTIONS:
            index += 1
            if index >= len(arguments):
                raise PolicyError(f"{argument} requires an npm package")
            name = npm_package_name(arguments[index])
            if name is not None:
                explicit.add(name)
        elif any(argument.startswith(f"{option}=") for option in NPX_PACKAGE_OPTIONS):
            name = npm_package_name(argument.split("=", 1)[1])
            if name is not None:
                explicit.add(name)
        elif argument in NPM_OPTIONS_WITH_VALUES:
            index += 1
            if index >= len(arguments):
                raise PolicyError(f"{argument} requires a value")
        elif argument.startswith("-"):
            pass
        else:
            command_name = argument
            break
        index += 1
    if explicit:
        return explicit
    name = npm_package_name(command_name or "")
    return {name} if name is not None else set()


def npm_install_package_names(arguments: list[str]) -> set[str]:
    """Return explicit package names from npm install/i/add arguments."""

    names: set[str] = set()
    index = 0
    while index < len(arguments):
        argument = arguments[index]
        if argument in NPM_OPTIONS_WITH_VALUES:
            index += 1
            if index >= len(arguments):
                raise PolicyError(f"{argument} requires a value")
        elif argument.startswith("-"):
            pass
        else:
            name = npm_package_name(argument)
            if name is not None:
                names.add(name)
        index += 1
    return names


def npm_tool_names(command: str) -> set[str]:
    """Return npm package names acquired by executable command positions."""

    names: set[str] = set()
    normalized = command.replace("\\\n", " ")
    for line in normalized.splitlines():
        if line.lstrip().startswith("#"):
            continue
        for match in NPM_COMMAND_START.finditer(line):
            executable = match.group("command")
            arguments = command_arguments(line, match.end())
            if executable == "npx":
                names.update(npx_package_names(arguments))
                continue
            if not arguments:
                continue
            subcommand, remaining = arguments[0], arguments[1:]
            if subcommand == "exec":
                names.update(npx_package_names(remaining))
            elif subcommand in {"install", "i", "add"}:
                names.update(npm_install_package_names(remaining))
    return names


def npm_third_party_name(
    alias: str,
    specifier: Any,
    *,
    manifest_path: Path,
    repository_root: Path,
    tracked_manifests: set[Path],
    local_package_names: set[str],
) -> str | None:
    """Return an external npm name, or None for a verified local package edge."""

    if not isinstance(specifier, str) or not specifier:
        raise PolicyError(f"dependency {alias!r} has an invalid npm specifier")
    if specifier.startswith("file:"):
        dependency_path = specifier.removeprefix("file:")
        if not dependency_path:
            raise PolicyError(f"dependency {alias!r} has an invalid file path")
        candidate = (manifest_path.parent / dependency_path / "package.json").resolve()
        try:
            candidate.relative_to(repository_root.resolve())
        except ValueError:
            pass
        else:
            if candidate in tracked_manifests:
                return None
    if specifier.startswith("workspace:") and alias in local_package_names:
        return None
    return npm_alias_target(specifier) or alias


def npm_manifest_dependency_names(
    path: Path,
    repository_root: Path,
    tracked_manifests: set[Path],
    local_package_names: set[str],
    document: Mapping[str, Any] | None = None,
    verified_locked_local_edges: set[tuple[str, str]] | None = None,
) -> set[str]:
    """Parse one package.json and return its third-party package names."""

    return {
        name
        for _, _, name in npm_manifest_declarations(
            path,
            repository_root,
            tracked_manifests,
            local_package_names,
            document,
            verified_locked_local_edges,
        )
    }


def npm_is_bundled(document: Mapping[str, Any], alias: str) -> bool:
    """Return whether ``npm pack`` would carry this package inside the tarball."""

    for key in ("bundleDependencies", "bundledDependencies"):
        bundled = document.get(key, False)
        if bundled is False:
            continue
        # `true`, or anything we do not understand, bundles everything.
        if not isinstance(bundled, list) or alias in bundled:
            return True
    return False


def npm_manifest_declarations(
    path: Path,
    repository_root: Path,
    tracked_manifests: set[Path],
    local_package_names: set[str],
    document: Mapping[str, Any] | None = None,
    verified_locked_local_edges: set[tuple[str, str]] | None = None,
) -> Iterable[tuple[str, str, str]]:
    """Yield ``(table, alias, third-party name)`` for one package.json."""

    if document is None:
        document = json_manifest_document(path, repository_root)
    for table_name in NPM_DEPENDENCY_TABLES:
        table = document.get(table_name)
        if table is None:
            continue
        if not isinstance(table, Mapping):
            raise PolicyError(f"{path} {table_name} must be a JSON object")
        for alias, specifier in table.items():
            if not isinstance(alias, str) or not alias:
                raise PolicyError(f"{path} {table_name} has an invalid package name")
            if (
                verified_locked_local_edges
                and (table_name, alias) in verified_locked_local_edges
            ):
                continue
            name = npm_third_party_name(
                alias,
                specifier,
                manifest_path=path,
                repository_root=repository_root,
                tracked_manifests=tracked_manifests,
                local_package_names=local_package_names,
            )
            if name is not None:
                yield table_name, alias, name


# ---- npm leak checks ---------------------------------------------------
#
# `devDependencies` is not "test only": it also holds bundlers and libraries a
# bundler inlines into the shipped page.  So a dev name keeps its exemption
# only while nothing outside the tests uses it.  Three routes are checked:
#
#     source   import "x"            in any non-test file of the repository
#     script   "build": "x -c"       (by package name or lockfile binary name)
#     detour   src/ --> ../tests/    shipping source importing test code

NPM_SOURCE_SUFFIXES = (
    *("js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts"),
    *("vue", "svelte", "astro", "html", "css", "scss"),
)
NPM_TEST_DIRECTORIES = frozenset({"test", "tests", "__tests__"})
NPM_TEST_FILE = re.compile(
    r"\.(?:test|spec)\.[A-Za-z]+\Z|\A(?:vitest|jest|playwright)\.config\."
)
NPM_TEST_SCRIPT = re.compile(r"(?:pre|post)?(?:test|coverage)(?:[:_-].*)?\Z")
NPM_SCRIPT_CALL = re.compile(r"\b(?:npm|pnpm|yarn)\s+(?:run(?:-script)?\s+)?([\w:.-]+)")
NPM_TEST_IMPORT = re.compile(
    r"""["'`]\.{1,2}/(?:[^"'`\n]*/)?"""
    r"""(?:(?:tests?|__tests__)(?:/[^"'`\n]*)?"""
    r"""|[^"'`\n/]+\.(?:test|spec)(?:\.[cm]?[jt]sx?)?)["'`]"""
)
NPM_TEST_PATH_IN_SCRIPT = re.compile(
    r"(?<![\w-])(?:tests?|__tests__)/|\.(?:test|spec)\.[cm]?[jt]s\b"
)


def npm_is_test_file(relative: PurePosixPath) -> bool:
    """``relative`` is relative to the package that owns the file."""

    return bool(
        NPM_TEST_DIRECTORIES.intersection(relative.parts[:-1])
        or NPM_TEST_FILE.search(relative.name)
    )


def git_files(root: Path, *arguments: str) -> list[str]:
    """Run a NUL-separated Git listing and return repository-relative paths."""

    result = subprocess.run(
        ["git", *arguments], cwd=root, check=False, capture_output=True
    )
    # `git grep` exits 1 when nothing matches; anything above that is an error.
    if result.returncode > 1:
        raise PolicyError(f"git {arguments[0]} failed: {result.stderr!r}")
    return [
        raw.decode("utf-8", errors="surrogateescape")
        for raw in result.stdout.split(b"\0")
        if raw
    ]


def npm_owned_path(relative: str, package_dirs: set[PurePosixPath]) -> PurePosixPath:
    """Return ``relative`` as seen from its nearest enclosing package."""

    path = PurePosixPath(relative)
    for parent in path.parents:
        if parent in package_dirs:
            return path.relative_to(parent)
    return path


def read_source(root: Path, relative: str) -> str:
    try:
        return (root / relative).read_text(encoding="utf-8", errors="replace")
    except OSError as error:
        raise PolicyError(f"cannot read {relative}: {error}") from error


def npm_imported_names(
    root: Path,
    spellings: Mapping[str, set[str]],
    package_dirs: set[PurePosixPath],
) -> set[str]:
    """Names that some non-test source file quotes as an import specifier."""

    words = sorted({word for names in spellings.values() for word in names})
    if not words:
        return set()
    arguments = ["grep", "-I", "-l", "-z", "-F", "--cached"]
    for word in words:
        arguments += ["-e", word]
    arguments += ["--", *(f"*.{suffix}" for suffix in NPM_SOURCE_SUFFIXES)]
    patterns = {
        name: re.compile(
            r"""["'`](?:[^"'`\n]*node_modules/)?(?:"""
            + "|".join(re.escape(word) for word in sorted(names))
            + r""")(?:/[^"'`\n]*)?["'`]"""
        )
        for name, names in spellings.items()
    }
    leaked: set[str] = set()
    for relative in git_files(root, *arguments):
        if npm_is_test_file(npm_owned_path(relative, package_dirs)):
            continue
        text = read_source(root, relative)
        leaked.update(
            name for name, pattern in patterns.items() if pattern.search(text)
        )
    return leaked


def npm_binary_names(root: Path, manifest: Path, aliases: set[str]) -> set[str] | None:
    """Binaries the lockfile says these packages provide; None if unknown."""

    lockfile = manifest.with_name("package-lock.json")
    if not lockfile.is_file():
        return None
    packages = json_manifest_document(lockfile, root).get("packages")
    if not isinstance(packages, Mapping):
        return None
    binaries: set[str] = set()
    for alias in aliases:
        entry = packages.get(f"node_modules/{alias}")
        if not isinstance(entry, Mapping):
            continue
        provided = entry.get("bin", {})
        if isinstance(provided, str):
            binaries.add(alias.rsplit("/", 1)[-1])
        elif isinstance(provided, Mapping):
            binaries.update(provided)
    # A declared package the lockfile does not list tells us nothing.
    if any(f"node_modules/{alias}" not in packages for alias in aliases):
        return None
    return binaries


def npm_shipping_scripts(scripts: Mapping[str, Any]) -> list[str]:
    """The commands of every script that is not only a test or coverage run."""

    commands = {k: v for k, v in scripts.items() if isinstance(v, str)}
    pending = [name for name in commands if not NPM_TEST_SCRIPT.match(name)]
    shipping = set(pending)
    while pending:
        for called in NPM_SCRIPT_CALL.findall(commands[pending.pop()]):
            if called in commands and called not in shipping:
                shipping.add(called)
                pending.append(called)
    return [commands[name] for name in sorted(shipping)]


def npm_leaked_names(
    root: Path, manifests: Iterable[Path], ledger: ScopeLedger
) -> set[str]:
    """Return the dev names that lose their exemption."""

    candidates = ledger.test_only()
    if not candidates:
        return set()
    package_dirs = {
        PurePosixPath(manifest.relative_to(root).parent.as_posix())
        for manifest in manifests
    }
    spellings = {name: ledger.spellings[name] for name in candidates}
    leaked = npm_imported_names(root, spellings, package_dirs)

    by_manifest: dict[Path, set[str]] = {}
    for name in candidates:
        for manifest in ledger.declarers[name]:
            by_manifest.setdefault(manifest, set()).add(name)

    for manifest, names in by_manifest.items():
        scripts = json_manifest_document(manifest, root).get("scripts", {})
        if not isinstance(scripts, Mapping):
            raise PolicyError(f"{manifest} scripts must be a JSON object")
        commands = npm_shipping_scripts(scripts)
        if any(NPM_TEST_PATH_IN_SCRIPT.search(command) for command in commands):
            leaked |= names
        for name in names:
            if not commands:
                break
            binaries = npm_binary_names(root, manifest, ledger.spellings[name])
            words = ledger.spellings[name] | (binaries or set())
            used = re.compile(
                r"(?<![\w@.-])(?:" + "|".join(map(re.escape, words)) + r")(?![\w.-])"
            )
            if binaries is None or any(used.search(command) for command in commands):
                leaked.add(name)

        directory = manifest.parent.relative_to(root).as_posix()
        for relative in git_files(
            root,
            "ls-files",
            "-z",
            "--",
            *(
                f":(glob){'' if directory == '.' else directory + '/'}**/*.{suffix}"
                for suffix in NPM_SOURCE_SUFFIXES
            ),
        ):
            if npm_is_test_file(npm_owned_path(relative, package_dirs)):
                continue
            if NPM_TEST_IMPORT.search(read_source(root, relative)):
                leaked |= names
                break
    return leaked


def verified_locked_local_npm_edges(
    root: Path,
    manifest: Path,
    document: Mapping[str, Any],
    manifest_documents: Mapping[Path, Mapping[str, Any]],
    tracked_manifest_paths_by_resolved: Mapping[Path, Path],
    tracked_lockfiles: set[Path],
    tracked_shrinkwraps: set[Path],
    index_entries: Mapping[Path, set[tuple[bytes, bytes]]],
    lock_document: Mapping[str, Any] | None,
) -> set[tuple[str, str]]:
    """Verify exact runtime semver edges backed by tracked sibling lock links.

    This is intentionally an edge-specific exception: the publish manifest
    remains semver-based, while local inventory classification requires a
    complete lockfile-to-package identity chain.
    """

    shrinkwrap_path = manifest.with_name("npm-shrinkwrap.json")
    if (
        shrinkwrap_path in tracked_shrinkwraps
        or shrinkwrap_path.exists()
        or shrinkwrap_path.is_symlink()
    ):
        return set()

    lock_path = manifest.with_name("package-lock.json")
    if (
        lock_path not in tracked_lockfiles
        or not git_index_regular_stage0(index_entries, lock_path)
        or not is_regular_repository_path(lock_path, root)
    ):
        return set()
    if not git_index_regular_stage0(
        index_entries, manifest
    ) or not is_regular_repository_path(manifest, root):
        return set()
    if lock_document is None:
        return set()
    lock = lock_document
    lockfile_version = lock.get("lockfileVersion")
    if type(lockfile_version) is not int or lockfile_version != 3:
        return set()
    packages = lock.get("packages")
    root_package = packages.get("") if isinstance(packages, Mapping) else None
    if not isinstance(packages, Mapping) or not isinstance(root_package, Mapping):
        return set()
    manifest_name = document.get("name")
    manifest_version = document.get("version")
    if (
        not isinstance(manifest_name, str)
        or not isinstance(manifest_version, str)
        or root_package.get("name") != manifest_name
        or root_package.get("version") != manifest_version
        or lock.get("name") != manifest_name
        or lock.get("version") != manifest_version
    ):
        return set()

    edges: set[tuple[str, str]] = set()
    repo_root = root.resolve()
    table_name = "dependencies"
    table = document.get(table_name)
    lock_table = root_package.get(table_name)
    if not isinstance(table, Mapping) or not isinstance(lock_table, Mapping):
        return set()
    for alias, specifier in table.items():
        if (
            not isinstance(alias, str)
            or not isinstance(specifier, str)
            or EXACT_NPM_VERSION.fullmatch(specifier) is None
            or lock_table.get(alias) != specifier
        ):
            continue

        link_path = f"node_modules/{alias}"
        link_entry = packages.get(link_path)
        if (
            not isinstance(link_entry, Mapping)
            or set(link_entry) != {"resolved", "link"}
            or link_entry.get("link") is not True
        ):
            continue
        resolved = link_entry.get("resolved")
        if (
            not isinstance(resolved, str)
            or not resolved
            or "\\" in resolved
            or "\x00" in resolved
            or ":" in resolved
            or PurePosixPath(resolved).is_absolute()
            or PurePosixPath(resolved).as_posix() != resolved
        ):
            continue
        relative_target = PurePosixPath(resolved)
        if (
            len(relative_target.parts) != 2
            or relative_target.parts[0] != ".."
            or relative_target.parts[1] in {"", ".", ".."}
            or resolved != f"../{relative_target.parts[1]}"
        ):
            continue
        target_directory = manifest.parent.joinpath(*relative_target.parts)
        target_manifest = target_directory / "package.json"
        try:
            resolved_directory = target_directory.resolve()
            resolved_directory.relative_to(repo_root)
        except (OSError, ValueError):
            continue
        sibling_parent = manifest.parent.resolve().parent
        if (
            resolved_directory.parent != sibling_parent
            or resolved_directory.name != relative_target.parts[1]
        ):
            continue
        target_resolved_manifest = (resolved_directory / "package.json").resolve()
        tracked_target = tracked_manifest_paths_by_resolved.get(
            target_resolved_manifest
        )
        if (
            tracked_target is None
            or not is_regular_repository_path(tracked_target, root)
            or target_manifest.resolve() != tracked_target.resolve()
            or not git_index_regular_stage0(index_entries, tracked_target)
        ):
            continue
        target_document = manifest_documents.get(tracked_target)
        target_lock_entry = packages.get(resolved)
        if (
            target_document is None
            or target_document.get("name") != alias
            or target_document.get("version") != specifier
            or not isinstance(target_lock_entry, Mapping)
            or target_lock_entry.get("name") != alias
            or target_lock_entry.get("version") != specifier
        ):
            continue
        edges.add((table_name, alias))
    return edges


def cargo_dependency_tables(
    document: Mapping[str, Any],
) -> Iterable[tuple[str, Mapping[str, Any]]]:
    """Yield ``(kind, table)`` for every Cargo dependency table.

    ``kind`` is the table's own name, or ``workspace.dependencies``; a
    target-scoped table has the kind of the table it scopes.
    """

    for table_name in DEPENDENCY_TABLES:
        table = document.get(table_name)
        if isinstance(table, Mapping):
            yield table_name, table

    workspace = document.get("workspace")
    if isinstance(workspace, Mapping):
        table = workspace.get("dependencies")
        if isinstance(table, Mapping):
            yield "workspace.dependencies", table

    targets = document.get("target")
    if isinstance(targets, Mapping):
        for target in targets.values():
            if not isinstance(target, Mapping):
                continue
            for table_name in DEPENDENCY_TABLES:
                table = target.get(table_name)
                if isinstance(table, Mapping):
                    yield table_name, table


def dependency_tables(document: Mapping[str, Any]) -> Iterable[Mapping[str, Any]]:
    """Yield Cargo dependency tables, including workspace and target scopes."""

    for _, table in cargo_dependency_tables(document):
        yield table


def third_party_name(
    alias: str,
    declaration: Any,
    *,
    manifest_path: Path | None = None,
    repository_root: Path | None = None,
    tracked_manifests: set[Path] | None = None,
) -> str | None:
    """Return the registry/git package name, or None for a local/workspace edge."""

    if isinstance(declaration, str):
        return alias
    if not isinstance(declaration, Mapping):
        raise PolicyError(f"dependency {alias!r} has an unsupported declaration")
    dependency_path = declaration.get("path")
    if dependency_path is not None:
        if not isinstance(dependency_path, str) or not dependency_path:
            raise PolicyError(f"dependency {alias!r} has an invalid path")
        if (
            manifest_path is None
            or repository_root is None
            or tracked_manifests is None
        ):
            raise PolicyError(f"dependency {alias!r} path cannot be verified")
        candidate = (manifest_path.parent / dependency_path / "Cargo.toml").resolve()
        try:
            candidate.relative_to(repository_root.resolve())
        except ValueError:
            pass
        else:
            if candidate in tracked_manifests:
                return None
    if declaration.get("workspace") is True and not any(
        key in declaration for key in ("version", "git", "registry", "package")
    ):
        # The governing declaration is counted in [workspace.dependencies].
        return None
    package = declaration.get("package", alias)
    if not isinstance(package, str) or not package:
        raise PolicyError(f"dependency {alias!r} has an invalid package name")
    return package


def cargo_document(
    path: Path, repository_root: Path | None = None
) -> Mapping[str, Any]:
    """Parse one Cargo manifest from disk, or from the Git index if absent."""

    try:
        if path.is_file():
            with path.open("rb") as manifest:
                return tomllib.load(manifest)
        if repository_root is None:
            raise FileNotFoundError(path)
        relative_path = path.relative_to(repository_root).as_posix()
        result = subprocess.run(
            ["git", "show", f":{relative_path}"],
            cwd=repository_root,
            check=True,
            capture_output=True,
        )
        return tomllib.loads(result.stdout.decode("utf-8"))
    except (
        OSError,
        UnicodeDecodeError,
        subprocess.CalledProcessError,
        tomllib.TOMLDecodeError,
    ) as error:
        raise PolicyError(f"cannot parse {path}: {error}") from error


def cargo_declarations(
    document: Mapping[str, Any],
    path: Path,
    repository_root: Path | None,
    tracked_manifests: set[Path] | None,
) -> Iterable[tuple[str, str]]:
    """Yield ``(table kind, third-party name)`` for one parsed manifest."""

    for kind, table in cargo_dependency_tables(document):
        for alias, declaration in table.items():
            name = third_party_name(
                alias,
                declaration,
                manifest_path=path,
                repository_root=repository_root,
                tracked_manifests=tracked_manifests,
            )
            if name is not None:
                yield kind, name


def manifest_dependency_names(
    path: Path,
    repository_root: Path | None = None,
    tracked_manifests: set[Path] | None = None,
) -> set[str]:
    """Parse one Cargo manifest and return its third-party package names."""

    document = cargo_document(path, repository_root)
    return {
        name
        for _, name in cargo_declarations(
            document, path, repository_root, tracked_manifests
        )
    }


# ---- Cargo marker crates -----------------------------------------------
#
# A test-support crate (say, an adapter around a reference decoder) needs its
# ordinary [dependencies] exempted.  It says so with
#
#     [package]
#     publish = false
#     [package.metadata.coding-adventures]
#     ships = false
#
# A claim like that is exactly how a runtime dependency could be smuggled in,
# so every part of it is checked:
#
#     shipped crate --[dependencies]-------> marker crate     REJECTED
#     shipped crate --[build-dependencies]-> marker crate     REJECTED
#     shipped crate --[dev-dependencies]---> marker crate     fine
#     marker crate  --[dependencies]-------> reference crate  exempt


def cargo_is_marker(document: Mapping[str, Any], path: Path) -> bool:
    """Return whether a manifest validly claims that it never ships."""

    package = document.get("package")
    if not isinstance(package, Mapping):
        return False
    metadata = package.get("metadata")
    if not isinstance(metadata, Mapping) or "coding-adventures" not in metadata:
        return False
    ours = metadata["coding-adventures"]
    if not isinstance(ours, Mapping):
        raise PolicyError(f"{path}: package.metadata.coding-adventures must be a table")
    ships = ours.get("ships", True)
    if not isinstance(ships, bool):
        raise PolicyError(f"{path}: marker crate key `ships` must be a boolean")
    if ships:
        return False
    if package.get("publish") is not False:
        raise PolicyError(f"{path}: a marker crate must declare publish = false")
    return True


def check_marker_shape(
    document: Mapping[str, Any], path: Path, repository_root: Path
) -> None:
    """A marker crate must be consumable by Cargo edges and nothing else."""

    directory = path.parent
    if directory.relative_to(repository_root).as_posix().startswith("code/programs/"):
        raise PolicyError(f"{path}: a marker crate may not live under code/programs/")
    if (
        "bin" in document
        or (directory / "src" / "main.rs").exists()
        or (directory / "src" / "bin").exists()
    ):
        raise PolicyError(f"{path}: a marker crate may not build a binary ([[bin]])")
    targets = [document.get("lib"), *document.get("example", [])]
    for target in targets:
        if not isinstance(target, Mapping):
            continue
        if target.get("proc-macro") or target.get("proc_macro"):
            raise PolicyError(f"{path}: a marker crate may not be a proc-macro")
        for key in ("crate-type", "crate_type"):
            for kind in target.get(key, []):
                if kind in {"cdylib", "staticlib", "dylib", "proc-macro"}:
                    raise PolicyError(f"{path}: a marker crate may not be a {kind}")


def check_marker_edges(
    documents: Mapping[Path, Mapping[str, Any]],
    markers: set[Path],
    repository_root: Path,
) -> None:
    """Reject every route from shipping code into a marker crate."""

    def reaches_marker(path: Path, declaration: Any) -> bool:
        if not isinstance(declaration, Mapping):
            return False
        target = declaration.get("path")
        if not isinstance(target, str):
            return False
        return (path.parent / target / "Cargo.toml").resolve() in markers

    for path, document in documents.items():
        is_marker = path.resolve() in markers
        for kind, table in cargo_dependency_tables(document):
            # [workspace.dependencies] is checked even in a marker crate: its
            # members inherit from it, and they may ship.
            if kind in CARGO_TEST_TABLES:
                continue
            if is_marker and kind != "workspace.dependencies":
                continue
            for alias, declaration in table.items():
                if reaches_marker(path, declaration):
                    raise PolicyError(
                        f"{path}: [{kind}] {alias} reaches a marker crate "
                        "(ships = false); only [dev-dependencies] may"
                    )
        overrides = [document.get("replace", {}), *document.get("patch", {}).values()]
        for table in overrides:
            for alias, declaration in table.items():
                if reaches_marker(path, declaration):
                    raise PolicyError(
                        f"{path}: [patch]/[replace] {alias} points at a marker crate"
                    )

    if not markers:
        return
    configs = subprocess.run(
        [
            "git",
            "ls-files",
            "-z",
            "--",
            ":(glob)**/.cargo/config",
            ":(glob)**/.cargo/config.toml",
        ],
        cwd=repository_root,
        check=True,
        capture_output=True,
    )
    for raw in filter(None, configs.stdout.split(b"\0")):
        config = repository_root / raw.decode("utf-8", errors="surrogateescape")
        overriding = sorted(
            {"paths", "patch", "source", "include"}
            & set(cargo_document(config, repository_root))
        )
        if overriding:
            raise PolicyError(
                f"{config}: `{overriding[0]}` can redirect a shipping edge into "
                "a marker crate, which this repository has"
            )


def build_inventory(
    root: Path, manifests: Iterable[Path], ledger: ScopeLedger | None = None
) -> dict[str, list[str]]:
    """Map each third-party package name to the manifests declaring it."""

    inventory: dict[str, list[str]] = {}
    manifest_list = list(manifests)
    tracked_manifests = {manifest.resolve() for manifest in manifest_list}
    documents = {manifest: cargo_document(manifest, root) for manifest in manifest_list}
    markers = {
        manifest.resolve()
        for manifest, document in documents.items()
        if cargo_is_marker(document, manifest)
    }
    for manifest, document in documents.items():
        if manifest.resolve() in markers:
            check_marker_shape(document, manifest, root)
    check_marker_edges(documents, markers, root)

    for manifest, document in documents.items():
        try:
            display_path = manifest.relative_to(root).as_posix()
        except ValueError:
            display_path = manifest.as_posix()
        declared: set[str] = set()
        for kind, name in cargo_declarations(
            document, manifest, root, tracked_manifests
        ):
            declared.add(name)
            if ledger is not None:
                ledger.note(
                    name,
                    test_scope=kind != "workspace.dependencies"
                    and (kind in CARGO_TEST_TABLES or manifest.resolve() in markers),
                )
        for name in declared:
            inventory.setdefault(name, []).append(display_path)
    return {name: sorted(paths) for name, paths in sorted(inventory.items())}


def build_npm_inventory(
    root: Path, manifests: Iterable[Path], ledger: ScopeLedger | None = None
) -> dict[str, list[str]]:
    """Map each third-party npm name to the manifests declaring it."""

    inventory: dict[str, list[str]] = {}
    manifest_list = list(manifests)
    tracked_manifest_paths_by_resolved = {
        manifest.resolve(): manifest for manifest in manifest_list
    }
    tracked_manifests = set(tracked_manifest_paths_by_resolved)
    documents = {
        manifest: json_manifest_document(manifest, root) for manifest in manifest_list
    }
    local_package_names = {
        name
        for document in documents.values()
        if isinstance((name := document.get("name")), str) and name
    }
    tracked_lockfiles = git_npm_lockfiles(root)
    tracked_shrinkwraps = git_npm_shrinkwraps(root)
    index_entries = git_npm_index_entries(root)
    candidate_lock_paths = {
        manifest.with_name("package-lock.json")
        for manifest in manifest_list
        if manifest.with_name("package-lock.json") in tracked_lockfiles
        and manifest.with_name("npm-shrinkwrap.json") not in tracked_shrinkwraps
        and not manifest.with_name("npm-shrinkwrap.json").exists()
        and not manifest.with_name("npm-shrinkwrap.json").is_symlink()
        and git_index_regular_stage0(
            index_entries, manifest.with_name("package-lock.json")
        )
        and is_regular_repository_path(manifest.with_name("package-lock.json"), root)
        and isinstance(documents[manifest].get("dependencies"), Mapping)
        and any(
            alias in local_package_names
            and isinstance(specifier, str)
            and EXACT_NPM_VERSION.fullmatch(specifier) is not None
            for alias, specifier in documents[manifest]["dependencies"].items()
        )
    }
    lock_texts = tracked_text_documents(candidate_lock_paths, root)
    lock_documents = {
        path: parse_json_manifest_text(text, path) for path, text in lock_texts.items()
    }
    for manifest in manifest_list:
        try:
            display_path = manifest.relative_to(root).as_posix()
        except ValueError:
            display_path = manifest.as_posix()
        verified_edges = verified_locked_local_npm_edges(
            root,
            manifest,
            documents[manifest],
            documents,
            tracked_manifest_paths_by_resolved,
            tracked_lockfiles,
            tracked_shrinkwraps,
            index_entries,
            lock_documents.get(manifest.with_name("package-lock.json")),
        )
        names: set[str] = set()
        for table_name, alias, name in npm_manifest_declarations(
            manifest,
            root,
            tracked_manifests,
            local_package_names,
            documents[manifest],
            verified_edges,
        ):
            names.add(name)
            if ledger is not None:
                test_scope = table_name == "devDependencies" and not npm_is_bundled(
                    documents[manifest], alias
                )
                ledger.note(name, test_scope=test_scope)
                if test_scope:
                    ledger.spellings.setdefault(name, set()).update({alias, name})
                    ledger.declarers.setdefault(name, set()).add(manifest)
        for name in names:
            inventory.setdefault(name, []).append(display_path)
    return {name: sorted(paths) for name, paths in sorted(inventory.items())}


def build_npm_tool_inventory(
    root: Path,
    sources: Iterable[Path],
    manifests: Iterable[Path],
) -> dict[str, list[str]]:
    """Map npm tools acquired by tracked automation to their source files."""

    source_list = list(sources)
    manifest_list = list(manifests)
    documents = tracked_text_documents([*source_list, *manifest_list], root)
    inventory: dict[str, set[str]] = {}
    for source in source_list:
        display_path = source.relative_to(root).as_posix()
        try:
            names = npm_tool_names(documents[source])
        except PolicyError as error:
            raise PolicyError(f"cannot parse {display_path}: {error}") from error
        for name in names:
            inventory.setdefault(name, set()).add(display_path)
    for manifest in manifest_list:
        document = parse_json_manifest_text(documents[manifest], manifest)
        scripts = document.get("scripts")
        if scripts is None:
            continue
        if not isinstance(scripts, Mapping):
            raise PolicyError(f"{manifest} scripts must be a JSON object")
        display_path = manifest.relative_to(root).as_posix()
        for script_name, command in scripts.items():
            if not isinstance(script_name, str) or not isinstance(command, str):
                raise PolicyError(f"{manifest} scripts must map strings to strings")
            try:
                names = npm_tool_names(command)
            except PolicyError as error:
                raise PolicyError(
                    f"cannot parse {display_path} script {script_name!r}: {error}"
                ) from error
            for name in names:
                inventory.setdefault(name, set()).add(display_path)
    return {name: sorted(paths) for name, paths in sorted(inventory.items())}


def python_tool_package_name(specifier: str) -> str | None:
    """Normalize a Python tool specifier, excluding local path installs."""

    specifier = specifier.strip()
    if (
        not specifier
        or specifier.startswith((".", "/", "\\", "file:"))
        or re.match(r"^[A-Za-z]:[\\/]", specifier)
    ):
        return None
    if specifier.startswith(("git+", "git:", "http:", "https:")):
        raise PolicyError(
            f"remote Python tool specifier {specifier!r} must use a package name"
        )
    return python_requirement_name(specifier, "Python tool command")


def python_install_package_names(arguments: list[str]) -> set[str]:
    """Return package names acquired by pip or uv pip install."""

    names: set[str] = set()
    index = 0
    while index < len(arguments):
        argument = arguments[index]
        if SHELL_REDIRECTION.match(argument):
            break
        if argument in PYTHON_REQUIREMENT_FILE_OPTIONS or any(
            argument.startswith(f"{option}=")
            for option in PYTHON_REQUIREMENT_FILE_OPTIONS
        ):
            raise PolicyError(
                "Python tool installs must declare packages inline, not by file"
            )
        if argument in PYTHON_EDITABLE_OPTIONS:
            index += 1
            if index >= len(arguments):
                raise PolicyError(f"{argument} requires a Python package or path")
            name = python_tool_package_name(arguments[index])
            if name is not None:
                names.add(name)
        elif any(
            argument.startswith(f"{option}=") for option in PYTHON_EDITABLE_OPTIONS
        ):
            name = python_tool_package_name(argument.split("=", 1)[1])
            if name is not None:
                names.add(name)
        elif argument in PYTHON_INSTALL_OPTIONS_WITH_VALUES:
            index += 1
            if index >= len(arguments):
                raise PolicyError(f"{argument} requires a value")
        elif any(
            argument.startswith(f"{option}=")
            for option in PYTHON_INSTALL_OPTIONS_WITH_VALUES
        ):
            pass
        elif argument.startswith("-"):
            pass
        else:
            name = python_tool_package_name(argument)
            if name is not None:
                names.add(name)
        index += 1
    return names


def python_runner_package_names(arguments: list[str]) -> set[str]:
    """Return packages acquired by pipx, uv tool, or uvx commands."""

    names: set[str] = set()
    command_name: str | None = None
    primary_override = False
    index = 0
    while index < len(arguments):
        argument = arguments[index]
        matching_package_option = next(
            (
                option
                for option in PYTHON_RUNNER_PACKAGE_OPTIONS
                if argument == option or argument.startswith(f"{option}=")
            ),
            None,
        )
        if matching_package_option is not None:
            if argument == matching_package_option:
                index += 1
                if index >= len(arguments):
                    raise PolicyError(f"{argument} requires a Python package")
                specifier = arguments[index]
            else:
                specifier = argument.split("=", 1)[1]
            name = python_tool_package_name(specifier)
            if name is not None:
                names.add(name)
            if matching_package_option in {"--from", "--spec"}:
                primary_override = True
        elif argument in {"--with-requirements"} or argument.startswith(
            "--with-requirements="
        ):
            raise PolicyError(
                "Python tool installs must declare packages inline, not by file"
            )
        elif argument in PYTHON_RUNNER_OPTIONS_WITH_VALUES:
            index += 1
            if index >= len(arguments):
                raise PolicyError(f"{argument} requires a value")
        elif any(
            argument.startswith(f"{option}=")
            for option in PYTHON_RUNNER_OPTIONS_WITH_VALUES
        ):
            pass
        elif argument == "--":
            index += 1
            if index < len(arguments):
                command_name = arguments[index]
            break
        elif argument.startswith("-"):
            pass
        else:
            command_name = argument
            break
        index += 1
    if command_name is not None and not primary_override:
        name = python_tool_package_name(command_name)
        if name is not None:
            names.add(name)
    return names


def python_tool_names(command: str) -> set[str]:
    """Return Python package names acquired by executable command positions."""

    names: set[str] = set()
    normalized = command.replace("\\\n", " ")
    for line in normalized.splitlines():
        if line.lstrip().startswith("#"):
            continue
        for match in PYTHON_TOOL_COMMAND_START.finditer(line):
            arguments = command_arguments(line, match.end())
            if any(match.group(group) for group in ("module_pip", "pip", "uv_pip")):
                names.update(python_install_package_names(arguments))
            else:
                names.update(python_runner_package_names(arguments))
    return names


def build_python_tool_inventory(
    root: Path,
    sources: Iterable[Path],
    manifests: Iterable[Path],
) -> dict[str, list[str]]:
    """Map Python tools acquired by tracked automation to source files."""

    source_list = list(sources)
    manifest_list = list(manifests)
    documents = tracked_text_documents([*source_list, *manifest_list], root)
    inventory: dict[str, set[str]] = {}
    for source in source_list:
        display_path = source.relative_to(root).as_posix()
        try:
            names = python_tool_names(documents[source])
        except PolicyError as error:
            raise PolicyError(f"cannot parse {display_path}: {error}") from error
        for name in names:
            inventory.setdefault(name, set()).add(display_path)
    for manifest in manifest_list:
        document = parse_json_manifest_text(documents[manifest], manifest)
        scripts = document.get("scripts")
        if scripts is None:
            continue
        if not isinstance(scripts, Mapping):
            raise PolicyError(f"{manifest} scripts must be a JSON object")
        display_path = manifest.relative_to(root).as_posix()
        for script_name, command in scripts.items():
            if not isinstance(script_name, str) or not isinstance(command, str):
                raise PolicyError(f"{manifest} scripts must map strings to strings")
            try:
                names = python_tool_names(command)
            except PolicyError as error:
                raise PolicyError(
                    f"cannot parse {display_path} script {script_name!r}: {error}"
                ) from error
            for name in names:
                inventory.setdefault(name, set()).add(display_path)
    return {name: sorted(paths) for name, paths in sorted(inventory.items())}


def canonical_python_name(name: str) -> str:
    """Return the PEP 503 normalized Python distribution name."""

    return re.sub(r"[-_.]+", "-", name).lower()


def python_requirement_name(requirement: Any, label: str) -> str:
    """Extract and normalize the distribution name from a PEP 508 string."""

    if not isinstance(requirement, str):
        raise PolicyError(f"{label} must contain requirement strings")
    match = PYTHON_NAME.match(requirement.strip())
    if match is None:
        raise PolicyError(f"{label} has an invalid requirement {requirement!r}")
    return canonical_python_name(match.group())


def python_requirement_groups(
    document: Mapping[str, Any], path: Path
) -> Iterable[tuple[str, list[Any]]]:
    """Yield standard Python requirement arrays with descriptive labels."""

    build_system = document.get("build-system")
    if build_system is not None:
        if not isinstance(build_system, Mapping):
            raise PolicyError(f"{path} build-system must be a TOML table")
        requires = build_system.get("requires", [])
        if not isinstance(requires, list):
            raise PolicyError(f"{path} build-system.requires must be an array")
        yield "build-system.requires", requires

    project = document.get("project")
    if project is not None:
        if not isinstance(project, Mapping):
            raise PolicyError(f"{path} project must be a TOML table")
        dependencies = project.get("dependencies", [])
        if not isinstance(dependencies, list):
            raise PolicyError(f"{path} project.dependencies must be an array")
        yield "project.dependencies", dependencies
        optional = project.get("optional-dependencies", {})
        if not isinstance(optional, Mapping):
            raise PolicyError(
                f"{path} project.optional-dependencies must be a TOML table"
            )
        for group, requirements in optional.items():
            if not isinstance(group, str) or not isinstance(requirements, list):
                raise PolicyError(
                    f"{path} project.optional-dependencies must map names to arrays"
                )
            yield f"project.optional-dependencies.{group}", requirements

    dependency_groups = document.get("dependency-groups", {})
    if not isinstance(dependency_groups, Mapping):
        raise PolicyError(f"{path} dependency-groups must be a TOML table")
    for group, requirements in dependency_groups.items():
        if not isinstance(group, str) or not isinstance(requirements, list):
            raise PolicyError(f"{path} dependency-groups must map names to arrays")
        strings: list[Any] = []
        for entry in requirements:
            if isinstance(entry, Mapping):
                if (
                    set(entry) != {"include-group"}
                    or not isinstance(entry["include-group"], str)
                    or not entry["include-group"]
                ):
                    raise PolicyError(
                        f"{path} dependency-groups.{group} has an invalid include"
                    )
                continue
            strings.append(entry)
        yield f"dependency-groups.{group}", strings


def python_local_source_names(
    root: Path,
    documents: Mapping[Path, Mapping[str, Any]],
) -> dict[Path, set[str]]:
    """Map projects to names explicitly sourced from tracked local projects."""

    tracked_manifests = {path.resolve() for path in documents}
    local_names = {path.resolve(): set() for path in documents}
    for manifest, document in documents.items():
        tool = document.get("tool", {})
        if not isinstance(tool, Mapping):
            raise PolicyError(f"{manifest} tool must be a TOML table")
        uv = tool.get("uv", {})
        if not isinstance(uv, Mapping):
            raise PolicyError(f"{manifest} tool.uv must be a TOML table")
        workspace = uv.get("workspace", {})
        if not isinstance(workspace, Mapping):
            raise PolicyError(f"{manifest} tool.uv.workspace must be a TOML table")
        members = workspace.get("members", [])
        if not isinstance(members, list) or not all(
            isinstance(member, str) and member for member in members
        ):
            raise PolicyError(f"{manifest} tool.uv.workspace.members must be strings")
        workspace_names: dict[str, Path] = {}
        for member in members:
            candidate = (manifest.parent / member / "pyproject.toml").resolve()
            if candidate not in tracked_manifests:
                raise PolicyError(
                    f"{manifest} workspace member {member!r} is not a tracked project"
                )
            member_project = documents[candidate].get("project", {})
            member_name = (
                member_project.get("name")
                if isinstance(member_project, Mapping)
                else None
            )
            if not isinstance(member_name, str) or not member_name:
                raise PolicyError(f"{candidate} has no valid project.name")
            workspace_names[canonical_python_name(member_name)] = candidate

        sources = uv.get("sources", {})
        if not isinstance(sources, Mapping):
            raise PolicyError(f"{manifest} tool.uv.sources must be a TOML table")
        for source_name, source in sources.items():
            if not isinstance(source_name, str) or not isinstance(source, Mapping):
                raise PolicyError(f"{manifest} tool.uv.sources has an invalid source")
            if PYTHON_NAME.fullmatch(source_name) is None:
                raise PolicyError(
                    f"{manifest} tool.uv.sources has an invalid distribution name"
                )
            normalized_name = canonical_python_name(source_name)
            dependency_path = source.get("path")
            if dependency_path is not None:
                if not isinstance(dependency_path, str) or not dependency_path:
                    raise PolicyError(
                        f"{manifest} source {source_name!r} has an invalid path"
                    )
                candidate = (
                    manifest.parent / dependency_path / "pyproject.toml"
                ).resolve()
                try:
                    candidate.relative_to(root.resolve())
                except ValueError:
                    continue
                if set(source).issubset({"path", "editable"}) and (
                    candidate in tracked_manifests
                ):
                    local_names[manifest.resolve()].add(normalized_name)
            elif source == {"workspace": True}:
                if normalized_name not in workspace_names:
                    raise PolicyError(
                        f"{manifest} source {source_name!r} is not a workspace member"
                    )
                local_names[manifest.resolve()].add(normalized_name)
                for member_manifest in workspace_names.values():
                    local_names[member_manifest].add(normalized_name)
    return local_names


PYTHON_TEST_GROUPS = frozenset({"dev", "test", "tests", "testing"})
PYTHON_EXTRAS = re.compile(r"^[^\[;@]*\[(?P<extras>[^\]]*)\]")
PYTHON_GROUP_PREFIXES = ("project.optional-dependencies.", "dependency-groups.")


def python_group_key(label: str) -> tuple[str, str] | None:
    """Split a group label into ``(table, normalized group name)``."""

    for prefix in PYTHON_GROUP_PREFIXES:
        if label.startswith(prefix):
            return prefix, canonical_python_name(label.removeprefix(prefix))
    return None


def python_shipping_groups(
    documents: Mapping[Path, Mapping[str, Any]],
) -> set[tuple[Path, str]]:
    """Return ``(manifest, group label)`` for every group that reaches customers.

    Everything ships except groups named for testing, and a test group stops
    being exempt as soon as something that ships asks for it: either
    ``pkg[test]`` on an in-repository project or ``include-group``.  That is a
    reachability walk from the shipping groups.
    """

    projects: dict[str, Path] = {}
    for path, document in documents.items():
        project = document.get("project", {})
        name = project.get("name") if isinstance(project, Mapping) else None
        if isinstance(name, str):
            projects[canonical_python_name(name)] = path
    groups = {
        path: dict(python_requirement_groups(document, path))
        for path, document in documents.items()
    }
    labels = {
        (path, key): label
        for path, by_label in groups.items()
        for label in by_label
        if (key := python_group_key(label)) is not None
    }
    pending = [
        (path, label)
        for path, by_label in groups.items()
        for label in by_label
        if (key := python_group_key(label)) is None or key[1] not in PYTHON_TEST_GROUPS
    ]
    shipping = set(pending)

    def reach(path: Path, key: tuple[str, str]) -> None:
        label = labels.get((path, key))
        if label is not None and (path, label) not in shipping:
            shipping.add((path, label))
            pending.append((path, label))

    while pending:
        path, label = pending.pop()
        for requirement in groups[path][label]:
            name = python_requirement_name(requirement, f"{path} {label}")
            extras = PYTHON_EXTRAS.match(requirement.strip())
            if name in projects and extras is not None:
                for extra in extras.group("extras").split(","):
                    reach(
                        projects[name],
                        (
                            PYTHON_GROUP_PREFIXES[0],
                            canonical_python_name(extra.strip()),
                        ),
                    )
        if label.startswith("dependency-groups."):
            raw = documents[path]["dependency-groups"]
            for entry in raw[label.removeprefix("dependency-groups.")]:
                if isinstance(entry, Mapping):
                    reach(
                        path,
                        (
                            PYTHON_GROUP_PREFIXES[1],
                            canonical_python_name(entry["include-group"]),
                        ),
                    )
    return shipping


def build_python_inventory(
    root: Path, manifests: Iterable[Path], ledger: ScopeLedger | None = None
) -> dict[str, list[str]]:
    """Map third-party Python names to the manifests declaring them."""

    manifest_list = list(manifests)
    texts = tracked_text_documents(manifest_list, root)
    documents: dict[Path, Mapping[str, Any]] = {}
    for manifest, text in texts.items():
        try:
            document = tomllib.loads(text)
        except tomllib.TOMLDecodeError as error:
            raise PolicyError(f"cannot parse {manifest}: {error}") from error
        documents[manifest.resolve()] = document

    local_names = python_local_source_names(root, documents)
    shipping = python_shipping_groups(documents)
    inventory: dict[str, list[str]] = {}
    for manifest in manifest_list:
        resolved = manifest.resolve()
        display_path = manifest.relative_to(root).as_posix()
        for label, requirements in python_requirement_groups(
            documents[resolved], manifest
        ):
            for requirement in requirements:
                name = python_requirement_name(requirement, f"{manifest} {label}")
                if name not in local_names[resolved]:
                    inventory.setdefault(name, []).append(display_path)
                    if ledger is not None:
                        ledger.note(name, test_scope=(resolved, label) not in shipping)
    return {name: sorted(set(paths)) for name, paths in sorted(inventory.items())}


def ruby_gemspec_names(documents: Mapping[Path, str]) -> dict[Path, str]:
    """Return the literal package identity of every tracked gemspec."""

    names: dict[Path, str] = {}
    for manifest, text in documents.items():
        if manifest.suffix != ".gemspec":
            continue
        declarations = [
            match.group("name")
            for line in text.splitlines()
            if (match := RUBY_GEMSPEC_NAME.fullmatch(line)) is not None
        ]
        if len(declarations) != 1:
            raise PolicyError(
                f"{manifest} must contain exactly one literal gemspec name"
            )
        names[manifest.resolve()] = declarations[0]
    return names


RUBY_DEVELOPMENT_DECLARATION = re.compile(
    r"^\s*(?:[A-Za-z_]\w*\.)?add_development_dependency\b"
)
# The one file that pins every gem for CI. It lists what others declare, so it
# says nothing about scope.
RUBY_CENTRAL_GEMFILE = Path("code/specs/data/third-party-dependencies/ruby/Gemfile")


def ruby_manifest_declarations(
    manifest: Path, text: str, test_scopes: list[bool] | None = None
) -> list[tuple[str, str | None]]:
    """Parse dependency names and literal path options without executing Ruby.

    ``test_scopes``, if given, receives one flag per returned declaration.
    """

    declarations: list[tuple[str, str | None]] = []
    for line_number, line in enumerate(text.splitlines(), 1):
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        gem_match = RUBY_GEM_DECLARATION.fullmatch(line)
        dependency_match = RUBY_DEPENDENCY_DECLARATION.fullmatch(line)
        if gem_match is not None:
            tail = gem_match.group("tail")
            path_matches = list(RUBY_PATH_OPTION.finditer(tail))
            if re.search(r"\bpath\s*:", tail) and len(path_matches) != 1:
                raise PolicyError(
                    f"{manifest}:{line_number} has an unsupported gem path declaration"
                )
            declarations.append(
                (
                    gem_match.group("name"),
                    path_matches[0].group("path") if path_matches else None,
                )
            )
            if test_scopes is not None:
                test_scopes.append(False)
            continue
        if dependency_match is not None:
            declarations.append((dependency_match.group("name"), None))
            if test_scopes is not None:
                tail = dependency_match.group("tail")
                test_scopes.append(
                    manifest.suffix == ".gemspec"
                    and RUBY_DEVELOPMENT_DECLARATION.match(line) is not None
                    # A second statement on the line is not read at all.
                    and ";" not in tail
                    and "dependency" not in tail
                )
            continue
        if re.match(r"^\s*gem\b", line) or re.match(
            r"^\s*(?:[A-Za-z_]\w*\.)?"
            r"add_(?:runtime_|development_)?dependency\b",
            line,
        ):
            raise PolicyError(
                f"{manifest}:{line_number} has an unsupported Ruby dependency declaration"
            )
    return declarations


def build_ruby_inventory(
    root: Path, manifests: Iterable[Path], ledger: ScopeLedger | None = None
) -> dict[str, list[str]]:
    """Map third-party Ruby gem names to the manifests declaring them."""

    manifest_list = list(manifests)
    documents = tracked_text_documents(manifest_list, root)
    gemspec_names = ruby_gemspec_names(documents)
    local_names = set(gemspec_names.values())
    gemspecs_by_directory: dict[Path, dict[str, Path]] = {}
    for path, name in gemspec_names.items():
        gemspecs_by_directory.setdefault(path.parent, {})[name] = path

    inventory: dict[str, list[str]] = {}
    for manifest in manifest_list:
        display_path = manifest.relative_to(root).as_posix()
        test_scopes: list[bool] = []
        declarations = ruby_manifest_declarations(
            manifest, documents[manifest], test_scopes
        )
        for (name, dependency_path), test_scope in zip(
            declarations, test_scopes, strict=True
        ):
            if manifest.suffix == ".gemspec" and name in local_names:
                continue
            if dependency_path is not None:
                candidate_directory = (manifest.parent / dependency_path).resolve()
                try:
                    candidate_directory.relative_to(root.resolve())
                except ValueError:
                    pass
                else:
                    if name in gemspecs_by_directory.get(candidate_directory, {}):
                        continue
            inventory.setdefault(name, []).append(display_path)
            if ledger is not None and manifest != root / RUBY_CENTRAL_GEMFILE:
                ledger.note(name, test_scope=test_scope)
    return {name: sorted(set(paths)) for name, paths in sorted(inventory.items())}


def go_mod_tokens(text: str, manifest: Path) -> list[list[str]]:
    """Tokenize the dependency-bearing subset of go.mod syntax."""

    statements: list[list[str]] = []
    block: str | None = None
    for line_number, line in enumerate(text.splitlines(), 1):
        source = line.split("//", 1)[0].strip()
        if not source:
            continue
        if source == ")":
            if block is None:
                raise PolicyError(f"{manifest}:{line_number} closes no block")
            block = None
            continue
        try:
            tokens = shlex.split(source, comments=False, posix=True)
        except ValueError as error:
            raise PolicyError(
                f"cannot parse {manifest}:{line_number}: {error}"
            ) from error
        if tokens in (["require", "("], ["replace", "("]):
            if block is not None:
                raise PolicyError(f"{manifest}:{line_number} nests a block")
            block = tokens[0]
            continue
        if block is not None:
            tokens.insert(0, block)
        statements.append(tokens)
    if block is not None:
        raise PolicyError(f"{manifest} has an unterminated {block} block")
    return statements


def parse_go_mod(
    text: str, manifest: Path
) -> tuple[str, list[tuple[str, str]], dict[tuple[str, str | None], list[str]]]:
    """Return a module name, requirements, and replacements from go.mod text."""

    module_names: list[str] = []
    requirements: list[tuple[str, str]] = []
    replacements: dict[tuple[str, str | None], list[str]] = {}
    for tokens in go_mod_tokens(text, manifest):
        if not tokens:
            continue
        directive = tokens[0]
        if directive == "module":
            if len(tokens) != 2:
                raise PolicyError(f"{manifest} has an invalid module directive")
            module_names.append(tokens[1])
        elif directive == "require":
            if len(tokens) != 3:
                raise PolicyError(f"{manifest} has an invalid require directive")
            requirements.append((tokens[1], tokens[2]))
        elif directive == "replace":
            try:
                arrow = tokens.index("=>")
            except ValueError as error:
                raise PolicyError(
                    f"{manifest} has a replace directive without =>"
                ) from error
            left = tokens[1:arrow]
            right = tokens[arrow + 1 :]
            if len(left) not in {1, 2} or len(right) not in {1, 2}:
                raise PolicyError(f"{manifest} has an invalid replace directive")
            key = (left[0], left[1] if len(left) == 2 else None)
            if key in replacements:
                raise PolicyError(f"{manifest} replaces {left!r} more than once")
            replacements[key] = right
    if len(module_names) != 1:
        raise PolicyError(f"{manifest} must contain exactly one module directive")
    return module_names[0], requirements, replacements


def build_go_inventory(root: Path, manifests: Iterable[Path]) -> dict[str, list[str]]:
    """Map third-party Go module names to the manifests declaring them."""

    manifest_list = list(manifests)
    documents = tracked_text_documents(manifest_list, root)
    parsed = {
        manifest.resolve(): parse_go_mod(documents[manifest], manifest)
        for manifest in manifest_list
    }
    tracked_modules: dict[Path, str] = {
        manifest: document[0] for manifest, document in parsed.items()
    }
    inventory: dict[str, list[str]] = {}
    for manifest in manifest_list:
        _, requirements, replacements = parsed[manifest.resolve()]
        display_path = manifest.relative_to(root).as_posix()
        for name, version in requirements:
            replacement = replacements.get((name, version)) or replacements.get(
                (name, None)
            )
            dependency_name = name
            if replacement is not None and len(replacement) == 1:
                replacement_path = replacement[0]
                if replacement_path in {".", ".."} or replacement_path.startswith(
                    ("./", "../")
                ):
                    candidate = (
                        manifest.parent / replacement_path / "go.mod"
                    ).resolve()
                    try:
                        candidate.relative_to(root.resolve())
                    except ValueError:
                        pass
                    else:
                        if tracked_modules.get(candidate) == name:
                            continue
                elif not replacement_path.startswith(("/", "\\")):
                    dependency_name = replacement_path
            elif replacement is not None and len(replacement) == 2:
                dependency_name = replacement[0]
            inventory.setdefault(dependency_name, []).append(display_path)
    return {name: sorted(set(paths)) for name, paths in sorted(inventory.items())}


def go_tool_target_name(target: str) -> str | None:
    """Return the import path acquired by one Go tool target."""

    if (
        not target
        or target in {".", ".."}
        or target.startswith(("./", "../", "/", "\\"))
        or target.endswith(".go")
        or re.match(r"^[A-Za-z]:[\\/]", target)
    ):
        return None
    if any(marker in target for marker in ("$", "`", "{", "}")):
        raise PolicyError(f"dynamic Go tool target {target!r} is not allowed")
    if target.startswith(("http:", "https:", "git:")):
        raise PolicyError(f"remote Go tool target {target!r} must use an import path")
    name = target.rsplit("@", 1)[0]
    if not name or "/" not in name:
        raise PolicyError(f"invalid Go tool import path {target!r}")
    return name


def go_tool_names(command: str) -> set[str]:
    """Return package names acquired by executable Go command positions."""

    names: set[str] = set()
    normalized = command.replace("\\\n", " ")
    for line in normalized.splitlines():
        if line.lstrip().startswith("#"):
            continue
        for match in GO_TOOL_COMMAND_START.finditer(line):
            arguments = command_arguments(line, match.end())
            targets: list[str] = []
            index = 0
            while index < len(arguments):
                argument = arguments[index]
                if SHELL_REDIRECTION.match(argument):
                    break
                if argument in GO_OPTIONS_WITH_VALUES:
                    index += 1
                    if index >= len(arguments):
                        raise PolicyError(f"{argument} requires a value")
                elif any(
                    argument.startswith(f"{option}=")
                    for option in GO_OPTIONS_WITH_VALUES
                ):
                    pass
                elif argument.startswith("-"):
                    pass
                else:
                    targets.append(argument)
                    if match.group("action") == "run":
                        break
                index += 1
            for target in targets:
                name = go_tool_target_name(target)
                if name is not None:
                    names.add(name)
    return names


def build_go_tool_inventory(
    root: Path,
    sources: Iterable[Path],
    manifests: Iterable[Path],
) -> dict[str, list[str]]:
    """Map Go tools acquired by tracked automation to their source files."""

    source_list = list(sources)
    manifest_list = list(manifests)
    documents = tracked_text_documents([*source_list, *manifest_list], root)
    inventory: dict[str, set[str]] = {}
    for source in source_list:
        display_path = source.relative_to(root).as_posix()
        text = documents[source]
        if source.suffix == ".go":
            text = "\n".join(
                line.removeprefix("//go:generate").lstrip()
                for line in text.splitlines()
                if line.startswith("//go:generate")
            )
        try:
            names = go_tool_names(text)
        except PolicyError as error:
            raise PolicyError(f"cannot parse {display_path}: {error}") from error
        for name in names:
            inventory.setdefault(name, set()).add(display_path)
    for manifest in manifest_list:
        document = parse_json_manifest_text(documents[manifest], manifest)
        scripts = document.get("scripts")
        if scripts is None:
            continue
        if not isinstance(scripts, Mapping):
            raise PolicyError(f"{manifest} scripts must be a JSON object")
        display_path = manifest.relative_to(root).as_posix()
        for script_name, command in scripts.items():
            if not isinstance(script_name, str) or not isinstance(command, str):
                raise PolicyError(f"{manifest} scripts must map strings to strings")
            try:
                names = go_tool_names(command)
            except PolicyError as error:
                raise PolicyError(
                    f"cannot parse {display_path} script {script_name!r}: {error}"
                ) from error
            for name in names:
                inventory.setdefault(name, set()).add(display_path)
    return {name: sorted(paths) for name, paths in sorted(inventory.items())}


def elixir_without_comments(text: str) -> str:
    """Remove line comments while preserving quoted dependency values."""

    output: list[str] = []
    for line in text.splitlines():
        quote: str | None = None
        escaped = False
        kept: list[str] = []
        for character in line:
            if escaped:
                kept.append(character)
                escaped = False
                continue
            if character == "\\" and quote is not None:
                kept.append(character)
                escaped = True
                continue
            if character in {"'", '"'}:
                if quote == character:
                    quote = None
                elif quote is None:
                    quote = character
                kept.append(character)
                continue
            if character == "#" and quote is None:
                break
            kept.append(character)
        output.append("".join(kept))
    return "\n".join(output)


MIX_STRING = re.compile(r'"(?:\\.|[^"\\])*"')
MIX_ONLY_KEY = re.compile(r"\bonly\s*:")
# `only:` naming :test and/or :dev and nothing else.
MIX_TEST_ONLY = re.compile(
    r"\bonly\s*:\s*(?::(?:test|dev)"
    r"|\[\s*:(?:test|dev)(?:\s*,\s*:(?:test|dev))*\s*\])"
    r"\s*(?=,|\]|\Z)"
)


def parse_mix_manifest(
    text: str, manifest: Path, test_scopes: list[bool] | None = None
) -> tuple[str, list[tuple[str, str | None]]]:
    """Return the literal app identity and dependency declarations.

    ``test_scopes``, if given, receives one flag per returned dependency.
    """

    source = elixir_without_comments(text)
    app_names = [match.group("name") for match in MIX_APP_DECLARATION.finditer(source)]
    if len(app_names) != 1:
        raise PolicyError(f"{manifest} must contain exactly one literal app name")
    dependencies: list[tuple[str, str | None]] = []
    for match in MIX_DEPENDENCY_DECLARATION.finditer(source):
        body = match.group("body")
        path_matches = list(MIX_PATH_OPTION.finditer(body))
        if re.search(r"\bpath\s*:", body) and len(path_matches) != 1:
            raise PolicyError(f"{manifest} has an unsupported Mix path declaration")
        dependencies.append(
            (
                match.group("name"),
                path_matches[0].group("path") if path_matches else None,
            )
        )
        if test_scopes is not None:
            # Text inside a string literal is not an option.
            options = MIX_STRING.sub('""', body)
            test_scopes.append(
                len(MIX_ONLY_KEY.findall(options)) == 1
                and MIX_TEST_ONLY.search(options) is not None
            )
    return app_names[0], dependencies


def build_elixir_inventory(
    root: Path, manifests: Iterable[Path], ledger: ScopeLedger | None = None
) -> dict[str, list[str]]:
    """Map third-party Hex package names to Mix manifests."""

    manifest_list = list(manifests)
    documents = tracked_text_documents(manifest_list, root)
    scopes: dict[Path, list[bool]] = {}
    parsed = {
        manifest.resolve(): parse_mix_manifest(
            documents[manifest], manifest, scopes.setdefault(manifest.resolve(), [])
        )
        for manifest in manifest_list
    }
    tracked_apps = {manifest: document[0] for manifest, document in parsed.items()}
    inventory: dict[str, list[str]] = {}
    for manifest in manifest_list:
        _, dependencies = parsed[manifest.resolve()]
        display_path = manifest.relative_to(root).as_posix()
        for (name, dependency_path), test_scope in zip(
            dependencies, scopes[manifest.resolve()], strict=True
        ):
            if dependency_path is not None:
                candidate = (manifest.parent / dependency_path / "mix.exs").resolve()
                try:
                    candidate.relative_to(root.resolve())
                except ValueError:
                    pass
                else:
                    if tracked_apps.get(candidate) == name:
                        continue
            inventory.setdefault(name, []).append(display_path)
            if ledger is not None:
                ledger.note(name, test_scope=test_scope)
    return {name: sorted(set(paths)) for name, paths in sorted(inventory.items())}


def mix_tool_package_name(arguments: list[str]) -> str | None:
    """Return the named Hex package acquired by a Mix installer."""

    operands = [argument for argument in arguments if not argument.startswith("-")]
    if not operands:
        raise PolicyError("Mix installer requires a package source")
    source = operands[0]
    if any(marker in source for marker in ("$", "`", "{", "}")):
        raise PolicyError(f"dynamic Mix tool source {source!r} is not allowed")
    if source in {"git", "github"} or source.startswith(("git:", "http:", "https:")):
        raise PolicyError("Mix tool installs must use a named Hex package")
    if source.startswith((".", "/", "\\")):
        return None
    if source == "hex":
        if len(operands) < 2:
            raise PolicyError("Mix hex installer requires a package name")
        source = operands[1]
    source = source.removeprefix(":")
    if re.fullmatch(r"[a-z][A-Za-z0-9_-]*", source) is None:
        raise PolicyError(f"invalid Mix tool package {source!r}")
    return source


def mix_tool_names(command: str) -> set[str]:
    """Return packages acquired by executable Mix installer commands."""

    names: set[str] = set()
    normalized = command.replace("\\\n", " ")
    for line in normalized.splitlines():
        if line.lstrip().startswith("#"):
            continue
        for match in MIX_TOOL_COMMAND_START.finditer(line):
            action = match.group("action")
            if action == "local.hex":
                names.add("hex")
                continue
            if action == "local.rebar":
                names.add("rebar3")
                continue
            name = mix_tool_package_name(command_arguments(line, match.end()))
            if name is not None:
                names.add(name)
    return names


def build_elixir_tool_inventory(
    root: Path,
    sources: Iterable[Path],
    manifests: Iterable[Path],
) -> dict[str, list[str]]:
    """Map Mix tools acquired by tracked automation to their source files."""

    source_list = list(sources)
    manifest_list = list(manifests)
    documents = tracked_text_documents([*source_list, *manifest_list], root)
    inventory: dict[str, set[str]] = {}
    for source in source_list:
        display_path = source.relative_to(root).as_posix()
        try:
            names = mix_tool_names(documents[source])
        except PolicyError as error:
            raise PolicyError(f"cannot parse {display_path}: {error}") from error
        for name in names:
            inventory.setdefault(name, set()).add(display_path)
    for manifest in manifest_list:
        document = parse_json_manifest_text(documents[manifest], manifest)
        scripts = document.get("scripts")
        if scripts is None:
            continue
        if not isinstance(scripts, Mapping):
            raise PolicyError(f"{manifest} scripts must be a JSON object")
        display_path = manifest.relative_to(root).as_posix()
        for script_name, command in scripts.items():
            if not isinstance(script_name, str) or not isinstance(command, str):
                raise PolicyError(f"{manifest} scripts must map strings to strings")
            try:
                names = mix_tool_names(command)
            except PolicyError as error:
                raise PolicyError(
                    f"cannot parse {display_path} script {script_name!r}: {error}"
                ) from error
            for name in names:
                inventory.setdefault(name, set()).add(display_path)
    return {name: sorted(paths) for name, paths in sorted(inventory.items())}


# ---------------------------------------------------------------------------
# JVM / Maven (Gradle) manifests
#
# THREAT MODEL, stated plainly (CLAUDE.md principle 19: capability checks are
# defence in depth, not an absolute safety claim). A build.gradle.kts is a
# Kotlin program and Kotlin is Turing-complete. A static reader of that text
# can therefore NOT be a hard boundary against a deliberately hostile build
# script (reflection, task bodies that download or run anything, ...). What
# this section IS: a fail-closed inventory of DECLARED dependencies. It never
# executes Gradle. Inside plugins/dependencies/repositories blocks it accepts
# one small strict subset of the Kotlin DSL and every other spelling is a
# PolicyError naming file and line; code outside those blocks is accepted
# unless it hits the ban list. Gaps: plugin/DSL-implied artifacts, gradlew and
# the wrapper jar are not inspected, local com.codingadventures names are
# repo-global, jacoco toolVersion is a literal but not pinned. That stops accidental drift and
# makes every addition reviewable. On top of that it carries a best-effort
# ban list of well-known ways to add dependencies or change resolution from
# code. The real boundary is a later, structural backstop: CI resolving
# `--offline` against a pre-seeded, checksum-verified dependency cache (or
# gradle/verification-metadata.xml with strict verification), so a download
# nobody declared fails structurally. See code/specs/B06a-jvm-maven-free.md.
#
# Which files are read (all from the Git index, never the working tree, so
# symlinks and untracked edits cannot matter):
#   every tracked *.gradle.kts, libs.versions.toml, gradle-wrapper.properties
#   and gradle.properties, anywhere.
# Which files are refused outright:
#   * *.gradle (Groovy). The repository has none, and Groovy's lexical rules
#     are not worth half-modelling. Use .gradle.kts.
#   * anything under buildSrc/ or build-logic/ (compiled build logic), and
#     precompiled script plugins (*.gradle.kts under a src/ directory).
#   * symlinks, unmerged entries, non-UTF-8 text, files over 1 MiB, control
#     characters other than tab/newline/CRLF (also U+0085, U+2028, U+2029 and
#     other format characters), and bracket nesting deeper than
#     MAVEN_MAX_DEPTH.
#
# Lexing: line comments, nested block comments (Kotlin nests them), ordinary
# strings, one-character literals and backtick identifiers (letters, digits,
# `_` and `-` only, no newline). Raw strings (""") and any `#` outside a
# string or comment are errors. Inside a string, `$ident` is allowed and
# `${...}` only as `${ident(.ident)*}`; any other template body could hide
# code.
#
# Forbidden anywhere in a script (searched with comments blanked but string
# contents still visible): resolution and substitution hooks, dynamic
# apply/pluginManager, custom version catalogs, member access to
# `dependencies`/`plugins`/`repositories`/`configurations`, the Java-bean
# spellings of those (getDependencies, ...), sourceControl, buildCache,
# toolchain repositories, feature previews, reflection (javaClass, ::class,
# Class.forName, getMethod, invoke), network and process APIs (URL, URI,
# ProcessBuilder, Runtime, exec, javaexec), lambdas (`->`), `for` loops,
# object/class/interface/fun/typealias, `import ... as`, and quoted or
# backticked method names. A short list of exact, reviewed usages the
# repository really needs is allowed (the MAVEN_REVIEWED_* constants, each
# with its reason and path). A plugins/dependencies/repositories block must
# sit at file top level or directly inside buildscript, pluginManagement,
# dependencyResolutionManagement, allprojects or subprojects.
#
# Identifiers are never resolved: no variables, no `$ident` versions.
# Inside `dependencies { }` EVERY top-level statement is parsed whatever the
# configuration is called, so an unknown configuration name is recorded, not
# ignored:
#   NAME ( arg, ... ) [ { closure } ]       NAME is any identifier
#   constraints { ...same statements... }
# where each arg is one of
#   "group:name[:version[:classifier]][@ext]"   (literal)
#   platform(arg) | enforcedPlatform(arg) | testFixtures(arg)
#   kotlin("module"[, "version"])  -> org.jetbrains.kotlin:kotlin-<module>
#   group = "g", name = "n"[, version = "v"][, classifier|ext|configuration = ".."]
#   libs.some.alias[.get()] | libs.bundles.some   (resolved via the catalog)
#   compose.desktop.currentOs                      (one known accessor)
#   project(...) | files(...) | fileTree(...) | gradleApi() | ...  (local)
# Closures may only contain isTransitive/isChanging = true|false,
# exclude(group = "..", module = ".."), and because("..").
#
# `plugins { }` statements: id("x"), kotlin("x"), alias(libs.plugins.x) or a
# bare Gradle built-in, each optionally followed by `version "v"` and
# `apply true|false`. Plugin ids are recorded as `plugin:<id>`.
#
# Versions are literal only; `+`, `latest.*`, ranges and `$` templates are
# errors, because they would let the resolved artifact change without any
# change to the repository.
#
# `repositories { }` (also inside pluginManagement and
# dependencyResolutionManagement) may contain only mavenCentral(), google()
# and gradlePluginPortal(), plus the explicitly reviewed exceptions below.
#
# includeBuild("path") must name a literal relative path that stays inside
# the repository and points at a tracked directory holding a settings or
# build script (one reviewed exception below).
#
# Local (in-repository) coordinates are `com.codingadventures:<name>` only
# when some tracked settings.gradle.kts includeBuild()s a directory whose
# build.gradle.kts declares a top-level `group = "com.codingadventures"` and
# whose directory name, or rootProject.name in its own settings, is <name>;
# plus the reviewed constant set below. Any other coordinate in that group is
# external (dependency-confusion guard) and must be on the allowlist.
#
# gradle-wrapper.properties must point distributionUrl at
# services.gradle.org/distributions/gradle-N-(bin|all).zip. gradle.properties
# may not add JVM agents/bootclasspath or proxy/repo/url system properties.
#
# Known gaps (documented, not claimed to be covered): arbitrary code in task
# bodies, reflection spellings the ban list misses, a name-only allowlist
# that does not pin versions, no wrapper checksum requirement, no offline /
# verification-metadata backstop, `maven-release-allowlist.json` and the "no
# repositories when there are no external dependencies" rule (later slices).
# ---------------------------------------------------------------------------

MAVEN_LOCAL_GROUP = "com.codingadventures"
MAVEN_MAX_BYTES = 1 << 20
MAVEN_MAX_DEPTH = 48
MAVEN_MANIFEST_PATHSPECS = (
    ":(glob)**/*.gradle",
    ":(glob)**/*.gradle.kts",
    ":(glob)**/libs.versions.toml",
    ":(glob)**/gradle-wrapper.properties",
    ":(glob)**/gradle.properties",
    ":(glob)**/gradle-daemon-jvm.properties",
    ":(glob)**/buildSrc/**",
    ":(glob)**/build-logic/**",
)
# Reviewed: org.mosaic.flux:mosaic-flux-compose is a real in-repository
# composite build. code/programs/kotlin/visicalc-compose/settings.gradle.kts
# says `includeBuild("../../../../code/packages/kotlin/mosaic-flux-compose")`,
# and that project's build.gradle.kts declares group = "org.mosaic.flux" with
# rootProject.name = "mosaic-flux-compose".
MAVEN_REVIEWED_LOCAL_COORDINATES = frozenset({"org.mosaic.flux:mosaic-flux-compose"})
MAVEN_ALLOWED_REPOSITORY_ENTRIES = frozenset(
    {"mavenCentral()", "google()", "gradlePluginPortal()"}
)
# Reviewed: the Compose-for-Desktop demo needs JetBrains' dev repository for
# the Compose Multiplatform artifacts. This exact entry, in this exact file.
MAVEN_REVIEWED_REPOSITORY_ENTRIES = {
    "code/programs/kotlin/visicalc-compose/build.gradle.kts": frozenset(
        {'maven("https://maven.pkg.jetbrains.space/public/p/compose/dev")'}
    ),
}
# Reviewed: Flutter's generated Android scaffolding uses allprojects /
# subprojects to set repositories and build directories. Only this file.
MAVEN_REVIEWED_SCOPE_BLOCKS = {
    "code/programs/dart/visicalc-flutter/android/build.gradle.kts": frozenset(
        {"allprojects", "subprojects"}
    ),
}
# Reviewed: the exact JaCoCo extension lookups that 100+ builds use to wire
# coverage. Removed from the text before the `extensions.` ban is applied.
MAVEN_REVIEWED_EXTENSION_USES = re.compile(
    r"(?:\.|(?<![\w.$]))extensions\s*\.\s*"
    r"(?:configure\s*<\s*JacocoTaskExtension\s*>"
    r"|getByType\s*<\s*JacocoTaskExtension\s*>\s*\(\s*\)"
    r"|getByType\s*\(\s*(?:org\.gradle\.testing\.jacoco\.plugins\.)?"
    r"JacocoTaskExtension\s*::\s*class\s*\.\s*java\s*\))"
)
# Reviewed: test-bootstrap bundles its own runtime classpath into a jar.
MAVEN_REVIEWED_CONFIGURATION_USES = re.compile(
    r"from\s*\(\s*configurations\s*\.\s*runtimeClasspath\s*\)"
)
# Reviewed: the only class literals the builds need (task types, and the
# JaCoCo extension class whose lookups are reviewed above).
MAVEN_REVIEWED_CLASS_LITERALS = re.compile(
    r"(?<![\w$])(?:JavaExec|Sync)\s*::\s*class(?![\w$])"
    r"|(?:org\s*\.\s*gradle\s*\.\s*testing\s*\.\s*jacoco\s*\.\s*plugins\s*\.\s*)?"
    r"JacocoTaskExtension\s*::\s*class\s*\.\s*java"
)
# Reviewed: the JaCoCo agent version, written as a literal inside a `jacoco`
# block (30+ builds). Any other `toolVersion` (detekt, spotless, ...) can pull
# an artifact the inventory does not see, so it is forbidden.
MAVEN_REVIEWED_TOOL_VERSION = re.compile(
    r'(?<![\w$.])jacoco\s*\{\s*toolVersion\s*=\s*"(?P<version>x+)"'
)
# Reviewed: Flutter's generated settings includes the Flutter SDK's tooling
# build from a path read out of local.properties, outside the repository. The
# one `includeBuild` whose argument is not a literal in-repo path.
MAVEN_REVIEWED_INCLUDE_BUILDS = {
    "code/programs/dart/visicalc-flutter/android/settings.gradle.kts": frozenset(
        {"$flutterSdkPath/packages/flutter_tools/gradle"}
    ),
}
# Block kinds that must be at top level or directly inside one of these.
MAVEN_BLOCK_PARENTS = frozenset(
    {
        "buildscript",
        "pluginManagement",
        "dependencyResolutionManagement",
        "allprojects",
        "subprojects",
    }
)
# Plugins that ship inside the Gradle distribution and resolve nothing from a
# repository. Adding to this table is an explicit, reviewable act.
GRADLE_BUILTIN_PLUGINS = frozenset(
    {
        "application",
        "base",
        "distribution",
        "eclipse",
        "idea",
        "java",
        "java-library",
        "java-platform",
        "maven-publish",
        "signing",
        "war",
    }
)
# Built-in plugins that nonetheless pull artifacts from a repository when
# applied (the JaCoCo agent), so they are tracked like any other plugin.
GRADLE_TRACKED_BUILTIN_PLUGINS = frozenset({"jacoco"})
# Accessors injected by a plugin that stand for one external artifact. The
# plugin providing each one is tracked separately.
MAVEN_KNOWN_ACCESSORS = {
    "compose.desktop.currentOs": ("org.jetbrains.compose.desktop:desktop-jvm",),
}
MAVEN_LOCAL_FUNCTIONS = frozenset(
    {"project", "files", "fileTree", "gradleApi", "localGroovy", "gradleKotlinDsl"}
)
# `val libs = ...` would shadow the version-catalog accessor the parser
# resolves, so declaring any of these names is an error.
MAVEN_SHADOWED_NAMES = (
    "libs",
    "compose",
    "kotlin",
    "project",
    "platform",
    "enforcedPlatform",
    "testFixtures",
    "files",
    "fileTree",
)
MAVEN_SHADOW_DECLARATION = re.compile(
    r"(?<![\w.$])(?:val|var)\s+(?:" + "|".join(MAVEN_SHADOWED_NAMES) + r")(?![\w$])"
)
MAVEN_BLOCK_START = re.compile(r"(?<![\w.$])(?P<kind>plugins|dependencies)\s*\{")
MAVEN_REPOSITORIES_START = re.compile(r"(?<![\w.$])repositories\s*\{")
MAVEN_SEGMENT = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]*")
MAVEN_VERSION = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]*")
MAVEN_TEMPLATE = re.compile(r"\$\{\s*[A-Za-z_]\w*(?:\s*\.\s*[A-Za-z_]\w*)*\s*\}")
MAVEN_IDENTIFIER = re.compile(r"[A-Za-z_]\w*")
MAVEN_LEX_SPECIAL = re.compile(r"[/\"'`#]")
MAVEN_BACKTICK = re.compile(r"`[A-Za-z0-9_-]+`")
MAVEN_BRACKETS = re.compile(r"[(){}\[\]]")
MAVEN_STATEMENT_BREAK = re.compile(r"[(){}\[\];\n]")
MAVEN_ARGUMENT_BREAK = re.compile(r"[,({\[]")
MAVEN_CHAR_LITERAL = re.compile(r"'(?:\\.|[^'\\\n])'")
# Searched in `code`: comments blanked, string contents still visible.
MAVEN_FORBIDDEN_CODE = re.compile(
    r"(?<![\w$])(?:useModule|useTarget|substitute|dependencySubstitution"
    r"|resolutionStrategy|eachDependency|eachPlugin|pluginManager|buildFileName"
    r"|versionCatalogs|initscript|allprojects|subprojects"
    r"|getDependencies|getRepositories|getConfigurations|getPluginManager"
    r"|getPlugins|getExtensions|getBuildscript|sourceControl|gitRepository"
    r"|buildCache|HttpBuildCache|toolchainManagement|javaRepositories"
    r"|enableFeaturePreview|javaClass|getMethod|getDeclaredMethod|javaexec"
    r"|kotlinCompilerExtensionVersion"
    r"|ProcessBuilder|includeFlat)(?![\w$])"
    r"|(?<![\w$])Class\s*\.\s*forName|(?<![\w$])Runtime\s*\."
    r"|(?<![\w$])(?:invoke|exec|URL|URI|uri|useJUnitJupiter|useJUnit|useKotlinTest"
    r"|useSpock|useTestNG|ktlint)\s*\("
    r"|(?<![\w$])exec\s*\{|::\s*class"
    r"|(?<![\w$])force\s*\(|(?<![\w$])the\s*<"
    r"|(?<![\w$])apply\s*[({]|(?<![\w$])apply\s+(?:from|plugin|to)\b"
    r"|\.\s*apply\b|(?<![\w$])plugins\s*\.\s*apply"
    r"|\.\s*dependencies\b|(?<![\w$])dependencies\s*\."
    r"|(?<![\w$])configurations\s*[.{]|(?<![\w$])extensions\s*\.|\.\s*repositories\b"
    r"|(?<![\w$.])gradle\s*\."
    r"|(?<![\w$])includeBuild\b(?!\s*\()"
)
# Searched in `shape`: strings masked, so English words in descriptions cannot
# trip them.
MAVEN_FORBIDDEN_SHAPE = re.compile(
    r"(?<![\w$:.])(?:object|class|interface|typealias|fun)(?![\w$])"
    r"|(?<![\w$])import\s+[\w.]+\s+as\b"
    r"|\"x*\"\s*[({]"  # a quoted method name: "dependencies" { ... }
    r"|`[^`\n]+`\s*[({]"  # a backticked method name
    r"|->|(?<![\w$])for\s*\("
    r"|(?<![\w$])dependencies\b(?!\s*\{)"
    r"|(?<![\w$.])plugins\b(?!\s*\{)"
    r"|(?<![\w$])repositories\b(?!\s*\{)"
    r"|(?<![\w$])apply\b(?!\s+(?:true|false)\b)"
)
# Dependency configurations that only the test source set sees.
MAVEN_TEST_CONFIGURATIONS = frozenset(
    {
        "testImplementation",
        "testCompileOnly",
        "testRuntimeOnly",
        "testAnnotationProcessor",
    }
)
# Anything that could copy a test classpath into a shipped one. A script that
# mentions one of these gets no test exemption at all.
MAVEN_CLASSPATH_WIDENING = re.compile(
    r"sourceSets|extendsFrom|(?<![\w$])configurations(?![\w$])|[Cc]lasspath"
)
# Control, format and line-separator characters. Tab, LF and CRLF are fine.
MAVEN_CONTROL = re.compile(
    r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\u2028\u2029]|\r(?!\n)"
)


def maven_check_characters(text: str, label: str) -> None:
    """Refuse control, format and exotic line-separator characters.

    Kotlin and Java treat some of them (a lone CR, U+0085, U+2028, ...) as
    line terminators while a line-oriented reader does not, which is how a
    `//` comment can be made to hide code from one reader but not the other.
    """

    found = MAVEN_CONTROL.search(text)
    if found is None:
        for found in re.finditer(r"[^\x00-\x7f]", text):
            if unicodedata.category(found.group()) in ("Cf", "Cs", "Co", "Cn"):
                break
        else:
            return
    line = text.count("\n", 0, found.start()) + 1
    raise PolicyError(
        f"{label}:{line}: control or format character U+{ord(found.group()):04X}"
    )


def gradle_mask(text: str, label: str) -> tuple[str, str]:
    """Return ``(code, shape)`` for a Kotlin-DSL script.

    ``code`` is the text with comments blanked out. ``shape`` is ``code`` with
    the *inside* of every string literal replaced by ``x``. Both keep the
    original length and every newline, so an offset means the same thing in
    both. Structure (braces, parentheses, keywords) is searched in ``shape``
    so a brace or keyword inside a string or comment is never mistaken for
    syntax; literal values are read back out of ``code``.
    """

    code: list[str] = []
    shape: list[str] = []
    length = len(text)
    index = 0

    def line_of(offset: int) -> int:
        return text.count("\n", 0, offset) + 1

    def blank(piece: str) -> str:
        return re.sub(r"[^\n]", " ", piece)

    while index < length:
        pair = text[index : index + 2]
        if pair == "//":
            end = text.find("\n", index)
            end = length if end == -1 else end
            code.append(blank(text[index:end]))
            shape.append(code[-1])
            index = end
        elif pair == "/*":
            depth = 1
            end = index + 2
            while end < length and depth:
                if text.startswith("/*", end):
                    depth += 1
                    end += 2
                elif text.startswith("*/", end):
                    depth -= 1
                    end += 2
                else:
                    end += 1
            if depth:
                raise PolicyError(
                    f"{label}:{line_of(index)}: unterminated block comment"
                )
            code.append(blank(text[index:end]))
            shape.append(code[-1])
            index = end
        elif text.startswith('"""', index):
            raise PolicyError(
                f"{label}:{line_of(index)}: raw strings are not supported in Gradle scripts"
            )
        elif text[index] == '"':
            end = index + 1
            while end < length and text[end] != '"':
                if text[end] == "\\":
                    end += 1
                elif text[end] == "\n":
                    break
                end += 1
            if end >= length or text[end] != '"':
                raise PolicyError(
                    f"{label}:{line_of(index)}: unterminated string literal"
                )
            interior = text[index + 1 : end]
            cursor = 0
            while (cursor := interior.find("$", cursor)) != -1:
                if interior.startswith("{", cursor + 1) and not MAVEN_TEMPLATE.match(
                    interior, cursor
                ):
                    raise PolicyError(
                        f"{label}:{line_of(index)}: a ${{...}} template may only "
                        "contain an identifier path"
                    )
                cursor += 1
            code.append(text[index : end + 1])
            shape.append('"' + "x" * len(interior) + '"')
            index = end + 1
        elif text[index] == "`":
            found = MAVEN_BACKTICK.match(text, index)
            if found is None:
                raise PolicyError(
                    f"{label}:{line_of(index)}: backtick identifiers may contain "
                    "only letters, digits, `_` and `-`"
                )
            code.append(found.group())
            shape.append(found.group())
            index = found.end()
        elif text[index] == "#":
            raise PolicyError(
                f"{label}:{line_of(index)}: `#` outside a string or comment"
            )
        elif text[index] == "'":
            match = MAVEN_CHAR_LITERAL.match(text, index)
            if match is None:
                raise PolicyError(
                    f"{label}:{line_of(index)}: unsupported character literal"
                )
            code.append(match.group())
            shape.append("'x'")
            index = match.end()
        else:
            # Copy plain text up to the next character that can start a
            # comment or string, instead of one character at a time.
            found = MAVEN_LEX_SPECIAL.search(text, index + 1)
            end = length if found is None else found.start()
            code.append(text[index:end])
            shape.append(text[index:end])
            index = end
    return "".join(code), "".join(shape)


def gradle_bracket_table(
    shape: str, label: str
) -> tuple[dict[int, int], dict[int, int]]:
    """Map each opening bracket to its closing one, and to its parent bracket.

    Both maps are built in one pass; the parent of a top-level bracket is -1.

    Unbalanced input and nesting deeper than ``MAVEN_MAX_DEPTH`` are errors.
    Doing this once keeps every later lookup O(1), so adversarial nesting
    cannot make the parser quadratic.
    """

    pairs = {"(": ")", "{": "}", "[": "]"}
    stack: list[tuple[str, int]] = []
    table: dict[int, int] = {}
    parents: dict[int, int] = {}
    for match in MAVEN_BRACKETS.finditer(shape):
        character = match.group()
        offset = match.start()
        if character in pairs:
            parents[offset] = stack[-1][1] if stack else -1
            stack.append((pairs[character], offset))
            if len(stack) > MAVEN_MAX_DEPTH:
                line = shape.count("\n", 0, offset) + 1
                raise PolicyError(
                    f"{label}:{line}: nesting deeper than {MAVEN_MAX_DEPTH}"
                )
        else:
            if not stack or stack[-1][0] != character:
                line = shape.count("\n", 0, offset) + 1
                raise PolicyError(f"{label}:{line}: unbalanced brackets")
            table[stack.pop()[1]] = offset
    if stack:
        line = shape.count("\n", 0, stack[-1][1]) + 1
        raise PolicyError(f"{label}:{line}: unbalanced brackets")
    return table, parents


def maven_version(version: str, where: str) -> None:
    """Reject dynamic versions: only a plain literal is accepted."""

    if not version:
        raise PolicyError(f"{where}: empty version")
    if "$" in version:
        raise PolicyError(f"{where}: dynamic version {version!r}; use a literal")
    if re.search(r"[+\[\](),*\s]|^latest\.", version) or not MAVEN_VERSION.fullmatch(
        version
    ):
        raise PolicyError(f"{where}: dynamic or invalid version {version!r}")


def maven_coordinate(value: str, where: str) -> str:
    """Validate one ``group:name[:version[:classifier]][@ext]``; return its name."""

    body, _, extension = value.partition("@")
    parts = body.split(":")
    if not 2 <= len(parts) <= 4 or not parts[0] or not parts[1]:
        raise PolicyError(f"{where}: {value!r} is not a group:name coordinate")
    group, name = parts[0], parts[1]
    if "$" in group or "$" in name:
        raise PolicyError(
            f"{where}: dynamic coordinate {value!r}; the group and name must be literal"
        )
    if not MAVEN_SEGMENT.fullmatch(group) or not MAVEN_SEGMENT.fullmatch(name):
        raise PolicyError(f"{where}: {value!r} is not a valid group:name coordinate")
    if len(parts) >= 3:
        maven_version(parts[2], where)
    for extra in parts[3:] + ([extension] if extension else []):
        if not MAVEN_SEGMENT.fullmatch(extra):
            raise PolicyError(
                f"{where}: {value!r} has an invalid classifier or extension"
            )
    return f"{group}:{name}"


class MavenCatalog:
    """The libraries and plugins declared by one ``libs.versions.toml``."""

    def __init__(self, text: str, label: str) -> None:
        try:
            document = tomllib.loads(text)
        except (tomllib.TOMLDecodeError, RecursionError) as error:
            raise PolicyError(f"cannot parse {label}: {error!r}") from error
        self.label = label
        self.libraries: dict[str, str] = {}
        self.plugins: dict[str, str] = {}
        self.bundles: dict[str, list[str]] = {}
        tables = {
            key: document.get(key, {})
            for key in ("versions", "libraries", "plugins", "bundles")
        }
        if not all(isinstance(table, dict) for table in tables.values()):
            raise PolicyError(f"cannot parse {label}: malformed catalog table")
        unknown = set(document) - set(tables)
        if unknown:
            raise PolicyError(f"{label}: unsupported catalog table {min(unknown)!r}")
        self.versions: dict[str, list[str]] = {}
        for key, value in tables["versions"].items():
            self.versions[key] = self._version_strings(f"version {key!r}", value)
        for alias, spec in tables["libraries"].items():
            self._unique(self.libraries, alias)
            self.libraries[self._accessor(alias)] = self._library(alias, spec)
        for alias, spec in tables["plugins"].items():
            self._unique(self.plugins, alias)
            self.plugins[self._accessor(alias)] = self._plugin(alias, spec)
        for alias, members in tables["bundles"].items():
            if not isinstance(members, list) or not all(
                isinstance(member, str) for member in members
            ):
                raise PolicyError(
                    f"{label}: bundle {alias!r} must be a list of aliases"
                )
            self._unique(self.bundles, alias)
            self.bundles[self._accessor(alias)] = [self._accessor(m) for m in members]
        # Validate every bundle member once, and expand each bundle once, so a
        # build that names a big bundle thousands of times costs nothing.
        self.bundle_names: dict[str, frozenset[str]] = {}
        for alias, members in self.bundles.items():
            missing = [m for m in members if m not in self.libraries]
            if missing:
                raise PolicyError(
                    f"{label}: bundle {alias!r} names unknown library {missing[0]!r}"
                )
            self.bundle_names[alias] = frozenset(self.libraries[m] for m in members)

    @staticmethod
    def _accessor(alias: str) -> str:
        return alias.replace("-", ".").replace("_", ".")

    def _unique(self, table: Mapping[str, Any], alias: str) -> None:
        """`a-b`, `a_b` and `a.b` are one accessor; two of them would shadow."""

        if not re.fullmatch(r"[A-Za-z][A-Za-z0-9_.-]*", alias):
            raise PolicyError(f"{self.label}: invalid alias {alias!r}")
        if self._accessor(alias) in table:
            raise PolicyError(
                f"{self.label}: alias {alias!r} collides with another alias "
                "that normalises to the same accessor"
            )

    def _version_strings(self, where: str, value: Any) -> list[str]:
        where = f"{self.label}: {where}"
        if isinstance(value, str):
            strings = [value]
        elif isinstance(value, dict) and all(
            isinstance(v, str) for v in value.values()
        ):
            strings = list(value.values())
        else:
            raise PolicyError(f"{where} must be a string or a table of strings")
        for item in strings:
            maven_version(item, where)
        return strings

    def _check_version(self, where: str, spec: Mapping[str, Any]) -> None:
        version = spec.get("version")
        if isinstance(version, dict) and "ref" in version:
            ref = version["ref"]
            if not isinstance(ref, str) or ref not in self.versions:
                raise PolicyError(f"{self.label}: {where} references unknown version")
        elif version is not None:
            self._version_strings(f"{where} version", version)

    def _library(self, alias: str, spec: Any) -> str:
        where = f"{self.label}: library {alias!r}"
        if isinstance(spec, str):
            value = spec
        elif isinstance(spec, dict) and isinstance(spec.get("module"), str):
            value = spec["module"]
            self._check_version(f"library {alias!r}", spec)
        elif isinstance(spec, dict) and isinstance(spec.get("group"), str):
            if not isinstance(spec.get("name"), str):
                raise PolicyError(f"{where} needs a literal name")
            value = f"{spec['group']}:{spec['name']}"
            self._check_version(f"library {alias!r}", spec)
        else:
            raise PolicyError(f"{where} must be a literal coordinate")
        return maven_coordinate(value, where)

    def _plugin(self, alias: str, spec: Any) -> str:
        where = f"{self.label}: plugin {alias!r}"
        if isinstance(spec, str):
            plugin_id = spec.split(":", 1)[0]
        elif isinstance(spec, dict) and isinstance(spec.get("id"), str):
            plugin_id = spec["id"]
            self._check_version(f"plugin {alias!r}", spec)
        else:
            raise PolicyError(f"{where} must declare a literal id")
        if not MAVEN_SEGMENT.fullmatch(plugin_id):
            raise PolicyError(f"{where} has a dynamic or invalid id {plugin_id!r}")
        return f"plugin:{plugin_id}"

    def names(self) -> set[str]:
        return set(self.libraries.values()) | set(self.plugins.values())


class MavenScript:
    """One parsed Kotlin-DSL script: the external names it declares."""

    def __init__(self, text: str, label: str, catalog: MavenCatalog | None) -> None:
        self.label = label
        self.catalog = catalog
        maven_check_characters(text, label)
        self.code, self.shape = gradle_mask(text, label)
        self.line_starts = [0] + [m.end() for m in re.finditer("\n", self.code)]
        self.match, self.parents = gradle_bracket_table(self.shape, label)
        self.names: set[str] = set()
        self._seen_bundles: set[str] = set()
        # Names declared through a test configuration; `names` holds the rest.
        self.test_names: set[str] = set()
        self._forbidden()
        self._shadowing()
        self._repositories()
        self._top_level()
        self.includes: list[tuple[str, int]] = []
        self._include_builds()
        for match in MAVEN_BLOCK_START.finditer(self.shape):
            open_index = match.end() - 1
            self._check_block_parent(open_index, match.group("kind"))
            body = (open_index + 1, self.match[open_index])
            if match.group("kind") == "plugins":
                self._plugins_block(*body)
            else:
                self._dependency_statements(*body)

    # -- helpers -----------------------------------------------------------

    def line(self, offset: int) -> int:
        return bisect.bisect_right(self.line_starts, offset)

    def fail(self, offset: int, message: str) -> PolicyError:
        return PolicyError(f"{self.label}:{self.line(offset)}: {message}")

    def where(self, offset: int) -> str:
        return f"{self.label}:{self.line(offset)}"

    def _literal(self, offset: int) -> tuple[str, int]:
        """Read the string literal starting at ``offset``; return value, end."""

        end = self.shape.index('"', offset + 1) + 1
        return self.code[offset + 1 : end - 1], end

    def _trim(self, begin: int, end: int) -> tuple[int, int]:
        while begin < end and self.shape[begin].isspace():
            begin += 1
        while end > begin and self.shape[end - 1].isspace():
            end -= 1
        return begin, end

    def _split(self, start: int, end: int) -> list[tuple[int, int]]:
        spans: list[tuple[int, int]] = []
        begin = index = start
        while index < end:
            found = MAVEN_ARGUMENT_BREAK.search(self.shape, index, end)
            if found is None:
                break
            if found.group() == ",":
                spans.append((begin, found.start()))
                begin = index = found.end()
            else:
                index = self.match[found.start()] + 1
        spans.append((begin, end))
        trimmed = [self._trim(*span) for span in spans]
        return [span for span in trimmed if span[0] < span[1]]

    def _statements(self, start: int, end: int) -> list[tuple[int, int]]:
        spans: list[tuple[int, int]] = []
        begin = index = start
        while index < end:
            found = MAVEN_STATEMENT_BREAK.search(self.shape, index, end)
            if found is None:
                break
            if found.group() in "\n;":
                spans.append((begin, found.start()))
                begin = index = found.end()
            elif found.group() in "({[":
                index = self.match[found.start()] + 1
            else:
                raise self.fail(found.start(), "unbalanced brackets")
        spans.append((begin, end))
        trimmed = [self._trim(*span) for span in spans]
        return [span for span in trimmed if span[0] < span[1]]

    # -- whole-file checks -------------------------------------------------

    def _forbidden(self) -> None:
        code = MAVEN_REVIEWED_EXTENSION_USES.sub(
            lambda found: " " * len(found.group()), self.code
        )
        code = MAVEN_REVIEWED_CONFIGURATION_USES.sub(
            lambda found: " " * len(found.group()), code
        )
        code = MAVEN_REVIEWED_CLASS_LITERALS.sub(
            lambda found: " " * len(found.group()), code
        )
        allowed_scopes = MAVEN_REVIEWED_SCOPE_BLOCKS.get(self.label, frozenset())
        for found in MAVEN_FORBIDDEN_CODE.finditer(code):
            if found.group() in allowed_scopes:
                continue
            raise self.fail(found.start(), f"forbidden construct {found.group()!r}")
        allowed_versions: set[int] = set()
        for found in MAVEN_REVIEWED_TOOL_VERSION.finditer(self.shape):
            allowed_versions.add(found.start() + found.group(0).index("toolVersion"))
            literal = self._literal(found.start("version") - 1)[0]
            maven_version(literal, self.where(found.start()))
        for found in re.finditer(r"(?<![\w$])toolVersion(?![\w$])", self.shape):
            if found.start() not in allowed_versions:
                raise self.fail(
                    found.start(),
                    "forbidden construct 'toolVersion' (only a literal inside a "
                    "`jacoco { }` block is reviewed)",
                )
        for found in MAVEN_FORBIDDEN_SHAPE.finditer(self.shape):
            raise self.fail(
                found.start(),
                f"unsupported construct {self.code[found.start() : found.end()]!r}",
            )

    def _shadowing(self) -> None:
        found = MAVEN_SHADOW_DECLARATION.search(self.shape)
        if found is not None:
            raise self.fail(
                found.start(), f"declaration shadows a reserved name: {found.group()!r}"
            )

    def _top_level(self) -> None:
        """Read `group` and `rootProject.name` from depth-0 statements only."""

        self.group: str | None = None
        self.root_name: str | None = None
        for begin, end in self._statements(0, len(self.shape)):
            text = self.shape[begin:end]
            if found := re.fullmatch(r'group\s*=\s*(?P<v>"x*")', text):
                self.group = self._literal(begin + found.start("v"))[0]
            elif found := re.fullmatch(
                r'rootProject\s*\.\s*name\s*=\s*(?P<v>"x*")', text
            ):
                self.root_name = self._literal(begin + found.start("v"))[0]

    def _check_block_parent(self, open_index: int, kind: str) -> None:
        parent = self.parents[open_index]
        if parent == -1:
            return
        if self.shape[parent] == "{":
            head = self.shape[max(0, parent - 40) : parent].rstrip()
            name = re.search(r"([A-Za-z]+)$", head)
            if name and name.group(1) in MAVEN_BLOCK_PARENTS:
                return
        raise self.fail(
            open_index,
            f"a `{kind}` block must be at file top level or directly inside "
            "buildscript/pluginManagement/dependencyResolutionManagement/"
            "allprojects/subprojects",
        )

    def _include_builds(self) -> None:
        """Collect `includeBuild("literal")` calls (settings scripts only)."""

        reviewed = MAVEN_REVIEWED_INCLUDE_BUILDS.get(self.label, frozenset())
        for found in re.finditer(r"(?<![\w.$])includeBuild\s*\(", self.shape):
            open_index = found.end() - 1
            if not self.label.endswith("settings.gradle.kts"):
                raise self.fail(
                    found.start(), "includeBuild is only allowed in settings scripts"
                )
            close = self.match[open_index]
            args = self._split(open_index + 1, close)
            if len(args) != 1 or not re.fullmatch(
                r'"x*"', self.shape[args[0][0] : args[0][1]]
            ):
                raise self.fail(found.start(), "includeBuild needs one literal path")
            path = self._literal(args[0][0])[0]
            rest_begin = close + 1
            while rest_begin < len(self.shape) and self.shape[rest_begin] in " \t":
                rest_begin += 1
            if self.shape.startswith("{", rest_begin):
                for begin, end in self._statements(
                    rest_begin + 1, self.match[rest_begin]
                ):
                    if not re.fullmatch(r'name\s*=\s*"x*"', self.shape[begin:end]):
                        raise self.fail(begin, "includeBuild closure may only set name")
            elif rest_begin < len(self.shape) and self.shape[rest_begin] not in "\n;}":
                raise self.fail(rest_begin, "unsupported text after includeBuild(...)")
            if path in reviewed:
                continue
            self.includes.append((path, found.start()))

    def _repositories(self) -> None:
        reviewed = MAVEN_REVIEWED_REPOSITORY_ENTRIES.get(self.label, frozenset())
        for found in MAVEN_REPOSITORIES_START.finditer(self.shape):
            open_index = found.end() - 1
            self._check_block_parent(open_index, "repositories")
            for begin, end in self._statements(open_index + 1, self.match[open_index]):
                entry = self.code[begin:end].strip()
                if (
                    entry not in MAVEN_ALLOWED_REPOSITORY_ENTRIES
                    and entry not in reviewed
                ):
                    raise self.fail(begin, f"repository entry {entry!r} is not allowed")

    def _coordinate(self, value: str, offset: int) -> None:
        self.names.add(maven_coordinate(value, self.where(offset)))

    # -- plugins { ... } ---------------------------------------------------

    def _add_plugin(self, plugin_id: str, offset: int) -> None:
        if not MAVEN_SEGMENT.fullmatch(plugin_id):
            raise self.fail(offset, f"dynamic or invalid plugin id {plugin_id!r}")
        if plugin_id in GRADLE_BUILTIN_PLUGINS:
            return  # id("java") is the same built-in as bare `java`
        self.names.add(f"plugin:{plugin_id}")

    def _plugin_tail(self, begin: int, end: int) -> None:
        tail = self.shape[begin:end]
        found = re.fullmatch(
            r'(?:\s+version\s+(?P<version>"x*"))?(?:\s+apply\s+(?:true|false))?\s*',
            tail,
        )
        if found is None:
            raise self.fail(begin, f"unsupported plugin modifier {tail.strip()!r}")
        if found.group("version"):
            value, _ = self._literal(begin + found.start("version"))
            maven_version(value, self.where(begin))

    def _plugins_block(self, start: int, end: int) -> None:
        for begin, stop in self._statements(start, end):
            text = self.shape[begin:stop]
            if found := re.match(r'id\s*\(\s*(?="x*"\s*\))', text):
                value, after = self._literal(begin + found.end())
                self._add_plugin(value, begin)
                close = self.shape.index(")", after) + 1
            elif found := re.match(r'kotlin\s*\(\s*(?="x*"\s*\))', text):
                value, after = self._literal(begin + found.end())
                if not re.fullmatch(r"[A-Za-z]\w*(?:\.[A-Za-z]\w*)*", value):
                    raise self.fail(begin, f"unsupported kotlin() plugin {value!r}")
                self.names.add(f"plugin:org.jetbrains.kotlin.{value}")
                close = self.shape.index(")", after) + 1
            elif found := re.match(r"alias\s*\(\s*libs\.plugins\.([\w.]+)\s*\)", text):
                catalog = self._catalog(begin)
                if found.group(1) not in catalog.plugins:
                    raise self.fail(
                        begin, f"libs.plugins.{found.group(1)} is not in the catalog"
                    )
                self.names.add(catalog.plugins[found.group(1)])
                close = begin + found.end()
            elif found := re.match(r"`?([A-Za-z][\w-]*)`?(?=\s|\Z)", text):
                name = found.group(1)
                if name in GRADLE_TRACKED_BUILTIN_PLUGINS:
                    self.names.add(f"plugin:{name}")
                elif name not in GRADLE_BUILTIN_PLUGINS:
                    raise self.fail(begin, f"unknown plugin declaration {name!r}")
                close = begin + found.end()
            else:
                raise self.fail(
                    begin, f"unsupported plugin declaration {text.strip()!r}"
                )
            self._plugin_tail(close, stop)

    def _catalog(self, offset: int) -> MavenCatalog:
        if self.catalog is None:
            raise self.fail(
                offset, "uses `libs.` but no gradle/libs.versions.toml is tracked"
            )
        return self.catalog

    # -- dependencies { ... } ----------------------------------------------

    def _dependency_statements(self, start: int, end: int) -> None:
        for begin, stop in self._statements(start, end):
            text = self.shape[begin:stop]
            if found := re.match(r"constraints\s*\{", text):
                inner = begin + found.end() - 1
                if self.match[inner] + 1 != stop:
                    raise self.fail(begin, "unsupported text after constraints block")
                self._dependency_statements(inner + 1, self.match[inner])
            elif found := re.match(r"([A-Za-z_]\w*)\s*\(", text):
                self._configuration_call(found.group(1), begin + found.end() - 1, stop)
            else:
                raise self.fail(
                    begin, f"unsupported dependency statement {text.strip()!r}"
                )

    def _configuration_call(self, name: str, open_index: int, stop: int) -> None:
        close = self.match[open_index]
        arguments = self._split(open_index + 1, close)
        if name == "add":
            first = arguments[:1]
            if not first or not re.fullmatch(
                r'"x+"', self.shape[first[0][0] : first[0][1]]
            ):
                raise self.fail(open_index, "add() needs a literal configuration name")
            if not MAVEN_IDENTIFIER.fullmatch(self._literal(first[0][0])[0]):
                raise self.fail(open_index, "add() needs a plain configuration name")
            arguments = arguments[1:]
        configuration = (
            self._literal(self._split(open_index + 1, close)[0][0])[0]
            if name == "add"
            else name
        )
        test_scope = (
            configuration in MAVEN_TEST_CONFIGURATIONS
            and MAVEN_CLASSPATH_WIDENING.search(self.code) is None
        )
        if test_scope:
            # Collect into the test set. Bundles are remembered per set, or a
            # bundle first seen by a test would be skipped for main code.
            main_names, self.names = self.names, self.test_names
            main_bundles, self._seen_bundles = self._seen_bundles, set()
        try:
            self._arguments(arguments, open_index)
        finally:
            if test_scope:
                self.names = main_names
                self._seen_bundles = main_bundles
        rest_begin, rest_end = self._trim(close + 1, stop)
        if rest_begin == rest_end:
            return
        if self.shape[rest_begin] != "{" or self.match[rest_begin] + 1 != rest_end:
            raise self.fail(rest_begin, "unsupported text after a dependency")
        self._closure(rest_begin + 1, self.match[rest_begin])

    def _closure(self, start: int, end: int) -> None:
        for begin, stop in self._statements(start, end):
            text = self.shape[begin:stop]
            if re.fullmatch(r"(?:isTransitive|isChanging)\s*=\s*(?:true|false)", text):
                continue
            if found := re.fullmatch(r"(exclude)\s*\(", text[: text.find("(") + 1]):
                open_index = begin + found.end() - 1
                if self.match[open_index] + 1 != stop:
                    raise self.fail(begin, "unsupported exclude() form")
                for a_begin, a_end in self._split(
                    open_index + 1, self.match[open_index]
                ):
                    if not re.fullmatch(
                        r'(?:group|module)\s*=\s*"x*"', self.shape[a_begin:a_end]
                    ):
                        raise self.fail(
                            a_begin, "exclude() takes literal group/module only"
                        )
                continue
            if re.fullmatch(r'because\s*\(\s*"x*"\s*\)', text):
                continue
            raise self.fail(begin, f"unsupported dependency option {text.strip()!r}")

    def _arguments(self, arguments: list[tuple[int, int]], origin: int) -> None:
        named = [
            re.match(r"([A-Za-z_]\w*)\s*=(?!=)\s*", self.shape[b:e])
            for b, e in arguments
        ]
        if not any(named):
            for begin, end in arguments:
                self._expression(begin, end)
            return
        if not all(named):
            raise self.fail(origin, "cannot mix named and positional arguments")
        values: dict[str, str] = {}
        for (begin, end), found in zip(arguments, named, strict=True):
            key = found.group(1)
            if key in values or key not in {
                "group",
                "name",
                "version",
                "classifier",
                "ext",
                "configuration",
            }:
                raise self.fail(begin, f"unsupported or repeated map key {key!r}")
            value_begin = begin + found.end()
            if (
                not self.shape.startswith('"', value_begin)
                or self._literal(value_begin)[1] != end
            ):
                raise self.fail(
                    begin, f"map value for {key!r} must be a literal string"
                )
            values[key] = self._literal(value_begin)[0]
        if "group" not in values or "name" not in values:
            raise self.fail(origin, "a map dependency needs both group and name")
        coordinate = f"{values['group']}:{values['name']}"
        if "version" in values:
            coordinate += f":{values['version']}"
        self._coordinate(coordinate, origin)

    def _expression(self, begin: int, end: int) -> None:
        begin, end = self._trim(begin, end)
        if begin >= end:
            raise self.fail(begin, "empty dependency argument")
        text = self.shape[begin:end]
        if text[0] == '"':
            value, after = self._literal(begin)
            if after != end:
                raise self.fail(
                    begin, "string concatenation is not a literal coordinate"
                )
            self._coordinate(value, begin)
            return
        if found := re.match(r"([A-Za-z_]\w*)\s*\(", text):
            function = found.group(1)
            open_index = begin + found.end() - 1
            close = self.match[open_index]
            if close + 1 != end:
                raise self.fail(begin, f"unsupported expression after {function}(...)")
            inner = self._split(open_index + 1, close)
            if function in ("platform", "enforcedPlatform", "testFixtures"):
                if len(inner) != 1:
                    raise self.fail(begin, f"{function}() takes one argument")
                self._expression(*inner[0])
            elif function == "kotlin":
                self._kotlin_shorthand(inner, begin)
            elif function in MAVEN_LOCAL_FUNCTIONS:
                for a_begin, a_end in inner:
                    if not re.fullmatch(
                        r'(?:[A-Za-z_]\w*\s*=\s*)?"x*"', self.shape[a_begin:a_end]
                    ):
                        raise self.fail(
                            a_begin, f"{function}() takes literal strings only"
                        )
            else:
                raise self.fail(
                    begin, f"unsupported dependency function {function}(...)"
                )
            return
        expression = re.sub(r"\.get\(\)\Z", "", text)
        if expression.startswith("libs."):
            self._catalog_reference(expression, begin)
        elif expression in MAVEN_KNOWN_ACCESSORS:
            self.names.update(MAVEN_KNOWN_ACCESSORS[expression])
        else:
            raise self.fail(
                begin,
                f"unsupported dependency expression {expression!r} "
                "(identifiers are never resolved)",
            )

    def _kotlin_shorthand(self, inner: list[tuple[int, int]], begin: int) -> None:
        if not 1 <= len(inner) <= 2 or not re.fullmatch(
            r'"x+"', self.shape[inner[0][0] : inner[0][1]]
        ):
            raise self.fail(begin, "kotlin() needs a literal module name")
        module = self._literal(inner[0][0])[0]
        if not MAVEN_IDENTIFIER.fullmatch(module.replace("-", "_")):
            raise self.fail(begin, f"invalid kotlin() module {module!r}")
        if len(inner) == 2:
            if not re.fullmatch(r'"x+"', self.shape[inner[1][0] : inner[1][1]]):
                raise self.fail(begin, "kotlin() version must be a literal")
            maven_version(self._literal(inner[1][0])[0], self.where(begin))
        self.names.add(f"org.jetbrains.kotlin:kotlin-{module}")

    def _catalog_reference(self, expression: str, begin: int) -> None:
        catalog = self._catalog(begin)
        path = expression[len("libs.") :]
        if path.startswith("bundles."):
            bundle = path[len("bundles.") :]
            if bundle not in catalog.bundle_names:
                raise self.fail(begin, f"{expression} is not a bundle in the catalog")
            if bundle not in self._seen_bundles:
                self._seen_bundles.add(bundle)
                self.names.update(catalog.bundle_names[bundle])
        elif path in catalog.libraries:
            self.names.add(catalog.libraries[path])
        else:
            raise self.fail(begin, f"{expression} is not a library in the catalog")


def maven_source_error(path: str) -> str | None:
    """Why a tracked path under the Maven scan is refused outright, if it is."""

    parts = PurePosixPath(path).parts
    if "buildSrc" in parts or "build-logic" in parts:
        return "buildSrc/build-logic sources are not supported by the policy"
    name = parts[-1]
    if name.endswith(".gradle"):
        return "Groovy build scripts are not supported by the policy; use .gradle.kts"
    if name.endswith(".gradle.kts"):
        if "src" in parts[:-1]:
            return "precompiled script plugins are not supported by the policy"
        return None
    if name in (
        "libs.versions.toml",
        "gradle-wrapper.properties",
        "gradle.properties",
        "gradle-daemon-jvm.properties",
    ):
        return None
    return "unexpected file under the Maven scan"


def git_maven_manifests(root: Path) -> list[Path]:
    """Return every tracked Gradle script, catalog and build-logic file."""

    result = subprocess.run(
        ["git", "ls-files", "-z", "--", *MAVEN_MANIFEST_PATHSPECS],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return sorted(
        root / raw_path.decode("utf-8", errors="surrogateescape")
        for raw_path in result.stdout.split(b"\0")
        if raw_path
    )


def git_index_texts(root: Path, manifests: Iterable[Path]) -> dict[Path, str]:
    """Read tracked files from the Git index (never the working tree).

    Symlinks, unmerged entries, oversized files and non-UTF-8 text are
    PolicyErrors: the policy refuses to guess about content it cannot read
    exactly as Git stores it.
    """

    wanted = {path.relative_to(root).as_posix(): path for path in manifests}
    if not wanted:
        # `git ls-files --` with no pathspec would list the whole repository.
        return {}
    listing = subprocess.run(
        [
            "git",
            "ls-files",
            "-s",
            "-z",
            "--",
            *(f":(literal){path}" for path in wanted),
        ],
        cwd=root,
        check=True,
        capture_output=True,
    ).stdout
    objects: list[tuple[str, str]] = []
    for entry in listing.split(b"\0"):
        if not entry:
            continue
        meta, _, raw_path = entry.partition(b"\t")
        mode, sha, stage = meta.decode().split()
        display = raw_path.decode("utf-8", errors="surrogateescape")
        if stage != "0":
            raise PolicyError(f"{display}: unmerged index entry")
        if mode not in ("100644", "100755"):
            raise PolicyError(
                f"{display}: only regular files are supported (mode {mode})"
            )
        objects.append((display, sha))
    texts: dict[Path, str] = {}
    if not objects:
        return texts
    output = subprocess.run(
        ["git", "cat-file", "--batch"],
        cwd=root,
        check=True,
        capture_output=True,
        input="".join(f"{sha}\n" for _, sha in objects).encode(),
    ).stdout
    offset = 0
    for display, _ in objects:
        header_end = output.index(b"\n", offset)
        header = output[offset:header_end].split()
        size = int(header[2])
        if len(header) != 3 or header[1] != b"blob" or size > MAVEN_MAX_BYTES:
            raise PolicyError(
                f"{display}: not a readable blob under {MAVEN_MAX_BYTES} bytes"
            )
        start = header_end + 1
        try:
            texts[wanted[display]] = output[start : start + size].decode("utf-8")
        except UnicodeDecodeError as error:
            raise PolicyError(f"{display}: not valid UTF-8: {error}") from error
        offset = start + size + 1
    return texts


MAVEN_WRAPPER_URL = re.compile(
    r"https\\://services\.gradle\.org/distributions/"
    r"gradle-(?P<version>[0-9]+(?:\.[0-9]+)*)-(?:bin|all)\.zip"
)
MAVEN_PROPERTY_ASSIGNMENT = re.compile(r"([^\s=:]+)\s*[=:]\s*(.*)")


def maven_properties(text: str, label: str) -> dict[str, str]:
    """Parse a Java .properties file strictly: no continuations, no duplicates."""

    values: dict[str, str] = {}
    for number, line in enumerate(text.splitlines(), 1):
        stripped = line.strip()
        if not stripped or stripped[0] in "#!":
            continue
        if stripped.endswith("\\"):
            raise PolicyError(f"{label}:{number}: line continuations are not supported")
        found = MAVEN_PROPERTY_ASSIGNMENT.fullmatch(stripped)
        if found is None or found.group(1) in values:
            raise PolicyError(f"{label}:{number}: malformed or repeated property")
        values[found.group(1)] = found.group(2).strip()
    return values


def maven_check_properties(name: str, text: str, label: str) -> str | None:
    """Check the Gradle properties files; return a wrapper's Gradle version.

    gradle-wrapper.properties: distributionUrl must point at
    services.gradle.org/distributions/gradle-N-(bin|all).zip and
    distributionSha256Sum (a SHA-256) is required. The returned version is
    recorded in the inventory as `gradle-dist:<version>`, so a wrapper bump is
    a reviewable allowlist change. The wrapper jar and gradlew themselves are
    not inspected (documented gap).
    gradle-daemon-jvm.properties: no `toolchainUrl.*` keys.
    gradle.properties: no backslashes (escapes are not decoded, so a key or
    value cannot be spelled to evade the checks), no JVM agents or boot
    classpath, no proxy/ssl system properties, no dependency-verification or
    java-installation switches.
    """

    values = maven_properties(text, label)
    if name == "gradle-wrapper.properties":
        url = values.get("distributionUrl")
        found = MAVEN_WRAPPER_URL.fullmatch(url) if url is not None else None
        if found is None:
            raise PolicyError(
                f"{label}: distributionUrl must be "
                "https://services.gradle.org/distributions/gradle-N-(bin|all).zip"
            )
        digest = values.get("distributionSha256Sum")
        if digest is None or not re.fullmatch(r"[0-9a-fA-F]{64}", digest):
            raise PolicyError(
                f"{label}: distributionSha256Sum (64 hex digits) is required"
            )
        return found.group("version")
    for key, value in values.items():
        if "\\" in key or "\\" in value:
            raise PolicyError(f"{label}: backslashes are not allowed in {key!r}")
        if name == "gradle-daemon-jvm.properties":
            if key.startswith("toolchainUrl"):
                raise PolicyError(f"{label}: {key} is not allowed")
            continue
        if (
            key.startswith(
                ("org.gradle.java.installations.", "systemProp.javax.net.ssl")
            )
            or key == "org.gradle.dependency.verification"
        ):
            raise PolicyError(f"{label}: {key} is not allowed")
        if key.lower().endswith("jvmargs") and re.search(
            r"-javaagent|-agentlib|-agentpath|-Xbootclasspath|-Xshare|-XX:\+?Flight"
            r"|-D[^\s=]*proxy|-Djavax\.net\.ssl",
            value,
            re.IGNORECASE,
        ):
            raise PolicyError(
                f"{label}: {key} may not load agents, the boot classpath, "
                "proxy or TLS settings"
            )
        if key.startswith("systemProp.") and re.search(
            r"proxy|repo|url", key, re.IGNORECASE
        ):
            raise PolicyError(f"{label}: {key} is not allowed")
    return None


def maven_resolve_include(display: str, path: str, tracked_dirs: set[str]) -> str:
    """Resolve an includeBuild path to a tracked in-repository directory."""

    if path.startswith("/") or "\\" in path or re.match(r"[A-Za-z]:", path):
        raise PolicyError(f"includeBuild path {path!r} must be relative")
    parent = PurePosixPath(display).parent.as_posix()
    resolved = posixpath.normpath(posixpath.join(parent, path))
    if resolved == ".." or resolved.startswith(("../", "/")):
        raise PolicyError(f"includeBuild path {path!r} leaves the repository")
    if resolved not in tracked_dirs:
        raise PolicyError(f"includeBuild path {path!r} is not a tracked Gradle build")
    return resolved


def maven_guarded(display: str, factory: Any, *arguments: Any) -> Any:
    """Run a parser; any unexpected failure becomes a PolicyError naming the file."""

    try:
        return factory(*arguments)
    except PolicyError:
        raise
    except Exception as error:  # fail closed on parser bugs, never crash open
        raise PolicyError(
            f"{display}: unexpected parser failure ({type(error).__name__}: {error})"
        ) from error


def build_maven_inventory(
    root: Path,
    manifests: Iterable[Path],
    documents: Mapping[Path, str] | None = None,
    ledger: ScopeLedger | None = None,
) -> dict[str, list[str]]:
    """Map every external Maven coordinate and plugin id to its sources.

    ``documents`` carries the file contents (the CLI passes the Git index);
    without it the files are read from disk, which the unit tests use.
    """

    manifest_list = list(manifests)
    for manifest in manifest_list:
        display = manifest.relative_to(root).as_posix()
        problem = maven_source_error(display)
        if problem is not None:
            raise PolicyError(f"{display}: {problem}")
    if documents is None:
        documents = {}
        for manifest in manifest_list:
            try:
                data = manifest.read_bytes()
                if len(data) > MAVEN_MAX_BYTES:
                    raise PolicyError(
                        f"{manifest}: larger than {MAVEN_MAX_BYTES} bytes"
                    )
                documents[manifest] = data.decode("utf-8")
            except (OSError, UnicodeDecodeError) as error:
                raise PolicyError(f"cannot read {manifest}: {error}") from error
    tracked = {path.relative_to(root).as_posix() for path in manifest_list}
    tracked_dirs = {
        PurePosixPath(path).parent.as_posix()
        for path in tracked
        if path.endswith(("settings.gradle.kts", "build.gradle.kts"))
    }
    catalogs: dict[str, MavenCatalog] = {}
    scripts: dict[str, MavenScript] = {}
    distributions: dict[str, str] = {}

    for manifest in manifest_list:
        display = manifest.relative_to(root).as_posix()
        text = documents[manifest]
        if len(text) > MAVEN_MAX_BYTES:
            raise PolicyError(f"{display}: larger than {MAVEN_MAX_BYTES} bytes")
        maven_check_characters(text, display)
        if manifest.name == "libs.versions.toml":
            catalogs[display] = maven_guarded(display, MavenCatalog, text, display)
        elif manifest.name.endswith(".properties"):
            version = maven_check_properties(manifest.name, text, display)
            if version is not None:
                distributions[display] = f"gradle-dist:{version}"
    for manifest in manifest_list:
        display = manifest.relative_to(root).as_posix()
        if not manifest.name.endswith(".gradle.kts"):
            continue
        catalog = None
        directory = manifest.parent.relative_to(root)
        for parent in (directory, *directory.parents):
            candidate = (parent / "gradle" / "libs.versions.toml").as_posix()
            if candidate in tracked:
                catalog = catalogs[candidate]
                break
        scripts[display] = maven_guarded(
            display, MavenScript, documents[manifest], display, catalog
        )

    # Local names. A project is local only if a tracked settings script
    # includeBuild()s its directory, its own build.gradle.kts (exact name)
    # declares the in-repo group at top level, and the coordinate's name is the
    # directory name or that directory's own rootProject.name.
    local_names: set[str] = set()
    for display, script in scripts.items():
        if not display.endswith("settings.gradle.kts"):
            continue
        for path, offset in script.includes:
            try:
                included = maven_resolve_include(display, path, tracked_dirs)
            except PolicyError as error:
                raise PolicyError(
                    f"{display}:{script.line(offset)}: {error}"
                ) from error
            build = scripts.get(
                f"{included}/build.gradle.kts"
                if included != "."
                else "build.gradle.kts"
            )
            if build is None or build.group != MAVEN_LOCAL_GROUP:
                continue
            local_names.add(PurePosixPath(included).name)
            settings = scripts.get(
                f"{included}/settings.gradle.kts"
                if included != "."
                else "settings.gradle.kts"
            )
            if settings is not None and settings.root_name:
                local_names.add(settings.root_name)

    inventory: dict[str, set[str]] = {}

    def record(
        names: Iterable[str], display_path: str, test_scope: bool = False
    ) -> None:
        for name in names:
            group, _, artifact = name.partition(":")
            if name in MAVEN_REVIEWED_LOCAL_COORDINATES or (
                group == MAVEN_LOCAL_GROUP and artifact in local_names
            ):
                continue
            inventory.setdefault(name, set()).add(display_path)
            if ledger is not None:
                ledger.note(name, test_scope=test_scope)

    for display, distribution in distributions.items():
        record([distribution], display)
    # A catalog only names libraries; how scripts use them decides their scope.
    # An unused entry is gated.
    used_by_tests = set().union(*(script.test_names for script in scripts.values()))
    for display, catalog in catalogs.items():
        declared = set(catalog.names())
        record(declared - used_by_tests, display)
        record(declared & used_by_tests, display, test_scope=True)
    for display, script in scripts.items():
        record(script.names, display)
        record(script.test_names, display, test_scope=True)
    return {name: sorted(paths) for name, paths in sorted(inventory.items())}


def validate_allowlist(
    document: Any, label: str, ecosystem: str = "cargo"
) -> list[str]:
    """Structurally validate an allowlist JSON document."""

    if not isinstance(document, Mapping):
        raise PolicyError(f"{label} must contain a JSON object")
    if document.get("schema_version") != 1 or document.get("ecosystem") != ecosystem:
        raise PolicyError(f"{label} must be a schema_version 1 {ecosystem} allowlist")
    names = document.get("allowed_dependency_names")
    if not isinstance(names, list) or not all(
        isinstance(name, str) and name for name in names
    ):
        raise PolicyError(f"{label} allowed_dependency_names must be strings")
    if names != sorted(set(names)):
        raise PolicyError(f"{label} allowed_dependency_names must be sorted and unique")
    return names


def load_allowlist(path: Path, ecosystem: str = "cargo") -> list[str]:
    """Load and structurally validate the checked dependency-name allowlist."""

    try:
        document = json.loads(
            path.read_text(encoding="utf-8"),
            object_pairs_hook=unique_json_object,
        )
    except (OSError, json.JSONDecodeError) as error:
        raise PolicyError(f"cannot read {path}: {error}") from error
    return validate_allowlist(document, str(path), ecosystem)


def load_base_allowlist(
    root: Path, ref: str, path: Path, ecosystem: str = "cargo"
) -> list[str] | None:
    """Load the allowlist at a trusted Git ref, if that ref predates the gate."""

    revision = subprocess.run(
        ["git", "rev-parse", "--verify", ref],
        cwd=root,
        check=False,
        capture_output=True,
        text=True,
    )
    if revision.returncode != 0:
        raise PolicyError(f"cannot resolve dependency-policy base ref {ref!r}")
    listing = subprocess.run(
        ["git", "ls-tree", "--name-only", ref, "--", path.as_posix()],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    )
    if not listing.stdout.strip():
        return None
    result = subprocess.run(
        ["git", "show", f"{ref}:{path.as_posix()}"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    )
    try:
        document = json.loads(
            result.stdout,
            object_pairs_hook=unique_json_object,
        )
    except json.JSONDecodeError as error:
        raise PolicyError(f"cannot read {ref}:{path}: {error}") from error
    return validate_allowlist(document, f"{ref}:{path}", ecosystem)


# ---- test-only records -------------------------------------------------
#
# Exempt does not mean invisible.  Every test-only name outside the allowlist
# has one small file saying what it is.  One file per name, so two branches
# adding two reference crates never conflict.

TEST_ONLY_DIRECTORY = Path("code/specs/data/third-party-dependencies/test-only")
TEST_ONLY_FIELDS = ("ecosystem", "name", "version", "source", "license")


def test_only_record_path(ecosystem: str, name: str) -> Path:
    """Where the record for ``name`` lives, relative to the repository."""

    slug = name.replace("/", "__").replace(":", "__")
    return TEST_ONLY_DIRECTORY / ecosystem / f"{slug}.json"


def load_test_only_records(root: Path, ecosystem: str) -> set[str]:
    """Validate every record of one ecosystem and return the recorded names."""

    names: set[str] = set()
    for path in sorted((root / TEST_ONLY_DIRECTORY / ecosystem).glob("*.json")):
        try:
            document = json.loads(
                path.read_text(encoding="utf-8"),
                object_pairs_hook=unique_json_object,
            )
        except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
            raise PolicyError(f"cannot read {path}: {error}") from error
        if not isinstance(document, Mapping) or document.get("schema_version") != 1:
            raise PolicyError(f"{path} must be a schema_version 1 record")
        for field in TEST_ONLY_FIELDS:
            value = document.get(field)
            if not isinstance(value, str) or not value.strip():
                raise PolicyError(f"{path} needs a non-empty {field!r}")
        if document["ecosystem"] != ecosystem:
            raise PolicyError(f"{path} records the wrong ecosystem")
        expected = test_only_record_path(ecosystem, document["name"]).name
        if path.name != expected:
            raise PolicyError(f"{path}: the file name must be {expected}")
        names.add(document["name"])
    return names


def policy_differences(
    inventory: Mapping[str, list[str]], allowed_names: Iterable[str]
) -> tuple[list[str], list[str]]:
    """Return newly introduced and stale allowlist names."""

    present = set(inventory)
    allowed = set(allowed_names)
    return sorted(present - allowed), sorted(allowed - present)


def render_failure(
    inventory: Mapping[str, list[str]],
    unknown: list[str],
    stale: list[str],
    allowlist_growth: list[str],
    ecosystem: str = "cargo",
    unrecorded: Iterable[str] = (),
    stale_records: Iterable[str] = (),
) -> str:
    lines = [f"{ecosystem} third-party dependency policy failed."]
    if unrecorded := list(unrecorded):
        lines.append("Test-only dependencies need a record (version, source, license):")
        lines.extend(
            f"  {name}: {test_only_record_path(ecosystem, name).as_posix()}"
            for name in unrecorded
        )
    if stale_records := list(stale_records):
        lines.append("Delete each stale test-only record:")
        lines.extend(f"  stale test-only record: {name}" for name in stale_records)
    if unknown:
        lines.append("New dependency names require explicit review:")
        for name in unknown:
            lines.append(f"  {name}: {', '.join(inventory[name])}")
    if stale:
        lines.append("Removed dependency names must be deleted from the allowlist:")
        lines.extend(f"  {name}" for name in stale)
    if allowlist_growth:
        lines.append("The approved dependency set may only shrink:")
        lines.extend(f"  {name}" for name in allowlist_growth)
    return "\n".join(lines)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("check", "inventory"))
    parser.add_argument(
        "--ecosystem",
        choices=(
            "cargo",
            "npm",
            "npm-tools",
            "python",
            "python-tools",
            "ruby",
            "go",
            "go-tools",
            "elixir",
            "elixir-tools",
            "maven",
        ),
        default="cargo",
    )
    parser.add_argument(
        "--root", type=Path, default=Path(__file__).resolve().parents[2]
    )
    parser.add_argument("--allowlist", type=Path)
    parser.add_argument(
        "--base-ref",
        default=os.environ.get("THIRD_PARTY_DEPENDENCY_BASE_REF"),
        help="trusted Git ref whose allowlist is the monotone upper bound",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    root = args.root.resolve()
    ledger = ScopeLedger()
    try:
        if args.ecosystem == "cargo":
            manifests = git_cargo_manifests(root)
            inventory = build_inventory(root, manifests, ledger)
            input_count = len(manifests)
            input_label = "manifests"
        elif args.ecosystem == "npm":
            manifests = git_npm_manifests(root)
            inventory = build_npm_inventory(root, manifests, ledger)
            input_count = len(manifests)
            input_label = "manifests"
        elif args.ecosystem == "npm-tools":
            sources = git_npm_tool_sources(root)
            manifests = git_npm_manifests(root)
            inventory = build_npm_tool_inventory(root, sources, manifests)
            input_count = len(sources) + len(manifests)
            input_label = "automation inputs"
        elif args.ecosystem == "python":
            manifests = git_python_manifests(root)
            inventory = build_python_inventory(root, manifests, ledger)
            input_count = len(manifests)
            input_label = "manifests"
        elif args.ecosystem == "python-tools":
            sources = git_python_tool_sources(root)
            manifests = git_npm_manifests(root)
            inventory = build_python_tool_inventory(root, sources, manifests)
            input_count = len(sources) + len(manifests)
            input_label = "automation inputs"
        elif args.ecosystem == "ruby":
            manifests = git_ruby_manifests(root)
            inventory = build_ruby_inventory(root, manifests, ledger)
            input_count = len(manifests)
            input_label = "manifests"
        elif args.ecosystem == "go":
            manifests = git_go_manifests(root)
            inventory = build_go_inventory(root, manifests)
            input_count = len(manifests)
            input_label = "manifests"
        elif args.ecosystem == "go-tools":
            sources = git_go_tool_sources(root)
            manifests = git_npm_manifests(root)
            inventory = build_go_tool_inventory(root, sources, manifests)
            input_count = len(sources) + len(manifests)
            input_label = "automation inputs"
        elif args.ecosystem == "elixir":
            manifests = git_elixir_manifests(root)
            inventory = build_elixir_inventory(root, manifests, ledger)
            input_count = len(manifests)
            input_label = "manifests"
        elif args.ecosystem == "maven":
            manifests = git_maven_manifests(root)
            for manifest in manifests:
                relative = manifest.relative_to(root).as_posix()
                problem = maven_source_error(relative)
                if problem is not None:
                    raise PolicyError(f"{relative}: {problem}")
            inventory = build_maven_inventory(
                root, manifests, git_index_texts(root, manifests), ledger
            )
            input_count = len(manifests)
            input_label = "manifests"
        else:
            sources = git_elixir_tool_sources(root)
            manifests = git_npm_manifests(root)
            inventory = build_elixir_tool_inventory(root, sources, manifests)
            input_count = len(sources) + len(manifests)
            input_label = "automation inputs"
        test_only = ledger.test_only()
        if args.ecosystem == "npm":
            test_only -= npm_leaked_names(root, manifests, ledger)
    except (PolicyError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        return 1
    if args.command == "inventory":
        document = {
            "dependency_names": sorted(inventory),
            "test_only_dependency_names": sorted(test_only),
        }
        print(json.dumps(document, indent=2))
        return 0

    allowlist_path = args.allowlist or root / DEFAULT_ALLOWLISTS[args.ecosystem]
    try:
        allowed_names = load_allowlist(allowlist_path, args.ecosystem)
        unknown, stale = policy_differences(inventory, allowed_names)
        records = load_test_only_records(root, args.ecosystem)
        unrecorded = sorted(test_only - set(allowed_names) - records)
        stale_records = sorted(records - test_only)
        unknown = [name for name in unknown if name not in test_only]
        baseline = None
        if args.base_ref:
            try:
                baseline_path = allowlist_path.resolve().relative_to(root)
            except ValueError as error:
                raise PolicyError(
                    "the allowlist must be inside the repository when --base-ref is used"
                ) from error
            baseline = load_base_allowlist(
                root, args.base_ref, baseline_path, args.ecosystem
            )
    except PolicyError as error:
        print(error, file=sys.stderr)
        return 1
    allowlist_growth = (
        sorted(set(allowed_names) - set(baseline)) if baseline is not None else []
    )
    if unknown or stale or allowlist_growth or unrecorded or stale_records:
        print(
            render_failure(
                inventory,
                unknown,
                stale,
                allowlist_growth,
                args.ecosystem,
                unrecorded,
                stale_records,
            ),
            file=sys.stderr,
        )
        return 1
    print(
        f"{args.ecosystem} dependency inventory matches "
        f"{len(allowed_names)} approved names "
        f"across {input_count} {input_label}."
    )
    if test_only:
        print(f"test-only (exempt from the gate): {', '.join(sorted(test_only))}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
