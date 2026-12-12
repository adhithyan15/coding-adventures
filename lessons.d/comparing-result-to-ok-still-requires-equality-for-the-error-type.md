---
category: Rust
---

# Comparing Result to Ok still requires equality for the error type

The VER35k Error downcast check initially compared
`Result<usize, Box<dyn Error>>` with `Ok(18)`. Compilation failed because
`Result` equality requires both its success and error types to implement
`PartialEq`; the boxed trait object does not. Mapping only the success value
does not remove that requirement. Use `is_ok_and(|value| value.offset == 18)`
when asserting a success predicate without comparing errors. Recompile the
actual test target before interpreting any runtime evidence.
