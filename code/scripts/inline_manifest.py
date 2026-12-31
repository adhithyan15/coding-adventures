"""Protected npm manifest checks for the TypeScript release pack."""

from __future__ import annotations

import re
import unicodedata
from collections.abc import Iterable, Mapping
from collections.abc import Set as AbstractSet
from itertools import chain

COMMAND_NAME = re.compile(r"[a-z0-9][a-z0-9-]*")
WINDOWS_DEVICE = re.compile(
    r"(?:CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|COM[1-9¹²³]|LPT[1-9¹²³])", re.IGNORECASE
)
NODE_SHEBANG = b"#!/usr/bin/env node"
# npm's Windows command shims interpolate the target into shell strings.
# Require a literal path across sh, PowerShell, and cmd.exe.
LITERAL_BIN_SEGMENT = re.compile(r"[A-Za-z0-9_. -]+")


class InlineManifestError(ValueError):
    """An npm manifest or its built artifacts fail VER31f F8b."""


def _valid_bin_segment(segment: str) -> bool:
    if not segment or segment.startswith(" ") or segment.endswith((".", " ")):
        return False
    if LITERAL_BIN_SEGMENT.fullmatch(segment) is None:
        return False
    return WINDOWS_DEVICE.fullmatch(segment.split(".", 1)[0].rstrip(" ")) is None


def _extraction_key(part: str) -> str:
    return unicodedata.normalize("NFC", part.casefold()).lstrip(" ").rstrip(" .")


def _check_entry_path_aliases(
    targets: Iterable[str], packed_files: Mapping[str, bytes]
) -> None:
    # Archive names remain exact. Compare extraction aliases against each
    # expected entry path and its ancestor directories without rewriting paths.
    prefixes = {}
    for target in targets:
        parts = tuple(target.split("/"))
        key = tuple(_extraction_key(part) for part in parts)
        for end in range(1, len(parts) + 1):
            prefixes[key[:end]] = parts[:end]

    for member in packed_files:
        parts = tuple(member.split("/"))
        key = tuple(_extraction_key(part) for part in parts)
        for end in range(1, len(parts) + 1):
            expected = prefixes.get(key[:end])
            if expected is not None and expected != parts[:end]:
                raise InlineManifestError(
                    "F8b: packed path aliases an entry target or directory"
                )


def _within_packed_dist(relative: str) -> bool:
    return relative.startswith("dist/") and all(
        _extraction_key(part) != "node_modules" for part in relative.split("/")
    )


def checked_npm_bin(
    source_manifest: Mapping[str, object],
    packed_files: Mapping[str, bytes],
    packed_modes: Mapping[str, int],
    expected_commands: AbstractSet[str],
) -> dict[str, str]:
    """Return the validated root bin map for the generated npm manifest.

    The judge supplies the commands from its protected profile and the
    admitted regular-file view for the package/ root. Other manifest fields
    and the observed installed launchers have their own checks.
    """
    declared = source_manifest.get("bin", {})
    if not isinstance(declared, dict):
        raise InlineManifestError("F8b: bin must be a literal command map")
    if declared.keys() != expected_commands:
        raise InlineManifestError(
            "F8b: bin commands differ from the protected release profile"
        )

    checked = {}
    for command, target in declared.items():
        if (
            not isinstance(command, str)
            or COMMAND_NAME.fullmatch(command) is None
            or WINDOWS_DEVICE.fullmatch(command) is not None
        ):
            raise InlineManifestError("F8b: invalid bin command name")
        if not isinstance(target, str):
            raise InlineManifestError("F8b: bin target must be a path")

        relative = target.removeprefix("./")
        if (
            not _within_packed_dist(relative)
            or not relative.endswith((".js", ".mjs"))
            or not all(_valid_bin_segment(segment) for segment in relative.split("/"))
        ):
            raise InlineManifestError(
                "F8b: bin target must be a canonical compiled file under dist/"
            )

        payload = packed_files.get(relative)
        if payload is None:
            raise InlineManifestError(
                "F8b: bin target is missing from the packed files"
            )
        mode = packed_modes.get(relative)
        if type(mode) is not int or mode & ~0o777 or not mode & 0o100:
            raise InlineManifestError(
                "F8b: bin target has no admitted owner-executable mode"
            )
        if payload != NODE_SHEBANG and not payload.startswith(NODE_SHEBANG + b"\n"):
            raise InlineManifestError("F8b: bin target requires the exact Node shebang")
        checked[command] = relative
    if checked:
        _check_entry_path_aliases(checked.values(), packed_files)
    return checked


ENTRY_SUFFIXES = {
    "main": (".js", ".mjs"),
    "import": (".js", ".mjs"),
    "types": (".d.ts", ".d.mts"),
}
EXPORT_CONDITIONS = ("types", "import")
PACKED_SUFFIXES = (".js", ".mjs", ".d.ts", ".d.mts", ".json", ".md")
WINDOWS_SHORT_NAME = re.compile(r"[^ .~]{1,6}~[0-9]+(?:\.[^ .]{1,3})?")


def _canonical_archive_path(path: str) -> bool:
    return all(
        part
        and not part.startswith(" ")
        and not part.endswith((".", " "))
        and WINDOWS_DEVICE.fullmatch(part.split(".", 1)[0].rstrip(" ")) is None
        and not any(
            ord(char) < 32 or 127 <= ord(char) < 160 or char in '\\:<>"|?*'
            for char in part
        )
        for part in path.split("/")
    )


def _canonical_module_path(path: str) -> bool:
    return "%" not in path and "#" not in path and _canonical_archive_path(path)


def check_npm_artifact_layout(
    packed_files: Mapping[str, bytes], *, packed_directories: Iterable[str]
) -> None:
    """Admit package-relative members for the VER31f §5.2 layout.

    The bounded archive reader has already checked the package/ root, link
    types, duplicate names, and file-versus-directory conflicts. Check the
    layout across regular files and explicit directories before a resolver
    uses any of the file targets.
    """
    if "package.json" not in packed_files:
        raise InlineManifestError("F8b: packed root manifest is missing")

    paths: dict[tuple[str, ...], tuple[str, ...]] = {}
    members = chain(
        ((path, False) for path in packed_files),
        ((path, True) for path in packed_directories),
    )
    for member, directory in members:
        if not _canonical_archive_path(member):
            raise InlineManifestError("F8b: packed member has a noncanonical path")
        parts = tuple(member.split("/"))
        key = tuple(_extraction_key(part) for part in parts)
        if "node_modules" in key:
            raise InlineManifestError("F8b: packed paths must not name node_modules")
        if "package.json" in key and (member != "package.json" or directory):
            raise InlineManifestError("F8b: only the root package manifest is allowed")
        if key[0] in ("binding.gyp", "npm-shrinkwrap.json"):
            raise InlineManifestError("F8b: packed installer metadata is not allowed")
        if not directory and parts[-1] != "LICENSE" and not member.endswith(PACKED_SUFFIXES):
            raise InlineManifestError("F8b: packed file type is outside the release profile")
        if any(
            len(part.split(".", 1)[0]) <= 8 and WINDOWS_SHORT_NAME.fullmatch(part)
            for part in parts
        ):
            raise InlineManifestError("F8b: packed member uses a Windows short-name spelling")
        for end in range(1, len(parts) + 1):
            prefix = parts[:end]
            if paths.setdefault(key[:end], prefix) != prefix:
                raise InlineManifestError("F8b: packed paths alias during extraction")


def checked_npm_entry_points(
    manifest: Mapping[str, object], packed_files: Mapping[str, bytes]
) -> dict[str, object]:
    """Check built ESM entry points and return their canonical manifest fields.

    The pack step supplies reviewed manifest fields and the admitted regular
    files, with package-relative keys. Explicit null subpath entries preserve
    an existing denial and do not name a file.
    """
    if manifest.get("type") != "module":
        raise InlineManifestError("F8b: package type must be module")
    entries: dict[str, object] = {}
    targets: set[str] = set()

    def compiled_target(field: str, value: object, *, export: bool = False) -> str:
        if not isinstance(value, str) or (export and not value.startswith("./")):
            raise InlineManifestError(f"F8b: invalid {field} target")
        relative = value.removeprefix("./")
        if (
            not _within_packed_dist(relative)
            or not relative.endswith(ENTRY_SUFFIXES[field])
            or not _canonical_module_path(relative)
            or relative not in packed_files
        ):
            raise InlineManifestError(
                f"F8b: {field} must reference a canonical packed dist file"
            )
        targets.add(relative)
        return "./" + relative

    def export_target(value: object) -> str | dict[str, str]:
        if isinstance(value, str):
            return compiled_target("import", value, export=True)
        if (
            not isinstance(value, dict)
            or not value
            or not value.keys() <= set(EXPORT_CONDITIONS)
        ):
            raise InlineManifestError(
                "F8b: exports require literal import and types targets"
            )
        return {
            condition: compiled_target(condition, value[condition], export=True)
            for condition in EXPORT_CONDITIONS
            if condition in value
        }

    for field in ("main", "types"):
        if field in manifest:
            entries[field] = compiled_target(field, manifest[field])
    if "exports" in manifest:
        exports = manifest["exports"]
        if isinstance(exports, dict) and not exports.keys() <= set(EXPORT_CONDITIONS):
            for key in exports:
                if key != "." and (
                    not isinstance(key, str)
                    or not key.startswith("./")
                    or not _canonical_module_path(key[2:])
                ):
                    raise InlineManifestError(
                        "F8b: exports subpaths must be literal and canonical"
                    )
            entries["exports"] = {
                key: None if target is None else export_target(target)
                for key, target in sorted(exports.items())
            }
        else:
            entries["exports"] = {} if exports == {} else export_target(exports)
    if targets:
        _check_entry_path_aliases(sorted(targets), packed_files)
    return entries
