---
category: Testing & coverage
---

# A lock-step that reads only flip-flop state never sees faults in output pins, halt gating or reset; the adapter must clock a dirty machine and a halted one

2026-12-08. The first single-cell mutation sweep of the Ingot-4 netlist oracle (state read from
flip-flops, one instruction per step, the runner stopping at HLT) killed only 58% of mutants on G1.
Three whole classes of survivors were artefacts of the adapter, not of the programs:

* **Output pins.** The debug mux feeds only the `dbg` pin; flops never see it. Fix: after every
  step check `halted`/`phase`/`dbg` against the flops, and at the halt peek all 16 registers.
* **Halt gating.** The 4004 oracles stop at HLT, so nothing ever clocks a halted netlist and the
  `run = NOT halted` write gating is untested. Fix: at the halt clock it with writer opcodes on
  `rom_data` and require every flop to hold.
* **Reset.** A freshly built simulator is all zeros, so a `DFF_R` with its reset cut looks fine.
  Fix: build every simulator (healthy and mutant) by running a scrambling program, resetting,
  and resetting again; the step-0 comparison then sees a flop that ignored reset.

Also: a random-program stimulus that starts at address 0 never sets PC bit 7 (programs are short),
so place the code at a random offset behind a JUN. A mutant that "survives" is first a question
about the harness; read the survivor list by cell name before blaming the program set.
