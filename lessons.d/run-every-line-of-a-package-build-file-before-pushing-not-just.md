---
category: BUILD files & dependency management
---

# Run every line of a package BUILD file before pushing, not just cargo test

`cargo test -p <crate>` (debug or `--release`) does not run the unit tests
inside `examples/`; a BUILD file that adds a separate
`cargo test -p <crate> --example <name>` line runs them, and so does CI.
PR #21531 made Warrant's parser measure expression-tree depth. Locally the
release and debug test binaries all passed, but the `emit_bool_model`
example's own test still expected a 301-term flat `and` chain to be refused
by the node quota. Under the example's `max_depth: 32` the depth bound now
refuses it first (W0001), and the macOS CI build failed.

Fix: the test now expects the depth refusal, and a new balanced-tree test
(512 leaves, about 18 levels) keeps the node quota covered.

Do differently: before pushing a change to a crate, read its `BUILD` and run
every line in it (examples, `--release` test targets, `--check` generators,
negative controls), not only the plain test command.
