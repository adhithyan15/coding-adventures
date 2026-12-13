---
category: Rust
---

# A sparse Rust test checkout must include compile-time source fixtures outside the Rust tree

A workspace crate can compile successfully while its test target fails because
`include_str!` points to language sources outside `code/packages/rust`. A
sparse checkout must include those fixture paths as well as Rust manifests,
targets, grammars and runtime inputs. Search compile-time includes and test
file reads for every package in the affected test graph before treating a
missing path as a source regression.
