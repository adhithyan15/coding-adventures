# hnl-verilog: writing structural Verilog from an HNLF netlist

Status: spec, v1 (slice 1 of M4, issue #20809, under Ingot epic #20816).
Licence: MIT. Implementation language: Rust (crate `hnl-verilog`).
Normative inputs: [hnl-flat-format.md](hnl-flat-format.md) (the model, §1.1 to
§1.7, and the consumer rules of §6).

## 0. Why this exists

HNLF is the file that proofs and simulators are bound to. Silicon is not
built from HNLF. The FPGA path and the Tiny Tapeout path (PF46 §13 and §14)
both start from **Verilog text**, which Yosys reads, OpenLane places and
routes, and Verilator lints. This crate is the bridge:

```
        proved / simulated                                        built
   HNLF file --read()--> FlatNetlist --write_verilog()--> Verilog text --> Yosys / OpenLane / nextpnr
   hnlf-sha256:<hex>          |                                |
                              +-- Machine (cycle semantics) -- +-- read back and simulated (slice 1, tests)
                                                               +-- Verilator lint, Yosys equivalence (slice 2)
```

The writer sits between a design that has been checked and a chip that cannot
be patched. It is **trusted**: nothing downstream of it re-derives the
meaning of an HNLF file, so an error in it is an error in the chip. Section 7
says exactly how that trust is earned, and which part is only earned in
slice 2.

The words used for the evidence in this document are deliberate. The writer
**writes** Verilog. The tests **read it back** and **simulate** it. Nothing
here is called "proved": a proof would need a formal model of Verilog, and
this crate has none.

## 1. What is emitted: the Verilog-2001 subset

The output is one `module`, plain Verilog-2001 (IEEE 1364-2001), synthesisable
by Yosys and lintable by Verilator. The constructs, and only these, appear:

| Construct | Use |
|---|---|
| `module` / `endmodule`, ANSI port list | the design |
| `input wire`, `output wire`, `[w-1:0]` ranges | ports |
| `wire`, `reg` declarations, one name each | signals |
| `assign` (continuous) | cells, input unpacking, outputs, strobes |
| `~` `&` `\|` `^`, `? :`, `{ , }` | expressions |
| `1'b0`, `1'b1` | constants |
| `always @(posedge ... or posedge ...)`, `if`/`else`, `<=` | flip-flops |
| `//` comments | headers and section titles |

Not emitted: `initial`, `parameter`, `generate`, `function`, `case`,
`always @*`, blocking assignments, `inout`, tri-state, delays, primitive gate
instances, hierarchy, attributes, compiler directives (no `` `default_nettype``,
no `` `timescale``).

**Why `assign` and not primitive gates (`and g1 (y, a, b)`).** Both are
structural. `assign` wins on three counts: Verilog primitives take one
output and any number of inputs but have no `MUX2` and no `XNOR3`, so a
second spelling would be needed for some kinds; an `assign` line reads
exactly like the §1.1 function column; and the repository's own Verilog
parser (used by the read-back tests) accepts the `assign` form for every
kind. Primitive instances would add a second grammar for no gain.

**Every operand of every expression is a scalar.** An operand is one
identifier or one of `1'b0` / `1'b1`. There is no bit-select (`a[3]`), no
part-select and no width mismatch anywhere in the file: input vectors are
unpacked once into scalar wires (§4.3) and output vectors are assembled once
by a concatenation (§4.5). Consequences: no implicit width extension or
truncation can happen (Verilator's `WIDTH` warnings cannot fire), and the
operators are always applied to 1-bit values, so `~` is exactly logical NOT.

## 2. The mapping (normative)

Let `⟨x⟩` mean the *reference* to HNLF id `x` (§3.3): an identifier, or a
literal for ids 0 and 1. Every line below is the one spelling of that cell;
there are no alternatives.

### 2.1 Combinational cells (hnl-flat §1.1)

For the cell with output id `y` and input ids `a b c d` in file order:

| Kind | Emitted line | Function |
|---|---|---|
| `BUF` | `assign ⟨y⟩ = ⟨a⟩;` | Y = A |
| `NOT` | `assign ⟨y⟩ = ~⟨a⟩;` | Y = ¬A |
| `AND2` `AND3` `AND4` | `assign ⟨y⟩ = ⟨a⟩ & ⟨b⟩ [& ⟨c⟩ [& ⟨d⟩]];` | A·B·… |
| `OR2` `OR3` `OR4` | `assign ⟨y⟩ = ⟨a⟩ \| ⟨b⟩ [\| ⟨c⟩ [\| ⟨d⟩]];` | A+B+… |
| `NAND2` `NAND3` `NAND4` | `assign ⟨y⟩ = ~(⟨a⟩ & ⟨b⟩ [& …]);` | ¬(A·B·…) |
| `NOR2` `NOR3` `NOR4` | `assign ⟨y⟩ = ~(⟨a⟩ \| ⟨b⟩ [\| …]);` | ¬(A+B+…) |
| `XOR2` `XOR3` | `assign ⟨y⟩ = ⟨a⟩ ^ ⟨b⟩ [^ ⟨c⟩];` | A⊕B(⊕C) |
| `XNOR2` `XNOR3` | `assign ⟨y⟩ = ~(⟨a⟩ ^ ⟨b⟩ [^ ⟨c⟩]);` | ¬(A⊕B(⊕C)) |
| `MUX2` | `assign ⟨y⟩ = ⟨c⟩ ? ⟨b⟩ : ⟨a⟩;` | Y = S ? B : A (pins `A B S`) |

The `MUX2` pin order is the trap: the pins are `A B S` in file order, so the
select is the **third** id and the Verilog condition is that id. A swapped
mapping would still synthesise and would be wrong on every select. The
mutation tests (§8) include exactly this swap.

`&`, `|` and `^` are associative, so the chained forms are unambiguous.
Inversions are written `~( … )` with explicit parentheses, never `~&`, `~|`
or `~^` (reduction operators on a single bit would be a different, confusing
spelling of the same function).

### 2.2 Flip-flops (hnl-flat §1.2 to §1.5)

The kind fixes which of `R`, `S` exist. Write `q` for the flop's `Q` wire,
`⟨d⟩` for its D reference, `ck` for the clock reference, and `r`, `s` for the
reference of an asynchronous pin (§2.3). Each flop is **one** `always` block;
there is no sharing between flops, even when two flops have the same clock,
reset and set, so that the file's structure is the netlist's structure.

```
DFF                                   DFF_R
always @(posedge ck)                  always @(posedge ck or posedge r)
  q <= ⟨d⟩;                             if (r)
                                          q <= 1'b0;
                                        else
                                          q <= ⟨d⟩;

DFF_S                                 DFF_RS
always @(posedge ck or posedge s)     always @(posedge ck or posedge r or posedge h)
  if (s)                                if (r)
    q <= 1'b1;                            q <= 1'b0;
  else                                  else if (h)
    q <= ⟨d⟩;                             q <= 1'b1;
                                        else
                                          q <= ⟨d⟩;
```

where, for `DFF_RS` only, `h` is a **strobe** wire declared next to the flop
and driven by `assign h = s & ~r;` (§4.4). `h` is "set is asserted and reset
is not".

**How this reproduces §1.5, row by row.**

- *Asynchronous.* Reset and set take effect without a clock edge, as
  `q_eff` requires. The sensitivity list holds the pin's rising edge, so a
  rising `R` clears `q` at once and a rising `S` sets it at once; and the
  clock edge re-applies the same priority every cycle. HNLF has no
  synchronous reset, and none is emitted.
- *Polarity.* `R` and `S` are **active high**. `posedge r` with `if (r)`.
  The Tiny Tapeout `rst_n` reaches `R` through one `NOT` cell, which is an
  ordinary `assign` of §2.1.
- *Priority.* Reset beats set (the `1 1` row gives 0): `if (r)` is tested
  first.
- *Stored value.* With neither asserted, a clock edge stores `D`.
- *Level, not edge.* §1.5 says the effective state follows `R` and `S` as
  **levels**. An event-driven Verilog block only sees edges. For `DFF_R` and
  `DFF_S` the two agree: when a pin falls, `q_eff` is the stored value, which
  already equals the forced value, so nothing needs to happen. For `DFF_RS`
  they disagree in one situation: `R` falls while `S` is still high. §1.5
  makes `q_eff` jump to 1 at that moment (set is now the winner). A block
  sensitive to `posedge r or posedge s` would see no event and would keep 0
  until the next clock. The strobe `h = s & ~r` repairs exactly this: `h`
  rises when `R` falls under a high `S`, so the block fires and the `else if
  (h)` branch sets `q`. With `h` in place, `if (r) … else if (h) …` is the
  priority table of §1.5 for every pair of levels. (A real standard-cell
  flop with both pins is level-sensitive in the same way, which is why this
  is the faithful reading and not an embellishment.)
- *Why the body tests `h`, not `s`.* Yosys recognises an asynchronous
  set/reset only when every signal in the sensitivity list is the condition
  of the `if` chain in the same order. Testing `s` in the body with `h` in
  the list would be read as a malformed block.
- *Clock.* §1.3: one clock, never data. The clock reference appears only in
  `posedge` lists, never in an expression. The level of the clock is never
  tested.
- *Power-up.* §1.5 defines no initial state, so **no `initial` block, no
  `reg` initialiser and no `$random` is emitted**. In a Verilog simulator
  every flop starts at `x` until a reset or a first edge fixes it, which is
  the honest reading of "undefined". A consumer that wants a defined start
  must run a reset sequence, as the format already requires of proofs.
- *Non-blocking assignment.* Every flop assignment is `<=`, so all flops
  sample the values from before the edge, simultaneously (§1.5 step 2).
- *Zero delay and glitches.* The Verilog has no delays, matching the zero-
  delay model. The glitch warning of hnl-flat §6 applies to the emitted
  design unchanged: a combinational `R` or `S` path glitches in silicon,
  and `posedge r` on a glitching wire is an asynchronous event. The writer
  cannot fix that, and does not claim to.

### 2.3 Tied-off asynchronous pins

HNLF allows `R` or `S` to carry id 0 or id 1 (a pin tied off), and §7 lists
"R tied to id 0" as a structural acceptance. A literal cannot appear in a
sensitivity list (`posedge 1'b0` is not accepted by synthesis tools), and
dropping the pin would change the netlist the read-back sees. So an
asynchronous pin that carries id 0 or id 1 is spelled as the named wire
`\#0 ` or `\#1 `, declared and tied once per file (§4.2):

```
wire \#0 ;
assign \#0 = 1'b0;
```

Only the asynchronous pins use these wires; a `D` or a cell input that reads
id 0 or 1 uses the literal. A wire that is never driven from `0` to `1` makes
`posedge` never fire (`R` = id 0: the flop is a plain `DFF` in behaviour);
`R` = id 1 is a wire that rises from `x` to 1 at time zero, which IEEE 1364
counts as a rising edge, so the flop is held at 0 from the start.

## 3. Names (normative)

### 3.1 Every identifier is escaped

Every identifier in the file, the module name included, is written as a
Verilog **escaped identifier**: `\` followed by the characters, terminated by
one whitespace byte. In the file that byte is a single space, or the
newline that ends the line.

Reasons, in order of weight:

1. **Hostile and imported names.** HNLF names match
   `[A-Za-z_][A-Za-z0-9_.$]*`. They may contain `.` and `$` (names imported
   from synthesis tools), which a plain Verilog identifier cannot hold (`.`
   never, `$` never first), and they may be Verilog keywords (`wire`,
   `input`, `module`, `reg`, `assign`, `begin`, `end`, `always`, …). An
   escaped identifier is never a keyword, so `\wire ` is a net called
   `wire`. One rule, applied to every name, needs no keyword table that
   could go stale or be incomplete.
2. **No second spelling.** The writer never chooses between plain and
   escaped. (In IEEE 1364 `\foo ` and `foo` denote the same identifier;
   tools agree on that, so the escaped spelling loses nothing.)
3. **Generated names need it anyway.** §3.2 builds wire names from `#` and
   `@`, which only an escaped identifier can hold.

**Breaking out of an escaped identifier** needs a byte outside `!`…`~`
(0x21 to 0x7E): whitespace ends the identifier, and a control or non-ASCII
byte is not allowed in it. The writer therefore emits a name only after
checking that every byte is printable and not whitespace (`NameNotEscapable`
otherwise). This check is **independent** of the HNLF name grammar, which
already excludes all of them: the grammar is enforced by `FlatNetlist::
validate_with` before any text is written, and the writer checks again, so a
change to either does not silently open the other. Characters that are legal
in an escaped identifier but meaningful elsewhere (`;`, `,`, `(`, `)`, `{`,
`}`, `[`, `]`) cannot be mistaken for syntax because the escape runs to the
next whitespace byte, and the writer always puts whitespace after an
identifier.

### 3.2 The five spellings, and why they cannot collide

The names that occur in the output are of exactly these forms. `P` is any
name that satisfies the HNLF grammar, and `n` is a decimal integer without
leading zeros.

| Spelling | What it names | Example |
|---|---|---|
| `P` | a module port, and the module itself | `\rom_data ` |
| `P@n` | bit `n` of the vector input port `P` | `\rom_data@3 ` |
| `P#n` | the flop or cell that has the HNLF symbol `(P, n)` | `\pc#0 ` |
| `#n` | the flop or cell with id `n` that has no symbol; and the tied-off pins `#0`, `#1` | `\#412 ` |
| `#ns` | the `DFF_RS` strobe of the flop whose `Q` id is `n` | `\#17s ` |

**Collisions are impossible by construction.** The HNLF grammar has no `#`
and no `@`. A `P` therefore contains neither character. Sort each spelling
by where it first has `#` or `@`:

- no `#`, no `@`: a port or module name;
- first special byte is `@`, after at least one byte: an input bit;
- first special byte is `#`, after at least one byte: a symbol wire;
- first byte is `#`: a generated wire.

The four classes are disjoint, and inside a class the spelling determines its
parts: `P@n` and `P#n` split at the first special byte, `#n` and `#ns` are
told apart by the final `s` (a decimal `n` never ends in `s`). Two different
things therefore never get the same spelling, whatever the HNLF names are.

Consequences, each of which has a test:

- A port called `hnlf_12`, `n12`, `_12`, `s`, `wire` or `assign` cannot
  clash with a generated name, because none of the generated names is a `P`.
- An **input port** `a` and a **symbol** `(a, 3)` may coexist, as §1.7 allows
  (symbols are a separate namespace from ports): the first is `\a `, the
  second `\a#3 `.
- A symbol `(a, 3)` and an input bit `a@3`, or a symbol `(hnlf, 5)` and the
  wire `#5`, differ at the first special byte.
- The module name lives in its own Verilog namespace, so it may equal a port
  name; both are `P`.
- The top name of an HNLF file may be overridden for the module name
  (`WriteOptions::module_name`); the override is checked against the same
  grammar and refused otherwise.

### 3.3 References: how an id is spelled

`⟨x⟩` for an id `x` in a data position (a `D` pin, a cell input, an output
bit):

| Id | Spelling |
|---|---|
| 0, 1 | the literals `1'b0`, `1'b1` |
| an input bit of a width-1 port `P` | `\P ` |
| bit `k` of a wider input port `P` | `\P@k ` |
| a flop or cell with symbol `(P, n)` | `\P#n ` |
| any other flop or cell with id `n` | `\#n ` |

(`k` counts from the port's LSB, matching HNLF §1.6.) The clock input is an
input like any other and is spelled the same way; it appears only after
`posedge`.

Symbols are used as wire names because they are the human names that
`from_netlist` already gives every flop (§1.7), and because the read-back
needs them: the HNLF identity includes the symbols, so a Verilog file that
dropped them could not be read back to the same identity.

## 4. The file, section by section (normative)

A file is the header, then the module. Sections appear in this order; an
empty section is **omitted with its comment**. Indentation is two spaces,
the line ending is `\n`, there are no blank lines, no tabs, no trailing
whitespace, and the file ends with `endmodule` and one `\n`.

```
// hnl-verilog 1
// source hnlf-sha256:<64 lowercase hex digits>
module \top (
  input wire [7:0] \a ,
  input wire \clk ,
  output wire [1:0] \q
);
  // input bits
  …
  // tied-off asynchronous pins
  …
  // flip-flop state
  …
  // cell wires
  …
  // cells
  …
  // set strobes
  …
  // flip-flops
  …
  // outputs
  …
endmodule
```

### 4.1 Header and ports

Line 1 is `// hnl-verilog 1`, the format version. Line 2 is the HNLF identity
of the input (`hnl_flat::identity` of `hnl_flat::write(net)`), so the Verilog
names the exact design it was written from. The comment contains no
backslash.

The module line is `module ⟨top⟩ (` and `);` closes the port list; with
**no ports at all** it is `module ⟨top⟩ ;` and there is no list. Input ports
come first in HNLF id order, then output ports in order, one per line, each
line ending `,` except the last (which ends at the end of the identifier).
A port of width `w` is `[w-1:0]` after `wire`; width 1 has no range.

### 4.2 Sections

1. **`// input bits`**: for each input port of width ≥ 2, in order: one line
   `wire \P@k ;` for `k = 0 … w-1`, then the unpacking
   `assign {\P@w-1 , … , \P@0 } = \P ;`. Width-1 ports need nothing.
2. **`// tied-off asynchronous pins`**: `wire \#0 ;` then
   `assign \#0 = 1'b0;`, and the same for `#1` with `1'b1`; each only if some
   flop's `R` or `S` carries that id; id 0 first.
3. **`// flip-flop state`**: for each flop in order, `reg ⟨q⟩ ;`. For a
   `DFF_RS` flop it is followed at once by `wire \#ns ;` (the strobe).
4. **`// cell wires`**: for each cell in order, `wire ⟨y⟩ ;`.
5. **`// cells`**: for each cell in order, its line from §2.1.
6. **`// set strobes`**: for each `DFF_RS` flop in order,
   `assign \#ns = ⟨s⟩ & ~⟨r⟩;` with `⟨s⟩`, `⟨r⟩` the §2.3 references.
7. **`// flip-flops`**: for each flop in order, its block from §2.2, with the
   statements indented two further spaces.
8. **`// outputs`**: for each output port in order, `assign \P = ⟨b⟩;` for a
   width-1 port, otherwise `assign \P = {⟨b_{w-1}⟩, … , ⟨b_0⟩};`. The
   concatenation is MSB first, so the HNLF bit list (LSB first) is written
   reversed.

Every name is declared before its first use. Cells refer only to smaller
ids (§1), and the section order puts every flop and every cell wire before
the first `assign` that reads one, so no use precedes its declaration.

### 4.3 Why input vectors are unpacked

The port is the vector `\P `, and the logic reads scalar wires `\P@k `. One
`assign {…} = \P ;` per vector port connects them. The unpack makes the
width rule of §1 hold (no operand is ever a vector) and gives every input bit
a name that stays stable if the port's width changes elsewhere. An input bit
that nothing reads is still declared; a consumer that lints with
"unused signal" warnings enabled will see them (slice 2 documents the
waiver).

### 4.4 Why a strobe and not an expression in the list

`posedge s & ~r` is a legal sensitivity expression, but Yosys recognises
asynchronous controls from identifiers; a named wire is the form every
synthesis flow handles.

### 4.5 Why outputs are a concatenation

A concatenation makes the output port a single `assign` whose right-hand side
is a list of scalars, MSB first. The alternative (`assign \o [3] = …;` per
bit) is also legal, but would need bit-selects on the left, which the
read-back parser used in the tests cannot read and which no tool needs.

## 5. The canonical form

The writer is a function of the `FlatNetlist` value and the options:

- **Deterministic bytes.** No hash map is iterated, no time is read, no
  environment is consulted. Equal values and equal options give equal bytes.
- **One spelling.** §2 and §4 leave no choice: one line per cell, one block
  per flop, fixed section order, fixed indentation, fixed identifier
  spellings. There are no optional spaces, no alternative operators, no
  alternative wire names. This is the property that lets the output be
  **committed and compared byte for byte** (the golden files, §8).
- **Identity-bearing.** The header names `hnlf-sha256:<hex>`, so the
  Verilog and the HNLF file it came from cannot be confused. Two netlists
  with different identities have different Verilog; the converse is not
  claimed (the Verilog also depends on the module name option).
- **Invertible on the supported subset.** A reader that understands exactly
  §2 and §4 recovers the `FlatNetlist` completely (ports, ids, kinds, pins,
  symbols). The tests build one (§8) and require `identity(readback) ==
  identity(original)`. This is what "no information lost" means here.

The module name (`WriteOptions::module_name`, default the HNLF `top`) is the
one input that is not part of the `FlatNetlist` value. It affects only the
module line.

## 6. API and limits

```rust
pub fn write_verilog(net: &FlatNetlist) -> Result<String, VerilogError>;
pub fn write_verilog_with(net: &FlatNetlist, opts: &WriteOptions)
    -> Result<String, VerilogError>;

pub struct WriteOptions {
    pub limits: hnl_flat::Limits,   // default: Limits::default()
    pub max_bytes: u64,             // default: 64 MiB, ceiling 1 GiB
    pub module_name: Option<String>,// default: the HNLF top name
}
```

**Order of checks**, each before the work it protects:

1. `opts.limits` against the hard ceilings of hnl-flat §3.1 (`BadLimits`),
   and `opts.max_bytes` against its own ceiling (`MaxBytesAboveCeiling`).
2. `opts.module_name`, if present, against the HNLF name grammar and
   `limits.max_name_len` (`BadModuleName`).
3. `net.validate_with(&opts.limits)`: every invariant the HNLF reader would
   check. A value over a limit, or invalid, is refused (`Invalid`), and no
   output is produced. The writer never trusts that a value "came from
   `read`".
4. Every name against the escapability rule of §3.1 (`NameNotEscapable`).
5. Emission, which checks the output size after every line against
   `max_bytes` (`OutputTooLarge`), so a value just under the count limits
   cannot make the writer build a buffer far over the budget before failing.

**Bounds.** Time and memory are `O(output bytes)`, and the output is at most
`max_bytes`. A cell line holds at most five identifier occurrences of at most 256
bytes each, so the output of a hostile netlist is several times larger than its
HNLF file (5.5 times in the worst case the tests build: a chain of 4-input
cells that all read cells with 256-byte symbol names); the `max_bytes` budget,
not the netlist, is what bounds it. There is **no recursion** anywhere (every loop is over a list
or a section), **no `unsafe`** (`#![forbid(unsafe_code)]`), and **no
third-party dependency**: the crate depends on `hnl-flat` only. A failure is
always a `VerilogError`, never a panic: every index is into a list whose
length `validate_with` has just fixed.

Error text carries kinds and numbers, and at most 32 escaped bytes of a name
(hnl-flat's `escape_token`), so an error cannot be used to forge log lines.

## 7. The trust argument

**What is trusted, and why it is small.** The writer is a set of fixed
templates (§2) applied to a validated value in a fixed order (§4). It has
no optimisation, no scheduling, no name mangling beyond §3. There is no
input-dependent control flow beyond "which template" and "how many
repetitions", and every template is a line of the §2 tables. That makes
review a table lookup.

**What slice 1 checks (this crate's tests).**

- *Read-back.* The emitted text is parsed by the repository's own Verilog
  parser, and a separate importer rebuilds a `FlatNetlist` from the parsed
  syntax tree. The importer shares no code with the writer. Equal HNLF
  identity means ports, ids, kinds, pins and symbols all survived the round
  trip. The repository's parser has no grammar rule for escaped identifiers
  (its `NAME` is a plain identifier) and none for a bit-select inside an
  expression, so the tests first translate each escaped identifier into a
  plain one; that translation **checks the escaping rules itself** (every
  backslash starts an escaped identifier of printable non-whitespace bytes,
  ended by one space or newline; every other word is a keyword). The second
  limitation is one more reason for §1's rule that every operand is a scalar.
- *Differential simulation.* The parsed text is interpreted by a small
  event-driven Verilog evaluator written for the tests (continuous
  assignments, `posedge` blocks, non-blocking assignment, x initial values),
  and its outputs and flop state are compared, cycle by cycle, with
  `hnl_flat::Machine` (the executable §1.5) under seeded random inputs,
  including random reset and set pulses. This is where the §2.2
  level-versus-edge argument is exercised. Because the writer emits no power-up
  value, every run first pokes each `reg` to 0 (the `Machine` convention) and
  leaves the inputs at `x`, so the first cycle sees an asserted reset or set
  as a rising edge, as `Machine`'s first step applies `q_eff`. A test also
  rewrites a `DFF_RS` block to the naive `posedge r or posedge s` form and
  requires the evaluator to disagree with the machine.
- *Golden files.* The Verilog of the Ingot-4 tops at W = 8 and W = 12 is
  committed and compared byte for byte.
- *Hostile input and mutation.* §8.

**What slice 1 does not check, and slice 2 adds.**

- That a real tool agrees. The slice-1 parser is the repository's own, and
  its evaluator is ours; both could share a misreading of Verilog with the
  writer's author. Slice 2 therefore adds two *external* votes: **Verilator**
  (`--lint-only -Wall`, which must be clean apart from the documented
  `UNUSED` waiver for unread input bits) and a **Yosys equivalence check**,
  `read_verilog` of the emitted file against the HNLF design imported to
  Yosys, `equiv_make; equiv_simple; equiv_status -assert` (or the `miter`
  flow with `sat -tempinduct`). That second one is the M4 vote of hnl-flat §6.
- The Yosys `stat` cell and flop counts that PF46 §12 wants.

Until slice 2 lands, a claim that rests on the Verilog text must say "written
and read back", not "equivalent".

## 8. Quality gates

These follow hnl-flat §7 where they apply to a writer.

- Unit tests at ≥ 95% line coverage of `src/`.
- **Read-back** (§7): every cell kind, every flop kind (with `R`/`S` tied
  off, on inputs and on cells), multi-bit ports, width-1 ports, no ports, no
  flops, hostile names (every keyword class, `.`, `$`, names that look like
  generated wires, a name that equals a symbol of another namespace), and
  both Ingot-4 tops.
- **Differential simulation** (§7), seeded, with the generator and importer
  independent of the writer.
- **Golden files** `golden/ingot4_top_w8.v` and `golden/ingot4_top_w12.v`,
  regenerated and compared byte for byte by a test and by the `golden`
  example's `check` command (`gen` rewrites them).
- **Hostile input:** every refusal path of §6; netlists at the count
  ceilings of the options; names that would break out of an escaped
  identifier (a space, a newline, a NUL, a non-ASCII byte, a backslash) are
  refused before any byte is written.
- **Mutation sanity:** for each cell kind and each flop kind, replacing it
  in the netlist by another (including the `MUX2` pin swap) changes the
  emitted text and breaks read-back equality with the original.
- Lint-clean: `cargo fmt --check`, `cargo clippy -D warnings` natively and
  for `x86_64-pc-windows-gnu`, the capability analyzer, and the effect
  certificate.

## 9. Relationship to other specs

- **hnl-flat-format.md §6** states the two rules this spec implements:
  escape every name, and keep generated wires under a prefix that no HNLF
  name can have. §3 here chooses the prefix as "contains `#` or `@`", which
  is stronger than a letter prefix (a letter prefix such as `hnlf_` is a
  valid HNLF name, so a port could take it).
- **PF46 §12 to §14:** the FPGA and Tiny Tapeout paths take this output. The
  Tiny Tapeout wrapper (`tt_um_*`, the pin map) is a separate item (#21022);
  `WriteOptions::module_name` lets the core be named for it.

## 10. Open questions

1. **Yosys-friendly names.** `#` and `@` are legal in escaped identifiers,
   but a downstream flow that re-emits names (OpenLane's netlist writers)
   may rewrite them. Slice 2 reports what the real flow does; the spec can
   move to a different separator without changing the argument of §3.2 (only
   that the separator is outside the HNLF name grammar).
2. **Wide ports.** A `[65535:0]` port gives a very long unpack line. Legal,
   and never produced by Ingot-4; if it matters, §4.2 can wrap lines at a
   fixed width (a canonical-form change, `hnl-verilog 2`).
3. **Unused input bits.** Declared for stability (§4.3); a lint waiver is a
   slice-2 decision.
