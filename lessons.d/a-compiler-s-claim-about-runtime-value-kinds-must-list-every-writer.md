---
category: Compiler / VM / language pipeline
---

# A compiler's claim about runtime value kinds must list every writer of the state it reads, including earlier runs and extension handlers

`GenericCirJit` typed a callee's result from the callee's instructions, and
the review found it missed writers and rules: vm-core computes floats for an
`f32` hint too, `store_reg` writes any register by number, `extra_opcodes`
handlers shadow standard ops, and `VMCore.globals` outlives `execute`, so
"only `global_store` writes globals" was true of one run and false of the VM.
A too-narrow claim aborted a run the interpreter completes.

Do this: derive each rule from the handler's source, not the op's name; grep
every writer of each piece of state, including embedder extension points and
state kept between runs; where a fact cannot be proved at compile time, check
it on entry and decline. Give each assumption a test that breaks it.
