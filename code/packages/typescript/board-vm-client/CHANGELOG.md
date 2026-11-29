# Changelog

## 0.1.0

- Add native TypeScript BVM01 frame codecs, typed HELLO/PING payloads, and a
  bounded single-flight session over injected transports or explicit TCP.
- Add deterministic BVM09 corpus, malformed-input, fragmentation, timeout,
  EOF, and cleanup tests. Program upload, execution, and hardware facade remain
  deferred to slice 03b.
