# hostile-input-mutations

Pure, deterministic generators for hostile-input tests of lexers and parsers.
Test-only (`publish = false`, no third-party dependencies); crates use it as a
`[dev-dependencies]` entry.

| function | produces |
|----------|----------|
| `prefixes(input, stride)` | every char-boundary prefix (or every `stride`th one) |
| `locate_spans(input, values)` | byte spans of in-order token texts |
| `delete_each` / `duplicate_each` | the input with each span removed / doubled |
| `nest(open, close, depth)` | `open^depth close^depth` (string brackets) |
| `nest_in(prefix, open, close, depth, core, suffix)` | nesting embedded in a valid program |
| `operator_chain(operand, op, n)` | `operand op operand ... ` with `n` operands |
| `unterminated_variants(input, pairs)` | the input with each closing delimiter dropped |

```rust
use hostile_input_mutations::{nest_in, prefixes};
assert_eq!(prefixes("ab", 1).collect::<Vec<_>>(), ["", "a", "ab"]);
assert_eq!(nest_in("x = ", "(", ")", 2, "1", ";"), "x = ((1));");
```

Used by the nib, oct, macronib and macrooct lexer/parser `tests/hostile_input.rs`
files. The pass criterion is the caller's: `Ok` or `Err`, never a panic or a stack
overflow.
