//! Exact-domain integer validation and boundary operations matching
//! `code/specs/audio-containers.warrant` (**AUD06** / **VER04h**).
//!
//! All 8 functions operate purely in checked `u64` arithmetic with zero
//! allocation, zero floating-point math, zero recursion, and zero panics.

use crate::error::{
    ContainerError, MAX_CHANNELS, MAX_CHUNKS, MAX_CONTAINER_BYTES, MAX_FLAC_BLOCK_SIZE,
    MAX_FLAC_LPC_ORDER, MAX_FRAMES, MAX_LABELS,
};

/// Au/SND unknown data-size sentinel (`0xFFFF_FFFF`).
pub const AU_UNKNOWN_DATA_SIZE: u64 = 4_294_967_295;

/// Validated container byte count returned by [`validate_container_bytes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContainerSize {
    /// Byte length (`1..=MAX_CONTAINER_BYTES`).
    pub bytes: u64,
}

/// Validated chunk count returned by [`validate_chunk_budget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkCount {
    /// Total chunks (`<= MAX_CHUNKS`).
    pub chunks: u64,
}

/// Validated audio payload byte length returned by [`validate_audio_frame_bytes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioByteCount {
    /// Total PCM/float byte size (`<= MAX_CONTAINER_BYTES`).
    pub bytes: u64,
}

/// Validated FLAC Rice partition count (`2^partition_order`) returned by
/// [`validate_flac_rice_partition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartitionCount {
    /// Number of Rice partitions (`1..=32768`).
    pub partitions: u64,
}

/// Validated label/marker/cue count returned by [`validate_label_count`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LabelCount {
    /// Total labels (`<= MAX_LABELS`).
    pub count: u64,
}

/// Validate a non-empty container byte size (`1..=MAX_CONTAINER_BYTES`).
pub fn validate_container_bytes(byte_len: u64) -> Result<ContainerSize, ContainerError> {
    if byte_len == 0 {
        return Err(ContainerError::InvalidParameter {
            field: "byte_len",
            reason: "container byte length must be >= 1".to_string(),
        });
    }
    if byte_len > MAX_CONTAINER_BYTES as u64 {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_CONTAINER_BYTES",
            actual: byte_len,
            max: MAX_CONTAINER_BYTES as u64,
        });
    }
    Ok(ContainerSize { bytes: byte_len })
}

/// Validate that adding `delta_chunks` to `current_chunks` does not overflow
/// `u64` or exceed `MAX_CHUNKS` (`4096`).
pub fn validate_chunk_budget(
    current_chunks: u64,
    delta_chunks: u64,
) -> Result<ChunkCount, ContainerError> {
    let total = current_chunks
        .checked_add(delta_chunks)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "chunk budget",
        })?;
    if total > MAX_CHUNKS as u64 {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_CHUNKS",
            actual: total,
            max: MAX_CHUNKS as u64,
        });
    }
    Ok(ChunkCount { chunks: total })
}

/// Validate and compute `frame_count * channels * bytes_per_sample` in checked
/// `u64` arithmetic, bounded by `MAX_CHANNELS`, `MAX_FRAMES`, and `MAX_CONTAINER_BYTES`.
pub fn validate_audio_frame_bytes(
    frame_count: u64,
    channels: u64,
    bytes_per_sample: u64,
) -> Result<AudioByteCount, ContainerError> {
    if channels == 0 {
        return Err(ContainerError::InvalidParameter {
            field: "channels",
            reason: "channel count must be >= 1".to_string(),
        });
    }
    if channels > MAX_CHANNELS as u64 {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_CHANNELS",
            actual: channels,
            max: MAX_CHANNELS as u64,
        });
    }
    if !matches!(bytes_per_sample, 1 | 2 | 3 | 4 | 8) {
        return Err(ContainerError::InvalidParameter {
            field: "bytes_per_sample",
            reason: format!("unsupported sample byte width {bytes_per_sample}"),
        });
    }
    if frame_count > MAX_FRAMES {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_FRAMES",
            actual: frame_count,
            max: MAX_FRAMES,
        });
    }
    let frame_bytes =
        channels
            .checked_mul(bytes_per_sample)
            .ok_or(ContainerError::ArithmeticOverflow {
                context: "audio frame byte width",
            })?;
    let total =
        frame_count
            .checked_mul(frame_bytes)
            .ok_or(ContainerError::ArithmeticOverflow {
                context: "audio payload bytes",
            })?;
    if total > MAX_CONTAINER_BYTES as u64 {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_CONTAINER_BYTES",
            actual: total,
            max: MAX_CONTAINER_BYTES as u64,
        });
    }
    Ok(AudioByteCount { bytes: total })
}

/// Validate FLAC subset block size (`1..=65535`) and LPC order (`0..=32`)
/// ensuring warm-up samples never exceed `block_size`.
pub fn validate_flac_block_bounds(
    block_size: u64,
    lpc_order: u64,
) -> Result<(u64, u64), ContainerError> {
    if block_size == 0 {
        return Err(ContainerError::InvalidParameter {
            field: "block_size",
            reason: "FLAC block size must be >= 1".to_string(),
        });
    }
    if block_size > MAX_FLAC_BLOCK_SIZE as u64 {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_FLAC_BLOCK_SIZE",
            actual: block_size,
            max: MAX_FLAC_BLOCK_SIZE as u64,
        });
    }
    if lpc_order > MAX_FLAC_LPC_ORDER as u64 {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_FLAC_LPC_ORDER",
            actual: lpc_order,
            max: MAX_FLAC_LPC_ORDER as u64,
        });
    }
    if lpc_order > block_size {
        return Err(ContainerError::InvalidParameter {
            field: "lpc_order",
            reason: "LPC order cannot exceed FLAC block size".to_string(),
        });
    }
    Ok((block_size, lpc_order))
}

/// Validate FLAC Rice residual partition geometry (`partition_order <= 15`,
/// `block_size % 2^partition_order == 0`, and `block_size / 2^partition_order >= predictor_order`).
pub fn validate_flac_rice_partition(
    block_size: u64,
    predictor_order: u64,
    partition_order: u64,
) -> Result<PartitionCount, ContainerError> {
    let _ = validate_flac_block_bounds(block_size, predictor_order)?;
    if partition_order > 15 {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_FLAC_RICE_PARTITION_ORDER",
            actual: partition_order,
            max: 15,
        });
    }
    let partitions = 1u64 << partition_order;
    if !block_size.is_multiple_of(partitions) {
        return Err(ContainerError::InvalidParameter {
            field: "partition_order",
            reason: "block_size must be divisible by 2^partition_order".to_string(),
        });
    }
    if block_size / partitions < predictor_order {
        return Err(ContainerError::InvalidParameter {
            field: "partition_order",
            reason: "partition sample count smaller than predictor_order".to_string(),
        });
    }
    Ok(PartitionCount { partitions })
}

/// Validate AU/SND header `data_offset` (`>= 24`) and `data_size` against `total_bytes`,
/// resolving the `0xFFFF_FFFF` unknown-size sentinel to `total_bytes - data_offset`.
pub fn validate_au_header_bounds(
    data_offset: u64,
    data_size: u64,
    total_bytes: u64,
) -> Result<(u64, u64), ContainerError> {
    if total_bytes > MAX_CONTAINER_BYTES as u64 {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_CONTAINER_BYTES",
            actual: total_bytes,
            max: MAX_CONTAINER_BYTES as u64,
        });
    }
    if data_offset < 24 {
        return Err(ContainerError::InvalidParameter {
            field: "data_offset",
            reason: "AU header data_offset must be >= 24".to_string(),
        });
    }
    if data_offset > total_bytes {
        return Err(ContainerError::OutOfBounds {
            context: "AU data_offset exceeds container length",
        });
    }
    if data_size == AU_UNKNOWN_DATA_SIZE {
        return Ok((data_offset, total_bytes - data_offset));
    }
    let end = data_offset
        .checked_add(data_size)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "AU data end",
        })?;
    if end > total_bytes {
        return Err(ContainerError::OutOfBounds {
            context: "AU data_offset + data_size exceeds container length",
        });
    }
    Ok((data_offset, data_size))
}

/// Validate that adding `delta_labels` to `current_labels` does not overflow
/// `u64` or exceed `MAX_LABELS` (`16,384`).
pub fn validate_label_count(
    current_labels: u64,
    delta_labels: u64,
) -> Result<LabelCount, ContainerError> {
    let total = current_labels
        .checked_add(delta_labels)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "label count",
        })?;
    if total > MAX_LABELS as u64 {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_LABELS",
            actual: total,
            max: MAX_LABELS as u64,
        });
    }
    Ok(LabelCount { count: total })
}

/// Compute `(payload_end, next_chunk_offset)` for a RIFF/AIFF chunk starting
/// at `chunk_offset` with 8-byte header and `payload_size` payload bytes,
/// including word-alignment padding clamped cleanly at `container_len`.
pub fn checked_riff_chunk_end(
    chunk_offset: u64,
    payload_size: u64,
    container_len: u64,
) -> Result<(u64, u64), ContainerError> {
    if container_len > MAX_CONTAINER_BYTES as u64 {
        return Err(ContainerError::LimitExceeded {
            limit: "MAX_CONTAINER_BYTES",
            actual: container_len,
            max: MAX_CONTAINER_BYTES as u64,
        });
    }
    if chunk_offset > container_len {
        return Err(ContainerError::OutOfBounds {
            context: "chunk offset exceeds container length",
        });
    }
    let payload_start =
        chunk_offset
            .checked_add(8)
            .ok_or(ContainerError::ArithmeticOverflow {
                context: "chunk payload start",
            })?;
    if payload_start > container_len {
        return Err(ContainerError::OutOfBounds {
            context: "chunk header exceeds container length",
        });
    }
    let payload_end =
        payload_start
            .checked_add(payload_size)
            .ok_or(ContainerError::ArithmeticOverflow {
                context: "chunk payload end",
            })?;
    if payload_end > container_len {
        return Err(ContainerError::OutOfBounds {
            context: "chunk payload exceeds container length",
        });
    }
    let pad = payload_size & 1;
    let next_raw = payload_end
        .checked_add(pad)
        .ok_or(ContainerError::ArithmeticOverflow {
            context: "chunk aligned end",
        })?;
    let next_off = if next_raw <= container_len {
        next_raw
    } else {
        payload_end
    };
    Ok((payload_end, next_off))
}
