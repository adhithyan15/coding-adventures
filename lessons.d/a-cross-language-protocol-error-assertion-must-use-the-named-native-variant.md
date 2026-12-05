---
category: Ruby
---

# A cross-language protocol error assertion must use the named native variant

A Ruby public decoder test asserted `Protocol(CrcMismatch)`, but the shared Rust
protocol enum reports `Protocol(BadCrc)`. The decoder behaved correctly; the
first package run exposed a mismatch between the test's guessed diagnostic and
the normative variant name.

When a cross-language test checks an error string, trace the value through the
actual language-core error enum and the foreign-function boundary before
freezing the expected spelling. Keep a failed run labeled as an assertion/spec
mismatch, correct the normative test contract first, then rerun the real package
BUILD; do not change production behavior to fit a guessed label.
