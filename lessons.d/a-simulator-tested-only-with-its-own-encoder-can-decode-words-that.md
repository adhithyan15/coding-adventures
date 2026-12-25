---
category: Rust
---

# A simulator tested only with its own encoder can decode words that are not the architecture's

`aarch64-simulator` had its own `encoding` module, and every test (and the
Python oracle, and the gate-level model) built words with it. Its ADD/SUB and
logical immediate, SMULH and UMULH words were not the Arm ARM's, so it could
not run the back end's output and executed an ADRP as an add. Register 31 also
read as XZR where the architecture says SP, identically in both lockstep
models (#22980).

Test an ISA simulator with words from an independent source (the production
assembler, or literals copied from the manual's encoding diagrams). Agreement
between models that share an author's idea of an encoding proves nothing.
