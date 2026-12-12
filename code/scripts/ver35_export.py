"""Check the pilot's closed Cargo export as data, without running Cargo.

The trusted caller supplies VER35c-inspected members and an independently
admitted immutable source snapshot. Matching two candidate-authored copies
would establish no source authenticity. This function checks correspondence,
not evidence truth, safe behavior, compressed reproducibility or eligibility.
No filesystem, process, network or candidate-code operation belongs here.
Contract: code/specs/VER35e-data-only-codec-export.md.
"""

from __future__ import annotations

import json
import re
import tomllib

SELECTED = (
    "Cargo.toml", "src/lib.rs", "README.md", "CHANGELOG.md", "LICENSE",
    "ASSURANCE.md", "required_capabilities.json", "effect_certificate.json",
    "assurance-profile.json", "assurance_report.json", "evidence.bindings",
    "evidence/test-manifest.json", "evidence/proof-manifest.json",
)
GENERATED = ("Cargo.toml.orig", "Cargo.lock", ".cargo_vcs_info.json")
CORE_ALLOC_SELECTED = SELECTED[:2] + ("src/capabilities.rs",) + SELECTED[2:]
PACKAGE_PATH = "code/packages/rust/wasm-leb128"
MAX_FILE = 8 * 1024 * 1024
MAX_TOTAL = 64 * 1024 * 1024
MAX_METADATA = 64 * 1024
VERSION = re.compile(
    r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)"
    r"(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?"
    r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?\Z"
)


class ExportError(Exception):
    """A fixed refusal message; candidate payloads are never interpolated."""


def _files(value, names):
    # Exact built-in containers and immutable bytes avoid invoking methods on
    # caller-defined objects. This is a data handoff, not a plugin interface.
    if type(value) is not dict or len(value) != len(names):
        raise ExportError("unexpected export file set")
    if any(type(key) is not str for key in value) or set(value) != set(names):
        raise ExportError("unexpected export file set")
    total = 0
    for payload in value.values():
        if type(payload) is not bytes or len(payload) > MAX_FILE:
            raise ExportError("invalid or oversized export payload")
        total += len(payload)
    if total > MAX_TOTAL:
        raise ExportError("export payload total exceeds limit")


def _unique_pairs(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ExportError("duplicate VCS metadata key")
        result[key] = value
    return result


def _metadata(payload, *, vcs=False):
    if len(payload) > MAX_METADATA:
        raise ExportError("export metadata exceeds limit")
    try:
        text = payload.decode("utf-8")
        if vcs:
            return json.loads(text, object_pairs_hook=_unique_pairs)
        return tomllib.loads(text)
    except (ValueError, RecursionError):
        raise ExportError("malformed export metadata") from None


def _same(actual, expected):
    """Closed, type-exact comparison: TOML 0 is not the boolean false.

    Recursion follows the tiny trusted expected schema, never candidate depth.
    A wrong type, size or key set ends comparison before visiting its children.
    """
    if type(actual) is not type(expected):
        return False
    if type(expected) is dict:
        return actual.keys() == expected.keys() and all(
            _same(actual[key], value) for key, value in expected.items()
        )
    if type(expected) is list:
        return len(actual) == len(expected) and all(
            _same(left, right) for left, right in zip(actual, expected, strict=True)
        )
    return actual == expected


def check_codec_export(members, source, *, revision, version):
    """Return None for correspondence; raise ExportError for any unknown.

    `members` has root-relative regular payloads from inspect_artifact, whose
    compressed identity the caller retains separately. `source` has precisely
    SELECTED byte payloads from the admitted revision. Neither is read from a
    candidate directory here. The expected version/revision come from trusted
    release context, not the archive's self-description.
    """
    return _check_export(members, source, revision=revision, version=version, core_alloc=False)


def check_core_alloc_export(members, source, *, revision, version):
    """Closed VER35ap 14-source profile, not an effects or generator verdict."""
    return _check_export(members, source, revision=revision, version=version, core_alloc=True)


def _check_export(members, source, *, revision, version, core_alloc):
    selected = CORE_ALLOC_SELECTED if core_alloc else SELECTED
    if type(revision) is not str or not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ExportError("invalid expected source revision")
    match = VERSION.fullmatch(version) if type(version) is str and len(version) <= 128 else None
    if not match or (match.group(4) and any(
        part.isdigit() and len(part) > 1 and part[0] == "0"
        for part in match.group(4).split(".")
    )):
        raise ExportError("invalid expected package version")
    _files(source, selected)
    _files(members, selected + GENERATED)
    for name in selected:
        exported = "Cargo.toml.orig" if name == "Cargo.toml" else name
        if members[exported] != source[name]:
            raise ExportError("selected source bytes differ from export")

    original = _metadata(source["Cargo.toml"])
    # Description is documentation, not executable Cargo authority. Preserve
    # it exactly while bounding it; all other permitted values are explicit.
    package = original.get("package")
    if type(package) is not dict:
        raise ExportError("source package metadata is missing")
    description = package.get("description")
    if type(description) is not str or not 1 <= len(description) <= 8192:
        raise ExportError("source description is invalid")
    expected_package = {
        "name": "wasm-leb128", "version": version, "edition": "2021",
        "license": "MIT", "repository": "https://github.com/adhithyan15/coding-adventures",
        "description": description, "include": list(selected),
    }
    if core_alloc:
        expected_package["rust-version"] = "1.85"
    expected_original = {
        "package": expected_package,
        "dependencies": {},
        "dev-dependencies": {
            "coding_adventures_test_bootstrap": {"path": "../test-bootstrap"},
            "coding_adventures_sha256": {"path": "../sha256"},
            "capability-runtime-conformance": {"path": "../capability-runtime-conformance"},
        },
        "test": [
            {"name": "warrant_evidence", "path": "tests/warrant_evidence.rs", "harness": False},
            {"name": "runtime_capability", "path": "tests/runtime_capability.rs", "harness": False},
        ],
    }
    if not _same(original, expected_original):
        raise ExportError("source Cargo profile is unsupported")

    # Derive the normalized profile independently. In particular, do not let
    # Cargo.toml.orig's validation-only test/dev declarations become installed
    # targets. No Cargo configuration is consulted or executed to check this.
    installed_package = dict(expected_package)
    installed_package.update({
        "readme": "README.md", "build": False, "autolib": False,
        "autobins": False, "autoexamples": False, "autotests": False,
        "autobenches": False,
    })
    expected_installed = {
        "package": installed_package,
        "lib": {"name": "wasm_leb128", "path": "src/lib.rs"},
        "dependencies": {}, "dev-dependencies": {},
    }
    if not _same(_metadata(members["Cargo.toml"]), expected_installed):
        raise ExportError("installed Cargo profile is unsupported")
    expected_lock = {
        "version": 4, "package": [{"name": "wasm-leb128", "version": version}],
    }
    if not _same(_metadata(members["Cargo.lock"]), expected_lock):
        raise ExportError("installed Cargo lock is unsupported")
    expected_vcs = {"git": {"sha1": revision}, "path_in_vcs": PACKAGE_PATH}
    if not _same(_metadata(members[".cargo_vcs_info.json"], vcs=True), expected_vcs):
        raise ExportError("export VCS identity differs from expected source")
