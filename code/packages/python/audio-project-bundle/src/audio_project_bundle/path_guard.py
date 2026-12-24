"""Strict canonical relative path containment (``CWE-22``) for ``AUD10``.

Pure string validation with zero filesystem access (``capabilities = []``):
- Rejects empty paths and paths exceeding ``MAX_PATH_BYTES`` (512) or
  ``MAX_PATH_SEGMENTS`` (32) or ``MAX_SEGMENT_BYTES`` (128).
- Rejects ``.``, ``..``, leading/trailing ``/``, ``//``, and any ``\\`` (UNC).
- Rejects ``:`` anywhere (Windows drive prefixes & NTFS Alternate Data Streams).
- Rejects ``*``, ``?``, ``"``, ``<``, ``>``, ``|``, NUL, control chars, and
  Unicode BIDI/format spoofing characters (**CWE-451**).
- Rejects leading/trailing spaces, trailing ``.``, non-space whitespace, and
  Windows reserved device names (``CON``, ``PRN``, ``AUX``, ``NUL``,
  ``CONIN$``, ``CONOUT$``, ``CLOCK$``, ``COM1..9``, ``LPT1..9``, and
  superscript ``COM¹..³`` / ``LPT¹..³``) bare or with any extension.
- Rejects symlink/junction/hardlink/reparse/device metadata markers.
"""

from __future__ import annotations

from dataclasses import dataclass

from audio_project_bundle.budget import WorkBudget, resolve_work_budget
from audio_project_bundle.error import (
    MAX_PATH_BYTES,
    MAX_PATH_SEGMENTS,
    MAX_SEGMENT_BYTES,
    BundleError,
    is_forbidden_control_or_bidi,
    validate_str_utf8_bounded,
)

_WINDOWS_INVALID_CHARS: frozenset[str] = frozenset({"*", "?", '"', "<", ">", "|"})
_WINDOWS_RESERVED_DEVICES: frozenset[str] = frozenset(
    {
        "CON",
        "PRN",
        "AUX",
        "NUL",
        "CONIN$",
        "CONOUT$",
        "CLOCK$",
        "COM1",
        "COM2",
        "COM3",
        "COM4",
        "COM5",
        "COM6",
        "COM7",
        "COM8",
        "COM9",
        "COM\u00B9",
        "COM\u00B2",
        "COM\u00B3",
        "LPT1",
        "LPT2",
        "LPT3",
        "LPT4",
        "LPT5",
        "LPT6",
        "LPT7",
        "LPT8",
        "LPT9",
        "LPT\u00B9",
        "LPT\u00B2",
        "LPT\u00B3",
    }
)
_FORBIDDEN_ENTRY_KINDS: frozenset[str] = frozenset(
    {"symlink", "junction", "hardlink", "reparse", "device", "fifo", "socket"}
)


def _ascii_upper(s: str) -> str:
    out: list[str] = []
    for ch in s:
        code = ord(ch)
        if 0x61 <= code <= 0x7A:
            out.append(chr(code - 32))
        else:
            out.append(ch)
    return "".join(out)


def _ascii_lower(s: str) -> str:
    out: list[str] = []
    for ch in s:
        code = ord(ch)
        if 0x41 <= code <= 0x5A:
            out.append(chr(code + 32))
        else:
            out.append(ch)
    return "".join(out)


def is_windows_reserved_device_name(segment: str) -> bool:
    """Return ``True`` if ``segment`` matches a Windows reserved device name."""
    if not isinstance(segment, str):
        raise BundleError.invalid_input(
            "segment", f"expected str, got {type(segment).__name__}"
        )
    trimmed = segment.rstrip(" .")
    dot = trimmed.find(".")
    stem = (trimmed if dot < 0 else trimmed[:dot]).rstrip(" .")
    return _ascii_upper(stem) in _WINDOWS_RESERVED_DEVICES


def validate_non_symlink_metadata(
    entry_kind: object,
    is_symlink: object = None,
    has_symlink_target: object = False,
) -> None:
    """Reject symlink/junction/hardlink/device metadata markers (**CWE-22**)."""
    if not isinstance(entry_kind, str):
        raise BundleError.invalid_input(
            "entry_kind", f"expected str, got {type(entry_kind).__name__}"
        )
    if is_symlink is not None and not isinstance(is_symlink, bool):
        raise BundleError.invalid_input(
            "is_symlink",
            f"expected bool or None, got {type(is_symlink).__name__}",
        )
    if not isinstance(has_symlink_target, bool):
        raise BundleError.invalid_input(
            "has_symlink_target",
            f"expected bool, got {type(has_symlink_target).__name__}",
        )
    if is_symlink is True or has_symlink_target:
        raise BundleError.path_violation(
            "symlink/junction metadata is forbidden in project bundle"
        )
    if _ascii_lower(entry_kind) in _FORBIDDEN_ENTRY_KINDS:
        raise BundleError.path_violation(
            "non-regular entry kind (symlink/junction/device) is forbidden"
        )


def _validate_raw_relative_path(
    raw: object, budget: WorkBudget | None
) -> str:
    b = resolve_work_budget(budget)
    b.charge(1)
    if not isinstance(raw, str):
        raise BundleError.invalid_input(
            "rel_path", f"expected str, got {type(raw).__name__}"
        )
    if not raw:
        raise BundleError.path_violation("path must not be empty")
    try:
        encoded = validate_str_utf8_bounded(
            "rel_path", raw, MAX_PATH_BYTES, "MAX_PATH_BYTES"
        )
    except BundleError as exc:
        if exc.kind == "InvalidInput":
            raise BundleError.path_violation(str(exc)) from exc
        raise

    scan_work = max(1, (len(encoded) + 7) // 8)
    b.charge_both(scan_work, len(encoded))

    if raw.startswith("/") or raw.endswith("/"):
        raise BundleError.path_violation(
            "leading or trailing '/' is forbidden"
        )

    for ch in raw:
        if ch == "\0" or is_forbidden_control_or_bidi(ch):
            raise BundleError.path_violation(
                "NUL, control, or Unicode BIDI/format character is forbidden"
            )
        if ch == "\\":
            raise BundleError.path_violation(
                "backslash '\\' and UNC paths are forbidden"
            )
        if ch == ":":
            raise BundleError.path_violation(
                "colon ':' (Windows drive prefix or NTFS ADS) is forbidden"
            )
        if ch in _WINDOWS_INVALID_CHARS:
            raise BundleError.path_violation(
                "Windows reserved filename character is forbidden"
            )

    seg_count = 0
    pos = 0
    n = len(raw)
    while pos <= n:
        slash = raw.find("/", pos)
        seg_end = n if slash < 0 else slash
        seg = raw[pos:seg_end]
        seg_count += 1
        if seg_count > MAX_PATH_SEGMENTS:
            raise BundleError.limit_exceeded(
                "MAX_PATH_SEGMENTS", seg_count, MAX_PATH_SEGMENTS
            )
        if not seg:
            raise BundleError.path_violation(
                "empty path segment ('//') is forbidden"
            )
        seg_bytes = len(seg.encode("utf-8"))
        if seg_bytes > MAX_SEGMENT_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_SEGMENT_BYTES", seg_bytes, MAX_SEGMENT_BYTES
            )
        if seg in (".", ".."):
            raise BundleError.path_violation(
                "'.' and '..' traversal segments are forbidden"
            )
        if seg.startswith(" ") or seg.endswith(" ") or seg.endswith("."):
            raise BundleError.path_violation(
                "leading/trailing space or trailing dot in segment is forbidden"
            )
        if any(c.isspace() and c != " " for c in seg):
            raise BundleError.path_violation(
                "non-ASCII or non-space whitespace in path segment is forbidden"
            )
        if is_windows_reserved_device_name(seg):
            raise BundleError.path_violation(
                "Windows reserved device name is forbidden"
            )
        if slash < 0:
            break
        pos = slash + 1

    return raw


@dataclass(frozen=True, slots=True)
class CanonicalRelPath:
    """Validated canonical relative POSIX-style bundle path (``a/b/c.wav``)."""

    path: str

    def __post_init__(self) -> None:
        _validate_raw_relative_path(self.path, None)

    @classmethod
    def parse(
        cls, raw: str, budget: WorkBudget | None = None
    ) -> CanonicalRelPath:
        """Validate and construct a :class:`CanonicalRelPath` under ``budget``."""
        return validate_relative_path(raw, budget)

    def as_str(self) -> str:
        """Return the validated canonical relative path string."""
        return self.path

    def segments(self) -> tuple[str, ...]:
        """Return tuple of ``/`` path segments."""
        return tuple(self.path.split("/"))

    def __str__(self) -> str:
        return self.path


def validate_relative_path(
    raw: str, budget: WorkBudget | None = None
) -> CanonicalRelPath:
    """Validate a strict canonical relative bundle path (**CWE-22**)."""
    validated = _validate_raw_relative_path(raw, budget)
    return CanonicalRelPath(validated)
