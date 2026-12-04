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
import shutil
import sys
import tempfile
import tomllib
import uuid
from pathlib import Path
from typing import Any

from warrant_negctl import run_command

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
_MUTANT_OLD = """            if deadline.expired() {
                self.state.write_flight.abandon_or_discard(flight);
                return Err(BluetoothTransportError::Link);
            }"""
_MUTANT_NEW = """            if deadline.expired() {
                // BVMS58 isolated mutant: leave the timed-out flight waiting.
                return Err(BluetoothTransportError::Link);
            }"""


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
            rows.append({"path": path.relative_to(root).as_posix(), "sha256": _hash_file(path)})
    return rows


def _run(argv: list[str], cwd: Path, timeout: float, env: dict[str, str] | None = None):
    """Invoke the shared bounded process-tree supervisor in a chosen directory."""
    old_cwd = Path.cwd()
    old_env = {key: os.environ.get(key) for key in (env or {})}
    try:
        os.chdir(cwd)
        if env:
            os.environ.update(env)
        return run_command(argv, timeout=timeout)
    finally:
        os.chdir(old_cwd)
        for key, value in old_env.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = value


def _checked_run(
    argv: list[str], cwd: Path, timeout: float, env: dict[str, str] | None = None,
    *, label: str | None = None,
):
    code, stdout, stderr, launch_error, timed_out = _run(argv, cwd, timeout, env)
    receipt = {
        "argv": argv,
        "cwd": str(cwd.resolve()),
        "returncode": code,
        "timed_out": timed_out,
        "launch_error": launch_error,
        "stdout": stdout,
        "stderr": stderr,
    }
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


def _host_triple(repo: Path) -> tuple[str, dict[str, Any]]:
    stdout, receipt = _checked_run(["rustc", "-vV"], repo, 20)
    for line in stdout.splitlines():
        if line.startswith("host: "):
            return line.partition(": ")[2], receipt
    raise RuntimeError("rustc -vV did not report a host triple")


def _candidate_status(repo: Path) -> tuple[str, str]:
    stdout, _receipt = _checked_run(
        ["git", "status", "--porcelain", "--untracked-files=all"], repo, 30
    )
    rows = [
        line for line in stdout.splitlines()
        if not line.endswith(".tools/receipts/board-vm-bluetooth-write-controls")
        and ".tools/receipts/board-vm-bluetooth-write-controls/" not in line
    ]
    status = "\n".join(rows) + ("\n" if rows else "")
    return status, _sha256(status.encode())


def _cargo_metadata(
    repo: Path, rust_root: Path, target: str, *, locked: bool = True,
    offline: bool = True, receipt_label: str | None = None,
) -> tuple[dict[str, Any], dict[str, Any]]:
    argv = [
        "cargo", "metadata", "--format-version", "1",
        "--manifest-path", str(rust_root / "Cargo.toml"),
        *( ["--locked"] if locked else [] ),
        *( ["--offline"] if offline else [] ),
        "--filter-platform", target,
        "--features", f"{PACKAGE}/{FEATURE}",
    ]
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


def _verified_cargo_metadata(
    repo: Path, rust_root: Path, target: str, lock_bytes: bytes
) -> tuple[dict[str, Any], dict[str, Any], dict[str, Any], dict[str, Any]]:
    """Warm the selected host resolver cache, then prove the same graph offline."""
    warm_metadata, warm_receipt = _cargo_metadata(
        repo, rust_root, target, locked=True, offline=False, receipt_label="metadata-warm"
    )
    warm_graph = _selected_graph(warm_metadata, target, lock_bytes=lock_bytes)
    warm_receipt = warm_receipt | {
        "selected_graph_sha256": _sha256(_json_bytes(warm_graph)),
    }
    del warm_metadata

    metadata, offline_receipt = _cargo_metadata(
        repo, rust_root, target, locked=True, offline=True, receipt_label="metadata-offline"
    )
    graph = _selected_graph(metadata, target, lock_bytes=lock_bytes)
    if warm_graph != graph:
        raise RuntimeError("offline Cargo metadata graph differs from the locked host cache prime")
    del warm_graph
    return metadata, graph, warm_receipt, offline_receipt


def _selected_graph(
    metadata: dict[str, Any], target: str, *, lock_bytes: bytes | None = None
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
            except ValueError:
                workspace_path = package_root.name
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
            except ValueError:
                source_name = source.name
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


def _local_package_paths(metadata: dict[str, Any], graph: dict[str, Any], rust_root: Path) -> list[Path]:
    local_paths = {
        item["workspace_path"] for item in graph["packages"] if item["workspace_path"] is not None
    }
    paths = []
    for package in metadata["packages"]:
        if package.get("source") is not None:
            continue
        manifest = Path(package["manifest_path"]).resolve()
        package_root = manifest.parent
        try:
            package_root.relative_to(rust_root.resolve())
        except ValueError as error:
            raise RuntimeError(f"local Cargo package escapes Rust workspace: {package_root}") from error
        if package_root.relative_to(rust_root.resolve()).as_posix() in local_paths:
            paths.append(package_root)
    return sorted(set(paths))


def _manifest_support_paths(package_roots: list[Path], rust_root: Path) -> list[Path]:
    """Copy inactive path-dependency manifests Cargo must parse while loading members."""
    seen = {path.resolve() for path in package_roots}
    pending = list(package_roots)
    while pending:
        package_root = pending.pop()
        manifest_path = package_root / "Cargo.toml"
        document = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            _collect_manifest_paths(document.get(section, {}), package_root, rust_root, seen, pending)
        for target in document.get("target", {}).values():
            if not isinstance(target, dict):
                continue
            for section in ("dependencies", "dev-dependencies", "build-dependencies"):
                _collect_manifest_paths(target.get(section, {}), package_root, rust_root, seen, pending)
    return sorted(seen)


def _collect_manifest_paths(
    dependencies: dict[str, Any], package_root: Path, rust_root: Path,
    seen: set[Path], pending: list[Path],
) -> None:
    for dependency in dependencies.values():
        if not isinstance(dependency, dict) or "path" not in dependency:
            continue
        path = (package_root / dependency["path"]).resolve()
        try:
            path.relative_to(rust_root.resolve())
        except ValueError as error:
            raise RuntimeError(f"local path dependency escapes Rust workspace: {path}") from error
        if not (path / "Cargo.toml").is_file():
            raise RuntimeError(f"path dependency has no Cargo.toml: {path}")
        if path not in seen:
            seen.add(path)
            pending.append(path)


def _copy_closure(
    source_root: Path,
    destination: Path,
    package_roots: list[Path],
    rust_root: Path,
    lock_bytes: bytes,
    mutant: bool,
) -> dict[str, Any]:
    """Copy only resolved local package trees and create a minimal workspace."""
    copied = destination / "source"
    copied_rust_root = copied / RUST_ROOT_REL
    copied_rust_root.mkdir(parents=True)
    manifests: dict[str, str] = {}
    for package_root in package_roots:
        relative = package_root.relative_to(rust_root)
        target = copied_rust_root / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(package_root, target, symlinks=False, ignore=shutil.ignore_patterns("target", ".git"))
        manifests[relative.as_posix()] = _hash_tree(target)

    for package_root in package_roots:
        manifest = package_root / "Cargo.toml"
        text = manifest.read_text(encoding="utf-8")
        if "workspace = true" in text:
            raise RuntimeError(f"closure package inherits workspace settings; refusing lossy mini-workspace: {manifest}")

    if PACKAGE not in {path.name for path in package_roots}:
        raise RuntimeError("selected package root is missing from copied Cargo closure")
    member_path = next(path for path in package_roots if path.name == PACKAGE).relative_to(rust_root).as_posix()
    workspace_manifest = (
        '[workspace]\nresolver = "2"\nmembers = [\n'
        + f'    {json.dumps(member_path)},\n'
        + "]\n"
    ).encode()
    (copied_rust_root / "Cargo.toml").write_bytes(workspace_manifest)
    (copied_rust_root / "Cargo.lock").write_bytes(lock_bytes)

    repo_root = source_root
    config_paths = [Path(".cargo/config.toml"), RUST_ROOT_REL / ".cargo/config.toml"]
    copied_configs = {}
    for relative in config_paths:
        source = repo_root / relative
        if source.is_file():
            target = copied / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, target)
            copied_configs[relative.as_posix()] = _hash_file(source)
    for name in ("rust-toolchain", "rust-toolchain.toml"):
        source = repo_root / name
        if source.is_file():
            shutil.copy2(source, copied / name)
            copied_configs[name] = _hash_file(source)

    mutant_path = copied / MUTANT_REL
    original = mutant_path.read_text(encoding="utf-8")
    mutant_receipt = {"path": MUTANT_REL.as_posix(), "before_sha256": _sha256(original.encode()), "changed": False}
    if mutant:
        if original.count(_MUTANT_OLD) != 1:
            raise RuntimeError("waiter-exit mutant anchor must match exactly once")
        changed = original.replace(_MUTANT_OLD, _MUTANT_NEW, 1)
        mutant_path.write_text(changed, encoding="utf-8")
        mutant_receipt.update({"after_sha256": _sha256(changed.encode()), "changed": True})
    else:
        mutant_receipt["after_sha256"] = mutant_receipt["before_sha256"]

    return {
        "source_root": str(copied.resolve()),
        "workspace_manifest_text": workspace_manifest.decode("utf-8"),
        "workspace_manifest_sha256": _sha256(workspace_manifest),
        "original_lock_sha256": _sha256(lock_bytes),
        "package_tree_sha256": manifests,
        "config_sha256": copied_configs,
        "source_manifest": _tree_manifest(copied),
        "mutant": mutant_receipt,
    }


def _cargo_command(copy_source: Path, target_dir: Path, rust_root: Path) -> list[str]:
    return [
        "cargo", "test", "--manifest-path", str(copy_source / RUST_ROOT_REL / "Cargo.toml"),
        "-p", PACKAGE, "--features", FEATURE, "--test", TEST_TARGET,
        "--no-run", "--message-format=json", "--locked", "--offline",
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
        executable.relative_to(target_dir.resolve())
    except ValueError as error:
        raise RuntimeError(f"test executable escaped its owned Cargo target directory: {executable}") from error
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


def _run_control(executable: Path, cwd: Path, run_label: str, mutant: bool) -> dict[str, Any]:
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
        "mutant": mutant,
        "status": "running",
    }
    if receipt_path is not None:
        _write_durable_json(receipt_path, receipt)
    code, stdout, stderr, launch_error, timed_out = _run(
        [str(executable), "--deadline-exit-control"], cwd, RUN_SECONDS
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
) -> dict[str, Any]:
    source = Path(copy_info["source_root"])
    target_dir = temp_root / f"target-{name}"
    target_dir.mkdir()

    metadata, metadata_run = _cargo_metadata(source, source / RUST_ROOT_REL, canonical_graph["target_triple"])
    graph = _selected_graph(metadata, canonical_graph["target_triple"])
    if graph != canonical_graph:
        raise RuntimeError(f"rewired {name} Cargo graph differs from canonical selected graph")
    metadata_path = temp_root / f"metadata-{name}.json"
    metadata_path.write_bytes(_json_bytes(metadata))
    durable_metadata = receipt_dir / f"metadata-{name}.json"
    shutil.copyfile(metadata_path, durable_metadata)
    durable_manifest = receipt_dir / f"source-manifest-{name}.json"
    durable_manifest.write_bytes(_json_bytes(copy_info["source_manifest"]))

    argv = _cargo_command(source, target_dir, source / RUST_ROOT_REL)
    env = {"CARGO_TARGET_DIR": str(target_dir), "CARGO_NET_OFFLINE": "true"}
    stdout, cargo_receipt = _checked_run(argv, source, TIMEOUT_SECONDS, env)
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
        _write_durable_json(
            _ACTIVE_RECEIPT_DIR / f"artifact-{name}.json",
            {
                "package_id": package_id,
                "target": target_info,
                "feature_argument": FEATURE,
                "path": str(executable),
                "sha256_before_execution": binary_hash,
            },
        )
    control = _run_control(executable, source, name, mutant)
    return {
        "name": name,
        "copy": copy_info,
        "target_dir": str(target_dir.resolve()),
        "metadata_sha256": _hash_file(metadata_path),
        "metadata_path": str(durable_metadata.resolve()),
        "source_manifest_path": str(durable_manifest.resolve()),
        "metadata_command": metadata_run,
        "build_command": cargo_receipt,
        "artifact_package_id": package_id,
        "artifact_path": str(executable),
        "artifact_sha256_before_execution": binary_hash,
        "control": control,
    }


def _verify_copy_pair(baseline: dict[str, Any], mutant: dict[str, Any]) -> None:
    """Require byte-identical copied inputs outside the one Rust mutant file."""
    baseline_rows = {row["path"]: row["sha256"] for row in baseline["copy"]["source_manifest"]}
    mutant_rows = {row["path"]: row["sha256"] for row in mutant["copy"]["source_manifest"]}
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
    rust_root = repo / RUST_ROOT_REL
    target, rustc_receipt = _host_triple(repo)
    if not target.endswith("-apple-darwin"):
        raise RuntimeError(f"native gate requires an Apple macOS host triple, got {target}")

    # Pin the canonical resolver inputs and declared checkout-hash set before
    # Cargo warms its host registry cache. The selected source closure is
    # inventoried after offline graph selection, then checked during copying.
    lock_bytes = (rust_root / "Cargo.lock").read_bytes()
    workspace_manifest_hash = _hash_file(rust_root / "Cargo.toml")
    source_file = repo / MUTANT_REL
    source_hash_before = _hash_file(source_file)
    checkout_status_before, checkout_status_sha256_before = _candidate_status(repo)
    checkout_inputs = [
        repo / "code/packages/rust/Cargo.toml",
        repo / "code/packages/rust/Cargo.lock",
        repo / "code/packages/rust/board-vm-bluetooth/BUILD",
        repo / MUTANT_REL,
        repo / "code/scripts/board_vm_bluetooth_write_controls.py",
        repo / "code/scripts/tests/test_board_vm_bluetooth_write_controls.py",
        repo / "code/scripts/warrant_negctl.py",
    ]
    checkout_inputs.extend(
        path for path in (
            repo / ".cargo/config.toml",
            rust_root / ".cargo/config.toml",
            repo / "rust-toolchain",
            repo / "rust-toolchain.toml",
        ) if path.is_file()
    )
    checkout_hashes_before = {path.relative_to(repo).as_posix(): _hash_file(path) for path in checkout_inputs}

    metadata, graph, warm_metadata_receipt, metadata_receipt = _verified_cargo_metadata(
        repo, rust_root, target, lock_bytes
    )
    _write_durable_json(receipt_dir / "metadata-warm-command.json", warm_metadata_receipt)
    _write_durable_json(receipt_dir / "metadata-offline-command.json", metadata_receipt)
    _write_durable_json(
        receipt_dir / "metadata-query-summary.json",
        {
            "warm_command": warm_metadata_receipt,
            "offline_command": metadata_receipt,
            "selected_graph_sha256": _sha256(_json_bytes(graph)),
        },
    )
    package_roots = _local_package_paths(metadata, graph, rust_root)
    if not any(path.name == PACKAGE for path in package_roots):
        raise RuntimeError("selected BLE package is absent from local source closure")
    copied_package_roots = _manifest_support_paths(package_roots, rust_root)
    closure_sources = {str(path): _hash_tree(path) for path in package_roots}
    manifest_support_sources = {
        str(path): _hash_tree(path) for path in copied_package_roots if path not in package_roots
    }
    _write_durable_json(
        receipt_dir / "canonical-source-inputs-before.json",
        {
            "selected_graph": graph,
            "source_closure_tree_sha256": closure_sources,
            "manifest_support_tree_sha256": manifest_support_sources,
            "cargo_workspace_manifest_sha256": workspace_manifest_hash,
            "cargo_lock_sha256": _sha256(lock_bytes),
            "checkout_input_sha256": checkout_hashes_before,
            "checkout_status": checkout_status_before,
            "mutant_source_sha256": source_hash_before,
        },
    )

    receipt_file = receipt_dir / "latest.json"
    canonical_metadata_path = receipt_dir / "metadata-canonical.json"
    canonical_metadata_path.write_bytes(_json_bytes(metadata))
    cargo_version, cargo_version_receipt = _checked_run(["cargo", "--version"], repo, 20)
    baseline_copy = _copy_closure(
        repo, temp_root / "baseline", copied_package_roots, rust_root, lock_bytes, False
    )
    _write_durable_json(
        receipt_dir / "source-manifest-baseline-before-build.json",
        baseline_copy["source_manifest"],
    )
    baseline_source = Path(baseline_copy["source_root"])
    normalized_metadata, lock_normalization = _cargo_metadata(
        baseline_source, baseline_source / RUST_ROOT_REL, target, locked=False, offline=False
    )
    normalized_graph = _selected_graph(normalized_metadata, target)
    if normalized_graph != graph:
        raise RuntimeError("copy lock normalization changed the canonical selected Cargo graph")
    normalized_lock = (baseline_source / RUST_ROOT_REL / "Cargo.lock").read_bytes()
    canonical_registry_pins = _registry_checksums(metadata, lock_bytes)
    normalized_registry_pins = _registry_checksums(normalized_metadata, normalized_lock)
    normalized_lock_receipt = receipt_dir / "normalized-Cargo.lock"
    normalized_lock_receipt.write_bytes(normalized_lock)
    _refresh_copy_manifest(baseline_copy)
    fetch_argv = [
        "cargo", "fetch", "--manifest-path", str(baseline_source / RUST_ROOT_REL / "Cargo.toml"),
        "--locked", "--target", target,
    ]
    _fetch_output, fetch_receipt = _checked_run(fetch_argv, baseline_source, TIMEOUT_SECONDS)
    mutant_copy = _copy_closure(
        repo, temp_root / "mutant", copied_package_roots, rust_root, normalized_lock, True
    )
    _refresh_copy_manifest(mutant_copy)
    _write_durable_json(
        receipt_dir / "source-manifest-mutant-before-build.json",
        mutant_copy["source_manifest"],
    )
    baseline = _run_copy(repo, temp_root, "baseline", baseline_copy, False, graph, receipt_dir)
    mutant = _run_copy(repo, temp_root, "mutant", mutant_copy, True, graph, receipt_dir)
    _verify_copy_pair(baseline, mutant)
    expected_source_trees = closure_sources | manifest_support_sources
    if baseline["copy"]["package_tree_sha256"] != {
        path.relative_to(rust_root).as_posix(): expected_source_trees[str(path)] for path in copied_package_roots
    }:
        raise RuntimeError("baseline source-copy package tree hashes differ from canonical inputs")

    source_hash_after = _hash_file(source_file)
    checkout_status_after, checkout_status_sha256_after = _candidate_status(repo)
    checkout_hashes_after = {path.relative_to(repo).as_posix(): _hash_file(path) for path in checkout_inputs}
    closure_sources_after = {str(path): _hash_tree(path) for path in package_roots}
    manifest_support_after = {
        str(path): _hash_tree(path) for path in copied_package_roots if path not in package_roots
    }
    if (
        source_hash_after != source_hash_before
        or _hash_file(rust_root / "Cargo.toml") != workspace_manifest_hash
        or checkout_hashes_after != checkout_hashes_before
        or closure_sources_after != closure_sources
        or manifest_support_after != manifest_support_sources
        or checkout_status_after != checkout_status_before
    ):
        raise RuntimeError("candidate Cargo/source inputs changed during isolated controls")
    _write_durable_json(
        receipt_dir / "canonical-source-inputs-after.json",
        {
            "source_closure_tree_sha256": closure_sources_after,
            "manifest_support_tree_sha256": manifest_support_after,
            "checkout_input_sha256": checkout_hashes_after,
            "checkout_status": checkout_status_after,
            "mutant_source_sha256": source_hash_after,
        },
    )
    receipt = {
        "schema": "BVMS58-native-waiter-control-v1",
        "status": "PASS",
        "host": {
            "platform": platform.platform(), "target": target,
            "rustc": rustc_receipt, "cargo_version": cargo_version.strip(),
            "cargo_version_command": cargo_version_receipt,
        },
        "cargo_metadata_warm_command": warm_metadata_receipt,
        "cargo_metadata_command": metadata_receipt,
        "lock_normalization_command": lock_normalization,
        "dependency_fetch_command": fetch_receipt,
        "selected_graph": graph,
        "canonical_source_trees": closure_sources,
        "cargo_manifest_support_trees": manifest_support_sources,
        "canonical_lock_sha256": _sha256(lock_bytes),
        "normalized_copy_lock_sha256": baseline["copy"]["normalized_lock_sha256"],
        "canonical_lock_registry_pin_count": len(canonical_registry_pins),
        "canonical_lock_registry_pins_sha256": _sha256(_json_bytes(sorted((list(key), value) for key, value in canonical_registry_pins.items()))),
        "normalized_lock_registry_pin_count": len(normalized_registry_pins),
        "normalized_lock_registry_pins_sha256": _sha256(_json_bytes(sorted((list(key), value) for key, value in normalized_registry_pins.items()))),
        "reachable_registry_package_count": sum(
            "|registry+" in row["identity"] for row in graph["packages"]
        ),
        "reachable_registry_packages": [
            row["identity"] for row in graph["packages"] if "|registry+" in row["identity"]
        ],
        "normalized_copy_lock_path": str(normalized_lock_receipt.resolve()),
        "canonical_workspace_manifest_sha256": workspace_manifest_hash,
        "candidate_checkout_inputs_before": checkout_hashes_before,
        "candidate_checkout_inputs_after": checkout_hashes_after,
        "candidate_checkout_status_before": checkout_status_before,
        "candidate_checkout_status_after": checkout_status_after,
        "candidate_checkout_status_sha256_before": checkout_status_sha256_before,
        "candidate_checkout_status_sha256_after": checkout_status_sha256_after,
        "candidate_mutant_source_sha256_before": source_hash_before,
        "candidate_mutant_source_sha256_after": source_hash_after,
        "runs": [baseline, mutant],
    }
    receipt_file.write_bytes(_json_bytes(receipt))
    return {"receipt": str(receipt_file), "graph_packages": len(graph["packages"]), "target": target}


def run_gate(repo: Path) -> dict[str, Any]:
    """Run one durable attempt; keep command evidence even if a stage fails."""
    global _ACTIVE_RECEIPT_DIR, _COMMAND_SEQUENCE
    attempt = uuid.uuid4().hex
    receipt_dir = repo / ".tools/receipts/board-vm-bluetooth-write-controls" / f"run-{attempt}"
    receipt_dir.mkdir(parents=True, exist_ok=False)
    _ACTIVE_RECEIPT_DIR = receipt_dir
    _COMMAND_SEQUENCE = 0
    initial = {
        "status": "running",
        "attempt": attempt,
        "candidate_head": "unknown",
        "candidate_source_sha256": "unknown",
    }
    try:
        head, _head_receipt = _checked_run(["git", "rev-parse", "HEAD"], repo, 20)
        source_hash = _hash_file(repo / MUTANT_REL)
        initial.update({"candidate_head": head.strip(), "candidate_source_sha256": source_hash})
        _write_durable_json(receipt_dir / "run-state.json", initial)
        with tempfile.TemporaryDirectory(prefix="owned-temp-", dir=receipt_dir) as temporary:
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


def main() -> int:
    if sys.platform != "darwin":
        print("BVMS58_NATIVE_WAITER_CONTROL=SKIP reason=requires_macos_host")
        return 0
    repo = Path(__file__).resolve().parents[2]
    try:
        result = run_gate(repo)
    except (RuntimeError, ValueError, TypeError, KeyError, OSError, shutil.Error) as error:
        print(f"BVMS58_NATIVE_WAITER_CONTROL=FAIL {error}", file=sys.stderr)
        return 1
    print(
        "BVMS58_NATIVE_WAITER_CONTROL=PASS "
        f"target={result['target']} packages={result['graph_packages']} receipt={result['receipt']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
