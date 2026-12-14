---
package: rust/hnl-verilog-votes
lane: rust
rung: infra
status: accepted
---

# Verilator 5.020 aborts with x-initial-edge combined with timing, and Icarus 12.0 does not pulse a reconvergent R cone

Two simulator behaviours the Verilog votes had to cope with.

* **Verilator 5.020** aborts ("Encountered process that should've been resumed
  at an earlier simulation time. Missed a time slot?") when `--x-initial-edge`
  is combined with `--timing`, even on a six-line design. The time-zero run
  uses a testbench with no delays (`initial $finish;` and a `final` block that
  prints the outputs), which needs `--no-timing` and isolates the initial edge.
* **Icarus Verilog 12.0** does not turn the reconvergent cone `R = x & ~x`
  (and three variants) into a zero-width pulse, so the hazard of
  `code/specs/hnl-verilog.md` section 2.2 is not visible in it. The vote is
  recorded `not-reproduced`; `strict_async` refuses the netlist regardless.
