# Positive ASCII sets on the checked CPU

- Added a separately generated CPU atom grammar for flat literal/set sequences;
  the public syntax-only P0a grammar/API remain unchanged.
- Added quoted ASCII membership and strictly ascending inclusive ranges, union
  canonicalization and exact bracket spans. Class CR is preserved according to
  the pinned helper guard and official outputs, distinct from literal emission.
- Added call-wide item/range/decoded-byte/work admission and whole checked-VM
  revalidation, independent finite membership and separately built IR tests,
  owned fault controls, and 154-pattern/69,906-cell offline reference comparisons.
- No dependency exception, host capability, fallback, SIMD/GPU executor or general
  Pomsky compatibility grant was added. Qualification is separately documented.
