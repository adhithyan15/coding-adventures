# ISA-ingot8-step-model - the Ingot-8 ISA step model (the specification side of the refinement check, ING07 6.5; target rung `checked`, reached only when I8-04a is written and run)

**Status:** Written before the code (ING07 slice I8-03, issue #21799; epic #20816). The crate it
specifies is `code/packages/rust/ingot8-isa` (slice I8-04a, **written: the model part**; the `BvDomain` form is I8-04b, see section 11). The data half of
this slice, the 256-row `isa-table`, is committed and compared against both oracles (exhaustive over the probe states used): section 7.
**Reads with:** [ING07](ING07-ingot-8.md) (the chip: sections 3.5 and 3.6 the profile and subset,
4.1 the state, 4.4 the execution model and cycles per instruction, 5 the model, 6.5 the refinement
this model is the specification of), [ISA-ingot4-step-model](ISA-ingot4-step-model.md) (the
document this one mirrors), ING00 section 4.3 (the chip contract).
**Evidence words** are those of VER18: `tested < bounded(N) < exhaustive < checked`. This document
claims **`exhaustive` over the 256 first bytes for the probe states of section 8** where it says
so, and nothing higher. It never claims a proof.
**Naming.** "8008-compatible" means compatible with the two Rust oracles of the repository
(ING07 section 1); no product-name use of the vendor's marks is made here.

---

## 1. What this is, in one paragraph

There is one definition of what an Ingot-8 instruction *does*. It is a function

```text
  step :  (state, ext)  ->  (state', fx)
```

written **once**, against the `hw_proof::BvDomain` trait (as `ingot4-isa` is). Run in the
`Concrete` domain it is an executable model (64 states per call, bit-sliced). Run in the
`Symbolic` domain it builds an AIG, which the whole-CPU miter XORs against the netlist (ING07
6.5). The memory and the I/O ports are **not** part of the state: they appear only as `ext`, the
bytes the bus returned, and as `fx`, the writes the bus must carry. The same function is therefore
the specification side of the refinement (ING07 6.5) and, composed with a RAM model, of the
composition check (ING07 6.6).

```text
                         +-------------------------------------------+
   state  -------------->|                                           |----> state'
   ext.b0 (mem[PC])    ->|   step<D: BvDomain>   (one definition)    |----> fx.cycles   (0..3 bus cycles)
   ext.b1 (mem[PC+1])  ->|                                           |----> fx.mem_we, mem_addr, mem_wdata
   ext.b2 (mem[PC+2])  ->|                                           |----> fx.io_we,  io_port,  io_wdata
   ext.mval (mem[M])   ->|                                           |----> fx.fault
   ext.pin (input port)->|                                           |
                         +-------------------------------------------+
                              |                              |
                     D = Concrete                       D = Symbolic
              executable, lock-stepped              AIG, bit-blasted for the
              against the two oracles               miter against the netlist
```

Three artefacts say what each first byte means and they are written differently on purpose
(ING07 section 5, "What anchors the table"): this model's own `match` (written, I8-04a), the
`isa-table` data of section 7 (written and checked here), and the two oracles. This document
fixes the first; the table is the second.

## 2. The state (ING07 4.1)

| Field | Width | Meaning |
|---|---:|---|
| `regs[0..7]` | 8 each | `B C D E H L A`, **storage index = instruction code for B..L (0..5), and `A` (code 7) is slot 6**; code 6 is `M`, never a register (ING07 4.1, "Register index map") |
| `cy z s p` | 1 each | the flags, reset to 0 (**`p = 0` at reset although zero has even parity**, F11) |
| `stack[0..8]` | 14 each | **word 0 is the program counter**; words 1..7 are saved return addresses, in order |
| `depth` | 3 | number of saved return addresses, saturating 0..7 |
| `halted` | 1 | set by `HLT` and by a fault; only reset clears it |
| `fault` | 1 | set by an undefined first byte; `Inv`: `fault` implies `halted` |

That is the oracles' 176 state bits (F15: 56 + 4 + 112 + 3 + 1) plus `fault`, **177 bits**. The
memory (16 KiB), the 8 input latches and the 24 output latches are **not** in the model's state.

**Reset (F11).** Every field 0. Observed on both oracles by `tests/boundary.rs`
(`*_reset_state`): registers, the eight stack words, depth, all four flags, `halted` are cleared
and the output latches too; **memory and the input latches are kept**, which the model does not
see (they are outside the state).

**The address of `M`.** `M` is the memory byte at `{H[5:0], L}`, **14 bits**: bits 7:6 of `H` are
ignored. Observed: for every instruction that touches `M`, flipping `H[7:6]` does not change the
outcome (`tests/oracles.rs`, "Bits 7:6 of H never reach the address"; the one apparent exception,
`MOV M,H`, writes the *value* of `H`).

## 3. The step signature

```text
step(state, ext) -> (state', fx)

  ext = { b0, b1, b2 : the bytes at PC, PC+1, PC+2          (instruction fetch; PC = stack[0])
          mval       : the byte at {H[5:0], L}               (the M read)
          pin        : the byte on the addressed input port }

  fx  = { cycles : 0, 1, 2 or 3                              (bus cycles; the CPI function, section 5)
          mem_we, mem_addr(14), mem_wdata(8)                 (the MW cycle)
          io_we,  io_port(5),   io_wdata(8)                  (the OUT cycle)
          fault }
```

* `b1` and `b2` are read **only** by instructions whose table `length` is 2 or 3; `mval` only by
  rows whose `mem` is `R` or `RW`; `pin` only by `IN`. In every other case the field is a
  don't-care, and the refinement miter leaves it free.
* `pin` is the byte at the port named by the **instruction** (`IN p`: `p` is bits 5:3 of the first
  byte), so the model needs no port array: the environment supplies the one byte that matters.
* `fx.mem_we` is 1 exactly for rows whose `mem` is `W` or `RW`; `mem_addr` is `{H[5:0], L}`;
  `mem_wdata` is the register (`MOV M,r`), the immediate `b1` (`MVI M`), or the incremented or
  decremented `mval` (`INR M`, `DCR M`; the write-back is computed from the value read).
* `fx.io_we` is 1 only for `OUT p` with **`p < 24`**; `io_port` is the 5-bit field of the opcode,
  `io_wdata` is `A`. `OUT 25` and `OUT 29` (opcodes `0x32`, `0x3A`) decode and write nothing, in
  both oracles (F4). An `IN` has `io_we = 0` and `io_port = p`.
* The model contains **no memory** and **no port array**.

`step` is total: every 256 first bytes and every state gives a result. There is no panic path and
no `Result`.

## 4. The step function

Let `pc = stack[0]`, `len` = the table's `length`, `pc' = (pc + len) mod 2^14`, and
`target = { b2[5:0], b1 }` (14 bits; **`b2[7:6]` are ignored**, observed with operand byte `0xD2`
giving target `0x1234`). Let `run = NOT halted`. Rows below are by *class* (the `class` column of
the table; section 7); the register letters and the condition come from the row.

| Rule | Statement | Evidence |
|---|---|---|
| **Halted** | If `halted`, nothing changes: `state' = state`, `fx` all zero, `cycles = 0`, **clocks = 1** (a one-clock stutter, ING07 6.5 `done_1 = halted`). The oracles return `Halted` and change nothing. | `tests/boundary.rs` `*_halt_rule` |
| **Undefined** | If `defined(b0)` is false (the 63 undefined first bytes): **`halted <- 1`, `fault <- 1`, everything else unchanged, `pc` NOT advanced**, `cycles = 1`, `fx.fault = 1`. The oracles return `UnknownOpcode` and change nothing; the model's `fault` is the same event. Atomic: no register, flag, stack word, depth or `fx` write happens. | `tests/oracles.rs` `*_undefined_bytes_fault_atomically` |
| `MOV d,s` | `d <- s` (either may be `M`, never both); no flags. 37 valid `(d,s)` slots; see F8. | table + `oracles.rs` |
| `MVI d` | `d <- b1`; no flags. `d = M`: write `b1` to memory. | table + `oracles.rs` (fields); flag and value semantics: source-read, tested by I8-04a (`ingot8-isa/tests/oracles.rs`) |
| `INR d` / `DCR d` | `r = d +/- 1` (mod 256); `d <- r`; **`z s p` from `r`, `cy` unchanged**. `d = M`: read-modify-write. | table + `oracles.rs` (fields); flag and value semantics: source-read, tested by I8-04a (`ingot8-isa/tests/oracles.rs`) |
| `ALU s` (`ADD ADC SUB SBB ANA XRA ORA CMP`) | `b = s` (register, or `mval` for `M`); result `r` and flags as below; `A <- r` except `CMP`. | table + `oracles.rs` (fields); flag and value semantics: source-read, tested by I8-04a (`ingot8-isa/tests/oracles.rs`) |
| `ALUI` (`ADI ACI SUI SBI ANI XRI ORI CPI`) | the same eight operations with `b = b1`. | table + `oracles.rs` (fields); flag and value semantics: source-read, tested by I8-04a (`ingot8-isa/tests/oracles.rs`) |
| rotates | `RLC`: `cy <- A[7]`, `A <- {A[6:0], A[7]}`. `RRC`: `cy <- A[0]`, `A <- {A[0], A[7:1]}`. `RAL`: `cy <- A[7]`, `A <- {A[6:0], cy_old}`. `RAR`: `cy <- A[0]`, `A <- {cy_old, A[7:1]}`. **`z s p` unchanged.** | source-read; tested by I8-04a (`ingot8-isa/tests/oracles.rs`) |
| `IN p` | `A <- pin`; no flags. | `oracles.rs` (A equals the port value) |
| `OUT p` | `fx.io_we <- (p < 24)`, `io_port <- p`, `io_wdata <- A`; no flags, no state change. | F4 |
| `JMP` | `pc <- target`; depth unchanged. | `oracles.rs` (target, depth unchanged); the target formula: source-read, tested by I8-04a (`ingot8-isa/tests/oracles.rs`) |
| `Jcc` | `taken = (sense = T) ? flag : NOT flag`; if taken `pc <- target` else `pc <- pc'`. | `oracles.rs` over six flag setups |
| `CAL` | push `pc'`, then `pc <- target` (below). | `oracles.rs` (target, depth, return address); overflow: F12 / source-read; tested by I8-04a (`ingot8-isa/tests/oracles.rs`) |
| `Ccc` | as `Jcc`, taken pushes. | as `CAL`, over six flag setups |
| `RET` (`0x3F`) | pop. | `oracles.rs` at depth 1; underflow: F12 / source-read; tested by I8-04a (`ingot8-isa/tests/oracles.rs`) |
| `Rcc` | `taken` as above; if taken pop, else `pc <- pc'`. **15 bytes** (`00 DDD 011` and `00 DDD 111`, `0x3F` excepted); the flag is `DDD & 3`, so `0x23` is `RFC` like `0x03` (F9). | `oracles.rs` at depth 1; underflow: F12 / source-read; tested by I8-04a (`ingot8-isa/tests/oracles.rs`) |
| `RST n` | push `pc'`, then `pc <- {n, 3'b000}` (address `n * 8`, `n` = bits 5:3). | `oracles.rs` (target, depth 2); overflow: F12 / source-read; tested by I8-04a (`ingot8-isa/tests/oracles.rs`) |
| `HLT` (`0x76`, `0xFF`) | `halted <- 1`, `pc <- pc'` (the program counter **is** advanced past the `HLT` byte). | `boundary.rs` `*_halt_rule` |
| everything else | `pc <- pc'`. | |

**The ALU, exactly (`b` is the second operand; `cy_old` is the carry before the instruction).**

| Op | Result `r` | `cy` after | `z s p` |
|---|---|---|---|
| `ADD` | `A + b` | carry out of bit 7 | of `r` |
| `ADC` | `A + b + cy_old` | carry out of bit 7 | of `r` |
| `SUB` | `A - b` | **borrow**: `A < b` | of `r` |
| `SBB` | `A - b - cy_old` | **borrow**: `A < b + cy_old` | of `r` |
| `ANA` `XRA` `ORA` | `A & b`, `A ^ b`, `A \| b` | **0** | of `r` |
| `CMP` | `A` unchanged | borrow of `A - b` | of `A - b` |

`z = (r == 0)`, `s = r[7]`, `p = 1` when `r` has an **even** number of ones. The immediate forms
are the same eight operations in the same order (`ADI ACI SUI SBI ANI XRI ORI CPI`).

**Evidence gaps, stated.** Every probe of `ingot8-isa-table-check` runs at stack depth 1, with
flags set from six values, and checks *which* registers, flags-conditions, ports and memory
bytes an instruction touches, **not** the numeric ALU results, the flag values it produces, or
the stack at depth 0 and 7. The ALU table above and the stack rules below are
"F12 / source-read; tested by I8-04a (`ingot8-isa/tests/oracles.rs`)" (the model against both oracles with randomised state).

### 4.1 The stack (ING07 F12)

Eight 14-bit words and a 3-bit `depth`; word 0 is the program counter. **A literal push-down
shift register** (ING07 4.1, Q6), identical to what both oracles expose:

```text
   push t :  stack[7] <- stack[6] ; ... ; stack[1] <- stack[0] ; stack[0] <- target ;
             depth <- min(depth + 1, 7)
             (stack[7] is lost; at the moment of the push stack[0] already holds pc')
   pop    :  stack[0] <- stack[1] ; ... ; stack[6] <- stack[7] ; stack[7] <- 0 ;
             depth <- max(depth - 1, 0)
```

The shifts happen **regardless of `depth`**: a `RET` at depth 0 rotates the saved words up and
zero-fills word 7, and the program counter becomes whatever word 1 held. A ninth nested `CAL`
silently loses the oldest return address. Both oracles do exactly this and both expose all eight
words, so the abstraction function of the refinement is the identity on these 115 bits.

## 5. The cycles-per-instruction (CPI) function

A **bus cycle** is three clocks (`T1 T2 T3`, ING07 4.3). The number of bus cycles of an
instruction, **for a running core**, is a function of **the first byte only**; it does not depend on any data, on whether
a conditional instruction is taken, or on `READY` (wait states add clocks, never cycles):

```text
   cycles(b0) = number of entries in the table's `bus` column
              = length(b0) + (mem reads M ? 1 : 0) + (mem writes M ? 1 : 0) + (IN or OUT ? 1 : 0)
   clocks(b0) = 3 * cycles(b0)                (READY high)
   clocks(any halted state) = 1               (the stutter; cycles = 0)
   cycles(undefined b0) = 1                   (the fetch that found the fault; clocks = 3)
```

| Instruction class | Bus cycles (type, in order) | Clocks |
|---|---|---:|
| `MOV r,r`, ALU `r`, rotates, `INR/DCR r`, every return (taken or not), `RST`, `HLT`, fault | `IF` | 3 |
| `MOV r,M`, ALU `M` | `IF, MR` | 6 |
| `MOV M,r` | `IF, MW` | 6 |
| `MVI r`, ALU immediate | `IF, IF` | 6 |
| `IN p`, `OUT p` | `IF, IO` | 6 |
| `INR M`, `DCR M` | `IF, MR, MW` | 9 |
| `MVI M` | `IF, IF, MW` | 9 |
| `JMP`, `CAL`, `Jcc`, `Ccc` (taken or not) | `IF, IF, IF` | 9 |

Maximum 9, minimum 3. This is the table of ING07 4.4, restated; the `bus` and `cycles` columns
of the data file are the same rule, row by row.

**What can and cannot be checked.** No oracle counts clocks or cycles. The check
(`tests/oracles.rs`) therefore **derives** the cycle sequence from what the oracles *do* show,
the instruction length, whether the byte at `M` is read (the outcome depends on it), whether it is
written (it changes), and whether a port is used, and compares that with the table. This verifies
the table against the ING07 4.4 rule **as applied to observed behaviour**; the rule itself (three
clocks per bus cycle, the cycle types) is a design decision of ING07, not an oracle fact.

## 6. The `0x3FFF` address rule (ING07 F13, Q9)

* The program counter and every address are **14 bits and wrap**: `pc' = (pc + len) mod 2^14`;
  a fetch at `0x3FFF` is followed by one at `0x0000`. The model computes `b0, b1, b2` as the bytes
  at `pc`, `pc+1`, `pc+2` **modulo 2^14** (the environment supplies them) and **never refuses an
  instruction for crossing the end of memory**. A one-byte instruction at `0x3FFF` leaves
  `pc = 0x0000`, observed on both oracles (`tests/boundary.rs`, `*_boundary_rule`).
* **The oracles refuse.** An instruction of length `n` at `pc` with `n > 0x4000 - pc` returns
  `TruncatedInstruction { address: pc, expected: n, available: 0x4000 - pc }` **before changing any
  state**. This is observed for all 193 defined bytes at `0x3FFF` (every 2- and 3-byte instruction
  is refused) and at `0x3FFE` (every 3-byte instruction is refused; 1- and 2-byte ones run), on
  both oracles: 63 x 2 undefined cases and (16 + 18) + 18 refused defined cases, with the rest
  executed.
* **Precedence.** An undefined byte at `0x3FFF` is `UnknownOpcode`, **not** `TruncatedInstruction`:
  the oracles decide "defined?" first, and the model's fault rule is likewise decided from `b0`
  alone.
* **The difference is recorded, not hidden.** The model (and the netlist) wrap where the oracles
  refuse. The lock-step corpus never runs there; the case is tagged `OBSERVED:` by the harness,
  as ING04's F8 precedent. A fault on the carry-out of the fetch incrementer could not be atomic,
  because earlier bytes of the instruction have already moved the program counter (ING07 4.1).
* Jump, call and `RST` targets are 14 bits: `{ b2[5:0], b1 }` and `{ n, 3'b000 }`. A target is
  never "out of range".

## 7. The `isa-table` data

**Where.** `code/specs/data/ingot8/isa-table.tsv`. ING07 names no home for the table; ING04 keeps
its golden data under `code/specs/data/ingot4/`, so this follows that precedent.

**Format, and why.** Tab-separated text, LF line ends, UTF-8, `#` comment lines, a column header
line, then exactly 256 rows in byte order. Reasons: (1) the decoder generator of slice I8-14 and
the digest of ING05 2.3 both need a **file**, not Rust source; (2) TSV needs no parser dependency,
and the repository's third-party policy forbids a new one for this; (3) one row per line means a
`git diff` names the byte that changed. (JSON was considered and rejected: no workspace JSON
parser may be added, and the table is flat.)

**Columns** (also written in the file's own header): `byte, defined, length, mnemonic, class, dst,
src, cond, sense, port, mem, cycles, bus`. `dst`/`src` name registers (`B C D E H L M A`; `M` is
memory), `cond`/`sense` the flag letter (`C Z S P`) and `T`/`F`, `port` the `IN` port (0..7) or
the 5-bit `OUT` field (17, 21, 25, 29), `mem` is `R`, `W`, `RW` or `-`, and `bus` lists the
cycle types `IF MR MW IO`. An undefined row is length 1, cycles 1, mnemonic `-`, class `UNDEF`.

**Counts.** 256 rows: **193 defined, 63 undefined.** By class: `MOV` 37, `MVI` 8, `INR` 8,
`DCR` 8, `ALU` 64, `ALUI` 8, `ROT` 4, `IN` 8, `OUT` 4, `JMP` 1, `JCC` 8, `CAL` 1, `CCC` 8, `RET` 1,
`RCC` 15, `RST` 8, `HLT` 2, `UNDEF` 63: the classes of ING07 3.6.

**Digest** (ING05 2.3: the blob digest prefix goes in the module name of anything built from the
table). SHA-256 over `"ingot8-isa-table 1\n"` followed by every non-comment, non-empty line of the
file, each plus `"\n"`. Precisely: lines come from `str::lines` (so a trailing CR is stripped), a
**comment is a line whose column 0 is `#`** (an empty line is skipped too), **the column header
line is hashed**, and the rows are hashed as written. Comments are excluded so rewording a header
does not rename a module. **Only a table that `parse()` accepts has a meaningful digest**: the
function does not validate. At the time of writing:

```text
sha256  4f66cd787524fd3f7bc11e348682f7a7a52e8b0e15b522403ba741fc0ad86667
prefix  4f66cd787524        (the 12 hex digits a `decode-pla` module name carries)
```

The crate `ingot8-isa-table-check` computes it (`digest`, `digest_prefix`) and pins it in a unit
test, **and a second test `include_str!`s this document and requires it to contain the full
digest and the prefix**, so a table edit that does not update this paragraph fails CI.

**Open item for I8-14.** ING05 2.3 calls its digest a "blob digest" (`brick-blob 1\n ...`, a
fixed-width table encoding). The framed hash above is this crate's own; I8-14 must confirm that
`decode-pla` uses it, or re-derive the prefix with the `brick-kit::blob` encoding.

**Independence.** The table was written from the opcode-field rules of ING07 3.5 and 3.6, **not
generated from the oracles' output**, and then checked against the oracles' *behaviour* (section
8). (ING07 section 5 said the table is "derived from the oracles' `Trace` output"; it is amended
to agree.) **The one exception is the `mnemonic` column, which is a transcription of the oracle's
own string** (operand data removed, `", "` written `","`), so it is *not* independent of the
oracles; it is checked against both for equality. (The parser also requires every register letter, port and condition to agree with the mnemonic text rebuilt from them, so the letters are pinned even where no oracle can see them, and a number must be in canonical spelling, `IN` ports 0..=7 and `OUT` ports 17, 21, 25, 29.) It is not independent of the decoder it feeds (ING07 section 5): a row wrong in the same way
in the table and in both oracles would survive, which is why "compatible" is defined by the oracles.

## 8. What the oracles can and cannot vote on

The check is `code/packages/rust/ingot8-isa-table-check` (README there). It runs, for each of the
256 first bytes, both oracles from chosen states reached by an executed prologue, and derives each
table field from behaviour, with the exceptions the table below names.

| Table field | Observed how | Both oracles? |
|---|---|---|
| `defined` | `UnknownOpcode`, state unchanged (atomic) | yes, 63 bytes, 2 states each |
| `length` | `Trace::raw.len()`; program counter after a fall-through | yes |
| `mnemonic` | `Trace::mnemonic` with operand data removed | yes |
| `dst` | the set of registers ever changed (subset check, equality except for idempotent `ANA A`, `ORA A`, `MOV r,r`) | yes, except those three: **the letters of rows whose effect is invisible are pinned by the parser's mnemonic rule (section 7), not by an oracle** |
| `src`, implicit reads | each of 7 registers perturbed (5 masks x 3 setups on the simulator; 3 masks x 2 setups on the gate-level model, which is slow): does the outcome move | yes (see below), except `src` of `OUT 25` and `OUT 29` (no read is observable) and of `MOV r,r`, `SUB A`, `SBB A`, `XRA A`, `CMP A`: pinned by the parser's mnemonic rule |
| `cond`, `sense` | taken or not over six flag setups; all eight (flag, sense) pairs told apart | yes |
| `port` | `IN`: the port value reaches `A`; `OUT`: exactly latch `p` changes, none for 25 and 29 | yes |
| `mem` | written: a byte changes at `M` and nowhere else; read: changing the byte at `M` changes the outcome | yes |
| `class` | the class of the oracle's mnemonic head word | yes |
| `cycles`, `bus` | **built from observations** (no oracle counts them): one fetch per byte consumed, a data read if the outcome depends on the byte at `M`, a data write if it changes, an I/O cycle if the oracle's own mnemonic is `IN` or `OUT`; compared with the table | derived, section 5 |
| `0x3FFF` rule, halt, reset | section 6, `Halted`, section 2 | yes |

**The gate-level model runs the same columns with fewer perturbations than the simulator** (it
writes memory at about 25 microseconds a byte): two setups and three masks instead of three and
five, and two memory candidates instead of three. A further test runs **both oracles side by side
on every first byte and the six base setups (1,536 probes) and requires the traces, the errors
and the full states before and after to be equal.** They were, on every probe: **no disagreement
between the two oracles was found.** The perturbation probes the gate-level run skips (the third
setup, masks `0x04` and `0x20`, the third memory candidate) are **not** run side by side; for
those the gate-level model is covered only through its equality with the simulator on the six
base setups.

**Status of the claim.** `exhaustive` over the 256 first bytes for the probe states used (six flag
and register setups; register and memory perturbations). It is a check of the table, not a proof
about all states.

### 8.1 Disagreements with the assembler and the encoder, pinned

The table records the **oracle-defined** behaviour. Where `intel-8008-assembler` or
`intel8008-encoder` differ, `tests/encoders.rs` pins the difference, so a change in either crate
fails there first. No oracle, assembler or encoder crate was edited.

| Finding | Assembler / encoder | Oracles (the table) |
|---|---|---|
| **F7 / #21761** `RET` (**fixed by I8-06a**) | was: the assembler's `RET` `0x03`, the encoder's `RET` constant `0x07`. Now both are `0x3F` | `0x03` is `RFC` (return if carry clear), `0x07` is `RTC` (return if carry **set**); the unconditional return is `0x3F` |
| **F4 / #21760** `OUT` (**fixed by I8-06a**) | was: `OUT p` is the byte `p << 1`, ports 0..=23. Now only `OUT 17` (`0x22`) and `OUT 21` (`0x2A`) assemble; every other port is a typed assembler error | only `0x22` (17) and `0x2A` (21) decode as `OUT` with a latch; the other **22** former assembler ports would be `INR`, `DCR`, rotates, `MVI` or an **undefined** byte; `0x32` (25) and `0x3A` (29) decode but the assembler cannot produce them |
| **F8** `MOV` | `MOV d,s` is `0x40 \| d<<3 \| s` for all 64 pairs | 37 are `MOV`; the other **27** are 8 conditional jumps, 8 conditional calls, 8 `IN`, and `HLT` (`MOV M,M` = `0x76`), `JMP` (`MOV A,H` = `0x7C`), `CAL` (`MOV A,M` = `0x7E`) |
| **F9** aliases | one byte per mnemonic | seven conditional-return mnemonics own a second byte (`0x23 0x2B 0x33 0x3B 0x27 0x2F 0x37`), and `HLT` owns `0x76` and `0xFF` (the assembler uses `0xFF`, the encoder `0x76`; both halt) |

Everything else agrees: **183 of the 193 defined rows are reproduced byte for byte by the
assembler's own mnemonic** (193 less 8 aliases less 2: `OUT 25`, `OUT 29`; before I8-06a it was 182,
because `RET` was also missing), and the
encoder's `HLT`, `MVI A`, `JMP` and `CAL` constants and `encode_*` functions agree with the table
(`encode_jmp` masks to 14 bits, like the oracles).

## 9. Forms and the gap

* **Concrete** (`hw_proof::Concrete`): 64 lanes per call; a replay is lane 0.
* **Symbolic** (`hw_proof::Symbolic`): the AIG for the miter, plus a stand-alone AIG for the
  whole step so that the AND count is reported and the two forms are compared by simulation.
* **The gap.** The model is Rust, not a Warrant machine. VER18 section 9.2 proposes
  `gate.isa-model.rust-not-warrant` and `gate.isa-model.matches-oracles`; this document adds no id
  and the catalogue is not edited here. The scope of `gate.isa-model.matches-oracles` for Ingot-8
  is: the 193 defined bytes with randomised state (ING07 section 5), the table of section 7 on its
  fields, and **not** the `fault` flop, the halted stutter, the `0x3FFF` wrap or the cycle counts,
  which rest on this contract and the netlist check (section 8).

## 10. Acceptance (issue #21799, ING07 9.1 row I8-03)

1. The table matches **both oracles** per byte on length, mnemonic, register, condition and port
   fields, memory access and bus-cycle count (the last derived, section 5); the assembler's
   encoder per mnemonic, with the disagreements of 8.1 pinned. **Met**:
   `cargo test -p ingot8-isa-table-check`.
2. All 256 first bytes are classified: 193 defined, 63 undefined; no undefined byte changes state
   (atomic fault). **Met.**
3. This contract exists and has been reviewed before any I8-04 code is written. **This document.**

**Deviations from ING07, and why** (ING07 is amended in the same commit):

* `fx.cycles` is **0** for a halted state (a one-clock stutter), not 1 to 3; ING07 section 5 said
  "1, 2 or 3". The stutter has no bus cycle (ING07 4.4 item 5: the bus is idle).
* ING07 section 5 called the `opcodes` module "the data that becomes the `isa-table` brick". The
  data is the TSV of section 7; the `opcodes` module of `ingot8-isa` must be built from that file
  (for example `include_str!`), never hand-copied, so there is one source.
* F13 now records the **precedence** of the undefined-byte fault over the truncation error.

## 11. I8-04a as built (`code/packages/rust/ingot8-isa`), and what changed from sections 1 to 9

Delivered: `state`, `opcodes`, `step`, `concrete`; `cargo test -p ingot8-isa --release`. Changes
from the text above, each recorded here because the contract is amended in the same commit:

1. **The step is a scalar `match`, not written over `BvDomain`.** ING07 9.1 gives I8-04a as "own
   `match`" and I8-04b as "the symbolic form"; a `match` on the first byte cannot be run over a
   symbolic byte. Sections 1, 3 and 9 describe the target, written once over `BvDomain` (as
   `ingot4-isa` is); that form is I8-04b, which must then be checked equal to this scalar form by
   simulation. `State` is therefore not generic over a value type here.
2. **`concrete` is not bit-sliced.** `step_lanes` steps up to 64 independent cases per call as a loop
   over the scalar step; the bit-sliced evaluation over `hw_proof::Concrete` goes with item 1.
3. **`fx` is canonical.** `mem_addr` is `{H[5:0], L}` whenever `M` is read or written and 0
   otherwise; `mem_wdata` is 0 unless `mem_we`; `io_port` is set for `IN` and `OUT` only; `io_wdata`
   is `A` for `OUT` only; a halted state has an all-zero `fx`. Section 3 said "`mem_addr` is
   `{H[5:0], L}`" for rows that write; the don't-care fields are fixed to 0 so two `fx` are equal
   exactly when the observable effect is. `Fx::clocks` returns 16 bits (3 x a public byte cannot overflow); `tests/common::expected_fx` states the canonical form independently, from the table row and the pre-state, and every byte is checked against it.
4. **`opcodes` wraps `ingot8-isa-table-check`** (which `include_str!`s the committed
   `isa-table.tsv`), so there is one source of the data, and `OpInfo` carries every table column (`dst`, `src`, `cond`, `sense`, `port`, `bus` included). `step` never reads it; `tests/model.rs`
   compares the two byte by byte (exhaustive over the 256 first bytes).
5. **The lock-step runs over reachable states only.** The oracles have no setters, so a state is
   reached by running code from reset: random 16 KiB images (uniform, call-heavy, return-heavy,
   ALU-heavy, `MVI`-heavy, `M`/port-heavy), random input latches, forced `MVI`s and `CAL`s so that
   every depth 0..=7 is a starting depth, and a forced program counter (`JMP`) including
   `0x3FFC..=0x3FFF`. In every state reached, the stack words above `depth` are zero: a pop zero-fills
   and a push shifts, so garbage above `depth` is not reachable from reset. The model's push and pop
   on such unreachable states follow section 4.1 and are pinned by a unit test against the
   formulas, **not** against an oracle.
6. **Rung.** Equality with both oracles over the randomised campaigns is **tested** (4 campaigns of
   144 states, 56 to 67 distinct (registers, flags, depth) contexts each: a sample, not an
   enumeration). The following are **exhaustive over the axes they name** and no more: the model
   decoder against the table over the 256 first bytes; the ALU (8 operations x every `A` x every
   second operand x `CY` x 9 source forms) against the simulator, and `INR`/`DCR` of every
   destination and the rotates, with the six boundary values against the gate-level model; every
   control-transfer byte and all 63 undefined bytes x 10 flag combinations x depths `0..=9` x the
   page-end program counters (operand pair sampled); a depth x flags grid of 80 states x 256 bytes;
   every `IN`/`OUT` byte x flags x latch/pin/`A` values; every `MOV` (37), `MVI` (8), `IN` (8) and
   `OUT` byte x all 256 values against the simulator; every byte that touches `M` (19) with `M` at
   `0x0000`, `0x00FF`, `0x3F00`, `0x3FFF`. The 63 undefined bytes and `HLT` run at all five
   program counters (`63 * 500` cases). For states the oracles cannot reach (arbitrary stacks and
   flags), `tests/model.rs` asserts *frame conditions* derived from the table class (nothing
   changes but what the class says), halted and halted+fault stutters, and loops the ALU forms over
   all 16 prior `CY z s p` patterns; `step_lanes` is compared lane by lane with `step` over 64
   distinct cases; every `OpInfo` column equals the table's. **Program counter on illegal states:**
   every running instruction ends with the program counter masked to 14 bits (a popped wide return
   address included), the other stack words pass through unchanged, and a halted or faulting step
   returns the state as it was; this changes nothing on reachable states. Nothing is claimed at
   `checked`.
7. **Disagreements found with the oracles: none unplanned.** The by-design differences (section 4
   "Undefined", "Halted"; section 6, F13) are tagged and counted by the harness, not hidden. No oracle
   crate was edited.
