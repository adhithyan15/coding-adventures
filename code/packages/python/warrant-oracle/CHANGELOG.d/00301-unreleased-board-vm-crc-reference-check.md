## Unreleased — Board VM CRC reference check (BVM11c)

- Verifies the committed CRC v2 fixture and pins the generator version on
  POSIX and Windows.
- Adds a bounded independent `binascii.crc_hqx` check over all 256
  `Bytes<1>` claim inputs, plus missing/wrong claim-shape, stale-source,
  corrupted-chunk, and regenerated-wrong-model controls. This qualifies the
  Warrant reference and corpus only; it records no language binding or
  observed subject calls.
- Declares the Rust toolchain for the checker’s regeneration control.
