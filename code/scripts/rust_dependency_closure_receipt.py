#!/usr/bin/env python3
"""Create/check a deterministic local Rust simulator dependency-closure receipt."""

from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
import tomllib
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
        for edge, metadata_edge in matched:
            totals[edge["role"]] += 1
            resolved = _resolved_package(
                metadata,
                metadata_edge.get("path"),
                edge["package_name"],
            )
            identity = (resolved["name"], resolved["version"], resolved.get("source"))
            lock_entry = lock_by_identity.get(identity)
            if lock_entry is None:
                raise ReceiptError(
                    f"edge {_edge_label(edge)} resolved to {identity}, missing from Cargo.lock"
                )
            check_lock_identity(resolved, lock_entry)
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
        lock_identity = (metadata_package["name"], metadata_package["version"], metadata_package.get("source"))
        lock_entry = lock_by_identity.get(lock_identity)
        if lock_entry is None:
            raise ReceiptError(f"missing scoped Cargo.lock identity for {expected_name}")
        check_lock_identity(metadata_package, lock_entry)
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


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="compare the committed receipt with current source")
    args = parser.parse_args()
    destination = REPO / RECEIPT_PATH
    try:
        expected = build_receipt(REPO)
        expected_bytes = serialize_receipt(expected)
        if args.check:
            try:
                actual = json.loads(destination.read_text(encoding="utf-8"))
            except (OSError, UnicodeDecodeError, json.JSONDecodeError) as error:
                raise ReceiptError(f"cannot read committed receipt: {error}") from error
            check_receipt_equal(expected, actual)
            return 0
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(expected_bytes)
        return 0
    except ReceiptError as error:
        print(f"Rust dependency receipt: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
