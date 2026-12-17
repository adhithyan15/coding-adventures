"""Classify a bounded caller-supplied release-state capsule, without I/O.

`create` and `noop` describe local consistency only. They do not authenticate
GitHub metadata, qualify a producer or authorize a write. The expected bytes
are checked by the existing descriptor envelope contract before comparison.
"""

from __future__ import annotations

import hashlib
import json
import re
from typing import Literal

from .lifecycle import ContractError, compact_bytes, parse_json_bytes
from .release_descriptor import validate_release_descriptor


def _require(condition: bool, message: str) -> None:
    if not condition:
        raise ContractError("local release state: " + message)


def _record(value: object, keys: tuple[str, ...]) -> dict:
    _require(type(value) is dict and len(value) == len(keys), "object type/cardinality")
    _require(tuple(value) == keys, "unknown/missing/unordered keys")
    return value


def classify_local_release_state(descriptor_raw: bytes, run_files: dict[str, bytes], state_raw: bytes) -> Literal["create", "noop"]:
    """Admit only the local capsule; no actual server/readiness claim follows."""
    # Reject outer input sizes before parsing, hashing or input-sized copies.
    _require(type(descriptor_raw) is bytes and 0 < len(descriptor_raw) <= 8192, "descriptor bytes/type cap")
    _require(type(state_raw) is bytes and 0 < len(state_raw) <= 8192, "capsule bytes/type cap")
    _require(type(run_files) is dict and len(run_files) == 10, "ten input byte files required")
    state = _record(parse_json_bytes(state_raw, 8192), ("format", "repository", "tag_target", "release"))
    _require(compact_bytes(state) == state_raw, "noncanonical capsule")
    _require(state["format"] == "NN59-release-state-v1", "unknown capsule format")
    _require(state["repository"] == "adhithyan15/coding-adventures", "wrong repository")
    target = state["tag_target"]
    _require(target is None or (type(target) is str and re.fullmatch(r"[0-9a-f]{40}", target) is not None), "invalid tag target")
    validate_release_descriptor(descriptor_raw, run_files)
    # Already validated immutable bytes: this bounded second decode neither
    # widens the descriptor grammar nor applies the capsule's128-string cap.
    descriptor = json.loads(descriptor_raw)
    release = state["release"]
    if release is None:
        _require(target is None, "tag without release is a collision")
        return "create"
    release = _record(release, ("tag_name", "target_commitish", "immutable", "draft", "prerelease", "assets"))
    _require(target == descriptor["source_revision"], "tag/source collision")
    _require(release["tag_name"] == descriptor["tag"], "release tag mismatch")
    _require(release["target_commitish"] == descriptor["source_revision"], "commitish/source mismatch")
    for name, required in (("immutable", True), ("draft", False), ("prerelease", False)):
        _require(type(release[name]) is bool and release[name] is required, "unconfirmed release flags")
    assets = release["assets"]
    _require(type(assets) is list and len(assets) == 11, "exact eleven asset records required")
    expected = {name: (len(raw), "sha256:" + hashlib.sha256(raw).hexdigest()) for name, raw in run_files.items()}
    expected["release-descriptor.json"] = (len(descriptor_raw), "sha256:" + hashlib.sha256(descriptor_raw).hexdigest())
    seen = set()
    for asset in assets:
        asset = _record(asset, ("name", "state", "size", "digest"))
        name = asset["name"]
        _require(type(name) is str and name in expected and name not in seen, "unknown/duplicate asset name")
        seen.add(name)
        _require(asset["state"] == "uploaded", "asset not uploaded")
        _require(type(asset["size"]) is int and asset["size"] == expected[name][0], "asset size mismatch")
        _require(asset["digest"] == expected[name][1], "asset digest mismatch")
    return "noop"
