# HNLF: the canonical flat netlist format

Status: spec, v1 (amended after design review, 2026-12-07). Tracking: #21039,
under Ingot epic #20816. Licence: MIT. Implementation language: Rust (crate
`hnl-flat`).

Ranges in this document are half-open: `[a, b)` means `a ≤ x < b`.

## 0. Why this exists

HNL (see [gate-netlist-format.md](gate-netlist-format.md)) is a hierarchical,
name-linked JSON format. It is good for authoring and for interchange with
other tools. It is a poor format for the file that proofs, simulation and
fabrication are **bound to**. Hardening the Rust JSON reader against hostile
input took several security-review rounds. The weaknesses came from two
places.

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
- **Indexed:** every signal is a small integer id. Names live only in port
  lines and an optional symbol table.
- **Declared up front:** a header declares every count. The reader checks the
  counts against limits *and* against the file size before it allocates
  anything.
- **One spelling:** a given netlist value has exactly one valid byte encoding.
  The reader rejects every other spelling, so `SHA-256(file)` names the
  design.
- **Single pass, no recursion:** the grammar is a sequence of lines, and every
  check is an array lookup or a sort.
- **Loops by construction:** a combinational loop or a second driver cannot be
  expressed.
- **Zero third-party dependencies.**

The approach follows AIGER, the standard interchange format of hardware model
checking: a counts header, integer literals, and implicitly numbered outputs.

```
hnl-builder (Rust, trusted) --finish()--+
                                        +--> Netlist --from_netlist()--> FlatNetlist --write()--> HNLF bytes
HNL JSON (untrusted) --strict reader----+    (§5, normative)                                       |
                                                                                                   |
     HNLF bytes --read()--> FlatNetlist --+--> hardware-vm::hnl simulator                          |
                                          +--> hnl-aig --> hw-proof (VER18)                        |
                                          +--> hnl-verilog --> Tiny Tapeout                        |
     sha256(HNLF bytes) = the design identity, cited as hnlf-sha256:<hex> <------------------------+
```

HNL JSON stays as the authoring and interchange format, read by the strict
reader in `gate-netlist-format`. HNLF is what everything downstream reads, and
what claims cite.

## 1. The model (normative)

A design is one flat synchronous circuit with at most one clock. Its signals
are numbered **ids**, unsigned integers assigned in a fixed order. Write
`Q0 = 2 + IB` for the first flop id and `C0 = Q0 + F` for the first cell id.

| Id range | What it is | Count |
|---|---|---|
| `[0, 1)` | constant 0 | 1 |
| `[1, 2)` | constant 1 | 1 |
| `[2, Q0)` | primary input bits, port by port, LSB first | `IB` |
| `[Q0, C0)` | flip-flop outputs `Q`, in flop order | `F` |
| `[C0, T)` | combinational cell outputs `Y`, in cell order | `C` |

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
numbered before every cell. HNL rule R10 becomes one comparison per pin.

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

| Kind | Pins, in file order |
|---|---|
| `DFF` | D CLK |
| `DFF_R` | D CLK R |
| `DFF_S` | D CLK S |
| `DFF_RS` | D CLK R S |

For the semantics below, a `DFF` has R = S = 0, a `DFF_R` has S = 0, and a
`DFF_S` has R = 0.

### 1.3 The clock

The id on a flop's `CLK` pin must be in the input range `[2, Q0)`. That id is
**the clock id**.

- **One clock.** Every flop's `CLK` pin carries the same id. A design with
  `F = 0` has no clock id.
- **The clock is not data.** The clock id must not appear on any other pin
  (`D`, `R`, `S`, or a cell input) or in any output port. Its level therefore
  never influences a value; only its rising edge matters.

Multiple clock domains, gated clocks and derived clocks are outside v1.

### 1.4 Reset and set: state-independent ids

An id is **state-independent** when its value cannot depend on any flop:

- ids 0 and 1;
- every input id except the clock id;
- a cell id all of whose input ids are state-independent.

Flop ids are not state-independent, and neither is the clock id. Because cells
read only smaller ids, one forward pass computes the property for every id.

**Rule:** every `R` and `S` pin must carry a state-independent id. `D` may be
any id other than the clock id.

- **Why it is safe:** asynchronous reset or set driven from state is the
  source of settle-time amplification: a chain of state-driven asynchronous
  flops makes a simulator iterate. With this rule, R and S are pure functions
  of the current non-clock inputs, so the effective state (§1.5) is computed
  in one pass with no iteration.
- **Why it is needed:** a reset that is not a bare input is common. The Tiny
  Tapeout harness provides an active-low `rst_n`, so a wrapper drives the
  core's `R` pins from `NOT rst_n`. That is a cell, and it is
  state-independent, so it is allowed.

### 1.5 Cycle semantics

These semantics are **normative**. Every consumer (simulator, AIG importer,
Verilog writer, proofs) implements exactly this model. It agrees with the HNL
"Sequential cell semantics" in gate-netlist-format.md for every netlist HNLF
can express.

The state is a vector `Q` of `F` bits, one per flop. An input valuation `u`
assigns a bit to every input id except the clock id.

**Values.** Given `Q` and `u`, every id has one value:

1. `val(0) = 0` and `val(1) = 1`.
2. For a non-clock input id, `val(i) = u(i)`.
3. For each flop `k`, first evaluate its R and S ids. They are
   state-independent, so their values depend on `u` alone (evaluate the cells
   they read using rules 1, 2 and 5 only). Then the flop's value is its
   **effective state** `q_eff[k]`:

   | R | S | `q_eff[k]` |
   |---|---|---|
   | 1 | 0 | 0 |
   | 1 | 1 | 0 |
   | 0 | 1 | 1 |
   | 0 | 0 | `Q[k]` |

   Reset beats set, and either beats the stored value.
4. `val(Q0 + k) = q_eff[k]`.
5. For a cell id, `val(y)` is the kind's function (§1.1) of the values of its
   inputs, which are all smaller ids.

**Outputs.** The output bits are `val` of the output ids.

**One clock cycle.** A step takes the current state `Q` and an input
valuation `u` held steady around the rising edge of the clock:

1. **Asynchronous update.** `Q := q_eff`. While R or S is asserted, the
   stored state follows it, so the effect persists after R and S fall.
2. **Rising edge.** Every flop samples simultaneously:
   `Q'[k] = 0` if R is 1; else `1` if S is 1; else `val(D_k)`.
   All `val` here use the state from step 1 and the same `u`.
3. `Q := Q'`.

As a transition system for proofs: the state is `Q`, the input is `u`, the
next-state function is step 1 followed by step 2, and the output function is
`val` of the output ids under `q_eff`. Step 1 is idempotent and depends only
on `u`, so composing it into the transition is exact.

**Power-up.** The format does **not** define an initial state. Real flops
power up to unknown values. The simulator starts every flop at 0, as its own
convention. Proofs must either assume nothing about the initial state or
start from a reset sequence. They must never rely on power-up zero.

**Timing.** The model has zero delay. Glitches on combinational R or S paths
are outside the model; see §6 for what fabrication consumers must do about
them.

### 1.6 Ports

- **Input ports** have a name and a width `w ≥ 1`. Their bits take
  consecutive ids, LSB first.
- **Output ports** have a name, a width `w ≥ 1` and one id per bit, LSB first.
  An output may read any id except the clock id, including a constant or an
  input. Tiny Tapeout's `uio_oe` output, for example, reads constant ids.

Port names are unique across inputs and outputs combined.

### 1.7 Symbols

A symbol `(id, name, bit)` attaches a human name to a flop or cell id: bit
`bit` of the signal called `name`.

- Symbol ids are in the flop or cell range `[Q0, T)`, strictly increasing, so
  an id has at most one symbol.
- The pair `(name, bit)` is unique among symbols.
- Symbol names are a **separate namespace** from port names. A flop whose Q
  net is the output port `q` has the symbol `(id, q, 0)`.
- `from_netlist` (§5) gives every flop a symbol: the flattened name of its Q
  net and the bit index within that net. It gives cells none.

**Consumers that resolve architectural state through symbols** (a proof's
abstraction function, a lock-step adapter, PF46's state map) must check that
the resolved id is in the flop range `[Q0, C0)`, and fail closed otherwise. A
symbol on a cell id names a wire, not state.

### 1.8 The value model

The reader produces, and the writer consumes, a `FlatNetlist` value with
exactly these fields:

| Field | Type | Meaning |
|---|---|---|
| `top` | name | design name |
| `inputs` | list of `(name, width)` | input ports, in id order |
| `outputs` | list of `(name, list of id)` | output ports; the width is the list length |
| `flops` | list of `(kind, d, clk, r?, s?)` | flops; `r` present exactly for `DFF_R` and `DFF_RS`, `s` exactly for `DFF_S` and `DFF_RS` |
| `cells` | list of `(kind, list of id)` | cells; the list length is the kind's arity |
| `symbols` | list of `(id, name, bit)` | symbols, in increasing id order |

Two values are equal when every field is equal, element by element. `IB`,
`OB`, `F`, `C` and `N` are derived from the field lengths. A value is
**valid** when it passes every check in §3 with the hard ceilings of §3.1.

## 2. The byte format

The file is ASCII text and consists of lines. Each line ends with one `\n`
(0x0A). There are no comments, no blank lines, no tabs and no carriage
returns. Tokens are separated by exactly one space, and no line has leading or
trailing spaces.

**Integers** are decimal, `0` or `[1-9][0-9]*`: no sign, no leading zeros, and
at most 10 digits. They are lexed into `u64`. Every value is then checked
against the limit that applies to it. With at most 10 digits, every value is
below 2^34, so the sums and small multiples in §3 cannot overflow `u64`.

**Names** match `[A-Za-z_][A-Za-z0-9_.$]*` and are 1 to 256 bytes long.
`flatten()` joins hierarchy levels with `_` and adds `_1`, `_2`, … suffixes
to keep names unique. `.` and `$` are allowed for names imported from
synthesis tools.

The lines come in this order:

```
hnlf 1 <top> <PI> <IB> <PO> <OB> <F> <C> <N>     header
i <name> <width>                                 PI lines, input ports
o <name> <width> <id> ... <id>                   PO lines, output ports (exactly width ids)
f <kind> <d> <clk> [<r>] [<s>]                   F lines, flops (Q ids [Q0, C0))
c <kind> <in> ... <in>                           C lines, cells (Y ids [C0, T))
n <id> <name> <bit>                              N lines, symbols, strictly increasing id
end                                              last line
```

**Header fields:**
- The token after `hnlf` is the literal byte `1`, the format version. Any
  other token, including `01`, is rejected.
- `<top>` is the design name.
- `PI` and `PO` are the number of input and output ports.
- `IB` and `OB` are the total number of input and output bits.
- `F` is the number of flops and `C` the number of cells.
- `N` is the number of symbol lines.

**`f` lines:**
- `f DFF` has 2 ids, `f DFF_R` and `f DFF_S` have 3, and `f DFF_RS` has 4.
- The arity is fixed by the kind; there are no optional tokens.

**`c` lines:** the number of ids is fixed by the kind (§1.1).

**`n` lines:** see §1.7. `N = 0` is valid. `<bit>` is below
`max_port_width`.

### 2.1 Canonical form

The writer emits exactly the grammar above, and the reader accepts only that
grammar. Consequences:

- every valid file decodes to exactly one `FlatNetlist` value, and every valid
  value has exactly one valid file;
- `write(read(b)) == b` for every accepted `b`;
- `read(write(x)) == x` for every valid value `x`.

**Design identity** is `sha256(file bytes)`, written as lowercase hex. VER18
and VER29 claims cite it as `hnlf-sha256:<hex>`.

Two netlists that differ only in the order of independent cells, or only in
their symbols, are *different files* with different identities. That is
intended: the identity names the exact structure that was proved, not an
equivalence class. Equivalence between structures is a separate claim (VER18
comb-equiv or step-equiv).

For an HNL design, the identity is made reproducible by the normative
converter (§5): the same HNL netlist always yields the same HNLF bytes.

### 2.2 Worked example: a 2-bit counter with reset and enable

Inputs are `clk`, `rst` and `en`; the output is `q[1:0]`. The counter adds
`en` to `q` on each clock edge, and `rst` clears it asynchronously.

- Ids 0 and 1 are the constants. Ids 2, 3 and 4 are `clk`, `rst` and `en`.
- `Q0 = 5`: ids 5 and 6 are the flops for `q[0]` and `q[1]`.
- `C0 = 7`: id 7 is `d0 = q0 XOR en`, id 8 is `t = q0 AND en`, and id 9 is
  `d1 = q1 XOR t`.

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
n 5 q 0
n 6 q 1
end
```

The checks this file passes:
- Every cell reads only smaller ids: 7 reads 5 and 4, 8 reads 5 and 4, and 9
  reads 6 and 8.
- The flops' D pins read 7 and 9, cells numbered after the flops; D is allowed
  to point forward.
- Every CLK pin carries id 2, which is therefore the clock id. Id 2 appears
  nowhere else.
- Both R pins carry id 3, a non-clock input, which is state-independent.
- The symbols name the flops by their Q net `q` and bit index. They share the
  name `q` with the output port, which is allowed because the namespaces are
  separate.

This is the file `from_netlist` produces from a one-module HNL design whose
flops are named `ff0` and `ff1` and whose cells are named `u0` (d0), `u1` (t)
and `u2` (d1).

## 3. Reader contract (hostile input)

The reader is `read(bytes, &Limits) -> Result<FlatNetlist, HnlfError>`. It is
the only untrusted-input surface of the crate.

**Order of checks**, each before the work it protects:

1. `bytes.len() <= limits.max_bytes`.
2. **Header.** Find the first `\n` within the first 341 bytes, the longest
   possible header (`hnlf 1 `, a 256-byte name, the seven 10-digit integers
   `PI IB PO OB F C N` with their spaces, and `\n`: 7 + 256 + 77 + 1). Parse that line alone. Then check:
   - every count against its limit;
   - `PI ≤ IB` and `PO ≤ OB` (every width is at least 1);
   - `IB ≤ PI · max_port_width` and `OB ≤ PO · max_port_width`;
   - `N ≤ F + C` (at most one symbol per flop or cell id).
3. **Size consistency.** Every line has a minimum byte length:

   | Line | Minimum bytes | Shortest example |
   |---|---|---|
   | `i` | 6 | `i a 1␤` |
   | `o` | 6 + 2·width | `o a 1 0␤` |
   | `f` | 10 | `f DFF 0 0␤` |
   | `c` | 8 | `c BUF 0␤` |
   | `n` | 8 | `n 0 a 0␤` |
   | `end` | 4 | `end␤` |

   The reader requires

   `header_len + 6·PI + 6·PO + 2·OB + 10·F + 8·C + 8·N + 4 ≤ bytes.len()`.

   A file therefore cannot declare a million cells while holding ten lines.
4. **Allocate** arrays sized from the now-validated counts.
5. **One forward pass** over the lines, with no recursion and no backtracking.
   Each token is checked as it is read:
   - **Grammar:** lexical form, the expected line kind, and the arity for the
     kind.
   - **`i` lines:** `1 ≤ width ≤ max_port_width`, and the running sum of
     widths stays at most `IB`. After the last `i` line it equals `IB`.
   - **`o` lines:** the same width rules against `OB`, checked before the ids
     are read. Every id is below `T`.
   - **`f` lines:** `d` is below `T`. `clk` is in `[2, Q0)`. The first flop's
     `clk` fixes the clock id, and every later flop must use the same id.
   - **After the last `f` line** (an `O(OB + F)` pass): the clock id is not
     any output id and not any flop's `d`, `r` or `s`.
   - **`c` lines:** every input id is below the cell's own id and is not the
     clock id. The cell's state-independence bit is the AND of its inputs'
     bits.
   - **After the last `c` line** (an `O(F)` pass): every flop's `r` and `s`
     id is state-independent (§1.4).
   - **`n` lines:** ids are in `[Q0, T)` and strictly increasing, and `bit` is
     below `max_port_width`.
   - **Names:** grammar and length, as each name is read.
   - **Counts:** the number of lines of each kind equals the header.
6. Check that `end` is the last line and that nothing follows it.
7. **Uniqueness**, by sorting rather than hashing, so the reader is
   deterministic and has no hash-flooding surface:
   - port names, across inputs and outputs;
   - symbol `(name, bit)` pairs.

   Each list is sorted by `(key, line number)`. Among all adjacent equal
   keys, the error reports the later occurrence with the smallest line
   number.

**Diagnostics.**
- The reader stops at the **first** error, in the order of the checks above.
  There are no error lists, so diagnostics cannot amplify.
- The error carries the line number, the byte offset, and a kind from a
  closed enum.
- It echoes at most 32 bytes of the offending token, escaped to printable
  ASCII. No raw input reaches an error string.

**Bounds the implementation must meet:**
- **Time:** `O(bytes + K·log K·L)`, where `K = PI + PO + N` is the number of
  names and `L ≤ 256` is the name length. The sort term is the uniqueness
  check. Since `K ≤ bytes/6`, this is `O(bytes·log bytes)`.
- **Heap:** `O(T + OB + K·L)`. The size check bounds `OB`, `F`, `C` and `K`
  by the file size. `IB` is bounded by `max_bits` and by `PI·max_port_width`,
  so a 6-byte `i` line can cost up to `max_port_width` ids. That is a constant
  factor at the limits, and the tests measure it.
- **Stack:** `O(1)` depth.

These bounds are the targets of the pending Warrant proofs (W1/W2). Until
those land, tests attack them.

### 3.1 Limits

The hard ceilings are **part of the format**. A file that exceeds a hard
ceiling is not an HNLF v1 file, and `write` refuses a value that exceeds one.
Every written file is therefore readable by a reader configured at the
ceilings.

The defaults are a reader policy, sized at about 10× the largest planned chip
(owner decision 2026-12-07). A caller may raise a limit up to its hard
ceiling. Raising it widens the attack surface, and the crate documents that.

| Limit | Default | Hard ceiling |
|---|---|---|
| `max_bytes` | 4 MiB | 64 MiB |
| `max_ports` (each direction) | 1,024 | 65,536 |
| `max_port_width` | 4,096 | 65,536 |
| `max_bits` (IB, and OB) | 65,536 | 1,048,576 |
| `max_flops` | 100,000 | 1,048,576 |
| `max_cells` | 100,000 | 4,194,304 |
| `max_symbols` | `max_flops + max_cells` | same rule |
| name length | 256 bytes | 256 |

At the ceilings `T < 2^23`, so ids fit `u32`.

## 4. Writer contract

`write(&FlatNetlist) -> Result<Vec<u8>, HnlfError>`:
- It re-checks every invariant the reader checks, at the hard ceilings, so a
  value built by hand that violates one is refused rather than written.
- It emits the canonical bytes.
- `to_hex_sha256(&bytes)` gives the identity, using the in-repo `sha256`
  crate.

## 5. Conversions

These live behind the cargo feature `hnl`, so the core crate has no dependency
on `gate-netlist-format` or serde.

### 5.1 `from_netlist` (normative)

`from_netlist(&Netlist) -> Result<FlatNetlist, ConvertError>` is part of the
format. (`from_netlist_with(&Netlist, &Limits)` is the same with the result
bounded by a caller's limits; `from_netlist` uses `Limits::CEILING`.) The same HNL netlist always yields the same `FlatNetlist`, and hence
the same HNLF bytes and identity, on every machine and in every
implementation. The steps are:

1. **Validate the hierarchical netlist, flatten, validate the result**, with
   `gate-netlist-format` (`validate()`, `flatten()`, `validate()`). Any error
   there is a `ConvertError`. The first validate matters: `flatten()` quietly
   resolves defects that only the hierarchical validate reports (a duplicate
   port name, a child input the parent leaves unconnected, a child driving its
   own input), and a design must not get an identity by an accident of the
   flattener. Two things neither validate checks, and flattening erases, are
   checked on every module reachable from the top before flattening: a port
   or net name declared twice in one module (a net that shadows a port is
   the usual case; `DuplicateDeclaration`) and an `inout` port (`InoutPort`,
   step 8) at any depth.
2. **Ports.** Inputs are listed in the order they appear in the top module's
   `ports` list, skipping outputs. Outputs are listed the same way, skipping
   inputs. Each output bit becomes the id of the net bit that drives it.
3. **Constants.** `CONST_0` and `CONST_1` cells are removed, and every read of
   their output becomes id 0 or id 1.
4. **Flops.** Sorted by flattened instance name, comparing bytes. Flop `k`
   gets Q id `Q0 + k`.
5. **Cells.** Ordered by an iterative Kahn topological sort over the
   combinational cells. Among the cells whose inputs are all already numbered,
   the one with the bytewise-smallest flattened instance name goes next (a
   min-heap keyed by name, `O(C log C)`). Cell `j` gets Y id `C0 + j`.
6. **Symbols.** Every flop gets one symbol: the flattened name of the net on
   its Q pin and the bit index within that net (§1.7). Cells get none. A flop
   whose Q pin is unconnected has no net and so no name: that is a
   `ConvertError` (`FlopWithoutQNet`), not a made-up symbol.
7. **Names** are never truncated or rewritten. A port, top or symbol name that
   does not match the name grammar or exceeds 256 bytes is a `ConvertError`.
8. **Refusals.** It returns a `ConvertError` for anything outside v1:
   `DLATCH`, `TBUF`, `inout`, a CLK pin not driven directly by a top input,
   more than one clock id, the clock read by anything but a CLK pin, or an R or
   S pin that is not state-independent.
9. **No optimisation.** `BUF` chains and unused cells are kept. Apart from
   step 3, conversion never changes the circuit's structure.

### 5.2 `to_netlist`

`to_netlist(&FlatNetlist) -> Result<Netlist, ConvertError>` produces a one-module HNL netlist for
tools that speak HNL JSON. Ports keep their names and order. Every other net
it creates is named with the reserved prefix `hnlf_` and the id. It returns a
`Result` (the first draft of this section said `Netlist`) because the input
is a value that may not have been through `read`: it is validated first, a
port whose name starts with `hnlf_` is refused (it could collide with a
generated net), and the output is bounded by the HNL flatten limits
(`MAX_WIDTH`, `MAX_FLAT_CELLS`, `MAX_FLAT_BITS`). Because it adds one `BUF` per
output bit and a constant cell per constant, a design with exactly 100,000
flat cells and an output can be refused by the limit.

### 5.3 Properties (tested)

- `to_netlist ∘ from_netlist` preserves behaviour, checked by lock-step
  simulation under §1.5.
- `from_netlist ∘ to_netlist` preserves behaviour.
- `from_netlist` is deterministic: the same netlist, built with different
  HashMap insertion orders, yields identical bytes.

`from_netlist(to_netlist(x)) == x` is **not** a property. Re-conversion
renames instances, so the cell order and symbols can differ. The identity of
a design is the HNLF file `from_netlist` produced from its HNL source, not
anything recomputed later.

## 6. Consumers

**Planned (each item's own issue):**
- `hardware-vm::hnl` gains `HnlSimulator::from_flat(&FlatNetlist)`. Its
  levelization becomes trivial, because the cells are already topologically
  ordered.
- `hnl-aig` (#20799) reads HNLF only.
- `hnl-verilog` (#20809) writes Verilog from HNLF.
- The Tiny Tapeout package records the HNLF identity.
- VER18 receipts and the M3 netlist binding (#20812) cite `hnlf-sha256:…`.

`hnl-builder` output reaches HNLF through `finish()`, then `from_netlist`.

**Notes for consumers:**
- **Verilog names.** HNLF names may contain `.` and `$`, and may collide with
  Verilog keywords. The Verilog writer emits every name as an escaped
  identifier, and every generated wire under a reserved prefix, so no HNLF
  name can change the meaning of the Verilog text.
- **The Verilog writer is trusted.** It sits between the proved HNLF file and
  the silicon. Its independent check is a Yosys re-import of the emitted
  Verilog with an equivalence check against the HNLF design (the M4 vote).
- **Tiny Tapeout.** `uio_oe` and other fixed outputs read ids 0 and 1. The
  active-low `rst_n` reaches the core's R pins through one `NOT` (§1.4).
- **Glitches on reset logic.** §1.5 is a zero-delay model. In silicon, a
  combinational R or S path can glitch. Fabrication flows keep these paths
  to a single inverter from a pin, or add a reset synchroniser, and state
  which in the package README.

## 7. Quality gates

These are the ING00 §9 gates, the same as for every kit crate:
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
- **Every non-canonical spelling is rejected:** a leading zero, `+`, a double
  space, a trailing space, `\r\n`, a blank line, tabs, a trailing byte after
  `end`, lowercase kinds, a BOM, non-ASCII bytes, a missing final newline, a
  version token other than `1`, and an 11-digit integer.
- **Structural rejections:** a wrong count, an out-of-order symbol, a
  duplicate port name, a duplicate symbol `(name, bit)`, a symbol in the input
  range, a zero width, width sums that disagree with `IB` or `OB`, a
  forward-reading cell, two clock ids, the clock id read by a cell, an output,
  a D, an R or an S pin, and an R pin reading a flop or a cell that reads a
  flop.
- **Structural acceptances:** an R pin driven by `NOT` of an input, R tied to
  id 0, a symbol name equal to a port name, an output reading a constant, and
  `F = 0` with no clock.
- **Header lies:** a huge declared count with a tiny file, `PI > IB`,
  `N > F + C`, and counts whose sums would overflow 32 bits.
- **Round trips:** `write(read(b)) == b` on every accepted fuzz case,
  `read(write(x)) == x` on generated values, and the §5.3 properties.
- **Semantics:** the §1.5 `q_eff` table, row by row, in the simulator and the
  AIG importer.

## 8. Relationship to other specs

- **gate-netlist-format.md:** HNL JSON remains the authoring and interchange
  format. Its "Canonical flat form" note points here.
- **ING00:** HNLF is a kit format. Every chip's evidence names its HNLF
  identity.
- **PF46:** the Ingot-4 netlist is published as HNLF at W=8 and at W=12.
- **VER18:** the hardware-proof spec must agree with this one. The required
  VER18 amendments are:
  1. The receipt's netlist binding is `hnlf-sha256:<hex>`, not a hash of HNL
     JSON.
  2. Each block claim binds to that block's own HNLF file, produced by
     `from_netlist` from the block's HNL module.
  3. The netlist semantics are §1.5 here, including R and S as
     state-independent functions of the inputs and no power-up value.
  4. AIG inputs are the non-clock input ids in ascending order. The clock is
     skipped, because each AIG step is one clock edge.
  5. AIG state bits are the flops in flop order (ascending Q id).
  6. Rule R10 (no combinational loops) is the per-pin id comparison of §1.
  7. Hierarchical names use `_` as the separator, as `flatten()` emits them,
     not `/`.
  8. The trust assumption "flatten is correct" becomes "`from_netlist` is
     correct". It is attacked by the §5.3 lock-step tests.

## 9. Open questions

1. **A binary variant** (AIGER-style varints) for large designs. It is not
   needed at the 100k-cell limit: the text form is about 20 bytes per cell,
   so about 2 MB.
2. **Multiple clock domains.** v1 allows exactly one clock. A later version
   could add clock-domain lines. The first design that needs them would
   motivate `hnlf 2`.
