---
category: C#
---

# CIL has no basic blocks: IL emitted after ret/br/throw is still imported, and a tail with no terminator is an invalid program

`fn main() -> u8 { return 1; let d: u8 = 2; }` lowers to IIR `ret` followed by a
`const`. `iir-to-cil-bytecode::emit_il` emitted every instruction, so the method
read `ldc.i4.1; ret; ldc.i4.2; stloc 1` and ended with no terminator. `ilasm`
assembled it; CoreCLR threw `InvalidProgramException` at JIT time (#21506). The
same shape broke if/else with `return` in both arms (the dead `br END` after
each arm's `ret`, #21475 on CLR).

CIL is one flat byte stream, not a list of blocks. The importer still walks
code after an unconditional transfer (with an empty stack unless a forward
branch recorded one) and rejects a method whose last reachable-or-not
instruction can fall off the end. Dead code is not harmless there.

Fix: emit only instructions control flow can reach (`reachable_instructions`:
`ret`/`ret_void`/`jmp`/`trap` end a run; a `label` lives if fallen into or named
by a reachable branch). Do differently: when a backend's text/bytecode format has
no block structure, prune dead code in the emitter and test it against a real
runtime; a test that counts opcodes in dead code (here, a `box` after `ret`)
is relying on the bug.
