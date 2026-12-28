## Unreleased

- Fixed: `parse_oct` no longer panics on a lexical error (a stray `$`, a NUL byte). Previously `parse_oct("$")` aborted inside `tokenize_oct`; the lexical error is now returned as a `GrammarParseError` at the lexer's line and column, mirroring `parse_nib` (found by the LP-4a hostile-input sweep, issue #21873). `create_oct_parser` still panics on a lexical error, as documented.
- Add `tests/hostile_input.rs` (issue #21873, LP-4a): truncation at every prefix, delete/duplicate each token, unterminated delimiters, spliced hostile bytes, 1e5-deep bracket nesting and a 1e5 flat operator chain, built with the new `hostile-input-mutations` dev-dependency. Pass = `Ok` or `Err`, never a panic or stack overflow. Deep nesting is asserted to report `is_depth_exceeded()`.

