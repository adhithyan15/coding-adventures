## 0.1.0

- Initial Dart lane of the intel-4004-assembler identity: the
  two-pass assembler (`assemble` free function and
  `Intel4004Assembler` method) with all 33 mnemonics, labels,
  `ORG`, page-checked `JCN`, and exact error texts, ported
  rung-for-rung with release-mode `u8` wrapping and the
  reference's error-precedence orders.
- Tests mirror the reference suite (4 tests, plus 5
  value/Debug mirrors) and add 59 edge tests, 4 seeded
  property tests, a doc test, and a 600-iteration seeded fuzz
  campaign; 298/300 lines and 138/141 branches covered (the 5
  gaps are unreachable-by-proof tripwires: pass 1 validates
  the same lines pass 2 encodes). Twin drivers agree
  byte-for-byte with the Rust release on 870 hostile programs
  (248 ok, 532 errors across all 10 shapes, 90 panics with
  panic parity and zero ASCII-only panics).
