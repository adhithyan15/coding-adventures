# css-parser-wasm

WebAssembly bindings for the Rust CSS parser. The module uses the
compiled grammar-backed parser and returns ASTs as JSON.

`parse` throws `CSS tokenization failed: ...` or `CSS parse failed: ...`. The
parser's limits apply (2 MiB, 262144 tokens, bounded nesting). The contract is
stated in [`css-parser-wasm.warrant`](../../../specs/css-parser-wasm.warrant).

## Weakness classes

The CWE classes this package declares, each attacked by a `cwe_<id>_` test, are
listed in [`css-parser-wasm.hardening.json`](../../../specs/css-parser-wasm.hardening.json).
