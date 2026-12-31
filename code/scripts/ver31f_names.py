"""Check the protected first-party registry map before npm source resolution.

The caller reads bounded blobs from the verified Git trees. The verifier
compares those bytes and uses the caller's manifest reader for mapped paths.
Registry ownership and installed-link evidence belong to separate checks.
"""

from __future__ import annotations

import json
import re
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from typing import Any

MAP_SCHEMA = "first-party-names/v1"
ENTRY_KEYS = frozenset({"lane", "registry", "name", "path", "publisher"})
PACKAGE_PATH = re.compile(
    r"code/packages/(?P<lane>[a-z][a-z0-9-]*)/[A-Za-z0-9][A-Za-z0-9_.-]*"
)
NPM_NAME = re.compile(r"@coding-adventures/[a-z0-9][a-z0-9._-]*")


class FirstPartyMapError(ValueError):
    """A protected name or source claim could not be verified."""


@dataclass(frozen=True)
class FirstPartyName:
    lane: str
    registry: str
    name: str
    path: str
    publisher: str


def _unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    answer: dict[str, Any] = {}
    for key, value in pairs:
        if key in answer:
            raise FirstPartyMapError("duplicate JSON key")
        answer[key] = value
    return answer


def _json_object(raw: bytes, label: str) -> dict[str, Any]:
    try:
        document = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique_object)
    except (ValueError, RecursionError) as error:
        raise FirstPartyMapError(
            f"{label} must be a JSON object with unique keys"
        ) from error
    if not isinstance(document, dict):
        raise FirstPartyMapError(f"{label} must be a JSON object")
    return document


def _map(raw: bytes) -> dict[tuple[str, str], FirstPartyName]:
    document = _json_object(raw, "first-party name map")
    entries = document.get("packages")
    if (
        set(document) != {"schema", "packages"}
        or document["schema"] != MAP_SCHEMA
        or not isinstance(entries, list)
    ):
        raise FirstPartyMapError("first-party name map has the wrong schema")

    by_name: dict[tuple[str, str], FirstPartyName] = {}
    used_paths: set[str] = set()
    npm_spellings: set[str] = set()
    for row in entries:
        if not isinstance(row, dict) or set(row) != ENTRY_KEYS:
            raise FirstPartyMapError("invalid first-party package entry")
        if any(not isinstance(item, str) or not item.strip() for item in row.values()):
            raise FirstPartyMapError(
                "first-party package fields must be nonempty strings"
            )
        entry = FirstPartyName(**row)
        location = PACKAGE_PATH.fullmatch(entry.path)
        if location is None or location["lane"] != entry.lane:
            raise FirstPartyMapError(
                "first-party package path must be in its declared lane"
            )
        key = (entry.registry, entry.name)
        if key in by_name or entry.path in used_paths:
            raise FirstPartyMapError("first-party name and path must map one-to-one")

        if entry.lane == "typescript" or entry.registry == "npm":
            if (
                entry.lane != "typescript"
                or entry.registry != "npm"
                or NPM_NAME.fullmatch(entry.name) is None
            ):
                raise FirstPartyMapError(
                    "npm entries must name scoped TypeScript packages"
                )
            folded = entry.name.casefold().translate(str.maketrans("", "", "-_."))
            if folded in npm_spellings:
                raise FirstPartyMapError("npm names collide after punctuation removal")
            npm_spellings.add(folded)

        by_name[key] = entry
        used_paths.add(entry.path)
    return by_name


def verify_names(
    verified: bytes,
    protected: bytes,
    released: Iterable[bytes],
    read_manifest: Callable[[str], bytes],
) -> dict[str, FirstPartyName]:
    """Return checked npm names after comparing the protected and released maps."""
    if verified != protected:
        raise FirstPartyMapError(
            "verified first-party name map differs from protected main"
        )
    current = _map(verified)
    for historic in released:
        for identity, previous in _map(historic).items():
            if current.get(identity) != previous:
                raise FirstPartyMapError(
                    "a previously released name was removed or remapped"
                )

    npm: dict[str, FirstPartyName] = {}
    for entry in current.values():
        if entry.registry != "npm":
            continue
        manifest = _json_object(
            read_manifest(entry.path + "/package.json"), "mapped package manifest"
        )
        if manifest.get("name") != entry.name:
            raise FirstPartyMapError(
                "npm name differs from its mapped package manifest"
            )
        npm[entry.name] = entry
    return npm


@dataclass(frozen=True)
class LockedNpmEdge:
    section: str
    name: str
    module_path: str
    source_path: str


DEPENDENCY_SECTIONS = (
    "dependencies",
    "devDependencies",
    "optionalDependencies",
    "peerDependencies",
)
LOCAL_NPM_SOURCE = re.compile(r"file:\.\./[a-z0-9][a-z0-9-]*")
NPM_DEPENDENCY_NAME = re.compile(r"(?:@[a-z0-9][a-z0-9._-]*/)?[a-z0-9][a-z0-9._-]*")
NPM_LOCK_VERSION = re.compile(
    r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?"
)


def _npm_table(document: dict[str, Any], section: str) -> dict[str, str]:
    table = document.get(section, {})
    if not isinstance(table, dict) or any(
        NPM_DEPENDENCY_NAME.fullmatch(name) is None
        or not isinstance(value, str)
        or not value
        for name, value in table.items()
    ):
        raise FirstPartyMapError(f"{section} must map package names to npm specifiers")
    return table


def _verify_lock_manifest(manifest: dict[str, Any], record: Any, subject: str) -> None:
    if not isinstance(record, dict):
        raise FirstPartyMapError(f"{subject} has no package lock record")
    if not isinstance(manifest.get("version"), str) or any(
        record.get(key) != manifest.get(key) for key in ("name", "version")
    ):
        raise FirstPartyMapError(
            f"{subject} lock identity differs from the mapped manifest"
        )
    for section in DEPENDENCY_SECTIONS:
        if _npm_table(record, section) != _npm_table(manifest, section):
            raise FirstPartyMapError(
                f"{subject} {section} differs between the lock and source manifest"
            )


def _verify_external_dev_record(name: str, record: Any) -> None:
    # npm v3 omits `name` for ordinary registry entries. The canonical
    # tarball path independently identifies the key even in that case.
    version = record.get("version") if isinstance(record, dict) else None
    if (
        not isinstance(version, str)
        or NPM_LOCK_VERSION.fullmatch(version) is None
        or record.get("link", False) is not False
        or record.get("name", name) != name
    ):
        raise FirstPartyMapError(
            f"{name} devDependency has a missing or mismatched lock identity"
        )
    leaf = name.rsplit("/", 1)[-1]
    expected = f"https://registry.npmjs.org/{name}/-/{leaf}-{version}.tgz"
    if record.get("resolved") != expected:
        raise FirstPartyMapError(
            f"{name} devDependency has a missing or mismatched registry resolution"
        )


def verify_npm_lock(
    package: str,
    names: dict[str, FirstPartyName],
    read_package_file: Callable[[str], bytes],
) -> tuple[LockedNpmEdge, ...]:
    """Check direct first-party source edges and return paths for the build observer."""
    root = names.get(package)
    if root is None:
        raise FirstPartyMapError(
            "the npm package is missing from the protected name map"
        )
    manifest = _json_object(
        read_package_file(root.path + "/package.json"), "source manifest"
    )
    lock = _json_object(
        read_package_file(root.path + "/package-lock.json"), "source lock"
    )
    packages = lock.get("packages")
    if (
        type(lock.get("lockfileVersion")) is not int
        or lock["lockfileVersion"] != 3
        or not isinstance(packages, dict)
    ):
        raise FirstPartyMapError("npm source packages require version 3 lock records")
    if (
        manifest.get("name") != package
        or lock.get("name") != package
        or lock.get("version") != manifest.get("version")
    ):
        raise FirstPartyMapError("npm root lock names a different package or version")
    _verify_lock_manifest(manifest, packages.get(""), package)
    if any(
        manifest.get(key)
        for key in (
            "optionalDependencies",
            "peerDependencies",
            "bundleDependencies",
            "bundledDependencies",
        )
    ):
        raise FirstPartyMapError(
            "alternate npm runtime dependency sections are outside the source profile"
        )

    checked: list[LockedNpmEdge] = []
    parent = root.path.rsplit("/", 1)[0]
    for section in ("dependencies", "devDependencies"):
        for name, specifier in sorted(_npm_table(manifest, section).items()):
            if section == "devDependencies" and not name.startswith(
                "@coding-adventures/"
            ):
                if specifier.startswith(
                    ("file:", "link:", "workspace:", "npm:@coding-adventures/")
                ):
                    raise FirstPartyMapError(
                        "local or first-party devDependencies must use the mapped package name"
                    )
                _verify_external_dev_record(name, packages.get("node_modules/" + name))
                continue
            target = names.get(name)
            if target is None or LOCAL_NPM_SOURCE.fullmatch(specifier) is None:
                raise FirstPartyMapError(
                    f"{name} must use a mapped sibling file: source"
                )
            relative = specifier.removeprefix("file:")
            if target.path != parent + "/" + relative.removeprefix("../"):
                raise FirstPartyMapError(
                    f"{name} file: source differs from its protected map path"
                )
            module_path = "node_modules/" + name
            link = packages.get(module_path)
            if (
                not isinstance(link, dict)
                or link.get("link") is not True
                or link.get("resolved") != relative
            ):
                raise FirstPartyMapError(
                    f"{name} npm lock link differs from its mapped sibling"
                )
            child = _json_object(
                read_package_file(target.path + "/package.json"),
                "linked source manifest",
            )
            if child.get("name") != name:
                raise FirstPartyMapError(
                    f"{name} differs from its mapped package manifest"
                )
            _verify_lock_manifest(child, packages.get(relative), name)
            checked.append(LockedNpmEdge(section, name, module_path, target.path))
    return tuple(checked)
