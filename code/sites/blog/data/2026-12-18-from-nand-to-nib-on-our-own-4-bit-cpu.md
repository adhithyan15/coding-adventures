---
title: From NAND to Nib on our own 4-bit CPU
date: 2026-12-12
excerpt: Ingot-4 is a CPU we designed and wired ourselves, gate by gate, in Rust. It runs programs from our own Nib compiler, and three independent models must agree after every instruction. Here is how it was built, what is checked, and what is still a plan.
---

# From NAND to Nib on our own 4-bit CPU

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

This repository already had logic gates, adders, an ALU, simulators for dozens of historical CPUs, and a compiler for a small language called Nib that targets the 4004 instruction set. What it did not have was a CPU of its own: a wiring list of gates and flip-flops that a tool could, in principle, turn into a chip. Ingot-4 is that CPU. This post follows it from the first survey to the proofs that landed this week. Everything below was checked against `origin/main` at `9a64a98004` unless stated.

## The one-line story

The spec for the chip (`code/specs/PF46-ingot-4-cpu.md`) states the goal as a chain in which every link is ours:

```text
 NAND gate  ->  adder  ->  ALU  ->  Ingot-4 netlist  ->  Nib program runs
   (ours)       (ours)    (ours)        (ours)              (ours)
```

Ingot-4 is not a 4004 clone. It executes a *subset* of the 4004 instruction set, with its own microarchitecture, built only from our own gate cells. The family rules (`code/specs/ING00-ingot-cpu-family.md`) say we never copy a layout or schematic and never use a vendor name as a product name. "Executes a 4004-compatible instruction subset" is the accurate description. The working name was Nibble-4; it became Ingot-4 by owner decision on 2026-12-07, and a stub spec keeps the old links working.

## Step one: let the compiler choose the instructions

The 4004 has 46 instructions. Ingot-4 implements the ones Nib actually emits, and nothing else without evidence. On 2026-11-30 the survey behind PF46 compiled every Nib snippet it could find in the Nib packages, READMEs and specs (167 candidates, 95 of which compiled end to end) and collected the mnemonics in the generated assembly. That first measurement found 14.

The survey also found that the compiler was wrong in ways a faithful CPU would have faithfully reproduced:

1. **A carry leaked between additions.** `ADD` on this ISA adds the carry flag too, and nothing cleared it, so `15 +% 1` followed by `2 +% 3` gave 6.
2. **`for` loops never terminated.** The comparison was lowered through `TCS`, which yields `9 + carry` and is never zero.
3. **`==` had inverted polarity.** `if 3 == 3` took the else branch.
4. **Some constructs compiled to nothing.** `while`, `|` and `*` produced empty bodies instead of errors.

Those were fixed in the compiler, in every language lane, before any hardware was built (PRs #20601 through #20628, listed in PF46 section 3.3). They were never "fixed" inside the CPU. A re-measurement on 2026-12-07 gave the set the chip now implements: 21 opcodes, including `CLC` before every add (the carry fix), `CMC` and `TCC` for comparison tails, and `CLB`, `RAL` and `RAR` for the bitwise `&`. `TCS` dropped out, because the compiler no longer uses it.

This is the first habit that differs from building a chip for its own sake. The instruction set follows the software, and the software was corrected first, so that "the CPU agrees with the reference" means something.

## Step two: six blocks, each checked alone

`code/packages/rust/ingot4-netlist` builds the CPU as Rust code that *generates* a netlist. There is no hardware description language and no synthesis step. Each block is a function that appends gates to a builder from the `hnl-builder` kit, and comes in three forms: inline gates, a reusable module, or a named instance.

| Block | Cells / flip-flops (W = 8) |
|---|---|
| decoder | 78 / 0 |
| ALU | 109 / 0 |
| accumulator and carry | 10 / 5 |
| register file, 16 x 4 bits | 340 / 64 |
| program counter | 31 / 8 |
| return stack, 3 deep | 97 / 26 |
| JCN condition | 5 / 0 |
| top-level glue (fetch phase, instruction register, halt, muxes) | 133 / 10 |
| **total** | **803 / 113** |

The counts come from the crate's README, which a test recomputes (`tests/test_top.rs::counts_are_consistent_and_match_the_documented_blocks`). `W` is the program counter width: 8 for the Tiny Tapeout profile, 12 for the full 4 KiB address space. At W = 12 the total is 867 cells and 129 flip-flops.

Before the blocks were wired together, each one was simulated on its own and compared with its counterpart in `intel4004-gatelevel`, an existing gate-level model of the original chip. The ALU and decoder were compared on every input; the sequential blocks on seeded random sequences. The blocks landed in PR #21109 on 2026-12-09.

## Step three: a netlist format with one spelling

A proof or a fabrication run needs to name exactly which circuit it is about. So the chip gained a canonical file format, HNLF (`code/packages/rust/hnl-flat`, spec `code/specs/hnl-flat-format.md`, PR #21110). It is a flat, line-based text format with integer ids and exactly one valid byte spelling per netlist. A cell may read only smaller ids, so a combinational loop cannot be written down, and every signal has exactly one driver by construction. The SHA-256 of the file names the design: `hnlf-sha256:<hex>`. That identity is what the proof receipts below cite.

## Step four: the whole CPU, fed from a ROM

PR #21113 wired the six blocks into a top-level CPU (spec `code/specs/PF46d-ingot-4-top-level.md`) and added `TopCpu`, a harness that runs the netlist on our cycle-accurate gate simulator (`hardware-vm::hnl`) and answers its `rom_addr` pins with bytes from a program image. Ingot-4 fetches one byte per clock. One-byte instructions finish in one clock and the four two-byte ones (`JCN`, `FIM`, `JUN`, `JMS`) take two.

Program memory is deliberately outside the chip. That is the design PF46 recommends for Tiny Tapeout: the chip drives an address on its output pins and reads the instruction byte from its input pins, so any Nib program can run on the same silicon by changing an external ROM image.

## Step five: three models in lock step

`code/packages/rust/cpu-lockstep` (PR #21111) runs several independent models of one CPU on the same program, one instruction at a time, and stops at the first instruction after which any of them disagree, with a report of the field that differs and the last five rows from each model. `code/packages/rust/ingot4-oracles` (PR #21121) made the netlist one of those models. The three are:

- `intel4004-simulator`, a behavioural model;
- `intel4004-gatelevel`, a gate-level model of the original design;
- the Ingot-4 netlist, simulated cell by cell, at both W = 8 and W = 12.

The golden corpus lives in `code/specs/data/ingot4/golden/`. Eight programs are Nib sources compiled by `nib-compiler`, and one, U1, is hand-assembled carry cases. G2, for example, is Fibonacci in 4-bit wrapping arithmetic:

```text
fn main() { let f0: u4 = 0; let f1: u4 = 1; let f2: u4 = f0 +% f1; ... let f7: u4 = f5 +% f6; }
```

Running `cargo run --release -- check` in `code/programs/rust/ingot4-golden` prints one line per program. All nine agree at every instruction, at both widths:

```text
ok G1    12 bytes   11 steps, simulator + gate-level + netlist (W=8, W=12) agree
ok G2    32 bytes   31 steps, simulator + gate-level + netlist (W=8, W=12) agree
...
ok G7    37 bytes  180 steps, simulator + gate-level + netlist (W=8, W=12) agree
ok U1    15 bytes   15 steps, simulator + gate-level + netlist (W=8, W=12) agree
```

Agreement is only evidence if the harness would notice a disagreement. So the netlist adapter supports **mutation**: edit one cell of the flattened netlist (stick it at 0 or 1, swap a gate type, swap mux inputs) and ask whether the harness catches it. At W = 8 there are 2,447 single-cell mutants. The nine golden programs kill 81.0% of them. Adding 400 seeded random programs raises that to 96.2%, leaving 92 survivors (figures from the `ingot4-oracles` README). Each survivor is explained: dead cells whose output reaches nothing, logic made redundant by other logic, and paths the reference models cannot drive. A mutation that breaks one ALU sum bit, for instance, is caught at the first `ADD` in G1, which is step 8. The sweep also produced two findings for the netlist itself: the decoder's write-enable logic is redundant, and one instruction-register bit is always 0.

## Step six: proofs, with a sabotage control for each

Testing covers the programs you run. For the blocks, the repository goes further. `code/packages/rust/hw-proof` (PR #21123) is a chip-independent proof engine, and `code/programs/rust/ingot4-proofs` (PRs #21124 and #21167) is its first client. For each block it builds a **miter**: the netlist and a specification written from PF46, fed the same inputs, outputs compared with XOR gates. "Equivalent" becomes "the miter can never output 1", which is a SAT question. Our own solver, `cdcl-sat`, answers UNSAT and writes a DRAT certificate, and a separate program, `drat-check`, re-checks that certificate without trusting the solver.

Where the input space is small enough, the engine also enumerates every input and requires enumeration and SAT to agree. And every proof has a **sabotage control**: a deliberately broken netlist that the same proof must reject. A proof that cannot fail is not evidence.

The committed receipt, `receipts/blocks.txt`, covers the ALU, the decoder, the JCN condition, the program counter at both widths, and the accumulator with carry. Each row cites the `hnlf-sha256` of the netlist it is about. Running `cargo run --release -- check` re-solves every claim, re-checks every certificate, re-runs every control, and fails on any byte of difference from the receipt. Today it ends with `receipts/blocks.txt is current`.

The words in that receipt are chosen carefully. A SAT result with an accepted certificate is labelled `checked`, not `proved`. The repository's claim ladder (VER31) reserves `proved` for results that do not rest on two open assumptions: that our DRAT checker is correct, and that the translation from netlist to SAT clauses preserves meaning. Nobody has proved either yet, so hardware claims stop at `checked`.

## What is not done

- **The return stack and register file proofs** are in an open pull request (#21193), not on main.
- **Whole-chip refinement** (the netlist implements the ISA step by step, with inductive invariants and a reset proof) is specified in ING00 and not built.
- **The Verilog writer**, `hnl-verilog`, does not exist yet. Without it there is no Verilator lint, no Yosys cell count, and no answer to whether the core fits in one Tiny Tapeout tile. The PF46 estimate is a guess until Yosys replaces it.
- **Tiny Tapeout** itself is a path, not a promise. The plan (PF46 section 14) is structural Verilog plus a wrapper, a project repository from the Tiny Tapeout template, and its CI for lint, simulation and hardening. Creating the accounts, paying for a shuttle and pressing submit are owner actions, and the shuttle limits have to be re-checked against the current Tiny Tapeout documentation first.
- **Ingot-4 cannot host an operating system.** It has no RAM, a 3-deep return stack that wraps silently, no interrupts and no I/O instructions. It is the first rung, not the destination.

## What comes next

ING00 lays out a ladder of chips, each forcing one new verification technique: Ingot-8 (an 8008-compatible subset, running our 8-bit language Oct, with memory outside the netlist), then an 8080-class chip with interrupts, and up from there. Beside it is a small GPU branch. The chip-independent tools (HNLF, the builder, the simulator, `cpu-lockstep`, `hw-proof`) are already written once as a kit, so the next chip should cost mostly data and wiring. A roadmap for that climb, including microcontrollers on the same platform, is being written now. The next post covers why we build hardware this way at all.
