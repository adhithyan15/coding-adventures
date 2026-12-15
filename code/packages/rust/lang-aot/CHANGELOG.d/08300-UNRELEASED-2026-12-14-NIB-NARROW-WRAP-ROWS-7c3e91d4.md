## Unreleased - 2026-12-14 (Nib narrow-width wrap and sibling-typing rows, #21502 / #21503 / #21504 / #21512 / #21519)

Twenty-four Nib rows pin that plain `+ - *` and shifts wrap modulo 2^width of the
Nib type, and that the type checker types operators the way NIB00 N1 says:
a literal takes its sibling's type. Every result is compared at full width
inside the program (`if r == 246 { return 7; } return 9;`) so the 8-bit exit
status cannot hide a wrong value, and no row uses `/` or `*` (NIB00 E25).

Rows cover: the #21502 call-result subtraction (call on either side of `+`,
`==`, `+?`), `f() + 1 == 2` and its mirrored and shifted forms, a comparison
bound to a `bool` let (returned from a `bool` function has no row: LLVM and WASM reject it, an existing backend bug), #21503 (`x == 15 + 1`
beside a u4), #21504 (`x < ~0` beside a u8), #21519 (three-operand chains), and
`A +% B`, `0 - 1`, `3 - 5`, `1 << 8` and u4 wrap. The six #21512 shapes run the
Jit column through `execute_with_jit`, which interprets `main` (#21482), so they
are plain wrap rows and make no claim about compiled JIT code; that evidence is
`nib-iir-compiler/tests/jit_e2e.rs` and the jit-core optimizer unit test.

Nib count pin 37 / 296 -> 61 / 484 (the two `<<` rows run on six columns: LLVM
and native AOT do not lower `shl`). The BEAM corpus count and the
LANG-VM-FEATURE-COVERAGE.md Nib row move with it.
