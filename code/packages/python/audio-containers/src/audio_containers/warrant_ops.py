"""Exact-domain Warrant v1 operations for ``audio_containers`` (``AUD06``).

Each function implements one of the eight pure ``U64`` validation contracts in
``code/specs/audio-containers.warrant`` using explicit ``[0, 2^64 - 1]`` range
and overflow checks so Python matches Rust ``u64`` semantics identically.
"""

from __future__ import annotations

from dataclasses import dataclass

from audio_containers.error import (
    MAX_CHANNELS,
    MAX_CHUNKS,
    MAX_CONTAINER_BYTES,
    MAX_FLAC_BLOCK_SIZE,
    MAX_FLAC_LPC_ORDER,
    MAX_FRAMES,
    MAX_LABELS,
    U64_MAX,
    ContainerError,
    validate_u64,
)

AU_UNKNOWN_DATA_SIZE: int = 0xFFFF_FFFF
_VALID_BPS: frozenset[int] = frozenset({1, 2, 3, 4, 8})


@dataclass(frozen=True, slots=True)
class ContainerSize:
    """Validated container byte size in ``[1, MAX_CONTAINER_BYTES]``."""

    bytes: int

    def __post_init__(self) -> None:
        b = validate_u64("bytes", self.bytes)
        if b == 0:
            raise ContainerError.invalid_parameter(
                "bytes", "container size must be >= 1"
            )
        if b > MAX_CONTAINER_BYTES:
            raise ContainerError.limit_exceeded(
                "MAX_CONTAINER_BYTES", b, MAX_CONTAINER_BYTES
            )


@dataclass(frozen=True, slots=True)
class ChunkCount:
    """Validated cumulative chunk count in ``[0, MAX_CHUNKS]``."""

    chunks: int

    def __post_init__(self) -> None:
        c = validate_u64("chunks", self.chunks)
        if c > MAX_CHUNKS:
            raise ContainerError.limit_exceeded("MAX_CHUNKS", c, MAX_CHUNKS)


@dataclass(frozen=True, slots=True)
class AudioByteCount:
    """Validated audio payload byte count in ``[0, MAX_CONTAINER_BYTES]``."""

    bytes: int

    def __post_init__(self) -> None:
        b = validate_u64("bytes", self.bytes)
        if b > MAX_CONTAINER_BYTES:
            raise ContainerError.limit_exceeded(
                "MAX_CONTAINER_BYTES", b, MAX_CONTAINER_BYTES
            )


@dataclass(frozen=True, slots=True)
class PartitionCount:
    """Validated FLAC Rice partition count (``2^partition_order``)."""

    partitions: int

    def __post_init__(self) -> None:
        p = validate_u64("partitions", self.partitions)
        if p == 0 or p > 32_768 or (p & (p - 1)) != 0:
            raise ContainerError.invalid_parameter(
                "partitions",
                "partitions must be a power of two in [1, 32768]",
            )


@dataclass(frozen=True, slots=True)
class LabelCount:
    """Validated cumulative label count in ``[0, MAX_LABELS]``."""

    count: int

    def __post_init__(self) -> None:
        c = validate_u64("count", self.count)
        if c > MAX_LABELS:
            raise ContainerError.limit_exceeded("MAX_LABELS", c, MAX_LABELS)


def validate_container_bytes(byte_len: int) -> ContainerSize:
    """Validate that a container is non-empty and ``<= MAX_CONTAINER_BYTES``."""
    bl = validate_u64("byte_len", byte_len)
    if bl == 0:
        raise ContainerError.invalid_parameter(
            "byte_len", "container input cannot be empty"
        )
    if bl > MAX_CONTAINER_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_CONTAINER_BYTES", bl, MAX_CONTAINER_BYTES
        )
    return ContainerSize(bytes=bl)


def validate_chunk_budget(current_chunks: int, delta_chunks: int) -> ChunkCount:
    """Validate adding ``delta_chunks`` does not overflow ``U64`` or ``MAX_CHUNKS``."""
    cur = validate_u64("current_chunks", current_chunks)
    delta = validate_u64("delta_chunks", delta_chunks)
    total = cur + delta
    if total > U64_MAX:
        raise ContainerError.arithmetic_overflow("chunk budget")
    if total > MAX_CHUNKS:
        raise ContainerError.limit_exceeded("MAX_CHUNKS", total, MAX_CHUNKS)
    return ChunkCount(chunks=total)


def validate_audio_frame_bytes(
    frame_count: int, channels: int, bytes_per_sample: int
) -> AudioByteCount:
    """Validate audio buffer byte calculation with ``U64`` & container bounds."""
    fc = validate_u64("frame_count", frame_count)
    ch = validate_u64("channels", channels)
    bps = validate_u64("bytes_per_sample", bytes_per_sample)
    if ch == 0:
        raise ContainerError.invalid_parameter(
            "channels", "channel count must be >= 1"
        )
    if ch > MAX_CHANNELS:
        raise ContainerError.limit_exceeded("MAX_CHANNELS", ch, MAX_CHANNELS)
    if bps not in _VALID_BPS:
        raise ContainerError.invalid_parameter(
            "bytes_per_sample", "bytes_per_sample must be in {1, 2, 3, 4, 8}"
        )
    if fc > MAX_FRAMES:
        raise ContainerError.limit_exceeded("MAX_FRAMES", fc, MAX_FRAMES)
    frame_stride = ch * bps
    if frame_stride > U64_MAX:
        raise ContainerError.arithmetic_overflow("audio frame stride")
    total_bytes = fc * frame_stride
    if total_bytes > U64_MAX:
        raise ContainerError.arithmetic_overflow("audio payload byte count")
    if total_bytes > MAX_CONTAINER_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_CONTAINER_BYTES", total_bytes, MAX_CONTAINER_BYTES
        )
    return AudioByteCount(bytes=total_bytes)


def validate_flac_block_bounds(
    block_size: int, lpc_order: int
) -> tuple[int, int]:
    """Validate FLAC block size and LPC predictor order bounds."""
    bs = validate_u64("block_size", block_size)
    ord_val = validate_u64("lpc_order", lpc_order)
    if bs == 0:
        raise ContainerError.invalid_parameter(
            "block_size", "FLAC block_size must be >= 1"
        )
    if bs > MAX_FLAC_BLOCK_SIZE:
        raise ContainerError.limit_exceeded(
            "MAX_FLAC_BLOCK_SIZE", bs, MAX_FLAC_BLOCK_SIZE
        )
    if ord_val > MAX_FLAC_LPC_ORDER:
        raise ContainerError.limit_exceeded(
            "MAX_FLAC_LPC_ORDER", ord_val, MAX_FLAC_LPC_ORDER
        )
    if ord_val > bs:
        raise ContainerError.invalid_parameter(
            "lpc_order", "FLAC predictor order cannot exceed block_size"
        )
    return bs, ord_val


def validate_flac_rice_partition(
    block_size: int, predictor_order: int, partition_order: int
) -> PartitionCount:
    """Validate FLAC Rice partition order (``<= 15``) and block divisibility."""
    bs, pred = validate_flac_block_bounds(block_size, predictor_order)
    po = validate_u64("partition_order", partition_order)
    if po > 15:
        raise ContainerError.limit_exceeded(
            "MAX_FLAC_RICE_PARTITION_ORDER", po, 15
        )
    partitions = 1 << po
    if bs % partitions != 0:
        raise ContainerError.invalid_parameter(
            "partition_order",
            "block_size must be divisible by 2^partition_order",
        )
    if (bs // partitions) < pred:
        raise ContainerError.invalid_parameter(
            "partition_order",
            "partition sample count smaller than predictor_order",
        )
    return PartitionCount(partitions=partitions)


def validate_au_header_bounds(
    data_offset: int, data_size: int, total_bytes: int
) -> tuple[int, int]:
    """Validate AU/SND header bounds and resolve ``0xFFFF_FFFF`` sentinel."""
    off = validate_u64("data_offset", data_offset)
    sz = validate_u64("data_size", data_size)
    tot = validate_u64("total_bytes", total_bytes)
    if tot > MAX_CONTAINER_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_CONTAINER_BYTES", tot, MAX_CONTAINER_BYTES
        )
    if off < 24:
        raise ContainerError.invalid_parameter(
            "data_offset", "AU header data_offset must be >= 24"
        )
    if off > tot:
        raise ContainerError.out_of_bounds(
            "AU data_offset exceeds container length"
        )
    if sz == AU_UNKNOWN_DATA_SIZE:
        return off, tot - off
    end = off + sz
    if end > U64_MAX:
        raise ContainerError.arithmetic_overflow("AU data end")
    if end > tot:
        raise ContainerError.out_of_bounds(
            "AU data_offset + data_size exceeds container length"
        )
    return off, sz


def validate_label_count(
    current_labels: int, delta_labels: int
) -> LabelCount:
    """Validate adding ``delta_labels`` stays within ``U64`` and ``MAX_LABELS``."""
    cur = validate_u64("current_labels", current_labels)
    delta = validate_u64("delta_labels", delta_labels)
    total = cur + delta
    if total > U64_MAX:
        raise ContainerError.arithmetic_overflow("label count")
    if total > MAX_LABELS:
        raise ContainerError.limit_exceeded("MAX_LABELS", total, MAX_LABELS)
    return LabelCount(count=total)


def checked_riff_chunk_end(
    chunk_offset: int, payload_size: int, container_len: int
) -> tuple[int, int]:
    """Compute ``(payload_end, next_chunk_offset)`` for an 8-byte RIFF/AIFF chunk."""
    off = validate_u64("chunk_offset", chunk_offset)
    psz = validate_u64("payload_size", payload_size)
    clen = validate_u64("container_len", container_len)
    if clen > MAX_CONTAINER_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_CONTAINER_BYTES", clen, MAX_CONTAINER_BYTES
        )
    if off > clen:
        raise ContainerError.out_of_bounds(
            "chunk offset exceeds container length"
        )
    payload_start = off + 8
    if payload_start > U64_MAX:
        raise ContainerError.arithmetic_overflow("chunk payload start")
    if payload_start > clen:
        raise ContainerError.out_of_bounds(
            "chunk header exceeds container length"
        )
    payload_end = payload_start + psz
    if payload_end > U64_MAX:
        raise ContainerError.arithmetic_overflow("chunk payload end")
    if payload_end > clen:
        raise ContainerError.out_of_bounds(
            "chunk payload exceeds container length"
        )
    pad = psz & 1
    next_raw = payload_end + pad
    if next_raw > U64_MAX:
        raise ContainerError.arithmetic_overflow("chunk aligned end")
    next_off = next_raw if next_raw <= clen else payload_end
    return payload_end, next_off
