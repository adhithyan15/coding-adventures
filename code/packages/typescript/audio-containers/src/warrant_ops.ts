/**
 * Exact-domain Warrant v1 validation and boundary operations matching
 * `code/specs/audio-containers.warrant` (`AUD06` / `VER04h`).
 *
 * All 8 functions operate purely in checked `bigint` `U64` arithmetic
 * (`0n..=0xFFFF_FFFF_FFFF_FFFFn`) with zero floating-point math and
 * deterministic failure modes matching the Warrant v1 formal model.
 */

import {
  ContainerError,
  MAX_CHANNELS,
  MAX_CHUNKS,
  MAX_CONTAINER_BYTES,
  MAX_FLAC_BLOCK_SIZE,
  MAX_FLAC_LPC_ORDER,
  MAX_FRAMES,
  MAX_LABELS,
  U64_MAX,
  validateU64,
} from "./error.js";

/** AU / `.snd` sentinel value indicating unspecified `data_size` (`0xFFFF_FFFF`). */
export const AU_UNKNOWN_DATA_SIZE = 0xffff_ffffn;

const MAX_CONTAINER_BYTES_U64 = BigInt(MAX_CONTAINER_BYTES);
const MAX_CHUNKS_U64 = BigInt(MAX_CHUNKS);
const MAX_CHANNELS_U64 = BigInt(MAX_CHANNELS);
const MAX_FRAMES_U64 = BigInt(MAX_FRAMES);
const MAX_FLAC_BLOCK_SIZE_U64 = BigInt(MAX_FLAC_BLOCK_SIZE);
const MAX_FLAC_LPC_ORDER_U64 = BigInt(MAX_FLAC_LPC_ORDER);
const MAX_LABELS_U64 = BigInt(MAX_LABELS);
const MAX_RICE_PARTITION_ORDER_U64 = 15n;

const VALID_BPS_U64 = new Set<bigint>([1n, 2n, 3n, 4n, 8n]);

/** Validated container byte size in `[1n, BigInt(MAX_CONTAINER_BYTES)]`. */
export interface ContainerSize {
  readonly bytes: bigint;
}

/** Validated cumulative chunk count in `[0n, BigInt(MAX_CHUNKS)]`. */
export interface ChunkCount {
  readonly chunks: bigint;
}

/** Validated audio payload byte count in `[0n, BigInt(MAX_CONTAINER_BYTES)]`. */
export interface AudioByteCount {
  readonly bytes: bigint;
}

/** Validated FLAC Rice partition count (`2^partitionOrder`). */
export interface PartitionCount {
  readonly partitions: bigint;
}

/** Validated cumulative label count in `[0n, BigInt(MAX_LABELS)]`. */
export interface LabelCount {
  readonly count: bigint;
}

/**
 * 1. Validate that a container is non-empty and `<= MAX_CONTAINER_BYTES`.
 */
export function validateContainerBytes(byteLen: bigint): ContainerSize {
  const bl = validateU64("byte_len", byteLen);
  if (bl === 0n) {
    throw ContainerError.invalidParameter(
      "byte_len",
      "container input cannot be empty",
    );
  }
  if (bl > MAX_CONTAINER_BYTES_U64) {
    throw ContainerError.limitExceeded(
      "MAX_CONTAINER_BYTES",
      bl,
      MAX_CONTAINER_BYTES_U64,
    );
  }
  return Object.freeze({ bytes: bl });
}

/**
 * 2. Validate adding `deltaChunks` does not overflow `U64` or exceed `MAX_CHUNKS`.
 */
export function validateChunkBudget(
  currentChunks: bigint,
  deltaChunks: bigint,
): ChunkCount {
  const cur = validateU64("current_chunks", currentChunks);
  const delta = validateU64("delta_chunks", deltaChunks);
  const total = cur + delta;
  if (total > U64_MAX) {
    throw ContainerError.arithmeticOverflow("chunk budget");
  }
  if (total > MAX_CHUNKS_U64) {
    throw ContainerError.limitExceeded("MAX_CHUNKS", total, MAX_CHUNKS_U64);
  }
  return Object.freeze({ chunks: total });
}

/**
 * 3. Validate audio buffer byte calculation with `U64` and container bounds.
 */
export function validateAudioFrameBytes(
  frameCount: bigint,
  channels: bigint,
  bytesPerSample: bigint,
): AudioByteCount {
  const fc = validateU64("frame_count", frameCount);
  const ch = validateU64("channels", channels);
  const bps = validateU64("bytes_per_sample", bytesPerSample);

  if (ch === 0n) {
    throw ContainerError.invalidParameter(
      "channels",
      "channel count must be >= 1",
    );
  }
  if (ch > MAX_CHANNELS_U64) {
    throw ContainerError.limitExceeded("MAX_CHANNELS", ch, MAX_CHANNELS_U64);
  }
  if (!VALID_BPS_U64.has(bps)) {
    throw ContainerError.invalidParameter(
      "bytes_per_sample",
      "bytes_per_sample must be in {1, 2, 3, 4, 8}",
    );
  }
  if (fc > MAX_FRAMES_U64) {
    throw ContainerError.limitExceeded("MAX_FRAMES", fc, MAX_FRAMES_U64);
  }
  const frameStride = ch * bps;
  if (frameStride > U64_MAX) {
    throw ContainerError.arithmeticOverflow("audio frame stride");
  }
  const totalBytes = fc * frameStride;
  if (totalBytes > U64_MAX) {
    throw ContainerError.arithmeticOverflow("audio payload byte count");
  }
  if (totalBytes > MAX_CONTAINER_BYTES_U64) {
    throw ContainerError.limitExceeded(
      "MAX_CONTAINER_BYTES",
      totalBytes,
      MAX_CONTAINER_BYTES_U64,
    );
  }
  return Object.freeze({ bytes: totalBytes });
}

/**
 * 4. Validate FLAC block size and LPC predictor order bounds.
 */
export function validateFlacBlockBounds(
  blockSize: bigint,
  lpcOrder: bigint,
): readonly [bigint, bigint] {
  const bs = validateU64("block_size", blockSize);
  const ord = validateU64("lpc_order", lpcOrder);

  if (bs === 0n) {
    throw ContainerError.invalidParameter(
      "block_size",
      "FLAC block_size must be >= 1",
    );
  }
  if (bs > MAX_FLAC_BLOCK_SIZE_U64) {
    throw ContainerError.limitExceeded(
      "MAX_FLAC_BLOCK_SIZE",
      bs,
      MAX_FLAC_BLOCK_SIZE_U64,
    );
  }
  if (ord > MAX_FLAC_LPC_ORDER_U64) {
    throw ContainerError.limitExceeded(
      "MAX_FLAC_LPC_ORDER",
      ord,
      MAX_FLAC_LPC_ORDER_U64,
    );
  }
  if (ord > bs) {
    throw ContainerError.invalidParameter(
      "lpc_order",
      "FLAC predictor order cannot exceed block_size",
    );
  }
  return Object.freeze([bs, ord] as const);
}

/**
 * 5. Validate FLAC Rice partition order (`<= 15`) and exact block divisibility.
 */
export function validateFlacRicePartition(
  blockSize: bigint,
  predictorOrder: bigint,
  partitionOrder: bigint,
): PartitionCount {
  const [bs, pred] = validateFlacBlockBounds(blockSize, predictorOrder);
  const po = validateU64("partition_order", partitionOrder);

  if (po > MAX_RICE_PARTITION_ORDER_U64) {
    throw ContainerError.limitExceeded(
      "MAX_FLAC_RICE_PARTITION_ORDER",
      po,
      MAX_RICE_PARTITION_ORDER_U64,
    );
  }
  const partitions = 1n << po;
  if (bs % partitions !== 0n) {
    throw ContainerError.invalidParameter(
      "partition_order",
      "block_size must be divisible by 2^partition_order",
    );
  }
  if (bs / partitions < pred) {
    throw ContainerError.invalidParameter(
      "partition_order",
      "partition sample count smaller than predictor_order",
    );
  }
  return Object.freeze({ partitions });
}

/**
 * 6. Validate AU/SND header bounds and resolve the `0xFFFF_FFFF` unknown-size sentinel.
 */
export function validateAuHeaderBounds(
  dataOffset: bigint,
  dataSize: bigint,
  totalBytes: bigint,
): readonly [bigint, bigint] {
  const off = validateU64("data_offset", dataOffset);
  const sz = validateU64("data_size", dataSize);
  const tot = validateU64("total_bytes", totalBytes);

  if (tot > MAX_CONTAINER_BYTES_U64) {
    throw ContainerError.limitExceeded(
      "MAX_CONTAINER_BYTES",
      tot,
      MAX_CONTAINER_BYTES_U64,
    );
  }
  if (off < 24n) {
    throw ContainerError.invalidParameter(
      "data_offset",
      "AU header data_offset must be >= 24",
    );
  }
  if (off > tot) {
    throw ContainerError.outOfBounds("AU data_offset exceeds container length");
  }
  if (sz === AU_UNKNOWN_DATA_SIZE) {
    return Object.freeze([off, tot - off] as const);
  }
  const end = off + sz;
  if (end > U64_MAX) {
    throw ContainerError.arithmeticOverflow("AU data end");
  }
  if (end > tot) {
    throw ContainerError.outOfBounds(
      "AU data_offset + data_size exceeds container length",
    );
  }
  return Object.freeze([off, sz] as const);
}

/**
 * 7. Validate adding `deltaLabels` stays within `U64` and `MAX_LABELS`.
 */
export function validateLabelCount(
  currentLabels: bigint,
  deltaLabels: bigint,
): LabelCount {
  const cur = validateU64("current_labels", currentLabels);
  const delta = validateU64("delta_labels", deltaLabels);
  const total = cur + delta;
  if (total > U64_MAX) {
    throw ContainerError.arithmeticOverflow("label count");
  }
  if (total > MAX_LABELS_U64) {
    throw ContainerError.limitExceeded("MAX_LABELS", total, MAX_LABELS_U64);
  }
  return Object.freeze({ count: total });
}

/**
 * 8. Compute `[payloadEnd, nextChunkOffset]` for an 8-byte RIFF/AIFF chunk.
 */
export function checkedRiffChunkEnd(
  chunkOffset: bigint,
  payloadSize: bigint,
  containerLen: bigint,
): readonly [bigint, bigint] {
  const off = validateU64("chunk_offset", chunkOffset);
  const psz = validateU64("payload_size", payloadSize);
  const clen = validateU64("container_len", containerLen);

  if (clen > MAX_CONTAINER_BYTES_U64) {
    throw ContainerError.limitExceeded(
      "MAX_CONTAINER_BYTES",
      clen,
      MAX_CONTAINER_BYTES_U64,
    );
  }
  if (off > clen) {
    throw ContainerError.outOfBounds("chunk offset exceeds container length");
  }
  const payloadStart = off + 8n;
  if (payloadStart > U64_MAX) {
    throw ContainerError.arithmeticOverflow("chunk payload start");
  }
  if (payloadStart > clen) {
    throw ContainerError.outOfBounds("chunk header exceeds container length");
  }
  const payloadEnd = payloadStart + psz;
  if (payloadEnd > U64_MAX) {
    throw ContainerError.arithmeticOverflow("chunk payload end");
  }
  if (payloadEnd > clen) {
    throw ContainerError.outOfBounds("chunk payload exceeds container length");
  }
  const pad = psz & 1n;
  const nextRaw = payloadEnd + pad;
  if (nextRaw > U64_MAX) {
    throw ContainerError.arithmeticOverflow("chunk aligned end");
  }
  const nextOff = nextRaw <= clen ? nextRaw : payloadEnd;
  return Object.freeze([payloadEnd, nextOff] as const);
}
