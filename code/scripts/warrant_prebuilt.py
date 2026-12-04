#!/usr/bin/env python3
"""Run the VOS-D174 bitmap evidence suite against Cargo's exact test binary."""
from __future__ import annotations

import ctypes
import hashlib
import json
import math
import ntpath
import os
import pathlib
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable, Mapping, Sequence
from typing import Any

try:
    import tomllib
except ImportError:  # Python 3.9/3.10 may have tomli installed by the toolchain.
    try:
        import tomli as tomllib  # type: ignore[no-redef]
    except ImportError:  # pragma: no cover - requires an older supported interpreter.
        tomllib = None  # type: ignore[assignment]

import warrant_negctl


class GateError(RuntimeError):
    """A fail-closed D174 refusal with a bounded user-facing message."""


SCRIPT = pathlib.Path(__file__).resolve()
REPO = SCRIPT.parents[2]
PACKAGE = REPO / "code" / "packages" / "rust" / "vos-sched-fp-bitmap"
WORKSPACE = PACKAGE.parent
SPEC = REPO / "code" / "specs" / "vos-sched-fp-bitmap.warrant"
RUNNER = SCRIPT.with_name("warrant_prebuilt_runner.py")
NEGCTL = SCRIPT.with_name("warrant_negctl.py")
LINUX_GUARD = SCRIPT.with_name("warrant_process_linux.py")
MANIFEST = PACKAGE / "evidence" / "test-manifest.json"
WINDOWS_GUARD = SCRIPT.with_name("warrant_process_windows.py")
WINDOWS_LEASE = SCRIPT.with_name("warrant_lease_windows.py")
RUN_BUDGET = 90 * 60
CONTROL_BUDGET = 20 * 60
MAX_PLAN_BYTES = 64 * 1024
MAX_PLAN_ROWS = 512
MAX_JSON_RECORD = 1024 * 1024
MAX_JSON_BYTES = 64 * 1024 * 1024
MAX_JSON_RECORDS = 65_536
MAX_JSON_DEPTH = 64
MAX_PATH_BYTES = 16 * 1024
MAX_ENV_UNITS = 32_767
MAX_EXECUTABLE_BYTES = 512 * 1024 * 1024
MAX_INVENTORY_FILES = 4096
MAX_INVENTORY_BYTES = 128 * 1024 * 1024
MAX_MANIFEST_BYTES = 1024 * 1024
MAX_DIAGNOSTIC_BYTES = 128 * 1024 * 1024
MAX_DIAGNOSTIC_FILES = 64
MAX_JOB_DIAGNOSTIC_PIDS = 16
MAX_JOB_DIAGNOSTIC_BASENAME = 128
EXPECTED_ROWS = 73
# SHA-256 of the ASCII IDs in the reviewed checked-in bitmap manifest, sorted
# lexically and joined with LF plus one final LF. This closed pilot roster is
# an independent policy input; it is not derived from the fresh manifest.
EXPECTED_ROSTER_SHA256 = "efc81055d78253995af754cab2e7014175c7eee4de83d38876ad49222025ed19"
EXPECTED_PLAN_SHA256 = "d07c1db9b17c8ff87154ffcdcb1cfa1b9c9c8c28f26f7cc80756c1cf4e8d6f11"
MODULE = "vos_sched_fp_bitmap"
PACKAGE_NAME = "vos-sched-fp-bitmap"
FAULT_ID = re.compile(r"warrant/vos_sched_fp_bitmap/(?:exhaustive|example)/[A-Za-z0-9_-]+\Z")
POSITIVE_ID = re.compile(
    r"warrant/vos_sched_fp_bitmap/(?:example|exhaustive|property|fuzz)/[A-Za-z0-9_-]+\Z"
    r"|warrant/vos_sched_fp_bitmap/negctl/(?:example|exhaustive|property|fuzz)/"
    r"[A-Za-z0-9_-]+/[A-Za-z0-9_-]+\Z"
)
PLAN_LINE = re.compile(rb"1\.\.([0-9]+)[ \t]*\Z")
POINT_LINE = re.compile(rb"(ok|not ok) ([0-9]+)(.*)\Z")
TODO_SKIP = re.compile(rb"#\s*(TODO|SKIP)\b", re.IGNORECASE)


def _no_link_component(st: os.stat_result) -> bool:
    if stat.S_ISLNK(st.st_mode):
        return False
    attr = getattr(st, "st_file_attributes", 0)
    return not (attr & getattr(stat, "FILE_ATTRIBUTE_REPARSE_POINT", 0x400))


def _check_path(path: pathlib.Path, *, expect: str | None = None) -> os.stat_result:
    """Inspect every absolute component without following a link/reparse point."""
    raw = os.fspath(path)
    try:
        if len(raw.encode("utf-8", "strict")) > MAX_PATH_BYTES:
            raise GateError("path exceeds the 16 KiB limit")
    except UnicodeEncodeError as exc:
        raise GateError("path is not valid UTF-8") from exc
    absolute = path.absolute()
    anchor = pathlib.Path(absolute.anchor)
    parts = absolute.parts
    current = anchor
    last: os.stat_result | None = None
    for component in parts[1:]:
        if component in {".", ".."}:
            raise GateError(f"path contains a dot component: {path}")
        current = current / component
        item = os.lstat(current)
        if not _no_link_component(item):
            raise GateError(f"link or reparse point in path: {current}")
        last = item
    if last is None:
        last = os.lstat(anchor)
    if expect == "file" and not stat.S_ISREG(last.st_mode):
        raise GateError(f"not a regular file: {path}")
    if expect == "dir" and not stat.S_ISDIR(last.st_mode):
        raise GateError(f"not a directory: {path}")
    return last


def _check_windows_drive_anchor(path: pathlib.Path) -> None:
    """Reject a reparse or non-directory native Windows drive root."""
    anchor = path.anchor
    if not anchor:
        raise GateError("Windows path has no drive anchor")
    info = os.lstat(anchor)
    if not _no_link_component(info) or not stat.S_ISDIR(info.st_mode):
        raise GateError("Windows path drive anchor is a link or reparse point")


def _windows_drive_type(anchor: str) -> int | None:
    """Return GetDriveTypeW's result, or None when the query is unavailable."""
    try:
        get_drive_type = ctypes.windll.kernel32.GetDriveTypeW
        get_drive_type.argtypes = [ctypes.c_wchar_p]
        get_drive_type.restype = ctypes.c_uint
        return int(get_drive_type(anchor))
    except (AttributeError, OSError, TypeError, ValueError, ctypes.ArgumentError):
        # D216's optional admission must fail closed if the native query is
        # absent, errors, or cannot be framed as a drive type.
        return None


def _check_windows_fixed_drive_anchor(path: pathlib.Path) -> None:
    """Require both a safe anchor and DRIVE_FIXED for the D216 sysroot pin."""
    _check_windows_drive_anchor(path)
    try:
        drive_type = _windows_drive_type(path.anchor)
    except (AttributeError, OSError, TypeError, ValueError, ctypes.ArgumentError) as exc:
        raise GateError("cannot verify the Windows sysroot library drive type") from exc
    if drive_type != 3:  # DRIVE_FIXED
        raise GateError("Windows sysroot library path requires a fixed drive")


def _is_target_tree_path(resolved: pathlib.PurePath, target: pathlib.PurePath) -> bool:
    """Return false for another drive/share instead of raising during containment."""
    return resolved.is_relative_to(target)


def _check_existing_ancestors(path: pathlib.Path) -> None:
    absolute = path.absolute()
    if any(component in {".", ".."} for component in absolute.parts[1:]):
        raise GateError(f"path contains a dot component: {path}")
    for parent in reversed(absolute.parents):
        try:
            info = os.lstat(parent)
        except FileNotFoundError:
            continue
        if not _no_link_component(info):
            raise GateError(f"link or reparse point in path: {parent}")
        if not stat.S_ISDIR(info.st_mode):
            raise GateError(f"path parent is not a directory: {parent}")
    try:
        target_info = os.lstat(absolute)
    except FileNotFoundError:
        return
    if not _no_link_component(target_info) or not stat.S_ISDIR(target_info.st_mode):
        raise GateError(f"Cargo target path is not a real directory: {absolute}")


def _file_identity_from_fd(fd: int) -> tuple[int, bytes | int]:
    if os.name == "nt":
        from warrant_lease_windows import file_identity_from_fd

        return file_identity_from_fd(fd)
    info = os.fstat(fd)
    if not stat.S_ISREG(info.st_mode):
        raise GateError("opened manifest is not a regular file")
    return info.st_dev, info.st_ino


def _open_binary_descriptor(
    path: pathlib.Path, flags: int, mode: int = 0o600
) -> int:
    """Open a raw-byte descriptor in binary mode on Windows."""
    return os.open(path, flags | getattr(os, "O_BINARY", 0), mode)


def _basic_file_identity_from_fd(fd: int) -> tuple[int, int]:
    """Read a regular-file identity without imposing manifest-only link rules."""
    info = os.fstat(fd)
    if not stat.S_ISREG(info.st_mode):
        raise GateError("opened input is not a regular file")
    return info.st_dev, info.st_ino


def _read_file_with_identity(
    path: pathlib.Path,
    limit: int,
    *,
    identity_reader: Callable[[int], tuple[int, bytes | int]] | None = None,
) -> tuple[bytes, tuple[int, bytes | int]]:
    metadata = _check_path(path, expect="file")
    if metadata.st_size > limit:
        raise GateError(f"file exceeds {limit} bytes: {path}")
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0)
    fd = _open_binary_descriptor(path, flags)
    try:
        opened = os.fstat(fd)
        if not os.path.samestat(metadata, opened):
            raise GateError(f"file changed between path inspection and open: {path}")
        identity = (identity_reader or _basic_file_identity_from_fd)(fd)
        chunks: list[bytes] = []
        total = 0
        while True:
            block = os.read(fd, min(64 * 1024, limit + 1 - total))
            if not block:
                break
            total += len(block)
            if total > limit:
                raise GateError(f"file grew beyond {limit} bytes: {path}")
            chunks.append(block)
        current = os.lstat(path)
        if not _no_link_component(current) or not os.path.samestat(opened, current):
            raise GateError(f"file path changed while being read: {path}")
        if total != metadata.st_size or total != opened.st_size:
            raise GateError(f"file changed while being read: {path}")
        return b"".join(chunks), identity
    finally:
        os.close(fd)


def _read_file(path: pathlib.Path, limit: int) -> bytes:
    return _read_file_with_identity(path, limit)[0]


def _deep_merge(destination: dict[str, Any], source: Mapping[str, Any]) -> None:
    for key, value in source.items():
        if isinstance(value, Mapping) and isinstance(destination.get(key), dict):
            _deep_merge(destination[key], value)
        elif isinstance(value, Mapping):
            nested: dict[str, Any] = {}
            _deep_merge(nested, value)
            destination[key] = nested
        elif isinstance(value, list) and isinstance(destination.get(key), list):
            # Cargo concatenates layered config arrays. Replacing an earlier
            # rustflags array here could hide a profile/target override.
            destination[key] = destination[key] + value
        else:
            destination[key] = value


def _parse_toml(path: pathlib.Path, *, max_bytes: int = 1024 * 1024) -> dict[str, Any]:
    if tomllib is None:
        raise GateError("D174 requires Python with a standard TOML parser")
    raw = _read_file(path, max_bytes)
    try:
        value = tomllib.loads(raw.decode("utf-8", "strict"))
    except (UnicodeDecodeError, ValueError, RecursionError) as exc:
        raise GateError(f"cannot parse Cargo input {path}: {exc}") from exc
    if not isinstance(value, dict):
        raise GateError(f"Cargo input is not a TOML table: {path}")
    return value


def _config_file(directory: pathlib.Path) -> pathlib.Path | None:
    modern = directory / ".cargo" / "config.toml"
    legacy = directory / ".cargo" / "config"
    present: list[pathlib.Path] = []
    for candidate in (modern, legacy):
        try:
            _check_path(candidate, expect="file")
        except FileNotFoundError:
            continue
        present.append(candidate)
    if len(present) > 1:
        raise GateError(f"ambiguous Cargo config files in {directory / '.cargo'}")
    return present[0] if present else None


def _load_config_with_includes(
    path: pathlib.Path,
    *,
    visiting: set[pathlib.Path],
    loaded: list[pathlib.Path],
    total_bytes: list[int],
) -> dict[str, Any]:
    real = path.absolute()
    if real in visiting:
        raise GateError(f"Cargo config include cycle at {path}")
    if len(loaded) >= 64:
        raise GateError("Cargo config include count exceeds 64")
    doc = _parse_toml(path)
    total_bytes[0] += _check_path(path, expect="file").st_size
    if total_bytes[0] > 4 * 1024 * 1024:
        raise GateError("Cargo config inputs exceed 4 MiB")
    visiting.add(real)
    loaded.append(real)
    merged: dict[str, Any] = {}
    includes = doc.pop("include", [])
    if not isinstance(includes, list) or any(not isinstance(value, str) for value in includes):
        raise GateError(f"Cargo config include must be a string list: {path}")
    for include in includes:
        candidate = (path.parent / include).absolute()
        _deep_merge(
            merged,
            _load_config_with_includes(
                candidate,
                visiting=visiting,
                loaded=loaded,
                total_bytes=total_bytes,
            ),
        )
    _deep_merge(merged, doc)
    visiting.remove(real)
    return merged


def _cargo_config(package: pathlib.Path, environ: Mapping[str, str]) -> tuple[dict[str, Any], list[pathlib.Path]]:
    files: list[pathlib.Path] = []
    cargo_home = pathlib.Path(environ.get("CARGO_HOME", pathlib.Path.home() / ".cargo"))
    # CARGO_HOME config lives directly in CARGO_HOME (unlike project .cargo files).
    try:
        _check_path(cargo_home, expect="dir")
    except FileNotFoundError:
        pass
    else:
        modern = cargo_home / "config.toml"
        legacy = cargo_home / "config"
        present: list[pathlib.Path] = []
        for candidate in (modern, legacy):
            try:
                _check_path(candidate, expect="file")
            except FileNotFoundError:
                continue
            present.append(candidate)
        if len(present) > 1:
            raise GateError(f"ambiguous Cargo config files in {cargo_home}")
        if present:
            files.append(present[0])
    ancestors = [package, *package.parents]
    for directory in reversed(ancestors):
        candidate = _config_file(directory)
        if candidate is not None:
            files.append(candidate)
    loaded: list[pathlib.Path] = []
    total_bytes = [0]
    merged: dict[str, Any] = {}
    for path in files:
        _deep_merge(
            merged,
            _load_config_with_includes(
                path,
                visiting=set(),
                loaded=loaded,
                total_bytes=total_bytes,
            ),
        )
    return merged, loaded


def _reject_target_overrides(config: Mapping[str, Any], environ: Mapping[str, str]) -> None:
    if "paths" in config:
        raise GateError("Cargo path overrides are not allowed in the D174 dependency graph")
    if "patch" in config or "replace" in config:
        raise GateError("Cargo dependency-source overrides are not allowed in D174 config")
    for name in environ:
        if name.upper() == "CARGO_BUILD_TARGET":
            raise GateError("CARGO_BUILD_TARGET is set; D174 requires Cargo's native default target")
    for name, value in environ.items():
        upper = name.upper()
        if upper.startswith("CARGO_TARGET_") and upper.endswith("_RUNNER") and value:
            raise GateError(f"unapproved Cargo runner environment override: {name}")
    environment_names = {name.upper(): name for name in environ}
    for name in (
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "CARGO_BUILD_RUSTC",
        "CARGO_BUILD_RUSTC_WRAPPER",
        "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
    ):
        if name in environment_names:
            raise GateError(f"compiler wrapper is not allowed in D174: {environment_names[name]}")
    build = config.get("build", {})
    if not isinstance(build, Mapping):
        raise GateError("Cargo build configuration is not a table")
    if build.get("target") is not None:
        raise GateError("Cargo build.target is set; D174 requires the native default target")
    if any(build.get(key) for key in ("rustc-wrapper", "rustc-workspace-wrapper")):
        raise GateError("Cargo rustc wrapper is not allowed in D174")
    flag_sources: list[tuple[str, Any]] = [("build.rustflags", build.get("rustflags", []))]
    target_tables = config.get("target", {})
    if not isinstance(target_tables, Mapping):
        raise GateError("Cargo target configuration is not a table")
    for selector, values in target_tables.items():
        if isinstance(values, Mapping):
            if values.get("runner") is not None:
                raise GateError(f"preconfigured Cargo runner is not allowed: target.{selector}.runner")
            flag_sources.append((f"target.{selector}.rustflags", values.get("rustflags", [])))
    for name, value in environ.items():
        upper = name.upper()
        if (
            upper in {"RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS"}
            or (
                upper.startswith("CARGO_TARGET_")
                and upper.endswith("_RUSTFLAGS")
            )
        ) and value != "":
            raise GateError(f"nonempty compiler rustflags are not allowed in D174: {name}")
    for name, value in flag_sources:
        if isinstance(value, str):
            pieces = [value] if value else []
        elif isinstance(value, list) and all(isinstance(piece, str) for piece in value):
            pieces = value
        elif value in (None, []):
            pieces = []
        else:
            raise GateError(f"Cargo {name} is not a string/list of strings")
        if pieces:
            raise GateError(f"nonempty Cargo {name} is not allowed in D174")
    configured_env = config.get("env", {})
    if not isinstance(configured_env, Mapping):
        raise GateError("Cargo env configuration is not a table")
    restricted = {
        "RUSTC",
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "CARGO_BUILD_RUSTFLAGS",
        "CARGO_BUILD_RUSTC",
        "CARGO_BUILD_RUSTC_WRAPPER",
        "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
        "CARGO_BUILD_TARGET",
        "CARGO_PROFILE_TEST_DEBUG",
        "CARGO_PROFILE_DEV_DEBUG",
    }
    for key in configured_env:
        normalized = key.upper()
        if (
            normalized in restricted
            or normalized.startswith(("WARRANT_EVIDENCE_", "VOS_D174_"))
            or (
                normalized.startswith("CARGO_TARGET_") and normalized.endswith("_RUNNER")
            )
            or (
                normalized.startswith("CARGO_TARGET_")
                and normalized.endswith("_RUSTFLAGS")
            )
        ):
            raise GateError(f"Cargo [env] configuration overrides a D174 toolchain input: {key}")


def _reject_workspace_source_overrides(workspace: Mapping[str, Any]) -> None:
    if "patch" in workspace or "replace" in workspace:
        raise GateError("Cargo workspace dependency-source overrides are unsupported in D174")
    body = workspace.get("workspace", {})
    if not isinstance(body, Mapping):
        raise GateError("Cargo workspace configuration is malformed")
    if body.get("dependencies"):
        raise GateError("Cargo workspace dependency indirection is unsupported in D174")


def _validate_workspace_membership(workspace: Mapping[str, Any]) -> None:
    body = workspace.get("workspace")
    if not isinstance(body, Mapping):
        raise GateError("Cargo workspace configuration is malformed")
    members = body.get("members")
    member = PACKAGE.relative_to(WORKSPACE).as_posix()
    if (
        body.get("resolver") != "2"
        or not isinstance(members, list)
        or not all(isinstance(value, str) for value in members)
        or member not in members
    ):
        raise GateError("Cargo workspace membership or resolver differs from the closed D174 workspace")


def _debug_value(config: Mapping[str, Any], manifest: Mapping[str, Any], environ: Mapping[str, str]) -> Any:
    profile = config.get("profile", {})
    manifest_profiles = manifest.get("profile", {})
    if not isinstance(profile, Mapping) or not isinstance(manifest_profiles, Mapping):
        raise GateError("Cargo profile configuration is not a table")
    test_config = profile.get("test", {})
    dev_config = profile.get("dev", {})
    test_manifest = manifest_profiles.get("test", {})
    dev_manifest = manifest_profiles.get("dev", {})
    for table in (test_config, dev_config, test_manifest, dev_manifest):
        if table and not isinstance(table, Mapping):
            raise GateError("Cargo profile settings are not tables")
    for profiles in (profile, manifest_profiles):
        if any(
            isinstance(profiles.get(name), Mapping)
            and isinstance(profiles[name].get("package"), Mapping)
            and any(
                isinstance(override, Mapping) and "debug" in override
                for override in profiles[name]["package"].values()
            )
            for name in ("test", "dev")
        ):
            raise GateError("package-specific Cargo profile debug overrides are unsupported")

    # Resolve Cargo's effective `test.debug`: the test slot overrides the
    # inherited dev slot regardless of whether the value came from the
    # environment, discovered config, or the workspace manifest.
    if environ.get("CARGO_PROFILE_TEST_DEBUG") is not None:
        raw: Any = environ["CARGO_PROFILE_TEST_DEBUG"]
    elif isinstance(test_config, Mapping) and "debug" in test_config:
        raw = test_config["debug"]
    elif isinstance(test_manifest, Mapping) and "debug" in test_manifest:
        raw = test_manifest["debug"]
    elif environ.get("CARGO_PROFILE_DEV_DEBUG") is not None:
        raw = environ["CARGO_PROFILE_DEV_DEBUG"]
    elif isinstance(dev_config, Mapping) and "debug" in dev_config:
        raw = dev_config["debug"]
    elif isinstance(dev_manifest, Mapping) and "debug" in dev_manifest:
        raw = dev_manifest["debug"]
    else:
        raw = True
    if isinstance(raw, str):
        value = raw.strip().lower()
        if value in {"true", "2", "full"}:
            return 2
        if value in {"false", "0", "none"}:
            return 0
        if value in {"1", "limited"}:
            return 1
        if value in {"line-tables-only", "line-directives-only"}:
            return value
        raise GateError(f"unsupported effective Cargo debug setting: {raw!r}")
    if raw is True:
        return 2
    if raw is False:
        return 0
    if isinstance(raw, int) and raw in (0, 1, 2):
        return raw
    raise GateError(f"unsupported effective Cargo debug setting: {raw!r}")


def _host_facts(
    environ: Mapping[str, str],
    config: Mapping[str, Any],
    *,
    deadline: float,
    run_guarded: Callable[..., tuple[int, bytes, bytes, str | None, bool, bool, bool]],
) -> dict[str, str]:
    build = config.get("build", {})
    configured_rustc = build.get("rustc") if isinstance(build, Mapping) else None
    rustc = environ.get("RUSTC", configured_rustc or "rustc")
    if not isinstance(rustc, str):
        raise GateError("effective Cargo rustc setting is not one executable path")
    if "\x00" in rustc:
        raise GateError("RUSTC path contains a NUL character")
    search_path = environ.get("PATH")
    rustc_path = shutil.which(rustc, path=search_path)
    if rustc_path is None:
        raise GateError("cannot resolve rustc")

    def query(argv: Sequence[str], label: str) -> tuple[bytes, bytes]:
        now = time.monotonic()
        if now >= deadline:
            raise GateError(f"overall D174 deadline expired before {label}")
        query_deadline = min(deadline, now + 30.0)
        code, stdout, stderr, error, timed_out, overflow, clean = run_guarded(
            argv,
            cwd=PACKAGE,
            env=environ,
            deadline=query_deadline,
            max_bytes=64 * 1024,
        )
        if error or timed_out or overflow or clean is not True:
            raise GateError(
                f"{label} failed under process-tree supervision: "
                f"{error or 'timed out, overflowed, or left a live process'}"
            )
        if code != 0:
            raise GateError(f"{label} exited with status {code}")
        if len(stdout) > 64 * 1024 or len(stderr) > 64 * 1024:
            raise GateError(f"{label} output exceeds the 64 KiB query limit")
        if time.monotonic() >= query_deadline:
            raise GateError(f"{label} exceeded its bounded query deadline")
        return stdout, stderr

    rustc_stdout, _rustc_stderr = query([rustc_path, "-vV"], "rustc -vV")
    text = rustc_stdout.decode("utf-8", "strict")
    match = re.search(r"(?m)^host: ([A-Za-z0-9_.-]+)$", text)
    if match is None:
        raise GateError("rustc -vV did not report one host triple")
    host = match.group(1)
    cargo = shutil.which("cargo", path=search_path)
    if cargo is None:
        raise GateError("cannot resolve Cargo")
    cargo_stdout, _cargo_stderr = query([cargo, "--version"], "cargo --version")
    sysroot: pathlib.Path | None = None
    sysroot_libdir: pathlib.Path | None = None
    sysroot_bindir: pathlib.Path | None = None
    if sys.platform == "linux":
        paths_stdout, _paths_stderr = query(
            [
                rustc_path,
                "--print",
                "sysroot",
                "--print",
                "target-libdir",
                "--target",
                host,
            ],
            "rustc sysroot and target-libdir query",
        )
        sysroot, runtime_libdir, sysroot_libdir = _parse_linux_rustc_paths(
            paths_stdout, host
        )
    elif sys.platform == "win32":
        paths_stdout, _paths_stderr = query(
            [
                rustc_path,
                "--print",
                "sysroot",
                "--print",
                "target-libdir",
                "--target",
                host,
            ],
            "rustc sysroot and target-libdir query",
        )
        (
            sysroot,
            runtime_libdir,
            sysroot_bindir,
            sysroot_libdir,
        ) = _parse_windows_rustc_paths(paths_stdout, host)
    else:
        runtime_stdout, _runtime_stderr = query(
            [rustc_path, "--print", "target-libdir", "--target", host],
            "rustc target-libdir query",
        )
        runtime_libdir_text = runtime_stdout.decode("utf-8", "strict").strip()
        if not runtime_libdir_text:
            raise GateError("rustc reported an empty native runtime library directory")
        runtime_libdir = pathlib.Path(runtime_libdir_text)
        if not runtime_libdir.is_absolute():
            raise GateError("rustc native runtime library directory is not absolute")
        _check_path(runtime_libdir, expect="dir")
    if sys.platform == "linux" and "linux" not in host:
        raise GateError(f"active rustc host {host!r} is not native Linux")
    if os.name == "nt" and "windows" not in host:
        raise GateError(f"active rustc host {host!r} is not native Windows")
    facts = {
        "cargo": cargo,
        "cargo_version": cargo_stdout.decode("utf-8", "replace").strip(),
        "host": host,
        "runtime_libdir": str(runtime_libdir.resolve(strict=True)),
        "rustc": rustc_path,
        "rustc_version": rustc_stdout.decode("utf-8", "replace").splitlines()[0],
    }
    if sysroot is not None:
        facts["sysroot"] = str(sysroot)
    if sysroot_libdir is not None:
        facts["sysroot_libdir"] = str(sysroot_libdir)
    if sysroot_bindir is not None:
        facts["sysroot_bindir"] = str(sysroot_bindir)
    return facts


def _parse_linux_rustc_paths(
    raw: bytes,
    host: str,
) -> tuple[pathlib.Path, pathlib.Path, pathlib.Path | None]:
    """Parse rustc's ordered sysroot/target-libdir facts without path rewriting."""
    lines = raw.split(b"\n")
    final_line_terminated = raw.endswith(b"\n")
    if final_line_terminated:
        lines.pop()
    if len(lines) != 2:
        raise GateError("rustc sysroot query must return exactly two path lines")

    spellings: list[str] = []
    for index, line in enumerate(lines):
        line_terminated = index < len(lines) - 1 or final_line_terminated
        if line_terminated and line.endswith(b"\r"):
            line = line[:-1]
        if not line or b"\r" in line:
            raise GateError("rustc sysroot query contains an empty or malformed path line")
        try:
            spelling = line.decode("utf-8", "strict")
        except UnicodeDecodeError as exc:
            raise GateError("rustc sysroot query path is not UTF-8") from exc
        if "\x00" in spelling or not spelling.startswith("/"):
            raise GateError("rustc sysroot query path is not absolute")
        components = [] if spelling == "/" else spelling[1:].split("/")
        if any(component in {"", ".", ".."} for component in components):
            raise GateError("rustc sysroot query path spelling is not canonical")
        path = pathlib.Path(spelling)
        if str(path) != spelling or not path.is_absolute():
            raise GateError("rustc sysroot query path spelling would be normalized")
        try:
            _check_path(path, expect="dir")
            resolved = path.resolve(strict=True)
        except OSError as exc:
            raise GateError(f"rustc sysroot query path is unavailable: {exc}") from exc
        if str(resolved) != spelling:
            raise GateError("rustc sysroot query path does not name its canonical directory")
        spellings.append(spelling)

    sysroot = pathlib.Path(spellings[0])
    runtime_libdir = pathlib.Path(spellings[1])
    try:
        runtime_relative = runtime_libdir.relative_to(sysroot)
    except ValueError as exc:
        raise GateError("rustc target-libdir is outside its reported sysroot") from exc
    if runtime_relative.parts[-3:] != ("rustlib", host, "lib"):
        raise GateError("rustc target-libdir does not end in rustlib/<host>/lib")
    try:
        _check_path(runtime_libdir, expect="dir")
    except OSError as exc:
        raise GateError(f"rustc target-libdir is unavailable: {exc}") from exc
    if str(runtime_libdir.resolve(strict=True)) != spellings[1]:
        raise GateError("rustc target-libdir does not name its canonical directory")

    # Rust installations may use lib64, lib32, or another configured parent
    # for the target runtime. Keep that queried path valid independently of
    # the optional Rustup loader entry at the separately derived sysroot/lib.
    sysroot_libdir = sysroot / "lib"
    if str(sysroot_libdir) != os.path.join(spellings[0], "lib"):
        raise GateError("derived rustc sysroot lib path would be normalized")
    try:
        _check_path(sysroot_libdir, expect="dir")
        if str(sysroot_libdir.resolve(strict=True)) != str(sysroot_libdir):
            raise GateError("derived rustc sysroot lib path is not canonical")
    except (OSError, GateError):
        # The existing target-libdir allowance remains available, but no
        # additional loader entry is granted for an absent or unsafe lib dir.
        sysroot_libdir = None
    return sysroot, runtime_libdir, sysroot_libdir


def _parse_windows_rustc_lines(raw: bytes, host: str) -> tuple[str, str]:
    """Parse strict Windows rustc sysroot/target-libdir output without rewriting paths."""
    lines = raw.split(b"\n")
    final_line_terminated = raw.endswith(b"\n")
    if final_line_terminated:
        lines.pop()
    if len(lines) != 2:
        raise GateError("rustc sysroot query must return exactly two path lines")

    spellings: list[str] = []
    for index, line in enumerate(lines):
        line_terminated = index < len(lines) - 1 or final_line_terminated
        if line_terminated and line.endswith(b"\r"):
            line = line[:-1]
        if not line or b"\r" in line:
            raise GateError("rustc sysroot query contains an empty or malformed path line")
        try:
            spelling = line.decode("utf-8", "strict")
        except UnicodeDecodeError as exc:
            raise GateError("rustc sysroot query path is not UTF-8") from exc
        if len(line) > MAX_PATH_BYTES or "\x00" in spelling:
            raise GateError("rustc sysroot query path exceeds its bound or contains NUL")
        if "/" in spelling or not re.fullmatch(
            r"[A-Za-z]:\\(?:[^\\]+(?:\\[^\\]+)*)?", spelling
        ):
            raise GateError("rustc sysroot query path is not an ordinary absolute drive path")
        components = [] if re.fullmatch(r"[A-Za-z]:\\", spelling) else spelling[3:].split("\\")
        if any(
            not component
            or component in {".", ".."}
            or component.endswith((".", " "))
            or any(ord(char) < 32 or char in '<>:"|?*' for char in component)
            for component in components
        ):
            raise GateError("rustc sysroot query path spelling is not canonical")
        path = pathlib.PureWindowsPath(spelling)
        if (
            not path.is_absolute()
            or not re.fullmatch(r"[A-Za-z]:", path.drive)
            or path.root != "\\"
            or str(path) != spelling
        ):
            raise GateError("rustc sysroot query path spelling would be normalized")
        spellings.append(spelling)

    sysroot_text, target_libdir_text = spellings
    sysroot_pure = pathlib.PureWindowsPath(sysroot_text)
    target_libdir_pure = pathlib.PureWindowsPath(target_libdir_text)
    root_parts = sysroot_pure.parts
    target_parts = target_libdir_pure.parts
    if target_parts[: len(root_parts)] != root_parts:
        raise GateError("rustc target-libdir is outside its reported sysroot")
    target_relative_parts = target_parts[len(root_parts) :]
    if target_relative_parts[-3:] != ("rustlib", host, "lib"):
        raise GateError("rustc target-libdir does not end in rustlib/<host>/lib")
    return sysroot_text, target_libdir_text


def _parse_windows_rustc_paths(
    raw: bytes,
    host: str,
) -> tuple[pathlib.Path, pathlib.Path, pathlib.Path | None, pathlib.Path | None]:
    """Validate queried paths and derive optional exact sysroot bin/lib pins."""
    sysroot_text, target_libdir_text = _parse_windows_rustc_lines(raw, host)
    if os.name != "nt":
        raise GateError("Windows rustc path identity checks require native Windows")

    def checked_directory(
        spelling: str,
        label: str,
        *,
        require_fixed_drive: bool = False,
    ) -> pathlib.Path:
        path = pathlib.Path(spelling)
        if str(path) != spelling:
            raise GateError(f"rustc {label} spelling would be normalized")
        try:
            if require_fixed_drive:
                _check_windows_fixed_drive_anchor(path)
            else:
                _check_windows_drive_anchor(path)
            # Refuse junctions/reparse points before resolving any component.
            _check_path(path, expect="dir")
            before = path.resolve(strict=True)
            if str(before) != spelling:
                raise GateError(f"rustc {label} is not its canonical path spelling")
        except OSError as exc:
            raise GateError(f"rustc {label} is unavailable: {exc}") from exc
        return path

    sysroot = checked_directory(sysroot_text, "sysroot")
    runtime_libdir = checked_directory(target_libdir_text, "target-libdir")

    bin_text = ntpath.join(sysroot_text, "bin")
    sysroot_bindir: pathlib.Path | None = None
    if len(bin_text.encode("utf-8", "strict")) <= MAX_PATH_BYTES:
        try:
            candidate = checked_directory(bin_text, "sysroot bin directory")
            sysroot_bindir = candidate
        except (OSError, GateError):
            # The runtime target-libdir pin is independent. An absent or unsafe
            # bin directory gives Cargo no additional PATH allowance.
            sysroot_bindir = None

    sysroot_libdir: pathlib.Path | None = None
    lib_text = ntpath.join(sysroot_text, "lib")
    if host == "x86_64-pc-windows-msvc" and len(
        lib_text.encode("utf-8", "strict")
    ) <= MAX_PATH_BYTES:
        try:
            sysroot_libdir = checked_directory(
                lib_text,
                "sysroot library directory",
                require_fixed_drive=True,
            )
        except (OSError, GateError):
            # This optional pin is independent of the target runtime path.
            # Missing or unsafe directories grant no loader-path allowance.
            sysroot_libdir = None
    return sysroot, runtime_libdir, sysroot_bindir, sysroot_libdir


def _json_depth(raw: bytes) -> int:
    depth = 0
    maximum = 0
    in_string = False
    escaped = False
    for byte in raw:
        if in_string:
            if escaped:
                escaped = False
            elif byte == 0x5C:
                escaped = True
            elif byte == 0x22:
                in_string = False
        elif byte == 0x22:
            in_string = True
        elif byte in (0x7B, 0x5B):
            depth += 1
            maximum = max(maximum, depth)
        elif byte in (0x7D, 0x5D):
            depth -= 1
            if depth < 0:
                return MAX_JSON_DEPTH + 1
    return maximum


def _json_object(raw: bytes) -> dict[str, Any]:
    if len(raw) > MAX_JSON_RECORD:
        raise GateError("Cargo JSON record exceeds 1 MiB")
    if _json_depth(raw) > MAX_JSON_DEPTH:
        raise GateError("Cargo JSON nesting exceeds depth 64")
    try:
        value = json.loads(
            raw,
            object_pairs_hook=_unique_json,
            parse_constant=_reject_json_constant,
        )
    except (UnicodeDecodeError, json.JSONDecodeError, ValueError, RecursionError) as exc:
        raise GateError(f"Cargo emitted malformed JSON: {exc}") from exc
    if not isinstance(value, dict):
        raise GateError("Cargo JSON event is not an object")
    return value


def _unique_json(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    value: dict[str, Any] = {}
    for key, item in pairs:
        if key in value:
            raise ValueError(f"duplicate JSON key {key!r}")
        value[key] = item
    return value


def _reject_json_constant(value: str) -> None:
    raise ValueError(f"non-finite JSON number {value} is not permitted")


def _path_identity(path: pathlib.Path, target: pathlib.Path) -> tuple[int, str]:
    info = _check_path(path, expect="file")
    if info.st_size > MAX_EXECUTABLE_BYTES:
        raise GateError("test executable exceeds 512 MiB")
    try:
        resolved_target = target.resolve(strict=True)
        resolved_path = path.resolve(strict=True)
        if os.path.commonpath((str(resolved_target), str(resolved_path))) != str(resolved_target):
            raise GateError("test executable is outside Cargo's target directory")
    except (OSError, ValueError) as exc:
        raise GateError(f"cannot resolve Cargo artifact path: {exc}") from exc
    digest = hashlib.sha256()
    total = 0
    with open(path, "rb") as stream:
        while True:
            block = stream.read(1024 * 1024)
            if not block:
                break
            total += len(block)
            if total > MAX_EXECUTABLE_BYTES:
                raise GateError("test executable grew beyond 512 MiB")
            digest.update(block)
    if total != info.st_size:
        raise GateError("test executable changed while hashing")
    return total, digest.hexdigest()


def _source_files(src: pathlib.Path) -> list[tuple[str, bytes]]:
    result: list[tuple[str, bytes]] = []
    entries_seen = [0]
    byte_count = 0
    for candidate, metadata in _tree_entries(
        src,
        entries_seen=entries_seen,
        label="source tree",
    ):
        if not candidate.name.endswith(".rs"):
            continue
        remaining = MAX_INVENTORY_BYTES - byte_count
        data = _read_file(candidate, remaining)
        byte_count += len(data)
        relative = candidate.relative_to(src).as_posix()
        result.append((relative, data))
    result.sort(key=lambda item: item[0].encode("utf-8", "strict"))
    return result


def _tree_entries(
    root: pathlib.Path,
    *,
    entries_seen: list[int],
    label: str,
) -> Sequence[tuple[pathlib.Path, os.stat_result]]:
    """Walk a bounded tree with scandir, charging each entry before retaining it."""
    _check_path(root, expect="dir")
    pending = [root]
    files: list[tuple[pathlib.Path, os.stat_result]] = []
    while pending:
        directory = pending.pop()
        try:
            with os.scandir(directory) as stream:
                for entry in stream:
                    entries_seen[0] += 1
                    if entries_seen[0] > MAX_INVENTORY_FILES:
                        raise GateError(f"{label} exceeds 4,096 entries")
                    candidate = pathlib.Path(entry.path)
                    try:
                        metadata = entry.stat(follow_symlinks=False)
                    except OSError as exc:
                        raise GateError(f"cannot inspect {label} entry {candidate}: {exc}") from exc
                    if not _no_link_component(metadata):
                        raise GateError(f"link or reparse point in {label}: {candidate}")
                    if stat.S_ISDIR(metadata.st_mode):
                        pending.append(candidate)
                    elif stat.S_ISREG(metadata.st_mode):
                        files.append((candidate, metadata))
                    else:
                        raise GateError(f"unsupported filesystem entry in {label}: {candidate}")
        except OSError as exc:
            raise GateError(f"cannot enumerate {label} {directory}: {exc}") from exc
    return files


def _source_digest(source_files: Sequence[tuple[str, bytes]]) -> str:
    frame = bytearray(b"warrant-src-v1\0")
    frame.extend(len(source_files).to_bytes(8, "little"))
    for name, contents in source_files:
        path_bytes = name.encode("utf-8", "strict")
        frame.extend(len(path_bytes).to_bytes(8, "little"))
        frame.extend(path_bytes)
        frame.extend(len(contents).to_bytes(8, "little"))
        frame.extend(contents)
    return hashlib.sha256(frame).hexdigest()


_LOCAL_DEPENDENCY_ROOTS = {
    "vos-sched-contract": WORKSPACE / "vos-sched-contract",
    "coding_adventures_test_bootstrap": WORKSPACE / "test-bootstrap",
    "coding_adventures_sha256": WORKSPACE / "sha256",
    "coding_adventures_zeroize": WORKSPACE / "zeroize",
}


def _dependency_specs(document: Mapping[str, Any], *, include_dev: bool) -> list[tuple[str, Any]]:
    sections = ["dependencies", "build-dependencies"]
    if include_dev:
        sections.append("dev-dependencies")
    result: list[tuple[str, Any]] = []

    def add(table: Any, label: str) -> None:
        if table is None:
            return
        if not isinstance(table, Mapping):
            raise GateError(f"Cargo {label} dependency table is malformed")
        result.extend((name, specification) for name, specification in table.items())

    for section in sections:
        add(document.get(section), section)
    targets = document.get("target", {})
    if not isinstance(targets, Mapping):
        raise GateError("Cargo target dependency table is malformed")
    for target, tables in targets.items():
        if not isinstance(tables, Mapping):
            raise GateError(f"Cargo target dependency table {target} is malformed")
        for section in sections:
            add(tables.get(section), f"target.{target}.{section}")
    return result


def _validate_closed_cargo_targets(
    manifest_path: pathlib.Path, document: Mapping[str, Any], *, subject: bool
) -> None:
    """Refuse Cargo target discovery or build-script inputs outside the pilot inventory."""
    package = document.get("package")
    if not isinstance(package, Mapping):
        raise GateError(f"Cargo package metadata is malformed: {manifest_path}")
    if "build" in package and package.get("build") is not False:
        raise GateError(f"Cargo build-script indirection is unsupported: {manifest_path}")
    build_script = manifest_path.parent / "build.rs"
    try:
        _check_path(build_script, expect="file")
    except FileNotFoundError:
        pass
    else:
        raise GateError(f"Cargo build.rs execution is unsupported in the D174 local graph: {build_script}")

    # Cargo can discover additional targets from conventional paths even when
    # the selected [[test]] looks correct. This pilot pins a closed target
    # layout rather than attempting to emulate all Cargo target resolution.
    for key in ("bin", "example", "bench"):
        if document.get(key):
            raise GateError(f"Cargo {key} targets are outside the closed D174 target roster")
    if subject:
        for directory in ("examples", "benches"):
            candidate = manifest_path.parent / directory
            try:
                os.lstat(candidate)
            except FileNotFoundError:
                continue
            raise GateError(f"Cargo auto-discovered {directory} targets are outside the closed D174 roster")
    lib = document.get("lib", {})
    if lib is not None and not isinstance(lib, Mapping):
        raise GateError(f"Cargo [lib] target is malformed: {manifest_path}")
    if lib and lib.get("path", "src/lib.rs") != "src/lib.rs":
        raise GateError(f"Cargo library source path is outside the D174 inventory: {manifest_path}")
    if not subject:
        return
    expected_tests = [
        {"name": "warrant_evidence", "path": "tests/warrant_evidence.rs", "harness": False,
         "required-features": ["ghost"]},
        {"name": "behaviour", "path": "tests/behaviour.rs"},
    ]
    if document.get("test") != expected_tests:
        raise GateError("Cargo test targets differ from the closed D174 target roster")
    src = manifest_path.parent / "src"
    tests = manifest_path.parent / "tests"
    source_entries = _tree_entries(src, entries_seen=[0], label="D174 subject source tree")
    source_names = {path.relative_to(src).as_posix() for path, _ in source_entries}
    if source_names != {"lib.rs"}:
        raise GateError("Cargo subject source tree contains an undisclosed target or input")
    test_entries = _tree_entries(tests, entries_seen=[0], label="D174 subject test tree")
    test_names = {path.relative_to(tests).as_posix() for path, _ in test_entries}
    if test_names != {
        "behaviour.rs",
        "warrant_evidence.rs",
        "generated/warrant_evidence.rs",
    }:
        raise GateError("Cargo subject test tree differs from the closed D174 target inputs")


def _resolve_local_dependency(base: pathlib.Path, spelling: str) -> pathlib.Path:
    """Resolve Cargo's relative path without erasing a symlink/reparse traversal."""
    relative = pathlib.Path(spelling)
    if relative.is_absolute() or "\0" in spelling:
        raise GateError("local Cargo dependency path must be a relative, NUL-free path")
    if len(relative.parts) != 2 or relative.parts[0] != ".." or relative.parts[1] in {".", ".."}:
        raise GateError("local Cargo dependency path is outside the closed D174 spelling")
    current = base
    _check_path(current, expect="dir")
    for component in relative.parts:
        if component in ("", "."):
            continue
        if component == "..":
            current = current.parent
            _check_path(current, expect="dir")
            continue
        current = current / component
        metadata = os.lstat(current)
        if not _no_link_component(metadata):
            raise GateError(f"link or reparse point in local Cargo dependency path: {current}")
    _check_path(current, expect="dir")
    return current.resolve(strict=True)


def _local_dependency_packages(
    package_manifest: pathlib.Path = PACKAGE / "Cargo.toml",
    *,
    expected_roots: Mapping[str, pathlib.Path] = _LOCAL_DEPENDENCY_ROOTS,
) -> list[tuple[str, pathlib.Path, pathlib.Path, str]]:
    """Validate the pilot's exact local Cargo dependency closure from manifests."""
    expected = {
        name: path.resolve(strict=True)
        for name, path in expected_roots.items()
    }
    root_manifest = package_manifest.resolve(strict=True)
    queue: list[tuple[pathlib.Path, bool]] = [(root_manifest, True)]
    visited: set[pathlib.Path] = set()
    discovered: dict[str, tuple[pathlib.Path, pathlib.Path, str]] = {}
    while queue:
        manifest_path, include_dev = queue.pop()
        manifest_path = manifest_path.resolve(strict=True)
        if manifest_path in visited:
            continue
        visited.add(manifest_path)
        document = _parse_toml(manifest_path)
        if "patch" in document or "replace" in document:
            raise GateError(f"Cargo dependency source overrides are not supported: {manifest_path}")
        package = document.get("package")
        if not isinstance(package, Mapping):
            raise GateError(f"Cargo package metadata is malformed: {manifest_path}")
        _validate_closed_cargo_targets(
            manifest_path,
            document,
            subject=(manifest_path.parent == PACKAGE.resolve(strict=True)),
        )
        package_name = package.get("name")
        package_version = package.get("version")
        if not isinstance(package_name, str) or not isinstance(package_version, str):
            raise GateError(f"Cargo package name/version is malformed: {manifest_path}")
        for alias, specification in _dependency_specs(document, include_dev=include_dev):
            if isinstance(specification, str):
                raise GateError(
                    f"non-path Cargo dependency source is unsupported in the D174 graph: {alias}"
                )
            if not isinstance(specification, Mapping):
                raise GateError(f"Cargo dependency {alias} is malformed in {manifest_path}")
            if specification.get("workspace") is True:
                raise GateError(f"Cargo workspace dependency indirection is unsupported: {alias}")
            if any(key in specification for key in ("git", "registry", "registry-index")):
                raise GateError(f"Git/registry Cargo dependency source is unsupported: {alias}")
            relative = specification.get("path")
            if relative is None:
                raise GateError(
                    f"non-path Cargo dependency source is unsupported in the D174 graph: {alias}"
                )
            if not isinstance(relative, str) or not relative:
                raise GateError(f"Cargo dependency path is malformed: {alias}")
            dependency_root = _resolve_local_dependency(manifest_path.parent, relative)
            dependency_manifest = dependency_root / "Cargo.toml"
            dependency_document = _parse_toml(dependency_manifest)
            metadata = dependency_document.get("package")
            if not isinstance(metadata, Mapping):
                raise GateError(f"local Cargo dependency has no package table: {dependency_manifest}")
            name = metadata.get("name")
            version = metadata.get("version")
            if not isinstance(name, str) or not isinstance(version, str):
                raise GateError(f"local Cargo dependency name/version is malformed: {dependency_manifest}")
            if expected.get(name) != dependency_root:
                raise GateError(f"unsupported local Cargo dependency {name!r} at {dependency_root}")
            prior = discovered.get(name)
            observed = (dependency_root, dependency_manifest, version)
            if prior is not None and prior[:2] != observed[:2]:
                raise GateError(f"local Cargo package {name!r} resolves to multiple paths")
            discovered[name] = observed
            queue.append((dependency_manifest, False))
    if set(discovered) != set(expected):
        missing = sorted(set(expected) - set(discovered))
        raise GateError(f"local Cargo dependency closure differs from the D174 roster: {missing}")
    return [
        (name, *discovered[name])
        for name in sorted(discovered)
    ]


def _cargo_package_id(name: str, root: pathlib.Path, version: str) -> str:
    """Match Cargo's observed path PackageId display for this closed graph."""
    resolved = root.resolve(strict=True)
    suffix = version if resolved.name == name else f"{name}@{version}"
    return f"path+{resolved.as_uri()}#{suffix}"


def _inventory_paths(
    source_files: Sequence[tuple[str, bytes]], config_paths: Sequence[pathlib.Path]
) -> list[pathlib.Path]:
    paths = [
        PACKAGE / "Cargo.toml",
        WORKSPACE / "Cargo.toml",
        WORKSPACE / "Cargo.lock",
        PACKAGE / "BUILD",
        PACKAGE / "BUILD_windows",
        PACKAGE / "vos.toml",
        PACKAGE / "required_capabilities.json",
        PACKAGE / "evidence.bindings",
        PACKAGE / "warrant" / "impl.part",
        PACKAGE / "warrant" / "sabotage.plan",
        PACKAGE / "tests" / "warrant_evidence.rs",
        PACKAGE / "tests" / "generated" / "warrant_evidence.rs",
        PACKAGE / "tests" / "behaviour.rs",
        SPEC,
        SCRIPT,
        RUNNER,
        NEGCTL,
        LINUX_GUARD,
        WINDOWS_GUARD,
        WINDOWS_LEASE,
        SCRIPT.with_name("adj_stdlib_provenance.py"),
        *config_paths,
    ]
    if len(paths) + len(source_files) > MAX_INVENTORY_FILES:
        raise GateError("source/config inventory exceeds 4,096 files")
    paths.extend(PACKAGE / "src" / pathlib.Path(name) for name, _data in source_files)
    package_build_script = PACKAGE / "build.rs"
    try:
        _check_path(package_build_script, expect="file")
    except FileNotFoundError:
        pass
    else:
        paths.append(package_build_script)
    # Pin every local package compiled into the evidence binary.  The source
    # digest in test-manifest.json describes the subject crate only; this
    # separate inventory protects the contract, TF01 runner, and transitive
    # zeroize implementation that Cargo also compiles.
    entries_seen = [0]
    for _name, root, manifest, _version in _local_dependency_packages():
        paths.append(manifest)
        for candidate, _metadata in _tree_entries(
            root,
            entries_seen=entries_seen,
            label="compiled dependency inputs",
        ):
            # Pin all regular local-crate files: a build.rs may include data
            # that is not itself Rust source.
            if len(paths) >= MAX_INVENTORY_FILES:
                raise GateError("source/config inventory exceeds 4,096 files")
            paths.append(candidate)
    paths = list(dict.fromkeys(path.absolute() for path in paths))
    return paths


def _inventory_digest(paths: Sequence[pathlib.Path]) -> tuple[str, int, int]:
    records: list[tuple[bytes, bytes]] = []
    total = 0
    for path in paths:
        data = _read_file(path, MAX_INVENTORY_BYTES - total)
        total += len(data)
        if total > MAX_INVENTORY_BYTES:
            raise GateError("source/config inventory exceeds 128 MiB")
        try:
            label = path.resolve(strict=True).relative_to(REPO).as_posix().encode("utf-8")
        except ValueError:
            label = ("external:" + str(path.resolve(strict=True))).encode("utf-8", "strict")
        records.append((label, hashlib.sha256(data).digest()))
        if len(records) > MAX_INVENTORY_FILES:
            raise GateError("source/config inventory exceeds 4,096 files")
    records.sort(key=lambda record: record[0])
    digest = hashlib.sha256(b"vos-d174-inputs-v1\0")
    for name, content_digest in records:
        digest.update(len(name).to_bytes(8, "little"))
        digest.update(name)
        digest.update(content_digest)
    return digest.hexdigest(), len(records), total


def _input_snapshot(
    environ: Mapping[str, str],
) -> tuple[dict[str, Any], list[pathlib.Path], list[tuple[str, bytes]], list[pathlib.Path], tuple[str, int, int]]:
    """Rediscover config and source membership, then hash every current input."""
    config, config_paths = _cargo_config(PACKAGE, environ)
    _reject_target_overrides(config, environ)
    source_files = _source_files(PACKAGE / "src")
    inventory_paths = _inventory_paths(source_files, config_paths)
    inventory = _inventory_digest(inventory_paths)
    return config, config_paths, source_files, inventory_paths, inventory


def _resolve_metadata_spelling(base: pathlib.Path, spelling: str) -> pathlib.Path:
    candidate = pathlib.Path(spelling)
    current = pathlib.Path(candidate.anchor) if candidate.is_absolute() else base
    parts = candidate.parts[1:] if candidate.is_absolute() else candidate.parts
    for component in parts:
        if component in ("", "."):
            continue
        if component == "..":
            current = current.parent
            try:
                info = os.lstat(current)
            except OSError as exc:
                raise GateError(f"Git metadata path traverses a missing parent: {current}") from exc
            if not _no_link_component(info) or not stat.S_ISDIR(info.st_mode):
                raise GateError(f"Git metadata path traverses an unsafe parent: {current}")
            continue
        current = current / component
        try:
            info = os.lstat(current)
        except OSError as exc:
            raise GateError(f"Git metadata path is missing: {current}") from exc
        if not _no_link_component(info):
            raise GateError(f"Git metadata path contains a link or reparse point: {current}")
    _check_path(current)
    return current


def _git_common_directory(repository: pathlib.Path, environ: Mapping[str, str]) -> pathlib.Path:
    for name in (
        "GIT_DIR",
        "GIT_COMMON_DIR",
        "GIT_WORK_TREE",
        "GIT_CEILING_DIRECTORIES",
        "GIT_DISCOVERY_ACROSS_FILESYSTEM",
    ):
        if name in environ:
            raise GateError(f"repository-selection environment override is not allowed: {name}")
    dot_git = repository / ".git"
    try:
        info = _check_path(dot_git)
    except FileNotFoundError as exc:
        raise GateError("trusted repository has no .git directory or linked-worktree file") from exc
    if stat.S_ISDIR(info.st_mode):
        git_dir = dot_git
    elif stat.S_ISREG(info.st_mode):
        raw = _read_file(dot_git, 4096)
        try:
            spelling = raw.decode("utf-8", "strict").strip()
        except UnicodeDecodeError as exc:
            raise GateError("linked-worktree .git file is not UTF-8") from exc
        if not spelling.startswith("gitdir: ") or "\n" in spelling:
            raise GateError("linked-worktree .git file has an invalid form")
        git_dir = _resolve_metadata_spelling(repository, spelling[8:])
    else:
        raise GateError("repository .git entry is not a real directory or file")
    _check_path(git_dir, expect="dir")
    commondir_file = git_dir / "commondir"
    try:
        _check_path(commondir_file, expect="file")
    except FileNotFoundError:
        common = git_dir
    else:
        raw = _read_file(commondir_file, 4096)
        try:
            spelling = raw.decode("utf-8", "strict").strip()
        except UnicodeDecodeError as exc:
            raise GateError("Git commondir file is not UTF-8") from exc
        if not spelling or "\n" in spelling or "\0" in spelling:
            raise GateError("Git commondir file has an invalid form")
        common = _resolve_metadata_spelling(git_dir, spelling)
    _check_path(common, expect="dir")
    return common


def _canonical_package_key(package: pathlib.Path) -> str:
    try:
        canonical = package.resolve(strict=True)
        info = os.stat(canonical, follow_symlinks=False)
    except OSError as exc:
        raise GateError(f"cannot canonicalize package path for D174 lease: {exc}") from exc
    if not stat.S_ISDIR(info.st_mode):
        raise GateError("D174 lease key must identify a real package directory")
    identity = info.st_dev.to_bytes(16, "little", signed=False) + info.st_ino.to_bytes(16, "little", signed=False)
    return hashlib.sha256(b"vos-d174-package-lease-v1\0" + identity).hexdigest()


def _open_posix_directory(path: pathlib.Path) -> tuple[int, os.stat_result]:
    _check_path(path, expect="dir")
    flags = os.O_RDONLY | getattr(os, "O_DIRECTORY", 0) | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_CLOEXEC", 0)
    fd = os.open(path, flags)
    try:
        os.set_inheritable(fd, False)
        info = os.fstat(fd)
        path_info = os.lstat(path)
        if not stat.S_ISDIR(info.st_mode) or not os.path.samestat(info, path_info):
            raise GateError(f"D174 metadata directory changed while opening: {path}")
        if info.st_uid != os.geteuid():
            raise GateError(f"D174 metadata directory is not owned by this user: {path}")
        if stat.S_IMODE(info.st_mode) & 0o022:
            raise GateError(f"D174 metadata parent is writable by another user: {path}")
        parent_info = os.lstat(path.parent)
        if (
            not _no_link_component(parent_info)
            or not stat.S_ISDIR(parent_info.st_mode)
            or parent_info.st_uid != os.geteuid()
            or stat.S_IMODE(parent_info.st_mode) & 0o022
        ):
            raise GateError(f"D174 metadata namespace parent is not trusted: {path.parent}")
        return fd, info
    except BaseException:
        os.close(fd)
        raise


def _verify_posix_lease_file(
    fd: int, directory_fd: int, name: str, *, expected_size: int = 1
) -> os.stat_result:
    info = os.fstat(fd)
    try:
        named = os.stat(name, dir_fd=directory_fd, follow_symlinks=False)
    except OSError as exc:
        raise GateError(f"D174 lease name changed or disappeared: {exc}") from exc
    if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
        raise GateError("D174 lease must be a regular, non-hardlinked file")
    if info.st_size != expected_size:
        raise GateError("D174 lease has unknown or incomplete crash-fence state")
    if not stat.S_ISREG(named.st_mode) or stat.S_ISLNK(named.st_mode) or not os.path.samestat(info, named):
        raise GateError("opened D174 lease handle does not identify its current private name")
    if info.st_uid != os.geteuid() or stat.S_IMODE(info.st_mode) & 0o077:
        raise GateError("D174 lease file is not privately owned by this user")
    return info


class _PosixPrivateRunDirectory:
    """Unique private handoff directory whose name and handle stay pinned."""

    def __init__(self, lease: _PackageLease, name: str, path: pathlib.Path, fd: int):
        self.lease = lease
        self.name = name
        self.path = path
        self.fd = fd
        self.closed = False

    def verify_name(self) -> None:
        self.lease._verify_name()
        info = os.fstat(self.fd)
        named = os.stat(self.name, dir_fd=self.lease.directory_fd, follow_symlinks=False)
        if (
            not stat.S_ISDIR(info.st_mode)
            or not os.path.samestat(info, named)
            or not _no_link_component(named)
            or info.st_uid != os.geteuid()
            or stat.S_IMODE(info.st_mode) & 0o077
        ):
            raise GateError("D174 private run directory identity or permissions changed")

    def cleanup(self, *, all_trees_quiescent: bool) -> None:
        if not all_trees_quiescent:
            return
        self.verify_name()
        shutil.rmtree(self.path)
        try:
            os.stat(self.name, dir_fd=self.lease.directory_fd, follow_symlinks=False)
        except FileNotFoundError:
            pass
        else:
            raise GateError("D174 private run directory still exists after cleanup")
        os.fsync(self.lease.directory_fd)

    def close(self) -> None:
        if self.closed:
            return
        self.closed = True
        os.close(self.fd)


class _PackageLease:
    """Stable nonblocking owner lock with a persistent fail-closed crash fence."""

    def __init__(
        self,
        repository: pathlib.Path,
        package: pathlib.Path,
        environ: Mapping[str, str],
        *,
        deadline: float,
    ):
        common = _git_common_directory(repository, environ)
        self._windows = None
        if os.name == "nt":
            from warrant_lease_windows import WindowsPackageLease

            self._windows = WindowsPackageLease(common, package, deadline=deadline)
            self.path = getattr(self._windows, "path", None)
            self.fd = None
            self.closed = False
            return
        self.fd = -1
        self.common_fd = -1
        self.directory_fd = -1
        self.locked = False
        self.closed = False
        common_fd, _common_info = _open_posix_directory(common)
        self.common_fd = common_fd
        self.common_path = common
        try:
            directory_name = "vos-d174-locks"
            directory_path = common / directory_name
            try:
                os.mkdir(directory_name, 0o700, dir_fd=common_fd)
            except FileExistsError:
                pass
            flags = os.O_RDONLY | getattr(os, "O_DIRECTORY", 0) | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_CLOEXEC", 0)
            try:
                self.directory_fd = os.open(directory_name, flags, dir_fd=common_fd)
                os.set_inheritable(self.directory_fd, False)
            except OSError as exc:
                self.close()
                raise GateError(f"cannot open private D174 lease directory: {exc}") from exc
            directory_info = os.fstat(self.directory_fd)
            named_directory = os.stat(directory_name, dir_fd=common_fd, follow_symlinks=False)
            if (
                not stat.S_ISDIR(directory_info.st_mode)
                or not os.path.samestat(directory_info, named_directory)
                or directory_info.st_uid != os.geteuid()
                or stat.S_IMODE(directory_info.st_mode) & 0o077
            ):
                self.close()
                raise GateError("D174 lease directory is unsafe or was replaced")
            os.fsync(common_fd)
            key = _canonical_package_key(package)
            lock_name = key + ".lock"
            self.path = directory_path / lock_name
            lock_flags = os.O_RDWR | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_CLOEXEC", 0)
            created = False
            try:
                self.fd = os.open(
                    lock_name,
                    lock_flags | os.O_CREAT | os.O_EXCL,
                    0o600,
                    dir_fd=self.directory_fd,
                )
                created = True
            except FileExistsError:
                self.fd = os.open(lock_name, lock_flags, dir_fd=self.directory_fd)
            os.set_inheritable(self.fd, False)
            info = _verify_posix_lease_file(
                self.fd,
                self.directory_fd,
                lock_name,
                expected_size=0 if created else 1,
            )
            import fcntl

            try:
                fcntl.flock(self.fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError as exc:
                raise GateError("another D174 lifecycle owns the package lease") from exc
            self.locked = True
            info = _verify_posix_lease_file(
                self.fd,
                self.directory_fd,
                lock_name,
                expected_size=0 if created else 1,
            )
            if created:
                if info.st_size != 0:
                    raise GateError("new D174 lease file was not empty")
                if os.write(self.fd, b"I") != 1:
                    raise GateError("short write initializing D174 lease state")
                os.fsync(self.fd)
                os.fsync(self.directory_fd)
            elif info.st_size != 1:
                raise GateError("D174 lease has unknown or incomplete crash-fence state")
            self._check_idle()
        except BaseException:
            self.close()
            raise

    def _read_state(self) -> bytes:
        self._verify_name()
        return os.pread(self.fd, 1, 0)

    def _verify_name(self) -> None:
        if os.name == "nt":
            return
        _check_path(self.common_path, expect="dir")
        common_info = os.fstat(self.common_fd)
        named_common = os.lstat(self.common_path)
        if not os.path.samestat(common_info, named_common) or not _no_link_component(named_common):
            raise GateError("D174 common Git metadata directory was replaced")
        parent_info = os.lstat(self.common_path.parent)
        if (
            parent_info.st_uid != os.geteuid()
            or stat.S_IMODE(parent_info.st_mode) & 0o022
        ):
            raise GateError("D174 common Git metadata namespace parent became writable")
        name = self.path.name
        _verify_posix_lease_file(self.fd, self.directory_fd, name)
        dir_info = os.fstat(self.directory_fd)
        named = os.stat("vos-d174-locks", dir_fd=self.common_fd, follow_symlinks=False)
        if not os.path.samestat(dir_info, named):
            raise GateError("D174 lease directory name was replaced")

    def _write_state(self, value: bytes) -> None:
        if value not in (b"I", b"D"):
            raise ValueError("invalid D174 lease state")
        self._verify_name()
        if os.pwrite(self.fd, value, 0) != 1:
            raise GateError("short write updating D174 lease state")
        os.fsync(self.fd)
        self._verify_name()

    def _check_idle(self) -> None:
        if self._read_state() != b"I":
            raise GateError("previous D174 lifecycle left a DIRTY/unknown crash fence; refusing before clear")

    def mark_dirty(self) -> None:
        if self._windows is not None:
            self._windows.mark_dirty()
            return
        self._check_idle()
        self._write_state(b"D")

    def create_private_run_directory(self):
        if self._windows is not None:
            return self._windows.create_private_run_directory()
        if self.closed or not self.locked:
            raise GateError("D174 private run storage requires the live package lease")
        import secrets

        for _attempt in range(8):
            name = f"run-{secrets.token_hex(16)}"
            try:
                os.mkdir(name, 0o700, dir_fd=self.directory_fd)
            except FileExistsError:
                continue
            path = self.path.parent / name
            fd = -1
            try:
                flags = (
                    os.O_RDONLY
                    | getattr(os, "O_DIRECTORY", 0)
                    | getattr(os, "O_NOFOLLOW", 0)
                    | getattr(os, "O_CLOEXEC", 0)
                )
                fd = os.open(name, flags, dir_fd=self.directory_fd)
                os.set_inheritable(fd, False)
                info = os.fstat(fd)
                named = os.stat(name, dir_fd=self.directory_fd, follow_symlinks=False)
                if (
                    not stat.S_ISDIR(info.st_mode)
                    or not os.path.samestat(info, named)
                    or info.st_uid != os.geteuid()
                    or stat.S_IMODE(info.st_mode) & 0o077
                ):
                    raise GateError("D174 private run directory is not protected")
                os.fsync(self.directory_fd)
                result = _PosixPrivateRunDirectory(self, name, path, fd)
                result.verify_name()
                return result
            except BaseException:
                if fd >= 0:
                    os.close(fd)
                try:
                    os.rmdir(name, dir_fd=self.directory_fd)
                except OSError:
                    pass
                raise
        raise GateError("cannot allocate a unique D174 private run directory")

    def reset_idle(self, *, all_trees_quiescent: bool) -> None:
        if self._windows is not None:
            self._windows.reset_idle(all_trees_quiescent=all_trees_quiescent)
            return
        if all_trees_quiescent and self._read_state() == b"D":
            self._write_state(b"I")

    def close(self) -> None:
        if self.closed:
            return
        self.closed = True
        if self._windows is not None:
            self._windows.close()
            return
        if self.fd >= 0:
            if self.locked:
                import fcntl

                try:
                    fcntl.flock(self.fd, fcntl.LOCK_UN)
                except OSError:
                    pass
            os.close(self.fd)
        for attr in ("directory_fd", "common_fd"):
            fd = getattr(self, attr, -1)
            if fd >= 0:
                os.close(fd)
                setattr(self, attr, -1)

def _validate_harness_target(package_toml: Mapping[str, Any]) -> tuple[str, str]:
    package = package_toml.get("package", {})
    if not isinstance(package, Mapping) or package.get("name") != PACKAGE_NAME:
        raise GateError("Cargo package name is not the approved bitmap scheduler")
    tests = package_toml.get("test", [])
    if not isinstance(tests, list):
        raise GateError("Cargo test target table is malformed")
    matches = [row for row in tests if isinstance(row, Mapping) and row.get("name") == "warrant_evidence"]
    if len(matches) != 1:
        raise GateError("Cargo must declare exactly one warrant_evidence test target")
    row = matches[0]
    if row.get("path") != "tests/warrant_evidence.rs" or row.get("harness") is not False:
        raise GateError("warrant_evidence must be the declared harness=false target")
    if row.get("required-features") != ["ghost"]:
        raise GateError("warrant_evidence must require exactly the ghost feature")
    version = package.get("version")
    if not isinstance(version, str) or not version:
        raise GateError("Cargo package version is not a non-empty string")
    return str(row.get("name")), version


def _env_snapshot(environ: Mapping[str, str]) -> dict[str, str]:
    allowed = {
        "PATH", "PATHEXT", "SystemRoot", "WINDIR", "TEMP", "TMP", "TMPDIR",
        "HOME", "USERPROFILE", "LOCALAPPDATA", "APPDATA", "LD_LIBRARY_PATH", "DYLD_LIBRARY_PATH",
        "DYLD_FALLBACK_LIBRARY_PATH", "WARRANT_EVIDENCE_OUT",
    }
    if os.name == "nt":
        keys = {key.lower(): key for key in environ}
        selected = {keys[name.lower()] for name in allowed if name.lower() in keys}
        snapshot = {key: environ[key] for key in selected}
    else:
        snapshot = {key: environ[key] for key in allowed if key in environ}
    if os.name == "nt":
        units = 1
        for key, value in snapshot.items():
            units += len(key.encode("utf-16-le")) // 2
            units += len(value.encode("utf-16-le")) // 2
            units += 2
        if units > MAX_ENV_UNITS:
            raise GateError("approved Windows child environment exceeds 32,767 UTF-16 units")
    return dict(sorted(snapshot.items(), key=lambda item: item[0].casefold()))


def _runner_receipt(directory: pathlib.Path) -> dict[str, Any] | None:
    candidate = directory / "ready.json"
    try:
        _check_path(candidate, expect="file")
    except FileNotFoundError:
        return None
    raw = _read_file(candidate, 64 * 1024)
    try:
        value = json.loads(
            raw,
            object_pairs_hook=_unique_json,
            parse_constant=_reject_json_constant,
        )
    except (json.JSONDecodeError, ValueError) as exc:
        raise GateError(f"invalid runner-ready receipt: {exc}") from exc
    if not isinstance(value, dict):
        raise GateError("runner-ready receipt is not an object")
    return value


def _write_once(path: pathlib.Path, value: Mapping[str, Any]) -> None:
    raw = (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")
    if len(raw) > 64 * 1024:
        raise GateError("private runner handoff exceeds 64 KiB")
    parent = path.parent
    _check_path(parent, expect="dir")
    descriptor, temporary = tempfile.mkstemp(prefix=".handoff-", dir=parent)
    temporary_path = pathlib.Path(temporary)
    try:
        with os.fdopen(descriptor, "wb") as stream:
            stream.write(raw)
            stream.flush()
            os.fsync(stream.fileno())
        _check_path(temporary_path, expect="file")
        if os.name == "nt":
            # Same-directory rename publishes a completed file without the
            # transient two-link state that Windows readers reject.
            os.rename(temporary_path, path)
        else:
            # Hard-link publication is atomic and fails if the destination
            # already exists. Readers never see a partial file.
            os.link(temporary_path, path)
    finally:
        try:
            temporary_path.unlink()
        except FileNotFoundError:
            pass


def _write_private_bytes(directory: pathlib.Path, name: str, raw: bytes) -> None:
    if pathlib.PurePath(name).name != name or not name or "\0" in name:
        raise GateError("invalid D174 private output name")
    _check_path(directory, expect="dir")
    path = directory / name
    fd = _open_binary_descriptor(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    os.set_inheritable(fd, False)
    try:
        view = memoryview(raw)
        written = 0
        while written < len(view):
            count = os.write(fd, view[written:])
            if count <= 0:
                raise GateError(f"short write to D174 private output {name}")
            written += count
        os.fsync(fd)
    finally:
        os.close(fd)
    _check_path(path, expect="file")


def _diagnostic_handoff_names() -> set[str]:
    names = {"cargo.jsonl", "stdout.tap", "stderr.bin", "positive.manifest.json", "pins.json"}
    names.update(
        f"control-{index:02}.{suffix}"
        for index in range(1, 18)
        for suffix in ("tap", "stderr", "json")
    )
    return names


def _diagnostic_handoff_usage(directory: pathlib.Path) -> tuple[int, int]:
    """Bound staged diagnostic files before each optional write or append."""
    _check_path(directory, expect="dir")
    names = _diagnostic_handoff_names()
    count = 0
    total = 0
    try:
        with os.scandir(directory) as entries:
            for entry in entries:
                if entry.name not in names:
                    continue
                metadata = entry.stat(follow_symlinks=False)
                if not _no_link_component(metadata) or not stat.S_ISREG(metadata.st_mode):
                    raise GateError(f"unsafe staged diagnostic file: {entry.name}")
                count += 1
                total += metadata.st_size
                if count + 2 > MAX_DIAGNOSTIC_FILES or total > MAX_DIAGNOSTIC_BYTES:
                    raise GateError("staged D174 diagnostic outputs exceed their file or byte cap")
    except OSError as exc:
        raise GateError(f"cannot inspect staged diagnostic outputs: {exc}") from exc
    return count, total


def _write_diagnostic_handoff_bytes(directory: pathlib.Path, name: str, raw: bytes) -> None:
    count, total = _diagnostic_handoff_usage(directory)
    if name not in _diagnostic_handoff_names() or (directory / name).exists():
        raise GateError(f"invalid or duplicate staged diagnostic output: {name}")
    if count + 1 + 2 > MAX_DIAGNOSTIC_FILES or total + len(raw) > MAX_DIAGNOSTIC_BYTES:
        raise GateError("staged D174 diagnostic outputs exceed their file or byte cap")
    _write_private_bytes(directory, name, raw)


def _append_diagnostic_cargo_record(fd: int, directory: pathlib.Path, raw_line: bytes) -> None:
    _count, total = _diagnostic_handoff_usage(directory)
    if total + len(raw_line) + 1 > MAX_DIAGNOSTIC_BYTES:
        raise GateError("staged D174 Cargo JSON records exceed the 128 MiB diagnostic cap")
    view = memoryview(raw_line + b"\n")
    offset = 0
    while offset < len(view):
        count = os.write(fd, view[offset:])
        if count <= 0:
            raise GateError("short write to bounded Cargo diagnostic stream")
        offset += count


def _publish_diagnostic_status(diagnostic: Any, raw: bytes, deadline: float) -> None:
    """Atomically publish the terminal capture marker after all checks."""
    if time.monotonic() >= deadline:
        raise GateError("D174 diagnostic publication exceeded the aggregate deadline")
    diagnostic.verify_name()
    descriptor, temporary = tempfile.mkstemp(prefix=".status-", dir=diagnostic.path)
    temporary_path = pathlib.Path(temporary)
    published = False
    try:
        os.set_inheritable(descriptor, False)
        with os.fdopen(descriptor, "wb") as stream:
            if stream.write(raw) != len(raw):
                raise GateError("short write to D174 diagnostic status")
            stream.flush()
            os.fsync(stream.fileno())
        if time.monotonic() >= deadline:
            raise GateError("D174 diagnostic publication exceeded the aggregate deadline")
        diagnostic.verify_name()
        # This atomic replacement is the final diagnostic capture operation.
        os.replace(temporary_path, diagnostic.path / "status.json")
        published = True
    finally:
        if not published:
            try:
                temporary_path.unlink()
            except FileNotFoundError:
                pass


def _retain_diagnostic_bundle(
    diagnostic: Any,
    handoff: pathlib.Path,
    *,
    summary: Mapping[str, Any] | None,
    deadline: float,
    safe_to_copy: bool = True,
) -> tuple[int, int]:
    """Copy only reviewed output files; never copy ready/permit/result receipts."""
    diagnostic.verify_name()
    allowed = sorted(_diagnostic_handoff_names())
    total_bytes = 0
    file_count = 0
    for name in (allowed if safe_to_copy else ()):
        if time.monotonic() >= deadline:
            raise GateError("D174 diagnostic retention exceeded the aggregate deadline")
        source = handoff / name
        try:
            os.lstat(source)
        except FileNotFoundError:
            continue
        remaining = MAX_DIAGNOSTIC_BYTES - total_bytes
        raw = _read_file(source, remaining)
        if len(raw) > remaining:
            raise GateError("D174 diagnostic bundle exceeds 128 MiB")
        if file_count + 1 > MAX_DIAGNOSTIC_FILES:
            raise GateError("D174 diagnostic bundle exceeds 64 files")
        _write_private_bytes(diagnostic.path, name, raw)
        file_count += 1
        total_bytes += len(raw)
        if time.monotonic() >= deadline:
            raise GateError("D174 diagnostic retention exceeded the aggregate deadline")
    if summary is not None:
        if time.monotonic() >= deadline:
            raise GateError("D174 diagnostic retention exceeded the aggregate deadline")
        encoded = (json.dumps(summary, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")
        if file_count + 1 > MAX_DIAGNOSTIC_FILES or len(encoded) > MAX_DIAGNOSTIC_BYTES - total_bytes:
            raise GateError("D174 diagnostic bundle exceeds its file or byte cap")
        _write_private_bytes(diagnostic.path, "summary.json", encoded)
        file_count += 1
        total_bytes += len(encoded)
        if time.monotonic() >= deadline:
            raise GateError("D174 diagnostic retention exceeded the aggregate deadline")
    if file_count + 1 > MAX_DIAGNOSTIC_FILES:
        raise GateError("D174 diagnostic bundle exceeds 64 files")
    status = {
        "schema": "vos-d174-diagnostics-v1",
        # This describes only the output bundle, never the BUILD-line result.
        "capture_complete": summary is not None,
        "files": file_count + 1,
        "bytes": total_bytes,
        "not_a_receipt": True,
    }
    status_bytes = (json.dumps(status, sort_keys=True, separators=(",", ":")) + "\n").encode("ascii")
    if len(status_bytes) > MAX_DIAGNOSTIC_BYTES - total_bytes:
        raise GateError("D174 diagnostic status exceeds its byte cap")
    if time.monotonic() >= deadline:
        raise GateError("D174 diagnostic retention exceeded the aggregate deadline")
    diagnostic.verify_name()
    _publish_diagnostic_status(diagnostic, status_bytes, deadline)
    if time.monotonic() >= deadline:
        raise GateError("D174 deadline expired during diagnostic marker publication")
    return file_count + 1, total_bytes


def _exact_size_matches(value: Any, expected: int) -> bool:
    """JSON booleans and floats compare equal to integers in Python; reject both."""
    return type(value) is int and value == expected


def _admit_cargo_event(
    event: Mapping[str, Any], facts: Mapping[str, Any]
) -> tuple[str, pathlib.Path | None, bytes | None]:
    """Accept only known Cargo event shapes; return whether raw JSON is safe to retain."""
    reason = event.get("reason")
    if reason == "build-script-executed":
        raise GateError("Cargo reported an unsupported build-script execution")
    if reason == "compiler-message":
        package_id = event.get("package_id")
        if not isinstance(package_id, str) or package_id not in facts["local_package_ids"]:
            raise GateError("Cargo compiler message came from an unapproved package")
        # Compiler prose is parsed but never retained.
        return reason, None, None
    if reason == "build-finished":
        if set(event) != {"reason", "success"}:
            raise GateError("Cargo build-finished event has unexpected fields")
        return reason, None, b'{"reason":"build-finished","success":true}'
    if reason != "compiler-artifact":
        raise GateError(f"Cargo emitted an unsupported JSON event: {reason!r}")
    if set(event) != {
        "reason",
        "package_id",
        "manifest_path",
        "target",
        "profile",
        "features",
        "filenames",
        "executable",
        "fresh",
    }:
        raise GateError("Cargo compiler-artifact event has unexpected fields")
    executable = _artifact_event(event, facts)
    if executable is None:
        return reason, None, None
    projection = {
        "reason": "compiler-artifact",
        "package_id": event["package_id"],
        "manifest_path": event["manifest_path"],
        "target": {
            "name": "warrant_evidence",
            "src_path": event["target"]["src_path"],
            "kind": ["test"],
            "crate_types": ["bin"],
            "test": True,
        },
        "profile": {
            "opt_level": "3",
            "debuginfo": event["profile"]["debuginfo"],
            "debug_assertions": True,
            "overflow_checks": True,
            "test": True,
        },
        "features": ["ghost"],
        "fresh": event["fresh"],
        "executable": str(executable),
        "filenames": [str(executable)],
    }
    if "edition" in event["target"]:
        projection["target"]["edition"] = event["target"]["edition"]
    record = (json.dumps(projection, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")
    return reason, executable, record.rstrip(b"\n")


def _artifact_event(event: Mapping[str, Any], facts: Mapping[str, Any]) -> pathlib.Path | None:
    if event.get("reason") != "compiler-artifact":
        return None
    package_id = event.get("package_id")
    if not isinstance(package_id, str):
        raise GateError("Cargo compiler-artifact package identity is not a string")
    if package_id not in facts["local_package_ids"]:
        raise GateError("Cargo selected a package outside the closed D174 local graph")
    target = event.get("target")
    if not isinstance(target, Mapping):
        return None
    if target.get("name") != "warrant_evidence":
        return None
    target_fields = {
        "kind",
        "crate_types",
        "name",
        "src_path",
        "edition",
        "doc",
        "doctest",
        "test",
        "required-features",
        "required_features",
    }
    if set(target) - target_fields:
        raise GateError("Cargo test target event contains unrecognized fields")
    if (
        any(not isinstance(key, str) for key in target)
        or not isinstance(target.get("name"), str)
        or not isinstance(target.get("src_path"), str)
        or not isinstance(target.get("kind"), list)
        or any(not isinstance(value, str) for value in target["kind"])
        or not isinstance(target.get("crate_types"), list)
        or any(not isinstance(value, str) for value in target["crate_types"])
        or not isinstance(target.get("test"), bool)
    ):
        raise GateError("Cargo test target event has invalid field types")
    for flag in ("doc", "doctest"):
        if flag in target and not isinstance(target[flag], bool):
            raise GateError(f"Cargo target {flag} field is not boolean")
    if "edition" in target and target["edition"] != "2021":
        raise GateError("Cargo target edition differs from the reviewed package")
    for key in ("required-features", "required_features"):
        if key in target and (
            not isinstance(target[key], list)
            or any(not isinstance(value, str) for value in target[key])
        ):
            raise GateError("Cargo target required-features field is invalid")
        if key in target and target[key] != ["ghost"]:
            raise GateError("Cargo target required-features differ from the reviewed package")
    if target.get("src_path") != str((PACKAGE / "tests" / "warrant_evidence.rs").resolve()):
        raise GateError("Cargo's warrant_evidence artifact has the wrong source path")
    if target.get("kind") != ["test"] or target.get("crate_types") != ["bin"] or target.get("test") is not True:
        raise GateError("Cargo selected the wrong target kind for warrant_evidence")
    if event.get("manifest_path") != str((PACKAGE / "Cargo.toml").resolve()):
        raise GateError("Cargo selected a different package manifest")
    expected_id = _cargo_package_id(PACKAGE_NAME, PACKAGE, facts["package_version"])
    if package_id != expected_id:
        observed = package_id[:512] if isinstance(package_id, str) else repr(package_id)
        raise GateError(
            f"Cargo artifact package identity {observed!r} differs from "
            f"the pinned {expected_id!r}"
        )
    profile = event.get("profile")
    if not isinstance(profile, Mapping):
        raise GateError("Cargo artifact profile record is absent")
    profile_fields = {
        "opt_level",
        "debuginfo",
        "debug_assertions",
        "overflow_checks",
        "test",
        "incremental",
    }
    if set(profile) - profile_fields:
        raise GateError("Cargo test profile event contains unrecognized fields")
    if "incremental" in profile and not isinstance(profile["incremental"], bool):
        raise GateError("Cargo optional profile event fields have invalid types")
    debuginfo = profile.get("debuginfo")
    approved_debug = facts["debug"]
    if (
        type(profile.get("opt_level")) is not str
        or profile.get("opt_level") != "3"
        or profile.get("debug_assertions") is not True
        or profile.get("overflow_checks") is not True
        or profile.get("test") is not True
        or type(debuginfo) is not type(approved_debug)
        or debuginfo != approved_debug
    ):
        raise GateError("Cargo artifact profile differs from the approved invocation")
    if event.get("features") != ["ghost"]:
        raise GateError("Cargo artifact feature set is not exactly ghost")
    if not isinstance(event.get("fresh"), bool):
        raise GateError("Cargo artifact fresh field is not boolean")
    executable = event.get("executable")
    if not isinstance(executable, str) or not executable:
        raise GateError("Cargo artifact event has no executable")
    try:
        if len(executable.encode("utf-8", "strict")) > MAX_PATH_BYTES or "\0" in executable:
            raise GateError("Cargo artifact executable path exceeds the 16 KiB limit")
    except UnicodeEncodeError as exc:
        raise GateError("Cargo artifact executable path is not valid UTF-8") from exc
    filenames = event.get("filenames")
    if not isinstance(filenames, list) or not 1 <= len(filenames) <= 64:
        raise GateError("Cargo artifact filenames are missing or exceed 64 entries")
    for filename in filenames:
        if not isinstance(filename, str) or "\0" in filename:
            raise GateError("Cargo artifact filename is not a valid path string")
        try:
            if len(filename.encode("utf-8", "strict")) > MAX_PATH_BYTES:
                raise GateError("Cargo artifact filename exceeds the 16 KiB limit")
        except UnicodeEncodeError as exc:
            raise GateError("Cargo artifact filename is not valid UTF-8") from exc
    if executable not in filenames or len(set(filenames)) != len(filenames):
        raise GateError("Cargo artifact filenames do not uniquely include the executable")
    return pathlib.Path(executable)


def _artifact_target_dir(config: Mapping[str, Any], environ: Mapping[str, str]) -> pathlib.Path:
    explicit = environ.get("CARGO_TARGET_DIR")
    if explicit:
        return pathlib.Path(explicit).absolute()
    build = config.get("build", {})
    if isinstance(build, Mapping) and isinstance(build.get("target-dir"), str):
        # Cargo resolves config-relative paths against the configuration file.
        # This pilot rejects relative configured target dirs because their base
        # depends on which layered config supplied the value.
        configured = pathlib.Path(build["target-dir"])
        if not configured.is_absolute():
            raise GateError("relative Cargo build.target-dir is ambiguous in layered config")
        return configured
    return WORKSPACE / "target"


def _event_matches_manifest(row: Mapping[str, Any], ids: set[str]) -> bool:
    return row.get("id") in ids and row.get("verdict") == "pass"


def _validate_positive_tap(raw: bytes) -> list[str]:
    lines, error = warrant_negctl._bounded_lines(raw)
    if error or lines is None:
        raise GateError(error or "invalid positive TAP stream")
    plans: list[int] = []
    points: list[tuple[int, bytes, bytes]] = []
    for line in lines:
        plan = PLAN_LINE.fullmatch(line)
        if plan:
            number = warrant_negctl._exact_number(plan.group(1), allow_zero=True)
            if number is None:
                raise GateError("positive TAP plan number is invalid")
            plans.append(number)
            continue
        if line.startswith(b"1.."):
            raise GateError("positive TAP has a malformed plan line")
        point = POINT_LINE.fullmatch(line)
        if point is None:
            if line.startswith((b"ok ", b"not ok ")):
                raise GateError("positive TAP has a malformed point line")
            if b"Bail out!" in line:
                raise GateError("positive TAP contains bailout")
            continue
        if point.group(3) and point.group(3)[0] not in (0x20, 0x09):
            raise GateError("positive TAP has a malformed point separator")
        number = warrant_negctl._exact_number(point.group(2))
        if number is None:
            raise GateError("positive TAP point number is invalid")
        tail = point.group(3).strip()
        if tail.startswith(b"- "):
            tail = tail[2:].lstrip()
        directive = TODO_SKIP.search(tail)
        if directive:
            raise GateError("positive TAP contains TODO or SKIP")
        if point.group(1) != b"ok":
            raise GateError("positive TAP contains a failed point")
        points.append((number, tail, point.group(1)))
        if len(points) > EXPECTED_ROWS:
            raise GateError("positive TAP contains more than 73 points")
    if len(plans) != 1 or plans[0] != EXPECTED_ROWS or len(points) != EXPECTED_ROWS:
        raise GateError("positive TAP must contain exactly one 1..73 plan and 73 points")
    if any(number != index for index, (number, _tail, _kind) in enumerate(points, 1)):
        raise GateError("positive TAP points are not the complete ordered sequence")
    ids: list[str] = []
    for _number, description, _kind in points:
        try:
            label = description.decode("ascii", "strict")
        except UnicodeDecodeError as exc:
            raise GateError("positive TAP target ID is not ASCII") from exc
        if not label.startswith(f"warrant/{MODULE}/"):
            raise GateError("positive TAP contains a point outside the bitmap module")
        ids.append(label)
    if len(set(ids)) != EXPECTED_ROWS or any(POSITIVE_ID.fullmatch(value) is None for value in ids):
        raise GateError("positive TAP roster contains duplicate or invalid IDs")
    roster_bytes = ("\n".join(sorted(ids)) + "\n").encode("ascii")
    if hashlib.sha256(roster_bytes).hexdigest() != EXPECTED_ROSTER_SHA256:
        raise GateError("positive TAP roster differs from the reviewed closed bitmap roster")
    return ids


def _validate_positive_stderr(raw: bytes) -> None:
    if b"Bail out!" in raw:
        raise GateError("positive harness stderr contains a TAP bailout")
    error = warrant_negctl._check_stream_line_bounds(raw)
    if error is not None:
        raise GateError(f"positive harness stderr: {error}")


def _validate_manifest(
    raw: bytes,
    ids: Sequence[str],
    *,
    source_sha: str,
    spec_sha: str,
) -> tuple[dict[str, Any], str]:
    if len(raw) > MAX_MANIFEST_BYTES:
        raise GateError("test manifest exceeds 1 MiB")
    try:
        document = json.loads(
            raw,
            object_pairs_hook=_unique_json,
            parse_constant=_reject_json_constant,
        )
    except (UnicodeDecodeError, json.JSONDecodeError, ValueError, RecursionError) as exc:
        raise GateError(f"invalid positive manifest JSON: {exc}") from exc
    if not isinstance(document, dict):
        raise GateError("positive manifest is not an object")
    if set(document) != {
        "schema", "warrant_version", "module", "spec", "spec_sha256",
        "source_sha256", "evidence_seed", "tests",
    }:
        raise GateError("positive manifest has missing or unexpected top-level fields")
    first = _read_file(SPEC, 16 * 1024 * 1024).decode("utf-8", "strict").splitlines()[0].split()
    if len(first) != 3 or first[:2] != ["warrant", MODULE]:
        raise GateError("Warrant document header is malformed")
    harness = _read_file(PACKAGE / "tests" / "generated" / "warrant_evidence.rs", MAX_INVENTORY_BYTES)
    seed = re.search(rb"EVIDENCE_SEED: u64 = ([0-9]+)", harness)
    if seed is None:
        raise GateError("generated Warrant harness has no canonical evidence seed")
    expected = {
        "schema": "warrant-test-evidence-v1",
        "module": MODULE,
        "spec": "code/specs/vos-sched-fp-bitmap.warrant",
        "spec_sha256": spec_sha,
        "source_sha256": source_sha,
        "evidence_seed": seed.group(1).decode("ascii"),
        "warrant_version": first[2],
    }
    for key, wanted in expected.items():
        if document.get(key) != wanted:
            raise GateError(f"positive manifest {key} does not match current inputs")
    rows = document.get("tests")
    if not isinstance(rows, list) or len(rows) != EXPECTED_ROWS:
        raise GateError("positive manifest must contain exactly 73 test rows")
    row_ids = [row.get("id") for row in rows if isinstance(row, dict)]
    if len(row_ids) != EXPECTED_ROWS or len(set(row_ids)) != EXPECTED_ROWS:
        raise GateError("positive manifest IDs are malformed or duplicated")
    if set(row_ids) != set(ids):
        raise GateError("positive manifest IDs do not equal the complete positive TAP roster")
    counter_names = {
        "cases", "discarded", "unreachable_by_type", "equal_cases", "iterations",
        "admitted", "instances_observed", "max_observed_heap", "bound_at_max",
    }
    optional_observations = {"instances_observed", "max_observed_heap", "bound_at_max"}
    row_shapes = {
        "example": {"id", "kind", "op", "claim", "verdict", "cases"},
        "exhaustive": {
            "id", "kind", "op", "claim", "verdict", "cases", "discarded",
            "domain", "unreachable_by_type", "demoted",
        },
        "property": {
            "id", "kind", "op", "claim", "verdict", "cases", "discarded",
            "equal_cases", "unreachable_by_type", "seed",
        },
        "fuzz": {
            "id", "kind", "op", "claim", "verdict", "iterations", "admitted",
            "unreachable_by_type", "seed",
        },
        "negctl": {"id", "kind", "op", "claim", "verdict", "fault", "target", "caught_by"},
    }
    for row in rows:
        if not isinstance(row, dict):
            raise GateError("positive manifest contains a non-object test row")
        kind = row.get("kind")
        if kind not in row_shapes:
            raise GateError("positive manifest contains an unknown test kind")
        expected_fields = row_shapes[kind]
        allowed_fields = expected_fields | (
            set() if kind == "negctl" else optional_observations
        )
        if not expected_fields <= set(row) or not set(row) <= allowed_fields:
            raise GateError("positive manifest test row has missing or unexpected fields")
        identifier = row.get("id")
        expected_kind = identifier.split("/")[2] if isinstance(identifier, str) and identifier.count("/") >= 2 else ""
        if kind != ("negctl" if expected_kind == "negctl" else expected_kind):
            raise GateError("positive manifest test kind does not match its exact roster ID")
        if (
            not isinstance(row.get("op"), str)
            or not isinstance(row.get("claim"), str)
            or row.get("verdict") != "pass"
        ):
            raise GateError("positive manifest test identity or verdict is invalid")
        for key, value in row.items():
            if key in counter_names and (
                type(value) is not int or value < 0 or value > 0xFFFF_FFFF_FFFF_FFFF
            ):
                raise GateError(f"positive manifest counter {key} is not a u64")
        if ("instances_observed" in row) != ("max_observed_heap" in row):
            raise GateError("positive manifest observation counters are incomplete")
        for key in ("domain", "fault", "target", "caught_by"):
            if key in row and not isinstance(row[key], str):
                raise GateError(f"positive manifest {key} is not a string")
        if "demoted" in row and (
            not isinstance(row["demoted"], list)
            or not all(isinstance(value, str) for value in row["demoted"])
        ):
            raise GateError("positive manifest demoted obligations are malformed")
        if "seed" in row and (
            not isinstance(row["seed"], str)
            or re.fullmatch(r"[0-9]{1,20}", row["seed"]) is None
        ):
            raise GateError("positive manifest per-test seed is malformed")
    if not all(_event_matches_manifest(row, set(ids)) for row in rows):
        raise GateError("positive manifest contains an absent or non-passing test row")
    return document, hashlib.sha256(raw).hexdigest()


def _validate_ready(
    value: Mapping[str, Any],
    *,
    nonce: str,
    package: pathlib.Path,
    executable: pathlib.Path,
    env_snapshot: Mapping[str, str],
    target_dir: pathlib.Path,
    runtime_libdir: pathlib.Path,
    sysroot_libdir: pathlib.Path | None,
    sysroot_bindir: pathlib.Path | None,
    sysroot: pathlib.Path | None,
    host: str | None,
    artifact_size: int,
    artifact_sha256: str,
) -> None:
    if set(value) != {
        "argv", "cwd", "environment", "executable", "nonce",
        "runner_started_monotonic", "executable_size", "executable_sha256",
    }:
        raise GateError("Cargo runner ready receipt has unexpected fields")
    if value.get("nonce") != nonce or value.get("executable") != str(executable.absolute()):
        raise GateError("Cargo runner receipt does not match this artifact and nonce")
    if (
        not _exact_size_matches(value.get("executable_size"), artifact_size)
        or value.get("executable_sha256") != artifact_sha256
    ):
        raise GateError("Cargo runner ready receipt does not bind the approved artifact bytes")
    if value.get("cwd") != str(package.resolve(strict=True)):
        raise GateError("Cargo runner working directory differs from the package root")
    if value.get("argv") != []:
        raise GateError("warrant_evidence was launched with unexpected arguments")
    actual_env = value.get("environment")
    if not isinstance(actual_env, dict) or not all(
        isinstance(key, str) and isinstance(item, str)
        for key, item in actual_env.items()
    ):
        raise GateError("positive runner environment is not a string map")
    _validate_runner_environment(
        env_snapshot,
        actual_env,
        target_dir,
        runtime_libdir,
        sysroot_libdir,
        sysroot_bindir,
        sysroot,
        host,
    )
    runner_started = value.get("runner_started_monotonic")
    if (
        isinstance(runner_started, bool)
        or not isinstance(runner_started, (int, float))
        or not math.isfinite(runner_started)
        or runner_started <= 0
    ):
        raise GateError("Cargo runner start time is invalid")


def _validate_runner_environment(
    expected: Mapping[str, str],
    actual: Mapping[str, str],
    target_dir: pathlib.Path,
    runtime_libdir: pathlib.Path | None = None,
    sysroot_libdir: pathlib.Path | None = None,
    sysroot_bindir: pathlib.Path | None = None,
    sysroot: pathlib.Path | None = None,
    host: str | None = None,
) -> None:
    """Allow target-local and exact pinned-toolchain loader additions from Cargo."""
    if sys.platform == "win32":
        for label, values in (("approved", expected), ("observed", actual)):
            ld_keys = [key for key in values if key.casefold() == "ld_library_path"]
            if len(ld_keys) > 1:
                raise GateError(
                    f"{label} Windows environment has casefold-colliding "
                    "LD_LIBRARY_PATH keys"
                )

    def normalized_map(values: Mapping[str, str]) -> dict[str, tuple[str, str]]:
        return {key.casefold(): (key, value) for key, value in values.items()}

    baseline = normalized_map(expected)
    observed = normalized_map(actual)
    variable_names = set(baseline) | set(observed)
    dynamic = {"path", "ld_library_path", "dyld_library_path", "dyld_fallback_library_path"}
    try:
        target = target_dir.resolve(strict=True)
    except OSError as exc:
        raise GateError(f"cannot resolve the Cargo target tree for loader validation: {exc}") from exc

    windows_sysroot_lib_pin: pathlib.Path | None = None
    if (
        sys.platform == "win32"
        and host == "x86_64-pc-windows-msvc"
        and sysroot_libdir is not None
    ):
        pin_text = str(sysroot_libdir)
        if len(pin_text.encode("utf-8", "strict")) > MAX_PATH_BYTES:
            raise GateError("pinned Windows sysroot library directory exceeds the path limit")
        pin = pathlib.Path(pin_text)
        try:
            _check_windows_fixed_drive_anchor(pin)
            _check_path(pin, expect="dir")
            resolved_pin = pin.resolve(strict=True)
        except (OSError, ValueError, GateError) as exc:
            raise GateError(f"pinned Windows sysroot library directory is unsafe: {exc}") from exc
        if str(resolved_pin) != pin_text:
            raise GateError("pinned Windows sysroot library directory is not canonical")
        windows_sysroot_lib_pin = pin

    for normalized in variable_names:
        expected_item = baseline.get(normalized)
        actual_item = observed.get(normalized)
        if normalized not in dynamic:
            if expected_item != actual_item:
                raise GateError("positive runner environment differs from the approved allowlist")
            continue
        original_value = expected_item[1] if expected_item is not None else ""
        actual_value = actual_item[1] if actual_item is not None else ""
        original_parts = original_value.split(os.pathsep) if original_value else []
        actual_parts = actual_value.split(os.pathsep) if actual_value else []
        if any(not part for part in (*original_parts, *actual_parts)):
            raise GateError("empty path entry in the Cargo runner search environment")

        # Cargo may prepend target/deps and exact pinned runtime directories.
        # The original entries remain byte-identical and ordered; other entries
        # must match one of those independent, closed allowances.
        unmatched: list[str] = []
        cursor = 0
        for item in actual_parts:
            # Preserve inherited entries byte-for-byte and in their original
            # order. Canonicalizing here would let a link plus `..` replace a
            # distinct search directory while still looking equivalent.
            if cursor < len(original_parts) and item == original_parts[cursor]:
                cursor += 1
            else:
                unmatched.append(item)
        if cursor != len(original_parts):
            raise GateError("Cargo changed an approved runner search path")
        accepted_sysroot_entries = 0
        accepted_sysroot_bin_entries = 0
        accepted_windows_sysroot_lib_entries = 0
        baseline_has_windows_sysroot_lib = (
            normalized == "ld_library_path"
            and expected_item is not None
            and windows_sysroot_lib_pin is not None
            and any(part == str(windows_sysroot_lib_pin) for part in original_parts)
        )
        for entry_ordinal, item in enumerate(unmatched, 1):
            candidate = pathlib.Path(item)
            try:
                if (
                    os.name == "nt"
                    and sys.platform == "win32"
                    and normalized == "path"
                    and actual_item is not None
                    and actual_item[0] == "PATH"
                    and sysroot_bindir is not None
                    and item == str(sysroot_bindir)
                ):
                    _check_windows_drive_anchor(candidate)
                _check_path(candidate, expect="dir")
                resolved = candidate.resolve(strict=True)
                target_match = _is_target_tree_path(resolved, target)
                runtime_match = (
                    runtime_libdir is not None
                    and resolved == runtime_libdir.resolve(strict=True)
                    and (normalized != "path" or os.name == "nt")
                )
                if target_match or runtime_match:
                    continue
                sysroot_match = False
                if (
                    sys.platform == "linux"
                    and normalized == "ld_library_path"
                    and actual_item is not None
                    and actual_item[0] == "LD_LIBRARY_PATH"
                    and sysroot_libdir is not None
                ):
                    # This is a single exact Rustup path exception on native
                    # Linux. Keep the producer spelling exact before checking
                    # its canonical identity; aliases must not inherit the pin.
                    expected_sysroot_libdir = str(sysroot_libdir)
                    if item == expected_sysroot_libdir:
                        if resolved != sysroot_libdir.resolve(strict=True):
                            raise GateError(
                                "Cargo sysroot library path changed identity"
                            )
                        sysroot_match = True
                        accepted_sysroot_entries += 1
                        if accepted_sysroot_entries > 1:
                            raise GateError(
                                "Cargo repeated the pinned sysroot library path"
                            )
                if (
                    not sysroot_match
                    and sys.platform == "win32"
                    and normalized == "path"
                    and actual_item is not None
                    and actual_item[0] == "PATH"
                    and sysroot_bindir is not None
                ):
                    expected_sysroot_bindir = str(sysroot_bindir)
                    if item == expected_sysroot_bindir:
                        if str(resolved) != expected_sysroot_bindir:
                            raise GateError("Cargo sysroot bin path changed identity")
                        sysroot_match = True
                        accepted_sysroot_bin_entries += 1
                        if accepted_sysroot_bin_entries > 1:
                            raise GateError("Cargo repeated the pinned sysroot bin PATH entry")
                if (
                    not sysroot_match
                    and sys.platform == "win32"
                    and normalized == "ld_library_path"
                    and actual_item is not None
                    and actual_item[0] == "LD_LIBRARY_PATH"
                    and host == "x86_64-pc-windows-msvc"
                    and windows_sysroot_lib_pin is not None
                    and item == str(windows_sysroot_lib_pin)
                ):
                    if str(resolved) != str(windows_sysroot_lib_pin):
                        raise GateError("Cargo sysroot library path changed canonical spelling")
                    accepted_windows_sysroot_lib_entries += 1
                    if (
                        accepted_windows_sysroot_lib_entries > 1
                        or baseline_has_windows_sysroot_lib
                    ):
                        raise GateError("Cargo repeated the pinned sysroot library LD entry")
                    sysroot_match = True
                if not sysroot_match:
                    if (
                        sys.platform == "win32"
                        and normalized in {"path", "ld_library_path"}
                        and actual_item is not None
                    ):
                        diagnostic = ""
                        if (
                            normalized == "ld_library_path"
                            and actual_item[0] == "LD_LIBRARY_PATH"
                        ):
                            sysroot_lib_candidate = _is_windows_sysroot_lib_candidate(
                                item, sysroot
                            )
                            diagnostic = (
                                "; sysroot_lib_candidate="
                                + str(sysroot_lib_candidate).lower()
                            )
                        rendered_path, original_bytes, original_sha256 = (
                            _bounded_path_preview(item)
                        )
                        truncation = ""
                        if original_bytes is not None and original_sha256 is not None:
                            truncation = (
                                f"; original_utf8_bytes={original_bytes}; "
                                f"original_sha256={original_sha256}"
                            )
                        raise GateError(
                            f"refused Windows {actual_item[0]} entry {entry_ordinal}: "
                            f"path={rendered_path}; under_target={target_match}; "
                            f"equals_runtime_dir={runtime_match}; "
                            f"reparse_or_invalid=false{diagnostic}{truncation}"
                        )
                    raise GateError(
                        f"Cargo added a runner search path outside the target tree and "
                        f"pinned toolchain ({normalized})"
                    )
            except (OSError, ValueError) as exc:
                raise GateError(f"invalid Cargo-added runner search path: {exc}") from exc


def _is_windows_sysroot_lib_candidate(
    item: str,
    sysroot: pathlib.Path | None,
) -> bool:
    """Diagnose an exact safe sysroot/lib spelling without admitting it."""
    if sys.platform != "win32" or sysroot is None:
        return False
    expected = sysroot / "lib"
    expected_text = str(expected)
    if item != expected_text:
        return False
    candidate = pathlib.Path(item)
    try:
        # The reported sysroot was already checked as a canonical native
        # Windows path. Recheck the candidate's full component chain here so
        # a reparse point or identity change can only suppress the hint.
        _check_windows_drive_anchor(candidate)
        _check_path(candidate, expect="dir")
        resolved = candidate.resolve(strict=True)
    except (OSError, ValueError, GateError):
        return False
    return str(resolved) == expected_text


def _bounded_path_preview(path: str) -> tuple[str, int | None, str | None]:
    """Render a refusal-only path preview without exposing an unbounded value."""
    raw = path.encode("utf-8", "strict")
    if len(path) <= 320:
        rendered = json.dumps(path, ensure_ascii=True, separators=(",", ":"))
        if len(rendered) <= 4096:
            return rendered, None, None

    first = json.dumps(path[:160], ensure_ascii=True, separators=(",", ":"))[1:-1]
    last = json.dumps(path[-160:], ensure_ascii=True, separators=(",", ":"))[1:-1]
    rendered = f'"{first}...<truncated>...{last}"'
    if len(rendered.encode("ascii")) > 4096:
        raise GateError("bounded PATH refusal preview exceeded 4 KiB")
    return rendered, len(raw), hashlib.sha256(raw).hexdigest()


def _capture_text(raw: bytes) -> str:
    decoded = raw.decode("utf-8", "replace")
    return decoded[-16_384:]


def _run_linux(
    argv: Sequence[str],
    *,
    cwd: pathlib.Path,
    env: Mapping[str, str],
    deadline: float,
    on_stdout: Callable[[bytes], None] | None = None,
    max_bytes: int = MAX_JSON_BYTES,
) -> tuple[int, bytes, bytes, str | None, bool, bool, bool]:
    from warrant_process_linux import run_linux

    return run_linux(
        argv,
        cwd=cwd,
        env=env,
        deadline=deadline,
        on_stdout=on_stdout,
        max_stream_bytes=max_bytes,
    )


def _windows_guard():
    # Keep one private kill-on-close Job for this supervised command tree.
    from adj_stdlib_provenance import _WindowsKillJob

    return _WindowsKillJob()


def _normalize_win32_dword(value: object) -> int | None:
    if (
        type(value) is int
        and -(1 << 31) <= value <= 0xFFFFFFFF
    ):
        return value & 0xFFFFFFFF
    return None


class _WindowsApiError(OSError):
    """An error whose DWORD was captured immediately from a named Win32 call."""

    def __init__(self, code: object, message: str) -> None:
        super().__init__(code, message)
        self.win32_error_code = _normalize_win32_dword(code)


def _known_win32_error_code(
    error: BaseException | None, *, source: str | None
) -> int | None:
    """Return only an already-captured error from a known native source."""
    try:
        if isinstance(error, _WindowsApiError):
            return error.win32_error_code
        module = sys.modules.get("adj_stdlib_provenance")
        lifecycle_error = vars(module).get("_LifecycleError") if module else None
        if isinstance(lifecycle_error, type) and isinstance(error, lifecycle_error):
            return _normalize_win32_dword(error.failure.error_code)
        builtin_os_errors = {
            OSError,
            PermissionError,
            FileNotFoundError,
            FileExistsError,
            IsADirectoryError,
            NotADirectoryError,
            InterruptedError,
            ProcessLookupError,
            TimeoutError,
            ConnectionError,
            BrokenPipeError,
            ConnectionAbortedError,
            ConnectionRefusedError,
            ConnectionResetError,
            BlockingIOError,
        }
        if source in {"process", "job"} and type(error) in builtin_os_errors:
            # On Windows this is the built-in OSError field descriptor, which
            # bypasses a foreign subclass property. The exact builtin-class
            # allowlist also prevents treating arbitrary errno values as DWORDs.
            descriptor = vars(OSError).get("winerror")
            value = (
                descriptor.__get__(error, type(error))
                if descriptor is not None
                else error.winerror
            )
            return _normalize_win32_dword(value)
    except BaseException:  # noqa: BLE001 - diagnostics must never disturb teardown.
        return None
    return None


def _job_process_counts(job: Any) -> tuple[int, int]:
    class BasicAccounting(ctypes.Structure):
        _fields_ = [
            ("total_user_time", ctypes.c_longlong),
            ("total_kernel_time", ctypes.c_longlong),
            ("period_user_time", ctypes.c_longlong),
            ("period_kernel_time", ctypes.c_longlong),
            ("total_page_faults", ctypes.c_ulong),
            ("total_processes", ctypes.c_ulong),
            ("active_processes", ctypes.c_ulong),
            ("terminated_processes", ctypes.c_ulong),
        ]

    kernel = job._kernel32
    kernel.QueryInformationJobObject.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_void_p, ctypes.c_ulong, ctypes.c_void_p]
    kernel.QueryInformationJobObject.restype = ctypes.c_int
    record = BasicAccounting()
    if not kernel.QueryInformationJobObject(
        job._handle, 1, ctypes.byref(record), ctypes.sizeof(record), None
    ):
        error = ctypes.get_last_error()
        raise _WindowsApiError(error, "QueryInformationJobObject failed")
    return int(record.total_processes), int(record.active_processes)


def _safe_process_basename(image_path: str) -> str | None:
    """Return a short, printable basename without retaining its full path."""
    tail = image_path.replace("/", "\\").rsplit("\\", 1)[-1]
    if not tail:
        return None
    safe = "".join(
        ch if ch.isascii() and (ch.isalnum() or ch in "._-") else "_" for ch in tail
    )
    if not safe:
        return None
    if len(safe) > MAX_JOB_DIAGNOSTIC_BASENAME:
        safe = safe[: MAX_JOB_DIAGNOSTIC_BASENAME - 3] + "..."
    return safe


def _job_process_diagnostic(job: Any, *, root_pid: int | None, deadline: float) -> str:
    """Take one bounded, refusal-only PID snapshot from an already-owned Job.

    This helper is deliberately best-effort. It does not wait for a process,
    retry a query, retain an opened process handle, or affect the supervisor's
    completion classification.
    """
    if time.monotonic() >= deadline:
        return "Job members=omitted(deadline)"

    class BasicProcessIdList(ctypes.Structure):
        _fields_ = [
            ("number_of_assigned_processes", ctypes.c_uint32),
            ("number_of_process_ids_in_list", ctypes.c_uint32),
            ("process_id_list", ctypes.c_size_t * MAX_JOB_DIAGNOSTIC_PIDS),
        ]

    kernel = getattr(job, "_kernel32", None)
    if kernel is None:
        return "Job members=unavailable"
    try:
        query = kernel.QueryInformationJobObject
        query.argtypes = [
            ctypes.c_void_p,
            ctypes.c_int,
            ctypes.c_void_p,
            ctypes.c_uint32,
            ctypes.POINTER(ctypes.c_uint32),
        ]
        query.restype = ctypes.c_int
        record = BasicProcessIdList()
        returned = ctypes.c_uint32(0)
        query_succeeded = query(
            job._handle,
            3,  # JobObjectBasicProcessIdList
            ctypes.byref(record),
            ctypes.sizeof(record),
            ctypes.byref(returned),
        )
        if not query_succeeded:
            try:
                error = ctypes.get_last_error()
            except Exception:  # noqa: BLE001 - diagnostics cannot replace the refusal.
                error = None
            if error == 234:  # ERROR_MORE_DATA: the fixed buffer was insufficient.
                return "Job members=truncated=true omitted=unknown"
            return "Job members=unavailable"
        if time.monotonic() >= deadline:
            return "Job members=omitted(deadline)"

        assigned = int(record.number_of_assigned_processes)
        listed = int(record.number_of_process_ids_in_list)
        entry_offset = BasicProcessIdList.process_id_list.offset
        required_size = entry_offset + listed * ctypes.sizeof(ctypes.c_size_t)
        if (
            listed > MAX_JOB_DIAGNOSTIC_PIDS
            or assigned < listed
            or required_size > ctypes.sizeof(record)
            or returned.value < required_size
            or returned.value > ctypes.sizeof(record)
        ):
            return "Job members=unavailable(malformed snapshot)"
    except Exception:  # noqa: BLE001 - diagnostics cannot replace the refusal.
        return "Job members=unavailable"

    truncated = assigned > listed
    omitted = assigned - listed if truncated else 0
    try:
        open_process = kernel.OpenProcess
        open_process.argtypes = [ctypes.c_uint32, ctypes.c_int, ctypes.c_uint32]
        open_process.restype = ctypes.c_void_p
        in_job = kernel.IsProcessInJob
        in_job.argtypes = [
            ctypes.c_void_p,
            ctypes.c_void_p,
            ctypes.POINTER(ctypes.c_int),
        ]
        in_job.restype = ctypes.c_int
        query_image = kernel.QueryFullProcessImageNameW
        query_image.argtypes = [
            ctypes.c_void_p,
            ctypes.c_uint32,
            ctypes.POINTER(ctypes.c_wchar),
            ctypes.POINTER(ctypes.c_uint32),
        ]
        query_image.restype = ctypes.c_int
        wait = kernel.WaitForSingleObject
        wait.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
        wait.restype = ctypes.c_uint32
        close = kernel.CloseHandle
        close.argtypes = [ctypes.c_void_p]
        close.restype = ctypes.c_int
    except Exception:  # noqa: BLE001 - a missing API is a bounded diagnostic failure.
        return "Job members=unavailable"

    members: list[str] = []
    image_buffer = ctypes.create_unicode_buffer(32_768)
    for index in range(listed):
        if time.monotonic() >= deadline:
            members.append("remaining=omitted(deadline)")
            break
        pid = int(record.process_id_list[index])
        if pid <= 0 or pid > 0xFFFFFFFF:
            members.append(f"pid={pid} member=unavailable")
            continue
        try:
            handle = open_process(0x1000 | 0x00100000, False, pid)
        except Exception:  # noqa: BLE001 - no native error text is emitted.
            handle = None
        if not handle:
            members.append(f"pid={pid} member=unavailable")
            continue

        member_state = "unavailable"
        basename_state = "unavailable"
        image_status = "inspection_error"
        image_error_code: int | None = None
        process_state = "unavailable"
        try:
            if time.monotonic() >= deadline:
                members.append(f"pid={pid} member=unavailable inspection=omitted(deadline)")
                continue
            belongs = ctypes.c_int(0)
            try:
                is_member = bool(in_job(handle, job._handle, ctypes.byref(belongs)))
            except Exception:  # noqa: BLE001 - don't expose native query details.
                members.append(f"pid={pid} member=unavailable")
                continue
            if time.monotonic() >= deadline:
                members.append(f"pid={pid} member=unavailable inspection=omitted(deadline)")
                continue
            if not is_member:
                members.append(f"pid={pid} member=unavailable")
                continue
            if not belongs.value:
                # The PID may have raced out of the Job or been reused. Do
                # not query or attach an unrelated process identity to it.
                members.append(f"pid={pid} member=no image=unavailable state=unavailable")
                continue
            member_state = "yes"

            if time.monotonic() >= deadline:
                members.append(
                    f"pid={pid} member=yes image={basename_state} "
                    "image_status=omitted_deadline state=unavailable"
                )
                continue
            image_length = ctypes.c_uint32(len(image_buffer))
            try:
                image_query_succeeded = bool(
                    query_image(handle, 0, image_buffer, ctypes.byref(image_length))
                )
                if image_query_succeeded:
                    reported_length = int(image_length.value)
                    if 0 < reported_length < len(image_buffer):
                        basename = _safe_process_basename(
                            image_buffer[:reported_length]
                        )
                        if basename is None:
                            image_status = "empty_basename"
                        else:
                            basename_state = basename
                            image_status = "ok"
                    else:
                        image_status = "invalid_length"
                else:
                    image_status = "query_failed"
                    # Capture this call's saved Win32 error immediately. No
                    # intervening API call may replace it.
                    try:
                        saved_error = ctypes.get_last_error()
                        if (
                            isinstance(saved_error, int)
                            and not isinstance(saved_error, bool)
                            and -(1 << 31) <= saved_error <= 0xFFFFFFFF
                        ):
                            image_error_code = saved_error & 0xFFFFFFFF
                    except Exception:  # noqa: BLE001 - error detail is optional.
                        image_error_code = None
            except Exception:  # noqa: BLE001 - omit identity on any query error.
                image_status = "inspection_error"

            if time.monotonic() >= deadline:
                basename_state = "unavailable"
                image_status = "omitted_deadline"
                image_error_code = None
                members.append(
                    f"pid={pid} member={member_state} image={basename_state} "
                    "image_status=omitted_deadline state=unavailable"
                )
                continue

            image_fields = f"image_status={image_status} image={basename_state}"
            if image_status == "query_failed":
                image_fields += f" image_error={image_error_code if image_error_code is not None else 'unavailable'}"

            if time.monotonic() >= deadline:
                members.append(
                    f"pid={pid} member={member_state} {image_fields} "
                    "state=unavailable inspection=omitted(deadline)"
                )
                continue
            try:
                state_result = int(wait(handle, 0))
                if state_result == 0:
                    process_state = "signalled"
                elif state_result == 258:
                    process_state = "running"
                if time.monotonic() >= deadline:
                    process_state = "unavailable"
                    members.append(
                        f"pid={pid} member={member_state} {image_fields} "
                        "state=unavailable inspection=omitted(deadline)"
                    )
                    continue
            except Exception:  # noqa: BLE001, S110 - omit state on any query error.
                pass
            members.append(
                f"pid={pid} member={member_state} {image_fields} state={process_state}"
            )
        finally:
            try:
                if not close(handle):
                    members.append(f"pid={pid} diagnostic_handle_close=failed")
            except Exception:  # noqa: BLE001 - do not disclose native details.
                members.append(f"pid={pid} diagnostic_handle_close=failed")

    if time.monotonic() >= deadline:
        members.append("remaining=omitted(deadline)")
    if root_pid is None:
        root = "root_pid=unavailable"
    else:
        root = f"root_pid={int(root_pid)}"
    truncation = f"truncated={'true' if truncated else 'false'}"
    if truncated:
        truncation += f" omitted={omitted}"
    return f"{root}; {truncation}; Job member snapshot=[{' ; '.join(members)}]"


def _job_active_count(job: Any) -> int:
    # Cleanup callers only need the live count; normal completion uses both
    # fields to distinguish an accounting lag for the sole owned process.
    return _job_process_counts(job)[1]


class _WindowsJobCompletion:
    """Fail-closed classification of the first signalled-root Job snapshot."""

    def __init__(self) -> None:
        self.initial: tuple[int, int] | None = None
        self.last: tuple[int, int] | None = None
        self.mode: str | None = None
        self.released_root = False

    def observe_initial(self, total: int, active: int) -> str:
        if self.initial is not None:
            raise GateError("Windows Job completion snapshot was already classified")
        self.initial = (total, active)
        self.last = (total, active)
        if total < 1 or active < 0 or active > total:
            raise GateError(
                f"invalid Windows Job accounting counts: total={total} active={active}"
            )
        if active == 0:
            self.mode = "normal"
            return self.mode
        if (total, active) == (1, 1):
            self.mode = "root-only-lag"
            return self.mode
        raise GateError(
            "Windows Job had additional active processes when its root exited: "
            f"total={total} active={active}"
        )

    def release_root(self) -> None:
        if self.mode != "root-only-lag" or self.released_root:
            raise GateError("invalid Windows root-handle release state")
        self.released_root = True

    def observe_after_release(self, total: int, active: int) -> bool:
        if self.mode != "root-only-lag" or not self.released_root:
            raise GateError("Windows Job lag recheck occurred before root-handle release")
        self.last = (total, active)
        if total < 1 or active < 0 or active > total:
            raise GateError(
                f"invalid Windows Job accounting counts: total={total} active={active}"
            )
        if (total, active) == (1, 1):
            return False
        if (total, active) == (1, 0):
            return True
        raise GateError(
            "Windows Job accounting changed while settling the sole root: "
            f"total={total} active={active}"
        )


def _run_windows(
    argv: Sequence[str],
    *,
    cwd: pathlib.Path,
    env: Mapping[str, str],
    deadline: float,
    max_bytes: int = MAX_JSON_BYTES,
    on_stdout: Callable[[bytes], None] | None = None,
) -> tuple[int, bytes, bytes, str | None, bool, bool, bool]:
    if os.name != "nt":
        return -1, b"", b"", "Windows process Job unavailable", False, False, False
    job = _windows_guard()
    process: Any | None = None
    stdout_chunks: list[bytes] = []
    stderr_chunks: list[bytes] = []
    stdout_size = 0
    stderr_size = 0
    stdout_eof = False
    stderr_eof = False
    overflow = False
    timed_out = False
    cleanup_complete = True
    cleanup_stage: str | None = None
    cleanup_winerror: int | None = None
    job_termination_succeeded = False
    job_termination_fallback = False
    root_wait_status = "unknown"
    root_exit_observed: int | None = None
    latest_active_count: int | None = None
    final_active_count: int | None = None
    completion_refused = False
    failure: str | None = None
    stdout_stream = None
    stderr_stream = None
    code = -1
    cleanup_deadline: float | None = None
    completion = _WindowsJobCompletion()
    root_handle_released = False
    completion_settled = False
    normal_eof_completed = False
    diagnostic_requested = False
    diagnostic: str | None = None

    def refusal_diagnostic(diagnostic_deadline: float) -> str:
        nonlocal diagnostic
        if diagnostic is None:
            try:
                diagnostic = _job_process_diagnostic(
                    job,
                    root_pid=None if process is None else getattr(process, "pid", None),
                    deadline=min(deadline, diagnostic_deadline),
                )
            except Exception:  # noqa: BLE001 - diagnostics cannot replace the refusal.
                diagnostic = "Job members=unavailable"
        return diagnostic

    def accounting_context() -> str:
        if completion.initial is None:
            return "no Windows Job accounting snapshot succeeded"
        initial_total, initial_active = completion.initial
        if completion.last is None:
            return f"initial total={initial_total} active={initial_active}; latest counts unknown"
        last_total, last_active = completion.last
        return (
            f"initial total={initial_total} active={initial_active}; "
            f"latest successful total={last_total} active={last_active}"
        )

    def mark_cleanup_uncertain(
        stage: str,
        exc: BaseException | None = None,
        *,
        error_source: str | None = None,
    ) -> None:
        nonlocal cleanup_complete, cleanup_stage, cleanup_winerror
        cleanup_complete = False
        if cleanup_stage is not None:
            return
        cleanup_stage = stage
        cleanup_winerror = _known_win32_error_code(exc, source=error_source)

    def observed_active_count(value: int) -> None:
        nonlocal latest_active_count
        latest_active_count = value

    def note_job_termination(success: bool) -> None:
        nonlocal job_termination_succeeded, job_termination_fallback
        if success:
            job_termination_succeeded = True
        else:
            job_termination_fallback = True

    def job_termination_status() -> str:
        if job_termination_succeeded and job_termination_fallback:
            return "succeeded_and_fallback"
        if job_termination_succeeded:
            return "succeeded"
        if job_termination_fallback:
            return "fallback"
        return "not_attempted"

    def cleanup_diagnostic() -> str:
        stage = cleanup_stage or "other_existing_uncertainty"
        root_exit = (
            root_exit_observed if root_exit_observed is not None else "unknown"
        )
        latest_active = (
            latest_active_count if latest_active_count is not None else "unknown"
        )
        final_active = (
            final_active_count if final_active_count is not None else "unknown"
        )
        detail = (
            f"D210 cleanup_stage={stage}"
            f" job_termination={job_termination_status()}"
            f" root_wait={root_wait_status} root_exit={root_exit}"
            f" job_active_latest={latest_active} job_active_final={final_active}"
        )
        if cleanup_winerror is not None:
            detail += f" winerror={cleanup_winerror}"
        return detail

    def poll_process() -> int | None:
        nonlocal completion_refused, root_wait_status, root_exit_observed
        try:
            result = process.poll()
            if result is not None:
                root_wait_status = "signalled"
                if 0 <= result <= 0xFFFFFFFF:
                    root_exit_observed = result
            return result
        except BaseException as exc:
            completion_refused = True
            root_wait_status = "error"
            stage = "root_poll_error" if isinstance(exc, Exception) else "supervision_exception"
            mark_cleanup_uncertain(stage, exc, error_source="process")
            raise

    def read_supervised_stream(stream, stage: str) -> tuple[bytes, bool]:
        nonlocal completion_refused
        try:
            return read_available(stream)
        except BaseException as exc:
            completion_refused = True
            failure_stage = stage if isinstance(exc, Exception) else "supervision_exception"
            mark_cleanup_uncertain(failure_stage, exc, error_source="process")
            raise

    def read_available(stream) -> tuple[bytes, bool]:
        import msvcrt
        from ctypes import wintypes

        kernel = job._kernel32
        kernel.PeekNamedPipe.argtypes = [
            ctypes.c_void_p,
            ctypes.c_void_p,
            wintypes.DWORD,
            ctypes.c_void_p,
            ctypes.POINTER(wintypes.DWORD),
            ctypes.c_void_p,
        ]
        kernel.PeekNamedPipe.restype = wintypes.BOOL
        available = wintypes.DWORD()
        handle = msvcrt.get_osfhandle(stream.fileno())
        if not kernel.PeekNamedPipe(handle, None, 0, None, ctypes.byref(available), None):
            error = ctypes.get_last_error()
            if error == 109:  # ERROR_BROKEN_PIPE: no process owns the write end.
                return b"", True
            raise _WindowsApiError(error, "PeekNamedPipe failed")
        if available.value == 0:
            return b"", False
        return os.read(stream.fileno(), min(int(available.value), 64 * 1024)), False

    try:
        if time.monotonic() >= deadline:
            timed_out = True
            return -1, b"", b"", None, True, False, True
        from warrant_process_windows import spawn_in_job

        if len(os.fspath(cwd).encode("utf-8", "strict")) > MAX_PATH_BYTES:
            raise GateError("working directory exceeds the 16 KiB path limit")
        if any(len(os.fspath(arg).encode("utf-8", "strict")) > MAX_PATH_BYTES for arg in argv):
            raise GateError("Windows executable or argument exceeds the 16 KiB path limit")
        process = spawn_in_job(
            job._handle,
            list(argv),
            cwd=os.fspath(cwd.resolve(strict=True)),
            env=dict(env),
        )
        stdout_stream, stderr_stream = process.stdout, process.stderr
        while True:
            if time.monotonic() >= deadline:
                timed_out = True
                if process is not None and (
                    completion.initial is None
                    or completion.mode == "root-only-lag"
                    or (completion.mode == "normal" and not normal_eof_completed)
                ):
                    completion_refused = True
                    mark_cleanup_uncertain("completion_refusal")
                    failure = (
                        "Windows process supervision deadline expired before completion; "
                        + accounting_context()
                    )
                break
            # Classify the first accounting snapshot immediately after the
            # owned root signals, before pipe draining can hide a live child.
            process_code = poll_process()
            if process_code is not None and completion.initial is None:
                try:
                    total, active = _job_process_counts(job)
                    observed_active_count(active)
                except BaseException as exc:
                    completion_refused = True
                    stage = (
                        "job_count_query_error"
                        if isinstance(exc, OSError)
                        else "supervision_exception"
                    )
                    mark_cleanup_uncertain(stage, exc)
                    raise
                try:
                    completion.observe_initial(total, active)
                except GateError:
                    completion_refused = True
                    mark_cleanup_uncertain("completion_refusal")
                    if total > 1 and 0 < active <= total:
                        diagnostic_requested = True
                        if cleanup_deadline is None:
                            cleanup_deadline = time.monotonic() + 5.0
                        refusal_diagnostic(cleanup_deadline)
                    raise
                except BaseException as exc:
                    completion_refused = True
                    mark_cleanup_uncertain("supervision_exception", exc)
                    raise
                code = process_code
            if completion.mode == "root-only-lag" and stdout_eof and stderr_eof:
                if not root_handle_released:
                    try:
                        process.release_signalled_process_handle()
                        completion.release_root()
                    except GateError as exc:
                        completion_refused = True
                        mark_cleanup_uncertain("completion_refusal", exc)
                        raise
                    except OSError as exc:
                        completion_refused = True
                        mark_cleanup_uncertain(
                            "root_handle_release_error", exc, error_source="process"
                        )
                        raise
                    except BaseException as exc:
                        completion_refused = True
                        mark_cleanup_uncertain("supervision_exception", exc)
                        raise
                    root_handle_released = True
                try:
                    total, active = _job_process_counts(job)
                    observed_active_count(active)
                except BaseException as exc:
                    completion_refused = True
                    stage = (
                        "job_count_query_error"
                        if isinstance(exc, OSError)
                        else "supervision_exception"
                    )
                    mark_cleanup_uncertain(stage, exc)
                    raise
                try:
                    settled = completion.observe_after_release(total, active)
                except GateError as exc:
                    completion_refused = True
                    mark_cleanup_uncertain("completion_refusal", exc)
                    raise
                except BaseException as exc:
                    completion_refused = True
                    mark_cleanup_uncertain("supervision_exception", exc)
                    raise
                if settled:
                    if time.monotonic() >= deadline:
                        timed_out = True
                        completion_refused = True
                        mark_cleanup_uncertain("completion_refusal")
                        failure = (
                            "Windows process completion arrived at or after the deadline; "
                            + accounting_context()
                        )
                        break
                    completion_settled = True
                    break
            elif completion.mode == "normal" and stdout_eof and stderr_eof:
                if time.monotonic() >= deadline:
                    timed_out = True
                    completion_refused = True
                    mark_cleanup_uncertain("completion_refusal")
                    failure = (
                        "Windows process completion arrived at or after the deadline; "
                        + accounting_context()
                    )
                    break
                normal_eof_completed = True
                break
            progressed = False
            if not stdout_eof:
                block, eof = read_supervised_stream(stdout_stream, "stdout_read_error")
                stdout_eof = eof
                if block:
                    progressed = True
                    stdout_size += len(block)
                    if stdout_size > max_bytes:
                        overflow = True
                        break
                    stdout_chunks.append(block)
                    if on_stdout is not None:
                        try:
                            on_stdout(block)
                        except GateError as exc:
                            failure = f"Cargo output admission refused: {exc}"
                            break
            if not stderr_eof:
                block, eof = read_supervised_stream(stderr_stream, "stderr_read_error")
                stderr_eof = eof
                if block:
                    progressed = True
                    stderr_size += len(block)
                    if stderr_size > max_bytes:
                        overflow = True
                        break
                    stderr_chunks.append(block)
            if on_stdout is not None and not progressed:
                try:
                    on_stdout(b"")
                except GateError as exc:
                    failure = f"Cargo output admission refused: {exc}"
                    break
            if not progressed:
                time.sleep(min(0.025, max(0.0, deadline - time.monotonic())))
        if poll_process() is None or timed_out or overflow or failure is not None:
            cleanup_deadline = time.monotonic() + 5.0
            job_termination_succeeded_this_attempt = False
            try:
                job.terminate()
            except OSError:
                # Keep direct-root termination as a fallback, but require a
                # zero active Job count before claiming the tree is quiescent.
                note_job_termination(False)
            except BaseException:
                note_job_termination(False)
                raise
            else:
                note_job_termination(True)
                job_termination_succeeded_this_attempt = True
            root_pending = poll_process() is None
            # A successful Job termination already targets the root. Keep the
            # explicit poll and bounded wait, but do not race it with a second
            # direct-root termination call. The fallback is for a failed Job
            # termination attempt only.
            if not job_termination_succeeded_this_attempt and root_pending:
                try:
                    process.kill()
                except OSError as exc:
                    mark_cleanup_uncertain(
                        "root_kill_error", exc, error_source="process"
                    )
        if cleanup_deadline is not None:
            try:
                process.wait(timeout=max(0.0, cleanup_deadline - time.monotonic()))
                root_wait_status = "signalled" if process.returncode is not None else "unknown"
                if process.returncode is not None and 0 <= process.returncode <= 0xFFFFFFFF:
                    root_exit_observed = process.returncode
            except subprocess.TimeoutExpired:
                root_wait_status = "timeout"
                mark_cleanup_uncertain("root_wait_timeout")
                if poll_process() is None:
                    try:
                        process.kill()
                    except OSError as exc:
                        mark_cleanup_uncertain(
                            "root_kill_error", exc, error_source="process"
                        )
                    try:
                        process.wait(timeout=max(0.0, cleanup_deadline - time.monotonic()))
                    except subprocess.TimeoutExpired:
                        root_wait_status = "timeout"
                        mark_cleanup_uncertain("root_wait_timeout")
                    except OSError as exc:
                        root_wait_status = "error"
                        mark_cleanup_uncertain(
                            "root_wait_error", exc, error_source="process"
                        )
                        raise
                    else:
                        root_wait_status = "signalled" if process.returncode is not None else "unknown"
                        if process.returncode is not None and 0 <= process.returncode <= 0xFFFFFFFF:
                            root_exit_observed = process.returncode
            except OSError as exc:
                root_wait_status = "error"
                mark_cleanup_uncertain("root_wait_error", exc, error_source="process")
            # Forced teardown may keep the dead root in the Job's active count
            # while this owner still holds its process handle. Release only
            # after the real exit status has been cached, then require the
            # existing Job accounting loop to observe zero.
            if not root_handle_released and process.returncode is not None:
                try:
                    process.release_signalled_process_handle()
                    root_handle_released = True
                except OSError as exc:
                    mark_cleanup_uncertain(
                        "root_handle_release_error", exc, error_source="process"
                    )
            while time.monotonic() < cleanup_deadline:
                try:
                    active = _job_active_count(job)
                    observed_active_count(active)
                except OSError as exc:
                    mark_cleanup_uncertain("job_count_query_error", exc)
                    break
                if active == 0:
                    break
                time.sleep(min(0.025, max(0.0, cleanup_deadline - time.monotonic())))
            try:
                final_active_count = _job_active_count(job)
                observed_active_count(final_active_count)
                if final_active_count != 0:
                    mark_cleanup_uncertain("final_job_active")
            except OSError as exc:
                mark_cleanup_uncertain("job_count_query_error", exc)
        code = process.returncode if process.returncode is not None else -1
    except BaseException as exc:  # noqa: BLE001 - an interrupt must still terminate the Job tree.
        failure = f"Windows process supervision failed: {exc}"
        completion_refused = completion_refused or process is not None
        if process is not None:
            mark_cleanup_uncertain("supervision_exception", exc)
            failure += f"; {accounting_context()}"
        if diagnostic_requested and diagnostic is not None:
            failure += f"; {diagnostic}"
        if cleanup_deadline is None:
            cleanup_deadline = time.monotonic() + 5.0
        try:
            job_termination_succeeded_this_attempt = False
            job.terminate()
        except OSError:
            note_job_termination(False)
        else:
            note_job_termination(True)
            job_termination_succeeded_this_attempt = True
        if process is not None:
            try:
                root_running = poll_process() is None
            except BaseException as exc:  # noqa: BLE001 - cleanup must survive another signal.
                root_running = True
                root_wait_status = "error"
                stage = "root_poll_error" if isinstance(exc, Exception) else "supervision_exception"
                mark_cleanup_uncertain(stage, exc)
            if root_running and not job_termination_succeeded_this_attempt:
                try:
                    process.kill()
                except BaseException as kill_exc:  # noqa: BLE001 - keep teardown progressing.
                    stage = "root_kill_error" if isinstance(kill_exc, Exception) else "supervision_exception"
                    mark_cleanup_uncertain(stage, kill_exc, error_source="process")
            try:
                process.wait(timeout=max(0.0, cleanup_deadline - time.monotonic()))
            except subprocess.TimeoutExpired:
                root_wait_status = "timeout"
                mark_cleanup_uncertain("root_wait_timeout")
            except BaseException as wait_exc:  # noqa: BLE001 - keep teardown progressing.
                root_wait_status = "error"
                stage = "root_wait_error" if isinstance(wait_exc, Exception) else "supervision_exception"
                mark_cleanup_uncertain(stage, wait_exc, error_source="process")
            else:
                root_wait_status = "signalled" if process.returncode is not None else "unknown"
                if process.returncode is not None and 0 <= process.returncode <= 0xFFFFFFFF:
                    root_exit_observed = process.returncode
        while time.monotonic() < cleanup_deadline:
            try:
                active = _job_active_count(job)
                observed_active_count(active)
                if active == 0:
                    break
            except OSError as exc:
                mark_cleanup_uncertain("job_count_query_error", exc)
                break
            time.sleep(min(0.025, max(0.0, cleanup_deadline - time.monotonic())))
        try:
            final_active_count = _job_active_count(job)
            observed_active_count(final_active_count)
            if final_active_count != 0:
                mark_cleanup_uncertain("final_job_active")
        except OSError as exc:
            mark_cleanup_uncertain("job_count_query_error", exc)
    finally:
        if process is not None:
            try:
                process.close()
            except OSError as exc:
                mark_cleanup_uncertain(
                    "process_or_pipe_close_error", exc, error_source="process"
                )
                suffix = f"Windows process handle/pipe close failed: {exc}; {accounting_context()}"
                failure = f"{failure}; {suffix}" if failure is not None else suffix
        else:
            for stream in (stdout_stream, stderr_stream):
                if stream is not None:
                    try:
                        stream.close()
                    except OSError as exc:
                        mark_cleanup_uncertain(
                            "process_or_pipe_close_error", exc, error_source="process"
                        )
                        failure = (
                            f"{failure}; Windows stream close failed: {exc}"
                            if failure is not None
                            else f"Windows stream close failed: {exc}"
                        )
        try:
            job.close()
        except OSError as exc:
            mark_cleanup_uncertain("job_handle_close_error", exc, error_source="job")
            suffix = f"Windows Job handle close failed: {exc}; {accounting_context()}"
            failure = f"{failure}; {suffix}" if failure is not None else suffix
    if completion_refused or (
        completion.mode == "root-only-lag" and not completion_settled
    ):
        # Cleanup can prove that the tree is now empty, but it cannot revoke a
        # completion-boundary refusal, an uncertain accounting transition, or
        # an interrupted sole-root settling sequence.
        mark_cleanup_uncertain("completion_refusal")
    if not cleanup_complete and cleanup_stage is None:
        mark_cleanup_uncertain("other_existing_uncertainty")
    if time.monotonic() > deadline:
        timed_out = True
    if overflow and not cleanup_complete:
        detail = cleanup_diagnostic()
        failure = f"{failure}; {detail}" if failure is not None else detail
    return (
        code,
        b"".join(stdout_chunks),
        b"".join(stderr_chunks),
        failure,
        timed_out,
        overflow,
        cleanup_complete,
    )


def _run_guarded(
    argv: Sequence[str],
    *,
    cwd: pathlib.Path,
    env: Mapping[str, str],
    deadline: float,
    on_stdout: Callable[[bytes], None] | None = None,
    max_bytes: int = MAX_JSON_BYTES,
) -> tuple[int, bytes, bytes, str | None, bool, bool, bool]:
    if sys.platform == "linux":
        return _run_linux(
            argv,
            cwd=cwd,
            env=env,
            deadline=deadline,
            on_stdout=on_stdout,
            max_bytes=max_bytes,
        )
    if os.name == "nt":
        return _run_windows(
            argv,
            cwd=cwd,
            env=env,
            deadline=deadline,
            max_bytes=max_bytes,
            on_stdout=on_stdout,
        )
    return -1, b"", b"", "D174 exact supervision supports only Linux and Windows", False, False, False


def _cargo_records() -> None:
    """Marker retained for discoverability in traceback-free failure handling."""


def _supervise_locked(
    deadline: float,
    lease: _PackageLease,
    all_trees_quiescent: list[bool],
    *,
    keep_diagnostics: bool,
    diagnostic_paths: list[str],
    diagnostic_holder: list[Any],
) -> int:
    env = dict(os.environ)

    def run_guarded(*args: Any, **kwargs: Any):
        if not all_trees_quiescent[0]:
            raise GateError("an earlier supervised command left process-tree state uncertain")
        all_trees_quiescent[0] = False
        try:
            result = _run_guarded(*args, **kwargs)
        except BaseException:
            all_trees_quiescent[0] = False
            raise
        if result[6] is True:
            all_trees_quiescent[0] = True
        else:
            all_trees_quiescent[0] = False
        return result
    config, config_paths = _cargo_config(PACKAGE, env)
    _reject_target_overrides(config, env)
    package_toml = _parse_toml(PACKAGE / "Cargo.toml")
    target_name, version = _validate_harness_target(package_toml)
    workspace_toml = _parse_toml(WORKSPACE / "Cargo.toml")
    _reject_workspace_source_overrides(workspace_toml)
    _validate_workspace_membership(workspace_toml)
    # The first toolchain probe is an owned child, so persist the crash fence
    # before any external command can run.
    lease.mark_dirty()
    facts = _host_facts(env, config, deadline=deadline, run_guarded=run_guarded)
    facts["target_name"] = target_name
    facts["package_version"] = version
    local_packages = _local_dependency_packages()
    facts["local_package_ids"] = {
        _cargo_package_id(name, root, local_version)
        for name, root, _manifest, local_version in local_packages
    } | {_cargo_package_id(PACKAGE_NAME, PACKAGE, version)}
    facts["debug"] = _debug_value(config, workspace_toml, env)
    target_dir = _artifact_target_dir(config, env)
    _check_existing_ancestors(target_dir)
    plan = _read_file(PACKAGE / "warrant" / "sabotage.plan", MAX_PLAN_BYTES)
    if hashlib.sha256(plan).hexdigest() != EXPECTED_PLAN_SHA256:
        raise GateError("bitmap sabotage plan differs from the reviewed 17-control pilot")
    plan_rows = [line.strip() for line in plan.splitlines() if line.strip() and not line.lstrip().startswith(b"#")]
    if len(plan_rows) != 17 or len(plan_rows) > MAX_PLAN_ROWS:
        raise GateError("approved bitmap sabotage plan must contain exactly 17 rows")

    source_files = _source_files(PACKAGE / "src")
    source_sha = _source_digest(source_files)
    inventory_paths = _inventory_paths(source_files, config_paths)
    before_inventory = _inventory_digest(inventory_paths)

    def verify_current_inputs(phase: str) -> None:
        _current_config, _current_configs, current_sources, _current_paths, current_inventory = (
            _input_snapshot(env)
        )
        if (
            _source_digest(current_sources) != source_sha
            or current_inventory != before_inventory
        ):
            raise GateError(f"source/config inventory changed {phase}")
    spec_sha = hashlib.sha256(_read_file(SPEC, 16 * 1024 * 1024)).hexdigest()
    output = PACKAGE / "evidence" / "test-manifest.json"

    private_run = lease.create_private_run_directory()
    private_dir = private_run.path
    nonce = os.urandom(32).hex()
    env["VOS_D174_PRIVATE_DIR"] = str(private_dir)
    env["VOS_D174_NONCE"] = nonce
    env["VOS_D174_PACKAGE_ROOT"] = str(PACKAGE.resolve(strict=True))
    env["VOS_D174_TARGET_DIR"] = str(target_dir.absolute())
    env["VOS_D174_DEADLINE"] = f"{deadline:.9f}"
    env.pop("WARRANT_EVIDENCE_FAULT", None)
    env.pop("WARRANT_EVIDENCE_FILTER", None)
    env.pop("WARRANT_EVIDENCE_ATTACK", None)
    env["WARRANT_EVIDENCE_OUT"] = "evidence/test-manifest.json"
    try:
        runner_env = _env_snapshot(env)
    except BaseException:
        try:
            private_run.cleanup(all_trees_quiescent=True)
        finally:
            private_run.close()
        raise
    runner_config = json.dumps(
        [sys.executable, "-E", "-s", "-S", str(RUNNER.resolve(strict=True))],
        separators=(",", ":"),
    )
    cargo_argv = [
        str(facts["cargo"]),
        "--config",
        f"target.{facts['host']}.runner={runner_config}",
        "--config",
        "profile.test.opt-level=3",
        "test",
        "-q",
        "--message-format=json",
        "-p",
        PACKAGE_NAME,
        "--features",
        "ghost",
        "--test",
        "warrant_evidence",
    ]
    metadata = {
        "artifact": None,
        "build_finished": 0,
        "cargo_argv": cargo_argv,
        "cargo_version": facts["cargo_version"],
        "host": facts["host"],
        "inventory": {
            "bytes": before_inventory[2],
            "digest": before_inventory[0],
            "files": before_inventory[1],
        },
        "kind": "vos-d174-in-memory-context-v1",
        "nonce": nonce,
        "package": PACKAGE_NAME,
        "profile_debug": facts["debug"],
        "rustc_runtime_libdir": facts["runtime_libdir"],
        "rustc": facts["rustc_version"],
        # A caller-selected target directory may not exist until Cargo creates it.
        # Its absolute prospective spelling is the invocation fact; strict path
        # validation begins once Cargo emits the executable.
        "target_dir": str(target_dir.absolute()),
    }
    stream_buffer = bytearray()
    total_json_bytes = 0
    record_count = 0
    artifact_paths: list[pathlib.Path] = []
    build_success: list[bool] = []
    permit_written = False
    runner_dir = private_dir
    phase_outcomes: dict[str, Any] = {"controls": []}
    diagnostic = None
    diagnostic_complete = False
    diagnostic_retain_attempted = False
    cargo_log_fd: int | None = None
    try:
        diagnostic = lease.create_private_run_directory() if keep_diagnostics else None
        if diagnostic is not None:
            diagnostic_paths.append(str(diagnostic.path))
            if time.monotonic() >= deadline:
                raise GateError("D174 deadline expired before diagnostic initialization")
            _write_private_bytes(
                diagnostic.path,
                "status.json",
                b'{"schema":"vos-d174-diagnostics-v1","capture_complete":false,"not_a_receipt":true}\n',
            )
            if time.monotonic() >= deadline:
                raise GateError("D174 deadline expired during diagnostic initialization")
            private_run.verify_name()
            cargo_log_fd = _open_binary_descriptor(
                private_dir / "cargo.jsonl",
                os.O_WRONLY | os.O_CREAT | os.O_EXCL,
                0o600,
            )
            os.set_inheritable(cargo_log_fd, False)
    except BaseException:
        if cargo_log_fd is not None:
            os.close(cargo_log_fd)
        try:
            if diagnostic is not None:
                diagnostic.close()
        finally:
            try:
                private_run.cleanup(all_trees_quiescent=True)
            finally:
                private_run.close()
        raise

    def handle_record(raw_line: bytes) -> bytes | None:
        nonlocal record_count, total_json_bytes
        if not raw_line or not raw_line.strip():
            raise GateError("Cargo emitted a blank JSON event record")
        record_count += 1
        total_json_bytes += len(raw_line) + 1
        if record_count > MAX_JSON_RECORDS or total_json_bytes > MAX_JSON_BYTES:
            raise GateError("Cargo JSON exceeds the 64 MiB/65,536-record limit")
        event = _json_object(raw_line)
        reason, executable, diagnostic_record = _admit_cargo_event(event, facts)
        if executable is not None:
            if diagnostic_record is None:
                raise GateError("eligible artifact event has no safe diagnostic projection")
            artifact_paths.append(executable)
            if len(artifact_paths) > 1:
                raise GateError("Cargo emitted duplicate warrant_evidence artifacts")
            size, digest = _path_identity(executable, target_dir)
            metadata["artifact"] = {
                # Keep Cargo's exact admitted event in memory. Only the
                # separately validated projection may cross into diagnostics.
                "event": event,
                "diagnostic_projection": _json_object(diagnostic_record),
                "executable": str(executable.absolute()),
                "observed_monotonic": time.monotonic(),
                "sha256": digest,
                "size": size,
            }
        if reason == "build-finished":
            metadata["build_finished"] += 1
            if metadata["build_finished"] > 1 or event.get("success") is not True:
                raise GateError("Cargo build-finished event is missing success or is duplicated")
            build_success.append(True)
        return diagnostic_record

    def maybe_issue_permit() -> None:
        nonlocal permit_written
        if metadata["artifact"] is None or permit_written:
            return
        ready = _runner_receipt(runner_dir)
        if ready is None:
            return
        _validate_ready(
            ready,
            nonce=nonce,
            package=PACKAGE,
            executable=pathlib.Path(metadata["artifact"]["executable"]),
            env_snapshot=runner_env,
            target_dir=target_dir,
            runtime_libdir=pathlib.Path(facts["runtime_libdir"]),
            sysroot_libdir=(
                pathlib.Path(facts["sysroot_libdir"])
                if "sysroot_libdir" in facts
                else None
            ),
            sysroot_bindir=(
                pathlib.Path(facts["sysroot_bindir"])
                if "sysroot_bindir" in facts
                else None
            ),
            sysroot=(pathlib.Path(facts["sysroot"]) if "sysroot" in facts else None),
            host=facts["host"],
            artifact_size=metadata["artifact"]["size"],
            artifact_sha256=metadata["artifact"]["sha256"],
        )
        metadata["runner_ready"] = ready
        _write_once(
            private_dir / "permit.json",
            {
                "decision": "launch",
                "executable_size": metadata["artifact"]["size"],
                "executable_sha256": metadata["artifact"]["sha256"],
                "nonce": nonce,
            },
        )
        permit_written = True

    def on_cargo_stdout(chunk: bytes) -> None:
        if chunk:
            stream_buffer.extend(chunk)
            if len(stream_buffer) > MAX_JSON_RECORD and b"\n" not in stream_buffer:
                raise GateError("Cargo emitted an overlong JSON record")
            cursor = 0
            while True:
                try:
                    boundary = stream_buffer.index(0x0A, cursor)
                except ValueError:
                    break
                raw_line = bytes(stream_buffer[cursor:boundary])
                diagnostic_record = handle_record(raw_line)
                if diagnostic_record is not None and cargo_log_fd is not None:
                    _append_diagnostic_cargo_record(
                        cargo_log_fd, private_dir, diagnostic_record
                    )
                cursor = boundary + 1
            if cursor:
                del stream_buffer[:cursor]
        maybe_issue_permit()

    try:
        metadata["cargo_started_monotonic"] = time.monotonic()
        clear_argv = [
            str(facts["cargo"]),
            "run",
            "-q",
            "--manifest-path",
            str(REPO / "code" / "programs" / "rust" / "vos-link" / "Cargo.toml"),
            "--",
            "clear-evidence",
            ".",
        ]
        clear_code, clear_out, clear_err, clear_error, clear_timeout, clear_overflow, clear_clean = run_guarded(
            clear_argv,
            cwd=PACKAGE,
            env=env,
            deadline=deadline,
            max_bytes=MAX_JSON_BYTES,
        )
        if clear_error or clear_timeout or clear_overflow or not clear_clean or clear_code != 0:
            raise GateError(
                f"safe clear-evidence failed ({clear_code}): "
                f"{clear_error or _capture_text(clear_out) + ' ' + _capture_text(clear_err)}"
            )
        phase_outcomes["clear_evidence_exit"] = clear_code
        try:
            os.lstat(output)
        except FileNotFoundError:
            pass
        else:
            raise GateError("safe clear-evidence did not leave test-manifest.json absent")
        verify_current_inputs("after safe clear")
        code, _cargo_out, cargo_err, cargo_error, timed_out, overflow, clean = run_guarded(
            cargo_argv,
            cwd=PACKAGE,
            env=env,
            deadline=deadline,
            on_stdout=on_cargo_stdout,
        )
        if cargo_log_fd is not None:
            os.fsync(cargo_log_fd)
            os.close(cargo_log_fd)
            cargo_log_fd = None
        if stream_buffer:
            handle_record(bytes(stream_buffer))
        metadata["cargo_finished_monotonic"] = time.monotonic()
        if cargo_error:
            raise GateError(cargo_error)
        if timed_out:
            raise GateError("the single 90-minute D174 BUILD-line deadline expired")
        if overflow:
            raise GateError("Cargo JSON stream exceeded its cap")
        if not clean:
            raise GateError("Cargo process tree did not clean up completely")
        if code != 0:
            raise GateError(f"positive Cargo invocation failed with exit status {code}: {_capture_text(cargo_err)}")
        phase_outcomes["positive_cargo_exit"] = code
        if len(artifact_paths) != 1 or metadata["artifact"] is None:
            raise GateError("Cargo did not emit exactly one eligible warrant_evidence artifact")
        if metadata["build_finished"] != 1 or build_success != [True]:
            raise GateError("Cargo did not emit one successful build-finished event")
        result_path = private_dir / "result.json"
        result_raw = _read_file(result_path, 64 * 1024)
        try:
            runner_result = json.loads(
                result_raw,
                object_pairs_hook=_unique_json,
                parse_constant=_reject_json_constant,
            )
        except (json.JSONDecodeError, ValueError) as exc:
            raise GateError(f"Cargo runner did not produce a valid result receipt: {exc}") from exc
        if not isinstance(runner_result, dict) or runner_result.get("nonce") != nonce:
            raise GateError("Cargo runner result is absent or belongs to a different run")
        if set(runner_result) != {
            "argv", "child_exit", "cwd", "environment", "executable", "nonce",
            "stderr_bytes", "stderr_sha256", "stdout_bytes", "stdout_sha256",
            "executable_size", "executable_sha256", "child_started_monotonic",
            "child_finished_monotonic",
        }:
            raise GateError("Cargo runner result receipt has unexpected fields")
        child_started = runner_result.get("child_started_monotonic")
        child_finished = runner_result.get("child_finished_monotonic")
        runner_started = metadata["runner_ready"].get("runner_started_monotonic")
        if any(
            isinstance(value, bool)
            or not isinstance(value, (int, float))
            or not math.isfinite(value)
            for value in (runner_started, child_started, child_finished)
        ):
            raise GateError("Cargo runner timing receipt contains a non-finite/non-numeric value")
        if (
            runner_result.get("argv") != []
            or runner_result.get("cwd") != str(PACKAGE.resolve(strict=True))
            or runner_result.get("environment") != metadata["runner_ready"].get("environment")
            or runner_result.get("executable") != metadata["artifact"]["executable"]
            or not _exact_size_matches(
                runner_result.get("executable_size"), metadata["artifact"]["size"]
            )
            or runner_result.get("executable_sha256") != metadata["artifact"]["sha256"]
            or type(runner_result.get("child_exit")) is not int
            or type(runner_result.get("stdout_bytes")) is not int
            or type(runner_result.get("stderr_bytes")) is not int
            or not (0 < runner_started <= child_started <= child_finished)
            or child_finished > metadata["cargo_finished_monotonic"]
        ):
            raise GateError("Cargo runner result does not match its approved ready receipt")
        if type(runner_result.get("child_exit")) is not int or runner_result.get("child_exit") != 0:
            raise GateError("positive warrant_evidence executable did not exit zero")
        phase_outcomes["positive_harness_exit"] = runner_result["child_exit"]
        positive_runner_env = runner_result["environment"]
        tap_path = private_dir / "stdout.tap"
        tap = _read_file(tap_path, 64 * 1024 * 1024)
        tap_hash = hashlib.sha256(tap).hexdigest()
        if runner_result.get("stdout_sha256") != tap_hash or runner_result.get("stdout_bytes") != len(tap):
            raise GateError("positive TAP capture does not match runner receipt")
        stderr_path = private_dir / "stderr.bin"
        stderr_bytes = _read_file(stderr_path, 64 * 1024 * 1024)
        if (
            runner_result.get("stderr_bytes") != len(stderr_bytes)
            or runner_result.get("stderr_sha256") != hashlib.sha256(stderr_bytes).hexdigest()
        ):
            raise GateError("positive stderr capture does not match runner receipt")
        _validate_positive_stderr(stderr_bytes)
        ids = _validate_positive_tap(tap)
        manifest_raw, manifest_identity = _read_file_with_identity(
            MANIFEST,
            MAX_MANIFEST_BYTES,
            identity_reader=_file_identity_from_fd,
        )
        _manifest, manifest_hash = _validate_manifest(
            manifest_raw,
            ids,
            source_sha=source_sha,
            spec_sha=spec_sha,
        )
        if diagnostic is not None:
            if time.monotonic() >= deadline:
                raise GateError("D174 deadline expired before retaining the positive manifest")
            _write_diagnostic_handoff_bytes(private_dir, "positive.manifest.json", manifest_raw)
            pins = {
                "cargo_argv": cargo_argv,
                "cargo_version": facts["cargo_version"],
                "host": facts["host"],
                "inventory": {
                    "bytes": before_inventory[2],
                    "digest": before_inventory[0],
                    "files": before_inventory[1],
                },
                "manifest_sha256": manifest_hash,
                "package": PACKAGE_NAME,
                "profile_debug": facts["debug"],
                "rustc_version": facts["rustc_version"],
                "spec_sha256": spec_sha,
                "source_sha256": source_sha,
                "target_dir": str(target_dir.resolve(strict=True)),
            }
            if "sysroot" in facts:
                pins["rustc_sysroot"] = facts["sysroot"]
            if "sysroot_libdir" in facts:
                pins["rustc_sysroot_libdir"] = facts["sysroot_libdir"]
            if "sysroot_bindir" in facts:
                pins["rustc_sysroot_bin"] = facts["sysroot_bindir"]
            pin_bytes = (json.dumps(pins, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")
            _write_diagnostic_handoff_bytes(private_dir, "pins.json", pin_bytes)
            if time.monotonic() >= deadline:
                raise GateError("D174 deadline expired during approved pin retention")
        verify_current_inputs("during positive build")
        size, digest = _path_identity(artifact_paths[0], target_dir)
        if size != metadata["artifact"]["size"] or digest != metadata["artifact"]["sha256"]:
            raise GateError("warrant_evidence executable changed after the positive run")
        for index, row in enumerate(plan_rows, 1):
            fields = row.decode("ascii", "strict").split()
            if len(fields) not in (2, 3) or "/" not in fields[0]:
                raise GateError(f"invalid D174 plan row {index}")
            selector, fault, *attack_fields = fields
            tier, name = selector.split("/", 1)
            attack = attack_fields[0].removeprefix("attack=") if attack_fields else None
            if attack_fields and (len(attack_fields) != 1 or not attack_fields[0].startswith("attack=")):
                raise GateError(f"invalid D174 plan row {index}")
            target_id = f"warrant/{MODULE}/{tier}/{name}"
            if FAULT_ID.fullmatch(target_id) is None:
                raise GateError(f"invalid D174 target on plan row {index}")
            control_start = time.monotonic()
            control_deadline = min(deadline, control_start + CONTROL_BUDGET)
            verify_current_inputs(f"before control {index}")
            size, digest = _path_identity(artifact_paths[0], target_dir)
            if size != metadata["artifact"]["size"] or digest != metadata["artifact"]["sha256"]:
                raise GateError(f"warrant_evidence executable changed before control {index}")
            neg_env = _env_snapshot(positive_runner_env)
            for key in list(neg_env):
                if key.upper().startswith("WARRANT_EVIDENCE_"):
                    neg_env.pop(key)
            neg_env["WARRANT_EVIDENCE_FAULT"] = fault
            neg_env["WARRANT_EVIDENCE_FILTER"] = f"/{tier}/{name}"
            if attack is not None:
                neg_env["WARRANT_EVIDENCE_ATTACK"] = attack
            neg_env.pop("WARRANT_EVIDENCE_OUT", None)
            neg_env["VOS_D174_CONTROL_DEADLINE"] = f"{control_deadline:.9f}"
            control_event_path = private_dir / f"control-{index:02}.json"
            neg_env["VOS_D174_CONTROL_EVENT_FILE"] = str(control_event_path)
            if diagnostic is not None:
                neg_env["VOS_D174_PRIVATE_DIR"] = str(private_dir)
                neg_env["VOS_D174_CONTROL_TAP_FILE"] = str(private_dir / f"control-{index:02}.tap")
                neg_env["VOS_D174_CONTROL_STDERR_FILE"] = str(private_dir / f"control-{index:02}.stderr")
            neg_argv = [
                sys.executable,
                "-E",
                "-s",
                "-S",
                str(NEGCTL),
                "--exact-generated",
                "--expect-failure-id",
                target_id,
                "--",
                str(artifact_paths[0]),
            ]
            neg_code, neg_out, neg_err, neg_error, neg_timeout, neg_overflow, neg_clean = run_guarded(
                neg_argv,
                cwd=PACKAGE,
                env=neg_env,
                deadline=control_deadline,
                max_bytes=64 * 1024 * 1024,
            )
            if neg_error:
                raise GateError(f"control {index} supervisor failed: {neg_error}")
            if neg_timeout or time.monotonic() > control_deadline:
                raise GateError(f"control {index} exceeded its 1200-second deadline")
            if neg_overflow:
                raise GateError(f"control {index} exceeded its capture cap")
            if not neg_clean:
                raise GateError(f"control {index} left a process tree after cleanup")
            if neg_code != 0:
                raise GateError(
                    f"control {index} failed for {target_id}: "
                    f"{_capture_text(neg_out)} {_capture_text(neg_err)}"
                )
            if diagnostic is not None:
                tap_capture = _read_file(private_dir / f"control-{index:02}.tap", MAX_JSON_BYTES)
                stderr_capture = _read_file(private_dir / f"control-{index:02}.stderr", MAX_JSON_BYTES)
                raw_problems = warrant_negctl.judge_exact_generated(1, tap_capture, stderr_capture, target_id)
                if raw_problems:
                    raise GateError(f"control {index} raw TAP recheck failed: {raw_problems[0]}")
            control_event_raw = _read_file(control_event_path, 4096)
            try:
                control_event = json.loads(
                    control_event_raw,
                    object_pairs_hook=_unique_json,
                    parse_constant=_reject_json_constant,
                )
            except (json.JSONDecodeError, ValueError) as exc:
                raise GateError(f"control {index} has no valid execution timing receipt") from exc
            control_started = control_event.get("started_monotonic") if isinstance(control_event, dict) else None
            control_finished = control_event.get("finished_monotonic") if isinstance(control_event, dict) else None
            if (
                not isinstance(control_event, dict)
                or type(control_event.get("negctl_exit")) is not int
                or control_event.get("negctl_exit") != 0
                or type(control_event.get("harness_exit")) is not int
                or control_event.get("harness_exit") != 1
                or isinstance(control_started, bool)
                or not isinstance(control_started, (int, float))
                or not math.isfinite(control_started)
                or isinstance(control_finished, bool)
                or not isinstance(control_finished, (int, float))
                or not math.isfinite(control_finished)
                or not (control_start <= control_started <= control_finished <= time.monotonic())
            ):
                raise GateError(f"control {index} execution timing receipt is invalid")
            metadata.setdefault("controls", []).append(
                {
                    "control": index,
                    "id": target_id,
                    "supervisor_start_monotonic": control_start,
                    "negctl_start_monotonic": control_event["started_monotonic"],
                    "negctl_finish_monotonic": control_event["finished_monotonic"],
                    "supervisor_finish_monotonic": time.monotonic(),
                    "negctl_status": control_event["negctl_exit"],
                    "harness_exit": control_event["harness_exit"],
                }
            )
            phase_outcomes["controls"].append(
                {"id": target_id, "negctl_exit": neg_code, "harness_exit": control_event["harness_exit"]}
            )
            size, digest = _path_identity(artifact_paths[0], target_dir)
            if size != metadata["artifact"]["size"] or digest != metadata["artifact"]["sha256"]:
                raise GateError(f"warrant_evidence executable changed after control {index}")
            verify_current_inputs(f"after control {index}")
            _check_manifest_identity(manifest_hash, manifest_identity)
            if time.monotonic() >= control_deadline:
                raise GateError(f"control {index} exceeded its complete 1200-second deadline")
        if time.monotonic() >= deadline:
            raise GateError("the single 90-minute D174 BUILD-line deadline expired")
        metadata["manifest_sha256"] = manifest_hash
        metadata["positive_tap_sha256"] = tap_hash
        metadata["runner_result"] = runner_result
        metadata["completed_at_monotonic"] = time.monotonic()
        _check_manifest_identity(manifest_hash, manifest_identity)
        verify_current_inputs("before coverage and final CC08")
        if sys.platform == "linux":
            coverage_floor = _coverage_floor()
            coverage_argv = [
                str(facts["cargo"]),
                "tarpaulin",
                "-p",
                PACKAGE_NAME,
                "--features",
                "ghost",
                "--lib",
                "--test",
                "behaviour",
                "--ignore-tests",
                "--engine",
                "llvm",
                "--include-files",
                f"{PACKAGE_NAME}/src/*",
                "--fail-under",
                str(coverage_floor),
                "--skip-clean",
            ]
            cov_code, cov_out, cov_err, cov_error, cov_timeout, cov_overflow, cov_clean = run_guarded(
                coverage_argv,
                cwd=PACKAGE,
                env=env,
                deadline=deadline,
                max_bytes=64 * 1024 * 1024,
            )
            if cov_error or cov_timeout or cov_overflow or not cov_clean or cov_code != 0:
                raise GateError(
                    f"Linux coverage failed ({cov_code}): "
                    f"{cov_error or _capture_text(cov_out) + ' ' + _capture_text(cov_err)}"
                )
            phase_outcomes["linux_coverage_exit"] = cov_code
            _check_manifest_identity(manifest_hash, manifest_identity)
            verify_current_inputs("after Linux coverage")
        cc08_argv = [
            str(facts["cargo"]),
            "run",
            "-q",
            "--manifest-path",
            str(REPO / "code" / "programs" / "rust" / "vos-link" / "Cargo.toml"),
            "--",
            "check-component",
            ".",
        ]
        _check_manifest_identity(manifest_hash, manifest_identity)
        verify_current_inputs("immediately before final CC08")
        cc_code, cc_out, cc_err, cc_error, cc_timeout, cc_overflow, cc_clean = run_guarded(
            cc08_argv,
            cwd=PACKAGE,
            env=env,
            deadline=deadline,
            max_bytes=MAX_JSON_BYTES,
        )
        if cc_error or cc_timeout or cc_overflow or not cc_clean or cc_code != 0:
            raise GateError(
                f"final check-component failed ({cc_code}): "
                f"{cc_error or _capture_text(cc_out) + ' ' + _capture_text(cc_err)}"
            )
        phase_outcomes["cc08_exit"] = cc_code
        _check_manifest_identity(manifest_hash, manifest_identity)
        verify_current_inputs("after final CC08")
        if time.monotonic() >= deadline:
            raise GateError("the single 90-minute D174 BUILD-line deadline expired before diagnostic retention")
        if sys.platform != "linux":
            phase_outcomes["linux_coverage"] = "not run on Windows"
        if diagnostic is not None:
            summary = {
                "schema": "vos-d174-diagnostics-v1",
                "phase_outcomes": phase_outcomes,
                "source_sha256": source_sha,
                "spec_sha256": spec_sha,
                "manifest_sha256": manifest_hash,
                "artifact_size": metadata["artifact"]["size"],
                "artifact_sha256": metadata["artifact"]["sha256"],
                "artifact_event": metadata["artifact"]["diagnostic_projection"],
                "inventory": metadata["inventory"],
                "cargo_argv": cargo_argv,
                "cwd": str(PACKAGE.resolve(strict=True)),
                "host": facts["host"],
                "cargo_version": facts["cargo_version"],
                "rustc_version": facts["rustc_version"],
                "profile_debug": facts["debug"],
                "target_dir": str(target_dir.resolve(strict=True)),
                "not_a_receipt": True,
            }
            if "sysroot" in facts:
                summary["rustc_sysroot"] = facts["sysroot"]
            if "sysroot_libdir" in facts:
                summary["rustc_sysroot_libdir"] = facts["sysroot_libdir"]
            if "sysroot_bindir" in facts:
                summary["rustc_sysroot_bin"] = facts["sysroot_bindir"]
            diagnostic_retain_attempted = True
            _retain_diagnostic_bundle(diagnostic, private_dir, summary=summary, deadline=deadline)
            diagnostic_holder.append(diagnostic)
            diagnostic = None
            diagnostic_complete = True
        return 0
    finally:
        if cargo_log_fd is not None:
            try:
                os.fsync(cargo_log_fd)
            finally:
                os.close(cargo_log_fd)
        if diagnostic is not None:
            try:
                if not diagnostic_complete and not diagnostic_retain_attempted:
                    diagnostic_retain_attempted = True
                    _retain_diagnostic_bundle(
                        diagnostic,
                        private_dir,
                        summary=None,
                        deadline=deadline,
                        safe_to_copy=all_trees_quiescent[0],
                    )
            finally:
                diagnostic.close()
        try:
            private_run.cleanup(all_trees_quiescent=all_trees_quiescent[0])
        finally:
            private_run.close()


def _coverage_floor() -> int:
    document = _parse_toml(PACKAGE / "vos.toml")
    value = document.get("coverage-floor")
    if type(value) is not int or value < 95:
        raise GateError("D174 requires the checked VOS-D070 coverage floor")
    return value


def _check_manifest_identity(
    expected_sha256: str,
    expected_file_identity: tuple[int, bytes | int],
) -> None:
    current, identity = _read_file_with_identity(
        MANIFEST,
        MAX_MANIFEST_BYTES,
        identity_reader=_file_identity_from_fd,
    )
    if (
        hashlib.sha256(current).hexdigest() != expected_sha256
        or identity != expected_file_identity
    ):
        raise GateError("positive evidence manifest bytes or file identity changed during D174")


def _close_owner_resources(
    lease: _PackageLease,
    diagnostic_holder: Sequence[Any],
    *,
    all_trees_quiescent: bool,
    deadline: float,
) -> None:
    """Release owner resources and fail if any close crosses the D174 deadline."""
    failure: BaseException | None = None
    try:
        lease.reset_idle(all_trees_quiescent=all_trees_quiescent)
    except BaseException as exc:  # noqa: BLE001 - finish owner cleanup on interruption too.
        failure = exc
    expired = time.monotonic() >= deadline
    if expired and failure is None:
        failure = GateError("the D174 deadline expired during lease state cleanup")
    try:
        lease.close()
    except BaseException as exc:  # noqa: BLE001 - finish owner cleanup on interruption too.
        if failure is None:
            failure = exc
    expired = time.monotonic() >= deadline
    if expired and failure is None:
        failure = GateError("the D174 deadline expired while closing the package lease")
    for diagnostic in diagnostic_holder:
        try:
            diagnostic.close()
        except BaseException as exc:  # noqa: BLE001 - finish owner cleanup on interruption too.
            if failure is None:
                failure = exc
        expired = time.monotonic() >= deadline
        if expired and failure is None:
            failure = GateError("the D174 deadline expired while closing diagnostic storage")
    if failure is not None:
        raise failure


def _supervise() -> int:
    started = time.monotonic()
    deadline = started + RUN_BUDGET
    if sys.platform != "linux" and os.name != "nt":
        raise GateError("D174 exact pilot supports only native Linux and Windows; Darwin uses BUILD fallback")
    if pathlib.Path.cwd().resolve(strict=True) != PACKAGE.resolve(strict=True):
        raise GateError("run D174 from the vos-sched-fp-bitmap package directory")
    _check_path(PACKAGE, expect="dir")
    env = dict(os.environ)
    retention_value = env.get("VOS_D174_KEEP_DIAGNOSTICS")
    if retention_value is not None and retention_value != "1":
        raise GateError("VOS_D174_KEEP_DIAGNOSTICS must be unset or exactly 1")
    keep_diagnostics = retention_value == "1"
    lease = _PackageLease(REPO, PACKAGE, env, deadline=deadline)
    all_trees_quiescent = [True]
    diagnostic_paths: list[str] = []
    diagnostic_holder: list[Any] = []
    result = 1
    try:
        result = _supervise_locked(
            deadline,
            lease,
            all_trees_quiescent,
            keep_diagnostics=keep_diagnostics,
            diagnostic_paths=diagnostic_paths,
            diagnostic_holder=diagnostic_holder,
        )
    except BaseException:
        if diagnostic_paths:
            print(f"D174: incomplete diagnostic bundle retained at {diagnostic_paths[0]}", file=sys.stderr)
        raise
    finally:
        _close_owner_resources(
            lease,
            diagnostic_holder,
            all_trees_quiescent=all_trees_quiescent[0],
            deadline=deadline,
        )
    if time.monotonic() >= deadline:
        if diagnostic_paths:
            print(f"D174: diagnostic bundle retained at {diagnostic_paths[0]}", file=sys.stderr)
        raise GateError("the single 90-minute D174 BUILD-line deadline expired during final cleanup")
    if result == 0:
        coverage = "Linux coverage" if sys.platform == "linux" else "Linux-only coverage not run on Windows"
        print(f"D174: native harness artifact, 73 positive rows, 17 controls, {coverage}, and CC08 passed")
        if diagnostic_paths:
            print(f"D174: diagnostic bundle retained at {diagnostic_paths[0]}")
    return result


def main(argv: Sequence[str] | None = None) -> int:
    arguments = list(sys.argv[1:] if argv is None else argv)
    try:
        if sys.version_info < (3, 11):  # noqa: UP036 - keep the opt-in entry point's refusal explicit.
            raise GateError("D174 exact supervision requires Python 3.11 or newer")
        if arguments:
            raise GateError("usage: warrant_prebuilt.py")
        return _supervise()
    except (GateError, OSError, UnicodeError, ValueError, KeyError, TypeError) as exc:
        print(f"D174: REFUSED: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
