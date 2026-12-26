---
category: Rust
---

# A new Rust crate's BUILD must run the capability analyzer, or a CAP003 finding goes unseen

`mosaic-host-vectors` shipped through two rounds of review with a `BUILD` that
only ran `cargo test`. The capability analyzer, run by hand, then failed it with
three CAP003 findings: a `macro_rules!` that declared its closed vocabularies
spliced a metavariable into an attribute (`#[$doc]`) and into paths
(`$name::$variant`). Tests, clippy and rustfmt were all clean.

CAP003 means the analyzer could not read a construct. It is never waivable, and
under CLAUDE.md rule 19 an unanalysed construct is not a clean pass.

What to do differently:

- Put this line in the crate's `BUILD` (and `BUILD_windows`, if it has one)
  before `cargo test`, from the crate's first commit:
  `cargo run --locked -q -p coding_adventures_ca_capability_analyzer -- --dir .`
- Do not generate items with a macro that splices a metavariable into an
  attribute or a path. Write them out, and hold them together with tests.
