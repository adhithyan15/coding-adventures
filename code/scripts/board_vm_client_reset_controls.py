#!/usr/bin/env python3
"""Retain independently built source-bound RESET client negative controls."""

from __future__ import annotations

from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tomllib

from warrant_negctl import run_command


SCRIPT_PATH = Path(__file__).resolve()
REPOSITORY_ROOT = next(
    (parent for parent in SCRIPT_PATH.parents if (parent / ".git").exists()),
    None,
)
if REPOSITORY_ROOT is None:
    raise RuntimeError("cannot locate repository root from RESET control script")
CODE_ROOT = REPOSITORY_ROOT / "code"
RUST_SOURCE = CODE_ROOT / "packages/rust"
TOOLS_CANDIDATES = [
    parent / ".coding-adventures-tools"
    for parent in REPOSITORY_ROOT.parents
    if (parent / ".coding-adventures-tools").is_dir()
]
TOOLS_ROOT = TOOLS_CANDIDATES[-1] if TOOLS_CANDIDATES else REPOSITORY_ROOT.parent / ".coding-adventures-tools"
RUSTUP_HOME_PATH = TOOLS_ROOT / "rust/rustup"
RECEIPT_ROOT = Path(
    os.environ.get(
        "BOARD_VM_CLIENT_RESET_RECEIPT_DIR",
        str(TOOLS_ROOT / "receipts/board-vm-client-reset-controls"),
    )
)
LOCAL_CLOSURE = (
    "board-vm-client",
    "board-vm-device",
    "board-vm-host",
    "board-vm-ir",
    "board-vm-loopback",
    "board-vm-protocol",
    "board-vm-runtime",
)
TESTS = (
    "reset_vm_emits_the_literal_empty_request_and_accepts_only_empty_ack",
    "reset_vm_rejects_nonempty_ack_and_uses_next_request_id_after_refusal",
    "reset_vm_keeps_wrong_envelopes_as_typed_refusals",
    "reset_vm_returns_correlated_cleanup_error_and_can_retry",
    "reset_vm_cleans_up_device_runtime_and_reports_retryable_cleanup_failure",
)
MUTANTS = (
    {
        "name": "nonempty_ack_acceptance",
        "test": "reset_vm_rejects_nonempty_ack_and_uses_next_request_id_after_refusal",
        "assertion": "a nonempty RESET_VM ACK must be refused",
        "left": "left: Ok(())",
        "right": "right: Err(Protocol(PayloadLengthMismatch))",
        "anchor": b"if !payload.is_empty() {\n            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));",
        "replacement": b"if payload.is_empty() {\n            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));",
    },
    {
        "name": "correlated_error_success",
        "test": "reset_vm_returns_correlated_cleanup_error_and_can_retry",
        "assertion": "a correlated cleanup ERROR must remain a board error",
        "left": "left: Ok(())",
        "right": 'right: Err(Board(BoardError { code: 7, request_id: 1, program_id: 42, bytecode_offset: 4294967295, message: "close failed" }))',
        "anchor": b"return Err(ClientError::Board(error.into()));",
        "replacement": b"return Ok(&[]);",
    },
)
TOOL_PATHS: dict[str, dict[str, str]] = {}


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def tree_digest(root: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted(p for p in root.rglob("*") if p.is_file()):
        relative = path.relative_to(root).as_posix().encode("utf-8")
        data = path.read_bytes()
        digest.update(len(relative).to_bytes(8, "big"))
        digest.update(relative)
        digest.update(len(data).to_bytes(8, "big"))
        digest.update(data)
    return digest.hexdigest()


def effective_environment(receipt: Path, environment: dict[str, str] | None = None) -> dict[str, str]:
    """Return validated, non-secret, receipt-relative Cargo settings for replay."""
    env = os.environ if environment is None else environment
    result: dict[str, str] = {}
    offline = env.get("CARGO_NET_OFFLINE")
    if offline is not None:
        if offline != "true":
            raise RuntimeError("RESET control commands require CARGO_NET_OFFLINE=true")
        result["CARGO_NET_OFFLINE"] = "true"
    rustup_home = env.get("RUSTUP_HOME")
    if rustup_home is not None:
        if Path(rustup_home).resolve() != RUSTUP_HOME_PATH.resolve():
            raise RuntimeError("RESET control RUSTUP_HOME must use the pinned toolchain directory")
        result["RUSTUP_HOME"] = str(RUSTUP_HOME_PATH)
    for key in ("CARGO_HOME", "CARGO_TARGET_DIR"):
        target = env.get(key)
        if target is None:
            continue
        target_path = Path(target).resolve()
        try:
            relative = target_path.relative_to(receipt.resolve())
        except ValueError as error:
            raise RuntimeError(f"RESET control {key} must be under the retained receipt") from error
        result[key] = relative.as_posix()
    return result


def sanitize_legacy_command_record(record: dict, receipt: Path) -> dict:
    """Drop old ambient environment snapshots without echoing their values."""
    sanitized = dict(record)
    old_environment = sanitized.pop("environment", {})
    sanitized.pop("environment_sha256", None)
    safe_settings = {"CARGO_NET_OFFLINE": "true"} if old_environment.get("CARGO_NET_OFFLINE") == "true" else {}
    sanitized["effective_environment"] = safe_settings
    sanitized["qualification_status"] = "SUPERSEDED_BY_PRIVACY_REMEDIATION"
    sanitized.pop("environment_capture", None)
    return sanitized


def tool_paths_metadata() -> dict[str, dict[str, str]]:
    result = {}
    for name in ("cargo", "rustc"):
        located = shutil.which(name)
        if located is None:
            raise RuntimeError(f"required Rust tool is unavailable: {name}")
        # Preserve the cargo/rustc shim basename: both are rustup symlinks and
        # rustup dispatches according to argv[0].  read_bytes follows it for
        # the executable digest while the recorded path remains runnable.
        path = Path(located)
        result[name] = {"path": str(path), "sha256": sha256(path.read_bytes())}
    return result


def save_result(receipt: Path, name: str, argv: list[str], result: tuple[int, str, str, str | None, bool]) -> dict:
    status, stdout, stderr, launch_error, timed_out = result
    command_dir = receipt / "commands" / name
    command_dir.mkdir(mode=0o700, parents=True, exist_ok=True)
    command_dir.chmod(0o700)
    stdout_bytes = stdout.encode("utf-8", errors="replace")
    stderr_bytes = stderr.encode("utf-8", errors="replace")
    (command_dir / "stdout.bin").write_bytes(stdout_bytes)
    (command_dir / "stderr.bin").write_bytes(stderr_bytes)
    record = {
        "argv": argv,
        "cwd": str(Path.cwd().resolve()),
        "effective_environment": effective_environment(receipt),
        "environment_capture": "strict allowlist: CARGO_NET_OFFLINE, pinned RUSTUP_HOME, and receipt-relative CARGO_HOME/CARGO_TARGET_DIR only",
        "tool_paths": TOOL_PATHS,
        "status": status,
        "timed_out": timed_out,
        "launch_error": launch_error,
        "stdout_sha256": sha256(stdout_bytes),
        "stderr_sha256": sha256(stderr_bytes),
    }
    (command_dir / "command.json").write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")
    return record


def execute(receipt: Path, name: str, argv: list[str], env_updates: dict[str, str] | None = None, timeout: int = 240) -> tuple[dict, str, str]:
    allowed_updates = {"CARGO_NET_OFFLINE", "CARGO_TARGET_DIR"}
    updates = env_updates or {}
    if set(updates) - allowed_updates:
        raise RuntimeError("RESET control command requested an unapproved environment setting")
    keys = allowed_updates | {"CARGO_HOME", "RUSTUP_HOME"}
    previous = {key: os.environ.get(key) for key in keys}
    try:
        for key in keys:
            os.environ.pop(key, None)
        os.environ["CARGO_NET_OFFLINE"] = "true"
        cargo_home = receipt / "cargo-home"
        cargo_home.mkdir(mode=0o700, parents=True, exist_ok=True)
        cargo_home.chmod(0o700)
        os.environ["CARGO_HOME"] = str(cargo_home)
        if not RUSTUP_HOME_PATH.is_dir():
            raise RuntimeError("pinned Rust toolchain directory is unavailable")
        os.environ["RUSTUP_HOME"] = str(RUSTUP_HOME_PATH)
        for key, value in updates.items():
            os.environ[key] = value
        result = run_command(argv, timeout=timeout)
        record = save_result(receipt, name, argv, result)
        return record, result[1], result[2]
    finally:
        for key, value in previous.items():
            if value is None:
                os.environ.pop(key, None)
            else:
                os.environ[key] = value


def package_closure(metadata: dict) -> tuple[list[tuple[str, str]], list[tuple[str, str, str | None]]]:
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    roots = [
        package_id
        for package_id, package in packages.items()
        if package["name"] == "board-vm-client" and package.get("source") is None
    ]
    if len(roots) != 1:
        raise RuntimeError(f"expected one workspace board-vm-client root, found {roots}")
    seen: set[str] = set()
    pending = roots[:]
    while pending:
        package_id = pending.pop()
        if package_id in seen:
            continue
        seen.add(package_id)
        node = nodes.get(package_id)
        if node is None:
            raise RuntimeError(f"resolved dependency node absent for {package_id}")
        pending.extend(dependency["pkg"] for dependency in node["deps"])
    local = sorted(
        (packages[package_id]["name"], packages[package_id]["version"])
        for package_id in seen
        if packages[package_id].get("source") is None
    )
    resolved = sorted(
        (packages[package_id]["name"], packages[package_id]["version"], packages[package_id].get("source"))
        for package_id in seen
    )
    return local, resolved


def _dependency_tables(package_doc: dict) -> list[tuple[str, str | None, dict]]:
    tables: list[tuple[str, str | None, dict]] = []
    for kind, key in (("normal", "dependencies"), ("dev", "dev-dependencies"), ("build", "build-dependencies")):
        for alias, spec in package_doc.get(key, {}).items():
            tables.append((kind, None, {alias: spec}))
    for target, target_tables in package_doc.get("target", {}).items():
        for kind, key in (("normal", "dependencies"), ("dev", "dev-dependencies"), ("build", "build-dependencies")):
            for alias, spec in target_tables.get(key, {}).items():
                tables.append((kind, target, {alias: spec}))
    return tables


def selected_manifest_projection() -> tuple[str, list[tuple[str, str]], list[tuple[str, str, str | None]], list[dict], dict[str, list[str]], dict]:
    """Derive the RESET client's bounded local dependency graph from real manifests and Cargo.lock."""
    workspace_manifest = RUST_SOURCE / "Cargo.toml"
    workspace_doc = tomllib.loads(workspace_manifest.read_text(encoding="utf-8"))
    resolver = workspace_doc["workspace"].get("resolver")
    if resolver not in {"1", "2", "3"}:
        raise RuntimeError("canonical Rust workspace resolver is missing or unsupported")
    lock_bytes = (RUST_SOURCE / "Cargo.lock").read_bytes()
    lock_doc = tomllib.loads(lock_bytes.decode("utf-8"))
    lock_entries: dict[tuple[str, str, str | None], dict] = {}
    for package in lock_doc.get("package", []):
        identity = (package["name"], package["version"], package.get("source"))
        if identity in lock_entries:
            raise RuntimeError("canonical Cargo.lock contains a duplicate package identity")
        lock_entries[identity] = package

    root_manifest = RUST_SOURCE / "board-vm-client/Cargo.toml"
    root_doc = tomllib.loads(root_manifest.read_text(encoding="utf-8"))
    if root_doc["package"]["name"] != "board-vm-client":
        raise RuntimeError("selected RESET package manifest has an unexpected package identity")
    pending = [root_manifest]
    visited: dict[str, tuple[Path, dict]] = {}
    edges: list[dict] = []
    while pending:
        manifest = pending.pop()
        package_doc = tomllib.loads(manifest.read_text(encoding="utf-8"))
        package_name = package_doc["package"]["name"]
        package_version = package_doc["package"]["version"]
        if package_name in visited:
            previous_manifest, previous_doc = visited[package_name]
            if previous_manifest.resolve() != manifest.resolve() or previous_doc["package"]["version"] != package_version:
                raise RuntimeError("selected path graph has an ambiguous package identity")
            continue
        visited[package_name] = (manifest, package_doc)
        if package_doc.get("features"):
            raise RuntimeError("bounded RESET gate requires selected crates to declare no Cargo features")
        for kind, target, table in _dependency_tables(package_doc):
            alias, spec = next(iter(table.items()))
            if isinstance(spec, str):
                raise RuntimeError("bounded RESET gate encountered an external or workspace-inherited dependency")
            if spec.get("workspace"):
                raise RuntimeError("bounded RESET gate does not admit workspace-inherited dependency declarations")
            relative_path = spec.get("path")
            if not relative_path:
                raise RuntimeError("bounded RESET gate encountered a dependency without a local path")
            dependency_manifest = (manifest.parent / relative_path / "Cargo.toml").resolve()
            try:
                dependency_manifest.relative_to(RUST_SOURCE.resolve())
            except ValueError as error:
                raise RuntimeError("selected path dependency escaped the canonical Rust package tree") from error
            if not dependency_manifest.is_file():
                raise RuntimeError("selected path dependency manifest is missing")
            dependency_doc = tomllib.loads(dependency_manifest.read_text(encoding="utf-8"))
            dependency_name = dependency_doc["package"]["name"]
            dependency_version = dependency_doc["package"]["version"]
            if spec.get("package", alias) != dependency_name:
                raise RuntimeError("path dependency package rename disagrees with its target manifest")
            features = sorted(spec.get("features", []))
            default_features = spec.get("default-features", True)
            optional = spec.get("optional", False)
            if features or not default_features or optional:
                raise RuntimeError("bounded RESET projection does not admit optional or explicitly featured dependencies")
            edges.append({
                "from": package_name,
                "to": dependency_name,
                "kind": kind,
                "target": target,
                "alias": alias,
                "version_requirement": spec.get("version", "*"),
                "features": features,
                "default_features": default_features,
                "optional": optional,
            })
            pending.append(dependency_manifest)

    local = sorted((name, doc["package"]["version"]) for name, (_, doc) in visited.items())
    expected_names = sorted(LOCAL_CLOSURE)
    if [name for name, _ in local] != expected_names:
        raise RuntimeError(f"canonical RESET local closure changed: {local}; expected names {expected_names}")
    resolved = sorted((name, version, None) for name, version in local)
    for name, version in local:
        identity = (name, version, None)
        lock_entry = lock_entries.get(identity)
        if lock_entry is None:
            raise RuntimeError("canonical Cargo.lock is missing a selected local package")
        manifest_targets = sorted(edge["to"] for edge in edges if edge["from"] == name)
        lock_targets = sorted(dependency.split()[0] for dependency in lock_entry.get("dependencies", []))
        if manifest_targets != lock_targets:
            raise RuntimeError(f"canonical lock edges differ from manifests for {name}")
    expected_features = {name: [] for name, _ in local}
    projection = {
        "root_package": root_doc["package"]["name"],
        "root_version": root_doc["package"]["version"],
        "resolver": resolver,
        "workspace_manifest_sha256": sha256(workspace_manifest.read_bytes()),
        "lockfile_sha256": sha256(lock_bytes),
        "packages": [
            {
                "name": name,
                "version": version,
                "manifest_sha256": sha256(visited[name][0].read_bytes()),
                "features": expected_features[name],
            }
            for name, version in local
        ],
        "edges": sorted(edges, key=lambda edge: (edge["from"], edge["to"], edge["kind"], edge["target"] or "")),
    }
    return resolver, local, resolved, projection["edges"], expected_features, projection


def filtered_lockfile(lock_bytes: bytes, resolved_graph: list[tuple[str, str, str | None]]) -> bytes:
    text = lock_bytes.decode("utf-8")
    markers = list(re.finditer(r"(?m)^\[\[package\]\]\s*$", text))
    if not markers:
        raise RuntimeError("canonical Cargo.lock has no package records")
    keep = set(resolved_graph)
    selected: list[str] = []
    for index, marker in enumerate(markers):
        end = markers[index + 1].start() if index + 1 < len(markers) else len(text)
        block = text[marker.start():end].strip() + "\n"
        parsed = tomllib.loads(block)["package"][0]
        identity = (parsed["name"], parsed["version"], parsed.get("source"))
        if identity in keep:
            selected.append(block)
    found = set()
    for block in selected:
        parsed = tomllib.loads(block)["package"][0]
        found.add((parsed["name"], parsed["version"], parsed.get("source")))
    if found != keep:
        raise RuntimeError(f"filtered lock graph differs: found {sorted(found)}, expected {sorted(keep)}")
    header = text[:markers[0].start()].strip()
    return (header + "\n\n" + "\n".join(selected)).encode("utf-8")


def write_reduced_workspace(root: Path, source_variant: str, canonical_resolver: str, canonical_resolved: list[tuple[str, str, str | None]], expected_local: list[tuple[str, str]], expected_edges: list[dict], expected_features: dict[str, list[str]], mutant: dict | None) -> dict:
    rust = root / "code/packages/rust"
    rust.mkdir(parents=True)
    copied_packages = []
    for package_name, version in expected_local:
        source = RUST_SOURCE / package_name
        destination = rust / package_name
        shutil.copytree(source, destination)
        copied_packages.append({"name": package_name, "version": version, "source_tree_sha256": tree_digest(destination)})
    canonical_lock = RUST_SOURCE / "Cargo.lock"
    canonical_lock_bytes = canonical_lock.read_bytes()
    reduced_lock = filtered_lockfile(canonical_lock_bytes, canonical_resolved)
    (rust / "Cargo.lock").write_bytes(reduced_lock)
    members = [name for name, _ in expected_local]
    canonical_manifest_bytes = (RUST_SOURCE / "Cargo.toml").read_bytes()
    workspace_manifest = canonical_manifest_bytes.decode("utf-8")
    member_blocks = list(re.finditer(r"(?ms)^members\s*=\s*\[.*?^\]", workspace_manifest))
    if len(member_blocks) != 1:
        raise RuntimeError(f"expected one canonical workspace members list; found {len(member_blocks)}")
    reduced_members = (
        "members = [\n"
        + "".join(f"    {json.dumps(name)},\n" for name in members)
        + "]"
    )
    match = member_blocks[0]
    workspace_manifest = workspace_manifest[:match.start()] + reduced_members + workspace_manifest[match.end():]
    (rust / "Cargo.toml").write_text(workspace_manifest)
    if mutant is not None:
        subject = rust / "board-vm-client/src/lib.rs"
        source = subject.read_bytes()
        count = source.count(mutant["anchor"])
        if count != 1:
            raise RuntimeError(f"{source_variant}: mutation anchor count {count}, expected 1")
        subject.write_bytes(source.replace(mutant["anchor"], mutant["replacement"], 1))
    return {
        "source_variant": source_variant,
        "rust_root": str(rust),
        "resolver": canonical_resolver,
        "members": members,
        "canonical_resolved_graph": canonical_resolved,
        "canonical_manifest_edges": expected_edges,
        "canonical_package_features": expected_features,
        "canonical_workspace_manifest_sha256": sha256(canonical_manifest_bytes),
        "package_source_trees": copied_packages,
        "canonical_cargo_lock_sha256": sha256(canonical_lock_bytes),
        "reduced_locked_graph_sha256": sha256(reduced_lock),
        "workspace_manifest_sha256": sha256((rust / "Cargo.toml").read_bytes()),
        "workspace_tree_sha256": tree_digest(root / "code"),
        "subject_sha256": sha256((rust / "board-vm-client/src/lib.rs").read_bytes()),
    }


def isolated_metadata(receipt: Path, variant: dict, expected_local: list[tuple[str, str]], expected_resolved: list[tuple[str, str, str | None]], expected_edges: list[dict], expected_features: dict[str, list[str]]) -> None:
    manifest = Path(variant["rust_root"]) / "Cargo.toml"
    argv = [TOOL_PATHS["cargo"]["path"], "metadata", "--locked", "--offline", "--manifest-path", str(manifest), "--format-version", "1"]
    record, stdout, stderr = execute(receipt, variant["source_variant"] + "-metadata", argv, {"CARGO_NET_OFFLINE": "true"})
    if record["status"] != 0:
        raise RuntimeError(f"isolated locked metadata failed for {variant['source_variant']}: {stderr[-4000:]}")
    metadata = json.loads(stdout)
    actual_local, actual_resolved = package_closure(metadata)
    if actual_local != expected_local or actual_resolved != expected_resolved:
        raise RuntimeError(
            f"isolated dependency closure differs for {variant['source_variant']}: "
            f"local={actual_local}, graph={actual_resolved}; expected {expected_local}, {expected_resolved}"
        )
    package_by_id = {package["id"]: package for package in metadata["packages"]}
    node_by_id = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    actual_edges = []
    resolved_edges = []
    actual_features = {}
    for name, version in expected_local:
        package_ids = [
            package_id for package_id, package in package_by_id.items()
            if package["name"] == name and package["version"] == version and package.get("source") is None
        ]
        if len(package_ids) != 1:
            raise RuntimeError(f"isolated metadata package identity is ambiguous for {name}")
        package_id = package_ids[0]
        node = node_by_id[package_id]
        actual_features[name] = sorted(node.get("features", []))
        for dependency in node["deps"]:
            resolved_edges.append({"from": name, "to": package_by_id[dependency["pkg"]]["name"]})
        package = package_by_id[package_id]
        for dependency in package.get("dependencies", []):
            actual_edges.append({
                "from": name,
                "to": dependency["name"],
                "kind": dependency["kind"] or "normal",
                "target": dependency["target"],
                "alias": dependency["rename"] or dependency["name"],
                "version_requirement": dependency["req"],
                "features": sorted(dependency["features"]),
                "default_features": dependency["uses_default_features"],
                "optional": dependency["optional"],
            })
    edge_key = lambda edge: (edge["from"], edge["to"], edge["kind"], edge["target"] or "", edge["alias"])
    expected_sorted = sorted(expected_edges, key=edge_key)
    actual_sorted = sorted(actual_edges, key=edge_key)
    if actual_sorted != expected_sorted:
        raise RuntimeError("isolated metadata dependency declarations differ from the canonical manifests")
    expected_active_edges = sorted((edge["from"], edge["to"]) for edge in expected_edges)
    actual_active_edges = sorted((edge["from"], edge["to"]) for edge in resolved_edges)
    if actual_active_edges != expected_active_edges:
        raise RuntimeError("isolated Cargo resolved edges differ from the selected manifest graph")
    if actual_features != expected_features:
        raise RuntimeError(f"isolated metadata feature selection differs: {actual_features} != {expected_features}")
    variant["isolated_local_closure"] = actual_local
    variant["isolated_resolved_graph"] = actual_resolved
    variant["isolated_metadata_edges"] = actual_edges
    variant["isolated_resolved_edges"] = resolved_edges
    variant["isolated_metadata_features"] = actual_features
    variant["locked_metadata_sha256"] = record["stdout_sha256"]


def rust_test_outcomes(output: str) -> dict[str, str]:
    matches = re.findall(r"^test (tests::[A-Za-z0-9_]+) \.\.\. (ok|FAILED|ignored)$", output, re.MULTILINE)
    outcomes: dict[str, str] = {}
    for test, outcome in matches:
        if test in outcomes:
            raise RuntimeError(f"duplicate libtest outcome for {test}")
        outcomes[test] = outcome
    return outcomes


def compile_binary(receipt: Path, variant: dict, target: Path) -> tuple[Path, dict]:
    if target.exists() and any(target.iterdir()):
        raise RuntimeError(f"target was not initially empty: {target}")
    target.mkdir(parents=True, exist_ok=True)
    manifest = Path(variant["rust_root"]) / "Cargo.toml"
    argv = [
        TOOL_PATHS["cargo"]["path"], "test", "--locked", "--offline", "--manifest-path", str(manifest),
        "--target-dir", str(target), "-p", "board-vm-client", "--lib", "--no-run", "--message-format=json",
    ]
    record, stdout, stderr = execute(
        receipt,
        variant["source_variant"] + "-compile",
        argv,
        {"CARGO_NET_OFFLINE": "true", "CARGO_TARGET_DIR": str(target)},
    )
    if record["status"] != 0 or record["timed_out"] or record["launch_error"]:
        raise RuntimeError(f"isolated locked compile failed for {variant['source_variant']}: {stderr[-10000:]}\n{stdout[-4000:]}")
    artifact_paths = []
    for line in stdout.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if message.get("reason") == "compiler-artifact":
            target_data = message.get("target", {})
            if target_data.get("name") == "board_vm_client" and target_data.get("test") and message.get("executable"):
                artifact_paths.append(Path(message["executable"]))
    if len(artifact_paths) != 1 or not artifact_paths[0].is_file():
        raise RuntimeError(f"expected one Rust test executable, found {artifact_paths}")
    binary = artifact_paths[0]
    variant["source_sha256_preexec"] = sha256((Path(variant["rust_root"]) / "board-vm-client/src/lib.rs").read_bytes())
    variant["binary_path"] = str(binary)
    variant["binary_sha256_preexec"] = sha256(binary.read_bytes())
    variant["target_dir"] = str(target)
    variant["target_initially_empty"] = True
    variant["compile_status"] = record["status"]
    return binary, record


def execute_binary(receipt: Path, variant: dict, binary: Path, mutant: dict | None) -> bool:
    args = ["--nocapture"]
    label = variant["source_variant"] + "-baseline-tests"
    if mutant is not None:
        args = ["--exact", f"tests::{mutant['test']}", "--nocapture"]
        label = variant["source_variant"] + "-mutant-test"
    argv = [str(binary), *args]
    record, stdout, stderr = execute(
        receipt,
        label,
        argv,
        {"CARGO_NET_OFFLINE": "true", "CARGO_TARGET_DIR": variant["target_dir"]},
        timeout=90,
    )
    output = stdout + "\n" + stderr
    outcomes = rust_test_outcomes(output)
    if mutant is None:
        expected = {f"tests::{name}": "ok" for name in TESTS}
        good = (
            record["status"] == 0
            and not record["timed_out"]
            and not record["launch_error"]
            and all(outcomes.get(test) == outcome for test, outcome in expected.items())
            and "test result: ok." in output
        )
    else:
        selected = f"tests::{mutant['test']}"
        good = (
            record["status"] == 101
            and not record["timed_out"]
            and not record["launch_error"]
            and outcomes == {selected: "FAILED"}
            and mutant["assertion"] in output
            and mutant["left"] in output
            and mutant["right"] in output
        )
    variant["execution"] = {
        "command_record": str(receipt / "commands" / label / "command.json"),
        "outcomes": outcomes,
        "expected_assertion": mutant["assertion"] if mutant else None,
        "typed_expected_observed_present": good if mutant else None,
        "qualified": good,
    }
    return good


def main() -> int:
    global TOOL_PATHS
    TOOL_PATHS = tool_paths_metadata()
    invocation_cwd = Path.cwd().resolve()
    timestamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    receipt = RECEIPT_ROOT / f"{timestamp}-{os.getpid()}"
    receipt.mkdir(mode=0o700, parents=True, exist_ok=False)
    receipt.chmod(0o700)
    (receipt / "cargo-home").mkdir(mode=0o700)
    (receipt / "sources").mkdir()
    (receipt / "targets").mkdir()
    receipt_data: dict = {
        "format": "board-vm-client-reset-controls-v2",
        "started_utc": timestamp,
        "controller_sha256": sha256(Path(__file__).read_bytes()),
        "supervisor_sha256": sha256((CODE_ROOT / "scripts/warrant_negctl.py").read_bytes()),
        "tool_paths": TOOL_PATHS,
        "invocation_cwd": str(invocation_cwd),
        "receipt_directory": str(receipt),
        "qualification": False,
        "variants": [],
    }
    (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
    try:
        receipt_data["tool_versions"] = {}
        for tool_name, tool_args in (("cargo", ["--version"]), ("rustc", ["-Vv"])):
            version_record, version_stdout, version_stderr = execute(
                receipt,
                tool_name + "-version",
                [TOOL_PATHS[tool_name]["path"], *tool_args],
                {"CARGO_NET_OFFLINE": "true"},
            )
            if version_record["status"] != 0:
                raise RuntimeError(f"could not record {tool_name} version")
            receipt_data["tool_versions"][tool_name] = version_stdout.strip()
        resolver, expected_local, expected_resolved, expected_edges, expected_features, projection = selected_manifest_projection()
        shutil.copy2(RUST_SOURCE / "Cargo.lock", receipt / "canonical-Cargo.lock")
        shutil.copy2(RUST_SOURCE / "Cargo.toml", receipt / "canonical-Cargo.toml")
        receipt_data["canonical_selected_projection"] = projection
        receipt_data["canonical_selected_projection_sha256"] = sha256(json.dumps(projection, sort_keys=True).encode())
        receipt_data["canonical_resolver"] = resolver
        receipt_data["expected_local_closure"] = expected_local
        receipt_data["expected_resolved_graph"] = expected_resolved
        variants: list[tuple[dict, dict | None]] = []
        variants.append((write_reduced_workspace(receipt / "sources/baseline", "baseline", resolver, expected_resolved, expected_local, expected_edges, expected_features, None), None))
        for mutant in MUTANTS:
            variants.append((write_reduced_workspace(receipt / f"sources/{mutant['name']}", mutant["name"], resolver, expected_resolved, expected_local, expected_edges, expected_features, mutant), mutant))
        overall = True
        for variant, mutant in variants:
            receipt_data["variants"].append(variant)
            (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
            isolated_metadata(receipt, variant, expected_local, expected_resolved, expected_edges, expected_features)
            target = receipt / "targets" / variant["source_variant"]
            binary, compile_record = compile_binary(receipt, variant, target)
            # Compilation must not rewrite source; the copied lockfile and source hashes are retained.
            source_hash_after_compile = sha256((Path(variant["rust_root"]) / "board-vm-client/src/lib.rs").read_bytes())
            if source_hash_after_compile != variant["subject_sha256"]:
                raise RuntimeError(f"source changed during isolated compilation: {variant['source_variant']}")
            passed = execute_binary(receipt, variant, binary, mutant)
            variant["qualified"] = passed
            overall = overall and passed
            (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
        receipt_data["qualification"] = overall
        receipt_data["finished_utc"] = datetime.now(timezone.utc).isoformat()
        (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
        print(f"receipt: {receipt}")
        print(f"qualification: {'PASS' if overall else 'FAIL'}")
        for variant in receipt_data["variants"]:
            print(
                f"{variant['source_variant']}: source={variant.get('source_sha256_preexec', variant['subject_sha256'])} "
                f"binary={variant.get('binary_sha256_preexec', 'not-built')} "
                f"target_initially_empty={variant.get('target_initially_empty', False)} "
                f"qualified={variant.get('qualified', False)}"
            )
        return 0 if overall else 1
    except Exception as error:
        receipt_data["error"] = repr(error)
        receipt_data["finished_utc"] = datetime.now(timezone.utc).isoformat()
        (receipt / "receipt.json").write_text(json.dumps(receipt_data, indent=2, sort_keys=True) + "\n")
        print(f"receipt: {receipt}", file=sys.stderr)
        print(f"reset controls failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
