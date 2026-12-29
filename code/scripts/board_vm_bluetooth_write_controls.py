#!/usr/bin/env python3
"""Run the bounded native BLE write-waiter source mutation control.

The gate makes two isolated package-source copies: one unchanged and one with
only the actual deadline-abandonment transition removed. Both copies resolve
and build the same selected macOS no-radio integration target into independent
Cargo target directories. This script does not claim that a Linux run exercises
Objective-C or CoreBluetooth; it prints an explicit skip off macOS.
"""

from __future__ import annotations

import hashlib
import json
import os
import platform
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import tomllib
import types
import uuid
from pathlib import Path
from typing import Any

PACKAGE = "board-vm-bluetooth"
FEATURE = "macos-no-radio-tests"
TEST_TARGET = "macos_no_radio"
RUST_ROOT_REL = Path("code/packages/rust")
MUTANT_REL = Path("code/packages/rust/board-vm-bluetooth/src/macos_core_bluetooth.rs")
PASS_MARKER = "BVMS58_DEADLINE_EXIT_CONTROL=PASS"
FAIL_MARKER = (
    "BVMS58_DEADLINE_EXIT_CONTROL=FAIL assertion="
    "late success did not drain the abandoned flight"
)
TIMEOUT_SECONDS = 300
RUN_SECONDS = 30
_ACTIVE_RECEIPT_DIR: Path | None = None
_COMMAND_SEQUENCE = 0
_SUPERVISOR_RUN_COMMAND = None
_GIT_PATH: Path | None = None
_GIT_SHA256: str | None = None
_CARGO_PATH: Path | None = None
_RUSTC_PATH: Path | None = None
_CARGO_HOME: Path | None = None
_RUSTUP_HOME: Path | None = None
_RUST_TOOLCHAIN = ""
_RESOLVED_HOST = ""
_FILTER_TARGET = ""
_METADATA_ONLY = False
_APPLE_ENV: dict[str, str] = {}
_APPLE_LINKER: str | None = None
_APPROVED_CARGO_CONFIGS: dict[str, dict[str, str]] = {}
_PINNED_RUST_TOOLCHAIN_VERSION = "1.100.0"
_MUTANT_OLD = """            if deadline.expired() {
                self.state.write_flight.abandon_or_discard(flight);
                return Err(BluetoothTransportError::Link);
            }"""
_MUTANT_NEW = """            if deadline.expired() {
                // BVMS58 isolated mutant: leave the timed-out flight waiting.
                return Err(BluetoothTransportError::Link);
            }"""


def _git_environment(repo: Path) -> dict[str, str]:
    git_path = _GIT_PATH
    return {
        "PATH": os.pathsep.join([
            str(git_path.resolve().parent) if git_path else "/usr/bin",
            "/usr/bin", "/bin", "/usr/sbin", "/sbin",
        ]),
        "HOME": str((_CARGO_HOME or repo).resolve()),
        "LC_ALL": "C",
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": os.devnull,
        "GIT_TERMINAL_PROMPT": "0",
        "GIT_OPTIONAL_LOCKS": "0",
        "GIT_NO_REPLACE_OBJECTS": "1",
    }


def _select_executables(repo: Path) -> dict[str, dict[str, str]]:
    """Resolve and pin installed tools before constructing child environments."""
    global _GIT_PATH, _GIT_SHA256, _CARGO_PATH, _RUSTC_PATH, _RUSTUP_HOME, _RUST_TOOLCHAIN
    choices: dict[str, dict[str, str]] = {}
    for name in ("git", "rustup"):
        located = shutil.which(name)
        if not located:
            raise RuntimeError(f"required installed executable is unavailable: {name}")
        path = Path(located).absolute()
        resolved = path.resolve(strict=True)
        if not resolved.is_file():
            raise RuntimeError(f"selected executable is not a regular file: {path}")
        choices[name] = {
            "path": str(path), "resolved_path": str(resolved),
            "sha256": _hash_file(resolved),
        }
    _GIT_PATH = Path(choices["git"]["resolved_path"])
    _GIT_SHA256 = choices["git"]["sha256"]
    _RUSTUP_HOME = _resolve_rustup_home(os.environ.get("RUSTUP_HOME"))
    choices["rustup_home"] = {"path": str(_RUSTUP_HOME)}
    rustup = Path(choices["rustup"]["path"])
    rustup_env = {
        "PATH": os.pathsep.join([str(rustup.parent), "/usr/bin", "/bin", "/usr/sbin", "/sbin"]),
        "RUSTUP_HOME": str(_RUSTUP_HOME), "LC_ALL": "C", "LANG": "C",
    }

    def rustup_query(args: list[str]) -> str:
        try:
            result = subprocess.run(
                [str(rustup), *args], cwd=_RUSTUP_HOME, env=rustup_env,
                stdin=subprocess.DEVNULL, capture_output=True,
                timeout=20, check=False,
            )
        except (OSError, subprocess.TimeoutExpired) as error:
            raise RuntimeError(f"pinned rustup query failed: {error}") from error
        if result.returncode != 0:
            raise RuntimeError(f"pinned rustup query failed: {result.stderr.decode(errors='replace')}")
        return result.stdout.decode("utf-8", errors="strict").strip()

    active_toolchain = rustup_query(["show", "active-toolchain"]).split(" ", 1)[0]
    if not active_toolchain or any(char not in "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-" for char in active_toolchain):
        raise RuntimeError("rustup reported an invalid active toolchain name")
    if active_toolchain != _PINNED_RUST_TOOLCHAIN_VERSION and not active_toolchain.startswith(
        _PINNED_RUST_TOOLCHAIN_VERSION + "-"
    ):
        raise RuntimeError(
            f"active Rust toolchain {active_toolchain} does not match approved pin "
            f"{_PINNED_RUST_TOOLCHAIN_VERSION}"
        )
    toolchain_root = (_RUSTUP_HOME / "toolchains" / active_toolchain).resolve(strict=True)
    if not toolchain_root.is_dir():
        raise RuntimeError("the selected Rust toolchain directory is unavailable")
    _RUST_TOOLCHAIN = active_toolchain
    toolchain_bin = toolchain_root / "bin"
    for name in ("cargo", "rustc"):
        path = Path(rustup_query(["which", name, "--toolchain", active_toolchain])).resolve(strict=True)
        try:
            path.relative_to(toolchain_bin.resolve())
        except ValueError as error:
            raise RuntimeError(f"rustup selected {name} outside the pinned toolchain directory") from error
        if not path.is_file():
            raise RuntimeError(f"pinned {name} is not a regular file: {path}")
        choices[name] = {"path": str(path), "resolved_path": str(path), "sha256": _hash_file(path)}
    _CARGO_PATH = Path(choices["cargo"]["path"])
    _RUSTC_PATH = Path(choices["rustc"]["path"])
    choices["rust_toolchain"] = {"name": _RUST_TOOLCHAIN, "root": str(toolchain_root)}
    return choices


def _resolve_rustup_home(explicit: str | None, default_home: Path | None = None) -> Path:
    candidate = Path(explicit).expanduser() if explicit else (default_home or Path.home()) / ".rustup"
    try:
        resolved = candidate.resolve(strict=True)
    except OSError as error:
        raise RuntimeError(f"Rustup home is missing or unreadable: {candidate}") from error
    if not resolved.is_dir():
        raise RuntimeError(f"Rustup home is not a directory: {resolved}")
    return resolved


def _admit_supervisor(repo: Path, commit: str) -> dict[str, str]:
    """Verify and execute bounded-supervisor bytes from the pinned Git object."""
    global _SUPERVISOR_RUN_COMMAND
    if _GIT_PATH is None:
        raise RuntimeError("Git executable was not pinned before supervisor admission")
    _assert_git_pin()
    relative = "code/scripts/warrant_negctl.py"
    env = _git_environment(repo)

    def git(args: list[str]) -> bytes:
        try:
            completed = subprocess.run(
                [str(_GIT_PATH), *args], cwd=repo, env=env,
                stdin=subprocess.DEVNULL, capture_output=True,
                timeout=20, check=False,
            )
        except (OSError, subprocess.TimeoutExpired) as error:
            raise RuntimeError(f"pinned Git admission command failed: {error}") from error
        if completed.returncode != 0:
            raise RuntimeError(
                f"pinned Git admission command failed ({completed.returncode}): "
                f"{completed.stderr.decode('utf-8', errors='replace')}"
            )
        return completed.stdout

    rows = git(["ls-tree", "-z", commit, "--", relative]).split(b"\0")
    entries = [row for row in rows if row]
    if len(entries) != 1:
        raise RuntimeError("pinned commit does not contain exactly one supervisor blob")
    mode, blob = _validate_git_blob_entry(entries[0], relative)
    source = git(["cat-file", "blob", blob])
    if not source:
        raise RuntimeError("pinned supervisor blob is empty or unhashed")
    # The Git object identity binds the bytes to the admitted commit. Also
    # record the content digest so receipts remain useful outside this repo.
    expected_object = subprocess.run(
        [str(_GIT_PATH), "hash-object", "--stdin"], cwd=repo, env=env,
        input=source, capture_output=True,
        timeout=20, check=False,
    )
    if expected_object.returncode != 0 or expected_object.stdout.decode().strip() != blob:
        raise RuntimeError("supervisor bytes do not match the pinned Git object ID")
    name = "warrant_negctl_admitted"
    module = types.ModuleType(name)
    module.__file__ = relative
    registered = name in sys.modules
    previous = sys.modules.get(name)
    sys.modules[name] = module
    try:
        # Dataclass annotations need this module while the admitted bytes execute.
        exec(compile(source, relative, "exec"), module.__dict__)  # noqa: S102
    finally:
        if registered:
            sys.modules[name] = previous
        else:
            sys.modules.pop(name, None)
    run_command = getattr(module, "run_command", None)
    if not callable(run_command):
        raise RuntimeError("admitted supervisor does not export run_command")  # noqa: TRY004
    _SUPERVISOR_RUN_COMMAND = run_command
    return {"commit": commit, "path": relative, "mode": mode, "blob": blob,
            "sha256": _sha256(source), "bytes": str(len(source))}


def _validate_git_blob_entry(entry: bytes, expected_path: str) -> tuple[str, str]:
    """Accept only ordinary tracked files; reject symlink and submodule modes."""
    try:
        header, path = entry.split(b"\t", 1)
        mode, kind, blob = header.decode("ascii").split(" ")
    except (ValueError, UnicodeDecodeError) as error:
        raise RuntimeError("malformed pinned Git tree entry") from error
    if path.decode("utf-8", errors="strict") != expected_path:
        raise RuntimeError("pinned Git tree entry names an unexpected source path")
    if mode not in {"100644", "100755"} or kind != "blob":
        raise RuntimeError(f"pinned input is not a regular Git blob: mode={mode} type={kind}")
    return mode, blob


def _git_raw(repo: Path, args: list[str], input_bytes: bytes | None = None) -> bytes:
    """Run a finite, sanitized Git object query using the pinned executable."""
    if _GIT_PATH is None:
        raise RuntimeError("Git executable was not pinned before Git object access")
    _assert_git_pin()
    try:
        completed = subprocess.run(
            [str(_GIT_PATH), *args], cwd=repo, env=_git_environment(repo),
            input=input_bytes, stdin=subprocess.DEVNULL if input_bytes is None else None,
            capture_output=True, timeout=30, check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise RuntimeError(f"pinned Git object command failed: {error}") from error
    if completed.returncode != 0:
        raise RuntimeError(
            f"pinned Git object command failed ({completed.returncode}): "
            f"{completed.stderr.decode('utf-8', errors='replace')}"
        )
    return completed.stdout


def _assert_git_pin() -> None:
    if _GIT_PATH is None or _GIT_SHA256 is None:
        raise RuntimeError("Git executable has no admitted path and digest")
    if _hash_file(_GIT_PATH) != _GIT_SHA256:
        raise RuntimeError("pinned Git executable changed after admission")


def _git_tree_entry_at(repo: Path, commit: str, path: str, *, optional: bool = False):
    entries = [row for row in _git_raw(
        repo, ["--literal-pathspecs", "ls-tree", "-z", commit, "--", path]
    ).split(b"\0") if row]
    if not entries and optional:
        return None
    if len(entries) != 1:
        raise RuntimeError(f"pinned Git commit lacks one exact input entry: {path}")
    try:
        header, entry_path = entries[0].split(b"\t", 1)
        mode, kind, oid = header.decode("ascii").split(" ")
    except (ValueError, UnicodeDecodeError) as error:
        raise RuntimeError(f"malformed pinned Git tree entry for {path}") from error
    if entry_path.decode("utf-8", errors="strict") != path:
        raise RuntimeError(f"pinned Git pathspec did not resolve exactly: {path}")
    return mode, kind, oid, entries[0]


def _git_blob_at(repo: Path, commit: str, path: str, *, optional: bool = False):
    entry = _git_tree_entry_at(repo, commit, path, optional=optional)
    if entry is None:
        return None
    mode, kind, blob, raw = entry
    if kind != "blob":
        raise RuntimeError(f"pinned Git input is not a regular file blob: {path}")
    mode, blob = _validate_git_blob_entry(raw, path)
    content = _git_raw(repo, ["cat-file", "blob", blob])
    return mode, blob, content


def _git_candidate_package_paths(repo: Path, commit: str) -> list[str]:
    """Discover the complete local path closure from pinned manifest blobs."""
    rust_prefix = "code/packages/rust"
    root = f"{PACKAGE}"
    pending = [root]
    candidates: set[str] = set()
    identities: dict[tuple[str, str], str] = {}
    while pending:
        package_path = pending.pop()
        if package_path in candidates:
            continue
        manifest_path = f"{rust_prefix}/{package_path}/Cargo.toml"
        item = _git_blob_at(repo, commit, manifest_path)
        if item is None:
            raise RuntimeError(f"no manifest at {manifest_path}")
        _mode, _blob, manifest_bytes = item
        document = tomllib.loads(manifest_bytes.decode("utf-8"))
        package = document.get("package")
        if not isinstance(package, dict) or not isinstance(package.get("name"), str) or not isinstance(package.get("version"), str):
            raise RuntimeError(f"pinned local Cargo manifest lacks identity: {manifest_path}")  # noqa: TRY004
        identity = (package["name"], package["version"])
        prior_path = identities.get(identity)
        if prior_path is not None and prior_path != package_path:
            raise RuntimeError(f"ambiguous local Cargo package identity {identity}: {prior_path}, {package_path}")
        identities[identity] = package_path
        candidates.add(package_path)
        declarations = []
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            declarations.extend(document.get(section, {}).items())
        for target in document.get("target", {}).values():
            if not isinstance(target, dict):
                continue
            for section in ("dependencies", "dev-dependencies", "build-dependencies"):
                declarations.extend(target.get(section, {}).items())
        for alias, declaration in declarations:
            if not isinstance(declaration, dict) or declaration.get("workspace") is True:
                raise RuntimeError(f"unmodelled non-local dependency or workspace inheritance in {manifest_path}: {alias}")
            dependency_path = declaration.get("path")
            if not isinstance(dependency_path, str) or dependency_path.startswith("/"):
                raise RuntimeError(f"selected closure has non-local dependency {alias} in {manifest_path}")
            joined = Path(package_path, dependency_path).as_posix()
            normalized = os.path.normpath(joined).replace("\\", "/")
            if normalized in {".", ".."} or normalized.startswith("../"):
                raise RuntimeError(f"local dependency path escapes Rust workspace: {alias} -> {dependency_path}")
            dependency_manifest = f"{rust_prefix}/{normalized}/Cargo.toml"
            dep_item = _git_blob_at(repo, commit, dependency_manifest)
            if dep_item is None:
                raise RuntimeError(f"no manifest at {dependency_manifest}")
            dep_document = tomllib.loads(dep_item[2].decode("utf-8"))
            dep_package = dep_document.get("package")
            expected_name = declaration.get("package", alias)
            if not isinstance(dep_package, dict) or dep_package.get("name") != expected_name:
                raise RuntimeError(f"pinned local path identity mismatch for {alias}: expected {expected_name}")
            pending.append(normalized)
    return sorted(candidates)


def _git_source_inputs(
    repo: Path, commit: str, destination: Path,
) -> tuple[list[Path], list[dict[str, Any]], list[str]]:
    """Materialize complete Cargo/controller inputs from regular pinned Git blobs."""
    package_paths = _git_candidate_package_paths(repo, commit)
    unsupported_optional = [
        path for path in (
            ".cargo/config", "code/packages/rust/.cargo/config",
            "rust-toolchain", "rust-toolchain.toml",
        )
        if _git_tree_entry_at(repo, commit, path, optional=True) is not None
    ]
    if unsupported_optional:
        raise RuntimeError(
            "pinned commit contains optional Cargo/toolchain inputs outside the "
            "declared BLE build-input set: " + ", ".join(unsupported_optional)
        )
    exact_paths = [
        "code/packages/rust/Cargo.toml", "code/packages/rust/Cargo.lock",
        "code/packages/rust/board-vm-bluetooth/BUILD",
        "code/scripts/board_vm_bluetooth_write_controls.py",
        "code/scripts/tests/test_board_vm_bluetooth_write_controls.py",
        "code/scripts/warrant_negctl.py",
    ]
    for optional in (
        ".cargo/config.toml", "code/packages/rust/.cargo/config.toml",
    ):
        if _git_blob_at(repo, commit, optional, optional=True) is not None:
            exact_paths.append(optional)
    pathspecs = [*(f"code/packages/rust/{path}" for path in package_paths), *exact_paths]
    raw_tree = _git_raw(repo, ["--literal-pathspecs", "ls-tree", "-r", "-z", "--full-tree", commit, "--", *pathspecs])
    entries = [entry for entry in raw_tree.split(b"\0") if entry]
    by_path: dict[str, tuple[str, str]] = {}
    for entry in entries:
        _header, path_bytes = entry.split(b"\t", 1)
        path = path_bytes.decode("utf-8", errors="strict")
        mode, blob = _validate_git_blob_entry(entry, path)
        if path in by_path:
            raise RuntimeError(f"duplicate pinned Git source path: {path}")
        by_path[path] = (mode, blob)
    missing_exact = set(exact_paths) - set(by_path)
    if missing_exact:
        raise RuntimeError(f"pinned commit is missing required tracked inputs: {sorted(missing_exact)}")
    for relative in package_paths:
        prefix = f"code/packages/rust/{relative}/"
        if not any(path.startswith(prefix) for path in by_path):
            raise RuntimeError(f"pinned source tree is empty or missing: {prefix}")
    blob_ids = [blob for _mode, blob in by_path.values()]
    batch = _git_raw(repo, ["cat-file", "--batch"], ("\n".join(blob_ids) + "\n").encode("ascii"))
    rows = []
    offset = 0
    destination.mkdir(parents=True, exist_ok=False)
    directories: set[str] = set()
    for path, (mode, expected_oid) in by_path.items():
        header_end = batch.find(b"\n", offset)
        if header_end < 0:
            raise RuntimeError("truncated Git cat-file batch header")
        returned_oid, kind, size_text = batch[offset:header_end].decode("ascii").split(" ")
        if returned_oid != expected_oid or kind != "blob":
            raise RuntimeError(f"Git returned an unexpected object for {path}")
        size = int(size_text)
        start = header_end + 1
        content = batch[start:start + size]
        if len(content) != size or batch[start + size:start + size + 1] != b"\n":
            raise RuntimeError(f"truncated Git blob contents for {path}")
        target = destination / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(content)
        target.chmod(0o755 if mode == "100755" else 0o644)
        rows.append({"path": path, "mode": mode, "git_blob": expected_oid,
                     "bytes": len(content), "sha256": _sha256(content)})
        parent = Path(path).parent
        while parent != Path("."):
            directories.add(parent.as_posix())
            parent = parent.parent
        offset = start + size + 1
    rows.sort(key=lambda row: row["path"])
    directory_rows = sorted(directories)
    _verify_materialized_source_membership(destination, rows, directory_rows)
    projected_roots = [destination / RUST_ROOT_REL / path for path in package_paths]
    return projected_roots, rows, directory_rows

def _verify_materialized_source_membership(
    root: Path, rows: list[dict[str, Any]], directories: list[str] | None = None,
) -> None:
    """Fail before Cargo if a pinned tracked file is absent, changed, or extra."""
    expected = {row["path"]: row for row in rows}
    actual = {}
    actual_directories = set()
    for path in root.rglob("*"):
        if path.is_symlink():
            raise RuntimeError(f"symlink appeared in admitted source materialization: {path}")
        if path.is_dir():
            actual_directories.add(path.relative_to(root).as_posix())
            continue
        if not path.is_file():
            continue
        relative = path.relative_to(root).as_posix()
        permissions = path.stat().st_mode
        mode = "100755" if permissions & 0o111 else "100644"
        actual[relative] = {"mode": mode, "bytes": path.stat().st_size, "sha256": _hash_file(path)}
    if actual.keys() != expected.keys():
        raise RuntimeError(
            "pinned source membership mismatch before Cargo; "
            f"missing={sorted(expected.keys() - actual.keys())}, "
            f"extra={sorted(actual.keys() - expected.keys())}"
        )
    expected_directories = set(directories) if directories is not None else {
        parent.as_posix()
        for row in rows
        for parent in Path(row["path"]).parents
        if parent != Path(".")
    }
    if actual_directories != expected_directories:
        raise RuntimeError(
            "pinned source directory membership mismatch before Cargo; "
            f"missing={sorted(expected_directories - actual_directories)}, "
            f"extra={sorted(actual_directories - expected_directories)}"
        )
    for path, row in expected.items():
        observed = actual[path]
        if any(observed[key] != row[key] for key in ("mode", "bytes", "sha256")):
            raise RuntimeError(f"pinned source mode/bytes/hash mismatch before Cargo: {path}")


def _verify_projection_source_membership(
    source_rows: list[dict[str, Any]], source_directories: list[str],
    manifest: list[dict[str, str]], copy_info: dict[str, Any], *, mutant: bool,
) -> None:
    """Require an exact source-tree mirror plus the two rewrites and optional mutant."""
    expected = {row["path"]: (row["mode"], row["sha256"]) for row in source_rows}
    actual = {row["path"]: (row["mode"], row["sha256"]) for row in manifest}
    for path, expected_hash in (
        ("code/packages/rust/Cargo.toml", copy_info["workspace_manifest_sha256"]),
        ("code/packages/rust/Cargo.lock", copy_info["projected_lock_sha256"]),
    ):
        if path not in expected:
            raise RuntimeError(f"approved workspace/lock rewrite input is absent: {path}")
        expected[path] = (expected[path][0], expected_hash)
    if mutant:
        mutant_path = MUTANT_REL.as_posix()
        original = expected.get(mutant_path)
        if original is None:
            raise RuntimeError("waiter mutant path is absent from the pinned source membership")
        mutant_info = copy_info["mutant"]
        if original[1] != mutant_info["before_sha256"]:
            raise RuntimeError("mutant source before-hash differs from the pinned canonical blob")
        if mutant_info["changed"] is not True or mutant_info["after_sha256"] == original[1]:
            raise RuntimeError("mutant source hash did not change from its pinned canonical bytes")
        expected[mutant_path] = (original[0], mutant_info["after_sha256"])
    elif copy_info["mutant"]["changed"] is not False:
        raise RuntimeError("canonical or baseline projection changed the waiter source")
    if actual != expected:
        missing = sorted(set(expected) - set(actual))
        extra = sorted(set(actual) - set(expected))
        changed = {
            path: {"expected": expected[path], "actual": actual[path]}
            for path in expected.keys() & actual.keys() if expected[path] != actual[path]
        }
        raise RuntimeError(
            "source projection membership mismatch before Cargo; "
            f"missing={missing}, extra={extra}, changed={changed}"
        )
    if copy_info["source_directories"] != source_directories:
        raise RuntimeError("source projection directory membership differs from the pinned Git tree")
    observed_directories = (
        _tree_directories(Path(copy_info["source_root"]))
        if "source_root" in copy_info else source_directories
    )
    if observed_directories != source_directories:
        raise RuntimeError(
            "source projection directory membership mismatch before Cargo; "
            f"missing={sorted(set(source_directories) - set(observed_directories))}, "
            f"extra={sorted(set(observed_directories) - set(source_directories))}"
        )

def _sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _json_bytes(value: Any) -> bytes:
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()


def _hash_file(path: Path) -> str:
    return _sha256(path.read_bytes())


def _hash_tree(root: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise RuntimeError(f"symlink in source closure is not allowed: {path}")
        if not path.is_file() or "target" in path.parts or ".git" in path.parts:
            continue
        relative = path.relative_to(root).as_posix().encode()
        digest.update(len(relative).to_bytes(4, "big"))
        digest.update(relative)
        content = path.read_bytes()
        digest.update(len(content).to_bytes(8, "big"))
        digest.update(hashlib.sha256(content).digest())
    return digest.hexdigest()


def _tree_manifest(root: Path) -> list[dict[str, str]]:
    rows = []
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise RuntimeError(f"symlink in source closure is not allowed: {path}")
        if path.is_file() and "target" not in path.parts and ".git" not in path.parts:
            permissions = path.stat().st_mode
            mode = "100755" if permissions & 0o111 else "100644"
            rows.append({"path": path.relative_to(root).as_posix(),
                         "mode": mode, "sha256": _hash_file(path)})
    return rows


def _run(argv: list[str], cwd: Path, timeout: float, env: dict[str, str] | None = None):
    """Invoke the admitted bounded supervisor with a complete child environment."""
    if _SUPERVISOR_RUN_COMMAND is None:
        raise RuntimeError("bounded supervisor source was not admitted before use")
    old_cwd = Path.cwd()
    old_env = os.environ.copy()
    child_env = env or _child_environment(argv, cwd)
    try:
        os.chdir(cwd)
        os.environ.clear()
        os.environ.update(child_env)
        return _SUPERVISOR_RUN_COMMAND(argv, timeout=timeout)
    finally:
        os.chdir(old_cwd)
        os.environ.clear()
        os.environ.update(old_env)


def _checked_run(
    argv: list[str], cwd: Path, timeout: float, env: dict[str, str] | None = None,
    *, label: str | None = None,
):
    child_env = env or _child_environment(argv, cwd)
    cargo_configs = None
    if Path(argv[0]).name == (_CARGO_PATH.name if _CARGO_PATH else "cargo"):
        try:
            cargo_configs = _cargo_config_inventory(cwd, _CARGO_HOME)
        except Exception as error:
            refusal = {
                "argv": argv, "cwd": str(cwd.resolve()), "returncode": None,
                "timed_out": False, "launch_error": None,
                "stdout": "", "stderr": "", "label": label or "cargo-config-refusal",
                "child_environment": child_env,
                "cargo_config_refusal": f"{type(error).__name__}: {error}",
                "command_started": False,
            }
            _persist_command_receipt(refusal)
            raise
    code, stdout, stderr, launch_error, timed_out = _run(argv, cwd, timeout, child_env)
    receipt = {
        "argv": argv,
        "cwd": str(cwd.resolve()),
        "returncode": code,
        "timed_out": timed_out,
        "launch_error": launch_error,
        "stdout": stdout,
        "stderr": stderr,
        "child_environment": child_env,
    }
    if cargo_configs is not None:
        receipt["cargo_configs"] = cargo_configs
    if label is not None:
        receipt["label"] = label
    _persist_command_receipt(receipt)
    if launch_error or timed_out or code != 0:
        raise RuntimeError(f"command failed: {json.dumps(receipt, sort_keys=True)}")
    return stdout, receipt


def _write_durable_json(path: Path, value: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    with temporary.open("wb") as stream:
        stream.write(_json_bytes(value))
        stream.flush()
        os.fsync(stream.fileno())
    os.replace(temporary, path)


def _reject_symlink_ancestors(path: Path) -> None:
    """Refuse redirected repository and receipt paths before creating files."""
    absolute = path.absolute()
    for component in reversed((absolute, *absolute.parents)):
        try:
            info = component.lstat()
        except FileNotFoundError:
            continue
        except OSError as error:
            raise RuntimeError(f"could not inspect path ancestor {component}: {error}") from error
        if stat.S_ISLNK(info.st_mode):
            raise RuntimeError(f"symlink path ancestor is not allowed: {component}")
    if path.exists() and not path.is_dir():
        raise RuntimeError(f"owned directory path is not a directory: {path}")


def _persist_command_receipt(receipt: dict[str, Any]) -> None:
    global _COMMAND_SEQUENCE
    if _ACTIVE_RECEIPT_DIR is None:
        return
    _COMMAND_SEQUENCE += 1
    name = receipt.get("label") or Path(receipt["argv"][0]).name or "command"
    _write_durable_json(
        _ACTIVE_RECEIPT_DIR / "commands" / f"{_COMMAND_SEQUENCE:03d}-{name}.json",
        receipt,
    )


def _registry_checksums(
    metadata: dict[str, Any], lock_bytes: bytes | None = None
) -> dict[tuple[str, str, str], str]:
    """Load pinned registry checksums from the exact Cargo.lock for metadata."""
    if lock_bytes is None:
        lock_path = Path(metadata["workspace_root"]) / "Cargo.lock"
        lock_bytes = lock_path.read_bytes()
    lock = tomllib.loads(lock_bytes.decode("utf-8"))
    result: dict[tuple[str, str, str], str] = {}
    for package in lock.get("package", []):
        source = package.get("source")
        if not isinstance(source, str) or not source.startswith("registry+"):
            continue
        checksum = package.get("checksum")
        try:
            valid_checksum = (
                isinstance(checksum, str)
                and len(checksum) == 64
                and len(bytes.fromhex(checksum)) == 32
            )
        except ValueError:
            valid_checksum = False
        if not valid_checksum:
            raise RuntimeError(f"registry lock entry lacks a SHA-256 checksum: {package.get('name')} {package.get('version')}")
        key = (package["name"], package["version"], source)
        if key in result:
            raise RuntimeError(f"duplicate registry lock identity: {key}")
        result[key] = checksum
    return result


def _child_environment(argv: list[str], cwd: Path, *, target_dir: Path | None = None) -> dict[str, str]:
    """Create a role-specific, non-secret environment instead of inheriting ambient state."""
    if argv and Path(argv[0]).name == (_GIT_PATH.name if _GIT_PATH else "git"):
        return _git_environment(cwd)
    path_entries = []
    for executable in (_CARGO_PATH, _RUSTC_PATH, _GIT_PATH):
        if executable is not None:
            parent = str(executable.absolute().parent)
            if parent not in path_entries:
                path_entries.append(parent)
    path_entries.extend(["/usr/bin", "/bin", "/usr/sbin", "/sbin"])
    env = {"PATH": os.pathsep.join(path_entries), "LC_ALL": "C", "LANG": "C"}
    if _CARGO_HOME is not None:
        env["CARGO_HOME"] = str(_CARGO_HOME.resolve())
    if _RUSTC_PATH is not None:
        env["RUSTC"] = str(_RUSTC_PATH.absolute())
    if _RUSTUP_HOME is not None:
        env["RUSTUP_HOME"] = str(_RUSTUP_HOME)
    env["CARGO_NET_OFFLINE"] = "true"
    if argv and Path(argv[0]).name == (_CARGO_PATH.name if _CARGO_PATH else "cargo"):
        env["CARGO_PROFILE_DEV_DEBUG"] = "line-tables-only"
    if target_dir is not None:
        env["CARGO_TARGET_DIR"] = str(target_dir.resolve())
    if sys.platform == "darwin":
        env.update(_APPLE_ENV)
        if _APPLE_ENV.get("PATH"):
            env["PATH"] = _APPLE_ENV["PATH"] + os.pathsep + env["PATH"]
        if _RESOLVED_HOST:
            linker_key = "CARGO_TARGET_" + _RESOLVED_HOST.upper().replace("-", "_") + "_LINKER"
            if _APPLE_LINKER:
                env[linker_key] = _APPLE_LINKER
    return env


def _prepare_apple_toolchain() -> dict[str, str]:
    """Validate or derive the active Xcode/CLT developer directory and SDK."""
    global _APPLE_ENV, _APPLE_LINKER
    if sys.platform != "darwin":
        _APPLE_ENV = {}
        _APPLE_LINKER = None
        return {}
    minimal_env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "LC_ALL": "C"}
    selected = subprocess.run(
        ["/usr/bin/xcode-select", "-p"], env=minimal_env,
        stdin=subprocess.DEVNULL, capture_output=True,
        timeout=20, check=False,
    )
    if selected.returncode != 0:
        raise RuntimeError("xcode-select could not identify the installed Apple developer directory")
    developer = Path(selected.stdout.decode().strip()).resolve(strict=True)
    requested_developer = os.environ.get("DEVELOPER_DIR")
    if requested_developer and Path(requested_developer).resolve(strict=True) != developer:
        raise RuntimeError("DEVELOPER_DIR differs from the installed xcode-select developer directory")
    if not developer.is_dir() or not Path("/usr/bin/xcrun").is_file():
        raise RuntimeError(f"installed Apple developer directory or trusted system xcrun is unavailable: {developer}")
    xcrun = Path("/usr/bin/xcrun")
    controlled_path = os.pathsep.join([str(developer / "usr/bin"), "/usr/bin", "/bin", "/usr/sbin", "/sbin"])
    tool_env = minimal_env | {"PATH": controlled_path, "DEVELOPER_DIR": str(developer)}
    resolved_sdk = subprocess.run(
        [str(xcrun), "--sdk", "macosx", "--show-sdk-path"], env=tool_env,
        stdin=subprocess.DEVNULL, capture_output=True,
        timeout=20, check=False,
    )
    if resolved_sdk.returncode != 0:
        raise RuntimeError("trusted xcrun could not locate the installed macOS SDK")
    sdk = Path(resolved_sdk.stdout.decode().strip()).resolve(strict=True)
    requested_sdk = os.environ.get("SDKROOT")
    if requested_sdk and Path(requested_sdk).resolve(strict=True) != sdk:
        raise RuntimeError("SDKROOT differs from the installed macOS SDK selected by xcrun")
    if not sdk.is_dir():
        raise RuntimeError(f"selected Apple SDK root is not a directory: {sdk}")
    clang_result = subprocess.run(
        [str(xcrun), "--sdk", "macosx", "--find", "clang"], env=tool_env,
        stdin=subprocess.DEVNULL, capture_output=True,
        timeout=20, check=False,
    )
    if clang_result.returncode != 0:
        raise RuntimeError("xcrun could not locate the selected Apple clang linker")
    clang = Path(clang_result.stdout.decode().strip()).resolve(strict=True)
    try:
        clang.relative_to(developer)
    except ValueError as error:
        raise RuntimeError(f"selected clang escaped the installed developer directory: {clang}") from error
    if not clang.is_file():
        raise RuntimeError(f"selected Apple clang linker is not a file: {clang}")
    _APPLE_ENV = {
        "DEVELOPER_DIR": str(developer), "SDKROOT": str(sdk),
        "PATH": controlled_path, "CC": str(clang),
    }
    _APPLE_LINKER = str(clang)
    return {"developer_dir": str(developer), "sdkroot": str(sdk),
            "xcrun": str(xcrun), "clang": str(clang), "clang_sha256": _hash_file(clang)}


def _host_triple(repo: Path) -> tuple[str, dict[str, Any]]:
    if _RUSTC_PATH is None:
        raise RuntimeError("pinned rustc executable was not selected")
    stdout, receipt = _checked_run([str(_RUSTC_PATH), "-vV"], repo, 20)
    for line in stdout.splitlines():
        if line.startswith("host: "):
            return line.partition(": ")[2], receipt
    raise RuntimeError("rustc -vV did not report a host triple")


def _candidate_status(repo: Path, owned_receipt_dir: Path) -> tuple[str, str]:
    if _GIT_PATH is None:
        raise RuntimeError("Git executable was not pinned before candidate status check")
    _assert_git_pin()
    stdout, _receipt = _checked_run(
        [str(_GIT_PATH), "status", "--porcelain", "-z", "--untracked-files=all"], repo, 30
    )
    try:
        receipt_relative = owned_receipt_dir.parent.resolve().relative_to(repo.resolve()).as_posix()
    except ValueError as error:
        raise RuntimeError("owned receipt directory escaped the candidate repository") from error
    rows = []
    for record in stdout.split("\0"):
        if not record:
            continue
        if len(record) < 4 or record[2] != " ":
            raise RuntimeError("Git emitted malformed NUL-delimited porcelain status")
        status, path = record[:2], record[3:]
        if status.strip() in {"R", "C"}:
            raise RuntimeError("candidate status contains a rename/copy requiring explicit review")
        if status == "??" and (path == receipt_relative or path.startswith(receipt_relative + "/")):
            continue
        rows.append(f"{status} {path}")
    status = "\n".join(rows) + ("\n" if rows else "")
    return status, _sha256(status.encode())


def _cargo_metadata(
    repo: Path, rust_root: Path, target: str, *, locked: bool = True,
    offline: bool = True, receipt_label: str | None = None,
) -> tuple[dict[str, Any], dict[str, Any]]:
    argv = _cargo_metadata_argv(rust_root, target, locked=locked, offline=offline)
    if receipt_label is None:
        stdout, receipt = _checked_run(argv, repo, TIMEOUT_SECONDS)
    else:
        stdout, receipt = _checked_run(
            argv, repo, TIMEOUT_SECONDS, label=receipt_label
        )
    try:
        value = json.loads(stdout)
        receipt = {
            key: item for key, item in receipt.items()
            if key not in {"stdout", "stderr"}
        } | {
            "stdout_sha256": _sha256(stdout.encode()),
            "stdout_bytes": len(stdout.encode()),
            "stderr": receipt["stderr"],
        }
        return value, receipt
    except json.JSONDecodeError as error:
        raise RuntimeError(f"Cargo metadata emitted invalid JSON: {error}") from error


def _cargo_metadata_argv(
    rust_root: Path, target: str, *, locked: bool = True, offline: bool = True,
) -> list[str]:
    return [
        str(_CARGO_PATH or "cargo"), "metadata", "--format-version", "1",
        "--manifest-path", str(rust_root / "Cargo.toml"),
        *( ["--locked"] if locked else [] ),
        *( ["--offline"] if offline else [] ),
        "--filter-platform", target,
        "--features", f"{PACKAGE}/{FEATURE}",
    ]


def _cargo_config_inventory(cwd: Path, cargo_home: Path | None) -> list[dict[str, str]]:
    """Hash every Cargo config Cargo could discover from the actual cwd/home."""
    cwd = cwd.resolve()
    expected_here = _APPROVED_CARGO_CONFIGS.get(str(cwd), {})
    rows = []

    def add_config(path: Path, *, ancestor: bool) -> None:
        try:
            info = path.lstat()
        except FileNotFoundError:
            return
        except OSError as error:
            raise RuntimeError(f"could not inspect existing Cargo config {path}: {error}") from error
        if not stat.S_ISREG(info.st_mode):
            raise RuntimeError(f"Cargo config is not a regular file: {path}")
        if ancestor:
            raise RuntimeError(f"unapproved ancestor Cargo config would affect this phase: {path}")
        try:
            digest = _hash_file(path)
        except OSError as error:
            raise RuntimeError(f"could not read existing Cargo config {path}: {error}") from error
        if cargo_home is not None and path.parent == cargo_home:
            raise RuntimeError(f"private Cargo home must contain no config files: {path}")
        relative_name = path.relative_to(cwd).as_posix()
        if expected_here.get(relative_name) != digest:
            raise RuntimeError(f"Cargo config is not an exact admitted input for this cwd: {path}")
        rows.append({"path": str(path), "sha256": digest})

    for parent in (cwd, *cwd.parents):
        cargo_dir = parent / ".cargo"
        try:
            cargo_dir_info = cargo_dir.lstat()
        except FileNotFoundError:
            cargo_dir_info = None
        except OSError as error:
            raise RuntimeError(f"could not inspect Cargo config directory {cargo_dir}: {error}") from error
        if cargo_dir_info is not None and not stat.S_ISDIR(cargo_dir_info.st_mode):
            raise RuntimeError(f"Cargo config directory is not a real directory: {cargo_dir}")
        for name in ("config.toml", "config"):
            path = parent / ".cargo" / name
            add_config(path, ancestor=parent != cwd)
    observed_here: dict[str, str] = {}
    for row in rows:
        try:
            relative_name = Path(row["path"]).relative_to(cwd).as_posix()
        except ValueError:
            continue
        observed_here[relative_name] = row["sha256"]
    if observed_here != expected_here:
        raise RuntimeError(
            f"Cargo cwd config presence/hash drift: expected={expected_here}, observed={observed_here}"
        )
    if cargo_home is not None:
        for name in ("config.toml", "config"):
            path = cargo_home / name
            add_config(path, ancestor=False)
    return sorted(rows, key=lambda row: row["path"])


def _verified_cargo_metadata(
    repo: Path, rust_root: Path, target: str, lock_bytes: bytes,
    *, receipt_label: str = "metadata-canonical", candidate_paths: set[str] | None = None,
) -> tuple[dict[str, Any], dict[str, Any]]:
    """Ask Cargo to resolve one owned selected-workspace projection offline."""
    metadata, receipt = _cargo_metadata(
        repo, rust_root, target, locked=True, offline=True, receipt_label=receipt_label
    )
    graph = _selected_graph(metadata, target, lock_bytes=lock_bytes, candidate_paths=candidate_paths)
    receipt["selected_graph_sha256"] = _sha256(_json_bytes(graph))
    return metadata, receipt


def _selected_graph(
    metadata: dict[str, Any], target: str, *, lock_bytes: bytes | None = None,
    candidate_paths: set[str] | None = None,
) -> dict[str, Any]:
    """Return the selected test's resolved closure and normalized package graph."""
    packages = {package["id"]: package for package in metadata["packages"]}
    matches = [package for package in packages.values() if package["name"] == PACKAGE]
    if len(matches) != 1:
        raise RuntimeError(f"expected one {PACKAGE} package, found {len(matches)}")
    root = matches[0]
    test_targets = [
        item for item in root["targets"]
        if item["name"] == TEST_TARGET and "test" in item["kind"]
    ]
    if len(test_targets) != 1 or test_targets[0]["src_path"].replace("\\", "/").endswith(
        "/tests/macos_no_radio.rs"
    ) is False:
        raise RuntimeError("selected macos_no_radio integration target is missing or ambiguous")

    resolve = metadata.get("resolve")
    if not isinstance(resolve, dict):
        raise TypeError("Cargo metadata omitted the resolved graph")
    nodes = {node["id"]: node for node in resolve["nodes"]}
    if root["id"] not in nodes:
        raise RuntimeError("selected package is absent from Cargo's resolved graph")

    reachable = {root["id"]}
    pending = [root["id"]]
    while pending:
        package_id = pending.pop()
        node = nodes.get(package_id)
        if node is None:
            raise RuntimeError(f"resolved dependency node is missing: {package_id}")
        for dep in node["deps"]:
            kinds = dep.get("dep_kinds") or [{"kind": None, "target": None}]
            active = any(
                kind.get("kind") != "dev" or package_id == root["id"]
                for kind in kinds
            )
            if not active:
                continue
            dependency = dep["pkg"]
            if dependency not in reachable:
                reachable.add(dependency)
                pending.append(dependency)

    workspace_root = Path(metadata["workspace_root"]).resolve()
    lock_checksums = _registry_checksums(metadata, lock_bytes)

    def identity(package: dict[str, Any]) -> tuple[str, str | None]:
        workspace_path = None
        source = package.get("source")
        if source is None:
            package_root = Path(package["manifest_path"]).resolve().parent
            try:
                workspace_path = package_root.relative_to(workspace_root).as_posix()
            except ValueError as error:
                raise RuntimeError(
                    f"local package ID escapes the admitted selected workspace: {package_root}"
                ) from error
            if candidate_paths is not None and workspace_path not in candidate_paths:
                raise RuntimeError(
                    f"Cargo selected local package outside the admitted candidate closure: {workspace_path}"
                )
            normalized_source = f"path:{workspace_path}"
        else:
            normalized_source = source
        checksum = ""
        if source is not None:
            key = (package["name"], package["version"], source)
            checksum = lock_checksums.get(key, "")
            if source.startswith("registry+") and not checksum:
                raise RuntimeError(f"registry package missing from Cargo.lock: {key}")
            metadata_checksum = package.get("checksum")
            if metadata_checksum and metadata_checksum != checksum:
                raise RuntimeError(f"Cargo metadata checksum disagrees with Cargo.lock: {key}")
        return (
            "|".join((package["name"], package["version"], normalized_source, checksum)),
            workspace_path,
        )

    package_identities = {package_id: identity(packages[package_id]) for package_id in reachable}
    identities = {package_id: value[0] for package_id, value in package_identities.items()}
    normalized_packages = []
    normalized_edges = []
    for package_id in sorted(reachable, key=lambda item: identities[item]):
        package = packages[package_id]
        node = nodes[package_id]
        manifest = Path(package["manifest_path"]).resolve()
        package_root = manifest.parent
        targets = []
        for item in package["targets"]:
            source = Path(item["src_path"]).resolve()
            try:
                source_name = source.relative_to(package_root).as_posix()
            except ValueError as error:
                raise RuntimeError(f"Cargo target source escapes its package root: {source}") from error
            targets.append({
                key: item.get(key)
                for key in ("name", "kind", "crate_types", "required-features", "test", "doctest", "doc", "edition")
            } | {"src": source_name})
        targets.sort(key=lambda item: (item["name"], tuple(item["kind"])))
        normalized_packages.append({
            "identity": identities[package_id],
            "workspace_path": package_identities[package_id][1],
            "active_features": sorted(node.get("features", [])),
            "targets": targets,
        })
        for dep in node["deps"]:
            kinds = dep.get("dep_kinds") or [{"kind": None, "target": None}]
            for kind in kinds:
                if kind.get("kind") == "dev" and package_id != root["id"]:
                    continue
                if dep["pkg"] not in reachable:
                    continue
                normalized_edges.append({
                    "from": identities[package_id],
                    "to": identities[dep["pkg"]],
                    "name": dep["name"],
                    "kind": kind.get("kind"),
                    "target": kind.get("target"),
                })
    normalized_edges.sort(key=lambda item: tuple(str(item[key]) for key in ("from", "to", "name", "kind", "target")))
    return {
        "target_triple": target,
        "selected_package": identities[root["id"]],
        "selected_test": {
            "name": TEST_TARGET,
            "kind": test_targets[0]["kind"],
            "crate_types": test_targets[0]["crate_types"],
            "required_features": test_targets[0].get("required-features", []),
        },
        "packages": normalized_packages,
        "edges": normalized_edges,
    }


def _tree_directories(root: Path) -> list[str]:
    return sorted(path.relative_to(root).as_posix() for path in root.rglob("*") if path.is_dir())


def _project_workspace_manifest(canonical: bytes, members: list[Path], rust_root: Path) -> bytes:
    text = canonical.decode("utf-8")
    matches = list(re.finditer(r"(?m)^members\s*=\s*\[[^\]]*\]", text))
    if len(matches) != 1:
        raise RuntimeError("canonical Rust workspace must have exactly one members array")
    relative_members = [path.relative_to(rust_root).as_posix() for path in members]
    replacement = "members = [\n" + "".join(
        f"    {json.dumps(member)},\n" for member in relative_members
    ) + "]"
    projected = text[:matches[0].start()] + replacement + text[matches[0].end():]
    original_toml = tomllib.loads(text)
    projected_toml = tomllib.loads(projected)
    if {k: v for k, v in original_toml["workspace"].items() if k != "members"} != {
        k: v for k, v in projected_toml["workspace"].items() if k != "members"
    }:
        raise RuntimeError("workspace projection changed fields outside members")
    return projected.encode("utf-8")


def _project_local_lock(lock_bytes: bytes, members: list[Path]) -> tuple[bytes, list[dict[str, str]]]:
    text = lock_bytes.decode("utf-8")
    starts = [match.start() for match in re.finditer(r"(?m)^\[\[package\]\]\s*$", text)]
    if not starts:
        raise RuntimeError("canonical Cargo.lock contains no package records")
    header = text[:starts[0]]
    chunks = [text[start:(starts[index + 1] if index + 1 < len(starts) else len(text))]
              for index, start in enumerate(starts)]
    wanted = {}
    for path in members:
        package = tomllib.loads((path / "Cargo.toml").read_text(encoding="utf-8"))["package"]
        wanted[(package["name"], package["version"])] = path.name
    retained, receipt, found = [], [], set()
    for chunk in chunks:
        record = tomllib.loads(chunk)
        package_rows = record.get("package", [])
        if len(package_rows) != 1:
            raise RuntimeError("canonical Cargo.lock contains a malformed package record")
        package = package_rows[0]
        identity = (package["name"], package["version"])
        if identity not in wanted:
            continue
        if "source" in package or identity in found:
            raise RuntimeError(f"duplicate or non-local canonical lock record for {identity}")
        found.add(identity)
        for dependency in package.get("dependencies", []):
            dep_name = dependency.split(" ", 1)[0]
            if not any(name == dep_name for name, _version in wanted):
                raise RuntimeError(f"local lock record has an external/unretained edge: {identity} -> {dependency}")
        retained.append(chunk)
        receipt.append({"name": identity[0], "version": identity[1], "workspace_path": wanted[identity]})
    if found != set(wanted):
        raise RuntimeError(f"canonical lock is missing local records: {sorted(set(wanted) - found)}")
    projected = header + "".join(retained)
    if len(tomllib.loads(projected).get("package", [])) != len(wanted):
        raise RuntimeError("projected lock contains unexpected records")
    return projected.encode("utf-8"), receipt


def _copy_closure(
    source_root: Path,
    destination: Path,
    package_roots: list[Path],
    rust_root: Path,
    lock_bytes: bytes,
    mutant: bool,
    source_rows: list[dict[str, Any]] | None = None,
    source_directories: list[str] | None = None,
) -> dict[str, Any]:
    """Mirror all admitted Git inputs, then apply only the declared projections."""
    if source_rows is not None:
        _verify_materialized_source_membership(source_root, source_rows, source_directories)
    copied = destination / "source"
    if copied.exists():
        raise RuntimeError("source projection destination already exists")
    shutil.copytree(source_root, copied, symlinks=False)
    if source_rows is not None:
        _verify_materialized_source_membership(copied, source_rows, source_directories)
    copied_rust_root = copied / RUST_ROOT_REL
    manifests: dict[str, str] = {}
    for package_root in package_roots:
        relative = package_root.relative_to(rust_root)
        target = copied_rust_root / relative
        if not target.is_dir() or target.is_symlink():
            raise RuntimeError(f"admitted source package was not mirrored: {target}")
        manifest = tomllib.loads((package_root / "Cargo.toml").read_text(encoding="utf-8"))
        if manifest.get("package", {}).get("workspace"):
            raise RuntimeError(f"closure package inherits workspace settings: {package_root / 'Cargo.toml'}")
        manifests[relative.as_posix()] = _hash_tree(target)

    if PACKAGE not in {path.name for path in package_roots}:
        raise RuntimeError("selected package root is missing from copied Cargo closure")
    canonical_workspace = (rust_root / "Cargo.toml").read_bytes()
    canonical_lock = (rust_root / "Cargo.lock").read_bytes()
    if canonical_lock != lock_bytes:
        raise RuntimeError("canonical lock input differs from the pinned source blob")
    workspace_manifest = _project_workspace_manifest(canonical_workspace, package_roots, rust_root)
    projected_lock, retained_lock_records = _project_local_lock(lock_bytes, package_roots)
    (copied_rust_root / "Cargo.toml").write_bytes(workspace_manifest)
    (copied_rust_root / "Cargo.lock").write_bytes(projected_lock)

    mutant_path = copied / MUTANT_REL
    original = mutant_path.read_bytes()
    mutant_receipt = {
        "path": MUTANT_REL.as_posix(), "before_sha256": _sha256(original), "changed": False,
    }
    if mutant:
        old_bytes, new_bytes = _MUTANT_OLD.encode(), _MUTANT_NEW.encode()
        if original.count(old_bytes) != 1:
            raise RuntimeError("waiter-exit mutant anchor must match exactly once")
        changed = original.replace(old_bytes, new_bytes, 1)
        mutant_path.write_bytes(changed)
        mutant_receipt.update({"after_sha256": _sha256(changed), "changed": True})
    else:
        mutant_receipt["after_sha256"] = mutant_receipt["before_sha256"]

    return {
        "source_root": str(copied.resolve()),
        "workspace_manifest_text": workspace_manifest.decode("utf-8"),
        "workspace_manifest_sha256": _sha256(workspace_manifest),
        "original_lock_sha256": _sha256(lock_bytes),
        "projected_lock_sha256": _sha256(projected_lock),
        "retained_lock_records": retained_lock_records,
        "workspace_manifest_original_sha256": _sha256(canonical_workspace),
        "package_tree_sha256": manifests,
        "source_manifest": _tree_manifest(copied),
        "source_directories": source_directories if source_directories is not None else _tree_directories(copied),
        "mutant": mutant_receipt,
    }

def _cargo_command(copy_source: Path, target_dir: Path, rust_root: Path) -> list[str]:
    return [
        str(_CARGO_PATH or "cargo"), "test", "--manifest-path", str(copy_source / RUST_ROOT_REL / "Cargo.toml"),
        "-p", PACKAGE, "--features", FEATURE, "--test", TEST_TARGET,
        "--target", _RESOLVED_HOST, "--no-run", "--message-format=json", "--locked", "--offline",
    ]


def _artifact_path(
    stdout: str,
    target_dir: Path,
    expected_package_id: str,
    expected_target: dict[str, Any],
) -> tuple[Path, str]:
    matches = []
    for line in stdout.splitlines():
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        if event.get("reason") != "compiler-artifact":
            continue
        target = event.get("target", {})
        if (
            target.get("name") == TEST_TARGET
            and target.get("kind") == expected_target["kind"]
            and target.get("crate_types") == expected_target["crate_types"]
            and target.get("required-features", []) == expected_target.get("required-features", [])
            and Path(target.get("src_path", "")).resolve()
            == Path(expected_target["src_path"]).resolve()
            and FEATURE in event.get("features", [])
        ):
            executable = event.get("executable")
            if executable:
                matches.append((Path(executable).resolve(), event.get("package_id", "")))
    if len(matches) != 1:
        raise RuntimeError(f"expected exactly one {TEST_TARGET} executable artifact, found {len(matches)}")
    executable, package_id = matches[0]
    if package_id != expected_package_id:
        raise RuntimeError(f"Cargo artifact belongs to unexpected package: {package_id}")
    try:
        executable.relative_to((target_dir / _RESOLVED_HOST).resolve())
    except ValueError as error:
        raise RuntimeError(f"test executable escaped its owned host target directory: {executable}") from error
    if not executable.is_file():
        raise RuntimeError(f"Cargo reported missing test executable: {executable}")
    return executable, package_id


def _control_outcome(code: int, stdout: str, launch_error: str | None, timed_out: bool, mutant: bool) -> bool:
    """Accept only the exact baseline pass or the named ordinary mutant failure."""
    if timed_out or launch_error or code < 0:
        return False
    marker_lines = [
        line for line in stdout.splitlines()
        if "BVMS58_DEADLINE_EXIT_CONTROL=" in line
    ]
    if mutant:
        return code == 1 and marker_lines == [FAIL_MARKER]
    return code == 0 and marker_lines == [PASS_MARKER]


def _run_control(
    executable: Path, cwd: Path, run_label: str, mutant: bool, child_env: dict[str, str],
) -> dict[str, Any]:
    if run_label not in {"baseline", "mutant"}:
        raise ValueError(f"unexpected control run label: {run_label}")
    receipt_path = (
        _ACTIVE_RECEIPT_DIR / f"control-{run_label}.json"
        if _ACTIVE_RECEIPT_DIR is not None else None
    )
    executable_hash = _hash_file(executable)
    receipt = {
        "argv": [str(executable), "--deadline-exit-control"],
        "cwd": str(cwd.resolve()),
        "run_label": run_label,
        "executable_sha256_before_execution": executable_hash,
        "child_environment": child_env,
        "mutant": mutant,
        "status": "running",
    }
    if receipt_path is not None:
        _write_durable_json(receipt_path, receipt)
    code, stdout, stderr, launch_error, timed_out = _run(
        [str(executable), "--deadline-exit-control"], cwd, RUN_SECONDS, child_env
    )
    receipt.update({
        "returncode": code,
        "timed_out": timed_out,
        "launch_error": launch_error,
        "stdout": stdout,
        "stderr": stderr,
        "executable_sha256_after_execution": _hash_file(executable),
        "status": "completed",
    })
    binary_unchanged = receipt["executable_sha256_after_execution"] == executable_hash
    receipt["binary_unchanged_during_execution"] = binary_unchanged
    if receipt_path is not None:
        _write_durable_json(receipt_path, receipt)
    if (
        not _control_outcome(code, stdout, launch_error, timed_out, mutant)
        or any("BVMS58_DEADLINE_EXIT_CONTROL=" in line for line in stderr.splitlines())
        or not binary_unchanged
    ):
        receipt["status"] = "rejected"
        if receipt_path is not None:
            _write_durable_json(receipt_path, receipt)
        raise RuntimeError(f"native control outcome rejected: {json.dumps(receipt, sort_keys=True)}")
    return receipt


def _run_copy(
    repo: Path,
    temp_root: Path,
    name: str,
    copy_info: dict[str, Any],
    mutant: bool,
    canonical_graph: dict[str, Any],
    receipt_dir: Path,
    metadata: dict[str, Any],
    metadata_command: dict[str, Any],
) -> dict[str, Any]:
    source = Path(copy_info["source_root"])
    target_dir = temp_root / f"target-{name}"
    target_dir.mkdir()

    graph = _selected_graph(
        metadata, canonical_graph["target_triple"],
        candidate_paths=set(copy_info["package_tree_sha256"]),
    )
    if graph != canonical_graph:
        raise RuntimeError(f"rewired {name} Cargo graph differs from canonical selected graph")
    metadata_path = temp_root / f"metadata-{name}.json"
    metadata_path.write_bytes(_json_bytes(metadata))
    durable_metadata = receipt_dir / f"metadata-{name}.json"
    shutil.copyfile(metadata_path, durable_metadata)
    durable_manifest = receipt_dir / f"source-manifest-{name}.json"
    durable_manifest.write_bytes(_json_bytes(copy_info["source_manifest"]))

    argv = _cargo_command(source, target_dir, source / RUST_ROOT_REL)
    env = _child_environment(argv, source, target_dir=target_dir)
    locked_projection = (source / RUST_ROOT_REL / "Cargo.lock").read_bytes()
    stdout, cargo_receipt = _checked_run(argv, source, TIMEOUT_SECONDS, env)
    if (source / RUST_ROOT_REL / "Cargo.lock").read_bytes() != locked_projection:
        raise RuntimeError(f"Cargo changed the selected lock projection during {name} build")
    root_packages = [package for package in metadata["packages"] if package["name"] == PACKAGE]
    if len(root_packages) != 1:
        raise RuntimeError("copy metadata does not contain exactly one Bluetooth package")
    package = root_packages[0]
    target_rows = [
        item for item in package["targets"]
        if item["name"] == TEST_TARGET and "test" in item["kind"]
    ]
    if len(target_rows) != 1 or target_rows[0].get("required-features", []) != [FEATURE]:
        raise RuntimeError("copy metadata selected target/features do not match the approved gate")
    target_info = target_rows[0]
    executable, package_id = _artifact_path(stdout, target_dir, package["id"], target_info)
    binary_hash = _hash_file(executable)
    if _ACTIVE_RECEIPT_DIR is not None:
        retained_executable = _ACTIVE_RECEIPT_DIR / "executables" / f"macos_no_radio-{name}"
        retained_executable.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(executable, retained_executable)
        _write_durable_json(
            _ACTIVE_RECEIPT_DIR / f"artifact-{name}.json",
            {
                "package_id": package_id,
                "target": target_info,
                "feature_argument": FEATURE,
                "path": str(retained_executable.resolve()),
                "sha256_before_execution": binary_hash,
                "retained_sha256": _hash_file(retained_executable),
            },
        )
        if _hash_file(retained_executable) != binary_hash:
            raise RuntimeError(f"retained executable differs from selected Cargo artifact: {name}")
    run_env = _child_environment([str(executable)], source)
    control = _run_control(executable, source, name, mutant, run_env)
    return {
        "name": name,
        "copy": copy_info,
        "target_dir": str(target_dir.resolve()),
        "metadata_sha256": _hash_file(metadata_path),
        "metadata_path": str(durable_metadata.resolve()),
        "source_manifest_path": str(durable_manifest.resolve()),
        "metadata_command": metadata_command,
        "build_command": cargo_receipt,
        "artifact_package_id": package_id,
        "artifact_path": str(executable),
        "artifact_sha256_before_execution": binary_hash,
        "control": control,
    }


def _verify_copy_pair(baseline: dict[str, Any], mutant: dict[str, Any]) -> None:
    """Require byte-identical copied inputs outside the one Rust mutant file."""
    baseline_rows = {row["path"]: (row["mode"], row["sha256"]) for row in baseline["copy"]["source_manifest"]}
    mutant_rows = {row["path"]: (row["mode"], row["sha256"]) for row in mutant["copy"]["source_manifest"]}
    if baseline_rows.keys() != mutant_rows.keys():
        raise RuntimeError("baseline and mutant source copies contain different file sets")
    allowed = MUTANT_REL.as_posix()
    differences = {path for path in baseline_rows if baseline_rows[path] != mutant_rows[path]}
    if differences != {allowed}:
        raise RuntimeError(f"source copies differ outside the one waiter mutant: {sorted(differences)}")
    if baseline["copy"]["package_tree_sha256"] != mutant["copy"]["package_tree_sha256"]:
        raise RuntimeError("pre-mutation package source hashes differ between copies")


def _refresh_copy_manifest(copy_info: dict[str, Any]) -> None:
    source = Path(copy_info["source_root"])
    rust_root = source / RUST_ROOT_REL
    copy_info["normalized_lock_sha256"] = _hash_file(rust_root / "Cargo.lock")
    copy_info["source_manifest"] = _tree_manifest(source)


def _run_gate(repo: Path, receipt_dir: Path, temp_root: Path) -> dict[str, Any]:
    global _CARGO_HOME, _RESOLVED_HOST, _FILTER_TARGET
    rust_root = repo / RUST_ROOT_REL
    _CARGO_HOME = receipt_dir / "cargo-home"
    _CARGO_HOME.mkdir(parents=True, exist_ok=False)
    tool_inputs = _select_executables(repo)
    if _GIT_PATH is None:
        raise RuntimeError("Git executable was not pinned")
    # Pin the candidate before admitting the supervisor's source bytes.
    head_run = subprocess.run(
        [str(_GIT_PATH), "rev-parse", "HEAD"], cwd=repo, env=_git_environment(repo),
        stdin=subprocess.DEVNULL, capture_output=True,
        timeout=20, check=False,
    )
    if head_run.returncode != 0:
        raise RuntimeError("could not pin candidate Git commit")
    candidate_commit = head_run.stdout.decode("ascii").strip()
    supervisor = _admit_supervisor(repo, candidate_commit)
    supervisor["git_executable"] = tool_inputs["git"]
    _write_durable_json(receipt_dir / "admitted-supervisor.json", supervisor)

    host, rustc_receipt = _host_triple(repo)
    _RESOLVED_HOST = host
    if host in {"aarch64-apple-darwin", "x86_64-apple-darwin"}:
        target = host
    elif _METADATA_ONLY:
        # Linux foreign-target probe is resolver feasibility only. It does not
        # pair this target with a build or executable run.
        target = "aarch64-apple-darwin"
    else:
        raise RuntimeError(f"native gate requires a supported Apple host triple, got {host}")
    _FILTER_TARGET = target
    apple_toolchain = _prepare_apple_toolchain()
    cargo_version, cargo_version_receipt = _checked_run([str(_CARGO_PATH), "--version"], temp_root, 20)
    git_version, git_version_receipt = _checked_run([str(_GIT_PATH), "--version"], repo, 20)
    rustc_release = next(
        (line.partition(": ")[2] for line in rustc_receipt["stdout"].splitlines()
         if line.startswith("release: ")),
        None,
    )
    if rustc_release != _PINNED_RUST_TOOLCHAIN_VERSION:
        raise RuntimeError(f"resolved rustc release {rustc_release} differs from the pinned toolchain")
    if not re.match(rf"^cargo {re.escape(_PINNED_RUST_TOOLCHAIN_VERSION)}(?:\s|$)", cargo_version):
        raise RuntimeError(f"resolved Cargo version differs from the pinned toolchain: {cargo_version.strip()}")

    checkout_status_before, checkout_status_hash_before = _candidate_status(repo, receipt_dir)
    if checkout_status_before:
        # Escape control characters and CI command delimiters in filenames.
        preview = ascii(checkout_status_before[:1024]).translate(
            str.maketrans({"#": r"\x23", ":": r"\x3a", "%": r"\x25"})
        )
        raise RuntimeError(
            "candidate checkout has uncommitted or untracked inputs; refusing pinned source execution. "
            f"Git status preview (up to 1024 of {len(checkout_status_before)} characters): {preview}"
        )
    admitted_source_root = temp_root / "git-input-source"
    package_roots, source_rows, source_directories = _git_source_inputs(
        repo, candidate_commit, admitted_source_root
    )
    shutil.copytree(admitted_source_root, receipt_dir / "git-input-source")
    rust_root = admitted_source_root / RUST_ROOT_REL
    lock_bytes = (rust_root / "Cargo.lock").read_bytes()
    workspace_bytes = (rust_root / "Cargo.toml").read_bytes()
    projected_lock, lock_records = _project_local_lock(lock_bytes, package_roots)
    workspace_projection = _project_workspace_manifest(workspace_bytes, package_roots, rust_root)
    _write_durable_json(receipt_dir / "input-manifest-prebuild.json", {
        "candidate_commit": candidate_commit,
        "tool_inputs": tool_inputs,
        "supervisor": supervisor,
        "git_source_inputs": source_rows,
        "git_source_directories": source_directories,
        "host": target,
        "pinned_rust_toolchain_version": _PINNED_RUST_TOOLCHAIN_VERSION,
        "apple_toolchain": apple_toolchain,
        "cargo_version": cargo_version.strip(),
        "cargo_version_command": cargo_version_receipt,
        "git_version": git_version.strip(),
        "git_version_command": git_version_receipt,
        "cargo_home": str(_CARGO_HOME.resolve()),
        "canonical_workspace_sha256": _sha256(workspace_bytes),
        "projected_workspace_sha256": _sha256(workspace_projection),
        "canonical_lock_sha256": _sha256(lock_bytes),
        "projected_lock_sha256": _sha256(projected_lock),
        "lock_records": lock_records,
        "candidate_checkout_status": checkout_status_before,
        "candidate_checkout_status_sha256": checkout_status_hash_before,
        "profile": {"CARGO_PROFILE_DEV_DEBUG": "line-tables-only"},
    })

    projection_infos = {}
    for name, mutant in (("canonical", False), ("baseline", False), ("mutant", True)):
        copy_info = _copy_closure(
            admitted_source_root, temp_root / name, package_roots, rust_root, lock_bytes, mutant,
            source_rows, source_directories,
        )
        if copy_info["mutant"]["changed"] is not mutant:
            raise RuntimeError(f"{name} projection has an unexpected mutant-source rewrite state")
        _verify_projection_source_membership(
            source_rows, source_directories, copy_info["source_manifest"], copy_info,
            mutant=mutant,
        )
        projection_infos[name] = copy_info
        source = Path(copy_info["source_root"])
        retained_source = receipt_dir / "source-projections" / name
        shutil.copytree(source, retained_source)
        if _tree_manifest(retained_source) != _tree_manifest(source):
            raise RuntimeError(f"retained source projection differs from admitted source: {name}")
        expected_configs = {}
        for row in source_rows:
            if row["path"] in {".cargo/config.toml", ".cargo/config"}:
                expected_configs[row["path"]] = row["sha256"]
        _APPROVED_CARGO_CONFIGS[str(source.resolve())] = expected_configs
        _write_durable_json(receipt_dir / f"source-manifest-{name}-prebuild.json", copy_info["source_manifest"])

    _verify_copy_pair(
        {"copy": projection_infos["baseline"]}, {"copy": projection_infos["mutant"]}
    )

    command_plan = {"metadata": [], "build": []}
    for name in ("canonical", "baseline", "mutant"):
        source = Path(projection_infos[name]["source_root"])
        metadata_argv = _cargo_metadata_argv(source / RUST_ROOT_REL, target)
        command_plan["metadata"].append({
            "label": f"metadata-{name}", "argv": metadata_argv,
            "cwd": str(source.resolve()),
            "retained_source_root": str((receipt_dir / "source-projections" / name).resolve()),
            "environment": _child_environment(metadata_argv, source),
            "cargo_config_policy": "exact admitted cwd config and private-home absence checked immediately before launch",
        })
        if name != "canonical":
            target_dir = temp_root / f"target-{name}"
            build_argv = _cargo_command(source, target_dir, source / RUST_ROOT_REL)
            command_plan["build"].append({
                "label": f"build-{name}", "argv": build_argv,
                "cwd": str(source.resolve()),
                "retained_source_root": str((receipt_dir / "source-projections" / name).resolve()),
                "environment": _child_environment(build_argv, source, target_dir=target_dir),
                "cargo_config_policy": "exact admitted cwd config and private-home absence checked immediately before launch",
            })
    _write_durable_json(receipt_dir / "phase-inputs-before-cargo.json", {
        "candidate_commit": candidate_commit,
        "git_source_inputs": source_rows,
        "source_manifest_sha256": {
            name: _sha256(_json_bytes(info["source_manifest"]))
            for name, info in projection_infos.items()
        },
        "projected_lock_sha256": {
            name: info["projected_lock_sha256"] for name, info in projection_infos.items()
        },
        "command_plan": command_plan,
    })

    metadata_results = {}
    metadata_documents = {}
    graph = None
    for name in ("canonical", "baseline", "mutant"):
        source = Path(projection_infos[name]["source_root"])
        projection_root = source / RUST_ROOT_REL
        metadata, command_receipt = _verified_cargo_metadata(
            source, projection_root, target,
            (projection_root / "Cargo.lock").read_bytes(),
            receipt_label=f"metadata-{name}",
            candidate_paths=set(projection_infos[name]["package_tree_sha256"]),
        )
        current_graph = _selected_graph(metadata, target, lock_bytes=(projection_root / "Cargo.lock").read_bytes())
        if graph is None:
            graph = current_graph
        elif current_graph != graph:
            raise RuntimeError(f"Cargo graph differs in {name} projection")
        _write_durable_json(receipt_dir / f"metadata-{name}.json", metadata)
        metadata_results[name] = command_receipt
        metadata_documents[name] = metadata
    if graph is None:
        raise RuntimeError("no Cargo dependency graph was read")
    if any("|registry+" in item["identity"] for item in graph["packages"]):
        raise RuntimeError("selected Cargo closure unexpectedly contains registry packages")
    if any("adler2|" in item["identity"] for item in graph["packages"]):
        raise RuntimeError("selected Cargo closure unexpectedly contains adler2")
    for name in projection_infos:
        source = Path(projection_infos[name]["source_root"])
        cargo_lock = source / RUST_ROOT_REL / "Cargo.lock"
        if cargo_lock.read_bytes() != projected_lock:
            raise RuntimeError(f"Cargo changed the locked selected projection during {name} metadata")

    _write_durable_json(receipt_dir / "canonical-Cargo.lock", {"sha256": _sha256(lock_bytes), "bytes": len(lock_bytes)})
    (receipt_dir / "canonical-Cargo.lock.raw").write_bytes(lock_bytes)
    (receipt_dir / "projected-Cargo.lock.raw").write_bytes(projected_lock)
    if _METADATA_ONLY:
        home_entries = sorted(path.name for path in _CARGO_HOME.iterdir())
        if ( _CARGO_HOME / "registry").exists() or ( _CARGO_HOME / "git").exists():
            raise RuntimeError("metadata-only Cargo home contains registry or Git cache state")
        summary_path = receipt_dir / "latest.json"
        _write_durable_json(summary_path, {
            "schema": "BVMS58-selected-metadata-v1",
            "status": "RESOLVER_ONLY",
            "candidate_commit": candidate_commit,
            "host": host,
            "filter_target": target,
            "qualification": "Linux foreign-target metadata only; no compilation or native execution",
            "tool_inputs": tool_inputs,
            "supervisor": supervisor,
            "cargo_version": cargo_version.strip(),
            "git_version": git_version.strip(),
            "apple_toolchain": apple_toolchain,
            "cargo_home_entries": home_entries,
            "cargo_home_has_registry": False,
            "metadata_commands": metadata_results,
            "metadata_sha256": {
                name: _hash_file(receipt_dir / f"metadata-{name}.json")
                for name in ("canonical", "baseline", "mutant")
            },
            "selected_graph": graph,
            "git_source_inputs": source_rows,
            "git_source_directories": source_directories,
            "canonical_lock_sha256": _sha256(lock_bytes),
            "projected_lock_sha256": _sha256(projected_lock),
        })
        return {"receipt": str(summary_path), "graph_packages": len(graph["packages"]),
                "filter_target": target, "rustc_host": host,
                "metadata_only": True, "qualification": "resolver-only"}

    baseline = _run_copy(
        repo, temp_root, "baseline", projection_infos["baseline"], False, graph, receipt_dir,
        metadata_documents["baseline"], metadata_results["baseline"],
    )
    mutant = _run_copy(
        repo, temp_root, "mutant", projection_infos["mutant"], True, graph, receipt_dir,
        metadata_documents["mutant"], metadata_results["mutant"],
    )
    status_after, status_hash_after = _candidate_status(repo, receipt_dir)
    if status_after != checkout_status_before:
        raise RuntimeError("candidate checkout status changed during isolated control")
    receipt = {
        "schema": "BVMS58-native-waiter-control-v2",
        "status": "PASS",
        "candidate_commit": candidate_commit,
        "tool_inputs": tool_inputs,
        "supervisor": supervisor,
        "git_version": git_version.strip(),
        "git_version_command": git_version_receipt,
        "host": {"platform": platform.platform(), "target": target,
                 "rustc": rustc_receipt, "cargo_version": cargo_version.strip(),
                 "cargo_version_command": cargo_version_receipt},
        "apple_toolchain": apple_toolchain,
        "metadata_commands": metadata_results,
        "selected_graph": graph,
        "canonical_workspace_sha256": _sha256(workspace_bytes),
        "canonical_lock_sha256": _sha256(lock_bytes),
        "projected_lock_sha256": _sha256(projected_lock),
        "candidate_checkout_status_sha256_before": checkout_status_hash_before,
        "candidate_checkout_status_sha256_after": status_hash_after,
        "runs": [baseline, mutant],
    }
    receipt_file = receipt_dir / "latest.json"
    _write_durable_json(receipt_file, receipt)
    return {"receipt": str(receipt_file), "graph_packages": len(graph["packages"]), "target": target}


def run_gate(repo: Path, *, metadata_only: bool = False) -> dict[str, Any]:
    """Run one durable attempt; keep command evidence even if a stage fails."""
    global _ACTIVE_RECEIPT_DIR, _COMMAND_SEQUENCE, _METADATA_ONLY
    _METADATA_ONLY = metadata_only
    _reject_symlink_ancestors(repo)
    repo = repo.absolute()
    attempt = uuid.uuid4().hex
    receipt_dir = repo / ".tools/receipts/board-vm-bluetooth-write-controls" / f"run-{attempt}"
    _reject_symlink_ancestors(receipt_dir)
    receipt_dir.mkdir(parents=True, exist_ok=False)
    _reject_symlink_ancestors(receipt_dir)
    _ACTIVE_RECEIPT_DIR = receipt_dir
    _COMMAND_SEQUENCE = 0
    initial = {
        "status": "running",
        "attempt": attempt,
        "candidate_head": "unknown",
        "candidate_source_sha256": "unknown",
    }
    try:
        _write_durable_json(receipt_dir / "run-state.json", initial)
        with tempfile.TemporaryDirectory(prefix="owned-temp-") as temporary:
            try:
                result = _run_gate(repo, receipt_dir, Path(temporary).resolve())
            except Exception as error:
                initial.update({"status": "failed", "error_type": type(error).__name__, "error": str(error)})
                _write_durable_json(receipt_dir / "run-state.json", initial)
                raise
            initial.update({"status": "pass", "result": result})
            _write_durable_json(receipt_dir / "run-state.json", initial)
            return result
    except Exception as error:
        initial.update({"status": "failed", "error_type": type(error).__name__, "error": str(error)})
        _write_durable_json(receipt_dir / "run-state.json", initial)
        raise
    finally:
        _ACTIVE_RECEIPT_DIR = None


def _repository_root_from_script_path(script_path: str | Path) -> Path:
    """Resolve the tracked entry script's lexical root without following aliases."""
    invoked = Path(script_path)
    script = Path(os.path.abspath(os.fspath(invoked)))
    try:
        invoked_physical = invoked.resolve(strict=True)
        script_physical = script.resolve(strict=True)
    except OSError as error:
        raise RuntimeError(f"control script path is unavailable: {script}") from error
    if invoked_physical != script_physical or script_physical != script:
        raise RuntimeError("control script path traverses a symlink")
    return script.parents[2]


def main() -> int:
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--metadata-only", action="store_true",
        help="run selected locked/offline Cargo metadata only; never claims native qualification",
    )
    args = parser.parse_args()
    if sys.platform != "darwin" and not args.metadata_only:
        print("BVMS58_NATIVE_WAITER_CONTROL=SKIP reason=requires_macos_host")
        return 0
    try:
        repo = _repository_root_from_script_path(__file__)
    except RuntimeError as error:
        print(f"BVMS58_NATIVE_WAITER_CONTROL=FAIL {error}", file=sys.stderr)
        return 1
    try:
        result = run_gate(repo, metadata_only=args.metadata_only)
    except (RuntimeError, ValueError, TypeError, KeyError, OSError, shutil.Error) as error:
        print(f"BVMS58_NATIVE_WAITER_CONTROL=FAIL {error}", file=sys.stderr)
        return 1
    if args.metadata_only:
        print(
            "BVMS58_SELECTED_METADATA=PASS "
            f"host={result['rustc_host']} filter_target={result['filter_target']} "
            f"packages={result['graph_packages']} receipt={result['receipt']}"
        )
    else:
        print(
            "BVMS58_NATIVE_WAITER_CONTROL=PASS "
            f"target={result['target']} packages={result['graph_packages']} receipt={result['receipt']}"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
