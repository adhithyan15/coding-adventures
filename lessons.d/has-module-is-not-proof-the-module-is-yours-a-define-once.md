---
category: Security boundaries
---

# has_module is not proof the module is yours: a define-once block must compare the body before reusing a name

**What went wrong.** `hnl-bricks-io`'s `reset_sync_module` defined `reset_sync_s<n>` only
`if !b.has_module(&name)`. A netlist that already held another circuit under that name had it
instantiated as the reset synchroniser, with no error. A security review of ING05 B9 (#21584) found
it. `input_sync`, `port_latch`, `gpio`, `vga_timing` in the same crate, and the define-once blocks
of `hnl-bricks-mem`, were written the same way.

**Fix.** Read the existing body with `NetlistBuilder::module`, compare it with the one built
afresh in an empty builder, and record `BuildError::ModuleExists` when they differ.

**Now (#23056).** Every define-once site goes through `NetlistBuilder::define_once(name, build)`,
which does that comparison for the module and for everything `build` defines. Do not write
`if !b.has_module(..)` in a block; `has_module` is for assertions and diagnostics.

**Do differently.** A name is a claim anyone can make first. Whenever "define once" skips the
definition, check that what is already there is what you would have defined, and test it with an
impostor that has the right ports.
