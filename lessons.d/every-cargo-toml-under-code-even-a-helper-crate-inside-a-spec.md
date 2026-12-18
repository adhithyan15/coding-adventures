---
category: BUILD files & dependency management
---

# Every Cargo.toml under code/, even a helper crate inside a spec data directory, needs a BUILD file or CI's orphan-crate check fails

**What went wrong.** ADJ109 phase 1b added `code/specs/data/adj109-vaers-seriousness/adjrun/`,
a small Rust binary used only by a local equivalence test. It had a `Cargo.toml` and
`Cargo.lock` but no `BUILD`. The `detect` job's orphan-crate validation failed: a crate the
build tool cannot discover is never built, tested or linted. The crate's own `cargo test`
passed locally, so nothing hinted at the problem before CI.

**Fix.** Add a `BUILD` next to the `Cargo.toml`: `cargo fmt -- --check`, `cargo clippy --locked
--all-targets -- -D warnings`, `cargo test --locked -q` (the standalone-crate pattern in
`code/programs/rust/hnl-verilog-votes`). Add the crate's own README.md and CHANGELOG.md too.
Run `cargo fmt` first: the new BUILD's format check is stricter than what was committed.

**Do differently.** When adding any `Cargo.toml` anywhere under `code/` (spec data
directories included), add its BUILD in the same commit. The only other option is a reasoned
EXCLUDED entry in `code/BUILD-EXEMPTIONS`.
