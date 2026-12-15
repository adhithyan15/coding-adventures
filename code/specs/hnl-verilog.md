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
mapping would still synthesise and would be wrong on every select. What
catches a swapped template is the **differential simulation** (§7), which
runs the text against `Machine` on all 64 input vectors of the all-cells
netlist; the mutation tests (§8) only show that the netlist-to-text mapping
is injective (see there), not that any one template is right.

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
- *Strobe cost.* The strobe puts an AND and a NOT on **every** `DFF_RS`
  set path (`h = s & ~r`). hnl-flat §6 advises keeping R and S paths to a
  single inverter at most; the strobe goes against that advice. It is benign
  when R and S are independent signals (two different input bits, or a tie),
  because each of them is then glitch-free on its own and the AND/NOT of two
  independent glitch-free signals only moves `h` when one of them moves.
  `strict_async` (below) checks the independence it relies on.
- *Zero delay and glitches.* The Verilog has no delays, matching the
  zero-delay model, and the equivalence with §1.5 is therefore a statement
  about **hazard-free asynchronous cones**, not about every valid HNLF file.
  See "Hazards on asynchronous cones" below.

#### Hazards on asynchronous cones

In an IEEE 1364 event simulator a combinational cone that feeds `R`, `S` or
the `DFF_RS` strobe `h` can show a zero-width pulse while its inputs settle,
even when its zero-delay value never leaves 0. The `always @(posedge ck or
posedge r ...)` block then runs, finds `r` back at 0, and takes `q <= d` with
no clock edge. A valid HNLF file in which `R` is constantly 0 and yet the
Verilog can load D:

```
hnlf 1 g 3 3 1 1 1 2 0
i clk 1
i x 1
i d 1
o q 1 5
f DFF_R 4 2 7
c NOT 3
c AND2 3 6
end
```

(`R = x & ~x`: when `x` rises the AND may see the new `x` before the NOT has
updated.) The same pulse is a real glitch in silicon. Therefore:

- **Event-simulation equivalence holds only when every R and S cone is
  hazard-free.** The differential simulation of §7 uses a glitch-free
  schedule and so cannot see this class of difference; neither can HNLF,
  which has no time.
- **Releasing R and S of a `DFF_RS` together is a race, in Verilog and in
  silicon.** If both fall in the same instant, whether the flop ends at 0 or
  at 1 depends on which the simulator (or the gate network) sees last.
  §1.5's table gives 1 (set wins once R is gone); a real device may glitch.
  The tests do not exercise a simultaneous release.
- **`WriteOptions::strict_async` (opt-in, default off).** With it set, the
  writer refuses (`VerilogError::AsyncNotHazardFree { flop, pin, why }`,
  naming the flop's Q id and the pin `R` or `S`) any `R` or `S` that is not
  one of: a constant tie (id 0 or 1, possibly through `BUF`/`NOT`); a
  primary-input bit; or a chain of `BUF`/`NOT` cells from a **single**
  primary-input bit. For `DFF_RS` it also refuses when `R` and `S` trace to
  the *same* input bit (`why: SharedSource`, reported on `S`), which would
  release both together. (HNLF already forbids a flop output on `R`/`S`,
  §1.4.) The check is a bounded walk down `BUF`/`NOT` chains, `O(C)` per
  pin. With the option off the output is byte-identical to what it was
  before the option existed, so the committed goldens are unchanged; both
  Ingot-4 tops pass strict mode. The default stays off because HNLF
  legitimately allows richer reset logic, and refusing it is a policy for
  netlists headed to silicon, not a property of the format.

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
`posedge` never fire (`R` = id 0: the flop is a plain `DFF` in behaviour).

**Time zero is not specified.** A wire tied to 1 (`R` = id 1) is *not*
guaranteed to force the flop at the start of a simulation. Whether a net that
is constant from time zero produces an `x`-to-1 event is a time-zero race
that IEEE 1364 does not settle: Icarus treats the tie as a constant with no
event, and Verilator has no `x`-to-1 edge unless run with
`--x-initial-edge`. So: before the first clock edge (or an explicit 0-to-1
pulse on `R`/`S`) the simulated value of a flop is **unspecified**. After
synthesis a tied pin is a constant and the flop behaves as §1.5 says. A
testbench that compares against `Machine` (slice 2) must clock once, or
pulse `R`/`S`, before it starts comparing.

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

### 3.4 Names and the back-end tools

Escaped identifiers are legal Verilog, but the tools after Verilog are less
forgiving:

- **Case.** Names that differ only by case (`Q` and `q`, `\a#1 ` and
  `\A#1 `) are distinct in Verilog and collide in case-insensitive back-end
  tools (an LVS comparison, some DEF/GDS flows). HNLF allows both, and so
  does the writer. A fabrication profile must refuse, or rename, such pairs.
- **Special characters.** `.`, `$`, `#` and `@` in a port or net name are
  hazards in Tcl, SDC and DEF (substitution, hierarchy separators, comment
  syntax). The generated names of §3.2 use `#` and `@` on purpose; the
  tapeout profile should restrict **port** names to `[A-Za-z0-9_]`, the only
  names that cross the chip boundary into constraint files.
- **Backslash.** A backslash is the character that starts an escaped
  identifier. The HNLF grammar cannot spell one, and the writer's own
  escapability check also refuses it (a name containing `\` is
  `NameNotEscapable`), so the rule of §8 holds for the writer even if the
  HNLF validator were weakened.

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
    pub strict_async: bool,         // default: false (section 2.2)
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
   The rule is: at least one byte, every byte in 0x21 to 0x7E, **and no
   backslash** (§3.4).
5. With `strict_async`, every `R` and `S` against the hazard rule of §2.2
   (`AsyncNotHazardFree`).
6. Emission, which checks the output size after every line against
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
  Verilog evaluator written for the tests (continuous assignments, `posedge`
  blocks, non-blocking assignment, `x` initial values). It is a **glitch-free
  settle-then-fire** evaluator: after every input change all continuous
  assignments are settled completely, then the blocks that saw a rising edge
  fire together. That is one legal schedule of the IEEE 1364 rules, with
  time-zero edges (`x`-to-1, 0-to-`x`) treated as present. It does **not**
  model zero-width pulses or `x` propagation through races, so it cannot see
  the hazards of §2.2 or the time-zero ambiguity of §2.3; an Icarus
  event-simulation vote is planned for slice 2 (§11). Its outputs and flop state are compared, cycle by cycle, with
  `hnl_flat::Machine` (the executable §1.5) under seeded random inputs,
  including random reset and set pulses. This is where the §2.2
  level-versus-edge argument is exercised. Because the writer emits no power-up
  value, every run first pokes each `reg` to 0 (the `Machine` convention) and
  leaves the inputs at `x`, so the first cycle sees an asserted reset or set
  as a rising edge, as `Machine`'s first step applies `q_eff`. A test also
  rewrites a `DFF_RS` block to the naive `posedge r or posedge s` form and
  requires the evaluator to disagree with the machine. Besides random
  stimulus (every step an input change followed by an edge), directed
  sequences on single-flop netlists change `R` and `S` **between** edges: an
  `R` pulse and an `S` pulse with no clock and the persisted value across a
  later edge; every ordering of `S`/`R` assertion and release for `DFF_RS`
  (except the simultaneous release, a documented race); a clock that is one
  bit of a vector input; and all 64 input vectors of the all-cells netlist.
  `Machine` has no "inputs change, no edge" call, so the tests model it as
  the spec defines step 1 (`Q := q_eff`): read the outputs and store them as
  the state.
- *Golden files.* The Verilog of the Ingot-4 tops at W = 8 and W = 12 is
  committed and compared byte for byte.
- *Hostile input and mutation.* §8.

**What slice 1 does not check, and slice 2 adds.**

- That a real tool agrees. The slice-1 parser is the repository's own, and
  its evaluator is ours; both could share a misreading of Verilog with the
  writer's author. Slice 2 therefore adds *external* votes, listed in full
  in §11: **Verilator** lint, an **Icarus** event simulation, and a **Yosys
  equivalence check** of the emitted file against an independent gold model.
  That last one is the M4 vote of hnl-flat §6. A naive
  `equiv_make; equiv_simple; equiv_status -assert` will *not* handle
  `$adff`/`$dffsr`; the recipe is in §11.
- The Yosys `stat` cell and flop counts that PF46 §12 wants.

Slice 2 has landed (section 11.1): a claim that rests on the Verilog text may now
say "checked equivalent to the independent gold model by Yosys, by induction from a
free initial state, on the recorded corpus", never "proved".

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
  refused before any byte is written. The backslash is refused both by
  `FlatNetlist::validate_with` (the HNLF grammar) and by the writer's own
  escapability check (§3.4). The read-back importer is **fail-closed**: an
  assignment to an unknown name, an input bit or a `reg`, an unrecognised
  concatenation on a left-hand side, a strobe whose number is not its flop's
  Q id, and a duplicate strobe or output definition are all errors, each with
  a hostile test.
- **Mutation sanity:** for each cell kind and each flop kind, replacing it
  in the *netlist* by another (including the `MUX2` pin swap) changes the
  emitted text and breaks read-back equality with the original. These tests
  mutate the netlist, **not the writer**: they show the netlist-to-text
  mapping is injective, not that any template is right. That is what the
  differential simulation (§7) shows.
- **Strict mode:** `strict_async` refuses the glitch example of §2.2 and
  accepts it by default; accepts an input-driven `R`, a `NOT`/`BUF` chain
  of an input and a tie; refuses a `DFF_RS` with `R` and `S` from the same
  input bit; both Ingot-4 tops pass.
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

## 11. Slice 2: what the external votes must cover

Slice 1 is "written, read back, simulated". Slice 2 is the independent vote.
For it to count it must cover **all** of the following; a vote that covers
less must say which part it omits.

1. **An independent gold model.** Built from HNLF *without sharing the
   writer's templates*: a direct transition system of hnl-flat §1.5 (for
   instance emitted by a second tool), or via `hnl-aig`. Comparing the
   writer to a model built by the same author from the same table proves
   little.
2. **Per-flop equivalence from a free initial state.** After
   `proc; async2sync` (or `clk2fflogic`), compare next-state and outputs for
   every flop from an unconstrained initial state, so the result does not
   depend on a power-up convention.
3. **Structure assertions** on the Yosys result: flop count equals `F`; the
   expected flop types (`$dff`, `$adff`, `$dffsr`); no `$dlatch`, `$aldff`
   or `$sr`; exactly one "Complex async reset" warning per `DFF_RS` (the
   strobe form of §2.2); and `check -assert` clean.
4. **A corpus beyond the Ingot-4 tops.** The tops use only `DFF_R` on a bare
   input. The corpus must also contain an `all_flops` netlist (every flop
   kind, pins on inputs, on cells, and tied), an `all_cells` netlist, and
   seeded random netlists with hostile names.
5. **An Icarus event-simulation vote** covering the three things the slice-1
   evaluator cannot: the glitch example of §2.2 (the vote should show
   Verilog and `Machine` disagreeing on it, and `strict_async` refusing it),
   the time-zero behaviour of §2.3 (the testbench clocks once, or pulses
   `R`/`S`, before comparing), and the directed asynchronous sequences of §7
   run as real events with real zero-delay scheduling.
6. **Verilator**: `--lint-only -Wall` clean apart from the documented
   `UNUSED` waiver for unread input bits and the expected `SYNCASYNCNET`
   lint (a net used both as an asynchronous control and as data), and a
   run with `--x-initial-edge` to confirm the §2.3 reading.
7. **Post-mapping equivalence** with the sky130 library (`$dffsr` maps to
   `dfbbp`; a `DFF_R` or `DFF_S` to the reset or set flop), and a record of
   what OpenLane does with the escaped names (§3.4, §10.1).
8. **Provenance.** The vote's record stores the SHA-256 of the Verilog file
   **alongside** the `hnlf-sha256` of its header, so a result is bound to the
   exact bytes that were checked, and not to a header that could be stale.

### 11.1 What was run (slice 2, `code/programs/rust/hnl-verilog-votes`)

The votes are run **locally** by `votes.sh` (the CI image has none of the
tools) and recorded in `results/<design>.json`; CI runs `check`, which
regenerates the writer's output, the gold model and the testbenches in memory
and fails if any SHA-256 no longer matches the record. Words used: "checked".

Tools: Yosys 0.33 (git sha1 2584903a060), Icarus Verilog 12.0 (stable),
Verilator 5.020 2024-01-01 (Debian 5.020-1), all from the Ubuntu archive;
sky130 liberty `sky130_fd_sc_hd__tt_025C_1v80.lib` (SHA-256
`ec0e1067a35c8bf20b11e58d1e8ac53326067e4dac84a125cc1b917a3518d0d9`) from the
OpenROAD-flow-scripts repository, `flow/platforms/sky130hd/lib/`.

Corpus (22 designs): both Ingot-4 tops, `all_cells`, `all_flops`, eight seeded
random netlists with hostile names, four directed designs, `glitch`, five
time-zero designs.

| Item | Outcome |
|---|---|
| 1 gold model | built from the `hnl-aig` cut as plain synchronous registers (no asynchronous `always`, no strobe); only the flop wire *names* are shared with the writer |
| 2 per-flop equivalence | **checked, 22 of 22**: `proc; flatten; async2sync; equiv_make; equiv_simple -undef; equiv_induct; equiv_status -assert`; induction over the matched state, no initial-state constraint; the number of matched `$equiv` cells equals output bits plus flops (so the flops were matched, not skipped) |
| 3 structure | **checked, 22 of 22**: flop count, `$dff`/`$adff`/`$dffsr` counts, no `$dlatch`/`$aldff`/`$sr`/`$dlatchsr`, one `Complex async reset` warning per `DFF_RS`, `check -assert` clean |
| negative control | every text mutant (`mux_swap`, `and_to_or`, `d_inverted`, `reset_value`, `set_value`) is rejected by the same equivalence and by the Icarus testbench |
| 4 corpus | as above |
| 5 Icarus | **checked on every design `strict_async` accepts** (events one input bit at a time, compared with `Machine` after each, from the first clock edge on). Time zero: Icarus leaves a flop with a tied pin at `x` until the first clock, as 2.3 says. Directed asynchronous sequences: no disagreement. **The glitch example did not disagree in Icarus 12.0** (see below). Designs whose `R`/`S` cone `strict_async` refuses (`rand_1`, `rand_5`, `rand_7`) are `omitted` from the event simulation and voted on by Yosys only |
| 6 Verilator | `--lint-only -Wall` clean apart from `UNUSEDSIGNAL` and `SYNCASYNCNET`, plus `SYMRSVDWORD` on the `rand_*` designs (below). `--x-initial-edge`: confirmed on the `tz_*` designs with a no-delay testbench: without the option a flop whose `S` is tied to 1 reads 0 at time zero, with it reads 1 |
| 7 sky130 | **checked, 22 of 22** after Yosys `synth -flatten; dfflibmap; abc` with the liberty file, equivalent to the same gold model by the same induction. Mapping: `DFF` to `dfxtp_1`, `DFF_R` to `dfrtp_1`, `DFF_S` to `dfstp_2`, `DFF_RS` to `dfbbp_1`. `write_verilog -noattr` keeps escaped names (for example `\#6 `). **OpenLane itself was not run** (no OpenROAD, no Docker): only the Yosys synthesis step of its flow is recorded, so what OpenLane does to escaped names after that step is still open |
| 8 provenance | `results/<name>.json` holds the Verilog SHA-256 beside the header `hnlf-sha256`, the gold and testbench SHA-256s, tool versions and each outcome |

### 11.2 Findings of the first run (spec changes in this revision)

1. **The glitch example is not reproduced by Icarus 12.0.** `R = x & ~x` in
   the writer's output (and in four hand variants tried) never makes the
   `always` block run: Icarus propagates the `NOT` before it re-evaluates the
   `AND`. Section 2.2's sentence "can show a zero-width pulse" stands as a
   statement about IEEE 1364 and about silicon, not about Icarus; the vote is
   recorded `not-reproduced`, not `pass`. `strict_async` refuses the netlist,
   which is checked in Rust on every `check`. Nothing in the writer is wrong;
   the claim "the vote should show Verilog and `Machine` disagreeing" of item
   5 is hereby relaxed to "or record that the simulator does not".
2. **The gold model is a cycle model and cannot be driven through an
   asynchronous pulse.** It has no memory of an `R` pulse that starts and ends
   between two clock edges, which `Machine` (with `Q := q_eff` between events)
   and the writer's Verilog both have. So the event testbench drives only the
   writer's module; the gold model is voted on by Yosys.
3. **Verilator `SYMRSVDWORD`**: the hostile names `and`, `xor`, `not`, `buf`
   ... trip a Verilator style warning about C++ reserved words. It concerns
   names only and is waived for the `rand_*` designs, nowhere else.
4. **Verilator 5.020 aborts** ("Encountered process that should've been
   resumed at an earlier simulation time") when `--x-initial-edge` is combined
   with `--timing`, even on a six-line example. The time-zero run therefore
   uses a testbench with no delays (finish at time zero, print from a `final`
   block), which isolates the initial edge exactly.
5. **A flop wire's name pairs the two sides** after `async2sync`; this is why
   the gold model borrows the writer's flop names (3.3). It is a convention of
   the vote, not of the writer.

The Yosys recipe of the first reading (the sketch that stood here) is replaced
by the script above; `equiv_struct` was not needed.
