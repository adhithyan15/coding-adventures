# Changelog

## Unreleased

- NIB00 N17 (#21520): the IR stage uses `try_compile_nib`, so `hi` (needs a shift) is a `PackageError` at stage `ir-compile`, not a panic or a "Missing callable label" late.  `tests/n17_builtins.rs` pins that `lo`/`widen`/`digit` compile with no call to a built-in label, that `lo` masks with `AND`, and the `hi` refusal.

- add the first Rust `nib-jvm-compiler` orchestrator
- expose `compile_source`, `pack_source`, and `write_class_file`
- preserve parse, type-check, IR, and generated class artifacts in the result
- add stage-labeled parse, type-check, IR compile, JVM lower, validation, and write errors
