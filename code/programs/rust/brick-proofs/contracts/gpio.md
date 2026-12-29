# Contract: `gpio` (v1)

contract: pending

A general-purpose I/O port, in its **module (instance) form**, the module `gpio_w<w>_d<dir>` of
`hnl-bricks-io`, used by a chip through `gpio_inst`.  It composes `port-latch` (OUT and DIR) and
`input-sync` (IN), inlined, so its claim is monolithic over its own module (v1 has no `contains`
list).

Registered sets: the real `dir=1;width=4` and `dir=1;width=3`, and the enumerable twin
`dir=1;width=2`.  `dir=0` is built and simulated by `hnl-bricks-io` but is **not** registered.

## Assumes

Bus inputs `sel`, `we`, `reg_addr`, `wdata` are synchronous to `clk`; `pin_in` is asynchronous and
goes only through two flops.  Two-valued semantics, ideal flip-flops
(`gate.sequential.ideal-dff`), and `gate.cdc.async-input-synchronised`.  No claim about
metastability or electrical behaviour, including contention on a driven pin.

## Guarantees

Register map by `reg_addr`: 0 OUT, 1 DIR, 2 IN (read only), 3 reserved (reads 0).

```
write  = sel and we
OUT'   = write and reg_addr = 0 ? wdata : OUT
DIR'   = write and reg_addr = 1 ? wdata : DIR
(s1', s2') = (pin_in, s1)
rdata  = [OUT, DIR, s2, 0][reg_addr]
pin_out = OUT,   pin_oe = DIR          (0 means input)
```

Every register and flop is cleared while `rst` is 1.  Reading OUT returns the latch, not the pin.

## Defined but unused

- `reg_addr = 3` reads 0 and ignores writes.
- Writes to `reg_addr = 2` are ignored.
- `rdata` depends on `reg_addr` only; `sel` qualifies writes.

## Timing

A write at edge k shows on the pins and `rdata` after edge k; a pin change shows in IN after the
second following edge.  `rst` is asynchronous.

## Reset state

`OUT = 0`, `DIR = 0` (every pin an input), both synchroniser stages 0.

## Provenance

builder: `hnl-bricks-io::gpio_module`, written for B4: mux tree read path over `register`-based latches
model: `brick-models/src/models/gpio.rs`, written for B4 as one-hot AND/OR decode (`BvDomain`), a
`match` on the address (native) and `PortFile`, an object with named registers and a pin queue

Builder and model were written in the same author session; the port-file oracle is the separately
written behavioural model, and `intel4004-simulator` `WRR`/`RDR`/`WMP` runs are replayed against the
netlist (`tested`, `brick-proofs/tests/test_ports_4004.rs`).

## Evidence

Rows `reset` and `miter` (`checked`, from every state) for all three sets; `exhaustive` for
`width=3` (23 free bits) and the twin `width=2` (17 free bits), not for `width=4` (29 free bits is
past the 24-bit enumeration bound).  The structural lint runs inside `prove`.

## Named sabotage

Model sabotage, each rejected in every registered set by a counterexample:

- `write-enable-inverted`
- `reset-missing`
- `readback-returns-pin`: reading OUT returns the raw pin.
- `direction-inverted`: 0 means output.
- `pin-direct`: IN reads the raw pin.

Conform row 5c sweeps every registered set for single-cell mutants; the twin is also enumerated on
every mutant.  The named design sabotage (5d) is `pending`.
