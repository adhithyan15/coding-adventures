### Added
- **`boundary` module (A5, #22228)**: a structural checker for the two assumptions every
  sequential row rests on, now `checked` per netlist instead of declared.
  * `check_single_clock(net, clock)`: every flop's `CLK` pin is the one-bit input port named `clock`
    and nothing else reads that net (a gated clock, a second clock input, a flop-driven or constant
    clock and the clock used as data are each refused with a typed `BoundaryRefusal`).
  * `check_async_controls(net, reset)`: every `R`/`S` pin is the input port named `reset` itself, a
    constant, or a chain of single-input `BUF`/`NOT` cells ending at one of those (polarity tracked
    inside the walk). A flop in the cone (`AsyncFromFlop`), any other input, the clock and data inputs
    included (`AsyncFromOtherInput`), and any multi-input cell on the path even if only the reset feeds
    it, such as `AND(rst, NOT rst)` (`AsyncNotAChain`), are refused. This is stricter than the
    HNLF validator, which accepts a control that depends on any non-clock input.
  * `check_boundary(net, clock, reset)` (refuses one port named as both: `ClockIsReset`),
    `BoundaryReport` (`flops`, `async_pins`, per-claim `single_clock_vacuous()` and `async_vacuous()`),
    `SINGLE_CLOCK_DOMAIN` and `ASYNC_CONTROLS` ids. One linear pass, no recursion, total on malformed
    values (`Malformed`, including an `R`/`S` pin that does not match the flop kind and a cell with the
    wrong number of inputs), messages one line of printable ASCII.
  * The rung word is structural-checked: a total, deterministic decision by our own unverified
    checker, no certificate, no independent checker; residual trust `tcb.hw-proof.boundary-check-correct`.
  * `tests/boundary.rs`: 29 tests, the sabotage controls (including the reconvergent reset and the shared clock/reset name) (gated clock, second clock, flop-driven
    clock, flop-driven reset, data-input reset) among them.
### Unchanged
- No receipt, row or `Cargo.toml` changed. `effect_certificate.json` was re-emitted for the new source file.
