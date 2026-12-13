# Instrumented native frame data

`ver35_coverage_frame.decode_coverage_frame(payload)` accepts only the fixed
instrumented frame magic, canonical exit status and four strict base64 stream
records. Input bytes, aggregate ordinary output and the separate nonempty
profile each have fixed bounds. Encoded lengths are checked before allocating
decoded bytes, then canonical re-encoding and decoded budgets are checked.

The result freezes stdout, stderr, ordinary artifact and opaque profile bytes.
`ordinary()` returns the original four-part status/output tuple for the owning
application's existing fixed-case validator. This decoder chooses no command
or case, parses no native profile and gives no success meaning to status0.
Existing production native/compiler protocols remain separate.

    python3 -S -m unittest discover -s code/scripts/tests -p test_ver35_coverage_frame.py

Descriptions contain only stream identities/status and fixed data-only,
unvalidated-profile, unauthenticated/unbound and unevaluated states. Consistent
fabricated frames can decode without having run anything. Preserve raw output
locally and independently bind actual source/tool/image/executable/invocation
context before later isolated LLVM processing. This slice adds no runtime
script, native execution, coverage measurement or qualification. F13 remains
unavailable.

See [VER35bn](../specs/VER35bn-instrumented-runtime-frame.md) and #21292.
