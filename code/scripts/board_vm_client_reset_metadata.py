"""Pure validation for the canonical board-vm-client RESET metadata projection."""
from __future__ import annotations

import hashlib
import json
import re
from pathlib import PurePosixPath
from typing import Any

# The live RESET closure: the root crate and every local crate it reaches,
# dev-dependencies included. Exact on purpose; a new crate needs a reviewed pin.
CLOSURE_SIZE = 11
IDENTITY_KEYS = frozenset({"path", "mode", "git_blob_oid", "sha256", "bytes"})
PROJECTION_KEYS = frozenset({
    "root_package", "root_version", "resolver", "workspace_manifest_sha256",
    "lockfile_sha256", "cargo_config_path", "cargo_config_sha256", "packages", "edges",
})
PACKAGE_KEYS = frozenset({"name", "version", "manifest_sha256", "features"})
EDGE_KEYS = frozenset({
    "from", "to", "kind", "target", "alias", "version_requirement", "features",
    "default_features", "optional",
})
_SHA1 = re.compile(r"[0-9a-f]{40}\Z")
_SHA256 = re.compile(r"[0-9a-f]{64}\Z")


def _require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def _digest(value: Any, pattern: re.Pattern[str], field: str) -> None:
    _require(isinstance(value, str) and pattern.fullmatch(value) is not None, f"invalid {field}")


def _path(value: Any) -> None:
    _require(isinstance(value, str) and value != "" and "\\" not in value, "invalid repository path")
    path = PurePosixPath(value)
    _require(not path.is_absolute() and all(part not in {"", ".", ".."} for part in value.split("/")), "invalid repository path")
    _require(path.as_posix() == value, "noncanonical repository path")


def file_identity(path: str, mode: str, content: bytes) -> dict[str, Any]:
    """Return the closed identity record for committed bytes and Git mode."""
    _path(path)
    _require(mode in {"100644", "100755"}, "unsupported Git blob mode")
    _require(isinstance(content, bytes), "content must be bytes")
    header = b"blob " + str(len(content)).encode("ascii") + b"\0"
    return {
        "path": path,
        "mode": mode,
        "git_blob_oid": hashlib.sha1(header + content).hexdigest(),
        "sha256": hashlib.sha256(content).hexdigest(),
        "bytes": len(content),
    }


def validate_file_identity(record: Any, *, expected_path: str, expected_mode: str, content: bytes) -> dict[str, Any]:
    """Reject any stale or substituted field and return a defensive copy."""
    _require(isinstance(record, dict) and set(record) == IDENTITY_KEYS, "file identity keys differ")
    _require(type(record["bytes"]) is int and record["bytes"] >= 0, "invalid file byte count")
    _path(expected_path)
    _require(record["path"] == expected_path, "file identity path differs")
    _require(record["mode"] == expected_mode, "file identity mode differs")
    _digest(record["git_blob_oid"], _SHA1, "Git blob OID")
    _digest(record["sha256"], _SHA256, "SHA-256")
    expected = file_identity(expected_path, expected_mode, content)
    _require(record == expected, "file identity postimage differs")
    return dict(record)


def _string(value: Any, field: str, *, empty: bool = False) -> None:
    _require(isinstance(value, str) and (empty or bool(value)), f"invalid {field}")


def build_projection(*, root_package: str, root_version: str, resolver: str,
                      workspace_manifest_sha256: str, lockfile_sha256: str,
                      cargo_config_path: str, cargo_config_sha256: str,
                      packages: list[dict[str, Any]], edges: list[dict[str, Any]],
                      expected_packages: list[tuple[str, str]],
                      expected_manifest_sha256: dict[str, str],
                      expected_cargo_config_path: str) -> dict[str, Any]:
    """Validate and return the controller's existing projection shape."""
    projection = {
        "root_package": root_package,
        "root_version": root_version,
        "resolver": resolver,
        "workspace_manifest_sha256": workspace_manifest_sha256,
        "lockfile_sha256": lockfile_sha256,
        "cargo_config_path": cargo_config_path,
        "cargo_config_sha256": cargo_config_sha256,
        "packages": packages,
        "edges": edges,
    }
    validate_projection(
        projection, expected_packages=expected_packages,
        expected_manifest_sha256=expected_manifest_sha256,
        expected_root_version=root_version,
        expected_cargo_config_path=expected_cargo_config_path,
    )
    return projection


def validate_projection(projection: Any, *, expected_packages: list[tuple[str, str]],
                        expected_manifest_sha256: dict[str, str], expected_root_version: str,
                        expected_cargo_config_path: str,
                        closure_size: int = CLOSURE_SIZE) -> None:
    _require(isinstance(projection, dict) and set(projection) == PROJECTION_KEYS, "projection keys differ")
    _require(projection["root_package"] == "board-vm-client", "unexpected RESET root package")
    _string(projection["root_version"], "root version")
    _require(projection["root_version"] == expected_root_version, "RESET root version differs")
    _require(isinstance(projection["resolver"], str) and projection["resolver"] in {"1", "2", "3"}, "unsupported workspace resolver")
    for field in ("workspace_manifest_sha256", "lockfile_sha256", "cargo_config_sha256"):
        _digest(projection[field], _SHA256, field)
    _path(projection["cargo_config_path"])
    _require(projection["cargo_config_path"] == expected_cargo_config_path, "Cargo config path differs")
    _require(isinstance(expected_packages, list) and len(expected_packages) == closure_size, "expected RESET closure has the wrong number of packages")
    packages = projection["packages"]
    _require(isinstance(packages, list) and len(packages) == len(expected_packages), "selected package count differs")
    _require(isinstance(expected_manifest_sha256, dict) and set(expected_manifest_sha256) == {name for name, _ in expected_packages}, "expected manifest identities differ")
    actual = []
    for package in packages:
        _require(isinstance(package, dict) and set(package) == PACKAGE_KEYS, "package row keys differ")
        _string(package["name"], "package name")
        _string(package["version"], "package version")
        _digest(package["manifest_sha256"], _SHA256, "manifest SHA-256")
        _require(package["manifest_sha256"] == expected_manifest_sha256.get(package["name"]), "selected manifest postimage differs")
        _require(isinstance(package["features"], list) and package["features"] == [], "selected features differ")
        actual.append((package["name"], package["version"]))
    _require(actual == expected_packages and actual == sorted(actual), "selected package order or identity differs")
    _require(actual[0][0] == "board-vm-client", "selected RESET crate is absent")
    edges = projection["edges"]
    _require(isinstance(edges, list), "edge list is invalid")
    edge_order = []
    for edge in edges:
        _require(isinstance(edge, dict) and set(edge) == EDGE_KEYS, "edge row keys differ")
        for field in ("from", "to", "kind", "alias", "version_requirement"):
            _string(edge[field], field)
        _require(edge["from"] in {name for name, _ in expected_packages}, "edge source is outside selected closure")
        _require(edge["to"] in {name for name, _ in expected_packages}, "edge target is outside selected closure")
        _require(edge["kind"] in {"normal", "dev", "build"}, "invalid dependency kind")
        _require(edge["alias"] == edge["to"], "dependency alias differs from selected target")
        _require(edge["version_requirement"] == "*", "dependency version requirement differs")
        _require(edge["target"] is None, "target-specific dependency is outside RESET policy")
        _require(isinstance(edge["features"], list) and edge["features"] == [], "selected edge features differ")
        _require(type(edge["default_features"]) is bool and edge["default_features"], "default feature policy differs")
        _require(type(edge["optional"]) is bool and not edge["optional"], "optional dependency is outside RESET policy")
        edge_order.append((edge["from"], edge["to"], edge["kind"], edge["target"] or ""))
    _require(edge_order == sorted(edge_order) and len(edge_order) == len(set(edge_order)), "selected edge order or uniqueness differs")


def projection_sha256(projection: dict[str, Any]) -> str:
    """Keep the controller's existing sorted-JSON projection digest algorithm."""
    return hashlib.sha256(json.dumps(projection, sort_keys=True).encode()).hexdigest()
