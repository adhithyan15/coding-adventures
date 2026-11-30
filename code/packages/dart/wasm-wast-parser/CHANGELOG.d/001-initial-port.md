# Changelog entry 1: initial WAT/WAST parser port

Port the complete WebAssembly text/script parser to Dart: tokenizer,
S-expressions, numeric literals (bit-exact floats), the two-pass module
builder with the full instruction encoder, and script directives —
533 tests, 95%+ coverage, fuzz-clean.
