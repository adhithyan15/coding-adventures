---
category: BUILD files & dependency management
---

# A tool example inside a widely depended-on crate re-tests every dependent; put it in its own program

**What went wrong.** VER04z G1 needed a small Rust tool to write fixture
answers. It was first added as an `examples/` file inside
`rust/warrant-grammar`, with a `--check` line in that crate's BUILD. The Go
build tool counts any change under a package as a change to the package, and
it re-tests every dependent. The dry run selected 91 packages, 74 of them Rust
crates that merely depend on `warrant-grammar`.

The fixture inputs were also first named `*.warrant`. The build tool's input
map selects `rust/warrant-grammar` for **any** `*.warrant` path in the
repository (`isWarrantDocument`). So deliberately broken fixture sources
would also have selected the crate, and could have been read as real
documents.

**Fix.**
- Move the tool into its own program, `code/programs/rust/warrant-layout-dump`.
  It depends on the crate, so it still re-runs when the crate changes, and
  nothing depends on it.
- Rename the inputs to `*.wsrc`.
- The dry run dropped to 20 packages.

**Do differently.**
- Before adding a helper inside a package that many others depend on, run
  `build-tool --diff-base origin/main --dry-run` and count what it selects.
- Put helper tools in their own leaf program.
- Give fixture files that are not real documents an extension no input
  matcher claims.
