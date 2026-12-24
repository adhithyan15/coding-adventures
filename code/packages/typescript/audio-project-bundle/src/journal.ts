/**
 * Checksummed incremental autosave and recovery journal (`AUD10`).
 *
 * ## Wire Format (`AJR1`, version `1`)
 * - **Header (6 bytes)**: `b"AJR1" | version_u16_le (1)`
 * - **Entry (81 + N bytes)**:
 *   `seq_u64_le (8) | op_u8 (1) | payload_len_u32_le (4) |
 *   prev_chain_sha256 (32) | entry_sha256 (32) | frame_crc32c_u32_le (4) |
 *   payload (payload_len bytes)`
 *
 * Every entry chains cryptographically via `prev_chain_sha256` (genesis =
 * 32 zero bytes) and authenticates both its framing (Castagnoli CRC32C) and
 * its semantic record (`entry_sha256`).
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import { Sha256Hasher, crc32cUpdate } from "./checksum.js";
import {
  BundleError,
  MAX_JOURNAL_BYTES,
  MAX_JOURNAL_ENTRIES,
  MAX_JOURNAL_PAYLOAD_BYTES,
  MAX_TRACKS,
  assertPlainRecord,
  copyDenseArray,
  readOwnProp,
  safeFormatValue,
  utf8DecodeStrict,
  validateArrayHeader,
  validateBytesInput,
  validateNonNegSafeInt,
  validateProjectName,
  validateU32,
  validateU64,
} from "./error.js";
import {
  EdlFrameRate,
  parseAudacityLabels,
  parseCmx3600Edl,
} from "./interchange.js";
import { parseJsonBudgeted } from "./json_canon.js";
import {
  AssetRef,
  ProjectManifest,
  assertProjectManifest,
} from "./manifest.js";

const JOURNAL_MAGIC = [0x41, 0x4a, 0x52, 0x31] as const; // "AJR1"
const JOURNAL_VERSION = 1;
const JOURNAL_HEADER_BYTES = 6;
const ENTRY_HEADER_BYTES = 81;
const GENESIS_SHA256 = new Uint8Array(32);

const utf8Encoder = new TextEncoder();
const JOURNAL_ENTRY_DOMAIN = utf8Encoder.encode("AUD10-JOURNAL-ENTRY-v1\0");

/** Incremental autosave operation kinds recorded in the recovery journal. */
export enum JournalOpKind {
  CHECKPOINT_MANIFEST = 1,
  ADD_ASSET = 2,
  REMOVE_ASSET = 3,
  UPDATE_METADATA = 4,
  ADD_LABEL = 5,
  UPDATE_EDL = 6,
}

const CODE_TO_OP_KIND = new Map<number, JournalOpKind>([
  [1, JournalOpKind.CHECKPOINT_MANIFEST],
  [2, JournalOpKind.ADD_ASSET],
  [3, JournalOpKind.REMOVE_ASSET],
  [4, JournalOpKind.UPDATE_METADATA],
  [5, JournalOpKind.ADD_LABEL],
  [6, JournalOpKind.UPDATE_EDL],
]);

/** Parse a numeric `JournalOpKind` code (`1..=6`), rejecting invalid codes. */
export function parseJournalOpKind(code: unknown): JournalOpKind {
  if (typeof code !== "number" || !Number.isSafeInteger(code)) {
    throw BundleError.invalidInput(
      "op_kind",
      `expected JournalOpKind, got ${safeFormatValue(code)}`,
    );
  }
  const kind = CODE_TO_OP_KIND.get(code);
  if (kind === undefined) {
    throw BundleError.invalidInput(
      "op_kind",
      `unsupported JournalOpKind ${code}`,
    );
  }
  return kind;
}

function bytesEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.byteLength !== b.byteLength) return false;
  for (let i = 0; i < a.byteLength; i++) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

function validateDigest32(field: string, raw: unknown): Uint8Array {
  const clean = validateBytesInput(raw, field, 32, "MAX_ASSET_ID_BYTES");
  if (clean.byteLength !== 32) {
    throw BundleError.invalidInput(field, "expected 32-byte digest");
  }
  return new Uint8Array(clean);
}

function computeEntrySha256(
  seq: number,
  opKind: JournalOpKind,
  payload: Uint8Array,
  prevChainSha256: Uint8Array,
  budget: WorkBudget,
): Uint8Array {
  const blocks = Math.max(1, Math.ceil((payload.byteLength + 64) / 64));
  budget.charge(blocks);
  const hdr = new Uint8Array(13);
  const view = new DataView(hdr.buffer);
  view.setBigUint64(0, BigInt(seq), true);
  hdr[8] = opKind;
  view.setUint32(9, payload.byteLength, true);

  const h = new Sha256Hasher();
  h.update(JOURNAL_ENTRY_DOMAIN);
  h.update(hdr);
  h.update(payload);
  h.update(prevChainSha256);
  return h.finalize();
}

function computeFrameCrc32c(
  seq: number,
  opKind: JournalOpKind,
  payload: Uint8Array,
  prevChainSha256: Uint8Array,
  entrySha256: Uint8Array,
  budget: WorkBudget,
): number {
  const total = 77 + payload.byteLength;
  const work = Math.max(1, Math.ceil(total / 64));
  budget.charge(work);

  const hdr = new Uint8Array(13);
  const view = new DataView(hdr.buffer);
  view.setBigUint64(0, BigInt(seq), true);
  hdr[8] = opKind;
  view.setUint32(9, payload.byteLength, true);

  let crc = 0xffff_ffff;
  crc = crc32cUpdate(crc, hdr);
  crc = crc32cUpdate(crc, prevChainSha256);
  crc = crc32cUpdate(crc, entrySha256);
  crc = crc32cUpdate(crc, payload);
  return (crc ^ 0xffff_ffff) >>> 0;
}

/** Options to construct a validated `JournalEntry`. */
export interface JournalEntryInit {
  readonly seq: number;
  readonly opKind: JournalOpKind;
  readonly payload: Uint8Array;
  readonly prevChainSha256: Uint8Array;
  readonly entrySha256: Uint8Array;
  readonly frameCrc32c: number;
}

const validJournalEntries = new WeakSet<JournalEntry>();

/** One immutable checksummed entry in an `AutosaveJournal`. */
export class JournalEntry {
  readonly seq: number;
  readonly opKind: JournalOpKind;
  readonly #payload: Uint8Array;
  readonly #prevChainSha256: Uint8Array;
  readonly #entrySha256: Uint8Array;
  readonly frameCrc32c: number;

  constructor(init: JournalEntryInit) {
    const rec = assertPlainRecord(init, "init");
    const rawSeq = readOwnProp(rec, "seq");
    const rawOpKind = readOwnProp(rec, "opKind");
    const rawPayload = readOwnProp(rec, "payload");
    const rawPrevChain = readOwnProp(rec, "prevChainSha256");
    const rawEntrySha = readOwnProp(rec, "entrySha256");
    const rawCrc = readOwnProp(rec, "frameCrc32c");

    const seq = validateNonNegSafeInt("seq", rawSeq);
    const opKind = parseJournalOpKind(rawOpKind);
    const pClean = validateBytesInput(
      rawPayload,
      "payload",
      MAX_JOURNAL_PAYLOAD_BYTES,
      "MAX_JOURNAL_PAYLOAD_BYTES",
    );
    const payload = new Uint8Array(pClean);
    const prevChainSha256 = validateDigest32(
      "prev_chain_sha256",
      rawPrevChain,
    );
    const entrySha256 = validateDigest32("entry_sha256", rawEntrySha);
    const frameCrc32c = validateU32("frame_crc32c", rawCrc);

    const verifyBudget = new WorkBudget();
    const expectedSha = computeEntrySha256(
      seq,
      opKind,
      payload,
      prevChainSha256,
      verifyBudget,
    );
    const expectedCrc = computeFrameCrc32c(
      seq,
      opKind,
      payload,
      prevChainSha256,
      entrySha256,
      verifyBudget,
    );
    if (!bytesEqual(entrySha256, expectedSha) || frameCrc32c !== expectedCrc) {
      throw BundleError.checksumMismatch(seq);
    }

    this.seq = seq;
    this.opKind = opKind;
    this.#payload = payload;
    this.#prevChainSha256 = prevChainSha256;
    this.#entrySha256 = entrySha256;
    this.frameCrc32c = frameCrc32c;
    validJournalEntries.add(this);
    Object.freeze(this);
  }

  /** Return a defensive copy of the entry payload bytes. */
  get payload(): Uint8Array {
    return new Uint8Array(this.#payload);
  }

  /** Return a defensive copy of the previous chain SHA-256 hash. */
  get prevChainSha256(): Uint8Array {
    return new Uint8Array(this.#prevChainSha256);
  }

  /** Return a defensive copy of this entry's SHA-256 hash. */
  get entrySha256(): Uint8Array {
    return new Uint8Array(this.#entrySha256);
  }

  /** Value equality comparison against another `JournalEntry`. */
  equals(other: unknown): boolean {
    if (!(other instanceof JournalEntry) || !validJournalEntries.has(other)) {
      return false;
    }
    return (
      this.seq === other.seq &&
      this.opKind === other.opKind &&
      this.frameCrc32c === other.frameCrc32c &&
      bytesEqual(this.#payload, other.#payload) &&
      bytesEqual(this.#prevChainSha256, other.#prevChainSha256) &&
      bytesEqual(this.#entrySha256, other.#entrySha256)
    );
  }
}

/** Validate `value` is a genuine `JournalEntry` via `WeakSet` brand. */
export function assertJournalEntry(value: unknown): JournalEntry {
  if (!(value instanceof JournalEntry) || !validJournalEntries.has(value)) {
    throw BundleError.invalidInput(
      "entry",
      `expected JournalEntry, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Discriminator for why `recoverJournal` stopped reading. */
export type RecoveryStopReasonKind =
  | "CleanEof"
  | "TruncatedTail"
  | "CorruptEntryAt"
  | "SequenceErrorAt";

const validStopReasons = new WeakSet<RecoveryStopReason>();

/** Why `AutosaveJournal.recoverFromBytes` stopped reading. */
export class RecoveryStopReason {
  readonly kind: RecoveryStopReasonKind;
  readonly seq: number | bigint | null;
  readonly expected: number | bigint | null;
  readonly actual: number | bigint | null;

  constructor(
    kind: RecoveryStopReasonKind,
    seq: number | bigint | null = null,
    expected: number | bigint | null = null,
    actual: number | bigint | null = null,
  ) {
    if (
      kind !== "CleanEof" &&
      kind !== "TruncatedTail" &&
      kind !== "CorruptEntryAt" &&
      kind !== "SequenceErrorAt"
    ) {
      throw BundleError.invalidInput(
        "stop_reason",
        `unsupported kind ${safeFormatValue(kind)}`,
      );
    }
    if (kind === "CleanEof" || kind === "TruncatedTail") {
      if (seq !== null || expected !== null || actual !== null) {
        throw BundleError.invalidInput(
          "stop_reason",
          `${kind} takes no seq/expected/actual`,
        );
      }
      this.seq = null;
      this.expected = null;
      this.actual = null;
    } else if (kind === "CorruptEntryAt") {
      if (typeof seq === "bigint") {
        validateU64("seq", seq);
      } else {
        validateNonNegSafeInt("seq", seq);
      }
      if (expected !== null || actual !== null) {
        throw BundleError.invalidInput(
          "stop_reason",
          "CorruptEntryAt takes only seq",
        );
      }
      this.seq = seq;
      this.expected = null;
      this.actual = null;
    } else {
      if (typeof expected === "bigint") {
        validateU64("expected", expected);
      } else {
        validateNonNegSafeInt("expected", expected);
      }
      if (typeof actual === "bigint") {
        validateU64("actual", actual);
      } else {
        validateNonNegSafeInt("actual", actual);
      }
      if (seq !== null) {
        throw BundleError.invalidInput(
          "stop_reason",
          "SequenceErrorAt takes only expected/actual",
        );
      }
      this.seq = null;
      this.expected = expected;
      this.actual = actual;
    }
    this.kind = kind;
    validStopReasons.add(this);
    Object.freeze(this);
  }

  /** Reached exact end of buffer cleanly with zero corrupt tail. */
  static cleanEof(): RecoveryStopReason {
    return new RecoveryStopReason("CleanEof");
  }

  /** Crash-truncated partial frame at tail. */
  static truncatedTail(): RecoveryStopReason {
    return new RecoveryStopReason("TruncatedTail");
  }

  /** CRC32C, SHA-256 chain, or op-tag corruption at `seq`. */
  static corruptEntryAt(seq: number | bigint): RecoveryStopReason {
    return new RecoveryStopReason("CorruptEntryAt", seq);
  }

  /** Non-monotonic sequence number encountered at `actual`. */
  static sequenceErrorAt(
    expected: number | bigint,
    actual: number | bigint,
  ): RecoveryStopReason {
    return new RecoveryStopReason("SequenceErrorAt", null, expected, actual);
  }
}

/** Validate `value` is a genuine `RecoveryStopReason` via `WeakSet` brand. */
export function assertRecoveryStopReason(value: unknown): RecoveryStopReason {
  if (!(value instanceof RecoveryStopReason) || !validStopReasons.has(value)) {
    throw BundleError.invalidInput(
      "stop_reason",
      `expected RecoveryStopReason, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Options to construct a validated `JournalRecovery`. */
export interface JournalRecoveryInit {
  readonly entries: readonly JournalEntry[];
  readonly headSha256: Uint8Array;
  readonly bytesConsumed: number;
  readonly stopReason: RecoveryStopReason;
}

const validRecoveries = new WeakSet<JournalRecovery>();

/** Deterministic prefix recovery result. */
export class JournalRecovery {
  readonly entries: readonly JournalEntry[];
  readonly #headSha256: Uint8Array;
  readonly bytesConsumed: number;
  readonly stopReason: RecoveryStopReason;

  constructor(init: JournalRecoveryInit) {
    const rec = assertPlainRecord(init, "init");
    const rawEntries = readOwnProp(rec, "entries");
    const rawHeadSha256 = readOwnProp(rec, "headSha256");
    const rawBytesConsumed = readOwnProp(rec, "bytesConsumed");
    const rawStopReason = readOwnProp(rec, "stopReason");

    const seqEntries = copyDenseArray(
      rawEntries,
      "MAX_JOURNAL_ENTRIES",
      MAX_JOURNAL_ENTRIES,
      "MAX_JOURNAL_ENTRIES",
    );
    const norm: JournalEntry[] = [];
    for (let i = 0; i < seqEntries.length; i++) {
      norm.push(assertJournalEntry(seqEntries[i]));
    }
    const head = validateDigest32("head_sha256", rawHeadSha256);
    const bc = validateNonNegSafeInt("bytes_consumed", rawBytesConsumed);
    if (bc > MAX_JOURNAL_BYTES) {
      throw BundleError.limitExceeded(
        "MAX_JOURNAL_BYTES",
        bc,
        MAX_JOURNAL_BYTES,
      );
    }
    const stopReason = assertRecoveryStopReason(rawStopReason);

    this.entries = Object.freeze(norm);
    this.#headSha256 = head;
    this.bytesConsumed = bc;
    this.stopReason = stopReason;
    validRecoveries.add(this);
    Object.freeze(this);
  }

  /** Return a defensive copy of the recovered chain head SHA-256 hash. */
  get headSha256(): Uint8Array {
    return new Uint8Array(this.#headSha256);
  }
}

const validJournals = new WeakSet<AutosaveJournal>();

/** In-memory checksummed incremental autosave and recovery journal (`AJR1`). */
export class AutosaveJournal {
  readonly #entries: JournalEntry[];
  #headSha256: Uint8Array;

  constructor() {
    this.#entries = [];
    this.#headSha256 = new Uint8Array(GENESIS_SHA256);
    validJournals.add(this);
    Object.freeze(this);
  }

  /** Construct an empty journal with genesis chain hash (`32` zero bytes). */
  static new(): AutosaveJournal {
    return new AutosaveJournal();
  }

  /** Return a frozen snapshot of all appended entries. */
  entries(): readonly JournalEntry[] {
    return Object.freeze(this.#entries.slice());
  }

  /** Return a defensive copy of the current chain head SHA-256. */
  headSha256(): Uint8Array {
    return new Uint8Array(this.#headSha256);
  }

  /** Append one checksummed entry under `budget`. */
  append(
    opKind: JournalOpKind,
    payload: Uint8Array,
    budget?: WorkBudget,
  ): JournalEntry {
    const b = resolveWorkBudget(budget);
    b.charge(1);
    const validOp = parseJournalOpKind(opKind);
    if (this.#entries.length >= MAX_JOURNAL_ENTRIES) {
      throw BundleError.limitExceeded(
        "MAX_JOURNAL_ENTRIES",
        this.#entries.length + 1,
        MAX_JOURNAL_ENTRIES,
      );
    }
    const cleanPayload = validateBytesInput(
      payload,
      "payload",
      MAX_JOURNAL_PAYLOAD_BYTES,
      "MAX_JOURNAL_PAYLOAD_BYTES",
    );
    b.chargeAlloc(ENTRY_HEADER_BYTES + cleanPayload.byteLength);

    const payloadCopy = new Uint8Array(cleanPayload);
    const seq = this.#entries.length;
    const prevChainSha256 = new Uint8Array(this.#headSha256);
    const entrySha256 = computeEntrySha256(
      seq,
      validOp,
      payloadCopy,
      prevChainSha256,
      b,
    );
    const frameCrc32c = computeFrameCrc32c(
      seq,
      validOp,
      payloadCopy,
      prevChainSha256,
      entrySha256,
      b,
    );
    const entry = new JournalEntry({
      seq,
      opKind: validOp,
      payload: payloadCopy,
      prevChainSha256,
      entrySha256,
      frameCrc32c,
    });
    this.#headSha256 = new Uint8Array(entrySha256);
    this.#entries.push(entry);
    return entry;
  }

  /** Encode the entire journal to framed `AJR1` bytes under `budget`. */
  encodeBytes(budget?: WorkBudget): Uint8Array {
    const b = resolveWorkBudget(budget);
    b.charge(1);
    if (this.#entries.length > MAX_JOURNAL_ENTRIES) {
      throw BundleError.limitExceeded(
        "MAX_JOURNAL_ENTRIES",
        this.#entries.length,
        MAX_JOURNAL_ENTRIES,
      );
    }
    let total = JOURNAL_HEADER_BYTES;
    let expectedPrev: Uint8Array = GENESIS_SHA256;
    for (let seqIdx = 0; seqIdx < this.#entries.length; seqIdx++) {
      const entry = this.#entries[seqIdx];
      if (entry.seq !== seqIdx) {
        throw BundleError.sequenceError(seqIdx, entry.seq);
      }
      const payload = entry.payload;
      if (payload.byteLength > MAX_JOURNAL_PAYLOAD_BYTES) {
        throw BundleError.limitExceeded(
          "MAX_JOURNAL_PAYLOAD_BYTES",
          payload.byteLength,
          MAX_JOURNAL_PAYLOAD_BYTES,
        );
      }
      const prev = entry.prevChainSha256;
      if (!bytesEqual(prev, expectedPrev)) {
        throw BundleError.checksumMismatch(entry.seq);
      }
      const entrySha = entry.entrySha256;
      const expectedSha = computeEntrySha256(
        entry.seq,
        entry.opKind,
        payload,
        prev,
        b,
      );
      if (!bytesEqual(expectedSha, entrySha)) {
        throw BundleError.checksumMismatch(entry.seq);
      }
      const expectedCrc = computeFrameCrc32c(
        entry.seq,
        entry.opKind,
        payload,
        prev,
        entrySha,
        b,
      );
      if (expectedCrc !== entry.frameCrc32c) {
        throw BundleError.checksumMismatch(entry.seq);
      }
      expectedPrev = entrySha;
      total += ENTRY_HEADER_BYTES + payload.byteLength;
    }

    if (total > MAX_JOURNAL_BYTES) {
      throw BundleError.limitExceeded(
        "MAX_JOURNAL_BYTES",
        total,
        MAX_JOURNAL_BYTES,
      );
    }
    b.chargeBoth(Math.max(1, this.#entries.length), total);

    const out = new Uint8Array(total);
    const view = new DataView(out.buffer, out.byteOffset, out.byteLength);
    out[0] = JOURNAL_MAGIC[0];
    out[1] = JOURNAL_MAGIC[1];
    out[2] = JOURNAL_MAGIC[2];
    out[3] = JOURNAL_MAGIC[3];
    view.setUint16(4, JOURNAL_VERSION, true);

    let offset = JOURNAL_HEADER_BYTES;
    for (let i = 0; i < this.#entries.length; i++) {
      const e = this.#entries[i];
      const payload = e.payload;
      view.setBigUint64(offset, BigInt(e.seq), true);
      out[offset + 8] = e.opKind;
      view.setUint32(offset + 9, payload.byteLength, true);
      out.set(e.prevChainSha256, offset + 13);
      out.set(e.entrySha256, offset + 45);
      view.setUint32(offset + 77, e.frameCrc32c, true);
      out.set(payload, offset + ENTRY_HEADER_BYTES);
      offset += ENTRY_HEADER_BYTES + payload.byteLength;
    }
    return out;
  }

  /** Strictly decode and verify every entry in `data`; fails closed on any error. */
  static verifyBytesStrict(
    data: Uint8Array,
    budget?: WorkBudget,
  ): AutosaveJournal {
    const rec = AutosaveJournal.recoverFromBytes(data, budget);
    if (rec.stopReason.kind === "CleanEof") {
      const j = new AutosaveJournal();
      for (let i = 0; i < rec.entries.length; i++) {
        j.#entries.push(rec.entries[i]);
      }
      j.#headSha256 = rec.headSha256;
      return j;
    }
    if (rec.stopReason.kind === "TruncatedTail") {
      throw BundleError.invalidInput(
        "journal",
        "truncated journal frame at tail",
      );
    }
    if (rec.stopReason.kind === "CorruptEntryAt") {
      const seqNum =
        typeof rec.stopReason.seq === "number" ? rec.stopReason.seq : 0;
      throw BundleError.checksumMismatch(seqNum);
    }
    throw BundleError.sequenceError(
      rec.stopReason.expected!,
      rec.stopReason.actual!,
    );
  }

  /** Recover the longest contiguous valid entry prefix from `data`. */
  static recoverFromBytes(
    data: Uint8Array,
    budget?: WorkBudget,
  ): JournalRecovery {
    const b = resolveWorkBudget(budget);
    b.charge(1);
    const clean = validateBytesInput(
      data,
      "journal",
      MAX_JOURNAL_BYTES,
      "MAX_JOURNAL_BYTES",
    );
    const n = clean.byteLength;
    if (n < JOURNAL_HEADER_BYTES) {
      throw BundleError.invalidInput(
        "journal",
        "journal smaller than 6-byte AJR1 header",
      );
    }
    if (
      clean[0] !== JOURNAL_MAGIC[0] ||
      clean[1] !== JOURNAL_MAGIC[1] ||
      clean[2] !== JOURNAL_MAGIC[2] ||
      clean[3] !== JOURNAL_MAGIC[3]
    ) {
      throw BundleError.invalidInput("journal", "invalid AJR1 journal magic");
    }
    const view = new DataView(clean.buffer, clean.byteOffset, clean.byteLength);
    const version = view.getUint16(4, true);
    if (version !== JOURNAL_VERSION) {
      throw BundleError.invalidInput(
        "journal",
        `unsupported journal version ${version}`,
      );
    }

    let offset = JOURNAL_HEADER_BYTES;
    let expectedSeq = 0;
    let expectedPrev: Uint8Array = GENESIS_SHA256;
    const entries: JournalEntry[] = [];
    let stopReason = RecoveryStopReason.cleanEof();

    while (offset < n) {
      b.charge(1);
      if (entries.length >= MAX_JOURNAL_ENTRIES) {
        throw BundleError.limitExceeded(
          "MAX_JOURNAL_ENTRIES",
          entries.length + 1,
          MAX_JOURNAL_ENTRIES,
        );
      }
      if (offset + ENTRY_HEADER_BYTES > n) {
        stopReason = RecoveryStopReason.truncatedTail();
        break;
      }

      const seqBig = view.getBigUint64(offset, true);
      if (seqBig !== BigInt(expectedSeq)) {
        const reportedActual =
          seqBig <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(seqBig) : seqBig;
        stopReason = RecoveryStopReason.sequenceErrorAt(
          expectedSeq,
          reportedActual,
        );
        break;
      }
      const seq = expectedSeq;
      const opRaw = clean[offset + 8];
      const opKind = CODE_TO_OP_KIND.get(opRaw);
      if (opKind === undefined) {
        stopReason = RecoveryStopReason.corruptEntryAt(seq);
        break;
      }
      const payloadLen = view.getUint32(offset + 9, true);
      if (payloadLen > MAX_JOURNAL_PAYLOAD_BYTES) {
        stopReason = RecoveryStopReason.corruptEntryAt(seq);
        break;
      }
      const frameEnd = offset + ENTRY_HEADER_BYTES + payloadLen;
      if (frameEnd > n) {
        stopReason = RecoveryStopReason.truncatedTail();
        break;
      }

      const prevChainSha256 = new Uint8Array(
        clean.subarray(offset + 13, offset + 45),
      );
      if (!bytesEqual(prevChainSha256, expectedPrev)) {
        stopReason = RecoveryStopReason.corruptEntryAt(seq);
        break;
      }
      const entrySha256 = new Uint8Array(
        clean.subarray(offset + 45, offset + 77),
      );
      const frameCrc32c = view.getUint32(offset + 77, true);
      const payloadSlice = clean.subarray(
        offset + ENTRY_HEADER_BYTES,
        frameEnd,
      );

      const actualCrc = computeFrameCrc32c(
        seq,
        opKind,
        payloadSlice,
        prevChainSha256,
        entrySha256,
        b,
      );
      if (actualCrc !== frameCrc32c) {
        stopReason = RecoveryStopReason.corruptEntryAt(seq);
        break;
      }
      const actualSha = computeEntrySha256(
        seq,
        opKind,
        payloadSlice,
        prevChainSha256,
        b,
      );
      if (!bytesEqual(actualSha, entrySha256)) {
        stopReason = RecoveryStopReason.corruptEntryAt(seq);
        break;
      }

      b.chargeAlloc(ENTRY_HEADER_BYTES + payloadLen);
      entries.push(
        new JournalEntry({
          seq,
          opKind,
          payload: new Uint8Array(payloadSlice),
          prevChainSha256,
          entrySha256,
          frameCrc32c,
        }),
      );
      expectedPrev = entrySha256;
      expectedSeq++;
      offset = frameEnd;
    }

    return new JournalRecovery({
      entries,
      headSha256: expectedPrev,
      bytesConsumed: offset,
      stopReason,
    });
  }

  /** Replay a sequence of verified journal entries onto `base` under `budget`. */
  static replayManifest(
    base: ProjectManifest,
    entries: readonly JournalEntry[],
    budget?: WorkBudget,
  ): ProjectManifest {
    const b = resolveWorkBudget(budget);
    b.charge(1);
    const validBase = assertProjectManifest(base);
    const entryCount = validateArrayHeader(
      entries,
      "MAX_JOURNAL_ENTRIES",
      MAX_JOURNAL_ENTRIES,
      "MAX_JOURNAL_ENTRIES",
    );
    b.checkAvailable(entryCount, entryCount * 8);
    const seqEntries = copyDenseArray(
      entries,
      "MAX_JOURNAL_ENTRIES",
      MAX_JOURNAL_ENTRIES,
      "MAX_JOURNAL_ENTRIES",
    );
    const typedEntries: JournalEntry[] = [];
    for (let i = 0; i < seqEntries.length; i++) {
      typedEntries.push(assertJournalEntry(seqEntries[i]));
    }

    let manifest: ProjectManifest;
    if (
      typedEntries.length > 0 &&
      typedEntries[0].opKind === JournalOpKind.CHECKPOINT_MANIFEST
    ) {
      manifest = ProjectManifest.new(
        "checkpoint-pending",
        48_000,
        EdlFrameRate.FPS_30,
        0,
      );
    } else {
      const baseAssets = validBase.assets;
      const baseLabels = validBase.labels;
      const baseEdl = validBase.edl;
      let assetsBytes = 0;
      for (let i = 0; i < baseAssets.length; i++) {
        assetsBytes +=
          128 +
          baseAssets[i].assetId.length +
          utf8Encoder.encode(baseAssets[i].relPath.asStr()).byteLength;
      }
      let labelsBytes = 0;
      for (let i = 0; i < baseLabels.length; i++) {
        labelsBytes += 32 + utf8Encoder.encode(baseLabels[i].text).byteLength;
      }
      let edlBytes = 0;
      if (baseEdl !== null) {
        edlBytes += utf8Encoder.encode(baseEdl.title).byteLength;
        for (let i = 0; i < baseEdl.events.length; i++) {
          const ev = baseEdl.events[i];
          edlBytes +=
            128 +
            ev.reel.length +
            ev.track.length +
            (ev.clipName !== null
              ? utf8Encoder.encode(ev.clipName).byteLength
              : 0) +
            (ev.comment !== null
              ? utf8Encoder.encode(ev.comment).byteLength
              : 0);
        }
      }
      const cloneBytes =
        utf8Encoder.encode(validBase.schemaVersion).byteLength +
        utf8Encoder.encode(validBase.projectName).byteLength +
        assetsBytes +
        labelsBytes +
        edlBytes;
      const cloneWork =
        1 +
        baseAssets.length +
        baseLabels.length +
        (baseEdl !== null ? baseEdl.events.length : 0);
      b.chargeBoth(cloneWork, cloneBytes);
      manifest = validBase.clone();
    }

    let expectedPrev: Uint8Array = GENESIS_SHA256;
    for (let seqIdx = 0; seqIdx < typedEntries.length; seqIdx++) {
      const entry = typedEntries[seqIdx];
      b.charge(1);
      if (entry.seq !== seqIdx) {
        throw BundleError.sequenceError(seqIdx, entry.seq);
      }
      const payload = entry.payload;
      if (payload.byteLength > MAX_JOURNAL_PAYLOAD_BYTES) {
        throw BundleError.limitExceeded(
          "MAX_JOURNAL_PAYLOAD_BYTES",
          payload.byteLength,
          MAX_JOURNAL_PAYLOAD_BYTES,
        );
      }
      const prev = entry.prevChainSha256;
      if (!bytesEqual(prev, expectedPrev)) {
        throw BundleError.checksumMismatch(entry.seq);
      }
      const entrySha = entry.entrySha256;
      const expectedSha = computeEntrySha256(
        entry.seq,
        entry.opKind,
        payload,
        prev,
        b,
      );
      if (!bytesEqual(expectedSha, entrySha)) {
        throw BundleError.checksumMismatch(entry.seq);
      }
      const expectedCrc = computeFrameCrc32c(
        entry.seq,
        entry.opKind,
        payload,
        prev,
        entrySha,
        b,
      );
      if (expectedCrc !== entry.frameCrc32c) {
        throw BundleError.checksumMismatch(entry.seq);
      }

      if (entry.opKind === JournalOpKind.CHECKPOINT_MANIFEST) {
        manifest = ProjectManifest.fromJsonBytes(payload, b);
      } else if (entry.opKind === JournalOpKind.ADD_ASSET) {
        const val = parseJsonBudgeted(payload, b);
        const asset = AssetRef.fromJsonValue(val, b);
        manifest.addAsset(asset, b);
      } else if (entry.opKind === JournalOpKind.REMOVE_ASSET) {
        let assetId: string;
        try {
          assetId = utf8DecodeStrict("asset_id", payload);
        } catch {
          throw BundleError.invalidInput(
            "asset_id",
            "RemoveAsset payload must be UTF-8",
          );
        }
        manifest.removeAsset(assetId, b);
      } else if (entry.opKind === JournalOpKind.UPDATE_METADATA) {
        const val = parseJsonBudgeted(payload, b);
        let metaMap: Map<string, unknown>;
        if (val instanceof Map) {
          metaMap = val;
        } else if (
          val !== null &&
          typeof val === "object" &&
          !Array.isArray(val)
        ) {
          const rec = assertPlainRecord(val, "metadata");
          metaMap = new Map<string, unknown>();
          for (const k of Object.keys(rec)) {
            metaMap.set(k, readOwnProp(rec, k));
          }
        } else {
          throw BundleError.invalidInput(
            "metadata",
            "UpdateMetadata payload must be a JSON object",
          );
        }
        if (metaMap.size === 0) {
          throw BundleError.invalidInput(
            "metadata",
            "UpdateMetadata payload must not be empty",
          );
        }
        for (const key of metaMap.keys()) {
          if (key !== "project_name" && key !== "tracks_count") {
            throw BundleError.invalidInput(
              "metadata",
              `unknown metadata key '${key}'`,
            );
          }
        }
        if (metaMap.has("project_name")) {
          const name = metaMap.get("project_name");
          if (typeof name !== "string") {
            throw BundleError.invalidInput(
              "project_name",
              "project_name must be a string",
            );
          }
          validateProjectName(name);
          manifest.setProjectName(name);
        }
        if (metaMap.has("tracks_count")) {
          const tracks = metaMap.get("tracks_count");
          if (
            typeof tracks !== "number" ||
            !Number.isSafeInteger(tracks) ||
            tracks < 0
          ) {
            throw BundleError.invalidInput(
              "tracks_count",
              "tracks_count must be an unsigned integer",
            );
          }
          if (tracks > MAX_TRACKS) {
            throw BundleError.limitExceeded("MAX_TRACKS", tracks, MAX_TRACKS);
          }
          manifest.setTracksCount(tracks);
        }
      } else if (entry.opKind === JournalOpKind.ADD_LABEL) {
        let txt: string;
        try {
          txt = utf8DecodeStrict("labels", payload);
        } catch {
          throw BundleError.invalidInput(
            "labels",
            "AddLabel payload must be UTF-8",
          );
        }
        const parsed = parseAudacityLabels(txt, b);
        manifest.appendLabels(parsed);
      } else {
        let edlTxt: string;
        try {
          edlTxt = utf8DecodeStrict("edl", payload);
        } catch {
          throw BundleError.invalidInput(
            "edl",
            "UpdateEdl payload must be UTF-8",
          );
        }
        manifest.setEdl(parseCmx3600Edl(edlTxt, manifest.frameRate, b));
      }

      expectedPrev = entrySha;
    }

    return manifest;
  }
}

/** Validate `value` is a genuine `AutosaveJournal` via `WeakSet` brand. */
export function assertAutosaveJournal(value: unknown): AutosaveJournal {
  if (!(value instanceof AutosaveJournal) || !validJournals.has(value)) {
    throw BundleError.invalidInput(
      "journal",
      `expected AutosaveJournal, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Strictly decode and verify every entry in `data`; fails closed on any error. */
export function verifyJournalStrict(
  data: Uint8Array,
  budget?: WorkBudget,
): AutosaveJournal {
  return AutosaveJournal.verifyBytesStrict(data, budget);
}

/** Recover the longest contiguous valid entry prefix from `data`. */
export function recoverJournal(
  data: Uint8Array,
  budget?: WorkBudget,
): JournalRecovery {
  return AutosaveJournal.recoverFromBytes(data, budget);
}
