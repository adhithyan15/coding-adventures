"""Lossless FLAC subset parser and encoder (``AUD06``).

Pure-Python stdlib implementation with zero regular expressions, zero recursion,
bounded work/loop counters, checked integer predictor arithmetic, CRC-8 frame
header verification, CRC-16 frame footer verification, and ``STREAMINFO`` MD5
verification/emission.

Supported subset features:
- ``fLaC`` stream marker + ``STREAMINFO`` + bounded metadata block traversal
- Frame headers with fixed/variable blocking, UTF-8 coded frame/sample
  numbers, standard/header-embedded block sizes & sample rates, CRC-8 check
- Channel assignments: independent (``1..=8`` channels), ``LEFT_SIDE``,
  ``RIGHT_SIDE``, ``MID_SIDE``
- Subframes: ``CONSTANT``, ``VERBATIM``, ``FIXED`` (``0..=4``), ``LPC`` (``1..=32``)
- Residual coding: ``RICE`` (4-bit param) and ``RICE2`` (5-bit param) with
  ``partition_order <= 15`` and unencoded escape blocks.
"""

from __future__ import annotations

import hashlib
import struct
from dataclasses import dataclass

from audio_containers.error import (
    MAX_CHUNKS,
    MAX_FLAC_BLOCK_SIZE,
    MAX_FRAMES,
    AudioSamples,
    ContainerError,
    WorkBudget,
    resolve_work_budget,
    validate_bytes_input,
    validate_channel_count,
    validate_int_no_bool,
    validate_sample_rate,
)
from audio_containers.warrant_ops import (
    validate_chunk_budget,
    validate_container_bytes,
    validate_flac_block_bounds,
    validate_flac_rice_partition,
)

_FLAC_MAGIC: bytes = b"fLaC"
_MAX_FLAC_CHANNELS: int = 8
_MAX_RICE_QUOTIENT: int = 1 << 20
_I64_MIN: int = -(1 << 63)
_I64_MAX: int = (1 << 63) - 1
_SUPPORTED_FLAC_BPS: frozenset[int] = frozenset({8, 12, 16, 20, 24})


def _build_crc8_table() -> tuple[int, ...]:
    table: list[int] = []
    for i in range(256):
        crc = i
        for _ in range(8):
            crc = ((crc << 1) ^ 0x07) & 0xFF if (crc & 0x80) != 0 else (crc << 1) & 0xFF
        table.append(crc)
    return tuple(table)


def _build_crc16_table() -> tuple[int, ...]:
    table: list[int] = []
    for i in range(256):
        crc = (i << 8) & 0xFFFF
        for _ in range(8):
            crc = (
                ((crc << 1) ^ 0x8005) & 0xFFFF
                if (crc & 0x8000) != 0
                else (crc << 1) & 0xFFFF
            )
        table.append(crc)
    return tuple(table)


_CRC8_TABLE: tuple[int, ...] = _build_crc8_table()
_CRC16_TABLE: tuple[int, ...] = _build_crc16_table()


def flac_crc8(data: bytes | bytearray | memoryview) -> int:
    """Compute FLAC CRC-8 (polynomial ``0x07``, MSB-first, init ``0``)."""
    mv = validate_bytes_input(data, "CRC-8 data")
    crc = 0
    for byte in mv:
        crc = _CRC8_TABLE[crc ^ byte]
    return crc


def flac_crc16(data: bytes | bytearray | memoryview) -> int:
    """Compute FLAC CRC-16 (polynomial ``0x8005``, MSB-first, init ``0``)."""
    mv = validate_bytes_input(data, "CRC-16 data")
    crc = 0
    for byte in mv:
        idx = ((crc >> 8) ^ byte) & 0xFF
        crc = ((crc << 8) ^ _CRC16_TABLE[idx]) & 0xFFFF
    return crc


def _compute_pcm_md5(
    channels: tuple[tuple[int, ...], ...] | list[list[int]],
    frame_count: int,
    bps: int,
) -> bytes:
    hasher = hashlib.md5()
    byte_width = (bps + 7) // 8
    buf = bytearray(byte_width)
    for f in range(frame_count):
        for ch in channels:
            le = int(ch[f]).to_bytes(4, "little", signed=True)
            buf[:] = le[:byte_width]
            hasher.update(buf)
    return hasher.digest()


class BitReader:
    """Pure-Python MSB-first bounded bitstream reader (**CWE-125 / CWE-835**)."""

    __slots__ = ("_data", "_byte_pos", "_bit_pos")

    def __init__(self, data: bytes | bytearray | memoryview) -> None:
        self._data = validate_bytes_input(data, "FLAC bitstream")
        self._byte_pos = 0
        self._bit_pos = 0

    def byte_pos(self) -> int:
        """Current byte cursor (only meaningful when byte-aligned)."""
        return self._byte_pos

    def remaining_bits(self) -> int:
        """Remaining bits available in the buffer."""
        total = len(self._data) * 8
        used = self._byte_pos * 8 + self._bit_pos
        return max(0, total - used)

    def read_bit(self) -> int:
        """Read one bit (``0`` or ``1``)."""
        if self._byte_pos >= len(self._data):
            raise ContainerError.truncated_input(
                "FLAC bitstream", self._byte_pos + 1, len(self._data)
            )
        b = self._data[self._byte_pos]
        bit = (b >> (7 - self._bit_pos)) & 1
        self._bit_pos += 1
        if self._bit_pos == 8:
            self._bit_pos = 0
            self._byte_pos += 1
        return bit

    def read_bits(self, n: int) -> int:
        """Read ``n`` unsigned bits (``0..=56``, MSB-first)."""
        width = validate_int_no_bool("bit_count", n)
        if width < 0 or width > 56:
            raise ContainerError.invalid_parameter(
                "bit_count", f"read_bits width {width} out of [0, 56]"
            )
        if width == 0:
            return 0
        remaining = width
        acc = 0
        while remaining > 0:
            if self._byte_pos >= len(self._data):
                raise ContainerError.truncated_input(
                    "FLAC bitstream", self._byte_pos + 1, len(self._data)
                )
            b = self._data[self._byte_pos]
            avail_in_byte = 8 - self._bit_pos
            take = min(remaining, avail_in_byte)
            shift_right = avail_in_byte - take
            mask = (1 << take) - 1
            bits = (b >> shift_right) & mask
            acc = (acc << take) | bits
            self._bit_pos += take
            if self._bit_pos == 8:
                self._bit_pos = 0
                self._byte_pos += 1
            remaining -= take
        return acc

    def read_signed_bits(self, n: int) -> int:
        """Read ``n`` two's-complement signed bits (``1..=33``)."""
        width = validate_int_no_bool("signed_bit_count", n)
        if width < 1 or width > 33:
            raise ContainerError.invalid_parameter(
                "signed_bit_count",
                f"read_signed_bits width {width} out of [1, 33]",
            )
        raw = self.read_bits(width)
        sign_bit = 1 << (width - 1)
        if (raw & sign_bit) != 0:
            return raw - (1 << width)
        return raw

    def read_aligned_u8(self) -> int:
        """Read one aligned byte; raises ``MalformedChunk`` if unaligned."""
        if self._bit_pos != 0:
            raise ContainerError.malformed_chunk(
                "FLAC frame", "unaligned byte read"
            )
        if self._byte_pos >= len(self._data):
            raise ContainerError.truncated_input(
                "FLAC aligned byte", self._byte_pos + 1, len(self._data)
            )
        b = self._data[self._byte_pos]
        self._byte_pos += 1
        return b

    def read_unary_zeros(self, max_zeros: int) -> int:
        """Count unary leading ``0`` bits before ``1``, capped at ``max_zeros``."""
        cap = validate_int_no_bool("max_zeros", max_zeros)
        count = 0
        while self._bit_pos != 0:
            if self.read_bit() == 1:
                return count
            count += 1
            if count > cap:
                raise ContainerError.limit_exceeded(
                    "MAX_RICE_QUOTIENT", count, cap
                )
        while True:
            if self._byte_pos >= len(self._data):
                raise ContainerError.truncated_input(
                    "FLAC bitstream", self._byte_pos + 1, len(self._data)
                )
            b = self._data[self._byte_pos]
            if b == 0:
                next_count = count + 8
                if next_count > cap:
                    raise ContainerError.limit_exceeded(
                        "MAX_RICE_QUOTIENT", cap + 1, cap
                    )
                count = next_count
                self._byte_pos += 1
            else:
                lz = 8 - b.bit_length()
                total = count + lz
                if total > cap:
                    raise ContainerError.limit_exceeded(
                        "MAX_RICE_QUOTIENT", total, cap
                    )
                consumed = lz + 1
                if consumed == 8:
                    self._byte_pos += 1
                else:
                    self._bit_pos = consumed
                return total

    def align_to_byte_zero_pad(self) -> None:
        """Align to the next byte boundary, rejecting non-zero padding bits."""
        if self._bit_pos == 0:
            return
        rem = 8 - self._bit_pos
        pad = self.read_bits(rem)
        if pad != 0:
            raise ContainerError.malformed_chunk(
                "FLAC frame", f"non-zero frame padding bits 0x{pad:x}"
            )


class BitWriter:
    """Pure-Python MSB-first bitstream writer."""

    __slots__ = ("_buf", "_acc", "_bit_pos")

    def __init__(self) -> None:
        self._buf = bytearray()
        self._acc = 0
        self._bit_pos = 0

    def bit_length(self) -> int:
        """Return total written bits so far."""
        return len(self._buf) * 8 + self._bit_pos

    def write_bits(self, val: int, n: int) -> None:
        """Write ``n`` bits (``0..=56``, MSB-first) from ``val``."""
        width = validate_int_no_bool("bit_count", n)
        if width < 0 or width > 56:
            raise ContainerError.invalid_parameter(
                "bit_count", f"write_bits width {width} out of [0, 56]"
            )
        v = validate_int_no_bool("val", val)
        if width == 0:
            if v != 0:
                raise ContainerError.invalid_parameter(
                    "val", "zero-width write_bits requires val == 0"
                )
            return
        max_val = (1 << width) - 1
        if v < 0 or v > max_val:
            raise ContainerError.invalid_parameter(
                "val",
                f"value {v} out of range [0, {max_val}] for width {width}",
            )
        remaining = width
        while remaining > 0:
            space = 8 - self._bit_pos
            take = min(remaining, space)
            shift = remaining - take
            mask = (1 << take) - 1
            chunk = (v >> shift) & mask
            self._acc |= chunk << (space - take)
            self._bit_pos += take
            if self._bit_pos == 8:
                self._buf.append(self._acc)
                self._acc = 0
                self._bit_pos = 0
            remaining -= take

    def write_signed_bits(self, val: int, n: int) -> None:
        """Write ``n`` two's-complement signed bits (``1..=33``)."""
        width = validate_int_no_bool("signed_bit_count", n)
        if width < 1 or width > 33:
            raise ContainerError.invalid_parameter(
                "signed_bit_count",
                f"write_signed_bits width {width} out of [1, 33]",
            )
        v = validate_int_no_bool("val", val)
        min_val = -(1 << (width - 1))
        max_val = (1 << (width - 1)) - 1
        if v < min_val or v > max_val:
            raise ContainerError.invalid_parameter(
                "val",
                f"signed value {v} out of [{min_val}, {max_val}] for width {width}",
            )
        mask = (1 << width) - 1
        self.write_bits(v & mask, width)

    def write_unary_zeros(self, zeros: int) -> None:
        """Write a Rice unary quotient (``zeros`` 0-bits followed by a 1-bit)."""
        left = validate_int_no_bool("zeros", zeros)
        if left < 0:
            raise ContainerError.invalid_parameter("zeros", "must be >= 0")
        while left >= 32:
            self.write_bits(0, 32)
            left -= 32
        if left > 0:
            self.write_bits(0, left)
        self.write_bits(1, 1)

    def align_to_byte(self) -> None:
        """Pad with zero bits to the next byte boundary."""
        if self._bit_pos != 0:
            self._buf.append(self._acc)
            self._acc = 0
            self._bit_pos = 0

    def into_bytes(self) -> bytes:
        """Pad to byte boundary and return accumulated bytes."""
        self.align_to_byte()
        return bytes(self._buf)


@dataclass(frozen=True, slots=True)
class StreamInfo:
    """Decoded FLAC ``STREAMINFO`` metadata block."""

    min_block_size: int
    max_block_size: int
    min_frame_size: int
    max_frame_size: int
    sample_rate_hz: int
    channels: int
    bits_per_sample: int
    total_samples: int
    md5: bytes

    def __post_init__(self) -> None:
        min_blk = validate_int_no_bool("min_block_size", self.min_block_size)
        max_blk = validate_int_no_bool("max_block_size", self.max_block_size)
        if min_blk < 16 or max_blk < min_blk:
            raise ContainerError.invalid_parameter(
                "block_size",
                f"invalid block size bounds min={min_blk} max={max_blk}",
            )
        if max_blk > MAX_FLAC_BLOCK_SIZE:
            raise ContainerError.limit_exceeded(
                "MAX_FLAC_BLOCK_SIZE", max_blk, MAX_FLAC_BLOCK_SIZE
            )
        for fname in ("min_frame_size", "max_frame_size"):
            fv = validate_int_no_bool(fname, getattr(self, fname))
            if fv < 0 or fv > 0xFF_FFFF:
                raise ContainerError.invalid_parameter(fname, "out of u24")
        validate_sample_rate(self.sample_rate_hz)
        ch = validate_channel_count(self.channels)
        if ch > _MAX_FLAC_CHANNELS:
            raise ContainerError.limit_exceeded(
                "MAX_FLAC_CHANNELS", ch, _MAX_FLAC_CHANNELS
            )
        bps = validate_int_no_bool("bits_per_sample", self.bits_per_sample)
        if bps not in _SUPPORTED_FLAC_BPS:
            raise ContainerError.unsupported_format(
                f"unsupported FLAC subset bits_per_sample {bps}"
            )
        total = validate_int_no_bool("total_samples", self.total_samples)
        if total < 0:
            raise ContainerError.invalid_parameter(
                "total_samples", "must be >= 0"
            )
        if total > MAX_FRAMES:
            raise ContainerError.limit_exceeded(
                "MAX_FRAMES", total, MAX_FRAMES
            )
        if not isinstance(self.md5, (bytes, bytearray)) or len(self.md5) != 16:
            raise ContainerError.invalid_parameter(
                "md5", "STREAMINFO md5 must be exactly 16 bytes"
            )
        object.__setattr__(self, "md5", bytes(self.md5))


@dataclass(frozen=True, slots=True)
class FlacFile:
    """Decoded or encodable FLAC subset container."""

    stream_info: StreamInfo
    samples: AudioSamples

    def __post_init__(self) -> None:
        if not isinstance(self.stream_info, StreamInfo):
            raise ContainerError.invalid_parameter(
                "stream_info", "expected StreamInfo"
            )
        if not isinstance(self.samples, AudioSamples):
            raise ContainerError.invalid_parameter(
                "samples", "expected AudioSamples"
            )


def _check_i64(val: int, context: str) -> int:
    if val < _I64_MIN or val > _I64_MAX:
        raise ContainerError.arithmetic_overflow(context)
    return val


def _check_sample_range(val: int, bps: int) -> int:
    min_v = -(1 << (bps - 1))
    max_v = (1 << (bps - 1)) - 1
    if val < min_v or val > max_v:
        raise ContainerError.arithmetic_overflow(
            "FLAC reconstructed sample exceeds bits_per_sample"
        )
    return val


def _parse_streaminfo(payload: memoryview) -> StreamInfo:
    if len(payload) != 34:
        raise ContainerError.malformed_chunk(
            "STREAMINFO",
            f"STREAMINFO must be 34 bytes, got {len(payload)}",
        )
    min_block_size, max_block_size = struct.unpack_from(">HH", payload, 0)
    if min_block_size < 16 or max_block_size < min_block_size:
        raise ContainerError.malformed_chunk(
            "STREAMINFO",
            f"invalid block size bounds min={min_block_size} max={max_block_size}",
        )
    if max_block_size > MAX_FLAC_BLOCK_SIZE:
        raise ContainerError.limit_exceeded(
            "MAX_FLAC_BLOCK_SIZE", max_block_size, MAX_FLAC_BLOCK_SIZE
        )
    min_frame_size = (payload[4] << 16) | (payload[5] << 8) | payload[6]
    max_frame_size = (payload[7] << 16) | (payload[8] << 8) | payload[9]
    packed = struct.unpack_from(">Q", payload, 10)[0]
    sample_rate_hz = validate_sample_rate((packed >> 44) & 0xF_FFFF)
    channels = ((packed >> 41) & 0x7) + 1
    validate_channel_count(channels)
    if channels > _MAX_FLAC_CHANNELS:
        raise ContainerError.limit_exceeded(
            "MAX_FLAC_CHANNELS", channels, _MAX_FLAC_CHANNELS
        )
    bps = ((packed >> 36) & 0x1F) + 1
    if bps not in _SUPPORTED_FLAC_BPS:
        raise ContainerError.unsupported_format(
            f"unsupported FLAC subset bits_per_sample {bps}"
        )
    total_samples = packed & ((1 << 36) - 1)
    if total_samples > MAX_FRAMES:
        raise ContainerError.limit_exceeded(
            "MAX_FRAMES", total_samples, MAX_FRAMES
        )
    md5 = bytes(payload[18:34])
    return StreamInfo(
        min_block_size=min_block_size,
        max_block_size=max_block_size,
        min_frame_size=min_frame_size,
        max_frame_size=max_frame_size,
        sample_rate_hz=sample_rate_hz,
        channels=channels,
        bits_per_sample=bps,
        total_samples=total_samples,
        md5=md5,
    )


def _read_utf8_u64(r: BitReader) -> int:
    first = r.read_aligned_u8()
    if (first & 0x80) == 0:
        return first
    if (first & 0xE0) == 0xC0:
        extra = 1
    elif (first & 0xF0) == 0xE0:
        extra = 2
    elif (first & 0xF8) == 0xF0:
        extra = 3
    elif (first & 0xFC) == 0xF8:
        extra = 4
    elif (first & 0xFE) == 0xFC:
        extra = 5
    elif first == 0xFE:
        extra = 6
    else:
        raise ContainerError.malformed_chunk(
            "FLAC frame header",
            f"invalid UTF-8 coded integer lead byte 0x{first:02x}",
        )
    mask = 0x01 if extra == 6 else ((1 << (6 - extra)) - 1)
    val = first & mask
    for _ in range(extra):
        cont = r.read_aligned_u8()
        if (cont & 0xC0) != 0x80:
            raise ContainerError.malformed_chunk(
                "FLAC frame header",
                f"invalid UTF-8 continuation byte 0x{cont:02x}",
            )
        val = (val << 6) | (cont & 0x3F)
    min_vals = {
        1: 1 << 7,
        2: 1 << 11,
        3: 1 << 16,
        4: 1 << 21,
        5: 1 << 26,
        6: 1 << 31,
    }
    if val < min_vals[extra]:
        raise ContainerError.malformed_chunk(
            "FLAC frame header",
            f"overlong UTF-8 coded integer {val} in {extra + 1} bytes",
        )
    return val


def _write_utf8_u64(out: bytearray, val: int) -> None:
    if val < 0x80:
        out.append(val)
    elif val < (1 << 11):
        out.extend((0xC0 | (val >> 6), 0x80 | (val & 0x3F)))
    elif val < (1 << 16):
        out.extend(
            (0xE0 | (val >> 12), 0x80 | ((val >> 6) & 0x3F), 0x80 | (val & 0x3F))
        )
    elif val < (1 << 21):
        out.extend(
            (
                0xF0 | (val >> 18),
                0x80 | ((val >> 12) & 0x3F),
                0x80 | ((val >> 6) & 0x3F),
                0x80 | (val & 0x3F),
            )
        )
    elif val < (1 << 26):
        out.extend(
            (
                0xF8 | (val >> 24),
                0x80 | ((val >> 18) & 0x3F),
                0x80 | ((val >> 12) & 0x3F),
                0x80 | ((val >> 6) & 0x3F),
                0x80 | (val & 0x3F),
            )
        )
    elif val < (1 << 31):
        out.extend(
            (
                0xFC | (val >> 30),
                0x80 | ((val >> 24) & 0x3F),
                0x80 | ((val >> 18) & 0x3F),
                0x80 | ((val >> 12) & 0x3F),
                0x80 | ((val >> 6) & 0x3F),
                0x80 | (val & 0x3F),
            )
        )
    elif val < (1 << 36):
        out.extend(
            (
                0xFE,
                0x80 | ((val >> 30) & 0x3F),
                0x80 | ((val >> 24) & 0x3F),
                0x80 | ((val >> 18) & 0x3F),
                0x80 | ((val >> 12) & 0x3F),
                0x80 | ((val >> 6) & 0x3F),
                0x80 | (val & 0x3F),
            )
        )
    else:
        raise ContainerError.limit_exceeded(
            "FLAC_UTF8_U36", val, (1 << 36) - 1
        )


def _decode_residual(
    r: BitReader,
    block_size: int,
    predictor_order: int,
    work: WorkBudget,
) -> list[int]:
    coding_method = r.read_bits(2)
    if coding_method == 0:
        param_bits = 4
    elif coding_method == 1:
        param_bits = 5
    else:
        raise ContainerError.unsupported_format(
            f"reserved FLAC residual coding method {coding_method}"
        )
    escape_param = (1 << param_bits) - 1
    partition_order = r.read_bits(4)
    part_count = validate_flac_rice_partition(
        block_size, predictor_order, partition_order
    ).partitions
    samples_per_part = block_size // part_count
    residuals: list[int] = []

    for p in range(part_count):
        count = (
            samples_per_part - predictor_order if p == 0 else samples_per_part
        )
        work.charge(count + 1)
        rice_param = r.read_bits(param_bits)
        if rice_param == escape_param:
            unencoded_bps = r.read_bits(5)
            for _ in range(count):
                v = 0 if unencoded_bps == 0 else r.read_signed_bits(unencoded_bps)
                residuals.append(v)
        else:
            k = rice_param
            for _ in range(count):
                q = r.read_unary_zeros(_MAX_RICE_QUOTIENT)
                work.charge(q + 1)
                rem = r.read_bits(k)
                folded = (q << k) | rem
                if folded > (1 << 64) - 1:
                    raise ContainerError.arithmetic_overflow(
                        "FLAC Rice quotient shift"
                    )
                signed = (
                    (folded >> 1)
                    if (folded & 1) == 0
                    else (-(folded >> 1) - 1)
                )
                residuals.append(_check_i64(signed, "FLAC Rice residual"))
    return residuals


def _decode_subframe(
    r: BitReader,
    block_size: int,
    channel_bps: int,
    work: WorkBudget,
) -> list[int]:
    if r.read_bit() != 0:
        raise ContainerError.malformed_chunk(
            "FLAC subframe", "subframe header leading padding bit must be 0"
        )
    subframe_type = r.read_bits(6)
    has_wasted = r.read_bit()
    if has_wasted == 1:
        w = r.read_unary_zeros(channel_bps) + 1
        if w >= channel_bps:
            raise ContainerError.malformed_chunk(
                "FLAC subframe", "wasted bits >= channel_bps"
            )
        wasted_bits = w
    else:
        wasted_bits = 0
    eff_bps = channel_bps - wasted_bits
    if eff_bps == 0 or eff_bps > 32:
        raise ContainerError.unsupported_format(
            f"invalid effective FLAC subframe bit depth {eff_bps}"
        )

    if subframe_type == 0:
        work.charge(block_size)
        val = r.read_signed_bits(eff_bps)
        out = [val] * block_size
    elif subframe_type == 1:
        work.charge(block_size)
        out = [r.read_signed_bits(eff_bps) for _ in range(block_size)]
    elif 8 <= subframe_type <= 12:
        order = subframe_type - 8
        validate_flac_block_bounds(block_size, order)
        out = [r.read_signed_bits(eff_bps) for _ in range(order)]
        res = _decode_residual(r, block_size, order, work)
        work.charge((block_size - order) * max(1, order))
        for r_val in res:
            i = len(out)
            if order == 0:
                pred = 0
            elif order == 1:
                pred = out[i - 1]
            elif order == 2:
                pred = _check_i64(
                    2 * out[i - 1] - out[i - 2], "FLAC FIXED order-2 predictor"
                )
            elif order == 3:
                pred = _check_i64(
                    3 * (out[i - 1] - out[i - 2]) + out[i - 3],
                    "FLAC FIXED order-3 predictor",
                )
            else:
                pred = _check_i64(
                    4 * (out[i - 1] + out[i - 3])
                    - 6 * out[i - 2]
                    - out[i - 4],
                    "FLAC FIXED order-4 predictor",
                )
            sample = _check_i64(pred + r_val, "FLAC FIXED reconstruction")
            out.append(_check_sample_range(sample, eff_bps))
    elif 32 <= subframe_type <= 63:
        order = (subframe_type - 32) + 1
        validate_flac_block_bounds(block_size, order)
        out = [r.read_signed_bits(eff_bps) for _ in range(order)]
        raw_prec = r.read_bits(4)
        if raw_prec == 15:
            raise ContainerError.malformed_chunk(
                "FLAC LPC", "invalid QLP precision 15 (0b1111)"
            )
        qlp_prec = raw_prec + 1
        qlp_shift = r.read_signed_bits(5)
        if qlp_shift < 0 or qlp_shift > 31:
            raise ContainerError.malformed_chunk(
                "FLAC LPC", f"invalid FLAC subset LPC shift {qlp_shift}"
            )
        coeffs = [r.read_signed_bits(qlp_prec) for _ in range(order)]
        res = _decode_residual(r, block_size, order, work)
        work.charge((block_size - order) * max(1, order))
        for r_val in res:
            i = len(out)
            acc = 0
            for j, c in enumerate(coeffs):
                acc = _check_i64(
                    acc + _check_i64(c * out[i - 1 - j], "FLAC LPC multiply"),
                    "FLAC LPC accumulate",
                )
            pred = acc >> qlp_shift
            sample = _check_i64(pred + r_val, "FLAC LPC reconstruction")
            out.append(_check_sample_range(sample, eff_bps))
    else:
        raise ContainerError.unsupported_format(
            f"reserved FLAC subframe type {subframe_type}"
        )

    if wasted_bits > 0:
        work.charge(block_size)
        for idx, v in enumerate(out):
            shifted = _check_i64(v << wasted_bits, "FLAC wasted bits restore")
            out[idx] = _check_sample_range(shifted, channel_bps)
    return out


def parse_flac(
    data: bytes | bytearray | memoryview,
    budget: WorkBudget | None = None,
) -> FlacFile:
    """Parse a lossless FLAC subset stream into a validated ``FlacFile``."""
    mv = validate_bytes_input(data, "FLAC container")
    work = resolve_work_budget(budget)
    validate_container_bytes(len(mv))
    if len(mv) < 42:
        raise ContainerError.truncated_input("FLAC header", 42, len(mv))
    magic = bytes(mv[0:4])
    if magic != _FLAC_MAGIC:
        raise ContainerError.invalid_magic("fLaC", magic)

    pos = 4
    block_count = 0
    stream_info: StreamInfo | None = None

    while True:
        work.charge(1)
        block_count = validate_chunk_budget(block_count, 1).chunks
        if block_count > MAX_CHUNKS:
            raise ContainerError.limit_exceeded(
                "MAX_CHUNKS", block_count, MAX_CHUNKS
            )
        if pos + 4 > len(mv):
            raise ContainerError.truncated_input(
                "FLAC metadata block header", pos + 4, len(mv)
            )
        header = mv[pos]
        is_last = (header & 0x80) != 0
        block_type = header & 0x7F
        if block_type == 127:
            raise ContainerError.malformed_chunk(
                "FLAC metadata", "invalid metadata block type 127"
            )
        block_len = (mv[pos + 1] << 16) | (mv[pos + 2] << 8) | mv[pos + 3]
        payload_start = pos + 4
        payload_end = payload_start + block_len
        if payload_end > len(mv):
            raise ContainerError.truncated_input(
                "FLAC metadata block payload", payload_end, len(mv)
            )
        if block_type == 0:
            if stream_info is not None:
                raise ContainerError.duplicate_chunk(b"STMI")
            stream_info = _parse_streaminfo(mv[payload_start:payload_end])
        elif stream_info is None:
            raise ContainerError.malformed_chunk(
                "STREAMINFO",
                "STREAMINFO must be the first FLAC metadata block",
            )
        pos = payload_end
        if is_last:
            break

    if stream_info is None:
        raise ContainerError.malformed_chunk(
            "FLAC", "missing STREAMINFO metadata block"
        )

    channels = stream_info.channels
    decoded_channels: list[list[int]] = [[] for _ in range(channels)]
    total_decoded_frames = 0

    while pos < len(mv):
        work.charge(1)
        frame_start = pos
        r = BitReader(mv[frame_start:])

        sync = r.read_bits(14)
        if sync != 0x3FFE:
            b1 = mv[frame_start + 1] if frame_start + 1 < len(mv) else 0
            raise ContainerError.invalid_magic(
                "FLAC sync 0x3FFE", bytes((mv[frame_start], b1, 0, 0))
            )
        if r.read_bit() != 0:
            raise ContainerError.malformed_chunk(
                "FLAC frame header", "frame header reserved bit must be 0"
            )
        _variable_block = r.read_bit()
        bs_code = r.read_bits(4)
        sr_code = r.read_bits(4)
        ch_code = r.read_bits(4)
        bps_code = r.read_bits(3)
        if r.read_bit() != 0:
            raise ContainerError.malformed_chunk(
                "FLAC frame header",
                "frame header trailing reserved bit must be 0",
            )

        _read_utf8_u64(r)
        block_size = _decode_block_size(r, bs_code)
        if block_size > MAX_FLAC_BLOCK_SIZE:
            raise ContainerError.limit_exceeded(
                "MAX_FLAC_BLOCK_SIZE", block_size, MAX_FLAC_BLOCK_SIZE
            )
        if block_size > stream_info.max_block_size:
            raise ContainerError.malformed_chunk(
                "FLAC frame header",
                f"frame block_size {block_size} exceeds STREAMINFO "
                f"max_block_size {stream_info.max_block_size}",
            )

        frame_sr = _decode_frame_sr(r, sr_code, stream_info.sample_rate_hz)
        validate_sample_rate(frame_sr)
        if frame_sr != stream_info.sample_rate_hz:
            raise ContainerError.malformed_chunk(
                "FLAC frame header",
                f"frame sample_rate_hz {frame_sr} != STREAMINFO "
                f"sample_rate_hz {stream_info.sample_rate_hz}",
            )

        mode, frame_ch = _decode_channel_assignment(ch_code)
        if frame_ch != channels:
            raise ContainerError.malformed_chunk(
                "FLAC frame header",
                f"frame channel count {frame_ch} != STREAMINFO channels {channels}",
            )

        frame_bps = _decode_frame_bps(bps_code, stream_info.bits_per_sample)
        if frame_bps != stream_info.bits_per_sample:
            raise ContainerError.malformed_chunk(
                "FLAC frame header",
                f"frame bits_per_sample {frame_bps} != STREAMINFO "
                f"bits_per_sample {stream_info.bits_per_sample}",
            )

        header_end_rel = r.byte_pos()
        expected_crc8 = flac_crc8(mv[frame_start : frame_start + header_end_rel])
        actual_crc8 = r.read_aligned_u8()
        if expected_crc8 != actual_crc8:
            raise ContainerError.crc_mismatch(
                "CRC-8", expected_crc8, actual_crc8
            )

        next_frames = total_decoded_frames + block_size
        if next_frames > MAX_FRAMES:
            raise ContainerError.limit_exceeded(
                "MAX_FRAMES", next_frames, MAX_FRAMES
            )

        raw_subframes: list[list[int]] = []
        for ch_idx in range(channels):
            is_side_extra = (
                (mode == "left_side" and ch_idx == 1)
                or (mode == "right_side" and ch_idx == 0)
                or (mode == "mid_side" and ch_idx == 1)
            )
            sub_bps = frame_bps + 1 if is_side_extra else frame_bps
            raw_subframes.append(_decode_subframe(r, block_size, sub_bps, work))

        r.align_to_byte_zero_pad()
        body_end_rel = r.byte_pos()
        work.charge(body_end_rel + 2)
        expected_crc16 = flac_crc16(mv[frame_start : frame_start + body_end_rel])
        hi = r.read_aligned_u8()
        lo = r.read_aligned_u8()
        actual_crc16 = (hi << 8) | lo
        if expected_crc16 != actual_crc16:
            raise ContainerError.crc_mismatch(
                "CRC-16", expected_crc16, actual_crc16
            )

        _decorrelate_frame(
            mode, raw_subframes, decoded_channels, block_size, frame_bps
        )
        total_decoded_frames = next_frames
        pos = frame_start + r.byte_pos()

    if (
        stream_info.total_samples != 0
        and total_decoded_frames != stream_info.total_samples
    ):
        raise ContainerError.malformed_chunk(
            "FLAC",
            f"decoded {total_decoded_frames} frames != STREAMINFO "
            f"total_samples {stream_info.total_samples}",
        )

    if stream_info.md5 != b"\x00" * 16:
        actual_md5 = _compute_pcm_md5(
            decoded_channels, total_decoded_frames, stream_info.bits_per_sample
        )
        if actual_md5 != stream_info.md5:
            exp_u32 = struct.unpack_from(">I", stream_info.md5, 0)[0]
            act_u32 = struct.unpack_from(">I", actual_md5, 0)[0]
            raise ContainerError.crc_mismatch("MD5", exp_u32, act_u32)

    return FlacFile(
        stream_info=stream_info,
        samples=AudioSamples.int_pcm(
            stream_info.bits_per_sample, decoded_channels
        ),
    )


def _decode_block_size(r: BitReader, bs_code: int) -> int:
    if bs_code == 0:
        raise ContainerError.malformed_chunk(
            "FLAC frame header", "reserved block_size code 0"
        )
    if bs_code == 1:
        return 192
    if 2 <= bs_code <= 5:
        return 576 * (1 << (bs_code - 2))
    if bs_code == 6:
        return r.read_aligned_u8() + 1
    if bs_code == 7:
        hi = r.read_aligned_u8()
        lo = r.read_aligned_u8()
        return ((hi << 8) | lo) + 1
    return 256 * (1 << (bs_code - 8))


def _decode_frame_sr(r: BitReader, sr_code: int, stream_sr: int) -> int:
    sr_table = {
        0: stream_sr,
        1: 88_200,
        2: 176_400,
        3: 192_000,
        4: 8_000,
        5: 16_000,
        6: 22_050,
        7: 24_000,
        8: 32_000,
        9: 44_100,
        10: 48_000,
        11: 96_000,
    }
    if sr_code in sr_table:
        return sr_table[sr_code]
    if sr_code == 12:
        return r.read_aligned_u8() * 1_000
    if sr_code == 13:
        hi = r.read_aligned_u8()
        lo = r.read_aligned_u8()
        return (hi << 8) | lo
    if sr_code == 14:
        hi = r.read_aligned_u8()
        lo = r.read_aligned_u8()
        return ((hi << 8) | lo) * 10
    raise ContainerError.malformed_chunk(
        "FLAC frame header", "invalid sample_rate code 15"
    )


def _decode_channel_assignment(ch_code: int) -> tuple[str, int]:
    if 0 <= ch_code <= 7:
        return "independent", ch_code + 1
    if ch_code == 8:
        return "left_side", 2
    if ch_code == 9:
        return "right_side", 2
    if ch_code == 10:
        return "mid_side", 2
    raise ContainerError.unsupported_format(
        f"reserved FLAC channel assignment {ch_code}"
    )


def _decode_frame_bps(bps_code: int, stream_bps: int) -> int:
    bps_map = {0: stream_bps, 1: 8, 2: 12, 4: 16, 5: 20, 6: 24}
    if bps_code in bps_map:
        return bps_map[bps_code]
    raise ContainerError.unsupported_format(
        f"reserved FLAC subset sample size code {bps_code}"
    )


def _decorrelate_frame(
    mode: str,
    raw_subframes: list[list[int]],
    decoded_channels: list[list[int]],
    block_size: int,
    frame_bps: int,
) -> None:
    if mode == "independent":
        for ch_idx, sub in enumerate(raw_subframes):
            for v in sub:
                decoded_channels[ch_idx].append(
                    _check_sample_range(v, frame_bps)
                )
    elif mode == "left_side":
        left, side = raw_subframes[0], raw_subframes[1]
        for i in range(block_size):
            decoded_channels[0].append(_check_sample_range(left[i], frame_bps))
            decoded_channels[1].append(
                _check_sample_range(left[i] - side[i], frame_bps)
            )
    elif mode == "right_side":
        side, right = raw_subframes[0], raw_subframes[1]
        for i in range(block_size):
            decoded_channels[0].append(
                _check_sample_range(right[i] + side[i], frame_bps)
            )
            decoded_channels[1].append(_check_sample_range(right[i], frame_bps))
    else:
        mid_arr, side_arr = raw_subframes[0], raw_subframes[1]
        for i in range(block_size):
            side = side_arr[i]
            mid = _check_i64(mid_arr[i] << 1, "FLAC MID_SIDE shift") | (side & 1)
            decoded_channels[0].append(
                _check_sample_range((mid + side) >> 1, frame_bps)
            )
            decoded_channels[1].append(
                _check_sample_range((mid - side) >> 1, frame_bps)
            )


def _encode_rice_residuals(
    w: BitWriter,
    residuals: list[int],
    block_size: int,
    predictor_order: int,
) -> None:
    validate_flac_rice_partition(block_size, predictor_order, 0)
    if not residuals:
        w.write_bits(0, 2)
        w.write_bits(0, 4)
        w.write_bits(0, 4)
        return

    max_folded = 0
    for r_val in residuals:
        folded = (r_val * 2) if r_val >= 0 else ((-r_val) * 2 - 1)
        if folded > max_folded:
            max_folded = folded

    best_k = 0
    while best_k < 30 and (max_folded >> best_k) > 2048:
        best_k += 1

    if best_k <= 14:
        w.write_bits(0, 2)
        w.write_bits(0, 4)
        w.write_bits(best_k, 4)
    elif best_k <= 30:
        w.write_bits(1, 2)
        w.write_bits(0, 4)
        w.write_bits(best_k, 5)
    else:
        need_bits = 1
        for r_val in residuals:
            b = abs(r_val).bit_length() + 1
            if b > need_bits:
                need_bits = b
        unencoded_bps = min(need_bits, 31)
        w.write_bits(1, 2)
        w.write_bits(0, 4)
        w.write_bits(31, 5)
        w.write_bits(unencoded_bps, 5)
        for r_val in residuals:
            w.write_signed_bits(r_val, unencoded_bps)
        return

    rem_mask = (1 << best_k) - 1
    for r_val in residuals:
        folded = (r_val * 2) if r_val >= 0 else ((-r_val) * 2 - 1)
        w.write_unary_zeros(folded >> best_k)
        w.write_bits(folded & rem_mask, best_k)


def _encode_subframe_into(
    bw: BitWriter, samples: list[int], bps: int
) -> None:
    n = len(samples)
    first = samples[0]
    if all(s == first for s in samples):
        bw.write_bits(0, 1)
        bw.write_bits(0, 6)
        bw.write_bits(0, 1)
        bw.write_signed_bits(first, bps)
        return

    best_bits = n * bps + 8
    best_order: int | None = None
    best_res: list[int] = []

    for order in range(5):
        if order > n:
            break
        res: list[int] = []
        ok = True
        for i in range(order, n):
            if order == 0:
                pred = 0
            elif order == 1:
                pred = samples[i - 1]
            elif order == 2:
                pred = 2 * samples[i - 1] - samples[i - 2]
            elif order == 3:
                pred = 3 * (samples[i - 1] - samples[i - 2]) + samples[i - 3]
            else:
                pred = (
                    4 * (samples[i - 1] + samples[i - 3])
                    - 6 * samples[i - 2]
                    - samples[i - 4]
                )
            r_val = samples[i] - pred
            if (
                pred < _I64_MIN
                or pred > _I64_MAX
                or r_val < _I64_MIN
                or r_val > _I64_MAX
            ):
                ok = False
                break
            res.append(r_val)
        if not ok:
            continue
        probe = BitWriter()
        probe.write_bits(0, 1)
        probe.write_bits(8 + order, 6)
        probe.write_bits(0, 1)
        for w in samples[:order]:
            probe.write_signed_bits(w, bps)
        _encode_rice_residuals(probe, res, n, order)
        bits = probe.bit_length()
        if bits < best_bits:
            best_bits = bits
            best_order = order
            best_res = res

    if best_order is None:
        bw.write_bits(0, 1)
        bw.write_bits(1, 6)
        bw.write_bits(0, 1)
        for s in samples:
            bw.write_signed_bits(s, bps)
    else:
        bw.write_bits(0, 1)
        bw.write_bits(8 + best_order, 6)
        bw.write_bits(0, 1)
        for w in samples[:best_order]:
            bw.write_signed_bits(w, bps)
        _encode_rice_residuals(bw, best_res, n, best_order)


def encode_flac(
    sample_rate_hz: int,
    samples: AudioSamples,
    budget: WorkBudget | None = None,
) -> bytes:
    """Encode integer ``AudioSamples`` into a lossless FLAC subset stream."""
    work = resolve_work_budget(budget)
    sr = validate_sample_rate(sample_rate_hz)
    if not isinstance(samples, AudioSamples):
        raise ContainerError.invalid_parameter(
            "samples", "expected AudioSamples"
        )
    channels, frame_count = samples.dimensions()
    if channels > _MAX_FLAC_CHANNELS:
        raise ContainerError.limit_exceeded(
            "MAX_FLAC_CHANNELS", channels, _MAX_FLAC_CHANNELS
        )
    if samples.kind != "int":
        raise ContainerError.unsupported_format(
            "FLAC subset only encodes integer PCM samples"
        )
    bps = samples.bits_per_sample
    if bps not in _SUPPORTED_FLAC_BPS:
        raise ContainerError.unsupported_format(
            f"FLAC subset supports 8/12/16/20/24-bit PCM, got {bps}"
        )
    work.charge(frame_count * channels + 1)

    ch_data = samples.channels
    for ch in ch_data:
        for s in ch:
            _check_sample_range(int(s), bps)

    md5 = _compute_pcm_md5(ch_data, frame_count, bps)
    block_size_cfg = min(4_096, max(16, frame_count))
    min_block_size = min(MAX_FLAC_BLOCK_SIZE, max(16, block_size_cfg))
    max_block_size = min_block_size

    frames_bytes = bytearray()
    min_frame_sz = 0xFF_FFFF
    max_frame_sz = 0
    frame_idx = 0
    offset = 0

    bs_exact = {
        192: 1,
        576: 2,
        1152: 3,
        2304: 4,
        4608: 5,
        256: 8,
        512: 9,
        1024: 10,
        2048: 11,
        4096: 12,
        8192: 13,
        16384: 14,
        32768: 15,
    }
    sr_exact = {
        88_200: 1,
        176_400: 2,
        192_000: 3,
        8_000: 4,
        16_000: 5,
        22_050: 6,
        24_000: 7,
        32_000: 8,
        44_100: 9,
        48_000: 10,
        96_000: 11,
    }
    bps_codes = {8: 1, 12: 2, 16: 4, 20: 5, 24: 6}

    while offset < frame_count:
        bs = min(frame_count - offset, block_size_cfg)
        frame = bytearray((0xFF, 0xF8))
        if bs in bs_exact:
            bs_code = bs_exact[bs]
        elif bs <= 256:
            bs_code = 6
        else:
            bs_code = 7

        if sr in sr_exact:
            sr_code = sr_exact[sr]
        elif sr % 1000 == 0 and (sr // 1000) <= 255:
            sr_code = 12
        elif sr <= 65535:
            sr_code = 13
        elif sr % 10 == 0 and (sr // 10) <= 65535:
            sr_code = 14
        else:
            sr_code = 0

        frame.append((bs_code << 4) | sr_code)
        use_mid_side = channels == 2
        ch_code = 10 if use_mid_side else (channels - 1)
        frame.append((ch_code << 4) | (bps_codes[bps] << 1))
        _write_utf8_u64(frame, frame_idx)
        if bs_code == 6:
            frame.append(bs - 1)
        elif bs_code == 7:
            frame.extend(struct.pack(">H", bs - 1))
        if sr_code == 12:
            frame.append(sr // 1000)
        elif sr_code == 13:
            frame.extend(struct.pack(">H", sr))
        elif sr_code == 14:
            frame.extend(struct.pack(">H", sr // 10))

        frame.append(flac_crc8(frame))
        bw = BitWriter()
        if use_mid_side:
            mid = [
                (int(ch_data[0][offset + i]) + int(ch_data[1][offset + i])) >> 1
                for i in range(bs)
            ]
            side = [
                int(ch_data[0][offset + i]) - int(ch_data[1][offset + i])
                for i in range(bs)
            ]
            _encode_subframe_into(bw, mid, bps)
            _encode_subframe_into(bw, side, bps + 1)
        else:
            for ch in ch_data:
                _encode_subframe_into(
                    bw, [int(v) for v in ch[offset : offset + bs]], bps
                )
        frame.extend(bw.into_bytes())
        frame.extend(struct.pack(">H", flac_crc16(frame)))

        fsz = len(frame)
        if fsz > 0xFF_FFFF:
            raise ContainerError.arithmetic_overflow("FLAC frame size")
        min_frame_sz = min(min_frame_sz, fsz)
        max_frame_sz = max(max_frame_sz, fsz)
        frames_bytes.extend(frame)
        offset += bs
        frame_idx += 1

    if frame_count == 0:
        min_frame_sz = 0
        max_frame_sz = 0

    out = bytearray(_FLAC_MAGIC)
    out.append(0x80)
    out.extend(struct.pack(">I", 34)[1:4])
    out.extend(struct.pack(">HH", min_block_size, max_block_size))
    out.extend(struct.pack(">I", min_frame_sz)[1:4])
    out.extend(struct.pack(">I", max_frame_sz)[1:4])
    packed = (
        (sr << 44)
        | ((channels - 1) << 41)
        | ((bps - 1) << 36)
        | frame_count
    )
    out.extend(struct.pack(">Q", packed))
    out.extend(md5)
    out.extend(frames_bytes)
    validate_container_bytes(len(out))
    return bytes(out)
