# Changelog

All notable changes to `coding-adventures-content-addressable-storage` will be documented here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).
This project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

- Fix `test_consumer_filelike_backend_needs_no_native_resource_provider`
  on Python 3.15, which broke main's scheduled full build. On 3.15
  `dataclasses._add_slots` lazily imports `inspect`, and `inspect.py`
  imports `os`. The test's import guard refused every `import os` whoever
  asked, so it blamed the package's `@dataclass(slots=True)`. The guard now
  attributes each import to its requester using the calling frame's globals
  and the `globals` argument. The package's own modules get an explicit
  allowlist (`__future__`, `re`, `collections.abc`, `dataclasses`, `typing`,
  and their own non-adapter modules). The consumer script may not import the
  native denylist. Adapter selection stays refused for every importer, at
  any depth below the package. Package code is unchanged.
- Standard-library internals are trusted only when the requesting frame is
  verified: it must be that module's own file running in that module's own
  namespace. While package code is anywhere on the stack, a verified stdlib
  module may request a denied module only through a reviewed pair, and only
  during that module's own first import. The only reviewed pair is
  `('inspect', 'os')`. The consumer also asserts that every denied stdlib
  request it records is on the reviewed list. This closes two regressions
  found in review: `exec("import os", {'__name__': 'inspect'})`, and
  laundering a string annotation through `typing.get_type_hints` after
  setting `__module__` to a stdlib name.
- Every guard argument must be an exact builtin type: `str` names and
  `fromlist` items, and a `dict` or `None` for globals, read with
  `dict.get`. A relative import needs an exact-`str` `__package__`. This
  refuses a `str` subclass whose `__eq__` always matches, and a `dict`
  subclass whose `.get` lies about `__package__`. The final checks now also
  assert that `backends` and `macos` were never loaded.
- The guard is now stricter for package code. It refuses `import inspect`
  to reach `inspect.os`, `importlib.import_module('os')`, and relative
  `__import__` calls anchored on a spoofed `__package__`. The old denylist
  guard let all three through.
- Add a regression test that rebuilds the 3.15 lazy-`inspect` shape on any
  Python version and asserts that it was exercised. Add negative controls
  that plant hostile imports in a temporary package copy, with an unmodified
  copy as a control. They cover each bypass above, plus a nested
  `.filesystem.nope` import that must be refused before `filesystem.py`
  runs.
- Known limits: the guard watches import requests, not object references.
  It does not catch attribute walks such as `typing.sys.modules['os']`, or
  a deliberate forgery of a reviewed requester's code and namespace. Static
  capability analysis should cover those, and should also flag `__module__`
  assignment, `exec`/`eval`/`compile`, and evaluators that take a
  namespace.

- Rename the descriptor-held filesystem backend to `LinuxFileBackend`,
  keeping `FileBackend` as a backwards-compatible alias.
- Add the Mac-specific `MacFileBackend` profile (same layout and
  protocol over portable POSIX operations) with its own test module.
- Harden `MacFileBackend`: non-blocking no-follow opens (a planted FIFO
  is refused, never blocks), owner-only namespaces, staged-temporary
  identity check before publication with publish-then-reread (Linux
  parity), and regression tests for each.
- Add CAS02's pure `Digest`, explicitly injected `HashAlgorithm`, narrow
  `ObjectBackend`, verified `put`/`get` facade, public `MemoryBackend` and an
  explicitly root-bound, context-managed Linux `LinuxFileBackend`.
- Verify actual stored bytes on duplicate insertion/read; distinguish missing,
  corrupt, backend, invalid-provider and bounded-size failures without exposing
  payload bytes in diagnostics. Use owned exclusive temporaries and no-replace
  publication; preserve uncertain replacement entries.
- Preserve the complete legacy SHA-1 profile in a lazily loaded compatibility
  module with original exported type identities and pickle module references.
  Pure imports select no native adapter. Existing legacy test bodies are unchanged.
- Document caller root authority, descriptor/concurrent-writer assumptions and
  capability-generation gaps; replace obsolete capability strings with the
  current schema's operation objects. No build/language/workflow policy is part
  of the reusable brick.
- Add package-level tests for the new profile while retaining legacy tests.

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_content_addressable_storage.py`).

## [0.1.0] — 2026-04-12

### Added

- `BlobStore` abstract base class with four abstract methods: `put`, `get`,
  `exists`, `keys_with_prefix`. Mirrors the Rust `BlobStore` trait.
- `ContentAddressableStore` class wrapping any `BlobStore`:
  - `put(data)` — SHA-1 hashes `data` and delegates to the backend.
  - `get(key)` — fetches from the backend and re-hashes for integrity.
  - `exists(key)` — thin delegation to the backend.
  - `find_by_prefix(hex_prefix)` — decodes abbreviated hex, scans via the
    backend, raises on ambiguity or no match.
  - `store` property — exposes the underlying `BlobStore`.
- `LocalDiskStore` filesystem backend using Git-style 2/38 fanout layout:
  - Atomic writes via temp file (PID + nanosecond timestamp suffix) +
    `os.replace()`.
  - Idempotent `put`: short-circuits if the object file already exists.
  - `keys_with_prefix` scans the relevant 2-char bucket directory, skips
    non-38-char files (temp files, artifacts).
- Typed exception hierarchy rooted at `CasError`:
  - `CasStoreError` — backend I/O failure.
  - `CasNotFoundError` — key absent from store.
  - `CasCorruptedError` — stored bytes hash mismatch.
  - `CasAmbiguousPrefixError` — prefix matches two or more keys.
  - `CasPrefixNotFoundError` — prefix matches zero keys.
  - `CasInvalidPrefixError` — empty string or non-hex characters.
- `key_to_hex` / `hex_to_key` utility functions.
- `_decode_hex_prefix` internal utility: right-pads odd-length hex strings
  before byte-decoding (nibble-prefix semantics, same as Git).
- Full type annotations; `mypy --strict` clean.
- Ruff lint passing (`E`, `W`, `F`, `I`, `UP`, `B`, `SIM`, `ANN`).
- Test suite in `tests/test_cas.py` covering:
  - Empty, small, and 1 MB round-trips.
  - Idempotent put.
  - `CasNotFoundError` on missing key.
  - `CasCorruptedError` on tampered file.
  - `exists()` before/after put.
  - `find_by_prefix` with unique, ambiguous, not-found, invalid, and empty
    prefix inputs.
  - 2/38 fanout directory creation and 38-char filename verification.
  - `BlobStore` abstractness (cannot instantiate directly or partially).
  - Error hierarchy subclass relationships and attribute presence.
  - `keys_with_prefix` edge cases (empty prefix, missing bucket, temp files).

### Port notes

Ported from the Rust `coding-adventures-content-addressable-storage` implementation. Key divergences:

- Python uses `hashlib.sha1()` directly (stdlib) rather than depending on
  `coding-adventures-sha1`. The Rust version needs its own SHA-1 because
  Rust's standard library has no built-in hash functions.
- Rust's generic `BlobStore::Error` associated type maps to plain Python
  exceptions (no parameterized generics needed).
- Rust's `[u8; 20]` fixed-size array becomes `bytes` (always 20 bytes).
- `match` statement used for `find_by_prefix` branching (Python 3.10+).
