---
category: Compiler / VM / language pipeline
---

# Reserving a built-in name breaks every test program that used it as an identifier, so grep all crates' Nib sources before pushing

NIB00 N17 made `lo`, `hi`, `widen` and `digit` built-in function names, so a
`static digit`, a `let hi` or a `let lo` is now `nib.E11` / `nib.E12`. Nib
programs live as string literals inside Rust test files of many crates
(`lang-aot` `lang_matrix.rs` and `end_to_end_smoke.rs`, `nib-compiler`
`control_flow.rs`), so the crate under change passed while a sibling crate's
tests went red. Before pushing a language change that adds a reserved name or a
refusal, grep every `*.rs`, `*.nib` and test fixture for the old identifiers
(`(let|for|static|const|fn) +NAME`, and `NAME:` as a parameter) and run the
tests of every reverse dependency of the type checker (`grep -rl nib-type-checker
--include=Cargo.toml`), not only the conformance harness. A change to a mixed
precedence rule needs the same sweep for unparenthesised `a + b & c`.
