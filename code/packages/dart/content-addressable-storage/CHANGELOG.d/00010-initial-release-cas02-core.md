## 0.1.0

- Initial release: CAS02 core plus memory backend in pure Dart. Digest,
  HashAlgorithm, ObjectBackend, VerifiedCAS, MemoryBackend with the spec's
  closed error vocabulary. Missing reads return null (Dart's spelling of
  the missing-key result); buffers are defensively copied. File backends
  and the selector factory follow in later slices.
- Tests: core unit tests (identifiers, digests, algorithms, facade paths
  including collision and failure wrapping) and memory backend tests
  (protocol, no-replace, buffer hygiene).
