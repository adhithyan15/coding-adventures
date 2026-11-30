#!/usr/bin/env python3
"""Run the VOS-D174 bitmap evidence suite against Cargo's exact test binary."""
from __future__ import annotations

import ctypes
import hashlib
import json
import math
import os
import pathlib
import queue
import re
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import threading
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
RECEIPT = PACKAGE / "evidence" / ".vos-d174-run-receipt.json"
MANIFEST = PACKAGE / "evidence" / "test-manifest.json"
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
        try:
            item = os.lstat(current)
        except FileNotFoundError:
            raise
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
        if total != metadata.st_size:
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
    present = [candidate for candidate in (modern, legacy) if candidate.exists()]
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
    if cargo_home.exists():
        modern = cargo_home / "config.toml"
        legacy = cargo_home / "config"
        present = [candidate for candidate in (modern, legacy) if candidate.exists()]
        if len(present) > 1:
            raise GateError(f"ambiguous Cargo config files in {cargo_home}")
        if present:
            files.append(present[0])
    ancestors = list(package.parents)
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
    if "CARGO_BUILD_TARGET" in environ:
        raise GateError("CARGO_BUILD_TARGET is set; D174 requires Cargo's native default target")
    for name, value in environ.items():
        upper = name.upper()
        if upper.startswith("CARGO_TARGET_") and upper.endswith("_RUNNER") and value:
            raise GateError(f"unapproved Cargo runner environment override: {name}")
    for name in ("RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"):
        if environ.get(name):
            raise GateError(f"compiler wrapper is not allowed in D174: {name}")
    build = config.get("build", {})
    if not isinstance(build, Mapping):
        raise GateError("Cargo build configuration is not a table")
    if build.get("target") is not None:
        raise GateError("Cargo build.target is set; D174 requires the native default target")
    if any(build.get(key) for key in ("rustc-wrapper", "rustc-workspace-wrapper")):
        raise GateError("Cargo rustc wrapper is not allowed in D174")
    target_tables = config.get("target", {})
    if not isinstance(target_tables, Mapping):
        raise GateError("Cargo target configuration is not a table")
    for selector, values in target_tables.items():
        if isinstance(values, Mapping) and values.get("runner") is not None:
            raise GateError(f"preconfigured Cargo runner is not allowed: target.{selector}.runner")
    for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"):
        value = environ.get(name, "")
        pieces = value.split("\x1f") if name == "CARGO_ENCODED_RUSTFLAGS" else value.split()
        if any(piece == "--target" or piece.startswith("--target=") for piece in pieces):
            raise GateError(f"{name} contains a target override")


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
    if environ.get("CARGO_PROFILE_TEST_DEBUG") is not None:
        raw: Any = environ["CARGO_PROFILE_TEST_DEBUG"]
    elif isinstance(test_config, Mapping) and "debug" in test_config:
        raw = test_config["debug"]
    elif environ.get("CARGO_PROFILE_DEV_DEBUG") is not None:
        raw = environ["CARGO_PROFILE_DEV_DEBUG"]
    elif isinstance(dev_config, Mapping) and "debug" in dev_config:
        raw = dev_config["debug"]
    elif isinstance(test_manifest, Mapping) and "debug" in test_manifest:
        raw = test_manifest["debug"]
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
        if value in {"1", "limited", "line-tables-only"}:
            return "line-tables-only" if value == "line-tables-only" else 1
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
    if any(ch.isspace() for ch in rustc) or "\x00" in rustc:
        raise GateError("RUSTC must name one executable without arguments")
    rustc_path = shutil.which(rustc)
    if rustc_path is None:
        raise GateError("cannot resolve rustc")
    try:
        result = subprocess.run(
            [rustc_path, "-vV"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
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
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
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
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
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
        value = json.loads(raw)
    except (UnicodeDecodeError, json.JSONDecodeError, RecursionError) as exc:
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
    for current, dirs, files in os.walk(src, followlinks=False):
        directory = pathlib.Path(current)
        for name in list(dirs):
            candidate = directory / name
            metadata = _check_path(candidate, expect="dir")
            del metadata
        for name in files:
            entries_seen += 1
            if entries_seen > MAX_INVENTORY_FILES:
                raise GateError("source tree exceeds 4,096 files")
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
        SCRIPT.with_name("adj_stdlib_provenance.py"),
        *config_paths,
    ]
    paths.extend(PACKAGE / "src" / pathlib.Path(name) for name, _data in source_files)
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
    for root in dependency_roots:
        paths.append(root / "Cargo.toml")
        for current, dirs, files in os.walk(root, followlinks=False):
            directory = pathlib.Path(current)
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
        value = json.loads(raw, object_pairs_hook=_unique_json)
    except (json.JSONDecodeError, ValueError) as exc:
        raise GateError(f"invalid runner-ready receipt: {exc}") from exc
    if not isinstance(value, dict):
        raise GateError("runner-ready receipt is not an object")
    return value


def _write_once(path: pathlib.Path, value: Mapping[str, Any]) -> None:
    raw = (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")
    if len(raw) > 64 * 1024:
        raise GateError("private runner handoff exceeds 64 KiB")
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    try:
        with os.fdopen(fd, "wb", closefd=False) as stream:
            stream.write(raw)
            stream.flush()
            os.fsync(stream.fileno())
    finally:
        os.close(fd)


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
    if (
        str(profile.get("opt_level")) != "3"
        or profile.get("debug_assertions") is not True
        or profile.get("overflow_checks") is not True
        or profile.get("test") is not True
        or profile.get("debuginfo") != facts["debug"]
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
        document = json.loads(raw, object_pairs_hook=_unique_json)
    except (UnicodeDecodeError, json.JSONDecodeError, ValueError, RecursionError) as exc:
        raise GateError(f"invalid positive manifest JSON: {exc}") from exc
    if not isinstance(document, dict):
        raise GateError("positive manifest is not an object")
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
) -> None:
    if set(value) != {"argv", "cwd", "environment", "executable", "nonce", "runner_started_monotonic"}:
        raise GateError("Cargo runner ready receipt has unexpected fields")
    if value.get("nonce") != nonce or value.get("executable") != str(executable.absolute()):
        raise GateError("Cargo runner receipt does not match this artifact and nonce")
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
    # Reuse the repository's reviewed suspended-create/Job Object implementation.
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
    process: subprocess.Popen[bytes] | None = None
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
        process = subprocess.Popen(
            list(argv),
            cwd=cwd,
            env=dict(env),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            creationflags=(
                subprocess.CREATE_NEW_PROCESS_GROUP
                | subprocess.CREATE_NO_WINDOW
                | 0x00000004  # CREATE_SUSPENDED: assign to Job before code can run.
            ),
        )
        assert process.stdout is not None and process.stderr is not None
        stdout_stream, stderr_stream = process.stdout, process.stderr
        job.assign(process)
        job.resume(process)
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
                # The direct child may be unassigned (for example, assignment
                # itself failed). The root kill plus a zero Job active count
                # below is the cleanup evidence; a failed tree call alone is
                # not enough to claim either success or failure.
                pass
            # The process is created suspended. If assignment failed it never
            # entered the Job, so TerminateJobObject/CloseHandle alone cannot
            # own or kill it. Popen.kill uses TerminateProcess on Windows and
            # is also the direct-process fallback after any supervision error.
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
    except BaseException as exc:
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


def _supervise() -> int:
    started = time.monotonic()
    deadline = started + RUN_BUDGET
    if sys.platform != "linux" and os.name != "nt":
        raise GateError("D174 exact pilot supports only native Linux and Windows; Darwin uses BUILD fallback")
    if not tomllib:
        raise GateError("D174 requires a Python interpreter with a TOML parser")
    if pathlib.Path.cwd().resolve(strict=True) != PACKAGE.resolve(strict=True):
        raise GateError("run D174 from the vos-sched-fp-bitmap package directory")
    _check_path(PACKAGE, expect="dir")
    env = dict(os.environ)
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
    plan_rows = [line.strip() for line in plan.splitlines() if line.strip() and not line.lstrip().startswith(b"#")]
    if len(plan_rows) != 17 or len(plan_rows) > MAX_PLAN_ROWS:
        raise GateError("approved bitmap sabotage plan must contain exactly 17 rows")

    source_files = _source_files(PACKAGE / "src")
    source_sha = _source_digest(source_files)
    inventory_paths = _inventory_paths(source_files, config_paths)
    before_inventory = _inventory_digest(inventory_paths)
    spec_sha = hashlib.sha256(_read_file(SPEC, 16 * 1024 * 1024)).hexdigest()
    output = PACKAGE / "evidence" / "test-manifest.json"
    try:
        os.lstat(output)
    except FileNotFoundError:
        pass
    else:
        raise GateError("safe clear-evidence must leave test-manifest.json absent before D174")

    try:
        info = _check_path(RECEIPT, expect="file")
        del info
    except FileNotFoundError:
        pass
    else:
        old = _read_file(RECEIPT, 64 * 1024)
        try:
            parsed = json.loads(old, object_pairs_hook=_unique_json)
        except (json.JSONDecodeError, ValueError):
            raise GateError("stale D174 receipt is malformed; refusing to overwrite it")
        if not isinstance(parsed, dict) or parsed.get("kind") != "vos-d174-run-receipt-v1":
            raise GateError("stale D174 receipt has an unknown schema; refusing to remove it")
        RECEIPT.unlink()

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
    runner_config = json.dumps([sys.executable, str(RUNNER.resolve(strict=True))], separators=(",", ":"))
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
        "kind": "vos-d174-run-receipt-v1",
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
    runner_snapshot: dict[str, str] | None = None
    runner_dir = private_dir

    def handle_record(raw_line: bytes) -> None:
        nonlocal record_count, total_json_bytes
        if not raw_line:
            return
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
        )
        metadata["runner_ready"] = ready
        _write_once(private_dir / "permit.json", {"decision": "launch", "nonce": nonce})
        permit_written = True

    def on_cargo_stdout(chunk: bytes) -> None:
        if chunk:
            stream_buffer.extend(chunk)
            if len(stream_buffer) > MAX_JSON_RECORD:
                if b"\n" not in stream_buffer and len(stream_buffer) > MAX_JSON_RECORD:
                    raise GateError("Cargo emitted an overlong JSON record")
            while True:
                try:
                    boundary = stream_buffer.index(0x0A)
                except ValueError:
                    break
                raw_line = bytes(stream_buffer[:boundary])
                del stream_buffer[: boundary + 1]
                handle_record(raw_line)
        maybe_issue_permit()

    try:
        metadata["cargo_started_monotonic"] = time.monotonic()
        code, cargo_out, cargo_err, cargo_error, timed_out, overflow, clean = _run_guarded(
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
            runner_result = json.loads(result_raw, object_pairs_hook=_unique_json)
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
        if (
            runner_result.get("argv") != []
            or runner_result.get("cwd") != str(PACKAGE.resolve(strict=True))
            or runner_result.get("environment") != metadata["runner_ready"].get("environment")
            or runner_result.get("executable") != metadata["artifact"]["executable"]
            or runner_result.get("executable_size") != metadata["artifact"]["size"]
            or runner_result.get("executable_sha256") != metadata["artifact"]["sha256"]
            or not isinstance(runner_result.get("child_started_monotonic"), (int, float))
            or not isinstance(runner_result.get("child_finished_monotonic"), (int, float))
        ):
            raise GateError("Cargo runner result does not match its approved ready receipt")
        if runner_result.get("child_exit") != 0:
            raise GateError("positive warrant_evidence executable did not exit zero")
        tap_path = private_dir / "stdout.tap"
        tap = _read_file(tap_path, 64 * 1024 * 1024)
        tap_hash = hashlib.sha256(tap).hexdigest()
        if runner_result.get("stdout_sha256") != tap_hash or runner_result.get("stdout_bytes") != len(tap):
            raise GateError("positive TAP capture does not match runner receipt")
        stderr_path = private_dir / "stderr.bin"
        stderr_bytes = _read_file(stderr_path, 64 * 1024 * 1024)
        if runner_result.get("stderr_sha256") != hashlib.sha256(stderr_bytes).hexdigest():
            raise GateError("positive stderr capture does not match runner receipt")
        ids = _validate_positive_tap(tap)
        manifest_raw = _read_file(MANIFEST, MAX_MANIFEST_BYTES)
        _manifest, manifest_hash = _validate_manifest(
            manifest_raw,
            ids,
            source_sha=source_sha,
            spec_sha=spec_sha,
        )
        after_inventory = _inventory_digest(inventory_paths)
        if after_inventory != before_inventory:
            raise GateError("source/config inventory changed during positive build")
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
            before_control = _inventory_digest(inventory_paths)
            if before_control != before_inventory:
                raise GateError(f"source/config inventory drift before control {index}")
            size, digest = _path_identity(artifact_paths[0], target_dir)
            if size != metadata["artifact"]["size"] or digest != metadata["artifact"]["sha256"]:
                raise GateError(f"warrant_evidence executable changed before control {index}")
            neg_env = _env_snapshot(os.environ)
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
                control_event = json.loads(control_event_raw, object_pairs_hook=_unique_json)
            except (json.JSONDecodeError, ValueError) as exc:
                raise GateError(f"control {index} has no valid execution timing receipt") from exc
            if (
                not isinstance(control_event, dict)
                or control_event.get("negctl_exit") != 0
                or control_event.get("harness_exit") != 1
                or not isinstance(control_event.get("started_monotonic"), (int, float))
                or not isinstance(control_event.get("finished_monotonic"), (int, float))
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
            if _inventory_digest(inventory_paths) != before_inventory:
                raise GateError(f"source/config inventory drift after control {index}")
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
        receipt_bytes = (json.dumps(metadata, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")
        if len(receipt_bytes) > 64 * 1024:
            raise GateError("D174 run receipt exceeds 64 KiB")
        if not RECEIPT.parent.exists():
            raise GateError("evidence directory disappeared before receipt write")
        _write_once(RECEIPT, metadata)
        print("D174: native harness artifact validated; 73 positive rows and 17 exact controls passed")
        return 0
    finally:
        shutil.rmtree(private_dir, ignore_errors=True)


def _final_check() -> int:
    _check_path(RECEIPT, expect="file")
    raw = _read_file(RECEIPT, 64 * 1024)
    try:
        receipt = json.loads(raw, object_pairs_hook=_unique_json)
    except (json.JSONDecodeError, ValueError) as exc:
        raise GateError(f"D174 final receipt is invalid: {exc}") from exc
    if not isinstance(receipt, dict) or receipt.get("kind") != "vos-d174-run-receipt-v1":
        raise GateError("D174 final receipt has an unknown schema")
    if receipt.get("package") != PACKAGE_NAME or not isinstance(receipt.get("nonce"), str):
        raise GateError("D174 final receipt belongs to a different package/run")
    manifest_now = _read_file(MANIFEST, MAX_MANIFEST_BYTES)
    if hashlib.sha256(manifest_now).hexdigest() != receipt.get("manifest_sha256"):
        raise GateError("positive evidence manifest changed after D174 controls")
    env = dict(os.environ)
    config, config_paths = _cargo_config(PACKAGE, env)
    _reject_target_overrides(config, env)
    source_files = _source_files(PACKAGE / "src")
    inventory_paths = _inventory_paths(source_files, config_paths)
    inventory_now = _inventory_digest(inventory_paths)
    expected_inventory = receipt.get("inventory")
    if not isinstance(expected_inventory, Mapping) or inventory_now != (
        expected_inventory.get("digest"),
        expected_inventory.get("files"),
        expected_inventory.get("bytes"),
    ):
        raise GateError("source/config inventory changed before final CC08")
    argv = [
        shutil.which("cargo") or "cargo",
        "run",
        "-q",
        "--manifest-path",
        str(REPO / "code" / "programs" / "rust" / "vos-link" / "Cargo.toml"),
        "--",
        "check-component",
        ".",
    ]
    deadline = time.monotonic() + RUN_BUDGET
    try:
        code, out, err, error, timed_out, overflow, clean = _run_guarded(
            argv, cwd=PACKAGE, env=env, deadline=deadline, max_bytes=MAX_JSON_BYTES
        )
        if error:
            raise GateError(error)
        if timed_out or overflow or not clean or code != 0:
            raise GateError(f"final check-component failed ({code}): {_capture_text(out)} {_capture_text(err)}")
        current = _read_file(MANIFEST, MAX_MANIFEST_BYTES)
        if hashlib.sha256(current).hexdigest() != receipt.get("manifest_sha256"):
            raise GateError("positive evidence manifest changed during final CC08")
        print(_capture_text(out), end="")
        return 0
    finally:
        RECEIPT.unlink(missing_ok=True)


def main(argv: Sequence[str] | None = None) -> int:
    arguments = list(sys.argv[1:] if argv is None else argv)
    try:
        if sys.version_info < (3, 11):
            raise GateError("D174 exact supervision requires Python 3.11 or newer")
        if arguments == ["--final-check"]:
            return _final_check()
        if arguments:
            raise GateError("usage: warrant_prebuilt.py [--final-check]")
        return _supervise()
    except (GateError, OSError, UnicodeError, ValueError, KeyError, TypeError) as exc:
        print(f"D174: REFUSED: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
