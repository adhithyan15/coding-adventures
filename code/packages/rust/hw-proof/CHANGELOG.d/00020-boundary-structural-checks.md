### Added
- **`boundary` module (A5, #22228)**: a structural checker for the two assumptions every
  sequential row rests on, now `checked` per netlist instead of declared.
  * `check_single_clock(net, clock)`: every flop's `CLK` pin is the one-bit input port named `clock`
    and nothing else reads that net (a gated clock, a second clock input, a flop-driven or constant
    clock and the clock used as data are each refused with a typed `BoundaryRefusal`).
  * `check_async_controls(net, reset)`: every `R`/`S` pin is a combinational function of the input
    port named `reset` (and constants) only. A flop in the cone (`AsyncFromFlop`) or any other input,
    the clock and data inputs included (`AsyncFromOtherInput`), is refused. This is stricter than the
    HNLF validator, which accepts a control that depends on any non-clock input.
  * `check_boundary(net, clock, reset)`, `BoundaryReport` (`flops`, `async_pins`, `vacuous()`),
    `SINGLE_CLOCK_DOMAIN` and `ASYNC_CONTROLS` ids. One linear pass, no recursion, total on malformed
    values (`Malformed`), messages one line of printable ASCII.
  * `tests/boundary.rs`: 22 tests, the five sabotage controls (gated clock, second clock, flop-driven
    clock, flop-driven reset, data-input reset) among them.
### Unchanged
- No receipt, row or `Cargo.toml` changed. `effect_certificate.json` was re-emitted for the new source file.
