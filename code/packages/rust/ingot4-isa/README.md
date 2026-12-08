# ingot4-isa

**One definition of what an Ingot-4 instruction does.** It is executable, it is lock-stepped
against `intel4004-simulator` and `intel4004-gatelevel`, and it bit-blasts into an AIG for the
whole-CPU refinement proof (VER18 sections 5.6 and 12.4). Issue #20805, epic #20816.

```text
                       +---------------------------------------+
   state  ------------>|                                       |----> next_state
   byte0  (ROM[pc])  ->|   Isa::step<D: BvDomain>              |----> consumed (0, 1 or 2)
   byte1  (ROM[pc+1])->|   written ONCE                        |
   test   (TEST pin) ->|                                       |
                       +---------------------------------------+
                          |                              |
                 D = Concrete                       D = Symbolic
             64 states per call,                AIG for the miter,
             lock-stepped against the           1289 ANDs at W = 8,
             two 4004 oracles                   1445 at W = 12
```

The contract is [`code/specs/ISA-ingot4-step-model.md`](../../../specs/ISA-ingot4-step-model.md).
The instruction subset and the state come from PF46 (sections 4 and 5) and PF46d; every rule
in `src/step.rs` cites its section.

## The idea

A CPU proof says: *whatever program is in the ROM*, one or two clocks of the netlist do exactly
what one instruction of the ISA says. So the specification side of that statement is a
**function**, not a machine with a memory:

```text
  step(state, byte0, byte1, test) -> (state', consumed)
```

`byte0` is the byte at `PC`, `byte1` the byte after it. The ROM never appears. "For any ROM
contents" becomes "for any two bytes", which is exactly what the netlist sees at its ROM port
(PF46 section 7.2). `consumed` is how many of the bytes the instruction used (0 when halted),
which is also its clock count: PF46 section 6.1 spends one clock per byte.

Writing the function once, against `hw_proof::BvDomain`, avoids the usual trap of a
"reference model" and a "proof model" that drift apart:

* in `Concrete` a value is 64 bit-sliced patterns, so a test hands 64 states to one call;
* in `Symbolic` a value is a vector of AIG edges, so the same call builds a circuit.

## The state (PF46 section 5)

```text
   pc      W bits      program counter, wraps modulo 2^W        W = 8 (Tiny Tapeout) or 12
   acc     4 bits      accumulator
   cy      1 bit       carry (after SUB: 1 = no borrow)
   regs    16 x 4      R0..R15 (pair Pp = R2p, R2p+1)
   stack   3 x W       return addresses
   sp      2 bits      stack pointer, "next write" numbering         (Inv: sp != 3)
   halted  1 bit       set by HLT, cleared only by reset
```

`W` is a **runtime parameter** in `8..=12` (a const generic would only force every caller to be
generic, since `BvDomain` widths are runtime values anyway). Anything else is a typed error.

### The two stack numberings

The 4004 oracles keep the stack pointer on the **next slot to write**; the netlist keeps it on
the **top entry**. They are the same machine with the three slots rotated:

```text
   push v :  oracle:  slot[sp] <- v ; sp <- sp + 1          kit:  sp <- sp + 1 ; slot[sp] <- v
   pop    :  oracle:  sp <- sp - 1 ; read slot[sp]          kit:  read slot[sp] ; sp <- sp - 1

   oracle slot k  ==  kit slot (k + 1) mod 3        (PF46d section 10.1, CpuState::oracle_stack)
```

The model uses the oracles' numbering (that is what lock-step compares); the abstraction
function of the refinement applies the rotation. Three deep, no overflow detection: a fourth
`JMS` overwrites the oldest return address.

## The rules, in one table

Full table with PF46 sections: the spec file. `run = NOT halted`; a halted machine changes
nothing and consumes 0 bytes (PF46d section 5).

| Opcode | Effect | Bytes |
|---|---|---:|
| `NOP` `00`, any undefined first byte | `pc <- pc + 1` | 1 |
| `HLT` `01` | `halted <- 1`, `pc <- pc + 1` | 1 |
| `JCN c,a` `1c` | taken: `pc <- pc2[W-1:8] ++ a`, else `pc <- pc + 2` | 2 |
| `FIM Pp,d` `2p0` | `R2p <- d[7:4]`, `R2p+1 <- d[3:0]` | 2 |
| `JUN a12` `4h` | `pc <- (h ++ byte1)[W-1:0]` | 2 |
| `JMS a12` `5h` | push `pc + 2`; as `JUN` | 2 |
| `ADD Rn` `8n` | `{cy,acc} <- acc + Rn + cy` | 1 |
| `SUB Rn` `9n` | `{cy,acc} <- acc + ~Rn + ~cy` | 1 |
| `LD Rn` `An` / `XCH Rn` `Bn` / `LDM n` `Dn` | load / swap / immediate | 1 |
| `BBL n` `Cn` | pop; `acc <- n`; `pc <- popped`; `cy` unchanged | 1 |
| `CLB CLC IAC CMC CMA RAL RAR TCC TCS` `F0..F9` | accumulator and carry group | 1 |

Anything else is **undefined**: a one-byte `NOP` ("as built", PF46 sections 4.3 and 6.4). That
includes `ISZ` (`0x7_`, two bytes on a real 4004) and `SRC` (odd `0x2_`): the byte after them is
fetched as a new instruction.

### `ADD` and `SUB`, so the inverted carry is never a surprise

```text
 ADD R3, acc = 9, R3 = 8, cy = 1         SUB R3, acc = 3, R3 = 5, cy = 0 (borrow in)
      0 1001                                  0 0011      acc
    + 0 1000                                + 0 1010      ~R3
    + 0 0001   cy                           + 0 0001      ~cy
    = 1 0010   -> acc 2, cy 1               = 0 1110      -> acc 14, cy 0 (borrow)
```

### `JCN`: which test, then optionally inverted

```text
 c3 c2 c1 c0 | selects                     taken when
 ------------+----------------------------+-------------------------------------------
  0  1  0  0 | acc == 0                   acc == 0                      (0x4)
  1  1  0  0 | acc == 0, then inverted    acc != 0                      (0xC)
  0  0  1  0 | cy == 1                    cy == 1
  0  0  0  1 | TEST pin                   TEST asserted (live input; both oracles tie it to 0)
  any        | OR of the selected tests   XOR with c3
```

The target page is the page of the **next** instruction, `((pc + 2) mod 2^W)[W-1:8]`: a `JCN` at
`0x0FE` jumps within page 1. At `W = 8` there is no page field.

## Where each rule is checked

| What | Against | How |
|---|---|---|
| The 21 opcodes, reachable states | `intel4004-simulator` and `intel4004-gatelevel` | lock-step, exhaustive over each footprint, then sampled |
| Golden corpus G1-G7, G5e, U1 | recorded final states, and both oracles step by step | `run_lockstep`, 3 machines, `W = 8` and `W = 12` |
| Random programs | both oracles | `run_lockstep`, seeded |
| `TEST = 1`, undefined opcodes, `HLT` then more bytes, PC wrap at `W < 12`, jump target truncation | the **netlist** (`ingot4-netlist::TopCpu`) | random ROMs, `W = 8, 10, 12`; the oracles cannot vote here |
| `sp = 3` | `ingot4-proofs/src/stack_spec.rs` (proved equal to the netlist) | unit test of the rule only |
| Symbolic == concrete | each other | AIG simulated on the same 64-lane batches, every output bit |
| The test itself | sixteen deliberately broken rules | footprint run and `mutation_sweep` must catch every one |

"Exhaustive over the footprint" means, for example, `ADD Rr`: every `(acc, Rr, cy)` for every `r`
(8 192 cases); `XCH`: `acc x Rr x r`; `JUN`/`JMS`: every `(nibble, byte)`; `JCN`: every
`(cond, acc==?, cy)` with page-edge `pc`s; `FIM`: every `(pair, byte)`. The rest of the state is
drawn from a seeded RNG (SplitMix64, fixed seeds). The gate-level oracle is put in a state by
`restore`, which costs about 0.3 ms, so for it the register index `r` cycles with the case number
(every footprint value is still enumerated), and its random sample is smaller (150 states per
class at `W = 12`, 75 at `W = 8`); the simulator gets 10 000 per class at each width.

## The gap, as catalogue ids

The model is **Rust, not Warrant**. VER18 section 12 already carries the ids, so this crate
adds none:

* `gate.isa-model.rust-not-warrant` - the specification machine of the refinement is this Rust
  model (interim, #20805), not a Warrant `machine` (#21020). Until it is, the refinement is to a
  model whose own fidelity to the oracles is by lock-step, not proof. Discharged when the
  Warrant machine replaces it and is bound to the netlist digest (#20812).
* `gate.isa-model.matches-oracles` - this crate's lock-step evidence, `tested`.

The catalogue (`code/assumptions/`) is not edited here: the owner signs ids.

## Honest status

* Agreement with the oracles is by **testing**, over the cases listed above. It is not a proof,
  and the model is not proved against the netlist: that is the refinement claim this model is the
  specification of.
* The rules in the "as built" row of the table above are taken from the netlist (PF46 section
  6.4), and then **checked against it**; they are not independent of it.
* Reachable states only against the oracles (`sp < 3`, `pc` inside their 4 KiB ROM). The model
  is total beyond that, and symbolic == concrete is checked for arbitrary states.

## Size and cost

```text
 AIG of one step                inputs  outputs  AND nodes (live)
   W =  8  (Tiny Tapeout)         121     106    1289 (1287)
   W = 12  (architectural)        137     122    1445 (1443)
```

Test suite (release profile, 4 cores): 96 tests (94 integration, 2 doc), about 5 s wall and 16 s of
CPU. The gate-level oracle dominates: putting it in a state (`restore`) costs ~0.3 ms, and the
footprint run does that about 14 000 times.

```text
 binary      tests   wall    cpu      what
 footprint     51    3.1 s   11.3 s   exhaustive footprints x 2 oracles, 10k random per class
 lockstep      13    1.0 s    2.8 s   corpus and random programs, three machines; mutation sweep
 netlist        5    0.5 s    1.2 s   as-built rules against the HNL netlist
 model         17    0.3 s    0.3 s   the rules by hand, hostile inputs
 symbolic       8    0.04 s   0.09 s  AIG vs concrete, every footprint case
```

The simulator-only parts, the model and the AIG together run in well under a second; to get the
whole suite near 2 s the gate-level footprint of the 8-bit-operand opcodes (`JUN JMS FIM JCN`,
~10 000 cases) would have to be sampled instead of enumerated. It is enumerated. The integration
tests run in the release profile only (`BUILD`).

Coverage (`-C instrument-coverage -Z coverage-options=branch`, tests only): 99.9 % of lines and
97.2 % of branches in `src/` (802 of 803 lines, 70 of 72 branches).

## Layout

```text
src/step.rs      Isa::step, the one definition (the file to read)
src/state.rs     State<V>, the 24 fields and their widths
src/opcodes.rs   an independent opcode table
src/concrete.rs  scalar <-> bit-sliced conversion, step_cases
src/symbolic.rs  bit_blast: the AIG of one step
src/oracle.rs    IsaOracle: cpu_lockstep::Oracle and GateMutable
src/defect.rs    the sixteen broken rules
tests/           footprint, lockstep, netlist, model, symbolic
```
