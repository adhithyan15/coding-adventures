"""Sun/NeXT AU / ``.snd`` container parser and encoder (``AUD06``).

Layout (all header integers big-endian):
- ``0..4``: magic ``b".snd"``
- ``4..8``: ``data_offset`` (``>= 24``)
- ``8..12``: ``data_size`` (``0xFFFF_FFFF`` = unspecified, bounded by input len)
- ``12..16``: ``encoding`` (1=mu-law, 2=S8, 3=S16, 4=S24, 5=S32, 6=F32, 7=F64, 27=A-law)
- ``16..20``: ``sample_rate_hz`` (``[8000, 384000]``)
- ``20..24``: ``channels`` (``1..=16``)
- ``24..data_offset``: optional NUL-padded UTF-8 annotation (``<= MAX_TEXT_BYTES``)
"""

from __future__ import annotations

import struct
from dataclasses import dataclass
from enum import Enum

from audio_containers.error import (
    MAX_CHANNELS,
    MAX_FRAMES,
    MAX_TEXT_BYTES,
    AudioSamples,
    ContainerError,
    WorkBudget,
    checked_alloc_len,
    decode_nul_trimmed_text,
    resolve_work_budget,
    validate_bytes_input,
    validate_channel_count,
    validate_clean_text,
    validate_finite_f32,
    validate_finite_f64,
    validate_int_no_bool,
    validate_sample_rate,
)
from audio_containers.warrant_ops import (
    validate_au_header_bounds,
    validate_audio_frame_bytes,
    validate_container_bytes,
)

_AU_MAGIC: bytes = b".snd"
_AU_HEADER_SIZE: int = 24


class AuEncoding(Enum):
    """Supported Sun/NeXT AU encoding codes."""

    MU_LAW = 1
    PCM_S8 = 2
    PCM_S16 = 3
    PCM_S24 = 4
    PCM_S32 = 5
    IEEE_F32 = 6
    IEEE_F64 = 7
    A_LAW = 27

    @classmethod
    def from_code(cls, code: int) -> AuEncoding:
        """Decode the big-endian ``u32`` encoding field from an AU header."""
        c = validate_int_no_bool("encoding", code)
        for member in cls:
            if member.value == c:
                return member
        raise ContainerError.unsupported_format(
            f"unsupported AU encoding code {c}"
        )

    def code(self) -> int:
        """Return the canonical ``u32`` AU encoding code."""
        return self.value

    def bytes_per_sample(self) -> int:
        """Return bytes per encoded sample on disk."""
        if self in (AuEncoding.MU_LAW, AuEncoding.PCM_S8, AuEncoding.A_LAW):
            return 1
        if self is AuEncoding.PCM_S16:
            return 2
        if self is AuEncoding.PCM_S24:
            return 3
        if self in (AuEncoding.PCM_S32, AuEncoding.IEEE_F32):
            return 4
        return 8


@dataclass(frozen=True, slots=True)
class AuFile:
    """Decoded or encodable Sun/NeXT AU container."""

    sample_rate_hz: int
    encoding: AuEncoding
    annotation: str
    samples: AudioSamples

    def __post_init__(self) -> None:
        validate_sample_rate(self.sample_rate_hz)
        if not isinstance(self.encoding, AuEncoding):
            raise ContainerError.invalid_parameter(
                "encoding", "expected AuEncoding"
            )
        ann = validate_clean_text("AU annotation", self.annotation)
        ann_len = len(ann.encode("utf-8"))
        if ann_len > MAX_TEXT_BYTES:
            raise ContainerError.limit_exceeded(
                "MAX_TEXT_BYTES", ann_len, MAX_TEXT_BYTES
            )
        if not isinstance(self.samples, AudioSamples):
            raise ContainerError.invalid_parameter(
                "samples", "expected AudioSamples"
            )


def ulaw_to_linear(u_val: int) -> int:
    """Decode one ITU-T G.711 mu-law byte (``0..=255``) into signed 16-bit PCM."""
    uv = validate_int_no_bool("u_val", u_val)
    if uv < 0 or uv > 255:
        raise ContainerError.invalid_parameter(
            "u_val", f"byte {uv} out of [0, 255]"
        )
    u = (~uv) & 0xFF
    sign = u & 0x80
    exponent = (u >> 4) & 0x07
    mantissa = u & 0x0F
    sample = ((mantissa << 3) + 0x84) << exponent
    sample -= 0x84
    return -sample if sign != 0 else sample


def linear_to_ulaw(sample: int) -> int:
    """Encode signed 16-bit linear PCM (``-32768..=32767``) into G.711 mu-law."""
    s = validate_int_no_bool("sample", sample)
    if s < -32_768 or s > 32_767:
        raise ContainerError.invalid_parameter(
            "sample", f"mu-law input sample {s} out of i16 range"
        )
    bias = 0x84
    clip = 32_635
    sign = 0x80 if s < 0 else 0x00
    mag = min(abs(s), clip) + bias
    exponent = 7
    exp_mask = 0x4000
    while exponent > 0 and (mag & exp_mask) == 0:
        exponent -= 1
        exp_mask >>= 1
    mantissa = (mag >> (exponent + 3)) & 0x0F
    return (~(sign | (exponent << 4) | mantissa)) & 0xFF


def alaw_to_linear(a_val: int) -> int:
    """Decode one ITU-T G.711 A-law byte (``0..=255``) into signed 16-bit PCM."""
    av = validate_int_no_bool("a_val", a_val)
    if av < 0 or av > 255:
        raise ContainerError.invalid_parameter(
            "a_val", f"byte {av} out of [0, 255]"
        )
    a = av ^ 0x55
    sign = a & 0x80
    exponent = (a >> 4) & 0x07
    mantissa = a & 0x0F
    if exponent == 0:
        sample = (mantissa << 4) + 8
    else:
        sample = ((mantissa << 4) + 0x108) << (exponent - 1)
    return sample if sign != 0 else -sample


def linear_to_alaw(sample: int) -> int:
    """Encode signed 16-bit linear PCM (``-32768..=32767``) into G.711 A-law."""
    s = validate_int_no_bool("sample", sample)
    if s < -32_768 or s > 32_767:
        raise ContainerError.invalid_parameter(
            "sample", f"A-law input sample {s} out of i16 range"
        )
    mask = 0xD5 if s >= 0 else 0x55
    mag = (-s - 1) if s < 0 else s
    if mag > 32_767:
        mag = 32_767
    if mag < 256:
        aval = mag >> 4
    else:
        exponent = 7
        exp_mask = 0x4000
        while exponent > 1 and (mag & exp_mask) == 0:
            exponent -= 1
            exp_mask >>= 1
        mantissa = (mag >> (exponent + 3)) & 0x0F
        aval = (exponent << 4) | mantissa
    return (aval ^ mask) & 0xFF


def parse_au(
    data: bytes | bytearray | memoryview,
    budget: WorkBudget | None = None,
) -> AuFile:
    """Parse an AU / ``.snd`` byte buffer into a validated ``AuFile``."""
    mv = validate_bytes_input(data, "AU container")
    work = resolve_work_budget(budget)
    validate_container_bytes(len(mv))
    if len(mv) < _AU_HEADER_SIZE:
        raise ContainerError.truncated_input(
            "AU header", _AU_HEADER_SIZE, len(mv)
        )
    magic = bytes(mv[0:4])
    if magic != _AU_MAGIC:
        raise ContainerError.invalid_magic(".snd", magic)

    data_offset, raw_data_size, enc_code, raw_sr, channels_u32 = (
        struct.unpack_from(">IIIII", mv, 4)
    )
    encoding = AuEncoding.from_code(enc_code)
    sample_rate_hz = validate_sample_rate(raw_sr)
    if channels_u32 > MAX_CHANNELS:
        raise ContainerError.limit_exceeded(
            "MAX_CHANNELS", channels_u32, MAX_CHANNELS
        )
    channels = validate_channel_count(channels_u32)

    off, data_len = validate_au_header_bounds(
        data_offset, raw_data_size, len(mv)
    )
    checked_alloc_len(off, "AU data_offset")
    checked_alloc_len(data_len, "AU data_size")

    ann_len = off - _AU_HEADER_SIZE
    if ann_len > MAX_TEXT_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_TEXT_BYTES", ann_len, MAX_TEXT_BYTES
        )
    annotation = decode_nul_trimmed_text(
        "AU annotation", mv[_AU_HEADER_SIZE:off]
    )

    bps = encoding.bytes_per_sample()
    frame_bytes = channels * bps
    if data_len % frame_bytes != 0:
        raise ContainerError.malformed_chunk(
            ".snd",
            f"data_size {data_len} is not a multiple of frame stride {frame_bytes}",
        )
    frame_count = data_len // frame_bytes
    if frame_count > MAX_FRAMES:
        raise ContainerError.limit_exceeded("MAX_FRAMES", frame_count, MAX_FRAMES)

    work.charge(frame_count * channels + 1)
    data_end = off + data_len
    if data_end > len(mv):
        raise ContainerError.truncated_input("AU audio data", data_end, len(mv))
    payload = mv[off:data_end]

    if encoding in (
        AuEncoding.MU_LAW,
        AuEncoding.A_LAW,
        AuEncoding.PCM_S8,
        AuEncoding.PCM_S16,
        AuEncoding.PCM_S24,
        AuEncoding.PCM_S32,
    ):
        chs: list[list[int]] = [[] for _ in range(channels)]
        pos = 0
        if encoding is AuEncoding.MU_LAW:
            for _ in range(frame_count):
                for c in range(channels):
                    chs[c].append(ulaw_to_linear(payload[pos]))
                    pos += 1
            bits = 16
        elif encoding is AuEncoding.A_LAW:
            for _ in range(frame_count):
                for c in range(channels):
                    chs[c].append(alaw_to_linear(payload[pos]))
                    pos += 1
            bits = 16
        elif encoding is AuEncoding.PCM_S8:
            for _ in range(frame_count):
                for c in range(channels):
                    chs[c].append(struct.unpack_from(">b", payload, pos)[0])
                    pos += 1
            bits = 8
        elif encoding is AuEncoding.PCM_S16:
            for _ in range(frame_count):
                for c in range(channels):
                    chs[c].append(struct.unpack_from(">h", payload, pos)[0])
                    pos += 2
            bits = 16
        elif encoding is AuEncoding.PCM_S24:
            for _ in range(frame_count):
                for c in range(channels):
                    b0 = payload[pos]
                    sign_ext = 0xFF if (b0 & 0x80) != 0 else 0x00
                    val = struct.unpack(
                        ">i", bytes((sign_ext, b0, payload[pos + 1], payload[pos + 2]))
                    )[0]
                    chs[c].append(val)
                    pos += 3
            bits = 24
        else:
            for _ in range(frame_count):
                for c in range(channels):
                    chs[c].append(struct.unpack_from(">i", payload, pos)[0])
                    pos += 4
            bits = 32
        samples = AudioSamples.int_pcm(bits, chs)
    elif encoding is AuEncoding.IEEE_F32:
        fchs: list[list[float]] = [[] for _ in range(channels)]
        pos = 0
        for _ in range(frame_count):
            for c in range(channels):
                raw = struct.unpack_from(">f", payload, pos)[0]
                fchs[c].append(validate_finite_f32(raw))
                pos += 4
        samples = AudioSamples.float32(fchs)
    else:
        fchs = [[] for _ in range(channels)]
        pos = 0
        for _ in range(frame_count):
            for c in range(channels):
                raw = struct.unpack_from(">d", payload, pos)[0]
                fchs[c].append(validate_finite_f64(raw))
                pos += 8
        samples = AudioSamples.float64(fchs)

    return AuFile(
        sample_rate_hz=sample_rate_hz,
        encoding=encoding,
        annotation=annotation,
        samples=samples,
    )


def encode_au(file: AuFile, budget: WorkBudget | None = None) -> bytes:
    """Encode an ``AuFile`` into canonical big-endian ``.snd`` bytes."""
    if not isinstance(file, AuFile):
        raise ContainerError.invalid_parameter("file", "expected AuFile")
    if not isinstance(file.encoding, AuEncoding):
        raise ContainerError.invalid_parameter(
            "encoding", "expected AuEncoding"
        )
    work = resolve_work_budget(budget)
    sample_rate_hz = validate_sample_rate(file.sample_rate_hz)
    channels, frame_count = file.samples.dimensions()
    validate_clean_text("AU annotation", file.annotation)

    ann_bytes = file.annotation.encode("utf-8")
    if not ann_bytes:
        padded_ann_len = 0
    else:
        raw_len = len(ann_bytes) + 1
        padded_ann_len = (raw_len + 3) & ~3
        if padded_ann_len > MAX_TEXT_BYTES:
            raise ContainerError.limit_exceeded(
                "MAX_TEXT_BYTES", padded_ann_len, MAX_TEXT_BYTES
            )

    data_offset = _AU_HEADER_SIZE + padded_ann_len
    bps = file.encoding.bytes_per_sample()
    data_bytes = validate_audio_frame_bytes(frame_count, channels, bps).bytes
    total_len = checked_alloc_len(data_offset + data_bytes, "AU total length")
    work.charge(frame_count * channels + 1)

    _validate_au_sample_match(file.encoding, file.samples)

    out = bytearray(total_len)
    out[0:4] = _AU_MAGIC
    struct.pack_into(
        ">IIIII",
        out,
        4,
        data_offset,
        data_bytes,
        file.encoding.code(),
        sample_rate_hz,
        channels,
    )
    if ann_bytes:
        out[_AU_HEADER_SIZE : _AU_HEADER_SIZE + len(ann_bytes)] = ann_bytes

    pos = data_offset
    chs = file.samples.channels
    if file.encoding is AuEncoding.MU_LAW:
        for f in range(frame_count):
            for c in range(channels):
                out[pos] = linear_to_ulaw(int(chs[c][f]))
                pos += 1
    elif file.encoding is AuEncoding.A_LAW:
        for f in range(frame_count):
            for c in range(channels):
                out[pos] = linear_to_alaw(int(chs[c][f]))
                pos += 1
    elif file.encoding is AuEncoding.PCM_S8:
        for f in range(frame_count):
            for c in range(channels):
                struct.pack_into(">b", out, pos, int(chs[c][f]))
                pos += 1
    elif file.encoding is AuEncoding.PCM_S16:
        for f in range(frame_count):
            for c in range(channels):
                struct.pack_into(">h", out, pos, int(chs[c][f]))
                pos += 2
    elif file.encoding is AuEncoding.PCM_S24:
        for f in range(frame_count):
            for c in range(channels):
                b = struct.pack(">i", int(chs[c][f]))
                out[pos : pos + 3] = b[1:4]
                pos += 3
    elif file.encoding is AuEncoding.PCM_S32:
        for f in range(frame_count):
            for c in range(channels):
                struct.pack_into(">i", out, pos, int(chs[c][f]))
                pos += 4
    elif file.encoding is AuEncoding.IEEE_F32:
        for f in range(frame_count):
            for c in range(channels):
                struct.pack_into(
                    ">f", out, pos, validate_finite_f32(chs[c][f])
                )
                pos += 4
    else:
        for f in range(frame_count):
            for c in range(channels):
                struct.pack_into(
                    ">d", out, pos, validate_finite_f64(chs[c][f])
                )
                pos += 8
    return bytes(out)


def _validate_au_sample_match(
    encoding: AuEncoding, samples: AudioSamples
) -> None:
    if encoding in (AuEncoding.MU_LAW, AuEncoding.A_LAW, AuEncoding.PCM_S16):
        ok = samples.kind == "int" and samples.bits_per_sample == 16
    elif encoding is AuEncoding.PCM_S8:
        ok = samples.kind == "int" and samples.bits_per_sample == 8
    elif encoding is AuEncoding.PCM_S24:
        ok = samples.kind == "int" and samples.bits_per_sample == 24
    elif encoding is AuEncoding.PCM_S32:
        ok = samples.kind == "int" and samples.bits_per_sample == 32
    elif encoding is AuEncoding.IEEE_F32:
        ok = samples.kind == "float32"
    else:
        ok = samples.kind == "float64"
    if not ok:
        raise ContainerError.invalid_parameter(
            "samples", "AudioSamples variant does not match AuEncoding"
        )
