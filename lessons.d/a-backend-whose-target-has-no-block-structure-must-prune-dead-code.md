---
category: Rust
---

# A backend whose target has no block structure must prune dead code after return/jmp, and every emitter of the same IIR needs the same guard

`if c { return 1; } else { return 2; }` lowers to IIR with a `jmp end` after each
`ret` and the join label `end` last (#21475). The same IIR broke four emitters in
four different ways, because none of them had a notion of "this code is dead":

- LLVM: a `br` after `ret` is in no basic block (clang: "expected instruction
  opcode"), and the empty `end:` tail has no terminator.
- JVM: `end` is a byte offset one past the last instruction ("Illegal target of
  jump or branch").
- BEAM: OTP's loader decodes the dead `jump` and the trailing label and refuses the
  module (`beam_load.c: f: invalid opcode`).
- CIL: the same shape (see the CIL lesson).

The fix on each is to emit only what control flow can reach: a `ret`/`ret_void`/
`jmp`/`trap` ends a straight run, and a `label` lives only if fallen into or named by
a reachable branch. LLVM has real blocks, so it instead discards text produced while
no block is open and closes a dead tail with `unreachable`.

Do differently: when you fix a control-flow shape on one backend, run the same IIR
through every backend's emitter before calling it done; the nib-conformance ledger
does exactly that. Do not trust the front end to avoid emitting dead code after a
`return`: the IIR contract does not forbid it.
