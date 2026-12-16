# Changelog

## [Unreleased]

### Added

- CAS02 pure core (`cas02.go`): `Digest`, `HashAlgorithm`,
  `ObjectBackend`, `VerifiedCAS`, `MemoryBackend` and the
  `InvalidDigest`/`MissingObject`/`CorruptObject`/`BackendError`/
  `ObjectTooLarge` error taxonomy, per
  `code/specs/CAS02-reusable-verified-object-store.md`. Legacy SHA-1
  facade untouched.
- CAS02 file adapter (`cas02_file.go`): `FileBackend` (shared
  `<root>/<algorithm>/<hex>` layout, exclusive staging, flush,
  hard-link no-replace publication, symlink refusal, bounded reads,
  idempotent close) and the `OpenBackend` factory (memory/file/auto
  profiles). Capability manifest modernized to v1; conformance pinned
  against the `cas-addresses-v1` vector family.

## [0.1.0] - 2026-04-12

### Added

- `BlobStore` interface: `Put`, `Get`, `Exists`, `KeysWithPrefix` — the single
  abstraction over any byte-blob backend.
- `ContentAddressableStore[S BlobStore]` — generic CAS wrapper that automatically
  keys content by SHA-1, verifies integrity on every read, and resolves
  abbreviated hex prefixes to full 20-byte keys.
- `LocalDiskStore` — filesystem backend using Git's 2/38 fanout layout
  (`<root>/<xx>/<38-hex-chars>`). Atomic writes via PID+timestamp temp file and
  `os.Rename`.
- `MemStore` — in-memory backend backed by a `map[[20]byte][]byte`, useful for
  tests and as a reference implementation of `BlobStore`.
- `CasError` typed error with `ErrKind` discriminator covering: `ErrKindStore`,
  `ErrKindNotFound`, `ErrKindCorrupted`, `ErrKindAmbiguous`,
  `ErrKindPrefixMissing`, `ErrKindInvalidPrefix`.
- `KeyToHex` / `HexToKey` hex utility functions.
- `ErrNotFound` sentinel error for `BlobStore.Get`.
- Comprehensive test suite: round-trip (empty, small, 1 MiB), idempotent put,
  not-found, corrupted file, exists before/after, FindByPrefix (unique,
  ambiguous, not-found, invalid, empty, odd-length), 2/38 path layout
  verification, interface boxing, deduplication, known SHA-1 vectors, error
  unwrapping.
- Port of the Rust `coding-adventures-content-addressable-storage` crate, following the shared
  `code/specs/cas.md` specification.
