/**
 * Exact-domain `bigint` (`U64`) validation operations matching
 * `code/specs/audio-project-bundle.warrant` (`AUD10` / `VER04h` / `VER15`).
 *
 * All 8 operations execute purely in checked `U64` (`0n..=0xFFFF_FFFF_FFFF_FFFFn`)
 * integer arithmetic with zero floating-point math, zero unbounded allocations,
 * and frozen result records matching the Warrant v1 formal specification.
 */

import {
  BundleError,
  MAX_ALLOC_BYTES,
  MAX_ASSETS,
  MAX_EDL_EVENTS,
  MAX_JOURNAL_ENTRIES,
  MAX_LABELS,
  MAX_MANIFEST_BYTES,
  MAX_PATH_BYTES,
  MAX_PATH_SEGMENTS,
  MAX_SEGMENT_BYTES,
  MAX_WORK_BUDGET,
  U64_MAX,
  validateU64,
} from "./error.js";

const MAX_MANIFEST_BYTES_U64 = BigInt(MAX_MANIFEST_BYTES);
const MAX_ASSETS_U64 = BigInt(MAX_ASSETS);
const MAX_JOURNAL_ENTRIES_U64 = BigInt(MAX_JOURNAL_ENTRIES);
const MAX_PATH_BYTES_U64 = BigInt(MAX_PATH_BYTES);
const MAX_PATH_SEGMENTS_U64 = BigInt(MAX_PATH_SEGMENTS);
const MAX_SEGMENT_BYTES_U64 = BigInt(MAX_SEGMENT_BYTES);
const MAX_WORK_BUDGET_U64 = BigInt(MAX_WORK_BUDGET);
const MAX_ALLOC_BYTES_U64 = BigInt(MAX_ALLOC_BYTES);
const MAX_EDL_EVENTS_U64 = BigInt(MAX_EDL_EVENTS);
const MAX_LABELS_U64 = BigInt(MAX_LABELS);

/** Validated manifest byte length in `[1n, BigInt(MAX_MANIFEST_BYTES)]`. */
export interface ManifestByteCount {
  readonly bytes: bigint;
}

/** Validated asset count in `[0n, BigInt(MAX_ASSETS)]`. */
export interface AssetCount {
  readonly assets: bigint;
}

/** Validated journal append step (`countAfter`, `nextSeq`). */
export interface JournalStep {
  readonly countAfter: bigint;
  readonly nextSeq: bigint;
}

/** Validated journal chain verification step (`nextSeq`). */
export interface ChainStep {
  readonly nextSeq: bigint;
}

/** Validated canonical relative path shape bounds (`pathBytes`, `segments`). */
export interface PathBounds {
  readonly pathBytes: bigint;
  readonly segments: bigint;
}

/** Validated resource budget step (`usedAfter`, `remaining`). */
export interface BudgetStep {
  readonly usedAfter: bigint;
  readonly remaining: bigint;
}

/**
 * 1. Validate serialized manifest byte length in `1n..=MAX_MANIFEST_BYTES`.
 */
export function validateManifestBytesU64(lenBytes: bigint): ManifestByteCount {
  const n = validateU64("len_bytes", lenBytes);
  if (n === 0n) {
    throw BundleError.invalidInput(
      "len_bytes",
      "manifest byte length must be >= 1",
    );
  }
  if (n > MAX_MANIFEST_BYTES_U64) {
    throw BundleError.limitExceeded(
      "MAX_MANIFEST_BYTES",
      n,
      MAX_MANIFEST_BYTES_U64,
    );
  }
  return Object.freeze({ bytes: n });
}

/**
 * 2. Validate adding `deltaAssets` to `currentAssets` without `U64` overflow.
 */
export function validateAssetBudgetU64(
  currentAssets: bigint,
  deltaAssets: bigint,
): AssetCount {
  const cur = validateU64("current_assets", currentAssets);
  const delta = validateU64("delta_assets", deltaAssets);
  const total = cur + delta;
  if (total > U64_MAX) {
    throw BundleError.arithmeticOverflow("asset budget");
  }
  if (total > MAX_ASSETS_U64) {
    throw BundleError.limitExceeded("MAX_ASSETS", total, MAX_ASSETS_U64);
  }
  return Object.freeze({ assets: total });
}

/**
 * 3. Validate appending one journal entry at `entrySeq`.
 */
export function validateJournalStepU64(
  currentCount: bigint,
  expectedSeq: bigint,
  entrySeq: bigint,
): JournalStep {
  const cur = validateU64("current_count", currentCount);
  const exp = validateU64("expected_seq", expectedSeq);
  const ent = validateU64("entry_seq", entrySeq);
  if (cur >= MAX_JOURNAL_ENTRIES_U64) {
    throw BundleError.limitExceeded(
      "MAX_JOURNAL_ENTRIES",
      cur,
      MAX_JOURNAL_ENTRIES_U64,
    );
  }
  if (ent !== exp) {
    throw BundleError.sequenceError(exp, ent);
  }
  const nextSeq = exp + 1n;
  if (nextSeq > U64_MAX) {
    throw BundleError.arithmeticOverflow("journal sequence");
  }
  return Object.freeze({ countAfter: cur + 1n, nextSeq });
}

/**
 * 4. Verify one chained journal step's sequence number and checksum tag parity.
 */
export function verifyChainStepU64(
  prevTag: bigint,
  expectedTag: bigint,
  seq: bigint,
  expectedSeq: bigint,
): ChainStep {
  const ptag = validateU64("prev_tag", prevTag);
  const etag = validateU64("expected_tag", expectedTag);
  const s = validateU64("seq", seq);
  const es = validateU64("expected_seq", expectedSeq);
  if (s !== es) {
    throw BundleError.sequenceError(es, s);
  }
  if (ptag !== etag) {
    throw BundleError.checksumMismatch(
      s <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(s) : 0,
    );
  }
  if (s >= MAX_JOURNAL_ENTRIES_U64) {
    throw BundleError.limitExceeded(
      "MAX_JOURNAL_ENTRIES",
      s,
      MAX_JOURNAL_ENTRIES_U64,
    );
  }
  return Object.freeze({ nextSeq: s + 1n });
}

/**
 * 5. Validate relative path byte length and segment bounds (**CWE-22 / CWE-400**).
 */
export function validatePathBoundsU64(
  pathBytes: bigint,
  segments: bigint,
  maxSegBytes: bigint,
): PathBounds {
  const pb = validateU64("path_bytes", pathBytes);
  const segs = validateU64("segments", segments);
  const msb = validateU64("max_seg_bytes", maxSegBytes);
  if (pb === 0n || segs === 0n || msb === 0n) {
    throw BundleError.invalidInput(
      "path_bounds",
      "path_bytes, segments, and max_seg_bytes must be >= 1",
    );
  }
  if (pb > MAX_PATH_BYTES_U64) {
    throw BundleError.limitExceeded("MAX_PATH_BYTES", pb, MAX_PATH_BYTES_U64);
  }
  if (segs > MAX_PATH_SEGMENTS_U64) {
    throw BundleError.limitExceeded(
      "MAX_PATH_SEGMENTS",
      segs,
      MAX_PATH_SEGMENTS_U64,
    );
  }
  if (msb > MAX_SEGMENT_BYTES_U64) {
    throw BundleError.limitExceeded(
      "MAX_SEGMENT_BYTES",
      msb,
      MAX_SEGMENT_BYTES_U64,
    );
  }
  const minBytes = 2n * segs - 1n;
  if (pb < minBytes || msb > pb) {
    throw BundleError.invalidInput(
      "path_bounds",
      "inconsistent path byte length and segment count",
    );
  }
  return Object.freeze({ pathBytes: pb, segments: segs });
}

/**
 * 6. Validate charging `chargeWork` onto `spentWork` against `maxWork`.
 */
export function validateWorkBudgetU64(
  spentWork: bigint,
  chargeWork: bigint,
  maxWork: bigint,
): BudgetStep {
  const spent = validateU64("spent_work", spentWork);
  const charge = validateU64("charge_work", chargeWork);
  const cap = validateU64("max_work", maxWork);
  if (cap > MAX_WORK_BUDGET_U64) {
    throw BundleError.limitExceeded("MAX_WORK_BUDGET", cap, MAX_WORK_BUDGET_U64);
  }
  if (spent > cap) {
    throw BundleError.workBudgetExhausted(
      charge <= BigInt(Number.MAX_SAFE_INTEGER)
        ? Number(charge)
        : Number.MAX_SAFE_INTEGER,
      0,
    );
  }
  const nxt = spent + charge;
  if (nxt > U64_MAX) {
    throw BundleError.arithmeticOverflow("work budget");
  }
  if (nxt > cap) {
    const rem = cap - spent;
    throw BundleError.workBudgetExhausted(
      charge <= BigInt(Number.MAX_SAFE_INTEGER)
        ? Number(charge)
        : Number.MAX_SAFE_INTEGER,
      rem <= BigInt(Number.MAX_SAFE_INTEGER)
        ? Number(rem)
        : Number.MAX_SAFE_INTEGER,
    );
  }
  return Object.freeze({ usedAfter: nxt, remaining: cap - nxt });
}

/**
 * 7. Validate charging `chargeBytes` onto `usedBytes` against `maxAllocBytes`.
 */
export function validateAllocBudgetU64(
  usedBytes: bigint,
  chargeBytes: bigint,
  maxAllocBytes: bigint,
): BudgetStep {
  const used = validateU64("used_bytes", usedBytes);
  const charge = validateU64("charge_bytes", chargeBytes);
  const cap = validateU64("max_alloc_bytes", maxAllocBytes);
  if (cap > MAX_ALLOC_BYTES_U64) {
    throw BundleError.limitExceeded("MAX_ALLOC_BYTES", cap, MAX_ALLOC_BYTES_U64);
  }
  if (used > cap) {
    throw BundleError.limitExceeded("MAX_ALLOC_BYTES", used, cap);
  }
  const nxt = used + charge;
  if (nxt > U64_MAX) {
    throw BundleError.arithmeticOverflow("allocation budget");
  }
  if (nxt > cap) {
    throw BundleError.limitExceeded("MAX_ALLOC_BYTES", nxt, cap);
  }
  return Object.freeze({ usedAfter: nxt, remaining: cap - nxt });
}

/**
 * 8. Validate CMX 3600 EDL event count and Audacity label count against caps.
 */
export function validateEdlLabelBoundsU64(
  edlEvents: bigint,
  labelCount: bigint,
): readonly [bigint, bigint] {
  const edl = validateU64("edl_events", edlEvents);
  const lbl = validateU64("label_count", labelCount);
  if (edl > MAX_EDL_EVENTS_U64) {
    throw BundleError.limitExceeded("MAX_EDL_EVENTS", edl, MAX_EDL_EVENTS_U64);
  }
  if (lbl > MAX_LABELS_U64) {
    throw BundleError.limitExceeded("MAX_LABELS", lbl, MAX_LABELS_U64);
  }
  return Object.freeze([edl, lbl] as const);
}
