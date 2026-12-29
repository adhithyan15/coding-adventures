## Unreleased: Rust edges are inferred, and a dependency name must exist

- A package that is not Rust now depends on the Rust crates its own
  `Cargo.toml` paths and its BUILD's `cargo` commands name (#24274). 73
  packages that build Rust had no such edge.
- The default plan refuses a `# build-tool: deps=` name that matches no
  package. Two Dart BUILDs named `test-bootstrap,pbt` without the `dart/`
  prefix.
- An empty `# build-tool: deps=` no longer reads the next line's words as
  names.
