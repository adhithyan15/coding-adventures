# Changelog

## [Unreleased]

### Changed

- Migrated unit and hostile-header tests from JUnit 5 to `java/test-bootstrap` (`com.codingadventures:test-bootstrap:0.5.0`) emitting TAP v14 via `L0Runner`, with JaCoCo coverage attached to `runTests`.

### Security

- No code change: the stream is strictly validated (token count must match the length exactly, declared length bounded by DEFAULT_MAX_OUTPUT, dangling indexes rejected).
- Added HostileHeadersTest (JUnit 5): hostile headers run under a preemptive timeout, plus round trips over every byte string of length <= 2 and a seeded random sample.

## 0.1.0 - 2026-08-26

- Add LZ78 tokenization, exact serialization, and strict decompression.
- Cover published vectors, binary inputs, bounded dictionaries, and malformed streams.
