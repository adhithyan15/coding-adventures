# Changelog

## [Unreleased]

- New `cas02` module: CAS02 core plus memory backend (Digest, HashAlgorithm,
  ObjectBackend, VerifiedCas, MemoryBackend, closed error vocabulary) beside
  the untouched legacy SHA-1 API. Missing reads return `None`; bytes clone
  on the way in and out. Tested: identifiers, digests, algorithms, facade
  paths including collision and failure preservation, and memory hygiene.
- `FileBackend` at the shared `root/algorithm/hex` layout (exclusive-create
  staging, hard-link no-replace publication, symlink refusal, bounded reads)
  plus `open_backend` selecting `memory`, `file`, or `auto` behind the
  interface. Cross-language conformance against `cas-addresses-v1` vectors
  through the repo sha256 lane.
- Windows test build fixed: the `cas02` unit tests' `scratch` helper and its
  `SCRATCH_SEQ` counter were used only by the two `#[cfg(unix)]` opener tests,
  so on Windows they were dead code and `-D warnings` failed the build. A new
  `object_open_reads_regular_files_and_refuses_missing_ones` test runs on every
  platform: it proves the hardened Unix opener still reads a regular object
  byte for byte, tests the documented plain-open fallback on Windows, checks
  that a missing object is an error and is never created, and keeps `scratch`
  in use everywhere. No helper is gated or allowed as dead code.

## [0.1.0] - 2026-04-12

### Added
- `BlobStore` trait: pluggable backend interface with `put`, `get`, `exists`, `keys_with_prefix`
- `ContentAddressableStore<S>`: generic CAS wrapper that hashes with SHA-1, verifies integrity on read, and resolves abbreviated hex prefixes
- `LocalDiskStore`: filesystem backend using Git-style 2/38 fanout layout with atomic rename writes
- `CasError<E>`: typed error enum covering `NotFound`, `Corrupted`, `AmbiguousPrefix`, `PrefixNotFound`, `InvalidPrefix`, and `Store(E)`
- Utility functions `key_to_hex` and `hex_to_key` for converting between 20-byte keys and hex strings
