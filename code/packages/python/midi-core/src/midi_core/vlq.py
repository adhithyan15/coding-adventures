"""Strict 4-byte MIDI Variable-Length Quantity (VLQ) codec (DAW03)."""

from __future__ import annotations

from dataclasses import dataclass

from midi_core.error import (
    MAX_VLQ_BYTES,
    MAX_VLQ_VALUE,
    MidiError,
    require_bytes_like,
    require_u32,
)


@dataclass(frozen=True, slots=True)
class VlqDecoded:
    """Result of ``decode_vlq_checked``: decoded value and byte count consumed."""

    value: int
    consumed: int


def encode_vlq_into(value: int, out: bytearray) -> int:
    """Append a canonical 1..=4 byte MIDI VLQ encoding of ``value`` into ``out``.

    Returns the number of bytes written (``1..=4``) without mutating ``out`` on error.
    """
    v = require_u32("value", value)
    if not isinstance(out, bytearray):
        raise MidiError.invalid_parameter("out", "output buffer must be a bytearray")
    if v > MAX_VLQ_VALUE:
        raise MidiError.vlq_overflow(v)

    if v < 0x80:
        encoded = bytes((v,))
    elif v < 0x4000:
        encoded = bytes((((v >> 7) & 0x7F) | 0x80, v & 0x7F))
    elif v < 0x20_0000:
        encoded = bytes(
            (
                ((v >> 14) & 0x7F) | 0x80,
                ((v >> 7) & 0x7F) | 0x80,
                v & 0x7F,
            )
        )
    else:
        encoded = bytes(
            (
                ((v >> 21) & 0x7F) | 0x80,
                ((v >> 14) & 0x7F) | 0x80,
                ((v >> 7) & 0x7F) | 0x80,
                v & 0x7F,
            )
        )
    out.extend(encoded)
    return len(encoded)


def encode_vlq(value: int) -> bytes:
    """Encode a 28-bit unsigned integer into a canonical 1..=4 byte MIDI VLQ."""
    out = bytearray()
    encode_vlq_into(value, out)
    return bytes(out)


def decode_vlq(data: bytes | bytearray | memoryview) -> tuple[int, int]:
    """Decode a strict 1..=4 byte MIDI VLQ from the start of ``data``.

    Returns ``(value, bytes_consumed)``. Rejects empty or truncated inputs with
    ``MidiError.unexpected_eof("VLQ")`` and >4-byte continuation sequences with
    ``MidiError.vlq_too_long()``.
    """
    view = require_bytes_like("input", data)
    value = 0
    limit = min(len(view), MAX_VLQ_BYTES)
    for idx in range(limit):
        byte = view[idx]
        value = (value << 7) | (byte & 0x7F)
        if (byte & 0x80) == 0:
            return (value, idx + 1)
        if idx + 1 == MAX_VLQ_BYTES:
            raise MidiError.vlq_too_long()
    raise MidiError.unexpected_eof("VLQ")


def decode_vlq_checked(data: bytes | bytearray | memoryview) -> VlqDecoded:
    """Decode a strict 1..=4 byte MIDI VLQ into ``VlqDecoded`` (Warrant-bound API)."""
    value, consumed = decode_vlq(data)
    return VlqDecoded(value=value, consumed=consumed)
