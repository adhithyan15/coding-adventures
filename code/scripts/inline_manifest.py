"""Protected npm manifest checks for the TypeScript release pack."""

from __future__ import annotations

import re
import unicodedata
from collections.abc import Mapping
from collections.abc import Set as AbstractSet

COMMAND_NAME = re.compile(r"[a-z0-9][a-z0-9-]*")
WINDOWS_DEVICE = re.compile(
    r"(?:CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|COM[1-9]|LPT[1-9])", re.IGNORECASE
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


def _check_bin_path_aliases(
    commands: Mapping[str, str], packed_files: Mapping[str, bytes]
) -> None:
    # Archive names remain exact. Compare extraction aliases against each
    # expected bin path and its ancestor directories without rewriting paths.
    prefixes = {}
    for target in commands.values():
        parts = tuple(target.split("/"))
        key = tuple(part.lower() for part in parts)
        for end in range(1, len(parts) + 1):
            prefixes[key[:end]] = parts[:end]

    for member in packed_files:
        parts = tuple(member.split("/"))
        key = tuple(
            unicodedata.normalize("NFC", part.casefold()).lstrip(" ").rstrip(" .")
            for part in parts
        )
        for end in range(1, len(parts) + 1):
            expected = prefixes.get(key[:end])
            if expected is not None and expected != parts[:end]:
                raise InlineManifestError(
                    "F8b: packed path aliases a bin target or directory"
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
            not relative.startswith("dist/")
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
        _check_bin_path_aliases(checked, packed_files)
    return checked
