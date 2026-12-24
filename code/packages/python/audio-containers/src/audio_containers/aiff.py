"""AIFF / AIFC (``FORM``) container parser and encoder (``AUD06``).

Supports:
- Standard big-endian ``AIFF`` PCM (``8``, ``16``, ``24``, ``32``-bit)
- Extended ``AIFC``: ``NONE`` (big-endian PCM), ``sowt`` (little-endian PCM),
  ``fl32``/``FL32`` (big-endian float32), ``fl64``/``FL64`` (big-endian float64)
- Chunks: ``COMM``, ``SSND`` (``offset``, ``block_size``), ``MARK`` markers
  (``<= MAX_LABELS``), ``NAME``, and ``AUTH``
- Overflow-proof 80-bit IEEE 754 extended-precision float sample-rate codecs
  (``decode_extended_80``, ``encode_extended_80``).
"""

from __future__ import annotations

import struct
from dataclasses import dataclass, field
from enum import Enum

from audio_containers.error import (
    MAX_FRAMES,
    MAX_LABELS,
    MAX_TEXT_BYTES,
    U32_MAX,
    AudioSamples,
    ContainerError,
    WorkBudget,
    checked_alloc_len,
    resolve_work_budget,
    validate_bytes_input,
    validate_channel_count,
    validate_clean_text,
    validate_finite_f32,
    validate_finite_f64,
    validate_int_no_bool,
    validate_sample_rate,
    validate_sequence_bounds,
)
from audio_containers.warrant_ops import (
    checked_riff_chunk_end,
    validate_audio_frame_bytes,
    validate_chunk_budget,
    validate_container_bytes,
    validate_label_count,
)

_FORM_MAGIC: bytes = b"FORM"
_FORM_AIFF: bytes = b"AIFF"
_FORM_AIFC: bytes = b"AIFC"


class AiffVariant(Enum):
    """AIFF container variant (``FORM`` form type)."""

    AIFF = "AIFF"
    AIFC = "AIFC"


class AiffCompression(Enum):
    """Supported ``AIFC`` / ``AIFF`` compression encodings."""

    NONE = b"NONE"
    SOWT = b"sowt"
    FL32 = b"fl32"
    FL64 = b"fl64"

    def fourcc(self) -> bytes:
        """Return 4-byte compression identifier written in ``AIFC`` ``COMM``."""
        return self.value


@dataclass(frozen=True, slots=True)
class AiffMarker:
    """A single AIFF ``MARK`` marker entry."""

    id: int
    position: int
    name: str

    def __post_init__(self) -> None:
        mid = validate_int_no_bool("id", self.id)
        if mid < 0 or mid > 0xFFFF:
            raise ContainerError.invalid_parameter("id", "marker id out of u16")
        pos = validate_int_no_bool("position", self.position)
        if pos < 0 or pos > U32_MAX:
            raise ContainerError.invalid_parameter(
                "position", "marker position out of u32"
            )
        name = validate_clean_text("AIFF MARK marker name", self.name)
        if len(name.encode("utf-8")) > 255:
            raise ContainerError.limit_exceeded(
                "AIFF_PASCAL_STRING", len(name.encode("utf-8")), 255
            )
        object.__setattr__(self, "name", name)


@dataclass(frozen=True, slots=True)
class AiffFile:
    """Decoded or encodable AIFF / AIFC container."""

    variant: AiffVariant
    compression: AiffCompression
    sample_rate_hz: int
    samples: AudioSamples
    name: str | None = None
    author: str | None = None
    markers: tuple[AiffMarker, ...] | list[AiffMarker] = field(
        default_factory=tuple
    )

    def __post_init__(self) -> None:
        if not isinstance(self.variant, AiffVariant):
            raise ContainerError.invalid_parameter(
                "variant", "expected AiffVariant"
            )
        if not isinstance(self.compression, AiffCompression):
            raise ContainerError.invalid_parameter(
                "compression", "expected AiffCompression"
            )
        validate_sample_rate(self.sample_rate_hz)
        if not isinstance(self.samples, AudioSamples):
            raise ContainerError.invalid_parameter(
                "samples", "expected AudioSamples"
            )
        for text_field in ("name", "author"):
            text_val = getattr(self, text_field)
            if text_val is not None:
                cleaned = validate_clean_text(f"AIFF {text_field}", text_val)
                raw_len = len(cleaned.encode("utf-8"))
                if raw_len > MAX_TEXT_BYTES:
                    raise ContainerError.limit_exceeded(
                        "MAX_TEXT_BYTES", raw_len, MAX_TEXT_BYTES
                    )
        markers_seq = validate_sequence_bounds(
            self.markers, "markers", MAX_LABELS
        )
        for marker in markers_seq:
            if not isinstance(marker, AiffMarker):
                raise ContainerError.invalid_parameter(
                    "markers",
                    f"expected AiffMarker, got {type(marker).__name__}",
                )
        object.__setattr__(self, "markers", tuple(markers_seq))


def decode_extended_80(raw: bytes | bytearray | memoryview) -> int:
    """Safely decode an 80-bit IEEE 754 big-endian extended float sample rate.

    Rejects negative sign, ``NaN``, ``±Inf``, zero, subnormals, unnormalized
    mantissas (integer bit 63 == 0), fractional rates, and out-of-range rates.
    """
    if not isinstance(raw, (bytes, bytearray, memoryview)):
        raise ContainerError.invalid_parameter(
            "sample_rate", "expected 10-byte buffer"
        )
    mv = memoryview(raw)
    if len(mv) != 10:
        raise ContainerError.invalid_parameter(
            "sample_rate", f"expected 10 bytes, got {len(mv)}"
        )
    sign = (mv[0] >> 7) & 1
    if sign != 0:
        raise ContainerError.invalid_parameter(
            "sample_rate", "80-bit extended sample rate cannot be negative"
        )
    exp = ((mv[0] & 0x7F) << 8) | mv[1]
    mant = struct.unpack_from(">Q", mv, 2)[0]

    if exp == 0x7FFF:
        raise ContainerError.invalid_parameter(
            "sample_rate", "80-bit extended sample rate is NaN or Inf"
        )
    if exp == 0:
        raise ContainerError.invalid_parameter(
            "sample_rate", "80-bit extended sample rate is zero or subnormal"
        )
    if (mant >> 63) == 0:
        raise ContainerError.invalid_parameter(
            "sample_rate",
            "80-bit extended sample rate has unnormalized mantissa",
        )

    unbiased_exp = exp - 16_383
    if unbiased_exp < 12 or unbiased_exp > 18:
        raise ContainerError.invalid_parameter(
            "sample_rate",
            f"80-bit extended exponent {unbiased_exp} out of [12, 18]",
        )
    shift = 63 - unbiased_exp  # strictly in 45..=51
    int_part = mant >> shift
    frac_mask = (1 << shift) - 1
    if (mant & frac_mask) != 0:
        raise ContainerError.invalid_parameter(
            "sample_rate",
            "80-bit extended sample rate must be an exact integer Hz value",
        )
    return validate_sample_rate(int_part)


def encode_extended_80(sample_rate_hz: int) -> bytes:
    """Encode validated sample rate ``[8000, 384000]`` to 80-bit IEEE 754 bytes."""
    rate = validate_sample_rate(sample_rate_hz)
    unbiased_exp = rate.bit_length() - 1
    lz = 63 - unbiased_exp
    exp = 16_383 + unbiased_exp
    mant = rate << lz
    return struct.pack(">HQ", exp & 0x7FFF, mant)


@dataclass(frozen=True, slots=True)
class _CommInfo:
    channels: int
    num_frames: int
    sample_size: int
    sample_rate_hz: int
    compression: AiffCompression


def _parse_comm(variant: AiffVariant, payload: memoryview) -> _CommInfo:
    min_len = 18 if variant is AiffVariant.AIFF else 22
    if len(payload) < min_len:
        raise ContainerError.truncated_input(
            "AIFF COMM chunk", min_len, len(payload)
        )
    if variant is AiffVariant.AIFF and len(payload) != 18:
        raise ContainerError.malformed_chunk(
            "COMM", f"AIFF COMM chunk must be 18 bytes, got {len(payload)}"
        )

    raw_ch, num_frames, raw_bits = struct.unpack_from(">hIh", payload, 0)
    if raw_ch <= 0:
        raise ContainerError.invalid_parameter(
            "channels", f"AIFF COMM channels must be >= 1, got {raw_ch}"
        )
    channels = validate_channel_count(raw_ch)
    if num_frames > MAX_FRAMES:
        raise ContainerError.limit_exceeded("MAX_FRAMES", num_frames, MAX_FRAMES)
    if raw_bits <= 0:
        raise ContainerError.invalid_parameter(
            "sample_size", f"AIFF COMM sample_size must be > 0, got {raw_bits}"
        )
    sample_size = raw_bits
    sample_rate_hz = decode_extended_80(payload[8:18])

    if variant is AiffVariant.AIFF:
        if sample_size not in (8, 16, 24, 32):
            raise ContainerError.unsupported_format(
                f"unsupported AIFF PCM sample_size {sample_size}"
            )
        compression = AiffCompression.NONE
    else:
        comp_tag = bytes(payload[18:22])
        if comp_tag == b"NONE":
            if sample_size not in (8, 16, 24, 32):
                raise ContainerError.unsupported_format(
                    f"unsupported AIFC NONE sample_size {sample_size}"
                )
            compression = AiffCompression.NONE
        elif comp_tag == b"sowt":
            if sample_size not in (8, 16, 24, 32):
                raise ContainerError.unsupported_format(
                    f"unsupported AIFC sowt sample_size {sample_size}"
                )
            compression = AiffCompression.SOWT
        elif comp_tag in (b"fl32", b"FL32"):
            if sample_size != 32:
                raise ContainerError.malformed_chunk(
                    "COMM", f"AIFC fl32 requires sample_size 32, got {sample_size}"
                )
            compression = AiffCompression.FL32
        elif comp_tag in (b"fl64", b"FL64"):
            if sample_size != 64:
                raise ContainerError.malformed_chunk(
                    "COMM", f"AIFC fl64 requires sample_size 64, got {sample_size}"
                )
            compression = AiffCompression.FL64
        else:
            raise ContainerError.unsupported_format(
                f"unsupported AIFC compression {comp_tag!r}"
            )
        if len(payload) > 22:
            p_len = payload[22]
            needed = 23 + p_len
            if needed > len(payload):
                raise ContainerError.truncated_input(
                    "AIFC compression name", needed, len(payload)
                )

    return _CommInfo(
        channels=channels,
        num_frames=num_frames,
        sample_size=sample_size,
        sample_rate_hz=sample_rate_hz,
        compression=compression,
    )


def _parse_mark(payload: memoryview) -> list[AiffMarker]:
    if len(payload) < 2:
        raise ContainerError.truncated_input("AIFF MARK chunk", 2, len(payload))
    count = struct.unpack_from(">H", payload, 0)[0]
    validate_label_count(0, count)
    markers: list[AiffMarker] = []
    pos = 2
    for _ in range(count):
        if pos + 7 > len(payload):
            raise ContainerError.truncated_input(
                "AIFF MARK entry", pos + 7, len(payload)
            )
        mid, position, p_len = struct.unpack_from(">HIB", payload, pos)
        str_start = pos + 7
        str_end = str_start + p_len
        if str_end > len(payload):
            raise ContainerError.truncated_input(
                "AIFF MARK marker name", str_end, len(payload)
            )
        try:
            name_str = bytes(payload[str_start:str_end]).decode("utf-8")
        except UnicodeDecodeError as exc:
            raise ContainerError.invalid_text(
                "AIFF MARK marker name", f"invalid UTF-8: {exc}"
            ) from exc
        validate_clean_text("AIFF MARK marker name", name_str)
        markers.append(AiffMarker(id=mid, position=position, name=name_str))
        pad = (1 + p_len) & 1
        pos = str_end + pad
        if pos > len(payload):
            raise ContainerError.truncated_input(
                "AIFF MARK marker padding", pos, len(payload)
            )
    return markers


def _parse_aiff_text(context: str, payload: memoryview) -> str:
    if len(payload) > MAX_TEXT_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_TEXT_BYTES", len(payload), MAX_TEXT_BYTES
        )
    try:
        text = bytes(payload).decode("utf-8")
    except UnicodeDecodeError as exc:
        raise ContainerError.invalid_text(
            context, f"invalid UTF-8: {exc}"
        ) from exc
    return validate_clean_text(context, text)


def parse_aiff(
    data: bytes | bytearray | memoryview,
    budget: WorkBudget | None = None,
) -> AiffFile:
    """Parse an ``AIFF`` or ``AIFC`` byte buffer into a validated ``AiffFile``."""
    mv = validate_bytes_input(data, "AIFF container")
    work = resolve_work_budget(budget)
    validate_container_bytes(len(mv))
    if len(mv) < 12:
        raise ContainerError.truncated_input("AIFF FORM header", 12, len(mv))
    magic = bytes(mv[0:4])
    if magic != _FORM_MAGIC:
        raise ContainerError.invalid_magic("FORM", magic)
    form_size = struct.unpack_from(">I", mv, 4)[0]
    if form_size < 4:
        raise ContainerError.malformed_chunk(
            "FORM", f"FORM size {form_size} < 4"
        )
    declared_total = form_size + 8
    if declared_total > len(mv):
        raise ContainerError.truncated_input(
            "FORM container", declared_total, len(mv)
        )
    container_len = declared_total
    form_type = bytes(mv[8:12])
    if form_type == _FORM_AIFF:
        variant = AiffVariant.AIFF
    elif form_type == _FORM_AIFC:
        variant = AiffVariant.AIFC
    else:
        raise ContainerError.invalid_magic("AIFF/AIFC", form_type)

    comm: _CommInfo | None = None
    ssnd_slice: tuple[int, int] | None = None
    markers: list[AiffMarker] | None = None
    name: str | None = None
    author: str | None = None
    chunk_count = 0
    offset = 12

    while offset < container_len:
        work.charge(1)
        chunk_count = validate_chunk_budget(chunk_count, 1).chunks
        if offset + 8 > len(mv):
            raise ContainerError.truncated_input(
                "AIFF chunk header", offset + 8, len(mv)
            )
        cid = bytes(mv[offset : offset + 4])
        payload_size = struct.unpack_from(">I", mv, offset + 4)[0]
        payload_end, next_off = checked_riff_chunk_end(
            offset, payload_size, container_len
        )
        payload_start = offset + 8
        payload = mv[payload_start:payload_end]

        if cid == b"COMM":
            if comm is not None:
                raise ContainerError.duplicate_chunk(cid)
            comm = _parse_comm(variant, payload)
        elif cid == b"SSND":
            if ssnd_slice is not None:
                raise ContainerError.duplicate_chunk(cid)
            if len(payload) < 8:
                raise ContainerError.truncated_input(
                    "AIFF SSND chunk", 8, len(payload)
                )
            ssnd_off = struct.unpack_from(">I", payload, 0)[0]
            audio_start_rel = 8 + ssnd_off
            if audio_start_rel > len(payload):
                raise ContainerError.out_of_bounds(
                    "SSND offset exceeds SSND chunk"
                )
            ssnd_slice = (
                payload_start + audio_start_rel,
                len(payload) - audio_start_rel,
            )
        elif cid == b"MARK":
            if markers is not None:
                raise ContainerError.duplicate_chunk(cid)
            markers = _parse_mark(payload)
        elif cid == b"NAME":
            if name is not None:
                raise ContainerError.duplicate_chunk(cid)
            name = _parse_aiff_text("AIFF NAME", payload)
        elif cid == b"AUTH":
            if author is not None:
                raise ContainerError.duplicate_chunk(cid)
            author = _parse_aiff_text("AIFF AUTH", payload)

        if next_off <= offset:
            raise ContainerError.malformed_chunk(
                cid.decode("latin1"), "zero-progress AIFF chunk"
            )
        offset = next_off

    if comm is None:
        raise ContainerError.malformed_chunk(
            "FORM", "missing required COMM chunk"
        )

    bps = comm.sample_size // 8
    expected_audio_bytes = validate_audio_frame_bytes(
        comm.num_frames, comm.channels, bps
    ).bytes
    frame_count = comm.num_frames

    if frame_count == 0:
        audio_bytes = mv[0:0]
    else:
        if ssnd_slice is None:
            raise ContainerError.malformed_chunk(
                "FORM", "missing required SSND chunk"
            )
        audio_start, audio_len = ssnd_slice
        needed = checked_alloc_len(expected_audio_bytes, "AIFF audio payload")
        if audio_len < needed:
            raise ContainerError.truncated_input(
                "AIFF SSND audio data", needed, audio_len
            )
        audio_bytes = mv[audio_start : audio_start + needed]

    work.charge(frame_count * comm.channels + 1)
    samples = _decode_aiff_samples(comm, audio_bytes)

    return AiffFile(
        variant=variant,
        compression=comm.compression,
        sample_rate_hz=comm.sample_rate_hz,
        name=name,
        author=author,
        markers=tuple(markers) if markers is not None else (),
        samples=samples,
    )


def _decode_aiff_samples(
    comm: _CommInfo, audio_bytes: memoryview
) -> AudioSamples:
    frames = comm.num_frames
    channels = comm.channels
    if comm.compression in (AiffCompression.NONE, AiffCompression.SOWT):
        le = comm.compression is AiffCompression.SOWT
        chs: list[list[int]] = [[] for _ in range(channels)]
        pos = 0
        if comm.sample_size == 8:
            for _ in range(frames):
                for c in range(channels):
                    chs[c].append(struct.unpack_from(">b", audio_bytes, pos)[0])
                    pos += 1
        elif comm.sample_size == 16:
            fmt = "<h" if le else ">h"
            for _ in range(frames):
                for c in range(channels):
                    chs[c].append(struct.unpack_from(fmt, audio_bytes, pos)[0])
                    pos += 2
        elif comm.sample_size == 24:
            for _ in range(frames):
                for c in range(channels):
                    if le:
                        b0, b1, b2 = (
                            audio_bytes[pos + 2],
                            audio_bytes[pos + 1],
                            audio_bytes[pos],
                        )
                    else:
                        b0, b1, b2 = (
                            audio_bytes[pos],
                            audio_bytes[pos + 1],
                            audio_bytes[pos + 2],
                        )
                    sign_ext = 0xFF if (b0 & 0x80) != 0 else 0x00
                    chs[c].append(
                        struct.unpack(">i", bytes((sign_ext, b0, b1, b2)))[0]
                    )
                    pos += 3
        else:
            fmt = "<i" if le else ">i"
            for _ in range(frames):
                for c in range(channels):
                    chs[c].append(struct.unpack_from(fmt, audio_bytes, pos)[0])
                    pos += 4
        return AudioSamples.int_pcm(comm.sample_size, chs)
    if comm.compression is AiffCompression.FL32:
        fchs: list[list[float]] = [[] for _ in range(channels)]
        pos = 0
        for _ in range(frames):
            for c in range(channels):
                fchs[c].append(
                    validate_finite_f32(
                        struct.unpack_from(">f", audio_bytes, pos)[0]
                    )
                )
                pos += 4
        return AudioSamples.float32(fchs)
    fchs = [[] for _ in range(channels)]
    pos = 0
    for _ in range(frames):
        for c in range(channels):
            fchs[c].append(
                validate_finite_f64(
                    struct.unpack_from(">d", audio_bytes, pos)[0]
                )
            )
            pos += 8
    return AudioSamples.float64(fchs)


def _push_iff_chunk(out: bytearray, cid: bytes, payload: bytes) -> None:
    if len(payload) > U32_MAX:
        raise ContainerError.arithmetic_overflow("AIFF chunk size")
    out.extend(cid)
    out.extend(struct.pack(">I", len(payload)))
    out.extend(payload)
    if (len(payload) & 1) == 1:
        out.append(0)


def encode_aiff(file: AiffFile, budget: WorkBudget | None = None) -> bytes:
    """Encode an ``AiffFile`` into canonical ``AIFF`` or ``AIFC`` bytes."""
    if not isinstance(file, AiffFile):
        raise ContainerError.invalid_parameter("file", "expected AiffFile")
    if not isinstance(file.variant, AiffVariant):
        raise ContainerError.invalid_parameter(
            "variant", "expected AiffVariant"
        )
    if not isinstance(file.compression, AiffCompression):
        raise ContainerError.invalid_parameter(
            "compression", "expected AiffCompression"
        )
    work = resolve_work_budget(budget)
    sr_bytes = encode_extended_80(file.sample_rate_hz)
    channels, frame_count = file.samples.dimensions()
    if frame_count > U32_MAX:
        raise ContainerError.limit_exceeded("MAX_FRAMES", frame_count, MAX_FRAMES)

    if (
        file.variant is AiffVariant.AIFF
        and file.compression is not AiffCompression.NONE
    ):
        raise ContainerError.invalid_parameter(
            "compression", "plain AIFF requires AiffCompression.NONE"
        )

    sample_size = _resolve_aiff_sample_size(file.compression, file.samples)
    bps = sample_size // 8
    audio_bytes = validate_audio_frame_bytes(frame_count, channels, bps).bytes
    audio_len = checked_alloc_len(audio_bytes, "AIFF SSND audio")
    work.charge(frame_count * channels + 1)

    body = bytearray()
    body.extend(
        _FORM_AIFF if file.variant is AiffVariant.AIFF else _FORM_AIFC
    )

    comm_payload = bytearray(struct.pack(">hIh", channels, frame_count, sample_size))
    comm_payload.extend(sr_bytes)
    if file.variant is AiffVariant.AIFC:
        comm_payload.extend(file.compression.fourcc())
        cname_map = {
            AiffCompression.NONE: b"not compressed",
            AiffCompression.SOWT: b"little-endian",
            AiffCompression.FL32: b"32-bit float",
            AiffCompression.FL64: b"64-bit float",
        }
        cname = cname_map[file.compression]
        comm_payload.append(len(cname))
        comm_payload.extend(cname)
        if ((1 + len(cname)) & 1) == 1:
            comm_payload.append(0)
    _push_iff_chunk(body, b"COMM", bytes(comm_payload))

    if file.name is not None:
        validate_clean_text("AIFF NAME", file.name)
        _push_iff_chunk(body, b"NAME", file.name.encode("utf-8"))
    if file.author is not None:
        validate_clean_text("AIFF AUTH", file.author)
        _push_iff_chunk(body, b"AUTH", file.author.encode("utf-8"))

    markers_seq = validate_sequence_bounds(
        file.markers, "MAX_LABELS", MAX_LABELS
    )
    if markers_seq:
        mark_payload = bytearray(struct.pack(">H", len(markers_seq)))
        for idx, m in enumerate(markers_seq):
            if not isinstance(m, AiffMarker):
                raise ContainerError.invalid_parameter(
                    f"markers[{idx}]", "expected AiffMarker"
                )
            validate_clean_text("AIFF MARK marker name", m.name)
            nb = m.name.encode("utf-8")
            if len(nb) > 255:
                raise ContainerError.limit_exceeded(
                    "AIFF_PASCAL_STRING", len(nb), 255
                )
            mark_payload.extend(struct.pack(">HIB", m.id, m.position, len(nb)))
            mark_payload.extend(nb)
            if ((1 + len(nb)) & 1) == 1:
                mark_payload.append(0)
        _push_iff_chunk(body, b"MARK", bytes(mark_payload))

    ssnd_payload_len = 8 + audio_len
    if ssnd_payload_len > U32_MAX:
        raise ContainerError.arithmetic_overflow("AIFF SSND size u32")
    body.extend(b"SSND")
    body.extend(struct.pack(">III", ssnd_payload_len, 0, 0))
    _encode_aiff_samples(
        body, file.compression, sample_size, file.samples, channels, frame_count
    )
    if (ssnd_payload_len & 1) == 1:
        body.append(0)

    total_bytes = len(body) + 8
    validate_container_bytes(total_bytes)
    if len(body) > U32_MAX:
        raise ContainerError.arithmetic_overflow("AIFF FORM size")

    out = bytearray(8 + len(body))
    out[0:4] = _FORM_MAGIC
    struct.pack_into(">I", out, 4, len(body))
    out[8:] = body
    return bytes(out)


def _resolve_aiff_sample_size(
    compression: AiffCompression, samples: AudioSamples
) -> int:
    if compression in (AiffCompression.NONE, AiffCompression.SOWT):
        if samples.kind != "int" or samples.bits_per_sample not in (
            8,
            16,
            24,
            32,
        ):
            if samples.kind == "int":
                raise ContainerError.unsupported_format(
                    f"unsupported AIFF bit depth {samples.bits_per_sample}"
                )
            raise ContainerError.invalid_parameter(
                "samples",
                "AudioSamples variant does not match AiffCompression",
            )
        return samples.bits_per_sample
    if compression is AiffCompression.FL32 and samples.kind == "float32":
        return 32
    if compression is AiffCompression.FL64 and samples.kind == "float64":
        return 64
    raise ContainerError.invalid_parameter(
        "samples", "AudioSamples variant does not match AiffCompression"
    )


def _encode_aiff_samples(
    body: bytearray,
    compression: AiffCompression,
    sample_size: int,
    samples: AudioSamples,
    channels: int,
    frame_count: int,
) -> None:
    chs = samples.channels
    if compression in (AiffCompression.NONE, AiffCompression.SOWT):
        le = compression is AiffCompression.SOWT
        if sample_size == 8:
            for f in range(frame_count):
                for c in range(channels):
                    body.extend(struct.pack(">b", int(chs[c][f])))
        elif sample_size == 16:
            fmt = "<h" if le else ">h"
            for f in range(frame_count):
                for c in range(channels):
                    body.extend(struct.pack(fmt, int(chs[c][f])))
        elif sample_size == 24:
            for f in range(frame_count):
                for c in range(channels):
                    b = struct.pack(">i", int(chs[c][f]))
                    if le:
                        body.extend((b[3], b[2], b[1]))
                    else:
                        body.extend(b[1:4])
        else:
            fmt = "<i" if le else ">i"
            for f in range(frame_count):
                for c in range(channels):
                    body.extend(struct.pack(fmt, int(chs[c][f])))
    elif compression is AiffCompression.FL32:
        for f in range(frame_count):
            for c in range(channels):
                body.extend(struct.pack(">f", validate_finite_f32(chs[c][f])))
    else:
        for f in range(frame_count):
            for c in range(channels):
                body.extend(struct.pack(">d", validate_finite_f64(chs[c][f])))
