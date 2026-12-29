#!/usr/bin/env python3
"""Create/check a deterministic local Rust simulator dependency-closure receipt."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import secrets
import stat
import subprocess
import sys
import tomllib
from collections.abc import Callable
from pathlib import Path, PurePosixPath
from typing import Any

REPO = Path(__file__).resolve().parents[2]
RUST_ROOT = Path("code/packages/rust")
WORKSPACE_MANIFEST = RUST_ROOT / "Cargo.toml"
LOCK_PATH = RUST_ROOT / "Cargo.lock"
RECEIPT_PATH = Path("code/specs/data/VER31-rust-simulator-closure-receipt.json")
NODES = {
    "arithmetic": Path("code/packages/rust/arithmetic/Cargo.toml"),
    "edsac-gatelevel": Path("code/packages/rust/edsac-gatelevel/Cargo.toml"),
    "edsac-simulator": Path("code/packages/rust/edsac-simulator/Cargo.toml"),
    "logic-gates": Path("code/packages/rust/logic-gates/Cargo.toml"),
    "manchester-baby-gatelevel": Path(
        "code/packages/rust/manchester-baby-gatelevel/Cargo.toml"
    ),
    "manchester-baby-simulator": Path(
        "code/packages/rust/manchester-baby-simulator/Cargo.toml"
    ),
    "transistors": Path("code/packages/rust/transistors/Cargo.toml"),
}
ROOTS = ("edsac-gatelevel", "manchester-baby-gatelevel")
ARTIFACT_SMOKE = "python3 ../../../scripts/rust_package_artifact_smoke.py --manifest-path Cargo.toml"
ROLE_TABLES = (
    ("dependencies", "normal"),
    ("build-dependencies", "build"),
    ("build_dependencies", "build"),
    ("dev-dependencies", "dev"),
    ("dev_dependencies", "dev"),
)


class ReceiptError(ValueError):
    """A source graph or committed receipt is ambiguous or inconsistent."""


def _normal_relative(path: str, label: str) -> str:
    candidate = PurePosixPath(path)
    if candidate.is_absolute() or "\\" in path or "\x00" in path:
        raise ReceiptError(f"{label}: expected a repository-relative POSIX path")
    normalized = candidate.as_posix()
    if normalized in ("", "."):
        raise ReceiptError(f"{label}: empty dependency path")
    return normalized


def _spec_fields(key: str, raw_spec: object, manifest_path: Path, role: str, section: str, target: str | None) -> dict[str, Any]:
    if isinstance(raw_spec, str):
        spec: dict[str, Any] = {"version": raw_spec}
    elif isinstance(raw_spec, dict):
        spec = raw_spec
    else:
        raise ReceiptError(f"{manifest_path}: {role} edge {key} has malformed dependency table")

    package_name = spec.get("package", key)
    if not isinstance(package_name, str) or not package_name:
        raise ReceiptError(f"{manifest_path}: {role} edge {key} has invalid package name")
    path_value = spec.get("path")
    if path_value is not None and not isinstance(path_value, str):
        raise ReceiptError(f"{manifest_path}: {role} edge {key} has invalid path")
    if path_value is not None:
        source_kind = "path"
        sibling_path = _normal_relative(path_value, f"{manifest_path}: {role} edge {key}")
    elif spec.get("git") is not None:
        source_kind = "git"
        sibling_path = None
    elif spec.get("workspace") is True:
        source_kind = "workspace"
        sibling_path = None
    elif spec.get("version") is not None or spec.get("registry") is not None:
        source_kind = "registry"
        sibling_path = None
    else:
        source_kind = "unspecified"
        sibling_path = None

    optional = spec.get("optional", False)
    if type(optional) is not bool:
        raise ReceiptError(f"{manifest_path}: {role} edge {key} optional flag is not boolean")
    requirement_present = "version" in spec
    requirement = spec.get("version")
    if requirement_present and not isinstance(requirement, str):
        raise ReceiptError(f"{manifest_path}: {role} edge {key} version requirement is not a string")
    return {
        "role": role,
        "target": target,
        "dependency_table": section,
        "key": key,
        "rename": key if package_name != key else None,
        "package_name": package_name,
        "source_kind": source_kind,
        "relative_sibling_path": sibling_path,
        "version_requirement": requirement,
        "version_requirement_explicit": requirement_present,
        "optional": optional,
    }


def collect_declared_edges(manifest: dict[str, Any], manifest_path: Path) -> list[dict[str, Any]]:
    """Collect normal, build, and dev edges, including every target table."""
    edges: list[dict[str, Any]] = []

    def collect(table: object, section: str, role: str, target: str | None) -> None:
        if table is None:
            return
        if not isinstance(table, dict):
            raise ReceiptError(f"{manifest_path}: {role} dependency table is malformed")
        for key, raw_spec in table.items():
            if not isinstance(key, str):
                raise ReceiptError(f"{manifest_path}: dependency key is not a string")
            edge = _spec_fields(key, raw_spec, manifest_path, role, section, target)
            edge["manifest_path"] = manifest_path.as_posix()
            edges.append(edge)

    for section, role in ROLE_TABLES:
        collect(manifest.get(section), section, role, None)

    targets = manifest.get("target", {})
    if targets is not None and not isinstance(targets, dict):
        raise ReceiptError(f"{manifest_path}: target table is malformed")
    for target, target_doc in (targets or {}).items():
        if not isinstance(target, str) or not isinstance(target_doc, dict):
            raise ReceiptError(f"{manifest_path}: target table entry is malformed")
        for section, role in ROLE_TABLES:
            collect(target_doc.get(section), section, role, target)
    edges.sort(
        key=lambda edge: (
            edge["role"],
            edge["target"] or "",
            edge["key"],
            edge["package_name"],
        )
    )
    return edges


def _edge_label(edge: dict[str, Any]) -> str:
    prefix = f"target.{edge['target']}." if edge["target"] else ""
    return f"{prefix}{edge['dependency_table']} {edge['key']}"


def check_metadata_edges(
    declared: list[dict[str, Any]],
    metadata_edges: list[dict[str, Any]],
    repo_root: Path,
) -> list[tuple[dict[str, Any], dict[str, Any]]]:
    """Join TOML declarations to cargo metadata without losing edge role."""
    remaining = list(metadata_edges)
    matched: list[tuple[dict[str, Any], dict[str, Any]]] = []
    for edge in declared:
        same_key = [
            item
            for item in remaining
            if (item.get("rename") or item.get("name")) == edge["key"]
        ]
        same_target = [item for item in same_key if item.get("target") == edge["target"]]
        expected_kind = None if edge["role"] == "normal" else edge["role"]
        candidates = [
            item
            for item in same_target
            if item.get("kind") == expected_kind
        ]
        label = _edge_label(edge)
        if not candidates:
            if same_target:
                actual_roles = sorted(str(item.get("kind") or "normal") for item in same_target)
                raise ReceiptError(
                    f"metadata role mismatch for edge {label}: declared {edge['role']}, "
                    f"metadata has {', '.join(actual_roles)}"
                )
            if same_key:
                raise ReceiptError(
                    f"metadata target mismatch for edge {label}: declared {edge['target']!r}"
                )
            raise ReceiptError(f"missing metadata edge {label}")
        if len(candidates) != 1:
            raise ReceiptError(f"metadata has ambiguous edge {label}")
        item = candidates[0]
        if item.get("name") != edge["package_name"]:
            raise ReceiptError(
                f"metadata package mismatch for edge {label}: declared {edge['package_name']}, "
                f"resolved {item.get('name')}"
            )
        if item.get("optional", False) is not edge["optional"]:
            raise ReceiptError(f"metadata optionality mismatch for edge {label}")
        expected_req = edge["version_requirement"] if edge["version_requirement_explicit"] else "*"
        if item.get("req") != expected_req and not (
            edge["version_requirement_explicit"]
            and item.get("req") == f"^{expected_req}"
        ):
            raise ReceiptError(
                f"metadata version requirement mismatch for edge {label}: "
                f"declared {expected_req!r}, metadata has {item.get('req')!r}"
            )
        if edge["source_kind"] == "path":
            source_manifest = repo_root / edge["manifest_path"]
            expected_path = (source_manifest.parent / edge["relative_sibling_path"]).resolve()
            metadata_path = item.get("path")
            if metadata_path is None or Path(metadata_path).resolve() != expected_path:
                raise ReceiptError(
                    f"metadata path mismatch for edge {label}: declared "
                    f"{edge['relative_sibling_path']!r}, metadata resolved {metadata_path!r}"
                )
        elif item.get("path") is not None:
            raise ReceiptError(f"metadata source kind mismatch for edge {label}")
        remaining.remove(item)
        matched.append((edge, item))
    if remaining:
        extra = remaining[0]
        role = extra.get("kind") or "normal"
        key = extra.get("rename") or extra.get("name")
        raise ReceiptError(f"metadata has undeclared {role} edge {key}")
    return matched


def check_lock_identity(metadata_package: dict[str, Any], lock_entry: dict[str, Any]) -> None:
    for field in ("name", "version", "source"):
        if metadata_package.get(field) != lock_entry.get(field):
            raise ReceiptError(
                f"lock identity {metadata_package.get('name')}: {field} mismatch "
                f"(metadata {metadata_package.get(field)!r}, lock {lock_entry.get(field)!r})"
            )


def shipping_edges_from_manifest(manifest_text: str) -> list[str]:
    """Delegate F8 shipping-edge classification to the live gate helper."""
    scripts = str(REPO / "code" / "scripts")
    if scripts not in sys.path:
        sys.path.insert(0, scripts)
    from release_gate import cargo_has_runtime_deps

    return cargo_has_runtime_deps(manifest_text)


def _repo_relative(path: Path, root: Path) -> str:
    try:
        return path.resolve().relative_to(root.resolve()).as_posix()
    except ValueError as error:
        raise ReceiptError(f"path leaves repository: {path}") from error


def _lock_index(lock: dict[str, Any]) -> dict[tuple[str, str, str | None], dict[str, Any]]:
    result = {}
    for entry in lock.get("package", []):
        key = (entry.get("name"), entry.get("version"), entry.get("source"))
        if key in result:
            raise ReceiptError(f"Cargo.lock has duplicate identity {key}")
        result[key] = entry
    return result


def lock_index(packages: list[dict[str, Any]]) -> dict[tuple[str, str, str | None], dict[str, Any]]:
    """Index lock entries for focused drift controls."""
    return _lock_index({"package": packages})


def _lock_reference_identity(
    reference: str,
    by_identity: dict[tuple[str, str, str | None], dict[str, Any]],
) -> tuple[str, str, str | None]:
    name = reference.split(maxsplit=1)[0] if reference else ""
    candidates = [identity for identity in by_identity if identity[0] == name]
    matched = []
    for identity in candidates:
        candidate_name, version, source = identity
        forms = {candidate_name, f"{candidate_name} {version}"}
        if source is not None:
            forms.add(f"{candidate_name} {version} ({source})")
        if reference in forms:
            matched.append(identity)
    if len(matched) != 1:
        raise ReceiptError(f"Cargo.lock dependency reference {reference!r} is unknown or ambiguous")
    return matched[0]


def _identity_label(identity: tuple[str, str, str | None]) -> str:
    name, version, source = identity
    return f"{name} {version}" + (f" ({source})" if source else "")


def check_parent_lock_edges(
    expected_identities: set[tuple[str, str, str | None]],
    parent_lock_entry: dict[str, Any],
    lock_by_identity: dict[tuple[str, str, str | None], dict[str, Any]],
    parent_name: str,
) -> None:
    """Require Cargo.lock's flattened parent edges to match resolved metadata."""
    references = parent_lock_entry.get("dependencies", [])
    if not isinstance(references, list) or any(not isinstance(item, str) for item in references):
        raise ReceiptError(f"{parent_name}: malformed Cargo.lock direct dependency list")
    actual: set[tuple[str, str, str | None]] = set()
    for reference in references:
        identity = _lock_reference_identity(reference, lock_by_identity)
        if identity in actual:
            raise ReceiptError(
                f"{parent_name}: duplicate Cargo.lock parent edge {_identity_label(identity)}"
            )
        actual.add(identity)
    missing = expected_identities - actual
    extra = actual - expected_identities
    if missing or extra:
        details = []
        if missing:
            details.append("missing " + ", ".join(sorted(_identity_label(item) for item in missing)))
        if extra:
            details.append("extra " + ", ".join(sorted(_identity_label(item) for item in extra)))
        raise ReceiptError(f"{parent_name}: Cargo.lock parent edge mismatch: {'; '.join(details)}")


def _metadata_for_manifest(metadata: dict[str, Any], path: Path) -> dict[str, Any]:
    matches = [
        package
        for package in metadata.get("packages", [])
        if Path(package.get("manifest_path", "")).resolve() == path.resolve()
    ]
    if len(matches) != 1:
        raise ReceiptError(f"cargo metadata has {len(matches)} packages for {path}")
    return matches[0]


def _resolved_package(
    metadata: dict[str, Any], path: str | None, name: str
) -> dict[str, Any]:
    if path is None:
        raise ReceiptError(f"unresolved non-local dependency {name}")
    manifest_path = Path(path) / "Cargo.toml"
    package = _metadata_for_manifest(metadata, manifest_path)
    if package["name"] != name:
        raise ReceiptError(
            f"resolved path package mismatch for {name}: found {package['name']} at {path}"
        )
    return package


def _manifest_document(path: Path) -> tuple[bytes, dict[str, Any]]:
    raw = path.read_bytes()
    try:
        document = tomllib.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        raise ReceiptError(f"{path}: invalid UTF-8/TOML: {error}") from error
    return raw, document


def _check_package_metadata(manifest_doc: dict[str, Any], metadata_package: dict[str, Any], path: Path) -> None:
    package = manifest_doc.get("package")
    if not isinstance(package, dict):
        raise ReceiptError(f"{path}: missing [package]")
    for field in ("name", "version"):
        if package.get(field) != metadata_package.get(field):
            raise ReceiptError(
                f"{path}: cargo metadata {field} differs from Cargo.toml "
                f"({metadata_package.get(field)!r} != {package.get(field)!r})"
            )


def validate_shipping_closure(
    packages: list[dict[str, Any]], roots: list[str] | tuple[str, ...]
) -> tuple[list[str], list[dict[str, str]]]:
    """Check root shipping reachability and account separately for dev-only nodes."""
    by_name = {package["name"]: package for package in packages}
    if len(by_name) != len(packages):
        raise ReceiptError("advertised closure has duplicate package names")
    missing_roots = set(roots) - set(by_name)
    if missing_roots:
        raise ReceiptError("closure roots are not advertised: " + ", ".join(sorted(missing_roots)))

    reached = set(roots)
    pending = list(roots)
    dev_endpoints: dict[tuple[str, str, str], dict[str, str]] = {}
    while pending:
        parent_name = pending.pop()
        for edge in by_name[parent_name].get("edges", []):
            role = edge.get("role")
            target = edge.get("resolved_name")
            if role in ("normal", "build"):
                if not isinstance(target, str) or not target:
                    raise ReceiptError(f"{parent_name}: shipping edge has no resolved package name")
                if target not in by_name:
                    raise ReceiptError(
                        f"undeclared shipping node {target} reached from {parent_name}"
                    )
                if target not in reached:
                    reached.add(target)
                    pending.append(target)
            elif role == "dev":
                version = edge.get("resolved_version")
                manifest_path = edge.get("resolved_manifest_path")
                if not all(isinstance(value, str) and value for value in (target, version, manifest_path)):
                    raise ReceiptError(f"{parent_name}: dev endpoint has incomplete resolved identity")
                dev_endpoints[(target, version, manifest_path)] = {
                    "name": target,
                    "version": version,
                    "manifest_path": manifest_path,
                }

    endpoints = [dev_endpoints[key] for key in sorted(dev_endpoints)]
    dev_audited_nodes = {endpoint["name"] for endpoint in endpoints if endpoint["name"] in by_name}
    unaccounted = set(by_name) - reached - dev_audited_nodes
    if unaccounted:
        raise ReceiptError(
            "audited manifest nodes are neither shipping-reachable nor dev endpoints: "
            + ", ".join(sorted(unaccounted))
        )
    return sorted(reached), endpoints


def build_receipt(root: Path = REPO, metadata: dict[str, Any] | None = None) -> dict[str, Any]:
    root = root.resolve()
    workspace_path = root / WORKSPACE_MANIFEST
    if metadata is None:
        command = [
            "cargo",
            "metadata",
            "--locked",
            "--offline",
            "--no-deps",
            "--format-version",
            "1",
            "--manifest-path",
            str(workspace_path),
        ]
        try:
            result = subprocess.run(
                command,
                cwd=workspace_path.parent,
                check=True,
                capture_output=True,
                text=True,
            )
            metadata = json.loads(result.stdout)
        except (OSError, subprocess.CalledProcessError, json.JSONDecodeError) as error:
            detail = getattr(error, "stderr", None) or str(error)
            raise ReceiptError(f"offline cargo metadata failed: {detail}") from error

    lock_path = root / LOCK_PATH
    try:
        lock = tomllib.loads(lock_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as error:
        raise ReceiptError(f"cannot read scoped Cargo.lock: {error}") from error
    lock_by_identity = _lock_index(lock)
    packages: list[dict[str, Any]] = []
    totals = {"normal": 0, "build": 0, "dev": 0}

    for expected_name, relative_manifest in NODES.items():
        path = root / relative_manifest
        raw, manifest_doc = _manifest_document(path)
        metadata_package = _metadata_for_manifest(metadata, path)
        _check_package_metadata(manifest_doc, metadata_package, relative_manifest)
        declared = collect_declared_edges(manifest_doc, relative_manifest)
        for edge in declared:
            edge["manifest_path"] = relative_manifest.as_posix()
        matched = check_metadata_edges(declared, metadata_package.get("dependencies", []), root)
        if metadata_package["name"] != expected_name:
            raise ReceiptError(
                f"closure node path {relative_manifest} names {metadata_package['name']}, "
                f"expected {expected_name}"
            )
        lock_identity = (
            metadata_package["name"],
            metadata_package["version"],
            metadata_package.get("source"),
        )
        lock_entry = lock_by_identity.get(lock_identity)
        if lock_entry is None:
            raise ReceiptError(f"missing scoped Cargo.lock identity for {expected_name}")
        check_lock_identity(metadata_package, lock_entry)
        resolved_edge_identities: set[tuple[str, str, str | None]] = set()
        for edge, metadata_edge in matched:
            totals[edge["role"]] += 1
            resolved = _resolved_package(
                metadata,
                metadata_edge.get("path"),
                edge["package_name"],
            )
            identity = (resolved["name"], resolved["version"], resolved.get("source"))
            resolved_lock_entry = lock_by_identity.get(identity)
            if resolved_lock_entry is None:
                raise ReceiptError(
                    f"edge {_edge_label(edge)} resolved to {identity}, missing from Cargo.lock"
                )
            check_lock_identity(resolved, resolved_lock_entry)
            resolved_edge_identities.add(identity)
            edge["resolved_name"] = resolved["name"]
            edge["resolved_version"] = resolved["version"]
            edge["resolved_manifest_path"] = _repo_relative(
                Path(resolved["manifest_path"]), root
            )
        edges = []
        for edge in declared:
            edges.append(
                {
                    key: value
                    for key, value in edge.items()
                    if key != "manifest_path"
                }
            )
        check_parent_lock_edges(
            resolved_edge_identities,
            lock_entry,
            lock_by_identity,
            expected_name,
        )
        lock_dependencies = sorted(lock_entry.get("dependencies", []))
        manifest_text = raw.decode("utf-8")
        helper_shipping = shipping_edges_from_manifest(manifest_text)
        declared_shipping = []
        for edge in declared:
            if edge["role"] not in ("normal", "build"):
                continue
            target_prefix = f"target.{edge['target']}." if edge["target"] else ""
            declared_shipping.append(
                f"{target_prefix}{edge['dependency_table']}: {edge['key']}"
            )
        declared_shipping.sort()
        if helper_shipping != declared_shipping:
            raise ReceiptError(
                f"{expected_name}: live F8 helper differs from TOML shipping edges "
                f"({helper_shipping!r} != {declared_shipping!r})"
            )
        packages.append(
            {
                "name": metadata_package["name"],
                "version": metadata_package["version"],
                "manifest_path": relative_manifest.as_posix(),
                "manifest_sha256": hashlib.sha256(raw).hexdigest(),
                "lock_identity": {
                    "name": lock_entry["name"],
                    "version": lock_entry["version"],
                    "source": lock_entry.get("source"),
                    "direct_dependencies": lock_dependencies,
                },
                "edges": edges,
                "f8": {
                    "status": "fail" if helper_shipping else "pass",
                    "shipping_edges": helper_shipping,
                    "helper": "code/scripts/release_gate.py:cargo_has_runtime_deps",
                },
                "f8b": {
                    "status": "not-run",
                    "reason": "this offline receipt does not inspect a real crate archive",
                },
            }
        )

    shipping_nodes, dev_endpoints = validate_shipping_closure(packages, ROOTS)

    smoke_calls = []
    for name in ("manchester-baby-simulator", "edsac-simulator"):
        build_path = root / "code/packages/rust" / name / "BUILD"
        if not build_path.is_file():
            raise ReceiptError(f"{name}: BUILD file is missing")
        lines = build_path.read_text(encoding="utf-8").splitlines()
        if sum(line.strip() == ARTIFACT_SMOKE for line in lines) != 1:
            raise ReceiptError(f"{name}: expected exactly one functional artifact-smoke BUILD call")
        smoke_calls.append(
            {
                "package": name,
                "build_path": _repo_relative(build_path, root),
                "command": ARTIFACT_SMOKE,
            }
        )

    return {
        "format": "rust-simulator-dependency-closure/v1",
        "workspace_manifest": WORKSPACE_MANIFEST.as_posix(),
        "roots": list(ROOTS),
        "packages": packages,
        "shipping_nodes": shipping_nodes,
        "dev_endpoints": dev_endpoints,
        "edge_counts": totals,
        "functional_build_artifact_smoke": smoke_calls,
        "f8_summary": {
            "failed_packages": [item["name"] for item in packages if item["f8"]["status"] == "fail"],
            "passing_packages": [item["name"] for item in packages if item["f8"]["status"] == "pass"],
        },
        "f8b_summary": {
            "status": "not-run",
            "reason": "no actual crate archives were built or supplied to this offline receipt",
        },
    }


def first_receipt_difference(expected: Any, actual: Any, path: str = "receipt") -> str | None:
    if type(expected) is not type(actual):
        return f"{path}: expected JSON type {type(expected).__name__}, found {type(actual).__name__}"
    if isinstance(expected, dict):
        keys = sorted(set(expected) | set(actual))
        for key in keys:
            if key not in actual:
                return f"{path}.{key}: field is missing"
            if key not in expected:
                return f"{path}.{key}: unexpected field"
            difference = first_receipt_difference(expected[key], actual[key], f"{path}.{key}")
            if difference:
                return difference
    elif isinstance(expected, list):
        if len(expected) != len(actual):
            return f"{path}: expected {len(expected)} entries, found {len(actual)}"
        for index, (want, found) in enumerate(zip(expected, actual)):
            difference = first_receipt_difference(want, found, f"{path}[{index}]")
            if difference:
                return difference
    elif expected != actual:
        return f"{path}: expected {expected!r}, found {actual!r}"
    return None


def check_receipt_equal(expected: Any, actual: Any) -> None:
    difference = first_receipt_difference(expected, actual)
    if difference:
        raise ReceiptError(difference)


def serialize_receipt(receipt: dict[str, Any]) -> bytes:
    return (json.dumps(receipt, ensure_ascii=False, indent=2, sort_keys=True) + "\n").encode("utf-8")


def _json_object_without_duplicates(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ReceiptError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def parse_receipt_bytes(raw: bytes) -> Any:
    try:
        return json.loads(raw.decode("utf-8"), object_pairs_hook=_json_object_without_duplicates)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ReceiptError(f"invalid receipt JSON: {error}") from error


def check_canonical_receipt_bytes(raw: bytes, parsed: Any) -> None:
    if raw != serialize_receipt(parsed):
        raise ReceiptError("committed receipt is not canonical JSON bytes")


def safe_receipt_path(root: Path, relative_path: Path = RECEIPT_PATH) -> Path:
    """Resolve the fixed receipt path without accepting symlinks or escapes."""
    root = root.resolve()
    if (
        not relative_path.parts
        or relative_path.is_absolute()
        or any(part in ("", ".", "..") for part in relative_path.parts)
    ):
        raise ReceiptError("receipt path must be a normalized repository-relative path")
    candidate = root / relative_path
    current = root
    for index, part in enumerate(relative_path.parts):
        current = current / part
        try:
            metadata = current.lstat()
        except FileNotFoundError:
            if index != len(relative_path.parts) - 1:
                raise ReceiptError(f"receipt parent path is missing: {current}")
            break
        if stat.S_ISLNK(metadata.st_mode):
            raise ReceiptError(f"receipt path contains symlink: {current}")
        if index != len(relative_path.parts) - 1 and not stat.S_ISDIR(metadata.st_mode):
            raise ReceiptError(f"receipt parent is not a directory: {current}")
        if index == len(relative_path.parts) - 1 and not stat.S_ISREG(metadata.st_mode):
            raise ReceiptError(f"receipt destination is not a regular file: {current}")
        try:
            current.resolve(strict=True).relative_to(root)
        except (OSError, ValueError) as error:
            raise ReceiptError(f"receipt path escapes repository: {current}") from error
    return candidate


def _open_receipt_parent(root: Path, relative_path: Path) -> tuple[int, str]:
    safe_receipt_path(root, relative_path)
    if not hasattr(os, "O_NOFOLLOW") or not hasattr(os, "O_DIRECTORY"):
        raise ReceiptError("receipt I/O requires no-follow directory file descriptors")
    directory_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    current_fd: int | None = None
    try:
        current_fd = os.open(root.resolve(), directory_flags)
        for part in relative_path.parts[:-1]:
            next_fd = os.open(part, directory_flags, dir_fd=current_fd)
            os.close(current_fd)
            current_fd = next_fd
        return current_fd, relative_path.parts[-1]
    except OSError as error:
        if current_fd is not None:
            os.close(current_fd)
        raise ReceiptError(f"cannot open receipt parent safely: {error}") from error


def read_receipt_bytes(root: Path, relative_path: Path = RECEIPT_PATH) -> bytes:
    """Read through no-follow directory descriptors and a no-follow file open."""
    parent_fd, leaf = _open_receipt_parent(root, relative_path)
    try:
        flags = os.O_RDONLY | os.O_NOFOLLOW
        descriptor = os.open(leaf, flags, dir_fd=parent_fd)
        with os.fdopen(descriptor, "rb") as source:
            if not stat.S_ISREG(os.fstat(source.fileno()).st_mode):
                raise ReceiptError("receipt destination is not a regular file")
            return source.read()
    except OSError as error:
        raise ReceiptError(f"cannot read receipt safely: {error}") from error
    finally:
        os.close(parent_fd)


def write_receipt_bytes(
    root: Path,
    raw: bytes,
    relative_path: Path = RECEIPT_PATH,
    *,
    before_replace: Callable[[], None] | None = None,
) -> None:
    """Atomically replace the validated receipt via its opened parent directory."""
    parent_fd, leaf = _open_receipt_parent(root, relative_path)
    temporary_name = f".{leaf}.{secrets.token_hex(8)}.tmp"
    temporary_created = False
    try:
        temporary_flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
        descriptor = os.open(temporary_name, temporary_flags, 0o644, dir_fd=parent_fd)
        temporary_created = True
        with os.fdopen(descriptor, "wb") as output:
            output.write(raw)
            output.flush()
            os.fsync(output.fileno())
        if before_replace is not None:
            before_replace()
        try:
            destination_metadata = os.stat(leaf, dir_fd=parent_fd, follow_symlinks=False)
        except FileNotFoundError:
            destination_metadata = None
        if destination_metadata is not None and not stat.S_ISREG(destination_metadata.st_mode):
            raise ReceiptError("receipt destination changed to a non-regular file")
        os.replace(
            temporary_name,
            leaf,
            src_dir_fd=parent_fd,
            dst_dir_fd=parent_fd,
        )
        temporary_name = ""
        temporary_created = False
        os.fsync(parent_fd)
    except OSError as error:
        raise ReceiptError(f"cannot replace receipt safely: {error}") from error
    finally:
        if temporary_created:
            try:
                os.unlink(temporary_name, dir_fd=parent_fd)
            except FileNotFoundError:
                pass
            except OSError:
                pass
        os.close(parent_fd)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="compare the committed receipt with current source")
    args = parser.parse_args()
    try:
        safe_receipt_path(REPO)
        expected = build_receipt(REPO)
        expected_bytes = serialize_receipt(expected)
        if args.check:
            try:
                actual_bytes = read_receipt_bytes(REPO)
            except OSError as error:
                raise ReceiptError(f"cannot read committed receipt: {error}") from error
            actual = parse_receipt_bytes(actual_bytes)
            check_receipt_equal(expected, actual)
            check_canonical_receipt_bytes(actual_bytes, actual)
            return 0
        write_receipt_bytes(REPO, expected_bytes)
        return 0
    except ReceiptError as error:
        print(f"Rust dependency receipt: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
