---
category: Rust
---

# Removing a dependency from a Rust package changes every standalone cargo root's own Cargo.lock, and a serde-free claim is only as true as the whole tree

F8 slice 1 removed `serde`/`serde_json` from `gate-netlist-format`. The workspace
`Cargo.lock` was the obvious casualty, but four standalone cargo roots under
`code/programs/rust` (`brick-proofs`, `ingot4-proofs`, `ingot4-golden`,
`hnl-verilog-votes`) each carry their own `Cargo.lock` that also listed the
crate and its dependencies, so each needed `cargo metadata` re-run in its own
directory (a `cargo build --workspace` at the root never touches them).
`cargo tree -i gate-netlist-format` from `code/packages/rust` does not list them
either; find them with `git ls-files | grep Cargo.lock$ | xargs grep -l
'name = "<crate>"'`.

The second trap was the claim itself. `hardware-vm` has no `serde` line in its
own `Cargo.toml` and its README blamed `gate-netlist-format` for the inherited
dependency, but after that crate was cleaned `cargo tree -p hardware-vm` still
showed `serde` through a second path (`hdl-ir`). Before saying a package is
serde-free (or listing what is left for the next slice), read `cargo tree -p
<pkg> -e normal`, not the manifest and not the first inverted path.

Also pinned by hash: `code/scripts/safex_rust_qualification.py` holds the git
blob of `code/packages/rust/Cargo.lock`, so every lock change needs that pin
re-computed with `git hash-object` as the last step before committing.
