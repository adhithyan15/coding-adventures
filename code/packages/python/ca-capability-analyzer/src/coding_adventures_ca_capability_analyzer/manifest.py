"""Manifest loader and validator for required_capabilities.json (VER08/Spec 13).

Pure Python with zero external dependencies.
"""

from __future__ import annotations

import json
from collections.abc import Mapping
from pathlib import Path
from types import MappingProxyType
from typing import Any

from coding_adventures_ca_capability_analyzer.taxonomy import (
    DEVICE_CATEGORIES,
    WEB_STORAGE_PREFIX,
    is_valid_pair,
    is_valid_target,
)
from coding_adventures_ca_capability_analyzer.types import (
    ALL_CAPABILITIES,
    CAP_FFI_UNSAFE,
    CAP_FS_READ,
    CAP_FS_WRITE,
    CAP_NET_CLIENT,
    CAP_NET_SERVER,
    CAP_PROCESS_EXEC,
    CAP_RAND_READ,
    CAP_THREAD_SPAWN,
    CAP_TIME_READ,
    Manifest,
)

MAX_MANIFEST_SIZE_BYTES = 1024 * 1024
MAX_MANIFEST_ITEMS = 4096
MAX_CAP_TOKEN_LEN = 128

_STRING_SYNONYMS: Mapping[str, str] = MappingProxyType({
    "time:clock": CAP_TIME_READ,
    "random:entropy": CAP_RAND_READ,
    "process:spawn": CAP_PROCESS_EXEC,
    "net:socket": CAP_NET_CLIENT,
})

# Object pairs the analyzer reports under a coarser capability name.
_OBJECT_SYNONYMS: Mapping[str, str] = MappingProxyType({
    "fs:read": CAP_FS_READ,
    "fs:list": CAP_FS_READ,
    "fs:write": CAP_FS_WRITE,
    "fs:create": CAP_FS_WRITE,
    "fs:delete": CAP_FS_WRITE,
    "net:connect": CAP_NET_CLIENT,
    "net:dns": CAP_NET_CLIENT,
    "net:listen": CAP_NET_SERVER,
    "proc:exec": CAP_PROCESS_EXEC,
    "proc:fork": CAP_PROCESS_EXEC,
    "proc:signal": CAP_PROCESS_EXEC,
    "ffi:call": CAP_FFI_UNSAFE,
    "ffi:load": CAP_FFI_UNSAFE,
    "thread:spawn": CAP_THREAD_SPAWN,
    "thread:message": CAP_THREAD_SPAWN,
})


def _reject_duplicate_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    """JSON object_pairs_hook that rejects duplicate keys (CWE-20)."""
    out: dict[str, Any] = {}
    for key, value in pairs:
        if key in out:
            raise ValueError(f"Duplicate JSON key in manifest: {key!r}")
        out[key] = value
    return out


def normalize_capability(raw: Any) -> str:
    """Normalize one manifest entry into its canonical capability.

    Fails closed: anything outside the closed taxonomy, or a target outside
    its grammar, raises ``ValueError`` so the whole manifest is rejected.
    """
    if isinstance(raw, str):
        return _normalize_string(raw)
    if isinstance(raw, dict):
        return _normalize_object(raw)
    raise ValueError("Capability entry must be a string or an object")


def _check_length(*tokens: str) -> None:
    if any(len(token) > MAX_CAP_TOKEN_LEN for token in tokens):
        raise ValueError(f"Capability exceeds max length ({MAX_CAP_TOKEN_LEN})")


def _check_declaration(category: str, action: str, target: str | None) -> None:
    if not is_valid_pair(category, action):
        raise ValueError(f"Unknown capability {category + ':' + action!r}")
    if target is None and category not in DEVICE_CATEGORIES:
        return
    if not target or not is_valid_target(category, action, target):
        raise ValueError(
            f"Capability {category}:{action} has an invalid target {target!r}"
        )


def _normalize_string(raw: str) -> str:
    """A legacy shorthand, or ``category:action[:target]``."""
    _check_length(raw)
    cleaned = raw.strip()
    legacy = cleaned.removesuffix(":*")
    if legacy.startswith("proc:"):
        legacy = "process:" + legacy.removeprefix("proc:")
    legacy = _STRING_SYNONYMS.get(legacy, legacy)
    if legacy in ALL_CAPABILITIES:
        return legacy

    category, _, rest = cleaned.partition(":")
    action, separator, target = rest.partition(":")
    _check_declaration(category, action, target if separator else None)
    # Device pairs are covered per pair (Spec 13). Everything else, browser
    # storage included, keeps the exact string and so covers nothing wider.
    if category in DEVICE_CATEGORIES:
        return f"{category}:{action}"
    return cleaned


def _normalize_object(raw: dict[str, Any]) -> str:
    category = raw.get("category")
    action = raw.get("action")
    if not isinstance(category, str) or not isinstance(action, str):
        raise ValueError("Capability category and action must be strings")
    _check_length(category, action)
    target = raw.get("target")
    if "target" in raw and not isinstance(target, str):
        raise ValueError(f"Capability {category}:{action} target must be a string")
    _check_declaration(category, action, target)

    # Browser storage is not the filesystem, so it never becomes fs:read.
    if category == "fs" and target and target.startswith(WEB_STORAGE_PREFIX):
        return f"fs:{action}:{target}"
    pair = f"{category}:{action}"
    return _OBJECT_SYNONYMS.get(pair, pair)


def load_manifest(
    manifest_path: Path | str, expected_root: Path | None = None
) -> Manifest:
    """Load and parse required_capabilities.json with fail-closed semantics."""
    p = Path(manifest_path)
    if p.is_symlink():
        raise ValueError(f"Manifest cannot be a symlink: {manifest_path}")
    if not p.is_file():
        # Absence means pure computation (default deny)
        return Manifest(
            package="",
            version=1,
            capabilities=frozenset(),
            justification="Pure computation baseline (default deny)",
            is_explicit=False,
        )

    resolved = p.resolve(strict=True)
    if expected_root is not None and not resolved.is_relative_to(
        expected_root.resolve(strict=True)
    ):
        msg = f"Manifest path '{manifest_path}' escapes expected root '{expected_root}'"
        raise ValueError(msg)

    size = resolved.stat().st_size
    if size > MAX_MANIFEST_SIZE_BYTES:
        raise ValueError(
            f"Manifest size ({size} bytes) exceeds limit ({MAX_MANIFEST_SIZE_BYTES})"
        )

    with resolved.open("r", encoding="utf-8") as f:
        data = json.load(f, object_pairs_hook=_reject_duplicate_keys)

    if not isinstance(data, dict):
        raise ValueError("Manifest root must be a JSON object")

    raw_version = data.get("version", 1)
    if isinstance(raw_version, bool) or not isinstance(raw_version, int):
        raise ValueError("Manifest 'version' must be an integer")
    if raw_version < 1:
        raise ValueError(f"Manifest 'version' must be >= 1, got {raw_version}")
    version = raw_version

    raw_caps = data.get("capabilities", [])
    if not isinstance(raw_caps, list):
        raise ValueError("Manifest 'capabilities' must be a list")
    if len(raw_caps) > MAX_MANIFEST_ITEMS:
        raise ValueError(
            f"Manifest 'capabilities' exceeds max items ({MAX_MANIFEST_ITEMS})"
        )

    norm_caps: set[str] = set()
    for item in raw_caps:
        norm_caps.add(normalize_capability(item))

    return Manifest(
        package=str(data.get("package", "")),
        version=version,
        capabilities=frozenset(norm_caps),
        justification=str(data.get("justification", "")),
        is_explicit=True,
    )
