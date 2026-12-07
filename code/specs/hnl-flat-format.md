# HNLF: the canonical flat netlist format

Status: spec, v1. Tracking: Ingot epic #20816 (issue linked from the epic).
Licence: MIT. Implementation language: Rust (crate `hnl-flat`).

## 0. Why this exists

HNL (see [gate-netlist-format.md](gate-netlist-format.md)) is a hierarchical,
name-linked JSON format. It is good for authoring and for interchange with
other tools. It is a poor format for the file that proofs, simulation and
fabrication are **bound to**. Hardening the Rust JSON reader against hostile
input took four security-review rounds. The weaknesses came from two places.

**From JSON itself:**
- recursive parsing, so a nesting limit had to be added;
- duplicate keys, where the last value silently won;
- many byte spellings of one document (key order, number forms, escapes,
  whitespace), so a SHA-256 over the file did not identify the design;
- float, negative and big-integer edge cases;
- a third-party parser (serde), which keeps release floor F8 (zero third-party
  runtime dependencies) open.

**From hierarchy and names:**
- instance amplification;
- per-instance work over a child's ports;
- hashing of long names in inner loops;
- unbounded diagnostics.

HNLF removes both sources for the trusted path:

- **Flat:** no modules, no instances, nothing to amplify.
- **Indexed:** every signal is a small integer id, and names live only in an
  optional symbol table.
- **Declared up front:** a header declares every count. The reader checks the
  counts against limits *and* against the file size before it allocates
  anything.
- **One spelling:** a given netlist has exactly one valid byte encoding. The
  reader rejects every other spelling, so `SHA-256(file)` names the design.
- **Single pass, no recursion:** the grammar is a sequence of lines, and every
  check is a forward array lookup.
- **Loops by construction:** a combinational loop or a second driver cannot be
  expressed.
- **Zero third-party dependencies.**

The approach follows AIGER, the standard interchange format of hardware model
checking: a counts header, integer literals, and implicitly numbered outputs.

```
author (Rust builder, trusted) --+--> flat Netlist --> HNLF bytes --+--> hardware-vm::hnl simulator
                                 |                                  +--> hnl-aig --> hw-proof (VER18)
HNL JSON (untrusted import) --> strict reader --> flatten() --+      +--> hnl-verilog --> Tiny Tapeout
                                                                     +--> SHA-256: the design identity
```

HNL JSON stays as the authoring and interchange format, read by the strict
reader in `gate-netlist-format`. HNLF is what everything downstream reads, and
what claims cite.

## 1. The model

A design is one flat synchronous circuit. Its signals are numbered **ids**,
which are unsigned integers assigned in a fixed order:

| Id range | What it is | Count |
|---|---|---|
| `0` | constant 0 | 1 |
| `1` | constant 1 | 1 |
| `2 .. 2+IB` | primary input bits, port by port, LSB first | `IB` |
| next `F` ids | flip-flop outputs `Q`, in flop order | `F` |
| next `C` ids | combinational cell outputs `Y`, in cell order | `C` |

`T = 2 + IB + F + C` is the number of ids.

**Exactly one driver per id.** Every id has exactly one source, by
construction: a constant, an input pin, a flop or a cell. HNL rules R8
(single driver), R9 (every read is driven) and R13 (outputs driven) therefore
cannot be violated. Breaking any of them needs either an id that does not
exist (rejected as out of range) or a second line defining the same id (not
expressible).

**No combinational loops.** Each combinational cell may only read ids
*smaller* than its own output id. The cells are therefore in topological
order, and every cycle must pass through a flop `Q`, because flop outputs are
numbered before every cell. HNL rule R10 becomes a comparison per pin.

### 1.1 Cell kinds (combinational)

| Kind | Pins, in file order | Function |
|---|---|---|
| `BUF` | A | Y = A |
| `NOT` | A | Y = ¬A |
| `AND2` `AND3` `AND4` | A B [C [D]] | Y = A·B·… |
| `OR2` `OR3` `OR4` | A B [C [D]] | Y = A+B+… |
| `NAND2` `NAND3` `NAND4` | A B [C [D]] | Y = ¬(A·B·…) |
| `NOR2` `NOR3` `NOR4` | A B [C [D]] | Y = ¬(A+B+…) |
| `XOR2` `XOR3` | A B [C] | Y = A⊕B(⊕C) |
| `XNOR2` `XNOR3` | A B [C] | Y = ¬(A⊕B(⊕C)) |
| `MUX2` | A B S | Y = S ? B : A |

`CONST_0` and `CONST_1` are not cells: read id 0 or id 1 instead.

These are deliberately excluded from v1:
- `DLATCH`, because it is level-sensitive and so is a combinational loop in
  disguise;
- `TBUF` and `inout` ports, because they have no single driver.

The Rust simulator already rejects all three. A design that needs them stays
in HNL JSON.

### 1.2 Flip-flop kinds

| Kind | Pins, in file order | Behaviour (same as HNL "Sequential cell semantics") |
|---|---|---|
| `DFF` | D CLK | Q ← D on the rising edge of CLK |
| `DFF_R` | D CLK R | as DFF; while R=1, Q=0 |
| `DFF_S` | D CLK S | as DFF; while S=1, Q=1 |
| `DFF_RS` | D CLK R S | as DFF; R beats S beats D |

The semantics are those of gate-netlist-format.md:
- the clock samples on the rising edge;
- every flop samples its D, then all Q values update together;
- reset and set are asynchronous, active high and level sensitive;
- the power-up value is 0.

**v1 restriction: clock, reset and set are primary inputs.** Each `CLK`, `R`
and `S` pin must be an id in the primary-input range. `D` may be any id.

- **Why it is safe:** asynchronous reset or set driven from logic is the
  source of settle-time amplification. A chain of logic-driven async flops
  makes the simulator iterate. With the restriction, every flop's
  asynchronous behaviour depends only on top-level pins, so one pass settles
  it.
- **Why it costs nothing:** the restriction matches the Ingot chips, whose
  clock and reset are top-level pins (PF46).

### 1.3 Ports

- **Input ports** have a name and a width. Their bits take consecutive ids,
  LSB first.
- **Output ports** have a name, a width and one id per bit, LSB first. An
  output may read any id, including a constant or an input.

Port names are unique across inputs and outputs combined.

## 2. The byte format

The file is ASCII text and consists of lines. Each line ends with one `\n`
(0x0A). There are no comments, no blank lines, no tabs and no carriage
returns. Tokens are separated by exactly one space, and no line has leading or
trailing spaces.

**Integers** are decimal, `0` or `[1-9][0-9]*`: no sign, no leading zeros,
and at most 10 digits. The value must also fit the limit that applies to it.

**Names** match `[A-Za-z_][A-Za-z0-9_.$]*` and are 1 to 128 bytes long. HNL
flat names use `.` or `_` as the hierarchy separator, and `$` comes from
synthesis.

The lines come in this order:

```
hnlf 1 <top> <PI> <IB> <PO> <OB> <F> <C> <N>     header
i <name> <width>                                 PI lines, input ports
o <name> <width> <id> ... <id>                   PO lines, output ports (width ids)
f <kind> <d> <clk> [<r>] [<s>]                   F lines, flops (Q ids 2+IB .. 2+IB+F-1)
c <kind> <in> ... <in>                           C lines, cells (Y ids 2+IB+F ..)
n <id> <name>                                    N lines, symbols, strictly increasing id
end                                              last line
```

**Header fields:**
- `PI` and `PO` are the number of input and output ports.
- `IB` and `OB` are the total number of input and output bits.
- `F` is the number of flops and `C` the number of cells.
- `N` is the number of symbol lines.
- `<top>` is the design name.

**`f` lines:**
- `f DFF` has 2 ids, `f DFF_R` and `f DFF_S` have 3, and `f DFF_RS` has 4.
- The arity is fixed by the kind; there are no optional tokens beyond what
  the kind requires.

**`c` lines:** the number of ids is fixed by the kind (§1.1).

**`n` lines** name ids:
- Naming flops is how a proof's abstraction function finds architectural
  state (PF46, VER18 §12).
- Inputs and outputs are named by their port lines and do not take `n` lines.
- An `n` line may name a flop `Q` id or a cell `Y` id.
- Symbol ids strictly increase. Names are unique, and distinct from port
  names.
- `N = 0` is valid.

### 2.1 Canonical form

The writer emits exactly the grammar above, and the reader accepts only that
grammar. Consequences:

- every valid file has exactly one netlist meaning, and every netlist value
  has exactly one valid file;
- `write(read(b)) == b` for every accepted `b`;
- `read(write(x)) == x` for every netlist value `x` the writer accepts.

**Design identity** is `sha256(file bytes)`, written as lowercase hex. VER18
and VER29 claims cite it as `hnlf-sha256:<hex>`.

Two netlists that differ only in the order of independent cells are
*different files*. That is intended: the identity names the exact structure
that was proved, not an equivalence class. Equivalence between structures is
a separate claim (VER18 comb-equiv or step-equiv).

### 2.2 Worked example: a 2-bit counter with reset

Inputs are `clk`, `rst` and `en`; the output is `q[1:0]`.

- Ids 0 and 1 are the constants. Ids 2, 3 and 4 are clk, rst and en.
- Ids 5 and 6 are the flops q0 and q1.
- Ids 7 onwards are cells: id 7 is `d0 = q0 XOR en`, id 8 is `t = q0 AND en`,
  and id 9 is `d1 = q1 XOR t`.

```
hnlf 1 counter2 3 3 1 2 2 3 2
i clk 1
i rst 1
i en 1
o q 2 5 6
f DFF_R 7 2 3
f DFF_R 9 2 3
c XOR2 5 4
c AND2 5 4
c XOR2 6 8
n 5 q0
n 6 q1
end
```

Every cell reads only smaller ids: 7 reads 5 and 4, 8 reads 5 and 4, and 9
reads 6 and 8. The flops' D pins read 7 and 9, which are cells numbered after
the flops; D is allowed to point forward. Every CLK and R pin is in the input
range 2..4.

## 3. Reader contract (hostile input)

The reader is `parse(bytes, &Limits) -> Result<FlatNetlist, HnlfError>`. It is
the only untrusted-input surface of the crate.

**Order of checks**, each before the work it protects:

1. `bytes.len() <= limits.max_bytes`.
2. Parse the header line alone, within at most 256 bytes. Check every count
   against its limit.
3. **Size consistency.** Every line has a minimum byte length: `i` at least
   6, `o` at least 6 + 2·width, `f` at least 8, `c` at least 8, `n` at least
   6, `end` 4. The sum of minimums implied by the header must be at most
   `bytes.len()`. A file therefore cannot declare a million cells while
   holding ten lines, and every allocation is O(file size).
4. Allocate arrays sized from the now-validated counts.
5. Make one forward pass over the lines, with no recursion and no
   backtracking. Each token is checked as it is read:
   - **Grammar:** lexical form, the expected line kind, and the arity for the
     kind.
   - **Id ranges:**
     - an id read by a cell is below that cell's own id;
     - a flop's D, and any output, are below `T`;
     - CLK, R and S are in the input range;
     - symbol ids are in the flop or cell range.
   - **Names:** grammar, length, and uniqueness. Uniqueness uses one hash set
     per file, holding at most `PI + PO + N` names, each at most 128 bytes.
   - **Counts:** the number of lines of each kind equals the header.
6. Check that `end` is the last line and that nothing follows it.

**Diagnostics.**
- The reader stops at the **first** error: no error lists, so no diagnostic
  amplification.
- The error carries the line number, the byte offset, and a kind from a
  closed enum.
- It echoes at most 32 bytes of the offending token, escaped to printable
  ASCII. No raw input reaches an error string.

**Bounds the implementation must meet:**
- **Time:** O(bytes).
- **Heap:** O(T + PI + PO + N·128), and the header plus the size check bound
  that by O(bytes).
- **Stack:** O(1) depth.

These bounds are the targets of the pending Warrant proofs (W1/W2), and are
attacked by tests until those proofs land.

### 3.1 Default limits

The defaults are sized at about 10× the largest planned chip (owner decision
2026-12-07):

| Limit | Default | Hard ceiling |
|---|---|---|
| `max_bytes` | 4 MiB | 64 MiB |
| `max_ports` (each direction) | 1,024 | 65,536 |
| `max_port_width` | 4,096 | 65,536 |
| `max_bits` (IB, and OB) | 65,536 | 1,048,576 |
| `max_flops` | 100,000 | 1,048,576 |
| `max_cells` | 100,000 | 4,194,304 |
| `max_symbols` | `max_flops + max_cells` | same rule |
| name length | 128 bytes | 128 |

A caller may raise a limit up to its hard ceiling. Raising it widens the
attack surface, so the crate documents that.

## 4. Writer contract

`write(&FlatNetlist) -> Result<Vec<u8>, HnlfError>`:
- It re-checks every invariant the reader checks, so a value built by hand
  that violates one is refused rather than written.
- It emits the canonical bytes.
- `to_hex_sha256(&bytes)` gives the identity (in-repo `sha256` crate).

## 5. Conversions

These live behind the cargo feature `hnl`, so the core crate has no dependency
on `gate-netlist-format` or serde.

**`from_netlist(&Netlist) -> Result<FlatNetlist, ConvertError>`**
1. It flattens with `gate-netlist-format`, then maps every net bit to an id
   and orders the combinational cells topologically. It uses an iterative
   Kahn pass, breaking ties by the HNL instance name so the output is
   deterministic. Same HNL input, same HNLF bytes.
2. It refuses anything outside v1: DLATCH, TBUF, inout, or a CLK/R/S pin not
   driven directly by a top input.
3. `BUF` chains are kept, not optimised away. Conversion never changes the
   circuit's structure. The only exception is `CONST_0`/`CONST_1` cells, which
   become ids 0/1.

**`to_netlist(&FlatNetlist) -> Netlist`** produces a one-module HNL netlist,
for tools that speak HNL JSON.

**Round-trip properties** (tested):
- `to_netlist ∘ from_netlist` preserves behaviour, checked by lock-step
  simulation;
- `from_netlist ∘ to_netlist` is the identity on `FlatNetlist`.

## 6. Consumers

**Planned (each item's own issue):**
- `hardware-vm::hnl` gains `HnlSimulator::from_flat(&FlatNetlist)`. Its
  levelization becomes trivial, because the cells are already topologically
  ordered.
- `hnl-aig` (#20799) reads HNLF only.
- `hnl-verilog` (#20809) writes Verilog from HNLF.
- The Tiny Tapeout package records the HNLF SHA-256.
- VER18 receipts and the M3 netlist binding (#20812) cite `hnlf-sha256:…`.

`hnl-builder` output reaches HNLF through `finish()` then `from_netlist`.

## 7. Quality gates

These are the ING00 §9 gates, the same as every kit crate:
- unit tests at ≥ 95% line and branch coverage;
- hostile and fuzz tests, including a byte-mutation fuzzer and a structured
  generator;
- integration tests (the HNL round trip, and the simulator on HNLF);
- G-sec: `forbid(unsafe_code)`, the analyzer, the effect certificate, and the
  weakness matrix with an attack test per row;
- the loop-and-allocation audit table (lesson
  `a-hostile-input-parser-needs-a-complete-audit-of-every-input-sized`);
- a "worst case at the limits" measurement table.

**Specific tests:**
- **Every non-canonical spelling is rejected.** The cases are: leading zero,
  `+`, double space, a trailing space, `\r\n`, a blank line, tabs, a trailing
  byte after `end`, lowercase kinds, a BOM, non-ASCII bytes, a missing final
  newline, a wrong count, an out-of-order symbol, a duplicate name, a
  forward-reading cell, and a CLK driven from logic.
- **Header lies:** a huge declared count with a tiny file, counts that
  overflow `u32` sums, and a declared width that disagrees with the ids
  given.
- **Round trips:** `write(read(b)) == b` on every accepted fuzz case, and
  determinism of `from_netlist` under different HashMap insertion orders.

## 8. Relationship to other specs

- **gate-netlist-format.md:** HNL JSON remains the authoring and interchange
  format. Its "Canonical flat form" note points here.
- **VER18:** the hardware-proof claims bind to `hnlf-sha256`. The netlist→AIG
  semantics (VER18 §3) are those of §1 here.
- **ING00:** HNLF is a kit format. Every chip's evidence names its HNLF
  identity.
- **PF46:** the Ingot-4 netlist is published as HNLF at W=8 and at W=12.

## 9. Open questions

1. **Multiple clock domains.** v1 allows several clock inputs, but the
   VER18 proof engine assumes one. Should v1 restrict a design to exactly one
   clock input? Proposed answer: the format allows several and VER18 refuses
   more than one, so the format does not need to change later.
2. **A binary variant** (AIGER-style varints) for large designs. It is not
   needed at the 100k-cell limit: the text form is about 20 bytes per cell,
   so about 2 MB.
