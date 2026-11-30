#!/usr/bin/env python3
"""Run the VOS-D174 bitmap evidence suite against Cargo's exact test binary."""
from __future__ import annotations

import ctypes
import hashlib
import json
import math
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


def _read_file(path: pathlib.Path, limit: int) -> bytes:
    metadata = _check_path(path, expect="file")
    if metadata.st_size > limit:
        raise GateError(f"file exceeds {limit} bytes: {path}")
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0)
    fd = os.open(path, flags)
    try:
        opened = os.fstat(fd)
        if not os.path.samestat(metadata, opened):
            raise GateError(f"file changed between path inspection and open: {path}")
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
        return b"".join(chunks)
    finally:
        os.close(fd)


def _deep_merge(destination: dict[str, Any], source: Mapping[str, Any]) -> None:
    for key, value in source.items():
        if isinstance(value, Mapping) and isinstance(destination.get(key), dict):
            _deep_merge(destination[key], value)
        elif isinstance(value, Mapping):
            nested: dict[str, Any] = {}
            _deep_merge(nested, value)
            destination[key] = nested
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
    if "CARGO_BUILD_TARGET" in environ:
        raise GateError("CARGO_BUILD_TARGET is set; D174 requires Cargo's native default target")
    for name, value in environ.items():
        upper = name.upper()
        if upper.startswith("CARGO_TARGET_") and upper.endswith("_RUNNER") and value:
            raise GateError(f"unapproved Cargo runner environment override: {name}")
    for name in (
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "CARGO_BUILD_RUSTC",
        "CARGO_BUILD_RUSTC_WRAPPER",
        "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
    ):
        if name in environ:
            raise GateError(f"compiler wrapper is not allowed in D174: {name}")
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
    for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"):
        value = environ.get(name, "")
        pieces = value.split("\x1f") if name == "CARGO_ENCODED_RUSTFLAGS" else value.split()
        if any(piece == "--target" or piece.startswith("--target=") for piece in pieces):
            raise GateError(f"{name} contains a target override")
    for name, value in flag_sources:
        if isinstance(value, str):
            pieces = value.split()
        elif isinstance(value, list) and all(isinstance(piece, str) for piece in value):
            pieces = value
        elif value in (None, []):
            pieces = []
        else:
            raise GateError(f"Cargo {name} is not a string/list of strings")
        if any(piece == "--target" or piece.startswith("--target=") for piece in pieces):
            raise GateError(f"Cargo {name} contains a target override")
    configured_env = config.get("env", {})
    if not isinstance(configured_env, Mapping):
        raise GateError("Cargo env configuration is not a table")
    restricted = {
        "RUSTC",
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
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
        ):
            raise GateError(f"Cargo [env] configuration overrides a D174 toolchain input: {key}")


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


def _host_facts(environ: Mapping[str, str], config: Mapping[str, Any]) -> dict[str, str]:
    build = config.get("build", {})
    configured_rustc = build.get("rustc") if isinstance(build, Mapping) else None
    rustc = environ.get("RUSTC", configured_rustc or "rustc")
    if not isinstance(rustc, str):
        raise GateError("effective Cargo rustc setting is not one executable path")
    if "\x00" in rustc:
        raise GateError("RUSTC path contains a NUL character")
    rustc_path = shutil.which(rustc)
    if rustc_path is None:
        raise GateError("cannot resolve rustc")
    try:
        result = subprocess.run(
            [rustc_path, "-vV"],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=30,
            check=False,
            env=dict(environ),
        )
        cargo = shutil.which("cargo")
        if cargo is None or result.returncode != 0:
            raise GateError("cannot query the active Rust compiler/Cargo")
        cargo_version = subprocess.run(
            [cargo, "--version"],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            timeout=30,
            check=False,
            env=dict(environ),
        )
        if cargo_version.returncode != 0:
            raise GateError("Cargo --version failed")
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise GateError(f"cannot query the active Rust toolchain: {exc}") from exc
    text = result.stdout.decode("utf-8", "strict")
    match = re.search(r"(?m)^host: ([A-Za-z0-9_.-]+)$", text)
    if match is None:
        raise GateError("rustc -vV did not report one host triple")
    host = match.group(1)
    runtime_query = subprocess.run(
        [rustc_path, "--print", "target-libdir", "--target", host],
        stdin=subprocess.DEVNULL,
        capture_output=True,
        timeout=30,
        check=False,
        env=dict(environ),
    )
    if runtime_query.returncode != 0:
        raise GateError("rustc could not report the native target runtime library directory")
    runtime_libdir_text = runtime_query.stdout.decode("utf-8", "strict").strip()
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
    return {
        "cargo": cargo,
        "cargo_version": cargo_version.stdout.decode("utf-8", "replace").strip(),
        "host": host,
        "runtime_libdir": str(runtime_libdir.resolve(strict=True)),
        "rustc": rustc_path,
        "rustc_version": result.stdout.decode("utf-8", "replace").splitlines()[0],
    }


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
    root_meta = _check_path(src, expect="dir")
    del root_meta
    result: list[tuple[str, bytes]] = []
    entries_seen = 0
    byte_count = 0

    def walk_error(error: OSError) -> None:
        raise GateError(f"cannot enumerate source tree {src}: {error}") from error

    for current, dirs, files in os.walk(src, followlinks=False, onerror=walk_error):
        directory = pathlib.Path(current)
        entries_seen += len(dirs) + len(files)
        if entries_seen > MAX_INVENTORY_FILES:
            raise GateError("source tree exceeds 4,096 entries")
        for name in list(dirs):
            candidate = directory / name
            metadata = _check_path(candidate, expect="dir")
            del metadata
        for name in files:
            candidate = directory / name
            _check_path(candidate, expect="file")
            if not name.endswith(".rs"):
                continue
            data = _read_file(candidate, MAX_INVENTORY_BYTES)
            byte_count += len(data)
            if byte_count > MAX_INVENTORY_BYTES:
                raise GateError("source tree exceeds 128 MiB")
            relative = candidate.relative_to(src).as_posix()
            result.append((relative, data))
    result.sort(key=lambda item: item[0].encode("utf-8", "strict"))
    return result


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
    dependency_roots = (
        WORKSPACE / "vos-sched-contract",
        WORKSPACE / "test-bootstrap",
        WORKSPACE / "sha256",
        WORKSPACE / "zeroize",
    )
    entries_seen = 0

    def walk_error(error: OSError) -> None:
        raise GateError(f"cannot enumerate compiled dependency inputs: {error}") from error

    for root in dependency_roots:
        paths.append(root / "Cargo.toml")
        for current, dirs, files in os.walk(root, followlinks=False, onerror=walk_error):
            directory = pathlib.Path(current)
            entries_seen += len(dirs) + len(files)
            if entries_seen > MAX_INVENTORY_FILES:
                raise GateError("compiled dependency inputs exceed 4,096 entries")
            for name in dirs:
                _check_path(directory / name, expect="dir")
            for name in files:
                candidate = directory / name
                if name.endswith(".rs") or name == "build.rs":
                    _check_path(candidate, expect="file")
                    paths.append(candidate)
    paths = list(dict.fromkeys(path.absolute() for path in paths))
    return paths


def _inventory_digest(paths: Sequence[pathlib.Path]) -> tuple[str, int, int]:
    records: list[tuple[bytes, bytes]] = []
    total = 0
    for path in paths:
        data = _read_file(path, MAX_INVENTORY_BYTES)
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
        # Hard-link publication is atomic and fails if the destination already
        # exists. Readers can never observe a visible zero-length/partial file.
        os.link(temporary_path, path)
    finally:
        try:
            temporary_path.unlink()
        except FileNotFoundError:
            pass


def _artifact_event(event: Mapping[str, Any], facts: Mapping[str, Any]) -> pathlib.Path | None:
    if event.get("reason") != "compiler-artifact":
        return None
    target = event.get("target")
    if not isinstance(target, Mapping):
        return None
    if target.get("name") != "warrant_evidence":
        return None
    if target.get("src_path") != str((PACKAGE / "tests" / "warrant_evidence.rs").resolve()):
        raise GateError("Cargo's warrant_evidence artifact has the wrong source path")
    if target.get("kind") != ["test"] or target.get("crate_types") != ["bin"] or target.get("test") is not True:
        raise GateError("Cargo selected the wrong target kind for warrant_evidence")
    if event.get("manifest_path") != str((PACKAGE / "Cargo.toml").resolve()):
        raise GateError("Cargo selected a different package manifest")
    package_id = event.get("package_id")
    expected_id = f"path+{PACKAGE.resolve(strict=True).as_uri()}#{facts['package_version']}"
    if package_id != expected_id:
        observed = package_id[:512] if isinstance(package_id, str) else repr(package_id)
        raise GateError(
            f"Cargo artifact package identity {observed!r} differs from "
            f"the pinned {expected_id!r}"
        )
    profile = event.get("profile")
    if not isinstance(profile, Mapping):
        raise GateError("Cargo artifact profile record is absent")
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
        type(value.get("executable_size")) is not int
        or value.get("executable_size") != artifact_size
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
    _validate_runner_environment(env_snapshot, actual_env, target_dir, runtime_libdir)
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
) -> None:
    """Allow target-local and exact pinned-toolchain loader additions from Cargo."""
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

        # Cargo may prepend its private target/deps directories. The original
        # path entries must remain byte-identical and in order; every extra
        # entry must be a real non-reparse directory under this target tree.
        unmatched: list[str] = []
        cursor = 0
        for item in actual_parts:
            if cursor < len(original_parts) and os.path.normcase(
                os.path.abspath(item)
            ) == os.path.normcase(os.path.abspath(original_parts[cursor])):
                cursor += 1
            else:
                unmatched.append(item)
        if cursor != len(original_parts):
            raise GateError("Cargo changed an approved runner search path")
        for item in unmatched:
            candidate = pathlib.Path(item)
            try:
                _check_path(candidate, expect="dir")
                resolved = candidate.resolve(strict=True)
                target_match = os.path.commonpath(
                    (os.path.normcase(str(target)), os.path.normcase(str(resolved)))
                ) == os.path.normcase(str(target))
                runtime_match = (
                    normalized != "path"
                    and runtime_libdir is not None
                    and resolved == runtime_libdir.resolve(strict=True)
                )
                if not target_match and not runtime_match:
                    raise GateError(
                        f"Cargo added a runner search path outside the target tree and "
                        f"pinned toolchain ({normalized})"
                    )
            except (OSError, ValueError) as exc:
                raise GateError(f"invalid Cargo-added runner search path: {exc}") from exc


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
) -> tuple[int, bytes, bytes, str | None, bool, bool, bool]:
    from warrant_process_linux import run_linux

    return run_linux(argv, cwd=cwd, env=env, deadline=deadline, on_stdout=on_stdout)


def _windows_guard():
    # Keep one private kill-on-close Job for this supervised command tree.
    from adj_stdlib_provenance import _WindowsKillJob

    return _WindowsKillJob()


def _job_active_count(job: Any) -> int:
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
        raise OSError(ctypes.get_last_error(), "QueryInformationJobObject failed")
    return int(record.active_processes)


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
    failure: str | None = None
    stdout_stream = None
    stderr_stream = None
    code = -1
    cleanup_deadline: float | None = None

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
            raise OSError(error, "PeekNamedPipe failed")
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
                break
            progressed = False
            if not stdout_eof:
                block, eof = read_available(stdout_stream)
                stdout_eof = eof
                if block:
                    progressed = True
                    stdout_size += len(block)
                    if stdout_size > max_bytes:
                        overflow = True
                        break
                    stdout_chunks.append(block)
                    if on_stdout is not None:
                        on_stdout(block)
            if not stderr_eof:
                block, eof = read_available(stderr_stream)
                stderr_eof = eof
                if block:
                    progressed = True
                    stderr_size += len(block)
                    if stderr_size > max_bytes:
                        overflow = True
                        break
                    stderr_chunks.append(block)
            if process.poll() is not None:
                active = _job_active_count(job)
                if active != 0:
                    cleanup_complete = False
                    failure = "child process remained in the Windows Job after harness exit"
                    break
                if stdout_eof and stderr_eof:
                    break
            if on_stdout is not None and not progressed:
                on_stdout(b"")
            if not progressed:
                time.sleep(min(0.025, max(0.0, deadline - time.monotonic())))
        if process.poll() is None or timed_out or overflow or failure is not None:
            cleanup_deadline = time.monotonic() + 5.0
            try:
                job.terminate()
            except OSError:
                # Keep direct-root termination as a fallback, but require a
                # zero active Job count before claiming the tree is quiescent.
                pass
            if process.poll() is None:
                try:
                    process.kill()
                except OSError:
                    cleanup_complete = False
        if cleanup_deadline is not None:
            try:
                process.wait(timeout=max(0.0, cleanup_deadline - time.monotonic()))
            except subprocess.TimeoutExpired:
                cleanup_complete = False
                if process.poll() is None:
                    try:
                        process.kill()
                    except OSError:
                        cleanup_complete = False
                    try:
                        process.wait(timeout=max(0.0, cleanup_deadline - time.monotonic()))
                    except subprocess.TimeoutExpired:
                        cleanup_complete = False
            except OSError:
                cleanup_complete = False
            while time.monotonic() < cleanup_deadline:
                try:
                    active = _job_active_count(job)
                except OSError:
                    cleanup_complete = False
                    break
                if active == 0:
                    break
                time.sleep(min(0.025, max(0.0, cleanup_deadline - time.monotonic())))
            try:
                if _job_active_count(job) != 0:
                    cleanup_complete = False
            except OSError:
                cleanup_complete = False
        code = process.returncode if process.returncode is not None else -1
    except BaseException as exc:  # noqa: BLE001 - an interrupt must still terminate the Job tree.
        failure = f"Windows process supervision failed: {exc}"
        if cleanup_deadline is None:
            cleanup_deadline = time.monotonic() + 5.0
        try:
            job.terminate()
        except OSError:
            pass
        if process is not None:
            if process.poll() is None:
                try:
                    process.kill()
                except OSError:
                    cleanup_complete = False
            try:
                process.wait(timeout=max(0.0, cleanup_deadline - time.monotonic()))
            except subprocess.TimeoutExpired:
                cleanup_complete = False
            except OSError:
                cleanup_complete = False
        while time.monotonic() < cleanup_deadline:
            try:
                if _job_active_count(job) == 0:
                    break
            except OSError:
                cleanup_complete = False
                break
            time.sleep(min(0.025, max(0.0, cleanup_deadline - time.monotonic())))
        try:
            if _job_active_count(job) != 0:
                cleanup_complete = False
        except OSError:
            cleanup_complete = False
    finally:
        if process is not None:
            try:
                process.close()
            except OSError:
                cleanup_complete = False
        else:
            for stream in (stdout_stream, stderr_stream):
                if stream is not None:
                    try:
                        stream.close()
                    except OSError:
                        cleanup_complete = False
        try:
            job.close()
        except OSError:
            cleanup_complete = False
    if time.monotonic() > deadline:
        timed_out = True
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
        return _run_linux(argv, cwd=cwd, env=env, deadline=deadline, on_stdout=on_stdout)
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
) -> int:
    env = dict(os.environ)

    def run_guarded(*args: Any, **kwargs: Any):
        result = _run_guarded(*args, **kwargs)
        if not result[6]:
            all_trees_quiescent[0] = False
        return result
    config, config_paths = _cargo_config(PACKAGE, env)
    _reject_target_overrides(config, env)
    package_toml = _parse_toml(PACKAGE / "Cargo.toml")
    target_name, version = _validate_harness_target(package_toml)
    workspace_toml = _parse_toml(WORKSPACE / "Cargo.toml")
    facts = _host_facts(env, config)
    facts["target_name"] = target_name
    facts["package_version"] = version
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

    private_dir = pathlib.Path(tempfile.mkdtemp(prefix="vos-d174-"))
    _check_path(private_dir, expect="dir")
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
    runner_env = _env_snapshot(env)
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
        "target_dir": str(target_dir.resolve(strict=True)),
    }
    stream_buffer = bytearray()
    total_json_bytes = 0
    record_count = 0
    artifact_paths: list[pathlib.Path] = []
    build_success: list[bool] = []
    permit_written = False
    runner_dir = private_dir

    def handle_record(raw_line: bytes) -> None:
        nonlocal record_count, total_json_bytes
        if not raw_line or not raw_line.strip():
            raise GateError("Cargo emitted a blank JSON event record")
        record_count += 1
        total_json_bytes += len(raw_line) + 1
        if record_count > MAX_JSON_RECORDS or total_json_bytes > MAX_JSON_BYTES:
            raise GateError("Cargo JSON exceeds the 64 MiB/65,536-record limit")
        event = _json_object(raw_line)
        executable = _artifact_event(event, facts)
        if executable is not None:
            artifact_paths.append(executable)
            if len(artifact_paths) > 1:
                raise GateError("Cargo emitted duplicate warrant_evidence artifacts")
            size, digest = _path_identity(executable, target_dir)
            metadata["artifact"] = {
                "event": event,
                "executable": str(executable.absolute()),
                "observed_monotonic": time.monotonic(),
                "sha256": digest,
                "size": size,
            }
        if event.get("reason") == "build-finished":
            metadata["build_finished"] += 1
            if metadata["build_finished"] > 1 or event.get("success") is not True:
                raise GateError("Cargo build-finished event is missing success or is duplicated")
            build_success.append(True)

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
                handle_record(raw_line)
                cursor = boundary + 1
            if cursor:
                del stream_buffer[:cursor]
        maybe_issue_permit()

    try:
        metadata["cargo_started_monotonic"] = time.monotonic()
        lease.mark_dirty()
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
            or runner_result.get("executable_size") != metadata["artifact"]["size"]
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
        manifest_raw = _read_file(MANIFEST, MAX_MANIFEST_BYTES)
        _manifest, manifest_hash = _validate_manifest(
            manifest_raw,
            ids,
            source_sha=source_sha,
            spec_sha=spec_sha,
        )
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
            neg_code, neg_out, neg_err, neg_error, neg_timeout, neg_overflow, neg_clean = _run_guarded(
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
            size, digest = _path_identity(artifact_paths[0], target_dir)
            if size != metadata["artifact"]["size"] or digest != metadata["artifact"]["sha256"]:
                raise GateError(f"warrant_evidence executable changed after control {index}")
            verify_current_inputs(f"after control {index}")
            current_manifest = _read_file(MANIFEST, MAX_MANIFEST_BYTES)
            if hashlib.sha256(current_manifest).hexdigest() != manifest_hash:
                raise GateError(f"positive manifest changed during controls (control {index})")
            if time.monotonic() >= control_deadline:
                raise GateError(f"control {index} exceeded its complete 1200-second deadline")
        if time.monotonic() >= deadline:
            raise GateError("the single 90-minute D174 BUILD-line deadline expired")
        metadata["manifest_sha256"] = manifest_hash
        metadata["positive_tap_sha256"] = tap_hash
        metadata["runner_result"] = runner_result
        metadata["completed_at_monotonic"] = time.monotonic()
        _check_manifest_identity(manifest_hash)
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
            _check_manifest_identity(manifest_hash)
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
        _check_manifest_identity(manifest_hash)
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
        _check_manifest_identity(manifest_hash)
        verify_current_inputs("after final CC08")
        print("D174: native harness artifact, 73 positive rows, 17 controls, coverage, and CC08 passed")
        return 0
    finally:
        if all_trees_quiescent[0]:
            shutil.rmtree(private_dir, ignore_errors=True)


def _coverage_floor() -> int:
    document = _parse_toml(PACKAGE / "vos.toml")
    value = document.get("coverage-floor")
    if type(value) is not int or value < 95:
        raise GateError("D174 requires the checked VOS-D070 coverage floor")
    return value


def _check_manifest_identity(expected_sha256: str) -> None:
    current = _read_file(MANIFEST, MAX_MANIFEST_BYTES)
    if hashlib.sha256(current).hexdigest() != expected_sha256:
        raise GateError("positive evidence manifest changed during the D174 lifecycle")


def _supervise() -> int:
    started = time.monotonic()
    deadline = started + RUN_BUDGET
    if sys.platform != "linux" and os.name != "nt":
        raise GateError("D174 exact pilot supports only native Linux and Windows; Darwin uses BUILD fallback")
    if pathlib.Path.cwd().resolve(strict=True) != PACKAGE.resolve(strict=True):
        raise GateError("run D174 from the vos-sched-fp-bitmap package directory")
    _check_path(PACKAGE, expect="dir")
    env = dict(os.environ)
    lease = _PackageLease(REPO, PACKAGE, env, deadline=deadline)
    all_trees_quiescent = [True]
    try:
        return _supervise_locked(deadline, lease, all_trees_quiescent)
    finally:
        try:
            lease.reset_idle(all_trees_quiescent=all_trees_quiescent[0])
        finally:
            lease.close()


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
