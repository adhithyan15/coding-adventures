"""Audacity Label Track (``.txt``) parser and formatter (``AUD06``).

Format: ``start_sec\\tend_sec\\tlabel`` per line.
Uses zero regular expressions (**CWE-1333**), zero recursion (**CWE-674**),
finite non-negative timestamp validation (``0.0 <= start_sec <= end_sec``),
and upfront caps (``<= MAX_LABELS``, line length ``<= MAX_TEXT_BYTES``).
"""

from __future__ import annotations

import math
from collections.abc import Sequence
from dataclasses import dataclass

from audio_containers.error import (
    MAX_CONTAINER_BYTES,
    MAX_LABELS,
    MAX_TEXT_BYTES,
    ContainerError,
    validate_bytes_input,
    validate_clean_text,
    validate_sequence_bounds,
)
from audio_containers.warrant_ops import validate_label_count


@dataclass(frozen=True, slots=True)
class AudioLabel:
    """A validated Audacity label entry (``start_sec``, ``end_sec``, ``label``)."""

    start_sec: float
    end_sec: float
    label: str

    def __post_init__(self) -> None:
        s, e, lbl = _validate_label_fields(
            self.start_sec, self.end_sec, self.label
        )
        object.__setattr__(self, "start_sec", s)
        object.__setattr__(self, "end_sec", e)
        object.__setattr__(self, "label", lbl)


def _validate_float_no_bool(field: str, value: object) -> float:
    if isinstance(value, bool) or not isinstance(value, int | float):
        raise ContainerError.invalid_parameter(
            field, f"must be a finite float, got {type(value).__name__}"
        )
    try:
        fv = float(value)
    except OverflowError as exc:
        raise ContainerError.invalid_parameter(
            field, "timestamp overflows float"
        ) from exc
    if not math.isfinite(fv) or fv < 0.0:
        raise ContainerError.invalid_parameter(
            field, f"label {field} must be finite and >= 0.0, got {fv}"
        )
    return 0.0 if fv == 0.0 else fv


def _validate_label_fields(
    start_sec: object, end_sec: object, label: object
) -> tuple[float, float, str]:
    s = _validate_float_no_bool("start_sec", start_sec)
    e = _validate_float_no_bool("end_sec", end_sec)
    if e < s:
        raise ContainerError.invalid_parameter(
            "end_sec",
            f"label end_sec ({e}) must be finite and >= start_sec ({s})",
        )
    lbl = validate_clean_text("audacity label", label)
    return s, e, lbl


_MAX_LINE_BYTES: int = MAX_TEXT_BYTES + 128
_MAX_TIMESTAMP_CHARS: int = 64


def _parse_finite_timestamp(field: str, raw: str) -> float:
    if (
        not raw
        or len(raw) > _MAX_TIMESTAMP_CHARS
        or raw.strip() != raw
        or "_" in raw
    ):
        raise ContainerError.invalid_text(
            field,
            "timestamp must be non-empty <= 64 chars without whitespace or '_'",
        )
    try:
        val = float(raw)
    except ValueError as exc:
        raise ContainerError.invalid_text(
            field, f"invalid floating-point timestamp '{raw}'"
        ) from exc
    if not math.isfinite(val) or val < 0.0:
        raise ContainerError.invalid_parameter(
            field, f"timestamp must be finite and >= 0.0, got {val}"
        )
    return 0.0 if val == 0.0 else val


def parse_audacity_labels(text: str) -> list[AudioLabel]:
    """Parse an Audacity Label Track ``.txt`` string into ``AudioLabel`` list."""
    if not isinstance(text, str):
        raise ContainerError.invalid_text(
            "audacity label track",
            f"expected str, got {type(text).__name__}",
        )
    if len(text) > MAX_CONTAINER_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_CONTAINER_BYTES", len(text), MAX_CONTAINER_BYTES
        )

    if text.endswith("\r\n"):
        end_limit = len(text) - 2
    elif text.endswith("\n"):
        end_limit = len(text) - 1
    else:
        end_limit = len(text)

    if end_limit == 0:
        return []

    labels: list[AudioLabel] = []
    total_utf8_bytes = len(text) - end_limit
    pos = 0
    while pos <= end_limit:
        nl = text.find("\n", pos, end_limit)
        line_end = end_limit if nl < 0 else nl
        raw_line = text[pos:line_end]
        line = raw_line[:-1] if raw_line.endswith("\r") else raw_line
        if not line:
            raise ContainerError.invalid_text(
                "audacity label line", "unexpected empty line in label track"
            )
        if len(line) > _MAX_LINE_BYTES:
            raise ContainerError.limit_exceeded(
                "MAX_TEXT_BYTES", len(line), MAX_TEXT_BYTES
            )
        line_bytes = len(line.encode("utf-8"))
        if line_bytes > _MAX_LINE_BYTES:
            raise ContainerError.limit_exceeded(
                "MAX_TEXT_BYTES", line_bytes, MAX_TEXT_BYTES
            )
        total_utf8_bytes += len(raw_line.encode("utf-8")) + (1 if nl >= 0 else 0)
        if total_utf8_bytes > MAX_CONTAINER_BYTES:
            raise ContainerError.limit_exceeded(
                "MAX_CONTAINER_BYTES", total_utf8_bytes, MAX_CONTAINER_BYTES
            )
        parts = line.split("\t")
        if len(parts) < 3:
            reason = (
                "missing end_sec column"
                if len(parts) == 1
                else "missing label column"
            )
            raise ContainerError.invalid_text("audacity label line", reason)
        if len(parts) > 3:
            raise ContainerError.invalid_text(
                "audacity label line", "unexpected extra tab column"
            )
        start_sec = _parse_finite_timestamp("start_sec", parts[0])
        end_sec = _parse_finite_timestamp("end_sec", parts[1])
        if end_sec < start_sec:
            raise ContainerError.invalid_parameter(
                "end_sec", f"end_sec ({end_sec}) < start_sec ({start_sec})"
            )
        label_str = validate_clean_text("audacity label", parts[2])
        validate_label_count(len(labels), 1)
        labels.append(AudioLabel(start_sec, end_sec, label_str))
        if nl < 0:
            break
        pos = nl + 1
    return labels


def parse_audacity_labels_bytes(
    data: bytes | bytearray | memoryview,
) -> list[AudioLabel]:
    """Parse UTF-8 Audacity Label Track bytes into validated ``AudioLabel`` list."""
    mv = validate_bytes_input(data, "audacity label track")
    try:
        text = bytes(mv).decode("utf-8")
    except UnicodeDecodeError as exc:
        raise ContainerError.invalid_text(
            "audacity label track", f"invalid UTF-8: {exc}"
        ) from exc
    return parse_audacity_labels(text)


def format_audacity_labels(labels: Sequence[AudioLabel]) -> str:
    """Format validated ``AudioLabel`` entries into canonical ``.txt`` format."""
    seq = validate_sequence_bounds(labels, "MAX_LABELS", MAX_LABELS)
    lines: list[str] = []
    total_bytes = 0
    for idx, entry in enumerate(seq):
        if not isinstance(entry, AudioLabel):
            raise ContainerError.invalid_parameter(
                f"labels[{idx}]",
                f"expected AudioLabel, got {type(entry).__name__}",
            )
        s, e, lbl = _validate_label_fields(
            entry.start_sec, entry.end_sec, entry.label
        )
        line = f"{s:.6f}\t{e:.6f}\t{lbl}\n"
        total_bytes += len(line.encode("utf-8"))
        if total_bytes > MAX_CONTAINER_BYTES:
            raise ContainerError.limit_exceeded(
                "MAX_CONTAINER_BYTES", total_bytes, MAX_CONTAINER_BYTES
            )
        lines.append(line)
    return "".join(lines)
