---
title: Building a CPU the way we build software
date: 2026-12-12
excerpt: A usual chip project writes a hardware description, synthesises it and tests it with benches. We generate gate netlists from Rust, check each brick against independent models and SAT proofs that must also reject sabotage, and climb the same ladder historical CPUs did. What that buys, and what it costs.
---

# Building a CPU the way we build software

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

The previous post walked through Ingot-4, our first CPU, step by step. This one is about method. We are not hardware engineers by trade, and the way we built the chip looks more like the way this repository builds compilers and libraries than the way a chip team works. Some of the differences are deliberate choices with real costs. All facts were checked against `origin/main` at `9a64a98004`.

## The usual shape of a chip project

A typical digital design project, in very broad strokes, writes register-transfer level code in Verilog or VHDL, simulates it against testbenches, sometimes adds formal property checks, and hands it to a synthesis tool that turns the description into gates. Physical tools then place and route those gates for a target such as an FPGA or a standard-cell process. The source of truth is the hardware description; the gate netlist is an output nobody reads by hand.

We turned several parts of that upside down.

## Difference one: the netlist is the source, written by Rust

Ingot-4 has no hardware description language source. Each block is a Rust function that appends cells to a builder (`hnl-builder`), and the cells are the ones the repository's own netlist format defines (`AND2`, `OR2`, `XOR2`, `MUX2`, `DFF_R` and so on). The output is deterministic: the same code gives the same netlist, byte for byte, in the canonical HNLF format, whose SHA-256 is the design's name.

What that buys: every gate is a line someone can review, every block is explained in the source the way the rest of the repository is (truth tables, diagrams, then wiring), and a proof can cite the exact circuit it is about by hash. What it costs: there is no synthesis optimiser. The 803 cells of Ingot-4 at W = 8 include 58 plain buffer cells of glue, and the mutation sweep found logic that a synthesiser would have deleted, such as redundant write-enable trees in the decoder. A real fabrication run will still go through external tools (the Tiny Tapeout flow hardens designs with OpenLane on the sky130 process), and those tools will rewrite our gates. We plan to use Yosys and Verilator as independent *votes* on our netlist, not as the source of it, and that writer (`hnl-verilog`) does not exist yet.

## Difference two: validated bricks, written once

ING00 (`code/specs/ING00-ingot-cpu-family.md`) splits the work into a **kit** that knows nothing about any particular chip and a **chip contract** that does. The kit on main today:

| Brick | What it does |
|---|---|
| `gate-netlist-format` | the hierarchical netlist data model and its well-formedness rules |
| `hnl-flat` | HNLF, the canonical flat format, with a strict reader and a hash identity |
| `hnl-builder` | the typed Rust builder that blocks are written with |
| `hardware-vm` (`hnl` module) | a cycle-accurate gate simulator |
| `cpu-lockstep` | an N-way lock-step harness with first-divergence reports and a mutation hook |
| `hnl-aig` | lowers a netlist to an and-inverter graph, with flip-flops cut into state and next-state |
| `hw-proof` | the proof engine: miters, SAT with DRAT certificates, enumeration, sabotage controls, receipts |

`hw-proof` contains no chip names at all; `ingot4-proofs` supplies the netlists, specifications and claim ids. `cpu-lockstep` knows nothing about netlists; `ingot4-oracles` adapts the netlist to it. The bet is that Ingot-8 should then cost mostly data: a block wiring, an ISA step model, a port map and a golden corpus.

Every brick is validated before anything stands on it, and each block of the chip is checked alone before it is wired in. That is the same discipline this repository applies to libraries: a package is a brick with a contract, and you do not build on a brick you have not tested.

## Difference three: evidence, not trust

ING00 section 9 defines a ladder of quality gates for every Ingot crate, each building on the ones below it:

| Gate | What it demands |
|---|---|
| G1 | unit tests with at least 95% line *and* branch coverage |
| G2 | fuzz and hostile-input tests on every untrusted-input surface, plus property tests |
| G-sec | whole vulnerability classes shown impossible or bounded, per the language's weakness matrix |
| G3 | integration tests across crates |
| G4 | lock-step against **independent** oracles, meaning written separately, not wrappers of the thing under test |
| G5 | exhaustive checking wherever the input space allows |
| G6 | SAT/DRAT-checked claims, each with a sabotage control |
| G7 | contracts stated in Warrant, bound to the artefact by hash and published for other layers to cite |

The crates report their numbers. `cpu-lockstep` measures 99.22% line and 100% branch coverage; `ingot4-netlist` 99.32% line and 98.75% branch across the six blocks; `hnl-flat` 99.83% line and 99.55% branch (each from its README, measured with LLVM source-based coverage). Hostile-input suites run every single-byte ROM, random garbage and degenerate loops against the harness.

Three habits matter more than the numbers.

**A check must be able to fail.** Every proof in `ingot4-proofs` is paired with a broken netlist that the same proof must reject. The lock-step harness is mutation-tested: at W = 8, 2,447 single-cell mutants, 96.2% killed by the golden corpus plus 400 random programs, and every survivor explained. The sweep refuses to report a kill rate at all if the healthy design does not agree first.

**Fix the thing that disagrees, never the referee.** When the netlist and the reference models differ, the harness never edits an oracle. When the survey found the Nib compiler miscompiling, the compiler was fixed before the chip existed, because a CPU that matches a wrong reference is wrong.

**Say exactly what was shown.** Claims use a fixed ladder: `tested < bounded(N) < exhaustive < checked < proved`. A golden program agreeing in lock step is `tested`. A block compared on every input is `exhaustive`. A SAT result whose certificate our own `drat-check` accepts is `checked`. Hardware stops there, because nobody has proved that checker correct, or that the translation from netlist to clauses preserves meaning. Both are recorded as open assumptions, and the planned way to close them is certificates checked by the repository's own proof kernel.

## Difference four: bounded, capability-free tools

The kit crates are pure computation. `cpu-lockstep`, for example, declares an empty capability list in its `required_capabilities.json`: no filesystem, network, process or environment access; the program bytes and the step bound are injected by the caller. There is no unbounded variant of the lock-step runner; the step bound is a required argument. `hw-proof` caps one enumeration at a fixed work budget (2^30 units, about a second in release) and runs `drat-check` under its default limits, which are never raised. These rules come from the repository's capability-security specs rather than from hardware practice, and they mean a hostile netlist, certificate or ROM image can at worst produce a typed error.

## Difference five: Rust only, and one source of fixtures

All new Ingot work is in Rust (owner decision, 2026-12-07). That is unusual for this repository, which often ships a package in many language lanes. An earlier Python lane for the same CPU (`python/nibble4-netlist` and a Python HNL simulator) is frozen: it keeps its names, is not extended, and nothing new depends on it. Other lanes and the site consume committed fixtures that Rust programs generate, with a `check` mode that fails CI if they drift. Ports of the kit to other languages are deferred. One implementation, checked hard, beats eight implementations checked lightly when the goal is a chain of evidence.

## Difference six: follow history up the ladder

The family climbs the same ladder the industry did, because each historical step introduced one new problem, and each problem forces one new verification technique:

| Rung | Compatible with | What it forces us to learn |
|---|---|---|
| 1 | 4004 subset (Ingot-4) | stuttering refinement, inductive invariants, the whole proof stack end to end |
| 2 | 8008 subset (Ingot-8), running Oct | memory and I/O as ports outside the netlist |
| 3 | an 8080-class chip | interrupts and multi-cycle control: bounded model checking and k-induction |
| 4 | one 16-bit chip | microcode or privilege levels as proof obligations |
| 5 onwards | ARM1-class, MIPS-class, RV32I and up | pipelines, forwarding, caches, address translation |

That table is from ING00 section 2, which calls rungs 3 and above "a direction, not a schedule". A rung starts only when the one below is `checked` and its contract is published. The repository already contains simulators, many of them gate-level, for most of these historical machines, so each rung arrives with its reference models already built. A roadmap now in review extends the plan with microcontrollers on the same platform and a path for compiling C to these chips.

## What this approach costs

- **Speed.** Ingot-4 took roughly two weeks from survey (2026-11-30) to block proofs (2026-12-12) and is still not in Verilog. A synthesised RTL design of the same size would be faster to get onto an FPGA.
- **Area.** Hand-structured netlists without optimisation are larger than synthesised ones. For a 4-bit teaching chip that is acceptable; for later rungs it will matter.
- **Trust in our own tools.** The solver, the certificate checker, the simulator and the encoder are all ours. That is why the claims stop at `checked`, and why external tools are planned as extra votes.
- **Scope.** Ingot-4 cannot run an operating system. The method has only been exercised on the smallest chip in the plan.

What it buys is a CPU where every gate is ours, every claim names the exact circuit it covers, and every check has been shown to catch a broken design. That is the property we want to carry up the ladder.
