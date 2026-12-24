# Changelog

## 0.1.0

- Initial TypeScript implementation of `AUD10` (`@coding-adventures/audio-project-bundle`).
- Implemented `src/error.ts` and `src/budget.ts` with all `AUD10` caps (`MAX_MANIFEST_BYTES = 16777216`, `MAX_ASSETS = 16384`, `MAX_JSON_DEPTH = 32`, `MAX_WORK_BUDGET = 268435456`, `MAX_ALLOC_BYTES = 67108864`), `BundleError`, `WeakSet`-authenticated `WorkBudget` (zeroed on exhaustion, no rollback, upfront `checkAvailable`), `assertPlainRecord`, `readOwnProp`, `copyDenseArray`, `isRealUint8Array`/`isRealFloat64Array`, and `validateFiniteF64` (FTZ `1e-30`, `-0.0 -> +0.0`).
- Implemented `src/warrant_ops.ts` with all 8 exact `bigint` (`U64`) Warrant v1 operations (`validateManifestBytesU64`, `validateAssetBudgetU64`, `validateJournalStepU64`, `verifyChainStepU64`, `validatePathBoundsU64`, `validateWorkBudgetU64`, `validateAllocBudgetU64`, `validateEdlLabelBoundsU64`).
- Implemented `src/checksum.ts` (pure-TypeScript FIPS 180-4 SHA-256 `Sha256Hasher`, `sha256Bytes`, `sha256Hex`, budgeted variants, and Castagnoli CRC32C `crc32c`, `crc32cUpdate`, `crc32cBudgeted`).
- Implemented `src/path_guard.ts` (strict `CWE-22` relative path containment, Windows reserved device names including superscripts, NTFS ADS, BIDI/control characters, and `validateNonSymlinkMetadata`).
- Implemented `src/json_canon.ts` (iterative zero-regex RFC 8259 canonical JSON parser and serializer using `Map<string, JsonValue>` without prototype pollution).
- Implemented `src/manifest.ts` (`AssetKind`, `AssetRef`, `ProjectManifest` `aud10-project-bundle-v1`, `computeAssetBindingSha256`, `verifyAssetBytes`).
- Implemented `src/journal.ts` (`AJR1` checksummed `AutosaveJournal`, `verifyJournalStrict`, `recoverJournal`, `replayManifest`).
- Implemented `src/interchange.ts` (zero-regex CMX 3600 EDL with `CWE-116` guards and incremental Audacity Label Track parser/formatter).
- Added byte-identical `audio-project-bundle.warrant`, `required_capabilities.json` (`capabilities: []`), unit tests, zero-CVE hostile-input tests, and `SplitMix64` property-based tests via `@coding-adventures/test-bootstrap`.
