# hnl-verilog

Writes **structural Verilog-2001** from an HNLF flat netlist
([`hnl-flat`](../hnl-flat/README.md)): one `module`, `assign` lines for the
cells, one `always @(posedge ...)` block per flip-flop. It is slice 1 of issue
#20809 (M4, "fab-ready Ingot-4"). The normative description is
[`code/specs/hnl-verilog.md`](../../../specs/hnl-verilog.md); this README is
about the code.

The crate has **one dependency, `hnl-flat`**, no third-party crates, no
`unsafe` and no recursion.

## Where it fits

```
                      hnl-flat
   HNL JSON --from_netlist()--> FlatNetlist --write()--> HNLF bytes  (hnlf-sha256:<hex>)
                                    |
                                    +--write_verilog()--> Verilog text --> Yosys / OpenLane / nextpnr
                                       (this crate)         |
                                                            +-- slice 1 (tests): parsed back and simulated
                                                            +-- slice 2: Verilator lint, Yosys equivalence
```

The HNLF file is what proofs and simulators are bound to; Verilog text is
what the FPGA and Tiny Tapeout flows read. This crate is the bridge, so it is
**trusted**: an error in it is an error in the chip. It is therefore small (a
set of fixed templates), strict (the netlist is validated first) and
checked from several sides (see "Evidence" below).

**Words matter.** This crate *writes* Verilog. Its tests *read it back* and
*simulate* it. Nothing here is called "proved".

## Usage

```rust
use hnl_flat::{read, Limits};
use hnl_verilog::{write_verilog, write_verilog_with, WriteOptions};

let net = read(&hnlf_bytes, &Limits::default())?;

// Defaults: Limits::default(), a 64 MiB budget, the HNLF top as module name.
let text: String = write_verilog(&net)?;

// Or name the module for a wrapper (here, Tiny Tapeout) and bound the output.
let text = write_verilog_with(
    &net,
    &WriteOptions {
        module_name: Some("tt_um_adhithyan15_ingot4_core".into()),
        max_bytes: 8 << 20,
        ..WriteOptions::default()
    },
)?;
```

A failure is always a `VerilogError` (closed enum, bounded messages), never a
panic, and a refused netlist produces **no** output.

## What comes out

The 2-bit counter of the HNLF spec (§2.2), exactly as written:

```verilog
// hnl-verilog 1
// source hnlf-sha256:cc0815d784c7656802857eb9ef928049070259a9eef19cbdb3a57e8d036c7fff
module \counter2 (
  input wire \clk ,
  input wire \rst ,
  input wire \en ,
  output wire [1:0] \q
);
  // flip-flop state
  reg \q#0 ;
  reg \q#1 ;
  // cell wires
  wire \#7 ;
  wire \#8 ;
  wire \#9 ;
  // cells
  assign \#7 = \q#0 ^ \en ;
  assign \#8 = \q#0 & \en ;
  assign \#9 = \q#1 ^ \#8 ;
  // flip-flops
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \q#0 <= 1'b0;
    else
      \q#0 <= \#7 ;
  always @(posedge \clk or posedge \rst )
    if (\rst )
      \q#1 <= 1'b0;
    else
      \q#1 <= \#9 ;
  // outputs
  assign \q = {\q#1 , \q#0 };
endmodule
```

Committed examples at full size: [`golden/ingot4_top_w8.v`](golden/ingot4_top_w8.v)
and [`golden/ingot4_top_w12.v`](golden/ingot4_top_w12.v).

### The mapping

| HNLF | Verilog (`⟨x⟩` is the reference to id `x`) |
|---|---|
| `BUF` / `NOT` | `⟨a⟩` / `~⟨a⟩` |
| `AND2..4` / `OR2..4` / `XOR2..3` | `⟨a⟩ & ⟨b⟩ ...` / `\|` / `^` |
| `NAND2..4` / `NOR2..4` / `XNOR2..3` | `~(⟨a⟩ & ⟨b⟩ ...)` / `\|` / `^` |
| `MUX2` (pins `A B S`) | `⟨s⟩ ? ⟨b⟩ : ⟨a⟩` (the select is the **third** id) |
| `DFF` | `always @(posedge ck) q <= d;` |
| `DFF_R` | `always @(posedge ck or posedge r) if (r) q <= 1'b0; else q <= d;` |
| `DFF_S` | `always @(posedge ck or posedge s) if (s) q <= 1'b1; else q <= d;` |
| `DFF_RS` | `... or posedge r or posedge h`, `if (r) 0; else if (h) 1; else d`, with the strobe `h = s & ~r` |

Reset and set are **asynchronous** and **active high**, reset beats set, and no
power-up value is emitted (no `initial`), exactly as hnl-flat §1.5 says. The
strobe `h` exists because §1.5 treats R and S as *levels*: when R falls while S
is still high the flop must go to 1 at once, and `posedge r or posedge s`
would not see that. The simulation tests include that exact case, and a test
that shows the naive form disagreeing with `hnl_flat::Machine`.

## Asynchronous hazards and `strict_async`

HNLF has no time, so a reset such as `x & ~x` (always 0 on paper) is valid. In
an event simulator, and in silicon, a reconvergent cone feeding `R`, `S` or
the `DFF_RS` strobe can pulse for zero time, and the `always` block then loads
`D` with no clock. The simulation equivalence of this crate therefore holds
for **hazard-free** asynchronous cones only (spec 2.2). For designs headed to
silicon there is an opt-in check:

```rust
let opts = WriteOptions { strict_async: true, ..WriteOptions::default() };
match write_verilog_with(&net, &opts) {
    Err(VerilogError::AsyncNotHazardFree { flop, pin, why }) => { /* flop Q id, "R" or "S" */ }
    other => { /* written */ }
}
```

With `strict_async` every `R` and `S` must be a constant tie, a primary-input
bit, or a chain of `BUF`/`NOT` cells from a single input bit, and a `DFF_RS`
may not take `R` and `S` from the same input bit (releasing both together is a
race in Verilog and in silicon). It is off by default, and the default output
is byte-identical with or without the option existing; the Ingot-4 tops pass
it. Time zero is also unspecified: a flop tied to reset is only forced after
the first clock edge or an explicit `R`/`S` pulse (spec 2.3).

## Names: every identifier is escaped

Every identifier, the module name included, is a Verilog escaped identifier:
`\` then the name then one space (or the end of line). An escaped identifier is
never a keyword, so a port called `wire` or `module` is fine, and `.` and `$`
(legal in HNLF names, not in plain Verilog) need no special case.

The names the writer *makes up* contain `#` or `@`, which no HNLF name can, so
they cannot collide with anything the netlist supplies:

| Spelling | Meaning | Example |
|---|---|---|
| `\P ` | a port (and the module) | `\rom_data ` |
| `\P@n ` | bit `n` of a vector input port | `\rom_data@3 ` |
| `\P#n ` | the flop or cell with HNLF symbol `(P, n)` | `\pc#0 ` |
| `\#n ` | a flop or cell with id `n` and no symbol; tied-off pins `#0`, `#1` | `\#412 ` |
| `\#ns ` | the set strobe of the `DFF_RS` flop with Q id `n` | `\#17s ` |

So a design may have an output port `rom_addr` **and** a flop symbol
`(rom_addr, 0)` (HNLF symbols are a separate namespace from ports): they are
`\rom_addr ` and `\rom_addr#0 `. A port named `n12` or `hnlf_12` is just a port.

A name that holds a byte that could end or corrupt an escaped identifier
(whitespace, a control byte, a byte outside `0x21..=0x7E`, a backslash) is refused with
`VerilogError::NameNotEscapable`; the HNLF validator already refuses every such
name, and the writer checks again on its own.

## Limits and bounds

| Check | Where |
|---|---|
| `WriteOptions::limits` not above the HNLF hard ceilings | `BadLimits` |
| `WriteOptions::max_bytes` at most 1 GiB (default 64 MiB) | `MaxBytesAboveCeiling` |
| `WriteOptions::module_name` matches `[A-Za-z_][A-Za-z0-9_.$]*` | `BadModuleName` |
| the netlist is valid under `limits` (`FlatNetlist::validate_with`) | `Invalid` |
| every name can be an escaped identifier | `NameNotEscapable` |
| with `strict_async`: every `R`/`S` is a tie, an input bit or a `BUF`/`NOT` chain from one input bit; `DFF_RS` `R` and `S` are not the same input | `AsyncNotHazardFree` |
| the text so far never exceeds `max_bytes` (checked after every token) | `OutputTooLarge` |

Time and memory are `O(output)`, and the output is at most `max_bytes`. The
output can be several times larger than the HNLF file (a 256-byte name is
repeated at each use; measured 5.5x on a worst-case chain), which is why the
budget is on the output.

## Evidence (what the tests do)

| Test file | What it checks |
|---|---|
| `tests/templates.rs` | every cell and flop kind has exactly its spec line, written from the spec tables |
| `tests/readback.rs` | text -> the repository's Verilog parser -> an independent importer -> `FlatNetlist`; identity equal; every kind, hostile names, 300 seeded random netlists, both Ingot-4 tops; the importer is fail-closed (hostile tests for each rejection) |
| `tests/simulate.rs` | the parsed module is run by a glitch-free settle-then-fire evaluator (not a pulse model; `posedge`, non-blocking, `x`) and compared cycle by cycle with `hnl_flat::Machine` under seeded random inputs, the DFF_RS level case, directed R/S sequences between clock edges, a vector-bit clock, and all 64 vectors of the all-cells netlist |
| `tests/strict.rs` | `strict_async` refuses the glitch example and a shared `DFF_RS` input, accepts inputs, `BUF`/`NOT` chains and ties, and both Ingot-4 tops pass |
| `tests/golden.rs` | the Ingot-4 W=8 and W=12 Verilog, byte for byte |
| `tests/mutation.rs` | flipping one cell kind, pin, flop kind or symbol **in the netlist** changes the text and breaks equality with the original (the mapping is injective; the templates are checked by the simulation) |
| `tests/hostile.rs` | every refusal path, names that would break out of an escaped identifier, the output budget, netlists at the default limits |

The repository's Verilog parser has no rule for escaped identifiers or for a
bit-select in an expression, so the tests translate escaped identifiers to
plain ones first, and the writer never emits a bit-select in an expression
(input vectors are unpacked once, output vectors are one concatenation).
That translation **checks the escaping rules itself**: it rejects any
unescaped identifier, a bad terminator, a backslash anywhere else.

**Not yet** (slice 2, spec section 11): Verilator `--lint-only -Wall`, an
Icarus event simulation, and a Yosys equivalence check of the emitted Verilog
against an independent gold model. Until they land, say
"written and read back", not "equivalent".

## Regenerating the golden files

```
cargo run -p hnl-verilog --example golden -- gen     # rewrite golden/*.v
cargo run -p hnl-verilog --example golden -- check   # byte-for-byte check (BUILD runs this)
```

`tests/golden.rs` embeds the files with `include_str!`, so `cargo test` alone
fails on a stale file. Review the diff of a regenerated file: it is the
Verilog that goes to fabrication.

## Layout

```
src/lib.rs       crate docs, re-exports
src/options.rs   WriteOptions, the budget constants
src/error.rs     VerilogError (closed enum, capped echo)
src/names.rs     the five spellings, the escapability check, id -> name tables
src/emit.rs      the templates and the section order (spec sections 2 and 4)
examples/golden.rs   gen / check for the committed Ingot-4 Verilog
golden/          ingot4_top_w8.v, ingot4_top_w12.v
tests/           see the table above; tests/common holds the independent
                 parser front end, importer, interpreter and netlist generator
```
