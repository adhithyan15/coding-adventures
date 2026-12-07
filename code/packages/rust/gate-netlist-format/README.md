# `gate-netlist-format`

HNL — the Hardware NetList format. The canonical interchange format of the ASIC
synthesis pipeline.

A netlist is the answer to "what gates, wired how?" It sits *below* the HIR
(which still has `if` and `+` in it) and *above* physical layout (which has
rectangles and metal layers). Everything in the back end either produces one of
these or consumes one, which is exactly why it deserves its own crate rather than
living inside whichever tool happened to need it first.

```
HIR  →  (synthesis)  →  HNL[GENERIC]  →  (tech-mapping)  →  HNL[STDCELL]
                                                                │
                                            asic-floorplan  ◄───┘
                                            asic-placement
                                            asic-routing
                                            gdsii-writer
```

---

## Two levels, one type

A `Netlist` carries a `Level`, and the level is the whole story about how
abstract it is:

| Level | Instances name | Produced by | Meaning |
|-------|----------------|-------------|---------|
| `GENERIC` | built-in cells — `AND2`, `OR2`, `DFF`, … | `synthesis` | Technology-independent primitives. Correct logic, no silicon committed to yet |
| `STDCELL` | real library cells — `sky130_fd_sc_hd__and2_1` | `tech-mapping` | One-to-one with physical standard cells in an actual process |

Keeping both levels in one type — rather than two near-identical structs — is
what lets the validator, the statistics pass and the JSON codec be written once.
`BUILTIN_CELL_TYPES` and `CellTypeSig` define the GENERIC vocabulary, so
"is `AND3` a real primitive, and how many pins does it have?" has a single
answer.

## The JSON schema (`format: "HNL"`, `version: "0.1.0"`)

```json
{
  "format": "HNL", "version": "0.1.0", "level": "generic", "top": "adder4",
  "modules": {
    "adder4": {
      "ports": [{"name": "a", "dir": "input", "width": 4}],
      "nets":  [{"name": "_n0", "width": 1}],
      "instances": [{"name": "xor_0", "type": "XOR2",
                     "connections": {"A": {"net": "a", "bits": [0]},
                                     "B": {"net": "b", "bits": [0]},
                                     "Y": {"net": "_n0", "bits": [0]}}}]
    }
  }
}
```

Note that a connection is a `NetSlice` — a net *plus a bit list* — not just a net
name. Buses are first-class, so wiring bit 2 of a 4-bit bus to a single-bit cell
pin is expressible directly instead of requiring the producer to pre-split every
bus into scalar nets.

## API surface

| Item | Role |
|------|------|
| `Netlist`, `Module`, `Instance`, `Net`, `Port`, `NetSlice`, `Direction`, `Level` | The data model |
| `NetlistError` | Parse / construction failures, named rather than stringly-typed |
| `ValidationReport` | Structural checks — R1-R11, R13 (unknown cells, widths, drivers, cycles) |
| `Netlist::flatten` | Inline the hierarchy into the top module |
| `NetlistStats` | Cell and net counts, for pipeline reporting |
| `BUILTIN_CELL_TYPES`, `CellTypeSig` | The GENERIC cell vocabulary and pin signatures |

## Flattening

`Netlist::flatten() -> Result<Netlist, NetlistError>` inlines every instance of
a user module, leaving only the top module with built-in cells. Simulators and
AIG importers want that flat view.

```text
top: u1 : inv2 (i=x, o=mid)        flat top: u1_a : NOT (A=x,    Y=u1_t)
inv2: a: NOT i->t ; b: NOT t->o               u1_b : NOT (A=u1_t, Y=mid)
```

Naming: hierarchical names are joined with `_` (`u_fa0_u_x1`, nets
`u_fa0_axb`); a clash gets a `_1`, `_2`, ... suffix. Top-level names are never
touched, so flattening a flat netlist is the identity. Connections are
resolved bit by bit (`bits[i]` is pin bit `i`), so multi-bit ports and slices
work. Errors: `UnknownTop`, `UnknownModule`, `Recursive`, `WidthMismatch`,
`Malformed`.

## Resource limits

HNL arrives as untrusted JSON, and a tiny document can describe an enormous
circuit (a 4-billion-bit net; 60 modules each instantiating the next twice).
These public constants bound every analysis and are enforced by `from_json`,
`validate()` and `flatten()`:

| Constant | Value | Meaning |
|---|---|---|
| `MAX_WIDTH` | 65 536 | width of one port or net must be `1..=MAX_WIDTH` (0 is rejected too) |
| `MAX_FLAT_BITS` | 8 000 000 | declared bits per module; net bits a flattened netlist may hold |
| `MAX_FLAT_CELLS` | 1 000 000 | instances (user-module and built-in) `flatten` may expand |
| `MAX_HIER_DEPTH` | 256 | module nesting depth `flatten` follows |
| `MAX_FLAT_WORK` | 50 000 000 | elementary steps (connection bits resolved, port/net bits bound) `flatten` may spend |
| `MAX_FLAT_BYTES` | 256 MiB | bytes of names and cloned instance parameters `flatten` may emit |
| `MAX_NAME_LEN` | 256 | longest module/port/net/instance/pin/cell-type name |
| `MAX_TOTAL_BITS` | 32 000 000 | declared bits across all modules |
| `MAX_JSON_BYTES` | 64 MiB | largest document `from_json` parses; callers should also cap what they read from disk/network to about this size before calling |

`validate()` additionally caps whole-design analysis (50M graph edges, 4M
summary pairs, 200M search steps in total) and drops module summaries once
every parent has been analysed; past a cap R10 is skipped with a warning.

Violations are `NetlistError::LimitExceeded` from `from_json`/`flatten`, and
`LIMIT:` errors from `validate()` (which then skips the bit-level rules).
`validate()` analyses each module once, children first, so it is linear in the
design and cannot blow up on exponential hierarchies. Per-module graph and
summary size are bounded too; if a bound is hit, R10 is skipped with a warning.

## Validation rules

`validate()` implements R1-R7, R11 and, at bit level, **R8** (at most one
driver per net bit; an all-`TBUF` bus is exempt), **R9** (every bit read by a
cell input pin is driven; error), **R10** (no combinational cycle; paths
through `DFF*`/`DLATCH` are cut, and child modules are summarised so a
registered child does not look cyclic; error, one cycle path reported) and
**R13** (every OUTPUT port bit is driven; warning, as in the spec). `INPUT`
port bits count as drivers; `INOUT` bits count as externally driven.

## Consumers

`synthesis` (produces GENERIC), `tech-mapping` (GENERIC → STDCELL), `drc-lvs`
and `fpga-place-route-bridge`.

## Testing

```sh
cargo test -p gate-netlist-format -- --nocapture
```
