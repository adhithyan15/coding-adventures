# coding_adventures_wasm_leb128

Signed and unsigned LEB128 encoding helpers for the Dart WASM stack,
plus width-aware bounded decoders that reject overlong ("integer
representation too long") and out-of-range ("integer too large")
encodings per the WASM binary grammar. Note: a 64-bit unsigned width
rejects values above `i64.max`, which have no Dart `int` spelling.
