# Contract: `input-sync` (v1)

contract: pending

A two-flop synchroniser per pin, in its **module (instance) form**, the module `input_sync_w<w>` of
`hnl-bricks-io`, used by a chip through `input_sync_inst`.  Registered sets: the real `width=4` and
the enumerable twin `width=3`.

## Assumes

`pin_in` is an asynchronous pin.  The semantics is two-valued with ideal flip-flops
(`gate.sequential.ideal-dff`), and the value after two stages is **treated as synchronous**
(`gate.cdc.async-input-synchronised`, a proposed assumption id).  **No claim is made about
metastability** or about setup and hold times.

## Guarantees

From every state:

```
(s1', s2') = rst ? (0, 0) : (pin_in, s1)
q          = rst ? 0 : s2
```

so `q` is the pin as it was two clocks ago.  Structure: each pin bit is read by exactly one flop (as
its `D`) and by nothing else, and that flop's output by exactly one other flop (as its `D`); there
is no combinational path from a pin to logic or to an output.

## Defined but unused

- `clk` carries no data.
- There is no synchronised-valid signal: the first two clocks after reset read 0.

## Timing

A pin change sampled at edge k appears on `q` after edge k+1 (two clocks late).  `rst` is
asynchronous: with `rst = 1` `q` already shows 0.

## Reset state

Both stages 0.  `rst` is an as-built addition to the `clk pin_in -> q` interface of ING05 4.1.

## Provenance

builder: `hnl-bricks-io::input_sync_module`, written for B4: two `DFF_R` banks
model: `brick-models/src/models/input_sync.rs`, written for B4 as a shift of a concatenated delay
line (`BvDomain`) and as two integers (native)

No historical simulator models a synchroniser, so the third oracle of ING05 2.7 is the closed form
`delayed` over a recorded input history (index arithmetic, no state), checked against the machine
over every 5-clock history.  Builder and model were written in the same author session.

## Evidence

**The functional evidence is the `exhaustive` row** of each set: every state and input enumerated
(`domain full`) against the native model.  The `miter` row is a `trivial-miter` (VER18 6.6): the
block is wiring and registers, so any faithful model hashes to the netlist's own nodes and the
miter is constant false before any CNF (`collapsed constant-fold`).  It is not independent
evidence.  The brick declares this (`collapsed_miter_reason`), and conform row 6c holds it to it: each
set's netlist has no combinational cell (flops only, checked), the `exhaustive` row and a sweep
enumerated in full with no survivor and no equivalent mutant exist for every registered set, and
every wiring sabotage is rejected by the step claim (a `reset` row's rejection does not count).  Also: rows `reset` (`checked`), the model
sabotages below, and the structural lint run inside `prove`.

**What the sweep does not show.**  This block has no cell, so the sweep's mutants are flop and
reset edits only; it says **nothing about the wiring**.  The wiring is covered by the wiring
sabotages of row 6c.

## Named sabotage

Model sabotage, each rejected in every registered set by a counterexample:

- `reset-missing`: `rst` is ignored.
- `one-stage`: `q` is the pin one clock late.
- `pin-direct`: the pin is wired straight to `q`.

Netlist sabotage for the structural lint (`brick-proofs/tests/test_ports.rs`): a pin read by a cell,
by an output, by a single flop whose output is logic, and by two flops are each refused.
Netlist wiring sabotage, required by conform row 6c and made by conform itself: for every
registered set, each flop `D` and each output bit rewired to every other constant, input bit or
flop `Q`; each flop reset pin rewired to every other constant or input bit (never a `Q`, which
HNLF refuses there); never the clock; and every pair of these connections swapped where the
result keeps a `Q` off a reset pin (so a skipped stage, a pin wired straight through, swapped
bits and a data input on an asynchronous reset are all included).  Each must be rejected by the
step claim with a counterexample.
Conform row 5c sweeps every registered set; with no cell, its mutants are flop and reset edits
only, each enumerated.  The rest of the named design sabotage (5d) is `pending`.
