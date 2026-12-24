"""Security bounds, numeric hygiene, shared ``WorkBudget``, and fail-closed
error taxonomy for ``audio_containers`` (``AUD06``).

Every parser and encoder validates untrusted container lengths, chunk counts,
sample rates, channel counts, text lengths, and work budgets upfront using
checked integer bounds before any allocation (**CWE-190 / CWE-400 / CWE-789**)
or indexing (**CWE-125**), with bounded loops (**CWE-835**), zero recursion
(**CWE-674**), and zero regular expressions (**CWE-1333**).
"""

from __future__ import annotations

import math
import struct
from collections.abc import Sequence
from dataclasses import dataclass

MAX_CONTAINER_BYTES: int = 64 * 1024 * 1024
MAX_CHUNKS: int = 4_096
MAX_LABELS: int = 16_384
MIN_CHANNELS: int = 1
MAX_CHANNELS: int = 16
MIN_SAMPLE_RATE_HZ: int = 8_000
MAX_SAMPLE_RATE_HZ: int = 384_000
MAX_FRAMES: int = 16_777_216
MAX_FLAC_BLOCK_SIZE: int = 65_535
MAX_FLAC_LPC_ORDER: int = 32
MAX_TEXT_BYTES: int = 4_096
MAX_WORK_BUDGET: int = 268_435_456
U64_MAX: int = (1 << 64) - 1
U32_MAX: int = (1 << 32) - 1
_SUPPORTED_INT_BITS: frozenset[int] = frozenset({8, 12, 16, 20, 24, 32})


class ContainerError(ValueError):
    """Fail-closed error taxonomy for ``audio_containers`` (``AUD06``)."""

    def __init__(
        self,
        kind: str,
        message: str,
        *,
        field: str | None = None,
        reason: str | None = None,
        expected: str | None = None,
        actual: object = None,
        detail: str | None = None,
        context: str | None = None,
        needed: int | None = None,
        available: int | None = None,
        chunk_id: str | bytes | None = None,
        limit: str | None = None,
        max_value: int | None = None,
        crc_kind: str | None = None,
    ) -> None:
        super().__init__(message)
        self.kind = kind
        self.field = field
        self.reason = reason
        self.expected = expected
        self.actual = actual
        self.detail = detail
        self.context = context
        self.needed = needed
        self.available = available
        self.chunk_id = chunk_id
        self.limit = limit
        self.max = max_value
        self.crc_kind = crc_kind

    @classmethod
    def invalid_parameter(cls, field: str, reason: str) -> ContainerError:
        """Create an ``InvalidParameter`` error (**CWE-20**)."""
        return cls(
            "InvalidParameter",
            f"invalid parameter '{field}': {reason}",
            field=field,
            reason=reason,
        )

    @classmethod
    def invalid_magic(cls, expected: str, actual: bytes) -> ContainerError:
        """Create an ``InvalidMagic`` error (**CWE-20**)."""
        return cls(
            "InvalidMagic",
            f"invalid magic: expected {expected}, got {actual!r}",
            expected=expected,
            actual=actual,
        )

    @classmethod
    def unsupported_format(cls, detail: str) -> ContainerError:
        """Create an ``UnsupportedFormat`` error."""
        return cls(
            "UnsupportedFormat",
            f"unsupported format: {detail}",
            detail=detail,
        )

    @classmethod
    def truncated_input(
        cls, context: str, needed: int, available: int
    ) -> ContainerError:
        """Create a ``TruncatedInput`` error (**CWE-125**)."""
        return cls(
            "TruncatedInput",
            (
                f"truncated input in {context}: needed {needed} bytes, "
                f"available {available}"
            ),
            context=context,
            needed=needed,
            available=available,
        )

    @classmethod
    def malformed_chunk(cls, chunk_id: str, reason: str) -> ContainerError:
        """Create a ``MalformedChunk`` error (**CWE-20**)."""
        return cls(
            "MalformedChunk",
            f"malformed chunk '{chunk_id}': {reason}",
            chunk_id=chunk_id,
            reason=reason,
        )

    @classmethod
    def duplicate_chunk(cls, chunk_id: bytes | str) -> ContainerError:
        """Create a ``DuplicateChunk`` error."""
        return cls(
            "DuplicateChunk",
            f"duplicate singleton chunk {chunk_id!r}",
            chunk_id=chunk_id,
        )

    @classmethod
    def arithmetic_overflow(cls, context: str) -> ContainerError:
        """Create an ``ArithmeticOverflow`` error (**CWE-190 / CWE-191**)."""
        return cls(
            "ArithmeticOverflow",
            f"arithmetic overflow during {context}",
            context=context,
        )

    @classmethod
    def limit_exceeded(
        cls, limit: str, actual: int, max_value: int
    ) -> ContainerError:
        """Create a ``LimitExceeded`` error (**CWE-400 / CWE-789**)."""
        return cls(
            "LimitExceeded",
            f"{limit} exceeded: {actual} > {max_value}",
            limit=limit,
            actual=actual,
            max_value=max_value,
        )

    @classmethod
    def out_of_bounds(cls, context: str) -> ContainerError:
        """Create an ``OutOfBounds`` error (**CWE-125**)."""
        return cls(
            "OutOfBounds",
            f"out-of-bounds offset in {context}",
            context=context,
        )

    @classmethod
    def crc_mismatch(
        cls, kind: str, expected: int, actual: int
    ) -> ContainerError:
        """Create a ``CrcMismatch`` error (**CWE-20**)."""
        return cls(
            "CrcMismatch",
            f"{kind} mismatch: expected 0x{expected:x}, got 0x{actual:x}",
            crc_kind=kind,
            expected=str(expected),
            actual=actual,
        )

    @classmethod
    def invalid_text(cls, context: str, reason: str) -> ContainerError:
        """Create an ``InvalidText`` error (**CWE-20**)."""
        return cls(
            "InvalidText",
            f"invalid text in {context}: {reason}",
            context=context,
            reason=reason,
        )

    @classmethod
    def pcm_export_error(cls, msg: str) -> ContainerError:
        """Create a ``PcmExportError`` error."""
        return cls("PcmExportError", f"pcm-audio error: {msg}", detail=msg)


class WorkBudget:
    """Shared per-call computational work budget (**CWE-400 / CWE-835**).

    Exhausting the budget zeros ``_remaining = 0`` before raising
    ``LimitExceeded`` so no spent work is ever refunded.
    """

    __slots__ = ("_remaining", "_limit")

    def __init__(self, limit: int = MAX_WORK_BUDGET) -> None:
        lim = validate_int_no_bool("limit", limit)
        if lim < 0:
            raise ContainerError.invalid_parameter(
                "limit", "work budget limit must be >= 0"
            )
        if lim > MAX_WORK_BUDGET:
            raise ContainerError.limit_exceeded(
                "MAX_WORK_BUDGET", lim, MAX_WORK_BUDGET
            )
        self._remaining = lim
        self._limit = lim

    def remaining(self) -> int:
        """Return remaining work units."""
        return self._remaining

    def limit(self) -> int:
        """Return configured work budget cap."""
        return self._limit

    def charge(self, units: int) -> None:
        """Charge ``units`` work against this budget; never rolls back."""
        u = validate_int_no_bool("units", units)
        if u < 0:
            raise ContainerError.invalid_parameter(
                "units", "work budget units must be >= 0"
            )
        if u > self._remaining:
            used = max(0, self._limit - self._remaining)
            self._remaining = 0
            raise ContainerError.limit_exceeded(
                "MAX_WORK_BUDGET", used + u, self._limit
            )
        self._remaining -= u


def resolve_work_budget(budget: WorkBudget | None) -> WorkBudget:
    """Validate an optional ``WorkBudget`` argument, rejecting non-budget values."""
    if budget is None:
        return WorkBudget()
    if not isinstance(budget, WorkBudget):
        raise ContainerError.invalid_parameter(
            "budget",
            f"expected WorkBudget or None, got {type(budget).__name__}",
        )
    return budget


def validate_int_no_bool(field: str, value: object) -> int:
    """Validate an integer while rejecting ``bool`` (**CWE-20**)."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise ContainerError.invalid_parameter(
            field, f"must be an integer, got {type(value).__name__}"
        )
    return value


def validate_u64(field: str, value: object) -> int:
    """Validate an unsigned 64-bit integer in ``[0, 2^64 - 1]``."""
    v = validate_int_no_bool(field, value)
    if v < 0:
        raise ContainerError.invalid_parameter(field, "must be >= 0")
    if v > U64_MAX:
        raise ContainerError.arithmetic_overflow(field)
    return v


def validate_bytes_input(data: object, context: str = "container") -> memoryview:
    """Validate binary buffer input and ``len <= MAX_CONTAINER_BYTES`` upfront."""
    if not isinstance(data, (bytes, bytearray, memoryview)):
        raise ContainerError.invalid_parameter(
            context,
            f"expected bytes-like input, got {type(data).__name__}",
        )
    mv = memoryview(data)
    if mv.ndim != 1 or mv.format != "B":
        raise ContainerError.invalid_parameter(
            context, "expected 1-D unsigned byte buffer"
        )
    if len(mv) > MAX_CONTAINER_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_CONTAINER_BYTES", len(mv), MAX_CONTAINER_BYTES
        )
    return mv


def validate_sequence_bounds(
    seq: object, field: str, max_len: int
) -> Sequence[object]:
    """Validate sequence type (rejecting strings/byte buffers) & max length."""
    if isinstance(seq, (str, bytes, bytearray, memoryview)) or not isinstance(
        seq, Sequence
    ):
        raise ContainerError.invalid_parameter(
            field, f"must be a sequence, got {type(seq).__name__}"
        )
    if len(seq) > max_len:
        raise ContainerError.limit_exceeded(field, len(seq), max_len)
    return seq


def validate_sample_rate(sample_rate_hz: object) -> int:
    """Validate sample rate in ``[MIN_SAMPLE_RATE_HZ, MAX_SAMPLE_RATE_HZ]``."""
    sr = validate_int_no_bool("sample_rate_hz", sample_rate_hz)
    if sr < MIN_SAMPLE_RATE_HZ or sr > MAX_SAMPLE_RATE_HZ:
        raise ContainerError.invalid_parameter(
            "sample_rate_hz",
            f"{sr} Hz out of range [{MIN_SAMPLE_RATE_HZ}, {MAX_SAMPLE_RATE_HZ}]",
        )
    return sr


def validate_channel_count(channels: object) -> int:
    """Validate channel count in ``[MIN_CHANNELS, MAX_CHANNELS]``."""
    ch = validate_int_no_bool("channels", channels)
    if ch < MIN_CHANNELS:
        raise ContainerError.invalid_parameter("channels", "must be at least 1")
    if ch > MAX_CHANNELS:
        raise ContainerError.limit_exceeded("MAX_CHANNELS", ch, MAX_CHANNELS)
    return ch


def validate_finite_f32(sample: object) -> float:
    """Validate a finite IEEE 754 binary32 sample and canonicalize ``-0.0``."""
    if isinstance(sample, bool) or not isinstance(sample, int | float):
        raise ContainerError.invalid_parameter(
            "sample", f"expected float, got {type(sample).__name__}"
        )
    try:
        fx = float(sample)
    except OverflowError as exc:
        raise ContainerError.invalid_parameter(
            "sample", "sample overflows float"
        ) from exc
    if not math.isfinite(fx):
        raise ContainerError.invalid_parameter(
            "sample", f"f32 sample must be finite, got {fx}"
        )
    try:
        packed = struct.pack("<f", fx)
    except OverflowError as exc:
        raise ContainerError.invalid_parameter(
            "sample", f"f32 sample overflows binary32: {fx}"
        ) from exc
    unpacked = struct.unpack("<f", packed)[0]
    if not math.isfinite(unpacked):
        raise ContainerError.invalid_parameter(
            "sample", f"f32 sample overflows binary32: {fx}"
        )
    return 0.0 if unpacked == 0.0 else unpacked


def validate_finite_f64(sample: object) -> float:
    """Validate a finite IEEE 754 binary64 sample and canonicalize ``-0.0``."""
    if isinstance(sample, bool) or not isinstance(sample, int | float):
        raise ContainerError.invalid_parameter(
            "sample", f"expected float, got {type(sample).__name__}"
        )
    try:
        fx = float(sample)
    except OverflowError as exc:
        raise ContainerError.invalid_parameter(
            "sample", "sample overflows float"
        ) from exc
    if not math.isfinite(fx):
        raise ContainerError.invalid_parameter(
            "sample", f"f64 sample must be finite, got {fx}"
        )
    return 0.0 if fx == 0.0 else fx


def _has_control_char(text: str) -> bool:
    for ch in text:
        code = ord(ch)
        if code < 0x20 or code == 0x7F or (0x80 <= code <= 0x9F):
            return True
    return False


def validate_clean_text(context: str, text: object) -> str:
    """Validate UTF-8 text ``<= MAX_TEXT_BYTES`` free of NUL/control chars."""
    if not isinstance(text, str):
        raise ContainerError.invalid_text(
            context, f"expected str, got {type(text).__name__}"
        )
    if len(text) > MAX_TEXT_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_TEXT_BYTES", len(text), MAX_TEXT_BYTES
        )
    try:
        encoded = text.encode("utf-8")
    except UnicodeEncodeError as exc:
        raise ContainerError.invalid_text(context, f"invalid UTF-8: {exc}") from exc
    if len(encoded) > MAX_TEXT_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_TEXT_BYTES", len(encoded), MAX_TEXT_BYTES
        )
    if _has_control_char(text):
        raise ContainerError.invalid_text(
            context, "contains NUL or ASCII control character"
        )
    return text


def decode_nul_trimmed_text(context: str, raw: bytes | memoryview) -> str:
    """Decode NUL-padded/terminated UTF-8 text bounded by ``MAX_TEXT_BYTES``."""
    if len(raw) > MAX_TEXT_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_TEXT_BYTES", len(raw), MAX_TEXT_BYTES
        )
    raw_bytes = bytes(raw)
    nul_idx = raw_bytes.find(0)
    if nul_idx >= 0:
        if any(b != 0 for b in raw_bytes[nul_idx:]):
            raise ContainerError.invalid_text(
                context, "non-zero bytes after NUL terminator"
            )
        trimmed = raw_bytes[:nul_idx]
    else:
        trimmed = raw_bytes
    try:
        text = trimmed.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise ContainerError.invalid_text(context, f"invalid UTF-8: {exc}") from exc
    if _has_control_char(text):
        raise ContainerError.invalid_text(
            context, "contains ASCII control character"
        )
    return text


def checked_alloc_len(byte_count: int, context: str) -> int:
    """Validate ``0 <= byte_count <= MAX_CONTAINER_BYTES`` before allocating."""
    b = validate_int_no_bool(context, byte_count)
    if b < 0:
        raise ContainerError.arithmetic_overflow(context)
    if b > MAX_CONTAINER_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_CONTAINER_BYTES", b, MAX_CONTAINER_BYTES
        )
    return b


@dataclass(frozen=True, slots=True)
class AudioSamples:
    """Planar multi-channel audio buffer (``[channel][frame]``) across codecs.

    ``kind`` is one of ``"int"``, ``"float32"``, or ``"float64"``.
    Use :meth:`int_pcm`, :meth:`float32`, or :meth:`float64` constructors.
    """

    kind: str
    bits_per_sample: int
    channels: tuple[tuple[int, ...], ...] | tuple[tuple[float, ...], ...]

    def __post_init__(self) -> None:
        if self.kind not in ("int", "float32", "float64"):
            raise ContainerError.invalid_parameter(
                "kind", f"unsupported AudioSamples kind {self.kind!r}"
            )
        chs_raw = validate_sequence_bounds(
            self.channels, "MAX_CHANNELS", MAX_CHANNELS
        )
        ch_count = validate_channel_count(len(chs_raw))
        if self.kind == "int":
            bps = validate_int_no_bool("bits_per_sample", self.bits_per_sample)
            if bps not in _SUPPORTED_INT_BITS:
                raise ContainerError.unsupported_format(
                    f"unsupported integer bit depth {bps}"
                )
            min_val = -(1 << (bps - 1))
            max_val = (1 << (bps - 1)) - 1
            norm_chs: list[tuple[int, ...]] = []
            first_len: int | None = None
            for idx in range(ch_count):
                ch_seq = validate_sequence_bounds(
                    chs_raw[idx], "MAX_FRAMES", MAX_FRAMES
                )
                if first_len is None:
                    first_len = len(ch_seq)
                elif len(ch_seq) != first_len:
                    raise ContainerError.invalid_parameter(
                        "channels",
                        "all channels must have identical frame count",
                    )
                vals: list[int] = []
                for s in ch_seq:
                    sv = validate_int_no_bool("sample", s)
                    if sv < min_val or sv > max_val:
                        raise ContainerError.invalid_parameter(
                            "sample",
                            (
                                f"integer sample {sv} out of {bps}-bit range "
                                f"[{min_val}, {max_val}]"
                            ),
                        )
                    vals.append(sv)
                norm_chs.append(tuple(vals))
            object.__setattr__(self, "channels", tuple(norm_chs))
        else:
            expected_bps = 32 if self.kind == "float32" else 64
            bps = validate_int_no_bool("bits_per_sample", self.bits_per_sample)
            if bps != expected_bps:
                raise ContainerError.invalid_parameter(
                    "bits_per_sample",
                    f"{self.kind} requires bits_per_sample={expected_bps}",
                )
            validator = (
                validate_finite_f32
                if self.kind == "float32"
                else validate_finite_f64
            )
            f_chs: list[tuple[float, ...]] = []
            first_len = None
            for idx in range(ch_count):
                ch_seq = validate_sequence_bounds(
                    chs_raw[idx], "MAX_FRAMES", MAX_FRAMES
                )
                if first_len is None:
                    first_len = len(ch_seq)
                elif len(ch_seq) != first_len:
                    raise ContainerError.invalid_parameter(
                        "channels",
                        "all channels must have identical frame count",
                    )
                f_chs.append(tuple(validator(s) for s in ch_seq))
            object.__setattr__(self, "channels", tuple(f_chs))

    @classmethod
    def int_pcm(
        cls, bits_per_sample: int, channels: Sequence[Sequence[int]]
    ) -> AudioSamples:
        """Construct signed integer PCM ``AudioSamples``."""
        return cls("int", bits_per_sample, channels)  # type: ignore[arg-type]

    @classmethod
    def float32(cls, channels: Sequence[Sequence[float]]) -> AudioSamples:
        """Construct 32-bit float ``AudioSamples``."""
        return cls("float32", 32, channels)  # type: ignore[arg-type]

    @classmethod
    def float64(cls, channels: Sequence[Sequence[float]]) -> AudioSamples:
        """Construct 64-bit float ``AudioSamples``."""
        return cls("float64", 64, channels)  # type: ignore[arg-type]

    def dimensions(self) -> tuple[int, int]:
        """Return validated ``(channels, frames)``."""
        ch_count = validate_channel_count(len(self.channels))
        frame_count = len(self.channels[0])
        for ch in self.channels:
            if len(ch) != frame_count:
                raise ContainerError.invalid_parameter(
                    "channels", "all channels must have identical frame count"
                )
        if frame_count > MAX_FRAMES:
            raise ContainerError.limit_exceeded(
                "MAX_FRAMES", frame_count, MAX_FRAMES
            )
        return ch_count, frame_count

    def to_normalized_f64(self) -> list[list[float]]:
        """Convert planar samples into normalized ``[-1.0, 1.0]`` floats."""
        _, frame_count = self.dimensions()
        if self.kind == "int":
            neg_scale = float(1 << (self.bits_per_sample - 1))
            pos_scale = float((1 << (self.bits_per_sample - 1)) - 1)
            out: list[list[float]] = []
            for ch in self.channels:
                row: list[float] = []
                for s in ch:
                    iv = int(s)
                    row.append(
                        float(iv) / pos_scale
                        if iv >= 0
                        else float(iv) / neg_scale
                    )
                out.append(row)
            return out
        if self.kind == "float32":
            return [
                [validate_finite_f32(s) for s in ch[:frame_count]]
                for ch in self.channels
            ]
        return [
            [validate_finite_f64(s) for s in ch[:frame_count]]
            for ch in self.channels
        ]

    def to_pcm16_interleaved(self) -> list[int]:
        """Export interleaved signed 16-bit PCM frames with symmetric clipping."""
        ch_count, frame_count = self.dimensions()
        norm = self.to_normalized_f64()
        total = frame_count * ch_count
        if total > MAX_CONTAINER_BYTES:
            raise ContainerError.limit_exceeded(
                "MAX_CONTAINER_BYTES", total, MAX_CONTAINER_BYTES
            )
        out: list[int] = []
        for f in range(frame_count):
            for c in range(ch_count):
                x = max(-1.0, min(1.0, norm[c][f]))
                if x >= 0.0:
                    out.append(int(round(x * 32767.0)))
                else:
                    out.append(int(round(x * 32768.0)))
        return out

    @classmethod
    def from_pcm16_interleaved(
        cls, channels: int, interleaved: Sequence[int]
    ) -> AudioSamples:
        """Construct 16-bit ``AudioSamples`` from interleaved PCM16 samples."""
        ch_count = validate_channel_count(channels)
        seq = validate_sequence_bounds(
            interleaved, "MAX_CONTAINER_BYTES", MAX_CONTAINER_BYTES
        )
        if len(seq) % ch_count != 0:
            raise ContainerError.pcm_export_error(
                "interleaved PCM16 length not divisible by channel count"
            )
        frame_count = len(seq) // ch_count
        if frame_count > MAX_FRAMES:
            raise ContainerError.limit_exceeded(
                "MAX_FRAMES", frame_count, MAX_FRAMES
            )
        chs: list[list[int]] = [[] for _ in range(ch_count)]
        idx = 0
        for _ in range(frame_count):
            for c in range(ch_count):
                chs[c].append(validate_int_no_bool("sample", seq[idx]))
                idx += 1
        return cls.int_pcm(16, chs)
