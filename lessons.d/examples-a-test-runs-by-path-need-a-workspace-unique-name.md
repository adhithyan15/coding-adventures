---
category: Rust
---

# Examples a test runs by path need a workspace-unique name

**What happened.** Every package in a Cargo workspace writes its examples into
the one shared `<target>/<profile>/examples/` directory. `cargo test` also
builds a package's examples.

`hnl-bricks-mem`'s `tests/hostile_release.rs` runs its example
`examples/worst_case` by path. But `gate-netlist-format`, `hnl-aig` and
`hnl-flat` each have an example with that same name. Whichever crate was built
last owned `target/release/examples/worst_case`.

On a CI shard that tested `hnl-aig` next to `hnl-bricks-mem`, the test ran
`hnl-aig`'s binary. That binary printed `unknown scenario total_bits` on stderr
and nothing on stdout, so three tests failed with "bad output for
[...]: " and an empty capture. The failure came and went with build order, so
it looked like a flake on an unrelated PR (K1b, #21628).

**Fix.** The example was renamed to `bricks_mem_worst_case`, with the BUILD
lines and the test updated to match. The other crates' `worst_case` examples
are never run by path, so they may keep the name.

**Rule.**
- An example that a test or a BUILD line executes from `target/.../examples/`
  must have a name no other workspace package uses. Prefix it with the crate's
  name.
- When a test reports empty output from a binary it spawned, check which
  binary is actually at that path (`<bin> <args>`, reading stderr) before
  calling it a flake.
