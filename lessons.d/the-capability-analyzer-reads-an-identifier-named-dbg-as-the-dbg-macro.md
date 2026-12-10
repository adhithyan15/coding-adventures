---
category: Rust
---

# The capability analyzer reads an identifier named dbg as the dbg! macro

**What went wrong.** `ingot4-netlist` gained a public accessor `dbg()` (for the
Ingot-4 debug-peek port). The capability analyzer
(`coding_adventures_ca_capability_analyzer`) matched the bare identifier `dbg`
as the `dbg!` macro, inferred a stdout effect, and failed `--check-module` for a
crate that declares no I/O.

**Fix.** Rename the Rust accessor to `dbg_pins()`; the HNL port can keep the
name `dbg`.

**Next time.** Avoid naming Rust items after std macros that the analyzer treats
as effects (`dbg`, `print`, `println`, `eprintln`, `write`, `panic`). If a
capability check reports an effect a crate cannot have, look for such a
name before suspecting real I/O.
