## 0.1.0

- Initial Haskell lane of CMP06 `brotli` (`base`, `array`, `bytestring`,
  `containers` boot libraries only, `capabilities: []`): pure bounded
  `compress`, `decompress`, and `decompressBounded` with a self-contained
  deterministic `Data.Set` min-queue Huffman builder matching cross-language
  tie-breaking, strict canonical table validation (including rejecting
  out-of-spec distance symbol `32`), mandatory `ICC = 63` sentinel decoding
  even when `emitted == original_length`, strict `< 8` zero-padding trailing
  bit check, and `STUArray` O(1) sliding history buffer allocated only after
  pre-allocation limit validation.
- Standing Rule #20 compliance: centralized `Brotli.Constants` and
  `Brotli.Messages`, closed 10-variant fieldless `BrotliError` ADT with zero
  caller payload reflection.
- Verified against all 41 `brotli-cmp06-v1` conformance vectors, 5-Class
  Security Showcase, 200-case deterministic LCG roundtrip property tests, and
  10,000-iteration malformed-byte fuzz loop.
