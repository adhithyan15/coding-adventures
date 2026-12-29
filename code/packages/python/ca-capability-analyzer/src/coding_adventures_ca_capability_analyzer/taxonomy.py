"""The closed Spec 13 taxonomy and the closed target grammars.

Device targets and ``web-storage:`` targets each have a small fixed shape::

    audio, gpu               "default", a label, or "*"
    clipboard, notification  "default"
    bluetooth                "service:<uuid>", a label, or "*"
    hid                      "<vid>:<pid>", "usage:<page>:<id>", or "*"
    serial                   a label, "COM<n>", or a /dev/ path or glob
    fs "web-storage:<name>"  read and write only

A label is chosen by the application. It holds no ``/``, ``\\``, ``:`` or
``*``, so it can never be mistaken for a path, a ``host:port`` or a pattern.
"""

from __future__ import annotations

from types import MappingProxyType

TAXONOMY = MappingProxyType(
    {
        "fs": ("read", "write", "create", "delete", "list"),
        "net": ("connect", "listen", "dns"),
        "proc": ("exec", "fork", "signal"),
        "env": ("read", "write"),
        "ffi": ("call", "load"),
        "time": ("read", "sleep"),
        "stdin": ("read",),
        "stdout": ("write",),
        "rand": ("read",),
        "thread": ("spawn", "message"),
        "ui": ("read", "write", "event"),
        "audio": ("write",),
        "clipboard": ("read", "write"),
        "gpu": ("exec",),
        "serial": ("read", "write"),
        "bluetooth": ("list", "connect"),
        "hid": ("list", "connect"),
        "notification": ("write",),
    }
)

DEVICE_CATEGORIES = frozenset(
    {"audio", "clipboard", "gpu", "serial", "bluetooth", "hid", "notification"}
)

WEB_STORAGE_PREFIX = "web-storage:"

# Grammars are checked with plain string sets: the analyzer's own manifest
# declares no regular-expression capability.
_ALPHANUMERIC = frozenset(
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
)
_NAME_CHARS = _ALPHANUMERIC | frozenset("._-")
_LOWER_HEX = frozenset("0123456789abcdef")


def _is_name(text: str) -> bool:
    """``[A-Za-z0-9._-]+``"""
    return bool(text) and _NAME_CHARS.issuperset(text)


def _is_label(text: str) -> bool:
    """A name that starts with a letter or digit."""
    return _is_name(text) and text[0] in _ALPHANUMERIC


def _are_hex(groups: list[str], lengths: tuple[int, ...]) -> bool:
    """Whether the groups are lowercase hex of exactly these lengths."""
    return len(groups) == len(lengths) and all(
        len(group) == length and _LOWER_HEX.issuperset(group)
        for group, length in zip(groups, lengths, strict=True)
    )


def _is_service_uuid(target: str) -> bool:
    """``service:`` and a lowercase hyphenated 128-bit UUID."""
    return target.startswith("service:") and _are_hex(
        target.removeprefix("service:").split("-"), (8, 4, 4, 4, 12)
    )


def _is_hid_id(target: str) -> bool:
    """``<vid>:<pid>`` or ``usage:<page>:<id>``."""
    return _are_hex(target.removeprefix("usage:").split(":"), (4, 4))


def is_valid_pair(category: str, action: str) -> bool:
    """Whether ``category:action`` is one of the closed pairs."""
    return action in TAXONOMY.get(category, ())


def _is_serial_glob(segment: str) -> bool:
    """``tty`` or ``cu.``, one more character, then ``*``s between literals."""
    for prefix in ("tty", "cu."):
        if segment.startswith(prefix):
            pieces = segment[len(prefix) :].split("*")
            return (
                len(pieces) > 1
                and all(pieces[:-1])
                and all(_is_name(piece) for piece in pieces if piece)
            )
    return False


def _is_serial_path(target: str) -> bool:
    """An absolute ``/dev/`` path, or one ending in a restricted glob."""
    if not target.startswith("/dev/"):
        return False
    segments = target[len("/dev/") :].split("/")
    if any(segment in ("", ".", "..") for segment in segments):
        return False
    *parents, last = segments
    return all(_is_name(segment) for segment in parents) and (
        _is_name(last) or _is_serial_glob(last)
    )


def is_valid_target(category: str, action: str, target: str) -> bool:
    """Whether ``target`` fits the grammar of ``category:action``.

    Categories without a closed grammar accept any target here.
    """
    label = _is_label(target)
    named = label and target != "default"
    if category in ("audio", "gpu"):
        return target == "*" or label
    if category in ("clipboard", "notification"):
        return target == "default"
    if category == "bluetooth":
        return target == "*" or named or _is_service_uuid(target)
    if category == "hid":
        return target == "*" or _is_hid_id(target)
    if category == "serial":
        # "COM<n>" is itself label-shaped.
        return named or _is_serial_path(target)
    if category == "fs" and target.startswith(WEB_STORAGE_PREFIX):
        name = target[len(WEB_STORAGE_PREFIX) :]
        return action in ("read", "write") and _is_name(name)
    return True
