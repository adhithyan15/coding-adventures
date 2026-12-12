---
category: Compiler / VM / language pipeline
---

# Whitespace the lexer skips can still be load-bearing: recover it from token offsets instead of guessing in the emitter

Lattice's grammar skips whitespace like CSS tokenizers do, but in a selector
whitespace is the descendant combinator: `.a .b` and `.a.b` parsed to the same
`compound_selector`, and `transpileLattice()` emitted `.a.b` (#21009). Compile
success tests and `toContain(".a")` assertions did not notice.

The fix keeps the grammar (shared by a dozen language lanes) untouched: the
lexer records token `startOffset`/`endOffset`, and the emitter inserts one space
when a gap exists between two selector components. Synthetic tokens (variable
substitution) must inherit the replaced token's span or adjacency is lost.

Do differently: when a language skips whitespace, ask where whitespace is
meaningful (selectors, `-` vs ` -`, `f (x)` vs `f(x)`), assert full output
strings rather than substrings, and keep a selector/semantic-equivalence corpus.
Python and Rust lattice lanes still have the same bug.
