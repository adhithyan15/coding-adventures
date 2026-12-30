---
category: Rust
---

# A cpu-lockstep Oracle's reset() clears the loaded ROM, so load the program after reset

The `cpu_lockstep::Oracle` trait documents `reset()` as "return to the power-on state (all
registers zero, ROM cleared)". Two property tests in `ingot4-isa-conformance` called
`load(program)` and then `reset()`: the program silently disappeared, the machine executed NOPs
from an empty ROM, and the failures looked like wrong clock counts and a missing halt rather than
a missing program.

Always call `reset()` first and `load()` second. When a test's expected values come out
"one step behind" or show only `pc` moving, check the order before suspecting the CPU model.
