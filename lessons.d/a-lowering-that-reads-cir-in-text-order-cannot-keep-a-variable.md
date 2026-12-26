---
category: Compiler / VM / language pipeline
---

# A lowering that reads CIR in text order cannot keep a variable in a register across a branch

`riscv-backend` allocated registers and stack spills as it walked the CIR once.
CIR is not SSA and has branches, so the recorded location of a variable was
only right on the path that happened to come first in the text. 235 of 430 Nib
corpus programs gave wrong results and 36 never halted on rv32, silently
(#23340). Unit tests of single operations all passed.

Either compute liveness over a control-flow graph and reconcile locations on
every edge, or give each variable one fixed home and load and store around each
instruction. The second is small enough to trust.

Run a whole-language corpus against an oracle on every engine, simulators
included: a column in an existing conformance ledger is enough.
