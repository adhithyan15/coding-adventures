# Changelog

All notable changes to this package are documented here.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/).

## [0.1.0] - 2026-12-15

### Added

- `JsonSerializer.serialize` (compact), `serializePretty`, `stringify` and
  `stringifyPretty` per D20.
- `SerializerConfig` record (indent size/char, sort keys, trailing newline) with
  validation and `with*` copies.
- RFC 8259 string escaping with surrogate-pair preservation and escaping of
  unpaired surrogates; `NaN`/infinity rejected with `JsonSerializerError`.
- Zero third-party dependencies; tests use `java/test-bootstrap`.
