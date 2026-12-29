---
category: Rust
---

# The Rust capability analyzer flags path attributes even on test modules

An explicit `#[path]` for a `#[cfg(test)]` module in SafeX added a CAP003
finding. The analyzer cannot follow module redirection, even when the
shipping build excludes the module.

For a child of `src/lower.rs`, put the test file in `src/lower/` and use
a plain module declaration under `#[cfg(test)]`. This keeps the same
module name and imports. Compare the analyzer output with the baseline
before starting a long qualification run.
