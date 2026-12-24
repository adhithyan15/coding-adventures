# @coding-adventures/audio-project-bundle

Pure, deterministic, zero-dependency, zero-CVE TypeScript library implementing **AUD10**: in-memory audio project bundle persistence, canonical JSON manifests, FIPS 180-4 SHA-256 content-addressed clip references, strict `CWE-22` relative path containment, checksummed incremental recovery journaling, and CMX 3600 EDL / Audacity Label Track interchange.

## Features

- **Bounded Numeric Hygiene, `WorkBudget` & Warrant v1 Contract (`error.ts`, `budget.ts`, `warrant_ops.ts`)**:
  - Fail-closed `BundleError` taxonomy (`INVALID_INPUT`, `ARITHMETIC_OVERFLOW`, `LIMIT_EXCEEDED`, `PATH_VIOLATION`, `DUPLICATE_KEY`, `MALFORMED_JSON`, `CHECKSUM_MISMATCH`, `SEQUENCE_ERROR`, `MALFORMED_EXCHANGE`, `WORK_BUDGET_EXHAUSTED`).
  - Hardened `WorkBudget` (`WeakSet`-verified, zeroed on exhaustion, no rollback, upfront `checkAvailable` for both work units and `MAX_ALLOC_BYTES`).
  - Prototype-pollution and TOCTOU defenses (`assertPlainRecord`, `readOwnProp`, `copyDenseArray`, `isRealUint8Array`, `isRealFloat64Array`, `Number.isFinite` with subnormal FTZ `1e-30` and `-0.0 -> +0.0`).
  - All 8 exact `bigint` (`U64`) Warrant v1 operations (`validateManifestBytesU64`, `validateAssetBudgetU64`, `validateJournalStepU64`, `verifyChainStepU64`, `validatePathBoundsU64`, `validateWorkBudgetU64`, `validateAllocBudgetU64`, `validateEdlLabelBoundsU64`).
- **Pure-TS FIPS 180-4 SHA-256 & Castagnoli CRC32C (`checksum.ts`)**:
  - Streaming `Sha256Hasher` and budgeted/one-shot helpers (`sha256Bytes`, `sha256Hex`, `sha256BytesBudgeted`, `sha256HexBudgeted`, `crc32c`, `crc32cUpdate`, `crc32cBudgeted`).
- **Strict Relative Path Containment (`path_guard.ts`, `CWE-22`)**:
  - Rejects `..`, `.`, leading/trailing `/`, `//`, backslashes/UNC paths, drive letters & NTFS Alternate Data Streams (`:`), Windows invalid chars, NUL/control/BIDI chars, trailing spaces/dots, Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, `CLOCK$`, `COM1..9`, `LPT1..9`, superscript `COM¹..³`/`LPT¹..³`), and symlink/junction metadata (`validateNonSymlinkMetadata`).
- **Canonical JSON & Project Manifest (`json_canon.ts`, `manifest.ts`)**:
  - Iterative zero-recursion, zero-regex RFC 8259 parser/serializer (`MAX_JSON_DEPTH = 32`, `MAX_MANIFEST_BYTES = 16 MiB`, `Map<string, JsonValue>` for objects).
  - Rejects duplicate keys, trailing garbage, `NaN`/`Infinity`, malformed numbers, lone surrogates, unknown fields, and symlink metadata.
  - Content-addressed `AssetRef` (`computeAssetBindingSha256`, `verifyAssetBytes`) and `ProjectManifest` (`aud10-project-bundle-v1`).
- **Checksummed Recovery Journal (`journal.ts`)**:
  - Monotonic `AJR1` framed entries (`<= MAX_JOURNAL_ENTRIES = 65,536`) with SHA-256 chaining and Castagnoli CRC32C, `verifyJournalStrict`, `recoverJournal`, and `AutosaveJournal.replayManifest`.
- **CMX 3600 EDL & Audacity Label Track Interchange (`interchange.ts`)**:
  - Linear-time zero-regex parsers and formatters (`parseCmx3600Edl`, `formatCmx3600Edl`, `parseAudacityLabels`, `formatAudacityLabels`) with SMPTE timecodes (`24/25/29.97/30/48/50/60` fps) and `CWE-116` injection resistance.

## Usage

```ts
import {
  AssetKind,
  AssetRef,
  EdlFrameRate,
  ProjectManifest,
  WorkBudget,
  verifyAssetBytes,
} from "@coding-adventures/audio-project-bundle";

const budget = WorkBudget.new();
const clipData = new TextEncoder().encode("RIFF_PCM_DATA");
const asset = AssetRef.fromBytes(
  "take_01",
  AssetKind.AUDIO_PCM,
  "audio/takes/take_01.wav",
  clipData,
  budget,
);
verifyAssetBytes(asset, clipData, budget);

const manifest = ProjectManifest.new("Session", 48_000, EdlFrameRate.FPS_24, 2);
manifest.addAsset(asset, budget);
const jsonBytes = manifest.toCanonicalJsonBytes(budget);
const parsed = ProjectManifest.fromJsonBytes(jsonBytes, budget);
```
