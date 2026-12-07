# hardware-vm

Event-driven combinational simulation kernel for the silicon-stack HIR.

## What it does

`hardware-vm` evaluates **continuous assignments** (`ContAssign`) reactively: when
an input changes, the VM re-evaluates every assignment sensitive to that signal and
cascades until quiescence.  This models the behaviour of purely combinational RTL
(wires, assigns, no clocked registers).

### Conceptual model

```
assign sum = a + b
```

1. Build a **sensitivity map**: which signals appear on each `ContAssign` RHS?
2. At t=0, evaluate every assignment once (bootstrap).
3. On `set_input("a", 3)`: update `a`, look up all assignments sensitive to `a`,
   re-evaluate them (updating `sum`), and cascade any further changes.

## Where it fits

```
hdl-ir → hardware-vm → vcd-writer
                    → subscriber callbacks (coverage, assertion, ...)
```

`hardware-vm` sits between the HIR structural description and observable waveforms.

## Usage

```rust
use hardware_vm::HardwareVm;
use hdl_ir::Hir;

let hir = Hir::from_json(json_str).unwrap();
let mut vm = HardwareVm::new(hir).unwrap();

// Drive inputs.
vm.set_input("a", 3).unwrap();
vm.set_input("b", 5).unwrap();

// Read any signal (input or output).
assert_eq!(vm.read("sum"), 8);

// Subscribe to all value-change events.
vm.subscribe(|ev| println!("t={} {} = {}", ev.time, ev.signal, ev.new_value));

// Force / release for debug override.
vm.force("sum", 99);
vm.release("sum"); // reverts to combinational value
```

## API

| Method | Description |
|--------|-------------|
| `new(hir)` | Build VM from an HIR document; bootstraps all assigns at t=0 |
| `set_input(name, val)` | Drive an `In` or `Inout` port; cascades reactive updates |
| `read(name)` | Read current value of any signal |
| `force(name, val)` | Override a signal (ignores normal drivers) |
| `release(name)` | Remove force; normal drivers resume |
| `subscribe(cb)` | Register a `Fn(&Event)` called on every value change |
| `stats()` | Return event count, cont-assign run count, final time |

## Supported expression types

`Lit`, `NetRef`, `VarRef`, `PortRef`, `Slice`, `Concat`, `Replication`,
`Unary`, `Binary`, `Ternary`.  `FunCall`, `SystemCall`, and `Attr` return 0
(v0.2.0 work item).

## HNL simulator (`hardware_vm::hnl`)

A cycle-accurate simulator for gate-level `gate_netlist_format::Netlist`s with
flip-flops.  Hierarchical netlists are flattened, then validated (single driver,
driven inputs, no combinational loops).

```rust
use hardware_vm::hnl::{HnlSimulator, HnlSimulator64};

let mut sim = HnlSimulator::new(&netlist)?;   // counter with ports clk, rst, q[4]
sim.tick("clk")?;                              // low -> high (edge) -> low
assert_eq!(sim.read("q")?, 1);
sim.set_input("rst", 1)?;                      // async reset: q == 0 immediately
assert_eq!(sim.read("q")?, 0);

// 64 independent simulations in one pass (bit k of every word = lane k).
let mut wide = HnlSimulator64::new(&netlist)?;
wide.set_input_lanes("rst", &[0b1010])?;       // reset lanes 1 and 3 only
wide.tick("clk")?;
let q_lane_0 = wide.read_lane("q", 0)?;
```

* Cells: all combinational builtins, `CONST_0/1`, `DFF`, `DFF_R`, `DFF_S`, `DFF_RS`.
  `DLATCH`, `TBUF` and `INOUT` ports are rejected.
* Flops sample on the rising edge with a two-phase update; async active-high
  `R`/`S` with priority R > S > D; power-up value 0.
* Every flop's `CLK` must be wired directly to a top-level input port
  (derived/gated clocks are rejected with `HnlError::DerivedClock`).
* State access: `flop_names()`, `state()`, `load_state()` (and `load_state_named()`);
  an asserted async `R` (or `S`) overrides the loaded value (R beats S).
* Levelized evaluation: combinational cells are topologically sorted once.

Benchmark (release build, 1,000 cells = 250 x DFF/XOR2/AND2/NOT, 10,000
ticks; `cargo test --release -p hardware-vm --test test_hnl -- --ignored --nocapture`):
scalar ~54 ms (~184k cycles/s); 64-lane ~56 ms (~11.4M lane-cycles/s).

## Tests

```
cargo test -p hardware-vm
```

11 HIR integration tests + 1 doc-test, plus 20 HNL integration tests
(`tests/test_hnl.rs`) and one ignored benchmark.
