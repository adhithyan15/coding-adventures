# Changelog

## 0.1.0 — Standalone action-key protocol

- Extract the existing KILN02 schema-1 encoder and KILN04 traced digest
  computations from Kiln, preserving their API values, validation/errors,
  exact bytes, fixed SHA-256, ordering and ownership behavior.
- Keep the shared framing/validation helpers private and use no Kiln or
  third-party dependency, native adapter or implicit service provider.
- Move pure white-box assertions and add direct complete-section, refusal,
  ownership and public-consumer checks. Retain the single existing golden
  corpus and its native/JSON conformance harness at the Kiln boundary.
- Document caller-owned values, explicit cloning, proportional allocation
  and the distinction between key computation and execution/reuse authority.
