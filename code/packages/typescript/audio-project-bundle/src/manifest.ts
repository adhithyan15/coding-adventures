/**
 * Deterministic canonical JSON project manifest and FIPS 180-4 SHA-256
 * content-addressed clip references (`AUD10`).
 *
 * All manifest construction, parsing, and serialization runs strictly in
 * memory under `WorkBudget`, enforcing `MAX_MANIFEST_BYTES = 16 MiB`,
 * `MAX_ASSETS = 16,384`, `MAX_JSON_DEPTH = 32`, strict `CWE-22` relative path
 * containment, explicit rejection of symlink/junction metadata markers, and
 * lexicographic canonical key/asset ordering.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  Sha256Hasher,
  decodeHexDigest,
  encodeHexLower,
  sha256BytesBudgeted,
} from "./checksum.js";
import {
  BundleError,
  MAX_ALLOC_BYTES,
  MAX_ASSETS,
  MAX_ASSET_BYTES,
  MAX_LABELS,
  MAX_MANIFEST_BYTES,
  MAX_TRACKS,
  SCHEMA_VERSION,
  U32_MAX,
  assertPlainRecord,
  copyDenseArray,
  readOwnProp,
  safeFormatValue,
  validateAssetId,
  validateBytesInput,
  validateNonNegSafeInt,
  validateProjectName,
  validateSampleRate,
  validateSignedSafeInt,
} from "./error.js";
import {
  AudacityLabel,
  EdlDocument,
  EdlFrameRate,
  assertAudacityLabel,
  assertEdlDocument,
  formatAudacityLabels,
  formatCmx3600Edl,
  parseAudacityLabels,
  parseCmx3600Edl,
  parseEdlFrameRate,
} from "./interchange.js";
import { escapeJsonStrBytes, parseJsonBudgeted } from "./json_canon.js";
import type { JsonValue } from "./json_canon.js";
import {
  CanonicalRelPath,
  assertCanonicalRelPath,
  validateNonSymlinkMetadata,
  validateRelativePath,
} from "./path_guard.js";

const utf8Encoder = new TextEncoder();

const ALLOWED_ASSET_KEYS = new Set<string>([
  "asset_id",
  "binding_sha256",
  "byte_len",
  "content_sha256",
  "kind",
  "rel_path",
]);

const ALLOWED_MANIFEST_KEYS = new Set<string>([
  "schema_version",
  "project_name",
  "sample_rate_hz",
  "frame_rate",
  "tracks_count",
  "assets",
  "labels",
  "edl",
]);

const ASSET_BIND_DOMAIN = utf8Encoder.encode("AUD10-ASSET-BIND-v1\0");

/** Allowed regular asset types inside a project bundle. */
export enum AssetKind {
  AUDIO_PCM = "audio_pcm",
  MIDI = "midi",
  AUTOMATION = "automation",
  LABEL_TRACK = "label_track",
  EDL = "edl",
  METADATA = "metadata",
}

const STR_TO_ASSET_KIND = new Map<string, AssetKind>([
  ["audio_pcm", AssetKind.AUDIO_PCM],
  ["midi", AssetKind.MIDI],
  ["automation", AssetKind.AUTOMATION],
  ["label_track", AssetKind.LABEL_TRACK],
  ["edl", AssetKind.EDL],
  ["metadata", AssetKind.METADATA],
]);

/** Parse a validated `AssetKind` string, rejecting symlink/device kinds (**CWE-22**). */
export function parseAssetKind(s: unknown): AssetKind {
  if (typeof s !== "string") {
    throw BundleError.invalidInput(
      "kind",
      `expected string, got ${safeFormatValue(s)}`,
    );
  }
  validateNonSymlinkMetadata(s, undefined, false);
  const kind = STR_TO_ASSET_KIND.get(s);
  if (kind === undefined) {
    throw BundleError.invalidInput("kind", `unsupported asset kind '${s}'`);
  }
  return kind;
}

function constantTimeEqual32(a: Uint8Array, b: Uint8Array): boolean {
  if (a.byteLength !== 32 || b.byteLength !== 32) {
    return false;
  }
  let diff = 0;
  for (let i = 0; i < 32; i++) {
    diff |= a[i] ^ b[i];
  }
  return diff === 0;
}

/**
 * Compute the canonical domain-separated binding digest for an asset reference:
 * `SHA-256("AUD10-ASSET-BIND-v1\0" || u32_be(id_len) || asset_id ||
 * u32_be(path_len) || rel_path || u64_be(byte_len) || content_sha256)`.
 */
export function computeAssetBindingSha256(
  assetId: string,
  relPath: CanonicalRelPath,
  byteLen: number,
  contentSha256: Uint8Array,
): Uint8Array {
  validateAssetId(assetId);
  const validPath = assertCanonicalRelPath(relPath);
  const bl = validateNonNegSafeInt("byte_len", byteLen);
  if (bl > MAX_ASSET_BYTES) {
    throw BundleError.limitExceeded("MAX_ASSET_BYTES", bl, MAX_ASSET_BYTES);
  }
  const digest = validateBytesInput(
    contentSha256,
    "content_sha256",
    32,
    "MAX_ASSET_ID_BYTES",
  );
  if (digest.byteLength !== 32) {
    throw BundleError.invalidInput(
      "content_sha256",
      `expected 32-byte digest, got ${digest.byteLength} bytes`,
    );
  }

  const idBytes = utf8Encoder.encode(assetId);
  const pathBytes = utf8Encoder.encode(validPath.asStr());

  const lenBuf = new Uint8Array(8);
  const lenView = new DataView(lenBuf.buffer);

  const h = new Sha256Hasher();
  h.update(ASSET_BIND_DOMAIN);
  lenView.setUint32(0, idBytes.byteLength, false);
  h.update(lenBuf.subarray(0, 4));
  h.update(idBytes);
  lenView.setUint32(0, pathBytes.byteLength, false);
  h.update(lenBuf.subarray(0, 4));
  h.update(pathBytes);
  lenView.setBigUint64(0, BigInt(bl), false);
  h.update(lenBuf);
  h.update(digest);
  return h.finalize();
}

/** Options to construct a validated `AssetRef`. */
export interface AssetRefInit {
  readonly assetId: string;
  readonly kind: AssetKind;
  readonly relPath: CanonicalRelPath;
  readonly byteLen: number;
  readonly contentSha256: Uint8Array;
  readonly bindingSha256: Uint8Array;
}

const validAssetRefs = new WeakSet<AssetRef>();

/** Immutable, content-addressed clip/asset reference (`WeakSet`-authenticated). */
export class AssetRef {
  readonly assetId: string;
  readonly kind: AssetKind;
  readonly relPath: CanonicalRelPath;
  readonly byteLen: number;
  readonly #contentSha256: Uint8Array;
  readonly #bindingSha256: Uint8Array;

  constructor(init: AssetRefInit) {
    const rec = assertPlainRecord(init, "init");
    const rawAssetId = readOwnProp(rec, "assetId");
    const rawKind = readOwnProp(rec, "kind");
    const rawRelPath = readOwnProp(rec, "relPath");
    const rawByteLen = readOwnProp(rec, "byteLen");
    const rawContentSha256 = readOwnProp(rec, "contentSha256");
    const rawBindingSha256 = readOwnProp(rec, "bindingSha256");

    const assetId = validateAssetId(rawAssetId);
    const kind = parseAssetKind(rawKind);
    const relPath = assertCanonicalRelPath(rawRelPath);
    const bl = validateNonNegSafeInt("byte_len", rawByteLen);
    if (bl > MAX_ASSET_BYTES) {
      throw BundleError.limitExceeded("MAX_ASSET_BYTES", bl, MAX_ASSET_BYTES);
    }
    const cClean = validateBytesInput(
      rawContentSha256,
      "content_sha256",
      32,
      "MAX_ASSET_ID_BYTES",
    );
    if (cClean.byteLength !== 32) {
      throw BundleError.invalidInput(
        "content_sha256",
        "expected 32-byte digest",
      );
    }
    const bClean = validateBytesInput(
      rawBindingSha256,
      "binding_sha256",
      32,
      "MAX_ASSET_ID_BYTES",
    );
    if (bClean.byteLength !== 32) {
      throw BundleError.invalidInput(
        "binding_sha256",
        "expected 32-byte digest",
      );
    }
    const cCopy = new Uint8Array(cClean);
    const bCopy = new Uint8Array(bClean);
    const expected = computeAssetBindingSha256(assetId, relPath, bl, cCopy);
    if (!constantTimeEqual32(expected, bCopy)) {
      throw BundleError.checksumMismatch(0);
    }

    this.assetId = assetId;
    this.kind = kind;
    this.relPath = relPath;
    this.byteLen = bl;
    this.#contentSha256 = cCopy;
    this.#bindingSha256 = bCopy;
    validAssetRefs.add(this);
    Object.freeze(this);
  }

  /** Return a defensive copy of the 32-byte content SHA-256 digest. */
  get contentSha256(): Uint8Array {
    return new Uint8Array(this.#contentSha256);
  }

  /** Return a defensive copy of the 32-byte binding SHA-256 digest. */
  get bindingSha256(): Uint8Array {
    return new Uint8Array(this.#bindingSha256);
  }

  /** Construct and validate an `AssetRef` from an explicit content digest. */
  static create(
    assetId: string,
    kind: AssetKind,
    relPathRaw: string,
    byteLen: number,
    contentSha256: Uint8Array,
    budget?: WorkBudget,
  ): AssetRef {
    const b = resolveWorkBudget(budget);
    b.charge(1);
    validateAssetId(assetId);
    const validKind = parseAssetKind(kind);
    const relPath = validateRelativePath(relPathRaw, b);
    const bindingSha256 = computeAssetBindingSha256(
      assetId,
      relPath,
      byteLen,
      contentSha256,
    );
    b.chargeAlloc(assetId.length);
    return new AssetRef({
      assetId,
      kind: validKind,
      relPath,
      byteLen,
      contentSha256,
      bindingSha256,
    });
  }

  /** Construct a content-addressed `AssetRef` by hashing `data` under `budget`. */
  static fromBytes(
    assetId: string,
    kind: AssetKind,
    relPathRaw: string,
    data: Uint8Array,
    budget?: WorkBudget,
  ): AssetRef {
    const b = resolveWorkBudget(budget);
    const clean = validateBytesInput(
      data,
      "asset_bytes",
      MAX_ALLOC_BYTES,
      "MAX_ALLOC_BYTES",
    );
    const byteLen = clean.byteLength;
    if (byteLen > MAX_ASSET_BYTES) {
      throw BundleError.limitExceeded(
        "MAX_ASSET_BYTES",
        byteLen,
        MAX_ASSET_BYTES,
      );
    }
    const contentSha256 = sha256BytesBudgeted(clean, b);
    return AssetRef.create(
      assetId,
      kind,
      relPathRaw,
      byteLen,
      contentSha256,
      b,
    );
  }

  /** Convert this `AssetRef` into a canonical `Map<string, JsonValue>`. */
  toJsonValue(): Map<string, JsonValue> {
    return new Map<string, JsonValue>([
      ["asset_id", this.assetId],
      ["binding_sha256", encodeHexLower(this.#bindingSha256)],
      ["byte_len", this.byteLen],
      ["content_sha256", encodeHexLower(this.#contentSha256)],
      ["kind", this.kind],
      ["rel_path", this.relPath.asStr()],
    ]);
  }

  /** Re-verify `assetId`, `byteLen`, and `bindingSha256`. */
  validateIntegrity(): void {
    const expected = computeAssetBindingSha256(
      this.assetId,
      this.relPath,
      this.byteLen,
      this.#contentSha256,
    );
    if (!constantTimeEqual32(expected, this.#bindingSha256)) {
      throw BundleError.checksumMismatch(0);
    }
  }

  /** Value equality comparison against another `AssetRef`. */
  equals(other: unknown): boolean {
    if (!(other instanceof AssetRef) || !validAssetRefs.has(other)) {
      return false;
    }
    return (
      this.assetId === other.assetId &&
      this.kind === other.kind &&
      this.relPath.asStr() === other.relPath.asStr() &&
      this.byteLen === other.byteLen &&
      constantTimeEqual32(this.#contentSha256, other.#contentSha256) &&
      constantTimeEqual32(this.#bindingSha256, other.#bindingSha256)
    );
  }

  /** Parse and strictly validate an `AssetRef` from a JSON `Map` or plain object. */
  static fromJsonValue(val: unknown, budget?: WorkBudget): AssetRef {
    const b = resolveWorkBudget(budget);
    const map = toCheckedJsonMap(val, "asset", "asset entry must be a JSON object");

    if (map.has("is_symlink") || map.has("symlink_target")) {
      throw BundleError.pathViolation(
        "symlink/junction metadata is forbidden in project bundle",
      );
    }
    const entryTypeRaw = map.get("entry_type");
    if (typeof entryTypeRaw === "string") {
      validateNonSymlinkMetadata(entryTypeRaw, undefined, false);
    }
    const kindRaw = map.get("kind");
    if (typeof kindRaw === "string") {
      validateNonSymlinkMetadata(kindRaw, undefined, false);
    }

    for (const key of map.keys()) {
      if (!ALLOWED_ASSET_KEYS.has(key)) {
        throw BundleError.invalidInput(
          "asset",
          `unknown asset field '${key}'`,
        );
      }
    }

    const assetId = map.get("asset_id");
    if (typeof assetId !== "string") {
      throw BundleError.invalidInput("asset_id", "missing string field");
    }
    const kind = parseAssetKind(kindRaw);
    const relPath = map.get("rel_path");
    if (typeof relPath !== "string") {
      throw BundleError.invalidInput("rel_path", "missing string field");
    }
    const byteLen = map.get("byte_len");
    if (
      typeof byteLen !== "number" ||
      !Number.isSafeInteger(byteLen) ||
      byteLen < 0
    ) {
      throw BundleError.invalidInput(
        "byte_len",
        "missing unsigned integer field",
      );
    }
    const contentHex = map.get("content_sha256");
    if (typeof contentHex !== "string") {
      throw BundleError.invalidInput(
        "content_sha256",
        "missing 64-hex string field",
      );
    }
    const contentSha256 = decodeHexDigest(contentHex);
    const bindingHex = map.get("binding_sha256");
    if (typeof bindingHex !== "string") {
      throw BundleError.invalidInput(
        "binding_sha256",
        "missing 64-hex binding_sha256 field",
      );
    }
    const claimedBinding = decodeHexDigest(bindingHex);

    const asset = AssetRef.create(
      assetId,
      kind,
      relPath,
      byteLen,
      contentSha256,
      b,
    );
    if (!constantTimeEqual32(claimedBinding, asset.#bindingSha256)) {
      throw BundleError.checksumMismatch(0);
    }
    return asset;
  }
}

/** Validate `value` is a genuine `AssetRef` via `WeakSet` brand. */
export function assertAssetRef(value: unknown): AssetRef {
  if (!(value instanceof AssetRef) || !validAssetRefs.has(value)) {
    throw BundleError.invalidInput(
      "asset",
      `expected AssetRef, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Verify in-memory clip `data` against an `AssetRef` under `budget`. */
export function verifyAssetBytes(
  asset: AssetRef,
  data: Uint8Array,
  budget?: WorkBudget,
): void {
  const b = resolveWorkBudget(budget);
  b.charge(1);
  const validAsset = assertAssetRef(asset);
  const clean = validateBytesInput(
    data,
    "asset_bytes",
    MAX_ALLOC_BYTES,
    "MAX_ALLOC_BYTES",
  );
  if (clean.byteLength !== validAsset.byteLen) {
    throw BundleError.checksumMismatch(0);
  }
  validAsset.validateIntegrity();
  const actualDigest = sha256BytesBudgeted(clean, b);
  if (!constantTimeEqual32(actualDigest, validAsset.contentSha256)) {
    throw BundleError.checksumMismatch(0);
  }
}

function toCheckedJsonMap(
  val: unknown,
  field: string,
  msg: string,
): Map<string, unknown> {
  if (val instanceof Map) {
    return val as Map<string, unknown>;
  }
  if (
    val !== null &&
    typeof val === "object" &&
    !Array.isArray(val) &&
    !ArrayBuffer.isView(val)
  ) {
    const rec = assertPlainRecord(val, field);
    const out = new Map<string, unknown>();
    const keys = Object.keys(rec);
    for (let i = 0; i < keys.length; i++) {
      out.set(keys[i], readOwnProp(rec, keys[i]));
    }
    return out;
  }
  throw BundleError.invalidInput(field, msg);
}

function compareAscii(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

function binarySearchAsset(assets: readonly AssetRef[], assetId: string): number {
  let lo = 0;
  let hi = assets.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (assets[mid].assetId < assetId) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  return lo;
}

function appendJsonChunk(
  chunks: Uint8Array[],
  totalBytes: number,
  chunk: Uint8Array,
  budget: WorkBudget,
): number {
  const nextLen = totalBytes + chunk.byteLength;
  if (nextLen > MAX_MANIFEST_BYTES) {
    throw BundleError.limitExceeded(
      "MAX_MANIFEST_BYTES",
      nextLen,
      MAX_MANIFEST_BYTES,
    );
  }
  budget.chargeAlloc(chunk.byteLength);
  chunks.push(chunk);
  return nextLen;
}

const C_ASSETS_OPEN = utf8Encoder.encode('{"assets":[');
const C_COMMA = utf8Encoder.encode(",");
const C_ASSET_ID = utf8Encoder.encode('{"asset_id":');
const C_BINDING = utf8Encoder.encode(',"binding_sha256":"');
const C_BYTE_LEN = utf8Encoder.encode('","byte_len":');
const C_CONTENT = utf8Encoder.encode(',"content_sha256":"');
const C_KIND = utf8Encoder.encode('","kind":"');
const C_REL_PATH = utf8Encoder.encode('","rel_path":');
const C_RBRACE = utf8Encoder.encode("}");
const C_RBRACKET = utf8Encoder.encode("]");
const C_EDL = utf8Encoder.encode(',"edl":');
const C_FRAME_RATE = utf8Encoder.encode(',"frame_rate":"');
const C_QUOTE = utf8Encoder.encode('"');
const C_LABELS = utf8Encoder.encode(',"labels":');
const C_PROJECT_NAME = utf8Encoder.encode(',"project_name":');
const C_SAMPLE_RATE = utf8Encoder.encode(',"sample_rate_hz":');
const C_SCHEMA_VER = utf8Encoder.encode(',"schema_version":');
const C_TRACKS = utf8Encoder.encode(',"tracks_count":');

/** Options to construct a validated `ProjectManifest`. */
export interface ProjectManifestInit {
  readonly projectName: string;
  readonly sampleRateHz: number;
  readonly frameRate: EdlFrameRate;
  readonly tracksCount: number;
  readonly schemaVersion?: string;
  readonly assets?: readonly AssetRef[];
  readonly labels?: readonly AudacityLabel[];
  readonly edl?: EdlDocument | null;
}

const validManifests = new WeakSet<ProjectManifest>();

/** Canonical audio project bundle manifest (`aud10-project-bundle-v1`). */
export class ProjectManifest {
  readonly schemaVersion: string;
  #projectName: string;
  readonly sampleRateHz: number;
  readonly frameRate: EdlFrameRate;
  #tracksCount: number;
  #assets: AssetRef[];
  #labels: AudacityLabel[];
  #edl: EdlDocument | null;

  constructor(init: ProjectManifestInit) {
    const rec = assertPlainRecord(init, "init");
    const rawSchemaVersion = readOwnProp(rec, "schemaVersion");
    const rawProjectName = readOwnProp(rec, "projectName");
    const rawSampleRateHz = readOwnProp(rec, "sampleRateHz");
    const rawFrameRate = readOwnProp(rec, "frameRate");
    const rawTracksCount = readOwnProp(rec, "tracksCount");
    const rawAssetsProp = readOwnProp(rec, "assets");
    const rawLabelsProp = readOwnProp(rec, "labels");
    const rawEdlProp = readOwnProp(rec, "edl");

    const sv = rawSchemaVersion ?? SCHEMA_VERSION;
    if (typeof sv !== "string" || sv !== SCHEMA_VERSION) {
      throw BundleError.invalidInput(
        "schema_version",
        `expected '${SCHEMA_VERSION}'`,
      );
    }
    const projectName = validateProjectName(rawProjectName);
    const sampleRateHz = validateSampleRate(rawSampleRateHz);
    const frameRate = parseEdlFrameRate(rawFrameRate);
    const tc = validateSignedSafeInt("tracks_count", rawTracksCount);
    if (tc < 0) {
      throw BundleError.invalidInput("tracks_count", "must be >= 0");
    }
    if (tc > MAX_TRACKS) {
      throw BundleError.limitExceeded("MAX_TRACKS", tc, MAX_TRACKS);
    }

    const rawAssets = copyDenseArray(
      rawAssetsProp ?? [],
      "MAX_ASSETS",
      MAX_ASSETS,
      "MAX_ASSETS",
    );
    const normAssets: AssetRef[] = [];
    const seenIds = new Set<string>();
    const seenPaths = new Set<string>();
    for (let idx = 0; idx < rawAssets.length; idx++) {
      const item = assertAssetRef(rawAssets[idx]);
      item.validateIntegrity();
      if (seenIds.has(item.assetId)) {
        throw BundleError.duplicateKey(item.assetId);
      }
      if (seenPaths.has(item.relPath.asStr())) {
        throw BundleError.duplicateKey(item.relPath.asStr());
      }
      seenIds.add(item.assetId);
      seenPaths.add(item.relPath.asStr());
      normAssets.push(item);
    }
    normAssets.sort((a, b) => compareAscii(a.assetId, b.assetId));

    const rawLabels = copyDenseArray(
      rawLabelsProp ?? [],
      "MAX_LABELS",
      MAX_LABELS,
      "MAX_LABELS",
    );
    const normLabels: AudacityLabel[] = [];
    let prevStart = 0.0;
    for (let idx = 0; idx < rawLabels.length; idx++) {
      const lbl = assertAudacityLabel(rawLabels[idx]);
      if (lbl.startSec < prevStart) {
        throw BundleError.malformedExchange(
          idx + 1,
          "label start_sec must be non-decreasing",
        );
      }
      prevStart = lbl.startSec;
      normLabels.push(lbl);
    }

    let edl: EdlDocument | null = null;
    if (rawEdlProp !== undefined && rawEdlProp !== null) {
      edl = assertEdlDocument(rawEdlProp);
    }

    this.schemaVersion = sv;
    this.#projectName = projectName;
    this.sampleRateHz = sampleRateHz;
    this.frameRate = frameRate;
    this.#tracksCount = tc;
    this.#assets = normAssets;
    this.#labels = normLabels;
    this.#edl = edl;
    validManifests.add(this);
    Object.freeze(this);
  }

  /** Create a validated empty `ProjectManifest`. */
  static new(
    projectName: string,
    sampleRateHz: number,
    frameRate: EdlFrameRate,
    tracksCount: number,
  ): ProjectManifest {
    return new ProjectManifest({
      projectName,
      sampleRateHz,
      frameRate,
      tracksCount,
    });
  }

  /** Project display name (`1..=256` UTF-8 bytes). */
  get projectName(): string {
    return this.#projectName;
  }

  /** Declared track count (`0..=MAX_TRACKS`). */
  get tracksCount(): number {
    return this.#tracksCount;
  }

  /** Frozen shallow snapshot of sorted content-addressed assets. */
  get assets(): readonly AssetRef[] {
    return Object.freeze(this.#assets.slice());
  }

  /** Frozen shallow snapshot of Audacity labels. */
  get labels(): readonly AudacityLabel[] {
    return Object.freeze(this.#labels.slice());
  }

  /** Optional CMX 3600 EDL document. */
  get edl(): EdlDocument | null {
    return this.#edl;
  }

  /** Update validated `projectName`. */
  setProjectName(name: string): void {
    this.#projectName = validateProjectName(name);
  }

  /** Update validated `tracksCount`. */
  setTracksCount(tracksCount: number): void {
    const tc = validateSignedSafeInt("tracks_count", tracksCount);
    if (tc < 0) {
      throw BundleError.invalidInput("tracks_count", "must be >= 0");
    }
    if (tc > MAX_TRACKS) {
      throw BundleError.limitExceeded("MAX_TRACKS", tc, MAX_TRACKS);
    }
    this.#tracksCount = tc;
  }

  /** Append validated non-decreasing `AudacityLabel` entries. */
  appendLabels(parsed: readonly AudacityLabel[]): void {
    const seq = copyDenseArray(parsed, "MAX_LABELS", MAX_LABELS, "MAX_LABELS");
    if (this.#labels.length + seq.length > MAX_LABELS) {
      throw BundleError.limitExceeded(
        "MAX_LABELS",
        this.#labels.length + seq.length,
        MAX_LABELS,
      );
    }
    let prevStart =
      this.#labels.length > 0
        ? this.#labels[this.#labels.length - 1].startSec
        : 0.0;
    const validated: AudacityLabel[] = [];
    for (let i = 0; i < seq.length; i++) {
      const lbl = assertAudacityLabel(seq[i]);
      if (lbl.startSec < prevStart) {
        throw BundleError.malformedExchange(
          i + 1,
          "appended label precedes existing label start_sec",
        );
      }
      prevStart = lbl.startSec;
      validated.push(lbl);
    }
    for (let i = 0; i < validated.length; i++) {
      this.#labels.push(validated[i]);
    }
  }

  /** Set or clear the manifest's `EdlDocument`. */
  setEdl(edl: EdlDocument | null): void {
    this.#edl = edl === null ? null : assertEdlDocument(edl);
  }

  /** Create a deep structural clone of this `ProjectManifest`. */
  clone(): ProjectManifest {
    return new ProjectManifest({
      projectName: this.#projectName,
      sampleRateHz: this.sampleRateHz,
      frameRate: this.frameRate,
      tracksCount: this.#tracksCount,
      schemaVersion: this.schemaVersion,
      assets: this.#assets,
      labels: this.#labels,
      edl: this.#edl,
    });
  }

  /** Add a content-addressed `AssetRef` sorted by `assetId`. */
  addAsset(asset: AssetRef, budget?: WorkBudget): void {
    const b = resolveWorkBudget(budget);
    b.charge(1);
    const validAsset = assertAssetRef(asset);
    validAsset.validateIntegrity();
    if (this.#assets.length >= MAX_ASSETS) {
      throw BundleError.limitExceeded(
        "MAX_ASSETS",
        this.#assets.length + 1,
        MAX_ASSETS,
      );
    }
    const allocCost =
      128 +
      validAsset.assetId.length +
      utf8Encoder.encode(validAsset.relPath.asStr()).byteLength;
    b.chargeBoth(Math.max(1, this.#assets.length), allocCost);
    for (let i = 0; i < this.#assets.length; i++) {
      const existing = this.#assets[i];
      if (existing.assetId === validAsset.assetId) {
        throw BundleError.duplicateKey(validAsset.assetId);
      }
      if (existing.relPath.asStr() === validAsset.relPath.asStr()) {
        throw BundleError.duplicateKey(validAsset.relPath.asStr());
      }
    }
    const pos = binarySearchAsset(this.#assets, validAsset.assetId);
    this.#assets.splice(pos, 0, validAsset);
  }

  /** Remove and return an asset by `assetId`. */
  removeAsset(assetId: string, budget?: WorkBudget): AssetRef {
    const b = resolveWorkBudget(budget);
    b.charge(1);
    if (typeof assetId !== "string") {
      throw BundleError.invalidInput(
        "asset_id",
        `expected string, got ${safeFormatValue(assetId)}`,
      );
    }
    const idx = binarySearchAsset(this.#assets, assetId);
    if (idx >= this.#assets.length || this.#assets[idx].assetId !== assetId) {
      throw BundleError.invalidInput(
        "asset_id",
        `asset '${assetId}' not found`,
      );
    }
    const shiftWork = Math.max(1, this.#assets.length - idx);
    b.charge(shiftWork);
    const [removed] = this.#assets.splice(idx, 1);
    return removed;
  }

  /** Look up an asset by `assetId` in `O(log N)`. */
  getAsset(assetId: string): AssetRef | null {
    if (typeof assetId !== "string") {
      throw BundleError.invalidInput(
        "asset_id",
        `expected string, got ${safeFormatValue(assetId)}`,
      );
    }
    const idx = binarySearchAsset(this.#assets, assetId);
    if (idx < this.#assets.length && this.#assets[idx].assetId === assetId) {
      return this.#assets[idx];
    }
    return null;
  }

  /** Value equality check against another `ProjectManifest`. */
  equals(other: unknown): boolean {
    if (!(other instanceof ProjectManifest) || !validManifests.has(other)) {
      return false;
    }
    if (
      this.schemaVersion !== other.schemaVersion ||
      this.#projectName !== other.#projectName ||
      this.sampleRateHz !== other.sampleRateHz ||
      this.frameRate !== other.frameRate ||
      this.#tracksCount !== other.#tracksCount ||
      this.#assets.length !== other.#assets.length ||
      this.#labels.length !== other.#labels.length
    ) {
      return false;
    }
    for (let i = 0; i < this.#assets.length; i++) {
      if (!this.#assets[i].equals(other.#assets[i])) {
        return false;
      }
    }
    for (let i = 0; i < this.#labels.length; i++) {
      const a = this.#labels[i];
      const b = other.#labels[i];
      if (
        a.startSec !== b.startSec ||
        a.endSec !== b.endSec ||
        a.text !== b.text
      ) {
        return false;
      }
    }
    if (this.#edl === null && other.#edl === null) return true;
    if (this.#edl === null || other.#edl === null) return false;
    return (
      formatCmx3600Edl(this.#edl) === formatCmx3600Edl(other.#edl)
    );
  }

  /** Serialize into canonical compact deterministic UTF-8 JSON bytes. */
  toCanonicalJsonBytes(budget?: WorkBudget): Uint8Array {
    const b = resolveWorkBudget(budget);
    b.charge(1);
    validateProjectName(this.#projectName);
    validateSampleRate(this.sampleRateHz);
    parseEdlFrameRate(this.frameRate);
    if (this.#assets.length > MAX_ASSETS) {
      throw BundleError.limitExceeded(
        "MAX_ASSETS",
        this.#assets.length,
        MAX_ASSETS,
      );
    }
    if (this.#labels.length > MAX_LABELS) {
      throw BundleError.limitExceeded(
        "MAX_LABELS",
        this.#labels.length,
        MAX_LABELS,
      );
    }

    const refsAlloc = this.#assets.length * 8;
    const sortWork = Math.max(1, this.#assets.length) * 2;
    b.chargeBoth(sortWork, refsAlloc);

    const sortedRefs = this.#assets
      .slice()
      .sort((a, c) => compareAscii(a.assetId, c.assetId));
    const seenIds = new Set<string>();
    const seenPaths = new Set<string>();
    for (let i = 0; i < sortedRefs.length; i++) {
      b.charge(1);
      const a = sortedRefs[i];
      a.validateIntegrity();
      if (seenIds.has(a.assetId)) {
        throw BundleError.duplicateKey(a.assetId);
      }
      if (seenPaths.has(a.relPath.asStr())) {
        throw BundleError.duplicateKey(a.relPath.asStr());
      }
      seenIds.add(a.assetId);
      seenPaths.add(a.relPath.asStr());
    }

    const edlStr =
      this.#edl !== null ? formatCmx3600Edl(this.#edl, b) : null;
    const labelsStr =
      this.#labels.length > 0 ? formatAudacityLabels(this.#labels, b) : null;

    const chunks: Uint8Array[] = [];
    let totalBytes = 0;
    totalBytes = appendJsonChunk(chunks, totalBytes, C_ASSETS_OPEN, b);
    for (let idx = 0; idx < sortedRefs.length; idx++) {
      b.charge(1);
      const a = sortedRefs[idx];
      if (idx > 0) {
        totalBytes = appendJsonChunk(chunks, totalBytes, C_COMMA, b);
      }
      totalBytes = appendJsonChunk(chunks, totalBytes, C_ASSET_ID, b);
      totalBytes = appendJsonChunk(
        chunks,
        totalBytes,
        escapeJsonStrBytes(a.assetId, b),
        b,
      );
      totalBytes = appendJsonChunk(chunks, totalBytes, C_BINDING, b);
      totalBytes = appendJsonChunk(
        chunks,
        totalBytes,
        utf8Encoder.encode(encodeHexLower(a.bindingSha256)),
        b,
      );
      totalBytes = appendJsonChunk(chunks, totalBytes, C_BYTE_LEN, b);
      totalBytes = appendJsonChunk(
        chunks,
        totalBytes,
        utf8Encoder.encode(String(a.byteLen)),
        b,
      );
      totalBytes = appendJsonChunk(chunks, totalBytes, C_CONTENT, b);
      totalBytes = appendJsonChunk(
        chunks,
        totalBytes,
        utf8Encoder.encode(encodeHexLower(a.contentSha256)),
        b,
      );
      totalBytes = appendJsonChunk(chunks, totalBytes, C_KIND, b);
      totalBytes = appendJsonChunk(
        chunks,
        totalBytes,
        utf8Encoder.encode(a.kind),
        b,
      );
      totalBytes = appendJsonChunk(chunks, totalBytes, C_REL_PATH, b);
      totalBytes = appendJsonChunk(
        chunks,
        totalBytes,
        escapeJsonStrBytes(a.relPath.asStr(), b),
        b,
      );
      totalBytes = appendJsonChunk(chunks, totalBytes, C_RBRACE, b);
    }
    totalBytes = appendJsonChunk(chunks, totalBytes, C_RBRACKET, b);

    if (edlStr !== null) {
      totalBytes = appendJsonChunk(chunks, totalBytes, C_EDL, b);
      totalBytes = appendJsonChunk(
        chunks,
        totalBytes,
        escapeJsonStrBytes(edlStr, b),
        b,
      );
    }
    totalBytes = appendJsonChunk(chunks, totalBytes, C_FRAME_RATE, b);
    totalBytes = appendJsonChunk(
      chunks,
      totalBytes,
      utf8Encoder.encode(this.frameRate),
      b,
    );
    totalBytes = appendJsonChunk(chunks, totalBytes, C_QUOTE, b);
    if (labelsStr !== null) {
      totalBytes = appendJsonChunk(chunks, totalBytes, C_LABELS, b);
      totalBytes = appendJsonChunk(
        chunks,
        totalBytes,
        escapeJsonStrBytes(labelsStr, b),
        b,
      );
    }
    totalBytes = appendJsonChunk(chunks, totalBytes, C_PROJECT_NAME, b);
    totalBytes = appendJsonChunk(
      chunks,
      totalBytes,
      escapeJsonStrBytes(this.#projectName, b),
      b,
    );
    totalBytes = appendJsonChunk(chunks, totalBytes, C_SAMPLE_RATE, b);
    totalBytes = appendJsonChunk(
      chunks,
      totalBytes,
      utf8Encoder.encode(String(this.sampleRateHz)),
      b,
    );
    totalBytes = appendJsonChunk(chunks, totalBytes, C_SCHEMA_VER, b);
    totalBytes = appendJsonChunk(
      chunks,
      totalBytes,
      escapeJsonStrBytes(this.schemaVersion, b),
      b,
    );
    totalBytes = appendJsonChunk(chunks, totalBytes, C_TRACKS, b);
    totalBytes = appendJsonChunk(
      chunks,
      totalBytes,
      utf8Encoder.encode(String(this.#tracksCount)),
      b,
    );
    totalBytes = appendJsonChunk(chunks, totalBytes, C_RBRACE, b);

    const out = new Uint8Array(totalBytes);
    let offset = 0;
    for (let i = 0; i < chunks.length; i++) {
      out.set(chunks[i], offset);
      offset += chunks[i].byteLength;
    }
    return out;
  }

  /** Compute FIPS 180-4 SHA-256 digest of `toCanonicalJsonBytes(budget)`. */
  manifestSha256(budget?: WorkBudget): Uint8Array {
    const b = resolveWorkBudget(budget);
    const raw = this.toCanonicalJsonBytes(b);
    return sha256BytesBudgeted(raw, b);
  }

  /** Parse and strictly validate a `ProjectManifest` from JSON bytes. */
  static fromJsonBytes(data: Uint8Array, budget?: WorkBudget): ProjectManifest {
    const b = resolveWorkBudget(budget);
    const val = parseJsonBudgeted(data, b);
    const map = toCheckedJsonMap(
      val,
      "manifest",
      "root JSON value must be an object",
    );

    if (map.has("is_symlink") || map.has("symlink_target")) {
      throw BundleError.pathViolation(
        "symlink/junction metadata is forbidden in project manifest",
      );
    }
    const entryTypeRaw = map.get("entry_type");
    if (typeof entryTypeRaw === "string") {
      validateNonSymlinkMetadata(entryTypeRaw, undefined, false);
    }

    for (const key of map.keys()) {
      if (!ALLOWED_MANIFEST_KEYS.has(key)) {
        throw BundleError.invalidInput(
          "manifest",
          `unknown manifest key '${key}'`,
        );
      }
    }

    const schemaVersion = map.get("schema_version");
    if (typeof schemaVersion !== "string") {
      throw BundleError.invalidInput("schema_version", "missing string field");
    }
    if (schemaVersion !== SCHEMA_VERSION) {
      throw BundleError.invalidInput(
        "schema_version",
        `expected '${SCHEMA_VERSION}', got '${schemaVersion}'`,
      );
    }

    const projectName = map.get("project_name");
    if (typeof projectName !== "string") {
      throw BundleError.invalidInput("project_name", "missing string field");
    }

    const srRaw = map.get("sample_rate_hz");
    if (typeof srRaw !== "number" || !Number.isSafeInteger(srRaw) || srRaw < 0) {
      throw BundleError.invalidInput(
        "sample_rate_hz",
        "missing integer field",
      );
    }
    if (srRaw > U32_MAX) {
      throw BundleError.invalidInput(
        "sample_rate_hz",
        "sample_rate_hz out of u32 bounds",
      );
    }

    let frameRateStr: unknown = "30";
    if (map.has("frame_rate")) {
      frameRateStr = map.get("frame_rate");
      if (typeof frameRateStr !== "string") {
        throw BundleError.invalidInput(
          "frame_rate",
          "frame_rate must be a string",
        );
      }
    }
    const frameRate = parseEdlFrameRate(frameRateStr);

    const tracksRaw = map.get("tracks_count");
    if (
      typeof tracksRaw !== "number" ||
      !Number.isSafeInteger(tracksRaw) ||
      tracksRaw < 0
    ) {
      throw BundleError.invalidInput("tracks_count", "missing integer field");
    }
    if (tracksRaw > MAX_TRACKS) {
      throw BundleError.limitExceeded("MAX_TRACKS", tracksRaw, MAX_TRACKS);
    }

    const manifest = ProjectManifest.new(
      projectName,
      srRaw,
      frameRate,
      tracksRaw,
    );

    const assetsArr = map.get("assets");
    if (!Array.isArray(assetsArr)) {
      throw BundleError.invalidInput("assets", "missing array field");
    }
    if (assetsArr.length > MAX_ASSETS) {
      throw BundleError.limitExceeded(
        "MAX_ASSETS",
        assetsArr.length,
        MAX_ASSETS,
      );
    }
    b.chargeAlloc(assetsArr.length * 128);

    const seenIds = new Set<string>();
    const seenPaths = new Set<string>();
    const parsedAssets: AssetRef[] = [];
    for (let i = 0; i < assetsArr.length; i++) {
      const asset = AssetRef.fromJsonValue(assetsArr[i], b);
      if (seenIds.has(asset.assetId)) {
        throw BundleError.duplicateKey(asset.assetId);
      }
      if (seenPaths.has(asset.relPath.asStr())) {
        throw BundleError.duplicateKey(asset.relPath.asStr());
      }
      seenIds.add(asset.assetId);
      seenPaths.add(asset.relPath.asStr());
      parsedAssets.push(asset);
    }
    parsedAssets.sort((a, c) => compareAscii(a.assetId, c.assetId));
    for (let i = 0; i < parsedAssets.length; i++) {
      manifest.#assets.push(parsedAssets[i]);
    }

    if (map.has("labels")) {
      const labelsVal = map.get("labels");
      if (typeof labelsVal !== "string") {
        throw BundleError.invalidInput(
          "labels",
          "labels must be an Audacity label track string",
        );
      }
      manifest.appendLabels(parseAudacityLabels(labelsVal, b));
    }

    if (map.has("edl")) {
      const edlVal = map.get("edl");
      if (typeof edlVal !== "string") {
        throw BundleError.invalidInput(
          "edl",
          "edl must be a CMX 3600 EDL string",
        );
      }
      manifest.setEdl(parseCmx3600Edl(edlVal, frameRate, b));
    }

    return manifest;
  }
}

/** Validate `value` is a genuine `ProjectManifest` via `WeakSet` brand. */
export function assertProjectManifest(value: unknown): ProjectManifest {
  if (!(value instanceof ProjectManifest) || !validManifests.has(value)) {
    throw BundleError.invalidInput(
      "manifest",
      `expected ProjectManifest, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}
